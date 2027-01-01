//! Asking a device whole things: a topic, a recorder's cameras, its film.
//!
//! Nothing is sent from here. Whoever has a connection is the [`Device`]: it
//! writes the request ([`Make::render`]), signs and sends it, and judges what
//! came ([`Make::judge`]). What is done here is the order of the questions,
//! the pages of a long answer, and that a question once opened is closed.

use std::collections::BTreeMap;
use std::future::Future;

use chrono::{DateTime, Utc};
use indexmap::IndexMap;
use serde_json::{Map, Value};

use super::answer::{Heard, Outcome, is_one_of};
use super::field::{self, Spot, Target, says};
use super::fill::Ask;
use super::spec::{Asks, Clock, Field, Make, Read, Recordings, Until};
use super::time::{self, Iso, Zone};
use super::tree::{Node, Path, What, said};
use crate::camera::{self, Is, Purpose, Topic, Word};

/// Rows of one reading. A log or a year of film has no end; who wants more
/// asks for a shorter span.
pub const MAX_ROWS: usize = 1_000;
/// Pages of one reading: a device that gives one row at a time, or a
/// thousand pages with nothing in them, is not asked for ever.
pub const MAX_PAGES: usize = 200;

/// Why nothing of the standard is asked where a make keeps a second list.
pub const ACCOUNTS_OF_ITS_OWN: &str = "not asked: ONVIF has accounts of its own here";

/// One question to a device.
#[derive(Clone, Debug, PartialEq)]
pub enum Question {
    /// A request of the device type's file.
    Ours(Ask),
    /// An operation of the open standard, for its engine.
    Standard(Standard),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Standard {
    /// One operation, except for a setting that takes several: then all of
    /// them, and in which order they go is a rule of the standard's engine,
    /// which knows whether the next one can still be reached.
    pub ops: Vec<String>,
    /// The property that is read or set, where one is.
    pub property: Option<String>,
    pub target: Target,
    /// In our words, and what the file says beside the operation.
    pub args: BTreeMap<String, Value>,
    /// `false`: asked without a login.
    pub login: bool,
}

/// Whoever can ask a device. Its answers are judged; an answer of the
/// standard's engine is in our words ([`Heard::common`]): fields for one
/// thing, a list for several.
pub trait Device: Send {
    fn ask(&mut self, question: Question, purpose: Purpose) -> impl Future<Output = Heard> + Send;

    /// What this device said to this login so far: see [`Refusals`], and above
    /// all how long it has to be kept.
    fn refusals(&mut self) -> &mut Refusals;
}

/// How often a device refused the login it is asked with.
///
/// **It is kept beside the login, for that device and that login, and lives
/// longer than a [`Visit`]**: in one place for everybody who asks this device,
/// and over a restart of the program. Whoever makes a new one for each visit
/// tries a wrong password again with each of them: a poller that looks every
/// minute uses up the few tries a camera gives within minutes, and then nobody
/// gets in. In the application it comes out of the ledger of logins and goes
/// back into it. It is emptied (`Refusals::default()`) only when another login
/// is chosen, when the password of this one was typed anew, or when a person
/// says *try again*, and by nothing a device answers: some answer a question
/// without looking at the login at all.
///
/// Two visits at once both look before either has an answer. So whoever lets
/// the questions to one device wait for each other asks [`Refusals::may_try`]
/// again when the turn of a question comes.
///
/// [`Outcome::NotAllowed`] is not counted here: whether this login ever worked,
/// which makes it a refusal or none, only the ledger knows.
///
/// A picture that is asked for outside a visit ([`super::From::Picture`])
/// counts as well: [`Refusals::may_try`] before, [`Refusals::heard`] after.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Refusals {
    /// From the accounts of the page and the maker's own requests.
    pub maker: u32,
    /// From the standard's own list, where a make keeps a second one.
    pub standard: u32,
}

impl Refusals {
    fn of(&mut self, make: &Make, question: &Question) -> &mut u32 {
        match question {
            Question::Standard(_) if make.api.login.own_onvif_accounts => &mut self.standard,
            _ => &mut self.maker,
        }
    }

