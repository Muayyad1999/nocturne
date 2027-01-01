//! A shift on one sheet.
//!
//! The data of a handover is everything that happened, record by record. The
//! sheet is what a person who comes in at four in the morning needs of it, in
//! the order in which they need it, one line to a thing. It is composed here,
//! once: the page shows these lines and the export prints them, so a line
//! cannot be on one and missing on the other.
//!
//! It is composed from the stored data each time it is read and never stored
//! itself. That is why it takes the data apart section by section and copes
//! with one that is not there: a handover saved by an earlier version has
//! fewer of them, and it is read as it was that night.
//!
//! No line holds a record's id, a method's name or a number of milliseconds.
//! What a line is about is reachable through its [`Target`]s; when it
//! happened is a moment, and the reader's clock says what time that is.

use std::collections::{BTreeMap, BTreeSet};

use nocturne_app::jobs::JobState;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::before::Last;
use crate::evidence::Evidence;
use crate::handover::{
    Alerts, Backups, ChangesMade, ConfigMoved, DevicesMoved, HandedIncident, Incidents, Kept, Told,
};
use crate::happened::{self, Event, Map, SAME_MINUTES_MS, Said, natural};
use crate::model::State;
use crate::planned::PlannedWork;
use crate::refs::{AlertRef, ChangeRef, DeviceRef, JobRef, Period, is_false};
use crate::render::{Body, Document, PrintedLine};
use crate::shiftlog::LogLine;
use crate::sources::{Reason, Severity, Unavailable};
use crate::text::{self, counted};
use crate::timefmt::{Zone, duration};

const DAY_MS: i64 = 86_400_000;
const MINUTE: i64 = 60_000;

/// How many names a sentence spells out before it counts the rest.
const NAMES: usize = 4;

/// How much of somebody's words a line repeats: enough to know what they
/// meant, with the record one step away.
const WORDS: usize = 200;

/// Coming back this much later than the first is worth a word.
const LATE_MS: i64 = 300_000;

/// A record that a line opens.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Target {
    #[serde(rename = "type")]
    pub kind: String,
    pub id: String,
    /// Where the record is only reached through its device.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device_id: Option<String>,
}

impl Target {
    fn new(kind: &str, id: &str) -> Target {
        Target {
            kind: kind.into(),
            id: id.into(),
            device_id: None,
        }
    }
}

/// A moment, for the reader's clock.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct Moment {
    pub at: i64,
    /// Say the date as well: the time alone would not say which day.
    #[serde(skip_serializing_if = "is_false")]
    pub day: bool,
}

impl Moment {
    fn on(&self, zone: &Zone) -> String {
        if self.day {
            zone.datetime(self.at)
        } else {
            zone.time(self.at)
        }
    }
}

/// A piece of a sentence.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(untagged)]
pub enum Part {
    Words {
        text: String,
        #[serde(rename = "ref", skip_serializing_if = "Option::is_none")]
        to: Option<Target>,
    },
    Moment(Moment),
}

/// When a line's thing happened: at a moment, from one to another, or since
/// one and still.
#[derive(Clone, Copy, Debug, PartialEq, Serialize)]
pub struct When {
    pub from: Moment,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub to: Option<Moment>,
    #[serde(skip_serializing_if = "is_false")]
    pub since: bool,
}

