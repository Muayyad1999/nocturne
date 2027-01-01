//! What a device tells by itself: the pull point that is asked for news, and
//! what the news mean.
//!
//! The device is asked and holds its answer until something happens, so
//! nothing has to listen on this side. A pull point lives for a while only,
//! counted here on the stopwatch: the two moments a device writes into its
//! answers are good for their difference and for nothing else.

use std::collections::BTreeMap;
use std::time::Duration;

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::address::Address;
use crate::answer::Answer;
use crate::ask::{Args, Reference, question};
use crate::clock::{read_moment, truth};
use crate::contact::{Door, place};
use crate::failure::Failure;
use crate::fault::{Fault, Kind};
use crate::media::{Lens, Profile};
use crate::op::{Op, Purpose};
use crate::session::Device;
use crate::xml::{self, Element};

/// How long a pull point is asked to live. Long enough that one that is heard
/// from every ten seconds is hardly ever renewed, which some cameras punish;
/// short enough that one nobody ended is gone in two minutes: a camera has
/// room for a handful and keeps them through our crash.
const LASTS: Duration = Duration::from_secs(120);
/// How long one question may be held. Whoever waits twenty seconds without a
/// word takes the line for dead, so a quiet camera has to speak before that.
const WAIT: Duration = Duration::from_secs(10);
/// What has to be left of a pull point after the longest wait.
const SPARE: Duration = Duration::from_secs(10);
/// The longest life that is believed. Beyond it a device has mixed up its
/// zone, and renewing too early costs nothing.
const BELIEVED: Duration = Duration::from_secs(3600);
/// How many messages are taken at once. The rest waits for the next question.
const MOST: u32 = 100;
/// The most of a value that is kept beside an event.
const MAX_VALUE: usize = 200;

/// What happened, as far as this program has a word for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum What {
    Motion,
    Person,
    Vehicle,
    /// Somebody crossed a line that was drawn.
    Line,
    /// Somebody is inside an area that was drawn.
    Zone,
    Covered,
    Turned,
    NoSignal,
    Input,
    Sound,
    NoDisk,
    DiskFailed,
    DiskFull,
    LoginRefused,
    LinkLost,
    AddressTwice,
}

impl What {
    /// `true` for what happens in front of a lens, and not in the device.
    fn is_seen(self) -> bool {
        !matches!(
            self,
            What::Input
                | What::NoDisk
                | What::DiskFailed
                | What::DiskFull
                | What::LoginRefused
                | What::LinkLost
                | What::AddressTwice
        )
    }
}

/// The topics of the standard this program has a word for, and the value that
/// carries the yes or no. Three of them mean movement: every device speaks one
/// of the three, and which one cannot be told beforehand.
const TOPICS: &[(&str, What, &str)] = &[
    ("VideoSource/MotionAlarm", What::Motion, "State"),
    (
        "RuleEngine/CellMotionDetector/Motion",
        What::Motion,
        "IsMotion",
    ),
    (
        "RuleEngine/MotionRegionDetector/Motion",
        What::Motion,
        "State",
    ),
    ("RuleEngine/LineDetector/Crossed", What::Line, "State"),
    (
        "RuleEngine/FieldDetector/ObjectsInside",
        What::Zone,
        "IsInside",
    ),
    // The last part says which service noticed it.
    ("VideoSource/ImageTooDark/*", What::Covered, "State"),
    ("VideoSource/GlobalSceneChange/*", What::Turned, "State"),
    ("VideoSource/SignalLoss", What::NoSignal, "State"),
    (
        "AudioAnalytics/Audio/DetectedSound",
        What::Sound,
        "IsSoundDetected",
    ),
    ("Device/Trigger/DigitalInput", What::Input, "LogicalState"),
    (
        "Device/HardwareFailure/StorageFailure",
        What::DiskFailed,
        "Failed",
    ),
    (
        "Device/SecurityPolicy/AuthFailed",
        What::LoginRefused,
        "State",
    ),
];
/// What was recognised stands in a list and not in the topic.
const OBJECTS: &str = "RuleEngine/ObjectDetection/Object";
/// The words of the standard for what is neither a person nor a vehicle.
const OTHERS: [&str; 3] = ["Animal", "LicensePlate", "Barcode"];
const RELAY: &str = "Device/Trigger/Relay";