    /// Whether a question may go out with the login. After one refusal nothing
    /// is asked any more; what a person does with the camera right now is tried
    /// once again, for a dome must stop.
    pub fn may_try(mut self, make: &Make, question: &Question, purpose: Purpose) -> bool {
        let most = if purpose == Purpose::Use { 1 } else { 0 };
        !signs_in(make, question) || *self.of(make, question) <= most
    }

    /// Writes down what came back.
    pub fn heard(&mut self, make: &Make, question: &Question, outcome: Outcome) {
        if signs_in(make, question) && outcome == Outcome::LoginRefused {
            let refused = self.of(make, question);
            *refused = refused.saturating_add(1);
        }
    }
}

fn signs_in(make: &Make, question: &Question) -> bool {
    match question {
        Question::Ours(ask) => make.request(&ask.name).is_none_or(|one| one.login),
        Question::Standard(standard) => standard.login,
    }
}

/// Something that was asked and not learned.
#[derive(Clone, Debug, PartialEq)]
pub struct Gap {
    /// The request or the operation.
    pub what: String,
    pub word: Word,
    pub why: String,
    /// The file expects that some devices do not have it.
    pub optional: bool,
}

/// A topic as it was read.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Reading {
    pub rows: Vec<Map<String, Value>>,
    pub gaps: Vec<Gap>,
    /// Something was answered, if only that there is nothing.
    pub answered: bool,
    /// There was more than is kept here.
    pub cut: bool,
}

impl Reading {
    pub fn word(&self) -> Word {
        if !self.rows.is_empty() {
            return Word::Value;
        }
        // Of two that were asked for one thing, the one that failed may be the
        // one that has it: that is not "there is none".
        let failed = self
            .gaps
            .iter()
            .any(|gap| !gap.optional && !matches!(gap.word, Word::NotSupported | Word::NotAsked));
        if self.answered && !failed {
            return Word::Empty;
        }
        self.gaps
            .iter()
            .filter(|gap| !gap.optional)
            .find(|gap| !failed || !matches!(gap.word, Word::NotSupported | Word::NotAsked))
            .or_else(|| self.gaps.first())
            .map_or(Word::NotSupported, |gap| gap.word)
    }

    fn missed(&mut self, what: &str, heard: &Heard, optional: bool) {
        self.gaps.push(Gap {
            what: what.to_string(),
            word: heard.word(),
            why: heard.why.clone().unwrap_or_default(),
            optional,
        });
    }
}

/// The span somebody asks about, as moments in UTC (RFC 3339).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Span {
    pub from: String,
    pub to: String,
}

/// Whether a recorder has film of a day.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Film {
    None,
    /// Only what an event started.
    Event,
    Some,
}

/// A device while it is asked. What was answered once is not asked again in
/// the same visit, however many readings live in it.
pub struct Visit<'v, D> {
    pub(super) make: &'v Make,
    pub(super) device: &'v mut D,
    /// The device's own zone. Without it a local time is given without one.
    pub zone: Option<Zone>,
    /// A login was chosen for the standard on this device, where the make
    /// keeps a second list of accounts for it.
    pub standard_login: bool,
    heard: Vec<(Ask, Heard)>,
}

