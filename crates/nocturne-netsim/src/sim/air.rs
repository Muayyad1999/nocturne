//! The lab's air: what a radio hears besides the lab's own radios, and what a
//! link's signal is worth against it (`docs/dev/spec-netsim.md`, *The air*).
//!
//! `LabSpec.rf` states the sources. Whether one of them transmits in a given
//! second is a pure function of the lab's seed, the source and that second, so
//! nothing here is kept up to date by a tick: whoever needs the noise asks for
//! the second it needs it in. What follows from many seconds in a row, a link
//! that will drop or a search that will find, is read ahead and put in the
//! world's queue at its own instant.

use std::collections::BTreeMap;
use std::sync::Arc;

use crate::air_tables::{LEAK_CDB, SHARE_CDB, modulation, quiet_cdbm, rate_tenths};
use crate::api::{Fault, FaultId, LabError, NodeId, RfBusy, RfSource, SimTime};
use crate::catalog::Role;
use crate::device::radio::{Span, plain_word};
use crate::sim::World;
use crate::util::mac::Mac;
use crate::util::rng;

const SECOND: u64 = 1_000_000;
/// Keeps the air's dice apart from every other use of the lab's seed.
const SALT: u64 = 0x5246_4149;
/// Shares are kept in ten-thousandths: no float decides who transmits.
const WHOLE: u32 = 10_000;
const HOURS_IN_A_WEEK: usize = 168;
/// How long a link may carry nothing before it drops.
const DROPS_AFTER: u64 = 10 * SECOND;
/// How far ahead a link's seconds are read at a time, and how many of a
/// search's looks. Past that the world looks again: an air that will never
/// change its mind must not be searched for ever.
const AHEAD: u64 = 1024 * SECOND;
const LOOKS_AHEAD: u64 = 1024;
/// A scan lists what it decodes above this.
pub(crate) const DECODES_ABOVE_CDBM: i64 = -9000;
/// More than any mast hears, and few enough to work through every time.
const MAX_SOURCES: usize = 4096;

/// Hundredths of a dB to whole dB, rounded half up.
pub(crate) fn whole_db(cdb: i64) -> i64 {
    (cdb + 50).div_euclid(100)
}

// ----------------------------------------------------------------- a second

/// One second of a lab's air: everything that is on or off in it follows from
/// this and from the source.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Second {
    seed: u64,
    number: u64,
}

impl Second {
    /// The second `now` lies in.
    pub(crate) fn at(seed: u64, now: SimTime) -> Second {
        Second {
            seed,
            number: now / SECOND,
        }
    }

    /// The second that was under way until `now`: what a listener or a counter
    /// that is read at `now` has been in.
    pub(crate) fn until(seed: u64, now: SimTime) -> Second {
        Second::at(seed, now.saturating_sub(1))
    }

    fn hour_of_the_week(self) -> usize {
        (self.number / 3600) as usize % HOURS_IN_A_WEEK
    }
}

// --------------------------------------------------------------- the sources

/// The share of the seconds a source transmits in, in ten-thousandths.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Busy {
    Constant(u32),
    Weekly(Arc<[u32]>),
}

impl Busy {
    fn shares(&self) -> &[u32] {
        match self {
            Busy::Constant(share) => std::slice::from_ref(share),
            Busy::Weekly(hours) => hours,
        }
    }

    fn share(&self, at: Second) -> u32 {
        match self {
            Busy::Constant(share) => *share,
            Busy::Weekly(hours) => hours.get(at.hour_of_the_week()).copied().unwrap_or(0),
        }
    }

    /// Is there a second in which it could transmit?
    fn ever(&self) -> bool {
        self.shares().iter().any(|share| *share > 0)
    }

    /// Does it transmit in every second there is?
    fn always(&self) -> bool {
        self.shares().iter().all(|share| *share >= WHOLE)
    }
}

/// One transmitter as one radio hears it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Source {
    pub(crate) address: Mac,
    pub(crate) ssid: String,
    pub(crate) name: String,
    /// The 20 MHz channel a scan finds it on.
    pub(crate) control_mhz: u32,
    pub(crate) width_mhz: u32,
    pub(crate) level_cdb: i64,
    pub(crate) decodable: bool,
    span: Span,
    penalty_cdb: i64,
    busy: Busy,
}

/// What a source is called where the lab does not say.
struct Identity {
    address: Mac,
    name: String,
}

impl Identity {
    /// By its place in the lab's list, from 1.
    fn listed(place: usize) -> Identity {
        Identity {
            address: Mac([0x02, 0x00, 0x5e, 0x20, (place >> 8) as u8, place as u8]),
            name: format!("nb-{place}"),
        }
    }