/// A maker's own topics in our words: what a device type's file says on top of
/// the topics of the standard.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Names(BTreeMap<String, What>);

impl Names {
    /// The topics of the standard and no others.
    pub fn standard() -> Names {
        Names::default()
    }

    /// One more, written with or without its prefixes:
    /// `RuleEngine/MyRuleDetector/PeopleDetect`.
    pub fn with(mut self, topic: &str, what: What) -> Names {
        self.0.insert(plain(topic), what);
        self
    }

    fn find(&self, topic: &str) -> Option<(What, &'static str)> {
        if let Some(what) = self.0.get(topic) {
            return Some((*what, "State"));
        }
        TOPICS
            .iter()
            .find(|(known, ..)| match known.strip_suffix("/*") {
                Some(start) => topic
                    .strip_prefix(start)
                    .is_some_and(|rest| rest.is_empty() || rest.starts_with('/')),
                None => topic == *known,
            })
            .map(|(_, what, value)| (*what, *value))
    }
}

/// A topic without what differs from device to device: prefixes, space around
/// it, a slash or a `//.` at its end.
fn plain(topic: &str) -> String {
    topic
        .split('/')
        .map(|part| part.rsplit(':').next().unwrap_or(part).trim())
        .filter(|part| !part.is_empty() && *part != ".")
        .collect::<Vec<_>>()
        .join("/")
}

/// One thing a device told.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Event {
    /// Our word. `None` where there is none: then the device's own is shown,
    /// and nothing is ever left out.
    pub what: Option<What>,
    /// The device's own word for it, as it wrote it.
    pub theirs: String,
    /// It began, it ended; `None` for what is over in the moment it happens.
    pub state: Option<bool>,
    /// `true` when this tells how things stood when listening began, and not
    /// that something has just happened.
    pub standing: bool,
    /// By the camera's own clock, `None` where it wrote no moment.
    pub at: Option<DateTime<Utc>>,
    /// Where: marks of lenses, rules, inputs.
    pub source: BTreeMap<String, String>,
    /// Everything else it said about it.
    pub data: BTreeMap<String, String>,
}

impl Event {
    /// The relay this is about, and whether it is on. The standard has no
    /// question for that: whoever wants to know has to have listened.
    pub fn relay(&self) -> Option<(&str, bool)> {
        if plain(&self.theirs) != RELAY {
            return None;
        }
        Some((self.source.get("RelayToken")?, self.state?))
    }
}

/// What a device said since it was asked last.
#[derive(Clone, Debug, PartialEq)]
pub struct Heard {
    /// When the answer came, by our clock.
    pub at: DateTime<Utc>,
    pub events: Vec<Event>,
}

/// Every event in an answer, in the device's order. A message that cannot be
/// read is left out, and the others are as good as before.
pub(crate) fn events(answer: &Element, names: &Names) -> Vec<Event> {
    answer
        .each("NotificationMessage")
        .flat_map(|message| event(message, names))
        .collect()
}

impl Event {
    /// With stars where the device wrote one of our secrets into what it tells.
    /// The marks in `source` stay: they are compared and not shown as words.
    pub(crate) fn cleaned(mut self, answer: &Answer) -> Event {
        for value in self.data.values_mut() {
            *value = answer.without_secrets(value);
        }
        self
    }
}