impl<'v, D: Device> Visit<'v, D> {
    pub fn new(make: &'v Make, device: &'v mut D) -> Visit<'v, D> {
        Visit {
            make,
            device,
            zone: None,
            standard_login: false,
            heard: Vec::new(),
        }
    }

    /// The one door to the device. A topic is several questions, and a device
    /// counts each of them as a try: after the first refusal the same login is
    /// not offered again, or five readings lock the account for everybody.
    pub(super) async fn ask(&mut self, question: Question, purpose: Purpose) -> Heard {
        let make = self.make;
        if !self.device.refusals().may_try(make, &question, purpose) {
            return Heard::of(
                Outcome::LoginRefused,
                "the login was refused before and was not tried again",
            );
        }
        let heard = self.device.ask(question.clone(), purpose).await;
        let refusals = self.device.refusals();
        refusals.heard(make, &question, heard.outcome);
        heard
    }

    /// Asks one of the file's own questions, or takes the answer it gave
    /// during this visit.
    pub(super) async fn read(&mut self, ask: Ask) -> Heard {
        if let Some((_, heard)) = self.heard.iter().find(|(asked, _)| *asked == ask) {
            return heard.clone();
        }
        let heard = self.ask(Question::Ours(ask.clone()), Purpose::Read).await;
        if matches!(
            heard.outcome,
            Outcome::Done | Outcome::Empty | Outcome::Absent
        ) {
            self.heard.push((ask, heard.clone()));
        }
        heard
    }

    /// After something was written nothing that was read before counts.
    pub(super) fn forget(&mut self) {
        self.heard.clear();
    }

    /// Why no operation of the standard may be asked here, if so.
    pub(super) fn standard_is_shut(&self) -> Option<Heard> {
        (self.make.api.login.own_onvif_accounts && !self.standard_login)
            .then(|| Heard::of(Outcome::NotAsked, ACCOUNTS_OF_ITS_OWN))
    }

    pub(super) async fn standard(&mut self, standard: Standard, purpose: Purpose) -> Heard {
        if let Some(shut) = self.standard_is_shut() {
            return shut;
        }
        self.ask(Question::Standard(standard), purpose).await
    }

    pub(super) fn spot<'n>(&self, root: &'n Node, target: Target) -> Spot<'n> {
        let mut spot = Spot::new(root, target);
        spot.asks_from = self.make.api.asks_from;
        spot.tells_from = self.make.api.tells_from;
        spot.zone = self.zone;
        spot
    }

    /// Reads a topic: `facts`, `storage`, `log` … `target` is the lens it is
    /// asked about, `span` only for the log.
    pub async fn topic(&mut self, name: &str, target: Target, span: Option<&Span>) -> Reading {
        let make = self.make;
        let (Some(topic), Some(reads)) = (camera::topic(name), make.reads.get(name)) else {
            return Reading::default();
        };
        self.steps(topic, reads, target, span).await
    }

    /// What a recorder says of its cameras, in our words.
    pub async fn channels(&mut self) -> Reading {
        let make = self.make;
        let Some(channels) = &make.channels else {
            return Reading::default();
        };
        let target = Target {
            channel: 1,
            ..Target::default()
        };
        let mut reading = self
            .steps(&camera::CHANNELS, &channels.steps, target, None)
            .await;
        for row in &mut reading.rows {
            for (field, words) in [
                ("state", &channels.states),
                ("why", &channels.reasons),
                ("power", &channels.power),
            ] {
                let Some(theirs) = row.get(field).and_then(said) else {
                    continue;
                };
                let ours = words
                    .iter()
                    .find(|(_, known)| is_one_of(&theirs, known))
                    .map_or_else(|| says(&theirs), |(ours, _)| Value::from(ours.clone()));
                row.insert(field.to_string(), ours);
            }
        }
        reading
            .rows
            .sort_by_key(|row| row.get("index").and_then(Value::as_u64));
        reading
    }

    async fn steps(
        &mut self,
        topic: &Topic,
        reads: &[Read],
        target: Target,
        span: Option<&Span>,
    ) -> Reading {
        let mut reading = Reading::default();
        for read in reads {
            if is_answered(topic, read, &reading) {
                continue;
            }
            // It adds to the rows of a list. Where that one gave none, its own
            // answer would say "there are none" of a list nobody could read.
            if read.merge_on.is_some() && reading.rows.is_empty() {
                continue;
            }
            let (what, rows) = match &read.asks {
                Asks::Standard(op) => {
                    let heard = self
                        .standard(
                            Standard {
                                ops: vec![op.clone()],
                                target,
                                args: read.with.iter().cloned().collect(),
                                login: read.login,
                                property: None,
                            },
                            Purpose::Read,
                        )
                        .await;
                    let rows = heard.outcome == Outcome::Done;
                    let rows = rows.then(|| common_rows(topic, read, &heard.tree));
                    (op.clone(), (heard, rows.unwrap_or_default(), false))
                }
                asks => {
                    let mut ask = Ask::default().on(target.channel);
                    (ask.set, ask.slot) = (target.set, target.slot);
                    ask.values.extend(read.with.iter().cloned());
                    if let Some(span) = span {
                        ask = ask
                            .with("from", span.from.as_str())
                            .with("to", span.to.as_str());
                    }
                    let clock = read.clock.unwrap_or(Clock::DeviceLocal);
                    let zone = self.zone;
                    let row = Row {
                        topic,
                        rows: &read.rows,
                        map: &read.map,
                        set: &read.set,
                        clock,
                    };
                    let what = name_of(asks);
                    let found = self.pages(asks, ask, &row, zone, None, target).await;
                    (what, found)
                }
            };
            let (heard, rows, cut) = rows;
            reading.cut |= cut;
            match heard.outcome {
                Outcome::Done | Outcome::Empty => reading.answered = true,
                _ => reading.missed(&what, &heard, read.optional),
            }
            merge(topic, read.merge_on.as_deref(), &mut reading.rows, rows);
        }
        reading
    }

    /// The rows of an answer that was heard already.
    pub(super) fn rows(
        &self,
        heard: &Heard,
        topic: &Topic,
        rows: &[String],
        map: &IndexMap<String, Field>,
        target: Target,
    ) -> Vec<Map<String, Value>> {
        let tree = self.make.without_secrets(&heard.tree);
        let row = Row {
            topic,
            rows,
            map,
            set: &[],
            clock: Clock::DeviceLocal,
        };
        row.read(&self.spot(&tree, target), self.zone).0
    }

    /// Asks until there is nothing more, and closes what it opened.
    async fn pages(
        &mut self,
        asks: &Asks,
        mut ask: Ask,
        row: &Row<'_>,
        zone: Option<Zone>,
        until: Option<&Until>,
        target: Target,
    ) -> (Heard, Vec<Map<String, Value>>, bool) {
        let (next, close) = match asks {
            Asks::Request(name) => (name, None),
            Asks::Series {
                open,
                start,
                next,
                close,
                token,
            } => {
                // The number of the search comes with the first answer, from
                // whichever of the two requests is the first.
                let mut number = None;
                for name in [open, start].into_iter().flatten() {
                    ask.name.clone_from(name);
                    let heard = self.ask(Question::Ours(ask.clone()), Purpose::Read).await;
                    if heard.outcome != Outcome::Done {
                        if number.is_some() {
                            self.close(close.as_ref(), &ask).await;
                        }
                        return (heard, Vec::new(), false);
                    }
                    if number.is_none() {
                        number = token
                            .as_ref()
                            .and_then(|path| Path::read(path).ok())
                            .and_then(|path| heard.tree.text_at(&path));
                        if let Some(number) = &number {
                            ask.values.insert("token".into(), number.clone());
                        }
                    }
                }
                if token.is_some() && number.is_none() {
                    let why = "it did not say under which number it searches";
                    return (Heard::of(Outcome::Broken, why), Vec::new(), false);
                }
                (next, close.as_ref())
            }
            Asks::Standard(_) => return (Heard::default(), Vec::new(), false),
        };
        ask.name.clone_from(next);
        let paged = self
            .make
            .request(next)
            .is_some_and(super::spec::Request::has_pages);
        let several = paged || matches!(asks, Asks::Series { .. });

        let mut all: Vec<Map<String, Value>> = Vec::new();
        let mut first: Option<Map<String, Value>> = None;
        let mut before: Vec<Map<String, Value>> = Vec::new();
        let mut last = Heard::of(Outcome::Empty, "");
        let mut offset = 0;
        let mut cut = false;
        for page in 0.. {
            if paged {
                ask.values.insert("offset".into(), Value::from(offset));
            }
            let heard = if several {
                self.ask(Question::Ours(ask.clone()), Purpose::Read).await
            } else {
                self.read(ask.clone()).await
            };
            if heard.outcome != Outcome::Done {
                // What came before stays; the word for the whole is the
                // first page's when there was one.
                if page == 0 || heard.outcome != Outcome::Empty {
                    last = heard;
                }
                break;
            }
            let tree = self.make.without_secrets(&heard.tree);
            let (found, count) = row.read(&self.spot(&tree, target), zone);
            // From the start again, or the last page for ever.
            let again = page > 0
                && !found.is_empty()
                && (found.first() == first.as_ref() || found == before);
            last = heard;
            if again {
                break;
            }
            if page == 0 {
                first = found.first().cloned();
            }
            offset += count;
            if several {
                before.clone_from(&found);
            }
            all.extend(found);
            let more = several
                && count > 0
                && match until {
                    Some(Until::Not(path, value)) => says_still(&tree, path, value),
                    _ => true,
                };
            if all.len() > MAX_ROWS || (more && page + 1 >= MAX_PAGES) {
                cut = true;
                all.truncate(MAX_ROWS);
                break;
            }
            if !more {
                break;
            }
        }
        self.close(close, &ask).await;
        (last, all, cut)
    }

    /// Whatever came before: a search that stays open takes one of the few
    /// places a device has for them.
    async fn close(&mut self, close: Option<&String>, ask: &Ask) {
        if let Some(close) = close {
            let mut ask = ask.clone();
            ask.name.clone_from(close);
            let _ = self.ask(Question::Ours(ask), Purpose::Read).await;
        }
    }

    /// Film of one camera between two moments, the oldest first.
    pub async fn recordings(&mut self, channel: u32, span: &Span) -> Reading {
        let mut reading = Reading::default();
        let make = self.make;
        let target = Target {
            channel,
            ..Target::default()
        };
        for way in &make.recordings {
            let (what, (heard, rows, cut)) = match way {
                Recordings::Search(_) => continue,
                Recordings::Standard { op, .. } => {
                    let args = BTreeMap::from([
                        ("from".to_string(), Value::from(span.from.as_str())),
                        ("to".to_string(), Value::from(span.to.as_str())),
                    ]);
                    let heard = self
                        .standard(
                            Standard {
                                ops: vec![op.clone()],
                                target,
                                args,
                                login: true,
                                property: None,
                            },
                            Purpose::Read,
                        )
                        .await;
                    let rows = match heard.outcome {
                        Outcome::Done => plain_rows(&heard.tree, &camera::RECORDINGS),
                        _ => Vec::new(),
                    };
                    (op.clone(), (heard, rows, false))
                }
                Recordings::Ours(found) => {
                    let ask = Ask::default()
                        .on(channel)
                        .with("from", span.from.as_str())
                        .with("to", span.to.as_str());
                    let row = Row {
                        topic: &camera::RECORDINGS,
                        rows: &found.rows,
                        map: &found.map,
                        set: &[],
                        clock: found.clock,
                    };
                    let zone = self.zone;
                    let what = name_of(&found.asks);
                    let pages = self
                        .pages(&found.asks, ask, &row, zone, Some(&found.until), target)
                        .await;
                    (what, pages)
                }
            };
            reading.cut |= cut;
            match heard.outcome {
                Outcome::Done | Outcome::Empty => reading.answered = true,
                _ => reading.missed(&what, &heard, false),
            }
            reading.rows = rows;
            // Only "I do not have that" opens the next way.
            if !matches!(heard.outcome, Outcome::Absent | Outcome::NotAsked) {
                break;
            }
        }
        reading.rows.sort_by_key(|row| time_of(row, "from"));
        reading
    }

    /// Which days of a month have film.
    pub async fn days(&mut self, channel: u32, year: u32, month: u32) -> Result<Vec<Film>, Gap> {
        let make = self.make;
        let days = make.recordings.iter().filter_map(|way| match way {
            Recordings::Ours(found) => Some(&found.days),
            _ => None,
        });
        let mut gap = Gap {
            what: "days".into(),
            word: Word::NotSupported,
            why: "this device type does not say how".into(),
            optional: false,
        };
        for days in days.flatten() {
            let ask = Ask::new(&days.request)
                .on(channel)
                .with("year", year)
                .with("month", month);
            let heard = self.read(ask).await;
            let listed = Path::read(&format!("{}[*]", days.at))
                .map(|path| heard.tree.each(&path))
                .unwrap_or_default();
            if heard.outcome == Outcome::Done && !listed.is_empty() {
                let film = listed
                    .iter()
                    .map(|(_, node)| {
                        let text = node.value().and_then(said)?;
                        let is = |value: &Value| is_one_of(&text, std::slice::from_ref(value));
                        [
                            (&days.none, Film::None),
                            (&days.event, Film::Event),
                            (&days.some, Film::Some),
                        ]
                        .into_iter()
                        .find(|(value, _)| is(value))
                        .map(|(_, film)| film)
                    })
                    .collect::<Option<Vec<Film>>>();
                match film {
                    Some(film) if film.len() <= 31 => return Ok(film),
                    _ => {
                        return Err(Gap {
                            what: days.request.clone(),
                            word: Word::Broken,
                            why: "it said something about a day that nobody has described".into(),
                            optional: false,
                        });
                    }
                }
            }
            let has_it = heard.outcome != Outcome::Absent && heard.outcome != Outcome::Done;
            gap = Gap {
                what: days.request.clone(),
                word: heard.word(),
                why: heard.why.clone().unwrap_or_default(),
                optional: false,
            };
            if heard.outcome == Outcome::Done {
                gap.word = Word::Empty;
            }
            if has_it {
                break;
            }
        }
        Err(gap)
    }

    /// Lets a recorder search by itself: `by` is words, plate, colour or text.
    pub async fn search(&mut self, by: &str, wanted: &str, channel: u32, span: &Span) -> Reading {
        const FOUND: Topic = Topic {
            name: "found",
            one: false,
            key: None,
            fields: &[
                ("channel", Is::Whole(1, 1_024)),
                ("at", Is::Moment),
                ("what", Is::Text),
            ],
        };
        let mut reading = Reading::default();
        let make = self.make;
        let target = Target {
            channel,
            ..Target::default()
        };
        let ways = make.recordings.iter().filter_map(|way| match way {
            Recordings::Search(list) => Some(list),
            _ => None,
        });
        for search in ways.flatten().filter(|search| search.by == by) {
            let mut ask = Ask::default()
                .on(channel)
                .with("from", span.from.as_str())
                .with("to", span.to.as_str())
                .with(by, wanted);
            ask.values.extend(search.with.iter().cloned());
            let row = Row {
                topic: &FOUND,
                rows: &search.rows,
                map: &search.map,
                set: &[],
                clock: search.clock,
            };
            let zone = self.zone;
            let asks = Asks::Request(search.request.clone());
            let (heard, rows, cut) = self.pages(&asks, ask, &row, zone, None, target).await;
            reading.cut |= cut;
            reading.rows = rows;
            match heard.outcome {
                Outcome::Done | Outcome::Empty => reading.answered = true,
                _ => reading.missed(&search.request, &heard, false),
            }
            if heard.outcome != Outcome::Absent {
                break;
            }
        }
        reading
    }
}