    /// By the fault that brought it.
    fn injected(fault: FaultId) -> Identity {
        let [a, b, c, d] = fault.to_be_bytes();
        Identity {
            address: Mac([0x02, 0x5e, a, b, c, d]),
            name: format!("fault-{fault}"),
        }
    }
}

const DEFAULT_SSID: &str = "NEIGHBOR";

fn within(value: f64, low: f64, high: f64) -> bool {
    value.is_finite() && (low..=high).contains(&value)
}

fn hundredths(db: f64) -> i64 {
    (db * 100.0).round() as i64
}

fn share(value: f64) -> Result<u32, String> {
    if !within(value, 0.0, 1.0) {
        return Err(format!("a busy share is 0 to 1, not {value}"));
    }
    Ok((value * f64::from(WHOLE)).round() as u32)
}

/// A source ready to be heard, or why it cannot be one.
fn compile(source: &RfSource, own: Identity) -> Result<Source, String> {
    let (centre, width) = (source.centre_mhz, source.width_mhz);
    if !(1000..=100_000).contains(&centre) {
        return Err(format!("a centre is 1000 to 100000 MHz, not {centre}"));
    }
    if !matches!(width, 5 | 10 | 20 | 40 | 80 | 160) {
        return Err(format!(
            "a channel is 5, 10, 20, 40, 80 or 160 MHz wide, not {width}"
        ));
    }
    if !within(source.level_dbm, -120.0, 0.0) {
        return Err(format!(
            "a level is -120 to 0 dBm, not {}",
            source.level_dbm
        ));
    }
    if source.decodable && width < 20 {
        return Err(format!(
            "a scan cannot decode a {width} MHz channel: `decodable` has to be false"
        ));
    }
    let penalty = source.penalty.unwrap_or(0.0);
    if !within(penalty, 0.0, 60.0) {
        return Err(format!("a penalty is 0 to 60 dB, not {penalty}"));
    }
    let busy = match &source.busy {
        RfBusy::Constant(value) => Busy::Constant(share(*value)?),
        RfBusy::Weekly(hours) => {
            if hours.len() != HOURS_IN_A_WEEK {
                return Err(format!(
                    "a week has {HOURS_IN_A_WEEK} hours, not {}",
                    hours.len()
                ));
            }
            let shares: Result<Vec<u32>, String> = hours.iter().map(|hour| share(*hour)).collect();
            Busy::Weekly(shares?.into())
        }
    };
    let span = Span::around(i64::from(centre), width);
    let control_mhz = match source.control_mhz {
        None if width <= 20 => centre,
        None => centre - width / 2 + 10,
        Some(control) => {
            let row = Span::row(control);
            let inside = row.lo >= span.lo && row.hi <= span.hi;
            // In whole pieces of 20 MHz from the channel's lower edge, which
            // `Span` counts in halves of a MHz.
            if !inside || (row.lo - span.lo) % 40 != 0 {
                return Err(format!(
                    "{control} is not a 20 MHz channel of a {width} MHz channel around {centre}"
                ));
            }
            control
        }
    };
    let address = match &source.address {
        None => own.address,
        Some(text) => Mac::parse(text)
            .filter(|mac| !mac.is_multicast() && *mac != Mac::ZERO)
            .ok_or_else(|| format!("\"{text}\" is not the MAC address of a transmitter"))?,
    };
    let word = |what: &str, given: &Option<String>, own: &str| match given {
        None => Ok(own.to_string()),
        Some(text) if plain_word(text, 32) => Ok(text.clone()),
        Some(text) => Err(format!(
            "\"{text}\" is not a {what} a scan can print: up to 32 letters, digits, dots, dashes and underscores"
        )),
    };
    Ok(Source {
        address,
        ssid: word("network name", &source.ssid, DEFAULT_SSID)?,
        name: word("name", &source.name, &own.name)?,
        control_mhz,
        width_mhz: width,
        level_cdb: hundredths(source.level_dbm),
        decodable: source.decodable,
        span,
        penalty_cdb: hundredths(penalty),
        busy,
    })
}

/// The sources of a lab: as they were given, and as each radio hears them.
#[derive(Clone, Debug, Default)]
pub(crate) struct Air {
    /// `LabSpec.rf`, with the node by id: its name may change.
    listed: Vec<(NodeId, RfSource)>,
    /// The listed sources and those of the faults that stand, by node.
    heard: BTreeMap<NodeId, Vec<Source>>,
}

