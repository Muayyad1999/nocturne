//! The `radio:` section as it is written in a profile: the types, and what can
//! be read off them without a device.
//!
//! Everything the change engine, the radio feature and the collector need to
//! know about a platform's radios is said here and nowhere in Rust: the words
//! of its modes, the spelling of its channel widths, the grammar of its scan
//! list, the lines that change a channel and the revert the device runs by
//! itself. [`check`](super::check) is what a section must satisfy to load.

use indexmap::IndexMap;
use regex::Regex;
use serde::{Deserialize, Serialize};

use super::whole;
use crate::model::RadioRole;
use crate::profile::{Parser, Profile};

/// The `radio:` section.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct RadioSpec {
    /// The radios of this profile are the simulator's, and what it was checked
    /// against is what it runs on. Accepted on a built-in profile only, and
    /// never inherited: with it a plan on a lab device starts `verified`.
    pub simulated: bool,
    /// By name. A stack is called by the word its menu has on the device: that
    /// word is what tells "no such menu" from any other refusal.
    pub stacks: IndexMap<String, RadioStack>,
    /// What each kind of interface means for the way to a device.
    pub reach: Reach,
    /// The revert the device performs by itself when nobody confirms in time.
    pub guard: Option<RadioGuard>,
}

impl RadioSpec {
    pub fn is_empty(&self) -> bool {
        *self == RadioSpec::default()
    }
}

/// One radio stack.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct RadioStack {
    /// The software version the lines below exist from.
    pub since: Option<String>,
    /// Which lines of the configuration belong to this stack.
    pub menu: Option<String>,
    /// The one line of the configuration that is a radio: `{default_name}` is
    /// put into it as a literal, every pattern character in it escaped.
    pub line: Option<String>,
    /// Takes that line apart: a regular expression with the groups `key` and
    /// `value`, every match of which is one property. A match whose `key` is
    /// empty is no property, and passes over text that is none.
    pub line_parser: Option<Parser>,
    /// The platform's words for the modes of each end.
    pub roles: Roles,
    /// When a master can serve one station only.
    pub single_peer: Option<SinglePeer>,
    /// Who holds the frequency.
    pub owner: Owner,
    /// How the slave arrives after the master has moved.
    pub follow: Option<Follow>,
    /// Per protocol, the figures it gives. One that is not listed is "not
    /// available", which is not the same as one that was not read.
    pub provides: IndexMap<String, Vec<Figure>>,
    /// The rate table, by the radio's band.
    pub rates: IndexMap<String, RateTable>,
    /// What a configured width means. A form that lets the device choose is
    /// left out.
    pub layout: IndexMap<String, Layout>,
    /// How a scan list is taken apart.
    pub scan_list: Option<ScanListSpec>,
    /// What may be put into a command: the name it has there (`interface`)
    /// and the pattern the whole of the value must match.
    pub values: IndexMap<String, String>,
    /// Radios nothing is planned for.
    pub refuse: Vec<Refuse>,
    /// Fields of the row without which nothing is planned: one that is absent
    /// was not read, and is never taken for a "no" ([`RadioStack::not_read`]).
    pub requires: Vec<String>,
    /// The fields of the row that are configuration, not live figures.
    pub config_fields: Vec<String>,
    /// Regulatory modes in which the device does not lower its power by itself.
    pub unbounded_power: Vec<String>,
    /// The words of `state` that mean the radio is waiting out a radar check.
    pub radar_wait_states: Vec<String>,
    /// What the device says it may use: the only source of candidates and of
    /// radar marks. Rows of [`AllowedRow`](super::AllowedRow).
    pub allowed: Option<Allowed>,
    /// The list a slave will walk, where the device prints it. Rows of
    /// [`ScanEntry`](super::ScanEntry).
    pub effective_scan_list: Option<OperationRead>,
    pub survey: Vec<Survey>,
    pub change: Option<Changes>,
    /// What no line sent to a radio may match, in any case: the settings that
    /// are never changed.
    pub never: Vec<String>,
    pub timing: Option<Timing>,
    /// What of this stack has not met a real device.
    pub unverified: Unverified,
}

/// The platform's words for the modes of each end. Any other mode is neither.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Roles {
    pub master: Vec<String>,
    pub slave: Vec<String>,
}

impl Roles {
    pub fn is_empty(&self) -> bool {
        self.master.is_empty() && self.slave.is_empty()
    }