/// How the rows of an answer are read.
struct Row<'r> {
    topic: &'r Topic,
    rows: &'r [String],
    map: &'r IndexMap<String, Field>,
    set: &'r [(String, Value)],
    clock: Clock,
}

impl Row<'_> {
    /// Our rows, and how many the answer had.
    fn read(&self, spot: &Spot<'_>, zone: Option<Zone>) -> (Vec<Map<String, Value>>, usize) {
        let whole;
        let found = if self.rows.is_empty() {
            whole = vec![(0, spot.root)];
            whole
        } else {
            self.rows
                .iter()
                .filter_map(|path| spot.path(path))
                .map(|path| spot.root.each(&path))
                .find(|found| !found.is_empty())
                .unwrap_or_default()
        };
        let count = found.len();
        let rows = found
            .into_iter()
            .take(MAX_ROWS + 1)
            .map(|(number, node)| {
                let mut here = spot.in_row(number, node);
                here.zone = zone;
                let mut row = field::read_all(self.map, &here, &|name| self.topic.field(name));
                for (name, value) in &mut row {
                    let bare = self.map.get(name).is_some_and(|field| field.form.is_none());
                    if bare && self.topic.field(name) == Some(Is::Moment) {
                        *value = moment(value, self.clock, zone);
                    }
                }
                row
            })
            // A row without a single field of ours says nothing.
            .filter(|row| !row.is_empty())
            .map(|mut row| {
                for (name, value) in self.set {
                    row.entry(name.clone()).or_insert_with(|| value.clone());
                }
                row
            })
            .collect();
        (rows, count)
    }
}

