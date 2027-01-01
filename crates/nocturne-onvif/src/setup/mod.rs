//! The device's settings in our words.
//!
//! A [`Sheet`] is a working copy: what a property needs is asked once, changed
//! here, and written back whole, so that a device gets everything it told us
//! and did not have changed exactly as it was. Two properties that live in one
//! object of the standard (the zone and the summer rule) end up in one
//! request; two requests, each made from what was read before both, would undo
//! each other.
//!
//! Nothing here sends a change. [`Sheet::steps`] gives the requests, in the
//! order in which none cuts off the next, to be shown, approved, made again
//! just before sending, compared, and handed to
//! [`Device::send`](crate::Device::send). [`Sheet::off`] reads everything anew
//! afterwards and says what is not so.

mod address;
mod image;
mod masks;
mod names;
mod network;
mod overlay;
mod time;
mod turn;
mod video;
mod want;
mod ways;

use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

use async_trait::async_trait;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::answer::Answer;
use crate::ask::{Args, Request, Unasked, question};
use crate::failure::{Failure, Word};
use crate::media::{Lens, Profile, Which, lens, lenses, profiles};
use crate::op::{Op, Purpose, Service};
use crate::session::Device;
use crate::xml::Element;

pub(crate) use address::{gateways, name_servers};
pub(crate) use image::plain as picture;
pub(crate) use names::found as name;
pub(crate) use network::{filter, ports, search};
pub(crate) use time::{offset, source, summer, time_servers};
use want::{Want, choices, from_percent, number, percent, same_address, span};
pub use ways::{WAYS, Way};

/// The fields of one property, by our names.
pub type Fields = Map<String, Value>;

/// Which lens a property belongs to, and which one of several. What belongs to
/// the whole device looks at neither.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Target {
    /// From 1.
    pub channel: u32,
    /// From 0: which mask, which line of text.
    #[serde(default)]
    pub slot: u32,
    /// The device's own mark of that entry, [`Found::mark`]. With it the slot
    /// says nothing. A plan that may be taken back later needs it: when the
    /// first of three masks is removed, the second is the first.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mark: Option<String>,
}

impl Default for Target {
    fn default() -> Target {
        Target::channel(1)
    }
}

impl Target {
    pub fn channel(channel: u32) -> Target {
        Target {
            channel,
            slot: 0,
            mark: None,
        }
    }

    pub fn slot(self, slot: u32) -> Target {
        Target { slot, ..self }
    }

    pub fn mark(self, mark: &str) -> Target {
        Target {
            mark: Some(mark.to_owned()),
            ..self
        }
    }
}

/// What a property is.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Found {
    /// By our names. A field that is not here the device did not tell, and it
    /// cannot be changed; `null` it told to be none.
    pub values: Fields,
    /// What a person should know beside the values.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub notes: Vec<String>,
    /// The device's own mark of this entry, where there may be several.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mark: Option<String>,
    /// How many there are, where there may be several.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slots: Option<u32>,
}

impl Found {
    fn tell(&mut self, field: &str, value: impl Into<Value>) {
        self.values.insert(field.to_owned(), value.into());
    }

    fn tell_if(&mut self, field: &str, value: Option<impl Into<Value>>) {
        if let Some(value) = value {
            self.tell(field, value);
        }
    }

    fn note(&mut self, note: impl Into<String>) {
        self.notes.push(note.into());
    }
}

/// One field that is not what was wanted.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Off {
    pub property: String,
    pub target: Target,
    pub field: String,
    pub wanted: Value,
    /// `None` when the device does not tell it any more. Devices bend numbers
    /// to steps of their own; how much of that is fine is for whoever approved
    /// the change.
    pub found: Option<Value>,
}

/// One request of a change.
#[derive(Clone, Debug, PartialEq)]
pub struct Step {
    pub request: Request,
    /// Where it has to be sent when the device is no longer where it was: its
    /// new address, given to it by the step before.
    pub at: Option<String>,
    /// What reading has to show before the next step may be sent, because the
    /// next one cuts off the way back to it. [`Device::off`] reads it.
    pub first: Option<Proof>,
}

/// Something that must be so on the device.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Proof {
    pub property: String,
    pub fields: Fields,
}

impl Step {
    fn of(request: Request) -> Step {
        Step {
            request,
            at: None,
            first: None,
        }
    }
}