impl When {
    pub fn on(&self, zone: &Zone) -> String {
        let from = self.from.on(zone);
        match (self.to.map(|to| to.on(zone)), self.since) {
            (_, true) => format!("since {from}"),
            // Over within the minute it began in.
            (Some(to), _) if to != from => format!("{from}–{to}"),
            _ => from,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Tone {
    /// Broken, now.
    Bad,
    /// Somebody has to look at it.
    Warn,
    /// It was, and it is over.
    Good,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Line {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub when: Option<When>,
    pub parts: Vec<Part>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tone: Option<Tone>,
    #[serde(skip_serializing_if = "is_false")]
    pub lab: bool,
    /// What the line puts together, one by one. The page opens it on demand;
    /// the paper has the line.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub more: Vec<Line>,
}

impl Line {
    /// The sentence as it is printed.
    pub fn words(&self, zone: &Zone) -> String {
        let mut words = String::new();
        for part in &self.parts {
            match part {
                Part::Words { text, .. } => words.push_str(text),
                Part::Moment(moment) => words.push_str(&moment.on(zone)),
            }
        }
        if self.lab {
            words.push_str(" (lab)");
        }
        words
    }

    fn toned(mut self, tone: Tone) -> Line {
        self.tone = Some(tone);
        self
    }

    fn lab(mut self, lab: bool) -> Line {
        self.lab = lab;
        self
    }

    fn with(mut self, more: Vec<Line>) -> Line {
        self.more = more;
        self
    }
}

/// Why a section is not there.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Missing {
    pub reason: Reason,
    /// For a person: what could not be read, and why.
    pub message: String,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Section {
    /// `log`, `happened`, `planned`, `incidents`, `open`, `taken`, `changes`,
    /// `devices`, `failed`, `evidence`, `known`, `nothing`.
    pub id: &'static str,
    pub heading: String,
    pub lines: Vec<Line>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub missing: Option<Missing>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Sheet {
    pub sections: Vec<Section>,
}

impl Sheet {
    /// Put the sheet into a document, in the reader's clock.
    pub fn print(&self, document: &mut Document, zone: &Zone) {
        for section in &self.sections {
            let body = match &section.missing {
                Some(missing) => Body::Missing(Unavailable {
                    section: section.id.into(),
                    reason: missing.reason,
                    message: missing.message.clone(),
                }),
                None => Body::Lines(
                    section
                        .lines
                        .iter()
                        .map(|line| PrintedLine {
                            when: line.when.map(|when| when.on(zone)).unwrap_or_default(),
                            text: line.words(zone),
                            from: line.when.map(|when| when.from.at),
                            to: line.when.and_then(|when| when.to).map(|to| to.at),
                        })
                        .collect(),
                ),
            };
            document.section(crate::render::Section {
                heading: section.heading.clone(),
                note: None,
                body,
            });
        }
    }
}

/// A sentence while it is being put together.
#[derive(Default)]
struct Say(Vec<Part>);

impl Say {
    fn words(mut self, words: impl AsRef<str>) -> Say {
        let words = words.as_ref();
        if words.is_empty() {
            return self;
        }
        match self.0.last_mut() {
            Some(Part::Words { text, to: None }) => text.push_str(words),
            _ => self.0.push(Part::Words {
                text: words.to_string(),
                to: None,
            }),
        }
        self
    }

    fn link(mut self, words: &str, to: Target) -> Say {
        self.0.push(Part::Words {
            text: text::one_line(words),
            to: Some(to),
        });
        self
    }

    fn device(self, device: &DeviceRef) -> Say {
        if device.deleted {
            return self.words(&device.name);
        }
        self.link(&device.name, Target::new("device", &device.id))
    }

    fn moment(mut self, moment: Moment) -> Say {
        self.0.push(Part::Moment(moment));
        self
    }

    fn line(self) -> Line {
        Line {
            parts: self.0,
            ..Line::default()
        }
    }
}

/// One section of stored data.
enum Read<T> {
    Here(T),
    /// It was looked for and could not be read.
    Missing(Missing),
    /// The version that wrote this handover did not look for it.
    Never,
}

impl<T> Read<T> {
    fn here(&self) -> Option<&T> {
        match self {
            Read::Here(value) => Some(value),
            _ => None,
        }
    }
}

fn read<T: DeserializeOwned>(data: &Value, section: &str) -> Read<T> {
    match data.get(section) {
        None => Read::Never,
        Some(Value::Null) => {
            let told: Vec<Unavailable> = data
                .get("unavailable")
                .and_then(|value| serde_json::from_value(value.clone()).ok())
                .unwrap_or_default();
            Read::Missing(
                told.iter()
                    .find(|entry| entry.section == section)
                    .map(why)
                    .unwrap_or_else(|| Missing {
                        reason: Reason::Failed,
                        message: "It was not recorded why.".into(),
                    }),
            )
        }
        Some(value) => match serde_json::from_value(value.clone()) {
            Ok(value) => Read::Here(value),
            Err(_) => Read::Missing(Missing {
                reason: Reason::Malformed,
                message: "This version of Nocturne cannot read what was stored.".into(),
            }),
        },
    }
}

/// A gap as a person would put it. The record keeps the full message; what
/// it is called in the program helps nobody on a night shift.
fn why(entry: &Unavailable) -> Missing {
    let said = entry
        .message
        .split_once("` failed: ")
        .map_or(entry.message.as_str(), |(_, said)| said);
    Missing {
        reason: entry.reason,
        message: match entry.reason {
            Reason::NotInstalled => "This build of Nocturne has no such part.".into(),
            Reason::Timeout => "It did not answer in time.".into(),
            Reason::Malformed => "It answered with something this version cannot read.".into(),
            Reason::Failed | Reason::NoData => format!("It could not be read: {said}"),
        },
    }
}

struct Composer {
    period: Period,
    sections: Vec<Section>,
    /// What was looked at and is empty.
    nothing: Vec<&'static str>,
    /// What the last handover told already.
    folded: Vec<Folded>,
}

/// Things of one kind that the last handover has.
struct Folded {
    one: &'static str,
    many: &'static str,
    count: usize,
    lines: Vec<Line>,
}

/// The sheet of a handover from its stored data. What the last handover has
/// already is folded into one line that names it, as long as it is there:
/// `last_is_there` is `false` once somebody has deleted it.
pub fn compose(data: &Value, period: Period, last_is_there: bool) -> Sheet {
    let mut data = data.clone();
    if !last_is_there {
        forget_known(&mut data);
    }
    let data = &data;
    let mut sheet = Composer {
        period,
        sections: Vec::new(),
        nothing: Vec::new(),
        folded: Vec::new(),
    };
    let incidents: Read<Incidents> = read(data, "incidents");
    let devices: Read<DevicesMoved> = read(data, "devices");
    let happened = match read::<Vec<Event>>(data, "happened") {
        Read::Here(events) => events,
        // An earlier version stored the outages and nothing that puts them
        // together. Time and site are enough to do that now.
        _ => devices
            .here()
            .map(|devices| {
                let mut events =
                    happened::events(&devices.went_down, &Map::default(), SAME_MINUTES_MS);
                if let Some(incidents) = incidents.here() {
                    happened::name_incidents(&mut events, &incidents.heads());
                }
                happened::fold_repeats(events)
            })
            .unwrap_or_default(),
    };
    let alerts: Read<Alerts> = read(data, "alerts");

    sheet.log(read(data, "log"));
    sheet.happened(&devices, &happened);
    sheet.planned(read(data, "planned"), &happened);
    sheet.incidents(incidents);
    sheet.alerts(alerts, &happened);
    let cut: Vec<String> = match read(data, "config_changes_cut") {
        Read::Here(cut) => cut,
        _ => Vec::new(),
    };
    sheet.changes(read(data, "changes"), read(data, "config_changes"), &cut);
    sheet.devices(devices, &happened);
    let kept_from: Option<i64> = read(data, "jobs_kept_from").here().copied();
    sheet.failed(read(data, "backups"), read(data, "jobs_failed"), kept_from);
    sheet.evidence(read(data, "evidence"));
    sheet.closing(read(data, "last"));
    Sheet {
        sections: sheet.sections,
    }
}

impl Composer {
    // ---------------------------------------------------------- the tools

    /// Inside a shift of a day or less "04:20" is one moment. Anywhere else
    /// it needs its date.
    fn moment(&self, at: i64) -> Moment {
        let one_day = self.period.until - self.period.since <= DAY_MS;
        let within = at >= self.period.since && at < self.period.since + DAY_MS;
        Moment {
            at,
            day: !(one_day && within),
        }
    }

    fn at(&self, at: i64) -> Option<When> {
        Some(When {
            from: self.moment(at),
            to: None,
            since: false,
        })
    }

    fn span(&self, from: i64, to: i64) -> Option<When> {
        Some(When {
            from: self.moment(from),
            to: Some(self.moment(to)),
            since: false,
        })
    }

    fn since(&self, from: i64) -> Option<When> {
        Some(When {
            from: self.moment(from),
            to: None,
            since: true,
        })
    }

    fn section(&mut self, id: &'static str, heading: impl Into<String>, lines: Vec<Line>) {
        self.sections.push(Section {
            id,
            heading: heading.into(),
            lines,
            missing: None,
        });
    }

    fn missing(&mut self, id: &'static str, heading: &str, missing: Missing) {
        self.sections.push(Section {
            id,
            heading: heading.into(),
            lines: Vec::new(),
            missing: Some(missing),
        });
    }

    fn fold(&mut self, count: usize, one: &'static str, many: &'static str, lines: Vec<Line>) {
        if count == 0 {
            return;
        }
        match self.folded.iter_mut().find(|folded| folded.one == one) {
            Some(folded) => {
                folded.count += count;
                folded.lines.extend(lines);
            }
            None => self.folded.push(Folded {
                one,
                many,
                count,
                lines,
            }),
        }
    }

    // ------------------------------------------------------- the shift log

    fn log(&mut self, log: Read<Vec<Told<LogLine>>>) {
        let lines = match log {
            Read::Here(lines) => lines,
            Read::Missing(why) => return self.missing("log", "Shift log", why),
            Read::Never => return,
        };
        let line = |line: &LogLine| {
            let mut say = Say::default().words(line.words());
            if let Some(device) = &line.device {
                say = say.words(" (").device(device).words(")");
            }
            if !line.author.is_empty() {
                say = say.words(format!(" — {}", line.author));
            }
            Line {
                when: self.at(line.at),
                ..say.line()
            }
            .lab(line.device.as_ref().is_some_and(|device| device.lab))
        };
        let (known, new): (Vec<_>, Vec<_>) = lines.iter().partition(|line| line.known);
        let known: Vec<Line> = known.iter().map(|told| line(&told.item)).collect();
        let new: Vec<Line> = new.iter().map(|told| line(&told.item)).collect();
        self.fold(known.len(), "line of the log", "lines of the log", known);
        // An empty log is not news: nobody has to have written one.
        if !new.is_empty() {
            self.section("log", "Shift log", new);
        }
    }

    // ------------------------------------------------------- what happened

    fn happened(&mut self, devices: &Read<DevicesMoved>, events: &[Event]) {
        let devices = match devices {
            Read::Here(devices) => devices,
            Read::Missing(why) => {
                return self.missing("happened", "What happened", why.clone());
            }
            // "Nothing went down" is only said by who has looked.
            Read::Never => return,
        };
        let mine: Vec<&Event> = events
            .iter()
            .filter(|event| event.planned.is_none())
            .collect();
        let (known, new): (Vec<&Event>, Vec<&Event>) =
            mine.into_iter().partition(|event| event.known);
        let known: Vec<Line> = known.iter().map(|event| self.event(event)).collect();
        let new: Vec<Line> = new.iter().map(|event| self.event(event)).collect();
        // Of a device that nobody observed it is not known, and that is said
        // under the devices. A handover of a version that did not count them
        // says it only when it names no such device.
        let looked = match devices.measured {
            Some(measured) => measured > 0,
            None => devices.without_reachability_samples + devices.not_measured == 0,
        };
        if known.is_empty() && new.is_empty() && looked {
            self.nothing.push("outages");
        }
        self.fold(known.len(), "outage", "outages", known);
        if !new.is_empty() {
            self.section("happened", "What happened", new);
        }
    }

    /// Who an event took down, as the subject of a sentence.
    fn who(&self, say: Say, event: &Event) -> Say {
        let count = event.devices.len();
        let mut say = match (&event.head, event.devices.as_slice()) {
            (_, [only]) => say.device(&only.device),
            (Some(head), _) => say.device(head).words(format!(" and {} more", count - 1)),
            (None, [first, second]) => say
                .device(&first.device)
                .words(" and ")
                .device(&second.device),
            (None, devices) => {
                let names: Vec<&str> = devices
                    .iter()
                    .map(|part| part.device.name.as_str())
                    .collect();
                say.words(format!("{count} devices ({})", text::names(&names, NAMES)))
            }
        };
        if !event.site.is_empty() {
            say = say.words(format!(" at {}", text::one_line(&event.site)));
        }
        if let Some(behind) = &event.behind {
            say = say.words(", plugged into ").device(behind).words(",");
        }
        say
    }

    fn event(&self, event: &Event) -> Line {
        let many = event.devices.len() > 1;
        let was = if many { "were" } else { "was" };
        let mut say = self.who(Say::default(), event);
        let down: Vec<&happened::Part> = event.devices.iter().filter(|part| part.ongoing).collect();
        let all_down = event.ongoing && down.len() == event.devices.len();
        let still = || {
            let names: Vec<&str> = down.iter().map(|part| part.device.name.as_str()).collect();
            let are = if down.len() == 1 { "is" } else { "are" };
            format!(", and {} still {are}", text::names(&names, NAMES))
        };
        if event.times > 1 {
            say = say.words(format!(
                " {was} down {} times, {} at the longest{}",
                event.times,
                duration(event.longest_ms),
                match (event.ongoing, all_down) {
                    (false, _) => String::new(),
                    (true, true) if many => ", and are down now".to_string(),
                    (true, true) => ", and is down now".to_string(),
                    (true, false) => still(),
                }
            ));
        } else if all_down {
            say = say.words(if many { " are down" } else { " is down" });
        } else if event.ongoing {
            say = say.words(format!(" were down{}", still()));
        } else {
            say = say.words(format!(" {was} down for {}", duration(event.longest_ms)));
            say = self.last_back(say, event);
        }
        if many {
            // Two troubles in the same minutes at one site look like one, and
            // nobody may take the line for a cause that somebody found.
            say = say.words(if event.site.is_empty() {
                " (together by time and wiring)"
            } else {
                " (together by time and place)"
            });
        }
        if let Some(planned) = &event.partly_planned {
            say = say.words(format!(
                ", during the planned work “{}”, which does not cover all of them",
                text::one_line(&planned.name)
            ));
        }
        if let Some(planned) = &event.beside {
            say = say
                .words(match (event.from_before, event.goes_on) {
                    (_, true) => ", and did not answer yet when the planned work “",
                    (_, false) => ", on from the planned work “",
                })
                .words(text::one_line(&planned.name))
                .words(if event.goes_on { "” began" } else { "”" });
        }
        if let Some(incident) = &event.incident {
            say = say
                .words(". Incident: ")
                .link(&incident.name, Target::new("incident", &incident.id));
        }
        say = quoted(say, event.notes.iter());
        let more = if many {
            event
                .devices
                .iter()
                .map(|part| {
                    Line {
                        when: match part.to {
                            Some(to) => self.span(part.at, to),
                            None => self.since(part.at),
                        },
                        ..Say::default().device(&part.device).line()
                    }
                    .lab(part.device.lab)
                })
                .collect()
        } else {
            Vec::new()
        };
        Line {
            when: match (event.to, event.ongoing) {
                (Some(to), false) => self.span(event.from, to),
                _ => self.since(event.from),
            },
            ..say.line()
        }
        .toned(if event.ongoing { Tone::Bad } else { Tone::Good })
        .lab(event.lab)
        .with(more)
    }

    /// Who came back well after the others: a building that is up again
    /// except for one switch is not up again.
    fn last_back(&self, say: Say, event: &Event) -> Say {
        let mut backs: Vec<(i64, &str)> = event
            .devices
            .iter()
            .filter_map(|part| Some((part.to?, part.device.name.as_str())))
            .collect();
        backs.sort();
        let (Some((first, _)), Some((last, _))) = (backs.first(), backs.last()) else {
            return say;
        };
        let (first, last) = (*first, *last);
        if last - first < LATE_MS {
            return say;
        }
        let late: Vec<&str> = backs
            .iter()
            .filter(|(to, _)| last - to < LATE_MS)
            .map(|(_, name)| *name)
            .collect();
        say.words(format!(", {} not before ", text::names(&late, NAMES)))
            .moment(self.moment(last))
    }

    /// What several events took down, one after the other.
    fn all_of(&self, mut say: Say, events: &[&Event]) -> Say {
        for (index, event) in events.iter().enumerate() {
            if index > 0 {
                say = say.words(", ");
            }
            say = self.who(say, event);
        }
        say
    }

    // -------------------------------------------------------- planned work

    fn planned(&mut self, planned: Read<Vec<PlannedWork>>, events: &[Event]) {
        let work = match planned {
            Read::Here(work) => work,
            Read::Missing(why) => return self.missing("planned", "Planned work", why),
            Read::Never => return,
        };
        let line = |work: &PlannedWork| self.work(work, events);
        let (known, new): (Vec<&PlannedWork>, Vec<&PlannedWork>) =
            work.iter().partition(|work| work.known);
        let known: Vec<Line> = known.into_iter().map(line).collect();
        let new: Vec<Line> = new.into_iter().map(line).collect();
        if work.is_empty() {
            self.nothing.push("planned work");
        }
        self.fold(
            known.len(),
            "piece of planned work",
            "pieces of planned work",
            known,
        );
        if !new.is_empty() {
            self.section("planned", "Planned work", new);
        }
    }

    fn work(&self, work: &PlannedWork, events: &[Event]) -> Line {
        let mine: Vec<&Event> = events.iter().filter(|event| work.has(event)).collect();
        let mut say = Say::default()
            .link(&work.name, Target::new("maintenance", &work.id))
            .words(", agreed ")
            .moment(self.moment(work.agreed_from))
            .words(" to ")
            .moment(self.moment(work.agreed_until));
        if let Some(at) = work.extended_at {
            say = say
                .words(", moved at ")
                .moment(self.moment(at))
                .words(" to ")
                .moment(self.moment(work.until));
        }
        let mut tone = Tone::Good;
        let mut end = Some(work.until);
        let unseen = work.unwatched + work.not_measured;
        let seen = work.devices.saturating_sub(unseen);
        match (&work.down, work.deleted_at) {
            (Some(down), _) => {
                say = self.all_of(say.words(". "), &mine);
                end = down.to;
                let many = several(&mine);
                match down.to {
                    None => {
                        tone = Tone::Bad;
                        say = say.words(if many {
                            " are not back"
                        } else {
                            " is not back"
                        });
                    }
                    // What was still down then is told where it ended: this
                    // is not the time at which it answered again.
                    Some(_) if down.goes_on => {
                        tone = Tone::Warn;
                        // One of eleven is not all of them.
                        let on: Vec<&str> = mine
                            .iter()
                            .filter(|event| work.outlasted_by(event))
                            .flat_map(|event| &event.devices)
                            .filter(|part| part.to == Some(work.until))
                            .map(|part| part.device.name.as_str())
                            .collect();
                        let all: usize = mine.iter().map(|event| event.devices.len()).sum();
                        if on.len() < all {
                            say = say.words(" were down. ").words(text::names(&on, NAMES));
                        }
                        say = say
                            .words(if on.len() == 1 { " was" } else { " were" })
                            .words(" still down when it ended");
                    }
                    Some(to) => {
                        // Between the two times as they are told, so that
                        // no reader finds 04:36 and 04:37 beside each other
                        // and nothing said of it.
                        let late = to.div_euclid(MINUTE) - work.agreed_until.div_euclid(MINUTE);
                        say = say
                            .words(if many { " were" } else { " was" })
                            .words(" down until ")
                            .moment(self.moment(to));
                        if late > 0 {
                            tone = Tone::Warn;
                            say = say.words(format!(
                                ", {} after the agreed end",
                                duration(late * MINUTE)
                            ));
                        }
                    }
                }
                let already: Vec<&Event> = mine
                    .iter()
                    .copied()
                    .filter(|event| work.preceded_by(event))
                    .collect();
                if !already.is_empty() {
                    say = if already.len() == mine.len() {
                        say.words(", and had been down before it began")
                    } else {
                        self.all_of(say.words(". "), &already)
                            .words(" had been down before it began")
                    };
                }
                if work.also_down > 0 {
                    say = say.words(match work.also_down {
                        1 => ". 1 more device it covers was down while it ran".to_string(),
                        many => format!(". {many} more devices it covers were down while it ran"),
                    });
                }
            }
            (None, Some(at)) => {
                say = say
                    .words(". It was removed at ")
                    .moment(self.moment(at))
                    .words(", and what it covered with it");
            }
            // Down with more than this work covers, and told there. Which of
            // them is down now stands there as well.
            (None, None) if work.also_down > 0 => {
                let goes_on = work.until > self.period.until;
                if goes_on {
                    end = None;
                }
                say = say
                    .words(if goes_on {
                        ". It is still going on. "
                    } else {
                        ". "
                    })
                    .words(match (work.also_down, work.devices) {
                        (_, 1) => "The one device it covers was down while it ran".to_string(),
                        (1, all) => {
                            format!("1 of the {all} devices it covers was down while it ran")
                        }
                        (down, all) => {
                            format!("{down} of the {all} devices it covers were down while it ran")
                        }
                    })
                    .words(unseen_of(work));
            }
            // A device nobody watches may have been down for hours.
            (None, None) if work.until > self.period.until => {
                end = None;
                say = say.words(match (work.devices, seen, unseen) {
                    (0, ..) => ". It is still going on, and covers no device",
                    (_, 0, _) => {
                        ". It is still going on; whether anything it covers is down is not known"
                    }
                    (_, _, 0) => ". It is still going on; nothing it covers is down",
                    _ => {
                        ". It is still going on; nothing it covers is down, as far as it is watched"
                    }
                });
            }
            (None, None) => {
                say = say.words(match (work.devices, seen, unseen) {
                    (0, ..) => ". It covers no device".to_string(),
                    (_, 0, _) => format!(
                        ". Whether anything it covers went down is not known{}",
                        if work.not_measured == 0 {
                            ": none of it is watched"
                        } else {
                            ""
                        }
                    ),
                    (1, ..) => ". The one device it covers did not go down".to_string(),
                    (all, _, 0) => format!(". None of the {all} devices it covers went down"),
                    (all, seen, _) => format!(
                        ". Of the {all} devices it covers {seen} did not go down{}",
                        unseen_of(work)
                    ),
                });
            }
        }
        if !work.note.trim().is_empty() {
            say = say.words(format!(". “{}”", text::cut(&work.note, WORDS)));
        }
        say = quoted(say, mine.iter().flat_map(|event| &event.notes));
        let from = work
            .down
            .as_ref()
            .map_or(work.agreed_from, |down| down.from.min(work.agreed_from));
        Line {
            when: match end {
                Some(end) => self.span(from, end),
                None => self.since(from),
            },
            ..say.line()
        }
        .toned(tone)
        .lab(!mine.is_empty() && mine.iter().all(|event| event.lab))
        .with(
            mine.iter()
                .flat_map(|event| self.event(event).more)
                .collect(),
        )
    }

    // ----------------------------------------------------------- incidents

    fn incidents(&mut self, incidents: Read<Incidents>) {
        let incidents = match incidents {
            Read::Here(incidents) => incidents,
            Read::Missing(why) => return self.missing("incidents", "Incidents", why),
            Read::Never => return,
        };
        // What is open comes first, the worst of it at the top.
        let mut open: Vec<&Told<HandedIncident>> = incidents.open.iter().collect();
        open.sort_by_key(|told| (told.item.head.severity, told.item.head.started_at));
        let mut lines: Vec<Line> = open.iter().map(|told| self.incident(&told.item)).collect();
        // What is over follows in the order of the night.
        let mut resolved: Vec<&Told<HandedIncident>> = incidents.resolved.iter().collect();
        resolved.sort_by_key(|told| told.item.head.started_at);
        let (known, new): (Vec<_>, Vec<_>) = resolved.into_iter().partition(|told| told.known);
        lines.extend(new.iter().map(|told| self.incident(&told.item)));
        // One that was opened in the shift and is in neither list: reopened
        // and resolved again after the period, by whoever saved it late.
        for told in &incidents.opened {
            let listed = |list: &[Told<HandedIncident>]| {
                list.iter()
                    .any(|other| other.item.head.id == told.item.head.id)
            };
            if !listed(&incidents.open) && !listed(&incidents.resolved) {
                lines.push(self.incident(&told.item));
            }
        }
        let known: Vec<Line> = known.iter().map(|told| self.incident(&told.item)).collect();
        if known.is_empty() && lines.is_empty() {
            self.nothing.push("incidents");
        }
        self.fold(
            known.len(),
            "resolved incident",
            "resolved incidents",
            known,
        );
        if !lines.is_empty() {
            self.section("incidents", "Incidents", lines);
        }
    }

    fn incident(&self, incident: &HandedIncident) -> Line {
        let head = &incident.head;
        let severity = match head.severity {
            crate::model::Severity::Sev1 => "Sev 1",
            crate::model::Severity::Sev2 => "Sev 2",
            crate::model::Severity::Sev3 => "Sev 3",
            crate::model::Severity::Sev4 => "Sev 4",
        };
        let state = match head.state {
            State::Open => "open",
            State::Mitigated => "mitigated",
            State::Resolved => "resolved",
        };
        let mut say = Say::default()
            .link(&head.title, Target::new("incident", &head.id))
            .words(format!(" ({severity}, {state})"));
        if head.state.is_open() {
            say = say.words(match head.assignee.trim() {
                "" => ", nobody has it".to_string(),
                who => format!(", {} has it", text::one_line(who)),
            });
        }
        // What was found out, once it was; until then what is known.
        let account = match (head.state.is_open(), incident.cause.trim()) {
            (_, cause) if !cause.is_empty() => cause,
            _ => head.summary.trim(),
        };
        if !account.is_empty() {
            say = say.words(format!(". {}", text::cut(account, WORDS)));
        }
        Line {
            when: match head.resolved_at {
                Some(at) => self.span(head.started_at, at),
                None => self.since(head.started_at),
            },
            ..say.line()
        }
        .toned(match (head.state, head.severity) {
            (State::Resolved, _) => Tone::Good,
            (_, crate::model::Severity::Sev1 | crate::model::Severity::Sev2) => Tone::Bad,
            _ => Tone::Warn,
        })
        .lab(!head.devices.is_empty() && head.devices.iter().all(|device| device.lab))
    }

    // -------------------------------------------------------------- alerts

    fn alerts(&mut self, alerts: Read<Alerts>, events: &[Event]) {
        let alerts = match alerts {
            Read::Here(alerts) => alerts,
            Read::Missing(why) => return self.missing("open", "Alerts", why),
            Read::Never => return,
        };
        let end = self.period.until;
        let quiet = |alert: &AlertRef| alert.snoozed_until.is_some_and(|until| until > end);
        let is_taken = |alert: &AlertRef| alert.state == "acknowledged";
        let open = |known: bool| {
            alerts
                .still_open
                .iter()
                .filter(move |told| told.known == known)
                .map(|told| &told.item)
        };

        // ---- nobody has them
        let mut lines = self.kinds(open(false).filter(|alert| !quiet(alert) && !is_taken(alert)));
        let untaken = open(false)
            .filter(|alert| !quiet(alert) && !is_taken(alert))
            .count();
        if alerts.truncated {
            lines.push(
                Say::default()
                    .words("There are more alerts than one handover reads; the oldest are not here")
                    .line()
                    .toned(Tone::Warn),
            );
        }
        let old: Vec<&AlertRef> = open(true)
            .filter(|alert| !quiet(alert) && !is_taken(alert))
            .collect();
        let old_lines = self.kinds(old.iter().copied());
        if old.is_empty() && lines.is_empty() {
            self.nothing.push("alerts that nobody has");
        }
        self.fold(
            old.len(),
            "alert that nobody has",
            "alerts that nobody has",
            old_lines,
        );
        if !lines.is_empty() {
            self.section(
                "open",
                format!("Open, and nobody has it ({untaken})"),
                lines,
            );
        }

        // ---- somebody has them, or they are quiet for a while
        let told_there: BTreeSet<&str> = events
            .iter()
            .flat_map(|event| &event.notes)
            .map(|note| note.alert_id.as_str())
            .collect();
        let mut taken = self.taken(&alerts, &told_there, false);
        // One that stays quiet for weeks is told once. In the handovers after
        // that it is known, until the night before it comes back.
        let soon = end.saturating_add(DAY_MS);
        let (resting, quiet_ones): (Vec<&Told<AlertRef>>, Vec<&Told<AlertRef>>) = alerts
            .still_open
            .iter()
            .filter(|told| quiet(&told.item))
            .partition(|told| told.known && told.item.snoozed_until.is_some_and(|at| at > soon));
        taken.extend(self.quiet(&alerts, &quiet_ones));
        self.fold(
            resting.len(),
            "alert that is quiet",
            "alerts that are quiet",
            self.quiet(&alerts, &resting),
        );
        let known_count = open(true)
            .filter(|alert| !quiet(alert) && is_taken(alert))
            .count();
        let known_lines = self.taken(&alerts, &told_there, true);
        self.fold(
            known_count,
            "alert that somebody has",
            "alerts that somebody has",
            known_lines,
        );
        if !taken.is_empty() {
            self.section("taken", "Taken", taken);
        }
    }

    /// Alerts that are quiet for a while, one line for those that somebody
    /// made quiet together: until the same minute, of one kind, with the same
    /// words.
    fn quiet(&self, alerts: &Alerts, quiet: &[&Told<AlertRef>]) -> Vec<Line> {
        type Together = (i64, String, Vec<String>, String);
        let mut groups: BTreeMap<Together, Vec<&AlertRef>> = BTreeMap::new();
        for told in quiet {
            let alert = &told.item;
            let until = alert.snoozed_until.unwrap_or_default();
            // Taken with a word first and made quiet afterwards: whoever
            // sees it come back wants to know the word.
            let written = alerts
                .taken
                .iter()
                .filter(|told| told.item.alert_id == alert.id)
                .map(|told| told.item.note.as_str())
                .chain(alert.ack_note.as_deref());
            // Nothing rings for it now, so here is the one place to hear it.
            let worse = alert.worse_than.map_or_else(String::new, |was| {
                format!(
                    ", {} now and {} in the last handover",
                    alert.severity.as_str(),
                    was.as_str()
                )
            });
            groups
                .entry((
                    until.div_euclid(MINUTE),
                    kind_of(alert),
                    once_each(written),
                    worse,
                ))
                .or_default()
                .push(alert);
        }
        groups
            .into_iter()
            .map(|((_, kind, said, worse), mut alerts)| {
                alerts.sort_by_key(|alert| alert.started_at);
                let until = alerts[0].snoozed_until.unwrap_or_default();
                let mut say = Say::default()
                    .words("Quiet until ")
                    .moment(self.moment(until))
                    .words(": ");
                say = match alerts.as_slice() {
                    [only] => {
                        let say = say.link(&only.title, Target::new("alert", &only.id));
                        self.on_device(say, only)
                    }
                    many => say.words(format!("{} × {kind}{}", many.len(), on_which(many))),
                }
                .words(worse);
                if !said.is_empty() {
                    say = say.words(format!(": {}", in_quotes(&said)));
                }
                Line {
                    when: self.since(alerts[0].started_at),
                    ..say.line()
                }
                .toned(Tone::Warn)
                .lab(alerts.iter().all(|alert| alert.lab))
                .with(if alerts.len() > 1 {
                    alerts.iter().map(|alert| self.alert(alert)).collect()
                } else {
                    Vec::new()
                })
            })
            .collect()
    }

    fn on_device(&self, say: Say, alert: &AlertRef) -> Say {
        match (&alert.device_id, &alert.device) {
            // Most titles name the device themselves.
            (Some(id), Some(name)) if !alert.title.contains(name.as_str()) => {
                say.words(" on ").link(name, Target::new("device", id))
            }
            _ => say,
        }
    }

    fn alert(&self, alert: &AlertRef) -> Line {
        let say = Say::default().link(&alert.title, Target::new("alert", &alert.id));
        Line {
            when: self.since(alert.started_at),
            ..self.on_device(say, alert).line()
        }
        .lab(alert.lab)
    }

    /// Alerts put together by what they are about: thirty rows of one kind
    /// are one thing to look at.
    fn kinds<'a>(&self, alerts: impl Iterator<Item = &'a AlertRef>) -> Vec<Line> {
        let mut kinds: BTreeMap<(std::cmp::Reverse<Severity>, String), Vec<&AlertRef>> =
            BTreeMap::new();
        for alert in alerts {
            kinds
                .entry((std::cmp::Reverse(alert.severity), kind_of(alert)))
                .or_default()
                .push(alert);
        }
        let mut lines: Vec<(std::cmp::Reverse<Severity>, usize, i64, Line)> = Vec::new();
        for ((severity, kind), mut alerts) in kinds {
            alerts.sort_by_key(|alert| alert.started_at);
            let first = alerts[0].started_at;
            let count = alerts.len();
            let line = if let [only] = alerts.as_slice() {
                let mut line = self.alert(only);
                line.parts.push(Part::Words {
                    text: format!(" ({})", severity.0.as_str()),
                    to: None,
                });
                line
            } else {
                Line {
                    when: self.since(first),
                    ..Say::default()
                        .words(format!(
                            "{count} × {kind} ({}){}",
                            severity.0.as_str(),
                            on_which(&alerts)
                        ))
                        .line()
                }
                .lab(alerts.iter().all(|alert| alert.lab))
                .with(alerts.iter().map(|alert| self.alert(alert)).collect())
            };
            let line = match severity.0 {
                Severity::Critical | Severity::High => line.toned(Tone::Bad),
                Severity::Medium => line.toned(Tone::Warn),
                Severity::Low | Severity::Info => line,
            };
            lines.push((severity, usize::MAX - count, first, line));
        }
        lines.sort_by_key(|(severity, fewer, first, _)| (*severity, *fewer, *first));
        lines.into_iter().map(|(_, _, _, line)| line).collect()
    }

    /// What people wrote when they took an alert, one line for one thing
    /// written: the same note on twenty-four alerts was one decision.
    fn taken(&self, alerts: &Alerts, told_there: &BTreeSet<&str>, known: bool) -> Vec<Line> {
        struct Word<'a> {
            title: &'a str,
            alert_id: &'a str,
            device: Option<(&'a str, &'a str)>,
            kind: String,
            lab: bool,
            resolved: bool,
            said: Vec<(i64, &'a str)>,
        }
        let mut words: BTreeMap<&str, Word> = BTreeMap::new();
        let quiet = |alert: &AlertRef| {
            alert
                .snoozed_until
                .is_some_and(|until| until > self.period.until)
        };
        for told in &alerts.still_open {
            let alert = &told.item;
            if told.known != known || alert.state != "acknowledged" || quiet(alert) {
                continue;
            }
            words.insert(
                &alert.id,
                Word {
                    title: &alert.title,
                    alert_id: &alert.id,
                    device: alert.device_id.as_deref().zip(alert.device.as_deref()),
                    kind: kind_of(alert),
                    lab: alert.lab,
                    resolved: false,
                    said: Vec::new(),
                },
            );
        }
        for told in &alerts.taken {
            let taken = &told.item;
            if told.known != known {
                continue;
            }
            let open = words.contains_key(taken.alert_id.as_str());
            // One that is over is told with its event, if it has one; one
            // that is over and about which nobody said a word is not news.
            if !open
                && (taken.open
                    || taken.note.trim().is_empty()
                    || told_there.contains(taken.alert_id.as_str()))
            {
                continue;
            }
            let word = words.entry(&taken.alert_id).or_insert_with(|| Word {
                title: &taken.title,
                alert_id: &taken.alert_id,
                device: taken
                    .device
                    .as_ref()
                    .map(|device| (device.id.as_str(), device.name.as_str())),
                kind: taken.title.clone(),
                lab: taken.device.as_ref().is_some_and(|device| device.lab),
                resolved: true,
                said: Vec::new(),
            });
            word.said.push((taken.at, taken.note.trim()));
        }
        // The last note of an alert taken before this period, or by a
        // version that kept no more than that.
        for told in &alerts.still_open {
            let alert = &told.item;
            if let Some(word) = words.get_mut(alert.id.as_str())
                && word.said.is_empty()
            {
                word.said.push((
                    alert.acked_at.unwrap_or(alert.started_at),
                    alert.ack_note.as_deref().unwrap_or_default().trim(),
                ));
            }
        }
        let mut groups: BTreeMap<(bool, Vec<String>), Vec<Word>> = BTreeMap::new();
        for mut word in words.into_values() {
            word.said.sort_by_key(|(at, _)| *at);
            let said = once_each(word.said.iter().map(|(_, note)| *note));
            groups.entry((word.resolved, said)).or_default().push(word);
        }
        let mut lines: Vec<(i64, Line)> = groups
            .into_iter()
            .map(|((resolved, said), mut words)| {
                words.sort_by(|a, b| {
                    natural(
                        a.device.map(|(_, name)| name).unwrap_or_default(),
                        b.device.map(|(_, name)| name).unwrap_or_default(),
                    )
                });
                let times: Vec<i64> = words
                    .iter()
                    .flat_map(|word| word.said.iter().map(|(at, _)| *at))
                    .collect();
                let first = times.iter().copied().min().unwrap_or_default();
                let last = times.iter().copied().max().unwrap_or_default();
                let single = |word: &Word| {
                    let mut say =
                        Say::default().link(word.title, Target::new("alert", word.alert_id));
                    if let Some((id, name)) = word.device
                        && !word.title.contains(name)
                    {
                        say = say.words(" on ").link(name, Target::new("device", id));
                    }
                    say
                };
                let mut say = match words.as_slice() {
                    [only] => single(only),
                    many => {
                        let kinds: BTreeSet<&str> =
                            many.iter().map(|word| word.kind.as_str()).collect();
                        let mut names: Vec<&str> = many
                            .iter()
                            .filter_map(|word| word.device.map(|(_, name)| name))
                            .collect();
                        names.dedup();
                        let what = match kinds.iter().next() {
                            Some(kind) if kinds.len() == 1 => {
                                format!("{} × {kind}", many.len())
                            }
                            _ => format!("{} alerts", many.len()),
                        };
                        Say::default().words(match names.len() {
                            0 => what,
                            count if count <= NAMES => {
                                format!("{what} on {}", text::names(&names, NAMES))
                            }
                            count => format!("{what} on {count} devices"),
                        })
                    }
                };
                if resolved {
                    say = say.words(", over by now");
                }
                say = match said.is_empty() {
                    true => say.words("; nothing was written"),
                    false => say.words(format!(": {}", in_quotes(&said))),
                };
                let more = if words.len() > 1 {
                    words.iter().map(|word| single(word).line()).collect()
                } else {
                    Vec::new()
                };
                let line = Line {
                    when: self.span(first, last),
                    ..say.line()
                }
                .lab(words.iter().all(|word| word.lab))
                .with(more);
                (first, line)
            })
            .collect();
        lines.sort_by_key(|(first, _)| *first);
        lines.into_iter().map(|(_, line)| line).collect()
    }

    // --------------------------------------------- changes, configuration

    fn changes(
        &mut self,
        changes: Read<ChangesMade>,
        moved: Read<Vec<Told<ConfigMoved>>>,
        cut: &[String],
    ) {
        let mut lines: Vec<Line> = Vec::new();
        let mut missing: Vec<(&str, Missing)> = Vec::new();
        let mut listed: BTreeSet<String> = BTreeSet::new();
        match changes {
            Read::Here(changes) => {
                for change in &changes.awaiting_approval {
                    lines.push(self.change(change, "waits for approval", Tone::Warn));
                }
                for (told, tone) in changes
                    .failed_or_rolled_back
                    .iter()
                    .map(|told| (told, Tone::Bad))
                    .chain(changes.applied.iter().map(|told| (told, Tone::Good)))
                {
                    listed.insert(told.item.id.clone());
                    let line = self.change(&told.item, state_words(&told.item.state), tone);
                    if told.known {
                        self.fold(1, "change", "changes", vec![line]);
                    } else {
                        lines.push(line);
                    }
                }
                if changes.applied.is_empty()
                    && changes.failed_or_rolled_back.is_empty()
                    && changes.awaiting_approval.is_empty()
                {
                    self.nothing.push("changes");
                }
                if changes.truncated {
                    lines.push(
                        Say::default()
                            .words("There are more changes than one handover reads; the oldest are not here")
                            .line()
                            .toned(Tone::Warn),
                    );
                }
            }
            Read::Missing(why) => missing.push(("Changes", why)),
            Read::Never => {}
        }
        match moved {
            Read::Here(moved) => {
                let moves: Vec<&Told<ConfigMoved>> = moved
                    .iter()
                    .filter(|told| !told.item.change.first)
                    .collect();
                if moves.is_empty() {
                    self.nothing.push("configuration changes");
                }
                lines.extend(self.moved(&moves, &listed, false));
                let known = self.moved(&moves, &listed, true);
                self.fold(
                    known.len(),
                    "configuration change",
                    "configuration changes",
                    known,
                );
                for known in [false, true] {
                    let first: Vec<&ConfigMoved> = moved
                        .iter()
                        .filter(|told| told.item.change.first && told.known == known)
                        .map(|told| &told.item)
                        .collect();
                    if first.is_empty() {
                        continue;
                    }
                    let line = self.first_backups(&first);
                    if known {
                        self.fold(first.len(), "first backup", "first backups", vec![line]);
                    } else {
                        lines.push(line);
                    }
                }
            }
            Read::Missing(why) => missing.push(("Configuration changes", why)),
            Read::Never => {}
        }
        if !cut.is_empty() {
            let names: Vec<&str> = cut.iter().map(String::as_str).collect();
            lines.push(
                Say::default()
                    .words(format!(
                        "{} changed more often than one handover reads; the oldest of it is not here",
                        text::names(&names, NAMES)
                    ))
                    .line()
                    .toned(Tone::Warn),
            );
        }
        if !lines.is_empty() {
            self.section("changes", "Changes and configuration", lines);
        }
        for (heading, why) in missing {
            self.missing("changes", heading, why);
        }
    }

    fn change(&self, change: &ChangeRef, what: &str, tone: Tone) -> Line {
        let mut say = Say::default()
            .link(&change.title, Target::new("change", &change.id))
            .words(format!(" {what}"));
        if let Some(ticket) = change.ticket.as_deref().filter(|ticket| !ticket.is_empty()) {
            say = say.words(format!(" ({})", text::one_line(ticket)));
        }
        Line {
            when: if tone == Tone::Warn {
                self.since(change.created_at)
            } else {
                self.at(change.updated_at)
            },
            ..say.line()
        }
        .toned(tone)
    }

    /// Configurations that moved, one line per device and per hand: what no
    /// change of ours did, what is not known, and what a change did that is
    /// not in the list above.
    fn moved(
        &self,
        moved: &[&Told<ConfigMoved>],
        listed: &BTreeSet<String>,
        known: bool,
    ) -> Vec<Line> {
        #[derive(PartialEq, Eq, PartialOrd, Ord, Clone)]
        enum Hand {
            Outside,
            Unknown(String),
            Change(String, String, &'static str),
        }
        impl Hand {
            /// What somebody has to look into comes first.
            fn rank(&self) -> u8 {
                match self {
                    Hand::Outside => 0,
                    Hand::Unknown(_) => 1,
                    Hand::Change(..) => 2,
                }
            }
        }
        let mut hands: BTreeMap<(Hand, String), Vec<&ConfigMoved>> = BTreeMap::new();
        for told in moved.iter().filter(|told| told.known == known) {
            let moved = &told.item;
            let hand = match (&moved.made_by, moved.unplanned) {
                // The change's own line is the place to read about it.
                (Some(by), _) if listed.contains(&by.id) && by.fate().is_empty() => continue,
                (Some(by), _) => Hand::Change(by.id.clone(), by.title.clone(), by.fate()),
                (None, true) => Hand::Outside,
                (None, false) => Hand::Unknown(moved.why.clone().unwrap_or_default()),
            };
            hands
                .entry((hand, moved.change.device_id.clone()))
                .or_default()
                .push(moved);
        }
        let mut hands: Vec<((Hand, String), Vec<&ConfigMoved>)> = hands.into_iter().collect();
        for (_, moved) in &mut hands {
            moved.sort_by_key(|moved| moved.change.at);
        }
        hands.sort_by_cached_key(|((hand, _), moved)| {
            (hand.rank(), moved[0].change.at, moved[0].device.clone())
        });
        hands
            .into_iter()
            .map(|((hand, device_id), moved)| {
                let newest = moved[moved.len() - 1];
                let first = moved[0].change.at;
                let last = newest.change.at;
                // To the history of that very device, where the difference
                // of that night is.
                let mut say = Say::default().link(
                    &newest.device,
                    Target {
                        device_id: Some(device_id),
                        ..Target::new("config_version", &newest.change.version_id.to_string())
                    },
                );
                let sum = |lines: fn(&ConfigMoved) -> Option<usize>| -> Option<usize> {
                    moved.iter().map(|moved| lines(moved)).sum()
                };
                let size = match (
                    sum(|moved| moved.change.lines_added),
                    sum(|moved| moved.change.lines_removed),
                ) {
                    (Some(added), Some(removed)) => format!(" (+{added} −{removed} lines)"),
                    _ => String::new(),
                };
                let times = match moved.len() {
                    1 => String::new(),
                    count => format!(" {count} times"),
                };
                // The time of the line is when it was seen. When it was made is
                // only known to be after the capture before that.
                let after = |say: Say| match moved[0].change.previous_at {
                    Some(at) => say.words(" after ").moment(self.moment(at)),
                    None => say,
                };
                let who = moved
                    .iter()
                    .filter_map(|moved| moved.who.as_deref())
                    .collect::<BTreeSet<_>>()
                    .into_iter()
                    .map(text::one_line)
                    .collect::<Vec<_>>();
                let who = if who.is_empty() {
                    String::new()
                } else {
                    let names: Vec<&str> = who.iter().map(String::as_str).collect();
                    format!("; its log names {}", text::names(&names, NAMES))
                };
                let mut tone = Tone::Warn;
                say = match &hand {
                    Hand::Outside => after(say.words(format!(" was changed{times} by hand")))
                        .words(format!("{size}: no change made here did it{who}")),
                    Hand::Unknown(why) => {
                        after(say.words(format!(" was changed{times}"))).words(format!(
                            "{size}; whether a change made here did it is not known{}{who}",
                            match why.as_str() {
                                "" => String::new(),
                                why => format!(" ({why})"),
                            }
                        ))
                    }
                    Hand::Change(id, title, fate) => {
                        tone = Tone::Good;
                        say.words(format!(" was changed{times}{size} by "))
                            .link(title, Target::new("change", id))
                            .words(fate)
                    }
                };
                Line {
                    when: self.span(first, last),
                    ..say.line()
                }
                .toned(tone)
                .lab(newest.lab)
            })
            .collect()
    }

    fn first_backups(&self, first: &[&ConfigMoved]) -> Line {
        let mut named: Vec<(&str, &str, i64)> = first
            .iter()
            .map(|moved| {
                (
                    moved.device.as_str(),
                    moved.change.device_id.as_str(),
                    moved.change.at,
                )
            })
            .collect();
        named.sort_by(|a, b| natural(a.0, b.0));
        let names: Vec<&str> = named.iter().map(|(name, _, _)| *name).collect();
        let times = || first.iter().map(|moved| moved.change.at);
        Line {
            when: self.span(
                times().min().unwrap_or_default(),
                times().max().unwrap_or_default(),
            ),
            ..match named.as_slice() {
                [(name, id, _)] => Say::default()
                    .link(name, Target::new("device", id))
                    .words(" was backed up for the first time"),
                _ if names.len() <= NAMES => Say::default().words(format!(
                    "{} were backed up for the first time",
                    text::names(&names, NAMES)
                )),
                _ => Say::default().words(format!(
                    "{} devices were backed up for the first time",
                    names.len()
                )),
            }
            .line()
        }
        .lab(first.iter().all(|moved| moved.lab))
        .with(if names.len() > 1 {
            named
                .iter()
                .map(|(name, id, at)| Line {
                    when: self.at(*at),
                    ..Say::default().link(name, Target::new("device", id)).line()
                })
                .collect()
        } else {
            Vec::new()
        })
    }

    // ------------------------------------------------------------- devices

    fn devices(&mut self, devices: Read<DevicesMoved>, events: &[Event]) {
        // Missing was said where the outages would have been.
        let Read::Here(devices) = devices else {
            return;
        };
        let mut lines = Vec::new();
        let down: BTreeSet<&str> = events
            .iter()
            .filter(|event| event.ongoing)
            .flat_map(|event| &event.devices)
            .filter(|part| part.ongoing)
            .map(|part| part.device.id.as_str())
            .collect();
        let silent: Vec<&DeviceRef> = devices
            .unreachable_now
            .iter()
            .filter(|device| !down.contains(device.id.as_str()))
            .collect();
        if !silent.is_empty() {
            let names: Vec<&str> = silent.iter().map(|device| device.name.as_str()).collect();
            let line = match silent.as_slice() {
                [only] => Say::default().device(only).words(" does not answer now"),
                _ => Say::default()
                    .words(format!("{} do not answer now", text::names(&names, NAMES))),
            }
            .line()
            .toned(Tone::Bad)
            .lab(silent.iter().all(|device| device.lab));
            lines.push(if silent.len() > 1 {
                line.with(self.each(&silent))
            } else {
                line
            });
        }
        for known in [false, true] {
            let added: Vec<&DeviceRef> = devices
                .added
                .iter()
                .filter(|told| told.known == known)
                .map(|told| &told.item)
                .collect();
            if added.is_empty() {
                continue;
            }
            let mut names: Vec<&str> = added.iter().map(|device| device.name.as_str()).collect();
            names.sort_by(|a, b| natural(a, b));
            let line = match added.as_slice() {
                [only] => Say::default()
                    .device(only)
                    .words(" is new in the inventory"),
                _ => Say::default().words(format!(
                    "{} devices are new in the inventory: {}",
                    names.len(),
                    text::names(&names, NAMES)
                )),
            }
            .line()
            .lab(added.iter().all(|device| device.lab))
            .with(if added.len() > 1 {
                self.each(&added)
            } else {
                Vec::new()
            });
            if known {
                self.fold(added.len(), "new device", "new devices", vec![line]);
            } else {
                lines.push(line);
            }
        }
        for removed in &devices.removed {
            // It has no page any more. What is left of it is in the audit
            // trail, and so is who deleted it.
            let say = match &removed.item.device_id {
                Some(id) => Say::default().link(
                    &removed.item.name,
                    Target {
                        device_id: Some(id.clone()),
                        ..Target::new(
                            "audit",
                            removed.item.from.trim_start_matches("audit entry "),
                        )
                    },
                ),
                None => Say::default().words(text::one_line(&removed.item.name)),
            };
            let line = Line {
                when: self.at(removed.item.at),
                ..say.words(" was deleted from the inventory").line()
            };
            if removed.known {
                self.fold(1, "deleted device", "deleted devices", vec![line]);
            } else {
                lines.push(line);
            }
        }
        let unwatched = devices.without_reachability_samples;
        if unwatched > 0 {
            lines.push(
                Say::default()
                    .words(format!(
                        "{} never been watched, so whether {} went down is not known",
                        counted(unwatched, "device has", "devices have"),
                        if unwatched == 1 { "it" } else { "they" }
                    ))
                    .line(),
            );
        }
        let unrecorded = devices.not_recorded;
        if unrecorded > 0 {
            lines.push(
                Say::default()
                    .words(format!(
                        "Nothing was recorded of {} in this shift, so whether {} went down is \
                         not known",
                        counted(unrecorded, "device", "devices"),
                        if unrecorded == 1 { "it" } else { "they" }
                    ))
                    .line()
                    .toned(Tone::Warn),
            );
        }
        if devices.not_measured > 0 {
            lines.push(
                Say::default()
                    .words(format!(
                        "There are more devices than one handover measures: whether {} went down \
                         is not known",
                        match devices.not_measured {
                            1 => "one of them".to_string(),
                            many => format!("{many} of them"),
                        }
                    ))
                    .line()
                    .toned(Tone::Warn),
            );
        }
        if !lines.is_empty() {
            self.section("devices", "Devices", lines);
        }
    }

    fn each(&self, devices: &[&DeviceRef]) -> Vec<Line> {
        let mut devices = devices.to_vec();
        devices.sort_by(|a, b| natural(&a.name, &b.name));
        devices
            .into_iter()
            .map(|device| Say::default().device(device).line().lab(device.lab))
            .collect()
    }

    // --------------------------------------------------------- what failed

    /// `kept_from` is when the oldest job that is kept ended, if that was
    /// after the shift began.
    fn failed(
        &mut self,
        backups: Read<Backups>,
        jobs: Read<Vec<Told<JobRef>>>,
        kept_from: Option<i64>,
    ) {
        let mut lines = Vec::new();
        let mut missing: Vec<(&str, Missing)> = Vec::new();
        match backups {
            Read::Here(backups) => {
                if backups.failed.is_empty() {
                    self.nothing.push("failed backups");
                }
                for known in [false, true] {
                    // Thirty devices that refuse the same login are one line.
                    let mut errors: BTreeMap<String, Vec<(&str, &str)>> = BTreeMap::new();
                    for told in backups.failed.iter().filter(|told| told.known == known) {
                        errors
                            .entry(text::cut(&told.item.error, WORDS))
                            .or_default()
                            .push((told.item.device.as_str(), told.item.device_id.as_str()));
                    }
                    for (error, mut devices) in errors {
                        devices.sort_by(|a, b| natural(a.0, b.0));
                        let names: Vec<&str> = devices.iter().map(|(name, _)| *name).collect();
                        let say = Say::default().words("The backup of ");
                        let line = match devices.as_slice() {
                            [(name, id)] => say.link(name, Target::new("device", id)),
                            _ => say.words(text::names(&names, NAMES)),
                        }
                        .words(format!(" failed: {error}"))
                        .line()
                        .toned(Tone::Bad);
                        let line = if devices.len() > 1 {
                            line.with(
                                devices
                                    .iter()
                                    .map(|(name, id)| {
                                        Say::default().link(name, Target::new("device", id)).line()
                                    })
                                    .collect(),
                            )
                        } else {
                            line
                        };
                        if known {
                            self.fold(names.len(), "failed backup", "failed backups", vec![line]);
                        } else {
                            lines.push(line);
                        }
                    }
                }
            }
            Read::Missing(why) => missing.push(("Backups", why)),
            Read::Never => {}
        }
        match jobs {
            Read::Here(jobs) => {
                if jobs.is_empty() && kept_from.is_none() {
                    self.nothing.push("failed jobs");
                }
                // First those that did nothing at all.
                let (all, some): (Vec<_>, Vec<_>) = jobs
                    .iter()
                    .partition(|told| told.item.state == JobState::Failed);
                for told in all.into_iter().chain(some) {
                    let job = &told.item;
                    let for_all = job.state == JobState::Failed;
                    let mut say = Say::default().link(&job.title, Target::new("job", &job.id));
                    if for_all {
                        say = say.words(" failed");
                        if let Some(error) = job.error.as_deref().filter(|error| !error.is_empty())
                        {
                            say = say.words(format!(": {}", text::cut(error, WORDS)));
                        }
                    } else {
                        // In its own words: "6 of 40 failed".
                        say = say.words(match job.message.trim() {
                            "" => format!(
                                " failed for {}",
                                counted(job.failed.len(), "device", "devices")
                            ),
                            said => format!(": {}", text::cut(said, WORDS)),
                        });
                    }
                    let line = Line {
                        when: job.finished_at.and_then(|at| self.at(at)),
                        ..say.line()
                    }
                    .toned(if for_all { Tone::Bad } else { Tone::Warn });
                    if told.known {
                        self.fold(1, "failed job", "failed jobs", vec![line]);
                    } else {
                        lines.push(line);
                    }
                }
            }
            Read::Missing(why) => missing.push(("Jobs", why)),
            Read::Never => {}
        }
        if let Some(from) = kept_from {
            lines.push(
                Say::default()
                    .words("The oldest job that is still kept ended at ")
                    .moment(self.moment(from))
                    .words(": whether one that ended before it failed is not known")
                    .line()
                    .toned(Tone::Warn),
            );
        }
        if !lines.is_empty() {
            self.section("failed", "What failed", lines);
        }
        for (heading, why) in missing {
            self.missing("failed", heading, why);
        }
    }

    // ------------------------------------------------------------ evidence

    fn evidence(&mut self, evidence: Read<Kept>) {
        let kept = match evidence {
            Read::Here(kept) => kept,
            Read::Missing(why) => return self.missing("evidence", "Kept as evidence", why),
            Read::Never => return,
        };
        let line = |item: &Evidence| {
            let mut say = Say::default().link(&item.title, Target::new("evidence", &item.id));
            if let Some(device) = &item.source.device {
                say = say.words(format!(" ({})", text::one_line(device)));
            }
            Line {
                when: self.at(item.captured_at),
                ..say.line()
            }
            .lab(item.source.lab)
        };
        let (known, new): (Vec<_>, Vec<_>) = kept.captured.iter().partition(|told| told.known);
        let known: Vec<Line> = known.iter().map(|told| line(&told.item)).collect();
        let new: Vec<Line> = new.iter().map(|told| line(&told.item)).collect();
        if kept.captured.is_empty() {
            self.nothing.push("evidence");
        }
        self.fold(
            known.len(),
            "piece of evidence",
            "pieces of evidence",
            known,
        );
        if new.is_empty() {
            return;
        }
        // Past a handful it is a pile, and the pile has a page of its own.
        let lines = if new.len() <= 5 {
            new
        } else {
            vec![
                Say::default()
                    .words(format!("{} pieces of evidence were kept", new.len()))
                    .line()
                    .with(new),
            ]
        };
        self.section("evidence", "Kept as evidence", lines);
    }

    // --------------------------------------------------------- the last lines

    fn closing(&mut self, last: Read<Last>) {
        let folded = std::mem::take(&mut self.folded);
        if let Read::Here(last) = last
            && !folded.is_empty()
        {
            let counts: Vec<String> = folded
                .iter()
                .map(|folded| counted(folded.count, folded.one, folded.many))
                .collect();
            let more: Vec<Line> = folded.into_iter().flat_map(|folded| folded.lines).collect();
            let from = match last.author.trim() {
                "" => "The handover of ".to_string(),
                author => format!("The handover from {} of ", text::one_line(author)),
            };
            let line = Say::default()
                .link(from.trim_end(), Target::new("handover", &last.id))
                .words(" ")
                .moment(self.moment(last.period.until))
                .words(format!(
                    " has it already, and it has not changed since: {}",
                    counts.join(", ")
                ))
                .line()
                .with(more);
            self.section("known", "Known from the last handover", vec![line]);
        }
        let nothing = std::mem::take(&mut self.nothing);
        if !nothing.is_empty() {
            let line = Say::default()
                .words(format!(
                    "Also looked at, and nothing there: {}",
                    nothing.join(", ")
                ))
                .line();
            self.section("nothing", "Nothing else", vec![line]);
        }
    }
}

/// Everything told in full, as if there had been no handover before.
fn forget_known(value: &mut Value) {
    match value {
        Value::Object(fields) => {
            fields.remove("known");
            fields.values_mut().for_each(forget_known);
        }
        Value::Array(items) => items.iter_mut().for_each(forget_known),
        _ => {}
    }
}

/// What people wrote, once each: the same note on eleven alerts was one
/// thing said.
fn once_each<'a>(notes: impl Iterator<Item = &'a str>) -> Vec<String> {
    let mut said: Vec<String> = Vec::new();
    for note in notes {
        let note = note.trim();
        if !note.is_empty() && !said.iter().any(|known| known == note) {
            said.push(note.to_string());
        }
    }
    said
}

/// Several notes on one thing, as one was written after the other.
fn in_quotes(said: &[String]) -> String {
    let quoted: Vec<String> = said
        .iter()
        .map(|note| format!("“{}”", text::cut(note, WORDS)))
        .collect();
    quoted.join(", then ")
}

fn quoted<'a>(mut say: Say, notes: impl Iterator<Item = &'a Said>) -> Say {
    for note in once_each(notes.map(|note| note.text.as_str())) {
        say = say.words(format!(". “{}”", text::cut(&note, WORDS)));
    }
    say
}

/// Whether a sentence about them is about more than one device.
fn several(events: &[&Event]) -> bool {
    events
        .iter()
        .map(|event| event.devices.len())
        .sum::<usize>()
        != 1
}

/// The devices of planned work of which nobody can say how they did.
fn unseen_of(work: &PlannedWork) -> String {
    let unwatched = match work.unwatched {
        0 => String::new(),
        1 => ", 1 is not watched".to_string(),
        many => format!(", {many} are not watched"),
    };
    match work.not_measured {
        0 => unwatched,
        many => format!("{unwatched}, of {many} it is not known"),
    }
}

fn state_words(state: &str) -> &'static str {
    match state {
        "applied" => "was applied",
        "rolled_back" => "was rolled back",
        "partially_applied" => "was applied to some of its devices only",
        _ => "failed",
    }
}

/// What an alert is about, in a word or two: its rule, without the words the
/// program files rules under.
fn kind_of(alert: &AlertRef) -> String {
    let Some(rule) = alert.rule.as_deref() else {
        return text::one_line(&alert.title);
    };
    let bare = rule
        .strip_prefix("insight: ")
        .or_else(|| rule.strip_prefix("Detection: "))
        .unwrap_or(rule);
    let words = text::one_line(&bare.replace('_', " "));
    let mut letters = words.chars();
    match letters.next() {
        Some(first) => first.to_uppercase().chain(letters).collect(),
        None => text::one_line(&alert.title),
    }
}

/// The devices a group of alerts is on, once each.
fn on_which(alerts: &[&AlertRef]) -> String {
    let mut names: Vec<&str> = alerts
        .iter()
        .filter_map(|alert| alert.device.as_deref())
        .collect();
    names.sort_by(|a, b| natural(a, b));
    names.dedup();
    match names.len() {
        0 => String::new(),
        _ => format!(": {}", text::names(&names, NAMES)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;
    use serde_json::json;

    const HOUR: i64 = 60 * MINUTE;

    /// 2026-11-14 22:00 UTC, when a night shift begins.
    const SINCE: i64 = 20_771 * DAY_MS + 22 * HOUR;

    fn night() -> Period {
        Period {
            since: SINCE,
            until: SINCE + 8 * HOUR,
        }
    }

    /// The sheet as somebody whose clock is UTC reads it: a heading, and
    /// under it `when: what`.
    fn told(data: &Value, period: Period, last_is_there: bool) -> Vec<String> {
        let utc = Zone::resolve(Some(0)).unwrap();
        let mut lines = Vec::new();
        for section in compose(data, period, last_is_there).sections {
            lines.push(format!("# {}", section.heading));
            if let Some(missing) = section.missing {
                lines.push(format!("missing: {}", missing.message));
            }
            for line in &section.lines {
                let when = line.when.map(|when| when.on(&utc)).unwrap_or_default();
                lines.push(match when.as_str() {
                    "" => line.words(&utc),
                    when => format!("{when}: {}", line.words(&utc)),
                });
            }
        }
        lines
    }

    fn device(name: &str) -> Value {
        json!({"id": name.to_lowercase(), "name": name, "site": "HQ"})
    }

    /// A device's part in an event: gone at `at`, back at `to`.
    fn part(name: &str, at: i64, to: Option<i64>) -> Value {
        let mut part = device(name);
        part["at"] = json!(at);
        part["to"] = json!(to);
        part["down_ms"] = json!(to.unwrap_or(at + HOUR) - at);
        part["ongoing"] = json!(to.is_none());
        part
    }

    fn quiet_devices() -> Value {
        json!({"added": [], "removed": [], "went_down": [], "unreachable_now": [],
               "without_reachability_samples": 0, "not_measured": 0})
    }

    #[test]
    fn a_device_nobody_watches_and_one_that_was_not_looked_at_are_two_things() {
        let mut devices = quiet_devices();
        devices["without_reachability_samples"] = json!(1);
        devices["not_measured"] = json!(400);
        assert_eq!(
            told(&json!({"devices": devices, "happened": []}), night(), true)[..3],
            [
                "# Devices",
                "1 device has never been watched, so whether it went down is not known",
                "There are more devices than one handover measures: whether 400 of them went \
                 down is not known",
            ]
        );
    }

    #[test]
    fn a_shift_over_a_weekend_says_which_day() {
        let line =
            |at: i64| json!({"id": "l1", "at": at, "text": "Called the guard", "author": "Sara"});
        let weekend = Period {
            since: SINCE,
            until: SINCE + 3 * DAY_MS,
        };
        assert_eq!(
            told(&json!({"log": [line(SINCE + 25 * HOUR)]}), weekend, true),
            ["# Shift log", "2026-11-15 23:00: Called the guard — Sara"]
        );
        // In one night the time is enough, also after midnight…
        assert_eq!(
            told(&json!({"log": [line(SINCE + 5 * HOUR)]}), night(), true),
            ["# Shift log", "03:00: Called the guard — Sara"]
        );
        // …and what began before it did not begin at that time today.
        let open = json!({"still_open": [{"id": "a1", "title": "Link down", "severity": "high",
            "state": "firing", "started_at": SINCE - 26 * HOUR}]});
        assert_eq!(
            told(&json!({"alerts": open}), night(), true),
            [
                "# Open, and nobody has it (1)",
                "since 2026-11-13 20:00: Link down (high)"
            ]
        );
    }

    #[test]
    fn a_building_that_is_back_except_for_one_switch_says_so() {
        let from = SINCE + HOUR;
        let event = |last: i64| {
            json!({
                "devices": quiet_devices(),
                "happened": [{"from": from, "to": last, "times": 1, "longest_ms": last - from,
                    "site": "Building B", "devices": [
                        part("SW1", from, Some(from + 3 * MINUTE)),
                        part("SW2", from, Some(from + 4 * MINUTE)),
                        part("SW9", from, Some(last)),
                    ]}],
            })
        };
        assert_eq!(
            told(&event(from + 40 * MINUTE), night(), true)[1],
            "23:00–23:40: 3 devices (SW1, SW2 and SW9) at Building B were down for 40 min, SW9 \
             not before 23:40 (together by time and place)"
        );
        // A minute later is one coming back.
        assert_eq!(
            told(&event(from + 5 * MINUTE), night(), true)[1],
            "23:00–23:05: 3 devices (SW1, SW2 and SW9) at Building B were down for 5 min \
             (together by time and place)"
        );
    }

    #[test]
    fn what_went_down_again_and_again_says_how_often_and_what_is_down_now() {
        let from = SINCE + HOUR;
        let over = Some(from + HOUR);
        let said = |ends: [Option<i64>; 2]| {
            let ongoing = ends.contains(&None);
            let event = json!({
                "devices": quiet_devices(),
                "happened": [{"from": from, "to": (!ongoing).then_some(from + HOUR),
                    "ongoing": ongoing, "times": 4, "longest_ms": 3 * MINUTE,
                    "devices": [part("SW1", from, ends[0]), part("SW2", from, ends[1])]}],
            });
            told(&event, night(), true)[1].clone()
        };
        assert_eq!(
            said([over, over]),
            "23:00–00:00: SW1 and SW2 were down 4 times, 3 min at the longest \
             (together by time and wiring)"
        );
        assert_eq!(
            said([None, None]),
            "since 23:00: SW1 and SW2 were down 4 times, 3 min at the longest, and are down now \
             (together by time and wiring)"
        );
        assert_eq!(
            said([over, None]),
            "since 23:00: SW1 and SW2 were down 4 times, 3 min at the longest, and SW2 still is \
             (together by time and wiring)"
        );
    }

    #[test]
    fn planned_work_says_what_became_of_it() {
        let from = SINCE + 2 * HOUR;
        let agreed = from + 6 * MINUTE;
        let work = |changes: Value| {
            let mut work = json!({"id": "w1", "name": "Clean the fibre", "note": "",
                "agreed_from": from, "agreed_until": agreed, "until": agreed, "devices": 3});
            for (key, value) in changes.as_object().unwrap() {
                work[key] = value.clone();
            }
            json!({"devices": quiet_devices(), "happened": [], "planned": [work]})
        };
        let said = |data: Value| {
            let lines = told(&data, night(), true);
            assert_eq!(lines[0], "# Planned work");
            lines[1].clone()
        };
        let slot = "Clean the fibre, agreed 00:00 to 00:06";
        for (changes, expected) in [
            (
                json!({}),
                format!("00:00–00:06: {slot}. None of the 3 devices it covers went down"),
            ),
            (
                json!({"devices": 1}),
                format!("00:00–00:06: {slot}. The one device it covers did not go down"),
            ),
            // Nobody measured it, so nobody can say that it stayed up.
            (
                json!({"unwatched": 3}),
                format!(
                    "00:00–00:06: {slot}. Whether anything it covers went down is not known: \
                     none of it is watched"
                ),
            ),
            (
                json!({"unwatched": 1}),
                format!(
                    "00:00–00:06: {slot}. Of the 3 devices it covers 2 did not go down, 1 is not \
                     watched"
                ),
            ),
            (
                json!({"devices": 9, "unwatched": 2, "not_measured": 3}),
                format!(
                    "00:00–00:06: {slot}. Of the 9 devices it covers 4 did not go down, 2 are \
                     not watched, of 3 it is not known"
                ),
            ),
            (
                json!({"unwatched": 1, "not_measured": 2}),
                format!("00:00–00:06: {slot}. Whether anything it covers went down is not known"),
            ),
            (
                json!({"until": SINCE + 9 * HOUR, "unwatched": 3}),
                format!(
                    "since 00:00: {slot}. It is still going on; whether anything it covers is \
                     down is not known"
                ),
            ),
            (
                json!({"until": SINCE + 9 * HOUR, "extended_at": from + 5 * MINUTE}),
                format!(
                    "since 00:00: {slot}, moved at 00:05 to 07:00. It is still going on; nothing \
                     it covers is down"
                ),
            ),
            // Told among the events, because more went down with them than the
            // window covers: here nobody may read that they stayed up.
            (
                json!({"also_down": 2, "unwatched": 1}),
                format!(
                    "00:00–00:06: {slot}. 2 of the 3 devices it covers were down while it ran, 1 \
                     is not watched"
                ),
            ),
            (
                json!({"devices": 1, "also_down": 1}),
                format!("00:00–00:06: {slot}. The one device it covers was down while it ran"),
            ),
            (
                json!({"until": SINCE + 9 * HOUR, "extended_at": from + 5 * MINUTE,
                    "also_down": 1}),
                format!(
                    "since 00:00: {slot}, moved at 00:05 to 07:00. It is still going on. 1 of the \
                     3 devices it covers was down while it ran"
                ),
            ),
            (
                json!({"deleted_at": from + 5 * MINUTE}),
                format!(
                    "00:00–00:06: {slot}. It was removed at 00:05, and what it covered with it"
                ),
            ),
            (
                json!({"note": "CampusFibre, tel. 555"}),
                format!(
                    "00:00–00:06: {slot}. None of the 3 devices it covers went down. \
                     “CampusFibre, tel. 555”"
                ),
            ),
        ] {
            assert_eq!(said(work(changes)), expected);
        }

        // What it took down, and by how much it ran over, to the minute.
        let went_with = |to: Option<i64>, also_down: usize| {
            let mut data = work(json!({
                "down": {"from": from + MINUTE, "to": to}, "also_down": also_down,
            }));
            data["happened"] = json!([{"from": from + MINUTE, "to": to, "ongoing": to.is_none(),
                "times": 1, "longest_ms": 1, "devices": [part("SW1", from + MINUTE, to)],
                "planned": {"id": "w1", "name": "Clean the fibre", "from": from}}]);
            said(data)
        };
        let went = |to: Option<i64>| went_with(to, 0);
        assert_eq!(
            went_with(Some(agreed), 2),
            format!(
                "00:00–00:06: {slot}. SW1 was down until 00:06. 2 more devices it covers were \
                 down while it ran"
            )
        );
        assert_eq!(
            went(Some(agreed + MINUTE)),
            format!("00:00–00:07: {slot}. SW1 was down until 00:07, 1 min after the agreed end")
        );
        assert_eq!(
            went(Some(agreed + 20_000)),
            format!("00:00–00:06: {slot}. SW1 was down until 00:06"),
            "both times read 00:06, and nothing is left to say"
        );
        assert_eq!(went(None), format!("since 00:00: {slot}. SW1 is not back"));
    }

    #[test]
    fn an_outage_that_reaches_out_of_its_window_is_told_once() {
        let (from, until) = (SINCE + HOUR, SINCE + 2 * HOUR);
        let slot = json!({"id": "w1", "name": "Clean the fibre", "from": from});
        let event = |name: &str, at: i64, to: i64, more: Value| {
            let mut event = json!({"from": at, "to": to, "times": 1, "longest_ms": to - at,
                                   "devices": [part(name, at, Some(to))]});
            for (key, value) in more.as_object().unwrap() {
                event[key] = value.clone();
            }
            event
        };
        let inside = |more: Value| {
            let mut inside = event("SW1", from, until, more);
            inside["planned"] = slot.clone();
            inside
        };
        let sheet = |happened: Value, goes_on: bool| {
            told(
                &json!({
                    "devices": quiet_devices(), "happened": happened,
                    "planned": [{"id": "w1", "name": "Clean the fibre", "agreed_from": from,
                        "agreed_until": until, "until": until, "devices": 3,
                        "down": {"from": from, "to": until, "goes_on": goes_on}}],
                }),
                night(),
                true,
            )
        };
        let whole = sheet(
            json!([
                event("SW1", SINCE, from, json!({"beside": slot, "goes_on": true})),
                inside(json!({"from_before": true, "goes_on": true})),
                event(
                    "SW1",
                    until,
                    until + HOUR,
                    json!({"beside": slot, "from_before": true})
                ),
            ]),
            true,
        );
        for line in [
            "22:00–23:00: SW1 was down for 1 h, and did not answer yet when the planned work \
             “Clean the fibre” began",
            "00:00–01:00: SW1 was down for 1 h, on from the planned work “Clean the fibre”",
            "23:00–00:00: Clean the fibre, agreed 23:00 to 00:00. SW1 was still down when it \
             ended, and had been down before it began",
        ] {
            assert!(whole.contains(&line.to_string()), "{line}\n{whole:#?}");
        }

        // Of two that went down together only one went on after it.
        let mut both = inside(json!({"goes_on": true}));
        both["devices"] = json!([
            part("SW1", from, Some(until)),
            part("SW2", from, Some(from + MINUTE)),
        ]);
        let together = sheet(json!([both]), true);
        let line = "23:00–00:00: Clean the fibre, agreed 23:00 to 00:00. SW1 and SW2 were down. \
                    SW1 was still down when it ended";
        assert!(
            together.iter().any(|said| said.starts_with(line)),
            "{line}\n{together:#?}"
        );

        // And so of two things in one window.
        let mut other = event("SW2", from, from + MINUTE, json!({}));
        other["planned"] = slot.clone();
        let two = sheet(json!([other, inside(json!({"goes_on": true}))]), true);
        let line = "23:00–00:00: Clean the fibre, agreed 23:00 to 00:00. SW2, SW1 were down. \
                    SW1 was still down when it ended";
        assert!(two.contains(&line.to_string()), "{line}\n{two:#?}");
    }

    #[test]
    fn a_gap_is_told_without_the_name_of_a_method() {
        let data = json!({
            "alerts": null, "changes": null, "log": null,
            "unavailable": [
                {"section": "alerts", "reason": "not_installed",
                 "message": "`alerts.list` is not part of this build"},
                {"section": "changes", "reason": "failed",
                 "message": "`changes.list` failed: the database is locked"},
            ],
        });
        assert_eq!(
            told(&data, night(), true),
            [
                "# Shift log",
                "missing: It was not recorded why.",
                "# Alerts",
                "missing: This build of Nocturne has no such part.",
                "# Changes",
                "missing: It could not be read: the database is locked",
            ]
        );
    }

    #[test]
    fn what_the_last_handover_had_is_told_in_full_once_that_one_is_gone() {
        let outage = json!({"from": SINCE - HOUR, "to": SINCE + MINUTE, "times": 1,
            "longest_ms": HOUR + MINUTE, "known": true,
            "devices": [part("SW1", SINCE - HOUR, Some(SINCE + MINUTE))]});
        let data = json!({
            "devices": quiet_devices(),
            "happened": [outage],
            "last": {"id": "h1", "author": "Hasan",
                     "period": {"since": SINCE - 8 * HOUR, "until": SINCE + 2 * MINUTE}},
        });
        assert_eq!(
            told(&data, night(), true),
            [
                "# Known from the last handover",
                "The handover from Hasan of 22:02 has it already, and it has not changed since: 1 \
                 outage",
            ]
        );
        assert_eq!(
            told(&data, night(), false),
            [
                "# What happened",
                "2026-11-14 21:00–22:01: SW1 was down for 1 h 1 min"
            ]
        );
    }

    #[test]
    fn a_list_that_was_cut_says_so_on_the_sheet() {
        let data = json!({
            "alerts": {"still_open": [], "taken": [], "truncated": true},
            "changes": {"applied": [], "failed_or_rolled_back": [], "awaiting_approval": [],
                        "truncated": true},
            "config_changes": [],
            "config_changes_cut": ["SW1", "SW2"],
        });
        let lines = told(&data, night(), true);
        for said in [
            "There are more alerts than one handover reads; the oldest are not here",
            "There are more changes than one handover reads; the oldest are not here",
            "SW1 and SW2 changed more often than one handover reads; the oldest of it is not here",
        ] {
            assert!(lines.iter().any(|line| line == said), "{said}\n{lines:#?}");
        }
    }
}