/// A moment in whichever spelling it came, by the clock the file names.
fn moment(value: &Value, clock: Clock, zone: Option<Zone>) -> Value {
    let Some(text) = said(value) else {
        return value.clone();
    };
    let sure = |utc: DateTime<Utc>| time::is_usable(utc).then(|| Value::from(time::ours(utc)));
    let local = |local| match (clock, zone) {
        (Clock::Utc, _) => sure(chrono::NaiveDateTime::and_utc(&local)),
        (Clock::DeviceLocal, Some(zone)) => zone.utc(local).and_then(sure),
        (Clock::DeviceLocal, None) => Some(Value::from(time::ours_local(local))),
    };
    let seconds = text.len() >= 9 && text.bytes().all(|sign| sign.is_ascii_digit());
    let read = if seconds {
        text.parse()
            .ok()
            .and_then(|seconds| DateTime::from_timestamp(seconds, 0))
            .and_then(sure)
    } else {
        match time::iso(&text) {
            Some(Iso::Sure(there)) => sure(there.to_utc()),
            Some(Iso::Local(there)) => local(there),
            None => time::device_local(&text).and_then(local),
        }
    };
    read.unwrap_or_else(|| says(&text))
}

fn time_of(row: &Map<String, Value>, name: &str) -> String {
    row.get(name)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

fn name_of(asks: &Asks) -> String {
    match asks {
        Asks::Request(name) | Asks::Standard(name) => name.clone(),
        Asks::Series { next, .. } => next.clone(),
    }
}

fn says_still(tree: &Node, path: &str, value: &Value) -> bool {
    Path::read(path)
        .ok()
        .and_then(|path| tree.text_at(&path))
        .as_ref()
        .and_then(said)
        .is_some_and(|text| is_one_of(&text, std::slice::from_ref(value)))
}

/// Whether what a step could tell is known already, so that it need not be
/// asked.
fn is_answered(topic: &Topic, read: &Read, reading: &Reading) -> bool {
    if reading.rows.is_empty() || read.merge_on.is_some() {
        return false;
    }
    if topic.one {
        return !read.map.is_empty()
            && read
                .map
                .keys()
                .all(|name| reading.rows[0].contains_key(name));
    }
    // Two steps of one list are the same list asked in two ways, except where
    // each says of which part it speaks.
    read.set.is_empty()
}

fn merge(
    topic: &Topic,
    merge_on: Option<&str>,
    rows: &mut Vec<Map<String, Value>>,
    found: Vec<Map<String, Value>>,
) {
    for more in found {
        let there = if topic.one {
            rows.first_mut()
        } else {
            match merge_on.or(topic.key) {
                Some(key) => rows.iter_mut().find(|row| {
                    row.get(key)
                        .is_some_and(|value| Some(value) == more.get(key))
                }),
                None => None,
            }
        };
        match there {
            Some(there) => {
                for (name, value) in more {
                    there.entry(name).or_insert(value);
                }
            }
            // A number that only the second list has is no camera: a recorder
            // names all its places, also the empty ones.
            None if merge_on.is_some() => {}
            None => rows.push(more),
        }
    }
}

/// An answer of the standard's engine as rows with only the fields a topic has.
pub(super) fn plain_rows(tree: &Node, topic: &Topic) -> Vec<Map<String, Value>> {
    let one = |node: &Node| match node.as_json() {
        Value::Object(mut map) => {
            map.retain(|name, value| topic.field(name).is_some() && !value.is_null());
            map
        }
        _ => Map::new(),
    };
    let rows: Vec<_> = match &tree.what {
        What::List(list) => list.values().take(MAX_ROWS).map(one).collect(),
        _ => vec![one(tree)],
    };
    rows.into_iter().filter(|row| !row.is_empty()).collect()
}

fn common_rows(topic: &Topic, read: &Read, tree: &Node) -> Vec<Map<String, Value>> {
    let mut rows = mapped_rows(topic, read, tree);
    for row in &mut rows {
        for (name, value) in &read.set {
            row.entry(name.clone()).or_insert_with(|| value.clone());
        }
    }
    rows
}

fn mapped_rows(topic: &Topic, read: &Read, tree: &Node) -> Vec<Map<String, Value>> {
    if read.map.is_empty() {
        return plain_rows(tree, topic);
    }
    let rows: Vec<&Node> = match &tree.what {
        What::List(list) => list.values().take(MAX_ROWS).collect(),
        _ => vec![tree],
    };
    rows.into_iter()
        .map(|node| {
            let mut row = Map::new();
            for (ours, field) in &read.map {
                let value = match &field.at {
                    super::spec::At::One(path) => {
                        Path::read(path).ok().and_then(|path| node.text_at(&path))
                    }
                    _ => None,
                };
                if let Some(value) = value.filter(|value| !value.is_null()) {
                    row.insert(ours.clone(), value);
                }
            }
            row
        })
        .filter(|row| !row.is_empty())
        .collect()
}