/// An object of the device, under a name that also says when it is written:
/// the order here is the order of the steps. The picture first, then time,
/// then names, and last what may cut off everything after it.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Key {
    /// By the mark of its lens.
    Imaging(String),
    /// By its place on the device's list, from [`NEW`] on for one that is made
    /// here, and by the device's mark.
    Mask(u32, String),
    Text(u32, String),
    Picture(String),
    Encoder(String),
    TimeServers,
    Clock,
    NameServers,
    /// After the name servers: setting those has been seen to change it.
    Hostname,
    Search,
    Filter,
    /// After the list of who may talk to it, which would have to be sent to
    /// the new port. Never beside an address: see [`Sheet::change`].
    Ports,
    Gateway,
    Interface(String),
}

/// Places from here on are entries the device does not have yet. They come
/// after all it has, so that one is removed before the next is made: a device
/// that has room for four masks has none for a fifth in between.
const NEW: u32 = 1_000_000;

impl Key {
    /// The place and the mark of an entry of a list.
    fn entry(&self) -> Option<(u32, &str)> {
        match self {
            Key::Mask(place, mark) | Key::Text(place, mark) => Some((*place, mark)),
            _ => None,
        }
    }

    /// The device's mark of it, if it has one.
    fn mark(&self) -> Option<String> {
        let (_, mark) = self.entry()?;
        (!mark.is_empty()).then(|| mark.to_owned())
    }

    /// Refuses to change an entry the device gave no mark: it could not be
    /// told which one is meant.
    fn is_named(&self, want: &Want<'_>) -> Result<(), Unasked> {
        match self.entry() {
            Some((place, "")) if place < NEW => Err(want.refuse(
                "enabled",
                "the device has no mark for this one, so it cannot be named",
            )),
            _ => Ok(()),
        }
    }
}

#[derive(Clone, Debug)]
struct Thing {
    /// The question that told it. Of the two media services the same one is
    /// written to.
    told_by: Op,
    /// `None` for one that is not there yet.
    was: Option<Element>,
    /// `None` for one that is to go.
    is: Option<Element>,
    /// To be written although it is the same: it has to be there on its own
    /// when what gave it is switched off.
    again: bool,
}

impl Thing {
    /// As it is to be, or as it was before it was to go.
    fn known(&self) -> Option<&Element> {
        self.is.as_ref().or(self.was.as_ref())
    }

    fn is_changed(&self) -> bool {
        self.again || self.was != self.is
    }
}

/// A working copy of a device's settings.
pub struct Sheet<'d> {
    device: &'d Device,
    asked: HashMap<(Op, String), Result<Arc<(Op, Answer)>, Failure>>,
    things: BTreeMap<Key, Thing>,
    /// The questions whose lists were taken apart into things.
    listed: HashSet<Op>,
    /// Which of a picture's texts is its name, where a person said so.
    names: HashMap<u32, u32>,
    changes: Vec<Change>,
}

/// Something that was wanted of this sheet, to be looked for afterwards.
#[derive(Clone)]
struct Change {
    way: &'static Way,
    to: Target,
    fields: Fields,
    entry: Option<Key>,
}

/// What came of changing the copy.
#[derive(Default)]
struct Done {
    /// What a person should know before saying yes.
    notes: Vec<String>,
    /// The entry it was about, for a property there may be several of.
    entry: Option<Key>,
}

impl Done {
    fn note(note: impl Into<String>) -> Done {
        Done {
            notes: vec![note.into()],
            entry: None,
        }
    }
}

impl Device {
    /// An empty sheet. Nothing is asked before something is wanted from it.
    ///
    /// What was asked once is not asked again on the same sheet: take a new one
    /// to see how the device is now.
    pub fn sheet(&self) -> Sheet<'_> {
        Sheet {
            device: self,
            asked: HashMap::new(),
            things: BTreeMap::new(),
            listed: HashSet::new(),
            names: HashMap::new(),
            changes: Vec::new(),
        }
    }

    /// Reads whether something is so, and gives what is not.
    pub async fn off(&self, proof: &Proof) -> Result<Vec<Off>, Failure> {
        let (_, property) = property(&proof.property)?;
        let to = Target::default();
        let found = property.read(&mut self.sheet(), &to).await?;
        Ok(differ(
            property,
            &proof.property,
            &to,
            &proof.fields,
            &found,
            self,
        ))
    }
}