impl World {
    /// The node a source is heard at: a lab radio, or an error that says why not.
    fn listener(&self, name: &str) -> Result<NodeId, LabError> {
        let id = self
            .node_by_name(name)
            .ok_or_else(|| LabError::UnknownNodeName(name.to_string()))?;
        if self.nodes.get(&id).is_some_and(|n| n.role() == Role::Radio) {
            Ok(id)
        } else {
            Err(LabError::InvalidSpec(format!(
                "{name} has no radio to hear a source with"
            )))
        }
    }

    /// The sources of the lab's air as they were given, each with its node's
    /// present name.
    pub(crate) fn rf_sources(&self) -> Vec<RfSource> {
        self.air
            .listed
            .iter()
            .filter_map(|(node, source)| {
                Some(RfSource {
                    node: self.nodes.get(node)?.name.clone(),
                    ..source.clone()
                })
            })
            .collect()
    }

    /// Replace the sources of the lab's air, all of them or none.
    pub(crate) fn set_rf_sources(&mut self, sources: Vec<RfSource>) -> Result<(), LabError> {
        if sources.len() > MAX_SOURCES {
            return Err(LabError::InvalidSpec(format!(
                "a lab's air holds up to {MAX_SOURCES} sources, not {}",
                sources.len()
            )));
        }
        let mut listed: Vec<(NodeId, RfSource)> = Vec::new();
        let mut places: BTreeMap<(NodeId, Mac), usize> = BTreeMap::new();
        for (index, source) in sources.into_iter().enumerate() {
            let place = index + 1;
            let node = self.listener(&source.node)?;
            let wrong = |reason: String| {
                LabError::InvalidSpec(format!("source {place} of the air: {reason}"))
            };
            let compiled = compile(&source, Identity::listed(place)).map_err(wrong)?;
            if let Some(other) = places.insert((node, compiled.address), place) {
                return Err(wrong(format!(
                    "{} hears {} already, as source {other}",
                    source.node,
                    compiled.address.colon()
                )));
            }
            listed.push((node, source));
        }
        self.air = Arc::new(Air {
            listed,
            heard: BTreeMap::new(),
        });
        self.refresh_air();
        Ok(())
    }

    /// A node is gone, and what was heard at it. A source further down the
    /// list keeps the address and the name its place gave it: when it
    /// transmits follows from its address, and removing a mast must not change
    /// what the others hear.
    pub(crate) fn forget_listener(&mut self, gone: NodeId) {
        if !self.air.listed.iter().any(|(node, _)| *node == gone) {
            return;
        }
        let mut air = Air::clone(&self.air);
        let mut removed = false;
        let mut place = 0;
        air.listed.retain_mut(|(node, source)| {
            place += 1;
            if *node == gone {
                removed = true;
                return false;
            }
            if removed {
                let own = Identity::listed(place);
                source.address.get_or_insert_with(|| own.address.colon());
                source.name.get_or_insert(own.name);
            }
            true
        });
        self.air = Arc::new(air);
        self.refresh_air();
    }

    /// Can this be injected as an interferer?
    pub(crate) fn check_interferer(&self, source: &RfSource) -> Result<(), LabError> {
        self.listener(&source.node)?;
        compile(source, Identity::injected(self.next_fault))
            .map(|_| ())
            .map_err(|reason| LabError::InvalidSpec(format!("the interferer: {reason}")))
    }

    /// Put together what every radio hears: the listed sources, and the
    /// interferers of the faults that stand. An interferer with the node and
    /// the address of a source that is there takes its place.
    pub(crate) fn refresh_air(&mut self) {
        let mut heard: BTreeMap<NodeId, Vec<Source>> = BTreeMap::new();
        for (index, (node, source)) in self.air.listed.iter().enumerate() {
            if let Ok(source) = compile(source, Identity::listed(index + 1)) {
                heard.entry(*node).or_default().push(source);
            }
        }
        for (id, fault) in &self.faults {
            let Fault::Interferer { source } = fault else {
                continue;
            };
            let (Ok(node), Ok(source)) = (
                self.listener(&source.node),
                compile(source, Identity::injected(*id)),
            ) else {
                continue;
            };
            let there = heard.entry(node).or_default();
            match there.iter_mut().find(|s| s.address == source.address) {
                Some(same) => *same = source,
                None => there.push(source),
            }
        }
        // What a radio reads of its air changed with the air.
        self.changed
            .extend(self.air.heard.keys().chain(heard.keys()).copied());
        self.air = Arc::new(Air {
            listed: self.air.listed.clone(),
            heard,
        });
    }