    /// Which end a radio in this mode is. A mode the table does not have is
    /// [`RadioRole::Other`], never guessed into one of the two.
    pub fn of(&self, mode: &str) -> RadioRole {
        let has = |words: &[String]| words.iter().any(|word| word == mode.trim());
        if has(&self.master) {
            RadioRole::Master
        } else if has(&self.slave) {
            RadioRole::Slave
        } else {
            RadioRole::Other
        }
    }

    /// Whether the stack has an end of this role.
    pub fn has(&self, role: RadioRole) -> bool {
        match role {
            RadioRole::Master => !self.master.is_empty(),
            RadioRole::Slave => !self.slave.is_empty(),
            RadioRole::Other => false,
        }
    }
}

/// When a master can serve one station only: by its mode, or by a cap on its
/// stations that the listing prints.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SinglePeer {
    pub modes: Vec<String>,
    pub cap: Option<StationCap>,
}

/// Both are required: a cap that was left out would read as 0, which many
/// devices print for "no limit", and a master of many would pass for one of
/// one.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StationCap {
    /// The property as the device prints it in the step that lists the stack.
    pub property: String,
    /// What it prints when one station is all the master takes.
    pub equals: u32,
}

/// Who holds the frequency of a link.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Owner {
    #[default]
    Master,
    /// Each end is configured with it: a mirrored pair, which is only read.
    Both,
}

/// How the slave arrives after the master has moved.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Follow {
    /// It walks its list until it finds the master again.
    Scan,
    /// The master announces the move.
    Protocol,
}

/// A figure a stack gives under one protocol.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Figure {
    Signal,
    RemoteSignal,
    NoiseFloor,
    Snr,
    Quality,
    Retries,
    Rates,
    Uptime,
    Distance,
}

/// The table a radio's rates are taken from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RateTable {
    Ht,
    Vht,
}

/// The channel a configured width stands for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Layout {
    /// Of the whole channel, in MHz.
    pub width: u32,
    /// The centre of the channel minus the control frequency, in MHz.
    pub offset: i32,
}

/// The grammar of a scan list.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct ScanListSpec {
    /// What stands between two entries.
    pub split: String,
    /// What the whole of an entry matches when it is a plain frequency in MHz.
    pub number: String,
}

/// A scan list, taken apart.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ScanList {
    /// The plain frequencies, in MHz, in the order of the list.
    pub numbers: Vec<u32>,
    /// Everything else: `default`, the name of a list, a range. What such an
    /// entry covers only the device knows.
    pub opaque: Vec<String>,
}

impl ScanListSpec {
    pub fn read(&self, list: &str) -> ScanList {
        self.read_with(self.number_pattern().as_ref(), list)
    }

    /// What an entry that is a plain frequency matches, to be compiled once for
    /// all the radios of a listing.
    pub(super) fn number_pattern(&self) -> Option<Regex> {
        whole(&self.number).ok()
    }

    pub(super) fn read_with(&self, number: Option<&Regex>, list: &str) -> ScanList {
        let mut read = ScanList::default();
        let entries = match self.split.as_str() {
            "" => vec![list],
            split => list.split(split).collect(),
        };
        for entry in entries.into_iter().map(str::trim) {
            let plain = number
                .filter(|number| number.is_match(entry))
                .and_then(|_| entry.parse().ok());
            match plain {
                Some(mhz) => read.numbers.push(mhz),
                None if entry.is_empty() => {}
                None => read.opaque.push(entry.to_string()),
            }
        }
        read
    }
}

impl ScanList {
    /// Whether a slave with this list is known to look on a control frequency.
    /// Only a plain entry says so: an entry Nocturne cannot read covers
    /// nothing, whatever it looks like.
    pub fn holds(&self, control_mhz: u32) -> bool {
        self.numbers.contains(&control_mhz)
    }
}

/// Radios nothing is planned for, and why in words a person reads.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Refuse {
    /// An expression over the `radio` row. Every field it tests is one the
    /// stack `requires`.
    pub when: String,
    /// `{field}` is the row's own value.
    pub why: String,
}

/// A command of an operation, and how its output becomes rows: a collect step
/// without what only a collection needs.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct OperationStep {
    pub command: String,
    pub parser: Parser,
    /// Field of the operation's row → expression over the parsed row.
    pub map: IndexMap<String, String>,
    /// The field on which this step's rows are merged into those of the steps
    /// before it.
    pub merge_on: Option<String>,
}