/// How one property is read from the sheet and written to it.
#[async_trait]
trait Property: Send + Sync {
    async fn read(&self, sheet: &mut Sheet<'_>, to: &Target) -> Result<Found, Failure>;

    /// What may be chosen, by field: `{"choices": […]}`, `{"min": 0, "max":
    /// 100}`, `{"signs": 63}`.
    async fn limits(&self, _sheet: &mut Sheet<'_>, _to: &Target) -> Result<Fields, Failure> {
        Ok(Fields::new())
    }

    /// Changes the copy.
    async fn change(
        &self,
        sheet: &mut Sheet<'_>,
        to: &Target,
        want: &Want<'_>,
    ) -> Result<Done, Failure>;

    /// `true` when what was found is what was wanted.
    fn is_so(&self, found: &Value, wanted: &Value, _now: DateTime<Utc>) -> bool {
        match (found.as_f64(), wanted.as_f64()) {
            // `25` and `25.0` are one number, and a place on the picture has
            // more digits than a device keeps.
            (Some(found), Some(wanted)) => (found - wanted).abs() < 1e-3,
            _ => found == wanted,
        }
    }
}

fn property(name: &str) -> Result<(&'static Way, &'static dyn Property), Unasked> {
    let way = Way::of(name)
        .ok_or_else(|| Unasked::refused(name, "the open standard has no place for this"))?;
    let property: &'static dyn Property = match way.property {
        "name.device" => &names::OnTheNetwork,
        "name.channel" => &overlay::ChannelName,
        "text.name" => &overlay::NameText,
        "text.clock" => &overlay::ClockText,
        "text.own" => &overlay::OwnText,
        "network.ipv4" => &address::Ipv4,
        "network.ports" => &network::Ports,
        "network.allow" => &network::Allow,
        "network.search" => &network::Search,
        "time.source" => &time::Source,
        "time.zone" => &time::OffsetOfZone,
        "time.summer" => &time::SummerTime,
        "time.now" => &time::Moment,
        "video.main" => &video::Stream(Which::Main),
        "video.light" => &video::Stream(Which::Light),
        "picture.look" => &image::Look,
        "picture.sharp" => &image::Sharp,
        "picture.backlight" => &image::Backlight,
        "picture.exposure" => &image::Exposure,
        "picture.daynight" => &image::DayNight,
        "picture.turn" => &turn::Turned,
        "picture.masks" => &masks::Masks,
        _ => return Err(Unasked::refused(name, "nobody reads this yet")),
    };
    Ok((way, property))
}

/// What of `wanted` is not so.
fn differ(
    property: &dyn Property,
    name: &str,
    to: &Target,
    wanted: &Fields,
    found: &Found,
    device: &Device,
) -> Vec<Off> {
    let now = device.call().now().utc;
    wanted
        .iter()
        .filter_map(|(field, wanted)| {
            let found = found.values.get(field);
            let is_so = found.is_some_and(|found| property.is_so(found, wanted, now));
            (!is_so).then(|| Off {
                property: name.to_owned(),
                target: to.clone(),
                field: field.clone(),
                wanted: wanted.clone(),
                found: found.cloned(),
            })
        })
        .collect()
}