    /// What a radio hears on a channel of this width besides its own link.
    /// `except`: a source that is being listened to and is not its own noise.
    pub(crate) fn ear(&self, node: NodeId, span: Span, width: u32, except: Option<Mac>) -> Ear {
        Ear {
            quiet_cdb: quiet_cdbm(width),
            voices: self
                .sources_at(node)
                .iter()
                .filter(|source| Some(source.address) != except)
                .filter_map(|source| Voice::of(source, span, quiet_cdbm(width)))
                .collect(),
        }
    }

    pub(crate) fn sources_at(&self, node: NodeId) -> &[Source] {
        self.air.heard.get(&node).map_or(&[], Vec::as_slice)
    }
}

// ------------------------------------------------------- what a receiver hears

/// One source as it counts in one receiver's channel.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Voice {
    /// Received inside the channel.
    level_cdb: i64,
    penalty_cdb: i64,
    address: Mac,
    busy: Busy,
}

/// What is taken off a transmitter on `source` when it is received on
/// `channel`: by the share of it that lies inside, or, when none does, by the
/// gap between the two. `None` when it is too far off to be heard.
fn reduction_cdb(source: Span, channel: Span) -> Option<i64> {
    let inside = source.hi.min(channel.hi) - source.lo.max(channel.lo);
    if inside > 0 {
        let width = (source.hi - source.lo).max(1);
        let sixteenths = (inside * 16 + width - 1) / width;
        return usize::try_from(sixteenths - 1)
            .ok()
            .and_then(|index| SHARE_CDB.get(index))
            .copied();
    }
    // Both edges are in halves of a MHz.
    let gap = -inside;
    LEAK_CDB
        .iter()
        .find(|(under, _)| gap < i64::from(*under) * 2)
        .map(|(_, reduction)| *reduction)
}

impl Voice {
    /// `None` for a source this receiver can never be troubled by.
    fn of(source: &Source, channel: Span, quiet_cdb: i64) -> Option<Voice> {
        let level_cdb = source.level_cdb - reduction_cdb(source.span, channel)?;
        let matters = level_cdb > quiet_cdb || source.penalty_cdb > 0;
        (matters && source.busy.ever()).then(|| Voice {
            level_cdb,
            penalty_cdb: source.penalty_cdb,
            address: source.address,
            busy: source.busy.clone(),
        })
    }

    fn transmits(&self, at: Second) -> bool {
        let mut who = [0; 8];
        who[2..].copy_from_slice(&self.address.0);
        let dice = rng::hash(&[at.seed, SALT, u64::from_be_bytes(who), at.number]);
        dice % u64::from(WHOLE) < u64::from(self.busy.share(at))
    }
}

/// Everything a receiver hears on one channel besides the radio it is linked
/// with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Ear {
    quiet_cdb: i64,
    voices: Vec<Voice>,
}

impl Ear {
    /// The noise and the penalty while the sources `on` says are transmitting:
    /// the strongest of them, never their sum, and never under the quiet level.
    fn with(&self, on: impl Fn(&Voice) -> bool) -> (i64, i64) {
        self.voices
            .iter()
            .filter(|voice| on(voice))
            .fold((self.quiet_cdb, 0), |(noise, penalty), voice| {
                (
                    noise.max(voice.level_cdb),
                    penalty.max(voice.penalty_cdb),
                )
            })
    }

    pub(crate) fn noise_cdb(&self, at: Second) -> i64 {
        self.with(|voice| voice.transmits(at)).0
    }
}

/// What one end of a link receives of the other.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Reception {
    pub(crate) signal_cdb: i64,
    pub(crate) width_mhz: u32,
    pub(crate) ear: Ear,
}

impl Reception {
    /// The signal-to-noise a modulation is chosen by: less the penalty, which
    /// no printed figure shows.
    fn worth_cdb(&self, (noise, penalty): (i64, i64)) -> i64 {
        self.signal_cdb - noise - penalty
    }

    pub(crate) fn noise_cdb(&self, at: Second) -> i64 {
        self.ear.noise_cdb(at)
    }

    /// What this direction carries in one second, in tenths of Mbit/s.
    pub(crate) fn rate_tenths(&self, at: Second) -> u64 {
        let heard = self.ear.with(|voice| voice.transmits(at));
        rate_tenths(self.worth_cdb(heard), self.width_mhz)
    }

    /// What it carries while nothing but the link transmits.
    pub(crate) fn quiet_rate_tenths(&self) -> u64 {
        rate_tenths(self.signal_cdb - self.ear.quiet_cdb, self.width_mhz)
    }

    pub(crate) fn carries(&self, at: Second) -> bool {
        self.carries_with(|voice| voice.transmits(at))
    }

    fn carries_with(&self, on: impl Fn(&Voice) -> bool) -> bool {
        modulation(self.worth_cdb(self.ear.with(on))).is_some()
    }
}