/// What the device says it may use.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Allowed {
    pub steps: Vec<OperationStep>,
    /// The device's own restriction words that mean "not outdoors".
    pub indoor_only: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct OperationRead {
    pub steps: Vec<OperationStep>,
}

/// A measurement of channels other than the one in use. Its rows are
/// [`Heard`](super::Heard).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Survey {
    /// The name of the operation, in `unverified.operations` too.
    pub id: String,
    pub command: String,
    pub since: Option<String>,
    pub link_effect: LinkEffect,
    /// What it measures, by the kind of rows it gives.
    pub measures: String,
    /// The longest it may take, in seconds.
    pub max_s: u32,
    pub parser: Parser,
    pub map: IndexMap<String, String>,
}

/// What a survey does to the link while it runs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LinkEffect {
    Down,
    None,
    /// Treated as `down`.
    #[default]
    Unknown,
}

/// The two things that are ever changed on a radio.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Changes {
    /// Puts a master on `{control_mhz}`.
    pub set_channel: Option<Change>,
    /// Gives a slave `{scan_list}`, the whole list.
    pub set_scan: Option<Change>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Change {
    pub lines: Vec<String>,
    /// The properties of the radio's line in the configuration that the
    /// operation may alter, and no other.
    pub keys: Vec<String>,
}

/// How long things take, until the link has shown it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Timing {
    /// From the master's move to the slave registered on the new channel.
    pub follow_estimate_s: u32,
    /// From registered to answering.
    pub management_return_s: u32,
    /// Whether the two were measured on a device of this platform.
    pub measured: bool,
}

/// What of a stack has not met a real device, by role.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Unverified {
    /// Roles whose reads have met no recording.
    pub reads: Vec<RadioRole>,
    /// Operation → the roles it has not been checked on.
    pub operations: IndexMap<String, Vec<RadioRole>>,
}

/// What each kind of interface (`Interface.kind`) means for the way between
/// Nocturne and a device. A kind in none of the lists is not known to be
/// anything.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Reach {
    /// Positively a cable.
    pub wired: Vec<String>,
    /// Looked through by the MAC table.
    pub bridges: Vec<String>,
    /// Judged as the interface they ride on.
    pub vlans: Vec<String>,
    /// Judged by their members.
    pub bonds: Vec<String>,
}

/// The dead-man switch of a radio change: a revert that the device performs by
/// itself. Unlike `config.guard` it carries the lines that undo the change.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct RadioGuard {
    /// What a person calls the mechanism.
    pub name: String,
    /// What the device runs, in this order. `{name}` is the guard's, and the
    /// one entry that is `{rollback}` is the lines that undo the change.
    pub body: Vec<String>,
    /// What stands between two lines of the body.
    pub join: String,
    /// Replacements made on the joined body, one after the other.
    pub escape: Vec<(String, String)>,
    /// `{name}`, `{delay}` and `{body}` are filled in.
    pub arm: Vec<String>,
    /// How the platform writes a delay of `{seconds}`.
    pub delay: String,
    /// From when the device counts the delay.
    pub counts_from: CountsFrom,
    /// For a device that counts from its start: the delay, in seconds, of an
    /// entry that is added, read and removed to see when that was. Longer than
    /// any device has been up.
    pub probe_s: Option<u32>,
    /// The device's own time.
    pub clock: GuardClock,
    /// Prints the armed entry. Read-only.
    pub check: String,
    pub armed: GuardArmed,
    /// How far two readings of the device's own clock may be apart from what
    /// was expected, in seconds.
    pub tolerance_s: u32,
    /// Says whether the revert ran.
    pub mark_read: MarkRead,
    pub disarm: Vec<String>,
    /// Finds entries that were left behind.
    pub leftover: Leftover,
    /// The entry's own line in the configuration.
    pub line: String,
    /// What happens when it fires, in words.
    pub effect: String,
    /// The roles it has not been checked on.
    pub unverified: Vec<RadioRole>,
}

/// From when a device counts the delay of a revert.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CountsFrom {
    /// From the moment the entry is added: it runs one delay later.
    #[default]
    Arming,
    /// From the start of the device: the entry runs at whole multiples of its
    /// delay after that, whenever it was added.
    DeviceStart,
}