impl Sheet<'_> {
    /// What a property is, with the changes already made on this sheet.
    pub async fn read(&mut self, name: &str, to: &Target) -> Result<Found, Failure> {
        let (_, property) = property(name)?;
        property.read(self, to).await
    }

    /// What may be chosen for it on this device, by field.
    pub async fn limits(&mut self, name: &str, to: &Target) -> Result<Fields, Failure> {
        let (_, property) = property(name)?;
        property.limits(self, to).await
    }

    /// Changes a property on the sheet, field by field; what is not named stays
    /// as it is. Nothing is sent.
    ///
    /// A value the device does not take is refused here, with what it does
    /// take, and then nothing on the sheet has changed. Gives what a person
    /// should know before saying yes.
    pub async fn change(
        &mut self,
        name: &str,
        to: &Target,
        fields: &Fields,
    ) -> Result<Vec<String>, Failure> {
        let (way, property) = property(name)?;
        let want = Want::new(way, fields)?;
        let before = self.things.clone();
        let done = property.change(self, to, &want).await;
        match done.and_then(|done| {
            self.one_way_out(&want)
                // What could not be sent is said now and not when it is approved.
                .and_then(|()| self.steps())
                .map(|_| done)
                .map_err(Failure::from)
        }) {
            Ok(done) => {
                self.changes.push(Change {
                    way,
                    to: to.clone(),
                    fields: fields.clone(),
                    entry: done.entry,
                });
                Ok(done.notes)
            }
            Err(failure) => {
                // What was read meanwhile stays; what was changed does not.
                for (key, thing) in &mut self.things {
                    (thing.is, thing.again) = match before.get(key) {
                        Some(before) => (before.is.clone(), before.again),
                        None => (thing.was.clone(), false),
                    };
                }
                self.things
                    .retain(|key, thing| thing.was.is_some() || before.contains_key(key));
                Err(failure)
            }
        }
    }

    /// Refuses two changes of which either moves the device away from where the
    /// other one would have to be sent: its port, and its address or gateway.
    fn one_way_out(&self, want: &Want<'_>) -> Result<(), Unasked> {
        let changed = |is: fn(&Key) -> bool| {
            let mut things = self.things.iter();
            things.any(|(key, thing)| is(key) && thing.is_changed())
        };
        let moves = changed(|key| matches!(key, Key::Gateway | Key::Interface(_)));
        let door = self
            .things
            .get(&Key::Ports)
            .is_some_and(network::door_moves);
        match want.names().next() {
            Some(field) if moves && door => Err(want.refuse(
                field,
                "cannot be changed together with the rest: after a new port the device is \
                 reached somewhere else, and so it is after a new address. One after the other",
            )),
            _ => Ok(()),
        }
    }

    /// Says which of the texts on a picture is its name, from 0, where there
    /// are several and the device does not mark one.
    pub fn name_is(&mut self, channel: u32, text: u32) {
        self.names.insert(channel, text);
    }

    /// The requests that make the device what the sheet says, in the order to
    /// send them. What is already so is not among them.
    pub fn steps(&self) -> Result<Vec<Step>, Unasked> {
        let mut steps = Vec::new();
        for (key, thing) in self.things.iter().filter(|(_, thing)| thing.is_changed()) {
            let request = match key {
                Key::Imaging(lens) => image::request(lens, thing)?,
                Key::Mask(..) => masks::request(thing)?,
                Key::Text(..) => overlay::request(thing)?,
                Key::Picture(_) => turn::request(thing)?,
                Key::Encoder(_) => video::request(thing)?,
                Key::TimeServers => time::servers_request(thing)?,
                Key::Clock => time::clock_request(thing)?,
                Key::NameServers => address::name_servers_request(thing)?,
                Key::Hostname => names::request(thing)?,
                Key::Search => network::search_request(thing)?,
                Key::Ports => network::ports_request(thing)?,
                Key::Filter => network::allow_request(thing)?,
                // Which of the two goes first is a rule of its own.
                Key::Gateway | Key::Interface(_) => continue,
            };
            steps.push(Step::of(request));
        }
        steps.extend(address::steps(&self.things)?);
        Ok(steps)
    }

    /// Reads everything anew that was changed on this sheet and gives what is
    /// not so. `device` is the same device, at its new address or port if it got
    /// one. Of what was wanted twice the last word counts.
    pub async fn off(&self, device: &Device) -> Result<Vec<Off>, Failure> {
        let mut now = device.sheet();
        now.names.clone_from(&self.names);
        let mut off = Vec::new();
        for (place, change) in self.changes.iter().enumerate() {
            let fields = self.last_word(place);
            if fields.is_empty() {
                continue;
            }
            let (_, property) = property(change.way.property)?;
            let mut to = change.to.clone();
            match change.entry.as_ref().and_then(Key::entry) {
                None => {}
                Some((place, mark)) if place < NEW => to.mark = Some(mark.to_owned()),
                // The device chose its mark when it was made. One that is on no
                // list has a mark no device can write, and is read as not there.
                Some((place, _)) => {
                    property.read(&mut now, &to).await?;
                    let born = now.born(self, change.entry.as_ref(), place);
                    to.mark = Some(born.unwrap_or_else(|| "\0".to_owned()));
                }
            }
            let found = property.read(&mut now, &to).await?;
            off.extend(differ(
                property,
                change.way.property,
                &change.to,
                &fields,
                &found,
                device,
            ));
        }
        Ok(off)
    }

    /// What of the change in this place still stands: every field that no later
    /// one names for the same thing, and none at all of an entry that was taken
    /// away in the end.
    fn last_word(&self, place: usize) -> Fields {
        let Some((change, later)) = self.changes[place..].split_first() else {
            return Fields::new();
        };
        // What belongs to the whole device is one thing whatever the channel.
        let of_device = |way: &Way| way.reads.iter().all(|op| op.service() == Service::Device);
        let same = |other: &&Change| {
            other.way == change.way
                && other.entry == change.entry
                && (other.entry.is_some()
                    || other.to.channel == change.to.channel
                    || of_device(change.way))
        };
        let later: Vec<&Change> = later.iter().filter(same).collect();
        let thing = change.entry.as_ref().map(|entry| self.things.get(entry));
        let gone = thing.is_some_and(|thing| thing.is_none_or(|thing| thing.is.is_none()));
        if gone && !later.is_empty() {
            return Fields::new();
        }
        let mut fields = change.fields.clone();
        fields.retain(|field, _| !later.iter().any(|other| other.fields.contains_key(field)));
        fields
    }

    /// The mark of the entry `before` wanted made at `place`: the first new
    /// ones on the device's list are the ones that were made first.
    fn born(&self, before: &Sheet<'_>, key: Option<&Key>, place: u32) -> Option<String> {
        let is_text = matches!(key, Some(Key::Text(..)));
        let entries = |sheet: &Sheet<'_>| -> Vec<(u32, String)> {
            let of_this_list = sheet
                .things
                .keys()
                .filter(|key| matches!(key, Key::Text(..)) == is_text);
            of_this_list
                .filter_map(Key::entry)
                .map(|(place, mark)| (place, mark.to_owned()))
                .collect()
        };
        let known = entries(before);
        let marks: HashSet<&str> = known.iter().map(|(_, mark)| mark.as_str()).collect();
        let nth = known
            .iter()
            .filter(|(other, _)| *other >= NEW && *other < place)
            .count();
        entries(self)
            .into_iter()
            .filter(|(_, mark)| !marks.contains(mark.as_str()))
            .nth(nth)
            .map(|(_, mark)| mark)
    }

    // ------------------------------------------------ for the properties

    /// Asks a question once for this sheet, refusals included.
    async fn ask(&mut self, op: Op, args: Args) -> Result<Arc<(Op, Answer)>, Failure> {
        let known = (op, format!("{args:?}"));
        if let Some(answered) = self.asked.get(&known) {
            return answered.clone();
        }
        let answered = if op.service() == Service::Media2 {
            self.device.media(op, args).await
        } else {
            let answer = self.device.answer(op, args, Purpose::Read).await;
            answer.map(|answer| (op, answer))
        };
        let answered = answered.map(Arc::new);
        self.asked.insert(known, answered.clone());
        answered
    }

    /// Asks what may be chosen. A device that has no such question, or answers
    /// it with rubbish, has told no limits; one that says nothing at all, or
    /// refuses a login, has a trouble that is not about limits.
    async fn options(&mut self, op: Op, args: Args) -> Result<Option<Arc<(Op, Answer)>>, Failure> {
        match self.ask(op, args).await {
            Ok(answer) => Ok(Some(answer)),
            Err(why) if matches!(why.word(), Word::NotSupported | Word::Broken) => Ok(None),
            Err(Failure::Fault(_) | Failure::NotAllowed { .. }) => Ok(None),
            Err(why) => Err(why),
        }
    }

    async fn lens(&mut self, number: u32) -> Result<Lens, Failure> {
        let answer = self.ask(Op::GetVideoSources, Args::none()).await?;
        Ok(lens(&lenses(&answer.1), number)?.clone())
    }

    async fn profiles(&mut self) -> Result<Vec<Profile>, Failure> {
        let answer = self.ask(Op::GetProfiles2, Args::none()).await?;
        Ok(profiles(&answer.1))
    }

    /// The mark of the picture settings of a lens: what its texts and its masks
    /// belong to.
    async fn picture_of(&mut self, number: u32) -> Result<String, Failure> {
        let lens = self.lens(number).await?;
        let profiles = self.profiles().await?;
        profiles
            .iter()
            .filter(|profile| profile.lens.as_ref() == Some(&lens.name))
            .find_map(|profile| profile.picture.clone())
            .ok_or_else(|| {
                Failure::Unasked(Unasked::refused(
                    format!("channel {number}"),
                    "the device lists no picture for this lens",
                ))
            })
    }

    /// Puts an object of the device on this sheet, the first time it is read.
    fn keep(&mut self, key: Key, told_by: Op, was: Option<Element>) -> &Thing {
        self.things.entry(key).or_insert_with(|| Thing {
            told_by,
            is: was.clone(),
            was,
            again: false,
        })
    }

    /// Puts the entries of a list on this sheet, once.
    fn keep_list(
        &mut self,
        op: Op,
        told: &(Op, Answer),
        name: &str,
        key: impl Fn(u32, String) -> Key,
    ) {
        if !self.listed.insert(op) {
            return;
        }
        for (place, entry) in (0..NEW).zip(told.1.each(name)) {
            let mark = entry.attribute("token").unwrap_or("").to_owned();
            self.keep(key(place, mark), told.0, Some(entry.clone()));
        }
    }

    /// Puts an object on this sheet that the device does not have yet.
    fn make(&mut self, key: Key, told_by: Op, is: Element) {
        let thing = Thing {
            told_by,
            was: None,
            is: Some(is),
            again: false,
        };
        self.things.insert(key, thing);
    }

    /// The picture settings of a lens, and what of a list of the device lies
    /// on it: texts and masks name the settings under `by`. In the device's
    /// order, those made here after them.
    async fn on_picture(
        &mut self,
        number: u32,
        by: &str,
    ) -> Result<(String, Vec<(Key, Thing)>), Failure> {
        let picture = self.picture_of(number).await?;
        let all = self.ask(Op::GetVideoSources, Args::none()).await?;
        let all = lenses(&all.1);
        let lens = lens(&all, number)?;
        let pictures: HashSet<String> = self
            .profiles()
            .await?
            .into_iter()
            .filter_map(|profile| profile.picture)
            .collect();
        // Some devices write the mark of the lens where that of the picture
        // belongs. With one lens there is only one it can mean.
        let is_on = |entry: &Element| match entry.said(by) {
            Some(said) if said == picture || said == lens.name => true,
            Some(said) => all.len() == 1 && !pictures.contains(said),
            None => all.len() == 1,
        };
        let is_text = by == "VideoSourceConfigurationToken";
        let entries = self
            .things
            .iter()
            .filter(|(key, _)| match key {
                Key::Text(..) => is_text,
                Key::Mask(..) => !is_text,
                _ => false,
            })
            .filter(|(_, thing)| thing.known().is_some_and(is_on))
            .map(|(key, thing)| (key.clone(), thing.clone()))
            .collect();
        Ok((picture, entries))
    }

    fn thing(&mut self, key: &Key) -> Result<&mut Thing, Failure> {
        self.things.get_mut(key).ok_or_else(|| {
            Failure::Unasked(Unasked::refused("this setting", "was not read before"))
        })
    }

    /// The object as the sheet has it now, for changing.
    fn is(&mut self, key: &Key) -> Result<&mut Element, Failure> {
        self.thing(key)?.is.as_mut().ok_or_else(|| {
            Failure::Unasked(Unasked::refused("this setting", "is not on the device"))
        })
    }
}