pub(crate) fn event(message: &Element, names: &Names) -> Vec<Event> {
    let Some(theirs) = message.said("Topic") else {
        return Vec::new();
    };
    // One message inside the other; some devices leave the outer one away.
    let Some(told) = message.child("Message") else {
        return Vec::new();
    };
    let told = told.child("Message").unwrap_or(told);
    let items = |part: &str| -> BTreeMap<String, String> {
        told.each(part)
            .flat_map(|part| part.each("SimpleItem"))
            .filter_map(|item| {
                Some((
                    xml::cut(item.attribute("Name")?, MAX_VALUE),
                    xml::cut(item.attribute("Value")?, MAX_VALUE),
                ))
            })
            .collect()
    };
    let mut source = items("Source");
    source.extend(items("Key"));
    let data = items("Data");
    let becomes = told.attribute("PropertyOperation").unwrap_or("");
    let topic = plain(theirs);
    let found = names.find(&topic);
    let gone = becomes.eq_ignore_ascii_case("Deleted");
    let base = Event {
        what: found.map(|(what, _)| what),
        theirs: xml::cut(theirs, MAX_VALUE),
        // What no longer exists is no longer so.
        state: if gone {
            Some(false)
        } else {
            state(&data, found.map_or("State", |(_, value)| value))
        },
        standing: becomes.eq_ignore_ascii_case("Initialized"),
        at: told.attribute("UtcTime").and_then(read_moment),
        source,
        data,
    };
    if topic != OBJECTS {
        return vec![base];
    }
    // One message about everything in sight: what is not in its list is not
    // there any more.
    let classes = base.data.get("ClassTypes").map_or("", String::as_str);
    let sees = |known: &[&str]| {
        classes
            .split([' ', ','])
            .any(|class| known.iter().any(|known| class.eq_ignore_ascii_case(known)))
    };
    let person = sees(&["Human", "Person", "HumanFace", "Face"]);
    let vehicle = sees(&["Vehicle", "Vehical", "Car", "Truck", "Bus", "Bike"]);
    let others = || {
        classes
            .split([' ', ','])
            .all(|class| class.is_empty() || OTHERS.iter().any(|o| class.eq_ignore_ascii_case(o)))
    };
    // A word nobody knows may be this maker's word for a person.
    if !person && !vehicle && !gone && !others() {
        return vec![base];
    }
    // Something else is in sight, and it took the place of who was there.
    let other = (!person && !vehicle && !gone && !classes.trim().is_empty()).then(|| base.clone());
    let both = [(What::Person, person), (What::Vehicle, vehicle)];
    let both = both.into_iter().map(|(what, seen)| Event {
        what: Some(what),
        state: Some(seen && !gone),
        ..base.clone()
    });
    other.into_iter().chain(both).collect()
}

/// The yes or the no in a message: the value the standard names for this
/// topic, or one that is named like a yes or a no. Never just any value: an
/// object with the number 1 is not a "yes".
fn state(data: &BTreeMap<String, String>, value: &str) -> Option<bool> {
    let read = |text: &String| match text.trim().to_ascii_lowercase().as_str() {
        "active" => Some(true),
        "inactive" => Some(false),
        _ => truth(text),
    };
    if let Some(said) = data.get(value).and_then(read) {
        return Some(said);
    }
    data.iter()
        .filter(|(name, _)| {
            let question = name
                .strip_prefix("Is")
                .is_some_and(|rest| rest.starts_with(|c: char| c.is_ascii_uppercase()));
            question || matches!(&***name, "State" | "LogicalState" | "Failed" | "Critical")
        })
        .find_map(|(_, text)| read(text))
}

/// The marks a device uses for its lenses, and the numbers we gave them.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Marks {
    lenses: BTreeMap<String, u32>,
    pictures: BTreeMap<String, u32>,
}

impl Marks {
    pub fn new(lenses: &[Lens], profiles: &[Profile]) -> Marks {
        let lenses: BTreeMap<String, u32> = lenses
            .iter()
            .map(|lens| (lens.name.clone(), lens.number))
            .collect();
        let pictures = profiles
            .iter()
            .filter_map(|profile| {
                let number = lenses.get(profile.lens.as_ref()?)?;
                Some((profile.picture.clone()?, *number))
            })
            .collect();
        Marks { lenses, pictures }
    }

    /// The lens an event is about. `None` when the device did not say and has
    /// more than one, and for what has nothing to do with a lens.
    pub fn channel(&self, event: &Event) -> Option<u32> {
        // The same mark may mean a lens in one place and the settings of a
        // picture in another, so the name beside it decides who is asked first.
        let of_picture = |mark: &String| self.pictures.get(mark);
        let of_lens = |mark: &String| self.lenses.get(mark);
        for name in ["VideoSourceConfigurationToken", "VideoSourceConfiguration"] {
            if let Some(mark) = event.source.get(name)
                && let Some(number) = of_picture(mark).or_else(|| of_lens(mark))
            {
                return Some(*number);
            }
        }
        for name in ["VideoSourceToken", "VideoSource", "Source"] {
            if let Some(mark) = event.source.get(name)
                && let Some(number) = of_lens(mark).or_else(|| of_picture(mark))
            {
                return Some(*number);
            }
        }
        let seen = event.what.is_some_and(What::is_seen);
        match (seen, self.lenses.len()) {
            (true, 1) => self.lenses.values().next().copied(),
            _ => None,
        }
    }
}