/// A link in the air: its two directions, each by who receives it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Path {
    pub(crate) at_station: Reception,
    pub(crate) at_root: Reception,
}

impl Path {
    fn both(&self, holds: impl Fn(&Reception) -> bool) -> bool {
        holds(&self.at_station) && holds(&self.at_root)
    }

    /// A link is a conversation: it carries while both ends understand each
    /// other.
    fn carries(&self, at: Second) -> bool {
        self.both(|end| end.carries(at))
    }

    /// It carries even in a second in which everything that ever transmits
    /// does, so there is no second to look for.
    fn always_carries(&self) -> bool {
        self.both(|end| end.carries_with(|voice| voice.busy.ever()))
    }

    /// It does not carry even while only what never stops transmits.
    fn never_carries(&self) -> bool {
        !self.both(|end| end.carries_with(|voice| voice.busy.always()))
    }
}

// ------------------------------------------------------------- reading ahead

/// What the air holds for a link that is up, read ahead.
#[derive(Clone, Debug)]
pub(crate) struct Watch {
    path: Path,
    /// The instant it was read from, and since when the link had carried
    /// nothing by then.
    from: SimTime,
    low_since: Option<SimTime>,
    /// The instant the link will have carried nothing for ten seconds.
    pub(crate) drops_at: Option<SimTime>,
    /// Nothing drops it before this instant; what comes after is not read yet.
    pub(crate) look_again_at: Option<SimTime>,
}

impl Watch {
    /// A link that has just come up.
    pub(crate) fn new(path: Path, seed: u64, now: SimTime) -> Watch {
        Watch::read(path, None, seed, now)
    }

    pub(crate) fn path(&self) -> &Path {
        &self.path
    }

    /// The same link at `now`, if its air is another by now or the read-ahead
    /// is used up; `None` while this watch still says all there is to say.
    pub(crate) fn renewed(&self, path: &Path, seed: u64, now: SimTime) -> Option<Watch> {
        let used_up = self.look_again_at.is_some_and(|at| at <= now);
        if self.path == *path && !used_up {
            return None;
        }
        Some(Watch::read(
            path.clone(),
            self.low_since_at(seed, now),
            seed,
            now,
        ))
    }

    /// Since when the link has carried nothing at `now`, as this watch's air
    /// had it. Walks back second by second, ten at the most: a link that
    /// carried nothing for longer is not up.
    fn low_since_at(&self, seed: u64, now: SimTime) -> Option<SimTime> {
        let mut low = None;
        let mut until = now;
        while until > self.from {
            let second = Second::until(seed, until);
            if self.path.carries(second) {
                return low;
            }
            until = (second.number * SECOND).max(self.from);
            low = Some(until);
        }
        // It reaches back to where the watch began, or further.
        self.low_since.or(low)
    }

    fn read(path: Path, low_since: Option<SimTime>, seed: u64, now: SimTime) -> Watch {
        let mut watch = Watch {
            path,
            from: now,
            low_since,
            drops_at: None,
            look_again_at: None,
        };
        if watch.path.always_carries() {
            return watch;
        }
        let mut low = low_since;
        let mut at = now;
        while at < now.saturating_add(AHEAD) {
            if watch.path.carries(Second::at(seed, at)) {
                low = None;
            } else {
                low.get_or_insert(at);
            }
            let next = (at / SECOND + 1) * SECOND;
            if let Some(drops_at) = low.map(|since| since + DROPS_AFTER)
                && drops_at <= next
            {
                watch.drops_at = Some(drops_at);
                return watch;
            }
            at = next;
        }
        watch.look_again_at = Some(at);
        watch
    }
}

/// When a search meets a root it can understand.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Look {
    Finds(SimTime),
    /// None of the looks before this one does; it and those after it are not
    /// read yet.
    NotBefore(SimTime),
    /// The air never lets the two understand each other.
    Never,
}

/// A search looks at a root's channel at `first` and then once in every round
/// of its list. The look that finds is the first one from `now` on that falls
/// in a second in which both ends understand each other.
pub(crate) fn look(path: &Path, seed: u64, first: SimTime, every: u64, now: SimTime) -> Look {
    let every = every.max(SECOND);
    let mut at = first.saturating_add(now.saturating_sub(first).div_ceil(every) * every);
    if path.always_carries() {
        return Look::Finds(at);
    }
    if path.never_carries() {
        return Look::Never;
    }
    for _ in 0..LOOKS_AHEAD {
        if path.carries(Second::at(seed, at)) {
            return Look::Finds(at);
        }
        at = at.saturating_add(every);
    }
    Look::NotBefore(at)
}