/// Which entry a target means: the one with the mark, else the one in the
/// place, else the one that was made here for it. One that was taken away on
/// this sheet keeps its place, so that two changes made one after the other
/// mean the entries a person saw.
fn chosen<'k>(entries: &'k [(Key, Thing)], to: &Target, new: u32) -> Option<&'k (Key, Thing)> {
    let place = |entry: &(Key, Thing)| entry.0.entry().map(|(place, _)| place);
    match &to.mark {
        Some(mark) => entries
            .iter()
            .find(|(key, _)| key.entry().is_some_and(|(_, known)| known == mark)),
        None => entries
            .iter()
            .filter(|entry| place(entry).is_some_and(|place| place < NEW))
            .nth(to.slot as usize)
            .or_else(|| entries.iter().find(|entry| place(entry) == Some(new))),
    }
}

/// A place for an entry that is made here: one for each lens and slot.
fn new_place(to: &Target, more: u32) -> u32 {
    NEW + to.channel.min(1024) * 1000 + (more + to.slot).min(999)
}

/// Writes one of the standard's requests for a change.
fn change(op: Op, args: Args) -> Result<Request, Unasked> {
    let request = question(op, &args, Purpose::Change, None)?;
    // The mark for a sign that could not be read. An object goes back whole, and
    // this one would go back with a name in it that somebody has to type anew.
    if request.shown().contains('\u{fffd}') {
        return Err(Unasked::refused(
            op.name(),
            "would write over a text that the device sent in a code nobody can read here: it \
             would not go back as it was",
        ));
    }
    Ok(request)
}

/// The operation of the media service that told a thing.
fn beside(told_by: Op, op: Op) -> Op {
    if op.service() == told_by.service() {
        op
    } else {
        op.twin().unwrap_or(op)
    }
}