/// A pull point of ours on a device.
///
/// One for each device and for the whole program: there is room for a handful,
/// and somebody else may want one too. It is ended with [`Device::hang_up`].
pub struct Listening {
    to: Address,
    reference: Reference,
    kept: String,
    /// By the stopwatch.
    ends: Duration,
    /// `false` once the device said that it cannot: then asking keeps it alive.
    renews: bool,
    /// The last question went unanswered, so something may have been missed.
    shaken: bool,
    over: bool,
    /// Since when it listens, by our clock.
    pub since: DateTime<Utc>,
    /// When the device answered last. Between this and the `since` of the next
    /// pull point nobody listened, which is not the same as nothing happened.
    pub last: DateTime<Utc>,
}

impl Listening {
    /// `true` when the device has forgotten it: only a new one helps.
    pub fn is_over(&self) -> bool {
        self.over
    }

    /// Where it is, to be kept: a program that broke off without ending it can
    /// do so after its next start, before the device runs out of room. It holds
    /// no login, also where the device wrote one into the address.
    pub fn kept(&self) -> String {
        self.kept.clone()
    }
}

fn kept(reference: &Reference, answer: &Answer) -> String {
    let address = match Address::read(&reference.address) {
        Some(address) if address.had_login() => address.open(),
        _ => reference.address.clone(),
    };
    let mut kept = Element::new("", "PullPoint").with_attribute("at", address);
    for parameter in &reference.parameters {
        kept.push(parameter.clone());
    }
    answer.without_secrets(&xml::write(&kept))
}

/// How long something still lives: the difference of two moments of the
/// device's own clock. Nothing when that makes no sense.
fn lives(answer: &Element) -> Option<Duration> {
    let moment = |name: &str| answer.said(name).and_then(read_moment);
    let left = (moment("TerminationTime")? - moment("CurrentTime")?)
        .to_std()
        .ok()?;
    (!left.is_zero()).then(|| left.min(BELIEVED))
}

impl Device {
    /// Begins to listen. The first answer tells how everything stands.
    ///
    /// Asked last, after everything a screen waits for: some cameras are slow
    /// for seconds after it. What the device says about having events is not
    /// looked at, because devices that say no have been seen doing it.
    pub async fn listen(&self) -> Result<Listening, Failure> {
        let args = Args::none().lasting("lasts_s", LASTS);
        let answer = self.answer(Op::PullPoint, args, Purpose::Read).await?;
        let now = self.call().now();
        let reference = answer
            .child("SubscriptionReference")
            .ok_or_else(|| broken("it names no address to listen at"))?;
        let reference = Reference {
            address: reference
                .said("Address")
                .ok_or_else(|| broken("it names no address to listen at"))?
                .to_owned(),
            parameters: reference
                .child("ReferenceParameters")
                .map(|all| all.elements().cloned().collect())
                .unwrap_or_default(),
        };
        Ok(Listening {
            to: self.pull_point(&reference.address)?,
            kept: kept(&reference, &answer),
            reference,
            ends: now.steady + lives(&answer).unwrap_or(LASTS),
            renews: true,
            shaken: false,
            over: false,
            since: now.utc,
            last: now.utc,
        })
    }

    /// Waits for news, ten seconds at most, and renews the pull point before
    /// it ends. Nothing new is an answer too, with no event in it.
    ///
    /// After an error the same may be tried again, a little later each time,
    /// as long as the pull point [is not over](Listening::is_over): the next
    /// question then also has the device say again how everything stands.
    pub async fn hear(&self, listening: &mut Listening, names: &Names) -> Result<Heard, Failure> {
        let heard = self.pull(listening, names).await;
        match &heard {
            Ok(heard) => {
                listening.shaken = false;
                listening.last = heard.at;
            }
            Err(_) => {
                listening.shaken = true;
                // It was not renewed in its time, so the device has let it go.
                // Not every one says so: one that was started anew has never
                // heard of it, and some answer that with a bare 500, for ever.
                listening.over |= self.call().now().steady >= listening.ends;
            }
        }
        heard
    }