/// How the device's time is read: `fields` pick parts out of the answer,
/// `instant` joins them, and the first of `formats` that fits reads the result.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct GuardClock {
    pub command: String,
    /// Name → pattern whose first group is the part.
    pub fields: IndexMap<String, String>,
    pub instant: String,
    pub formats: Vec<String>,
}

/// What `check` shows of an armed entry: patterns whose first group is the
/// figure.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct GuardArmed {
    pub run_count: String,
    pub next_run: String,
    /// As the clock's, and one may leave out the year, or the whole date: it
    /// then reads the next such moment from the device's clock on.
    pub formats: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct MarkRead {
    pub command: String,
    /// The text a line of the answer holds when the revert ran. Not a pattern.
    pub present: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Leftover {
    pub command: String,
    /// Pattern whose first group is an entry's name; applied to the whole
    /// listing, once for every entry.
    pub name: String,
}

impl RadioStack {
    /// Whether the stack has what an operation is made of. The operations are
    /// `allowed`, `effective_scan_list`, each survey by its id, `set_channel`,
    /// `set_scan`, `config_check` and `single_peer`; the guard belongs to no
    /// stack ([`Profile::radio_guard_unverified`]).
    pub fn has_operation(&self, operation: &str) -> bool {
        let change = self.change.as_ref();
        match operation {
            "allowed" => self.allowed.is_some(),
            "effective_scan_list" => self.effective_scan_list.is_some(),
            "set_channel" => change.is_some_and(|change| change.set_channel.is_some()),
            "set_scan" => change.is_some_and(|change| change.set_scan.is_some()),
            "config_check" => self.line.is_some() && self.line_parser.is_some(),
            "single_peer" => self.single_peer.is_some(),
            survey => self.survey.iter().any(|given| given.id == survey),
        }
    }

    /// Whether an operation has not been checked on radios of this role.
    ///
    /// Nobody checked an operation on a radio that is neither end, and nothing
    /// vouches for one that the stack does not have: an answer of "checked"
    /// comes only from a stack that says how the thing is done.
    pub fn operation_unverified(&self, operation: &str, role: RadioRole) -> bool {
        role == RadioRole::Other
            || !self.has_operation(operation)
            || self
                .unverified
                .operations
                .get(operation)
                .is_some_and(|roles| roles.contains(&role))
    }

    /// The pattern of `never` that a line matches. Asked about the line that
    /// is sent, with everything in it: a template says nothing of what a
    /// radio's name brings along.
    pub fn forbidden(&self, line: &str) -> Option<&str> {
        self.never
            .iter()
            .find(|pattern| {
                // A pattern that does not compile forbids every line; the
                // loader refuses it, so this is for a section built by hand.
                Regex::new(&format!("(?i){pattern}")).map_or(true, |found| found.is_match(line))
            })
            .map(String::as_str)
    }

    /// The fields the stack requires and the read of this radio did not give,
    /// each in the words a refusal uses. Nothing may be planned for a radio
    /// with one of them, and no `refuse` rule says anything about it: a rule
    /// over a field nobody read would read its absence as a "no".
    pub fn not_read(&self, radio: &crate::model::Radio) -> Vec<String> {
        let row = serde_json::to_value(radio).unwrap_or_default();
        self.requires
            .iter()
            .filter(|field| row.get(field.as_str()).is_none_or(|value| value.is_null()))
            .map(|field| format!("could not read {field}"))
            .collect()
    }
}

impl Profile {
    /// Whether what this profile reads of a radio of this stack and role has
    /// yet to be checked against a real device (`unverified.reads` of the
    /// stack).
    ///
    /// Nothing vouches for a stack the profile does not have (the profile a
    /// stored row was read with has changed since). A radio that is neither
    /// end is read by the commands of both, so it is checked when both are.
    pub fn radio_unverified(&self, stack: &str, role: RadioRole) -> bool {
        self.radio.stacks.get(stack).is_none_or(|stack| match role {
            RadioRole::Other => !stack.unverified.reads.is_empty(),
            role => stack.unverified.reads.contains(&role),
        })
    }

    /// Whether the revert has not been seen to work on a radio of this role.
    /// There is none to vouch for where the profile has none.
    pub fn radio_guard_unverified(&self, role: RadioRole) -> bool {
        self.radio
            .guard
            .as_ref()
            .is_none_or(|guard| role == RadioRole::Other || guard.unverified.contains(&role))
    }
}