    async fn pull(&self, listening: &mut Listening, names: &Names) -> Result<Heard, Failure> {
        let left = |listening: &Listening| listening.ends.saturating_sub(self.call().now().steady);
        if listening.renews && (listening.shaken || left(listening) < WAIT + SPARE) {
            self.renew(listening).await?;
        }
        if listening.shaken {
            // What a device does not say again it has not forgotten: a no here
            // is no reason to stop listening.
            match self
                .at_pull_point(listening, Op::SyncPullPoint, Args::none())
                .await
            {
                Err(failure @ Failure::NoAnswer(_)) => return Err(failure),
                _ => listening.shaken = false,
            }
        }
        // A device that gives less than it was asked for is asked again in
        // time, whatever it gives.
        let wait = WAIT.min(left(listening) / 2).max(Duration::from_secs(1));
        let args = Args::none().lasting("wait_s", wait).with("most", MOST);
        let answer = self.at_pull_point(listening, Op::PullMessages, args).await;
        let now = self.call().now();
        let answer = answer.inspect_err(|failure| {
            // Without a way to renew there is no second opinion.
            if !listening.renews && is_no(failure) {
                listening.over = true;
            }
        })?;
        listening.ends = match lives(&answer) {
            Some(left) => now.steady + left,
            // By the standard every question keeps it alive for its own time.
            None => listening.ends.max(now.steady + wait),
        };
        Ok(Heard {
            at: now.utc,
            events: events(&answer, names)
                .into_iter()
                .map(|event| event.cleaned(&answer))
                .collect(),
        })
    }

    async fn renew(&self, listening: &mut Listening) -> Result<(), Failure> {
        let args = Args::none().lasting("lasts_s", LASTS);
        match self.at_pull_point(listening, Op::Renew, args).await {
            Ok(answer) => {
                listening.ends = self.call().now().steady + lives(&answer).unwrap_or(LASTS);
                Ok(())
            }
            // It may live on by being asked, as the standard has it. Whether it
            // does, the next question tells.
            Err(failure) if is_no(&failure) => {
                listening.renews = false;
                Ok(())
            }
            Err(failure) => Err(failure),
        }
    }

    /// Ends a pull point, so that the next one finds room.
    pub async fn hang_up(&self, listening: &Listening) -> Result<(), Failure> {
        self.at_pull_point(listening, Op::Unsubscribe, Args::none())
            .await
            .map(drop)
    }

    /// Ends one that was left behind, by what [`Listening::kept`] gave. Most
    /// have ended by themselves since, and the device says so.
    pub async fn hang_up_old(&self, kept: &str) -> Result<(), Failure> {
        let unreadable = || broken("what was kept of it cannot be read");
        let kept = xml::read(kept.as_bytes()).map_err(|_| unreadable())?;
        let reference = Reference {
            address: kept.attribute("at").ok_or_else(unreadable)?.to_owned(),
            parameters: kept.elements().cloned().collect(),
        };
        let to = self.pull_point(&reference.address)?;
        let request = question(Op::Unsubscribe, &Args::none(), Purpose::Read, None)?;
        self.send_to(&to, &request.addressed(reference))
            .await
            .map(drop)
    }

    async fn at_pull_point(
        &self,
        listening: &Listening,
        op: Op,
        args: Args,
    ) -> Result<Answer, Failure> {
        let request = question(op, &args, Purpose::Read, None)?;
        self.send_to(
            &listening.to,
            &request.addressed(listening.reference.clone()),
        )
        .await
    }

    /// Where a pull point is asked. Its host is compared and not used, like
    /// that of every service; its port only where it is not the one the device
    /// believes everybody comes through.
    fn pull_point(&self, address: &str) -> Result<Address, Failure> {
        let reached = self.call().reached();
        let address =
            Address::read(address).ok_or_else(|| broken("it names an address nobody can read"))?;
        if !address.is_own(&reached) {
            return Err(Failure::Elsewhere(address.elsewhere(&reached)));
        }
        let there = Door::of(&address);
        let usual = self.contact().door.unwrap_or(Door {
            tls: reached.tls,
            port: reached.port,
        });
        let door = (there != usual).then_some(there);
        place(&reached, address.path(), door)
    }
}

/// `true` when the device answered, clearly, that it does not know this.
fn is_no(failure: &Failure) -> bool {
    matches!(failure, Failure::Fault(fault) if matches!(fault.kind, Kind::Refused | Kind::NotSupported))
}

fn broken(why: &str) -> Failure {
    Failure::Fault(Fault::broken(why))
}
