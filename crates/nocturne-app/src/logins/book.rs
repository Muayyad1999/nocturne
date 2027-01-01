//! What is known of the logins at one device, and whether one more try may be
//! made. Nothing here reads a clock, a database or a network: it is the
//! arithmetic that stands between a wrong password and a locked camera.
//!
//! The rules, as the specification has them (`docs/dev/spec-cameras.md`, "The
//! login ledger"):
//!
//! * every wrong try of ours counts, whatever login and whatever way it went;
//! * three tries are assumed until the device's own number was read from it,
//!   and the last one before the lock is never sent;
//! * a refusal stops everything that happens by itself with that login, on
//!   every way in that shares the list of accounts;
//! * a login that works here keeps one try for itself, so that somebody trying
//!   another one cannot use up what it needs.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

const MINUTE: i64 = 60_000;
/// No lock we know of lasts longer, whatever a device says.
pub(super) const DAY: i64 = 24 * 60 * MINUTE;
/// Tries assumed until the device's own number was read, whatever a manual
/// says: the number can be set, and somebody may have set it to three.
pub(super) const ASSUMED_TRIES: u32 = 3;
/// How long a wrong try counts where the device did not say how long it
/// remembers. Two in half an hour is what nothing we know of locks at; a day
/// would keep a person who mistyped twice out of a camera that has long
/// forgotten.
pub(super) const ASSUMED_MEMORY: i64 = 30 * MINUTE;
/// For so long after a login was taken the next question does not wait for the
/// answer to the one before: nobody changes a password between two questions
/// of a reading.
const FRESH: i64 = MINUTE;

/// Whose list of accounts a login is checked against.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum List {
    /// The accounts of the device itself: its page, its streams, and the open
    /// standard where that has none of its own.
    Device,
    /// The accounts the open standard has beside them on some makes.
    Onvif,
}

/// What is known of a login at a device.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Word {
    Worked,
    Refused,
    /// The device says itself that it is locked.
    Locked,
    /// It said no, and this make does not say which of the two it means.
    RefusedOrLocked,
    NotTried,
}

/// One login as it is offered. `version` is the number the vault entry has
/// since its name or password was last typed: a new password is a new login,
/// and nothing about the password itself has to be written down to know it.
/// A login that was typed by hand for one try has no entry, and a number of
/// its own each time.
#[derive(Clone, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub(super) struct Key {
    pub credential_id: Option<String>,
    pub version: u64,
    pub list: List,
}

/// Who asks for a try.
// The questions that are asked without a person come with `connect::api`; until
// then only the tests ask like that.
#[cfg_attr(not(test), expect(dead_code))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum By {
    /// The program, for a reading, a stream or an event.
    Itself,
    /// A person who is doing something with the device right now. One refusal
    /// does not stop that: a dome must stop moving.
    Using,
    /// A person who tries this login, and was shown what is known.
    Hand,
}

/// What the try is for, as far as waiting is concerned.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Turn {
    Question,
    Stream,
    /// A stop. It never waits for the answer to something else.
    Now,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Went {
    /// On its way. After a crash it is read back as `Unsure`.
    Open {
        stream: bool,
    },
    /// It was sent, and what the device made of it is not known. It counts
    /// until this very login works.
    Unsure,
    Refused,
}

/// A request that carried a login and was not followed by "come in".
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct Try {
    pub id: u64,
    /// When it was made, and once it ended, when that was: the device counts
    /// it from about then.
    pub at: i64,
    pub key: Key,
    /// Where it was sent, so that it is found again when the same device is
    /// removed and added, or stands in the list twice.
    pub host: String,
    pub went: Went,
}

/// What is remembered of one login here.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct Login {
    pub key: Key,
    pub word: Word,
    pub at: i64,
    pub worked_at: Option<i64>,
    /// Nothing happens by itself with it until a person says so.
    pub stopped: bool,
    /// Refusals since it last worked or was freed.
    pub refusals: u32,
    /// It was tried once more when the lock time was over, and refused again.
    pub retried: bool,
}

impl Login {
    fn new(key: Key) -> Login {
        Login {
            key,
            word: Word::NotTried,
            at: 0,
            worked_at: None,
            stopped: false,
            refusals: 0,
            retried: false,
        }
    }

    /// The last that was heard of it is that it works. One that was refused
    /// since is not, also when somebody lifted the stop: until the device
    /// takes it again every no counts.
    fn is_good(&self) -> bool {
        self.word == Word::Worked && !self.stopped
    }
}

/// The device's own numbers, read from it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Lock {
    /// `false`: it never locks anybody out.
    pub enabled: bool,
    pub tries: Option<u32>,
    pub minutes: Option<u32>,
    /// How long it remembers a wrong try; 0 is for ever.
    pub forgets_s: Option<u32>,
    pub read_at: i64,
}

/// What a make's manual says, which is used for words and for waiting, never
/// for the number of tries.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct Manual {
    pub tries: Option<u32>,
    pub minutes: Option<u32>,
}

/// It said how many tries are left.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(super) struct Told {
    pub left: u32,
    pub at: i64,
}

/// Everything about one device, one document in the database.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Book {
    pub device_id: String,
    pub tries: Vec<Try>,
    pub logins: Vec<Login>,
    pub lock: Option<Lock>,
    pub told: Option<Told>,
    /// The device said it is locked, and until when.
    pub locked_until: Option<i64>,
    /// By what this device is recognised.
    pub known: super::address::Known,
}

impl Book {
    pub fn login(&self, key: &Key) -> Option<&Login> {
        self.logins.iter().find(|login| login.key == *key)
    }

    /// The entry of a login, in place of the one of an older password.
    pub fn login_mut(&mut self, key: &Key) -> &mut Login {
        let same = |known: &Key| known.credential_id == key.credential_id && known.list == key.list;
        if !self.logins.iter().any(|login| login.key == *key) {
            self.logins.retain(|login| !same(&login.key));
            self.logins.push(Login::new(key.clone()));
        }
        self.logins
            .iter_mut()
            .find(|login| login.key == *key)
            .expect("it was put there above")
    }

    /// Whether anything here is of a time that matters.
    pub fn goes_by_the_clock(&self) -> bool {
        !self.tries.is_empty() || self.told.is_some() || self.locked_until.is_some()
    }

    pub fn worked(&mut self, key: &Key, now: i64) {
        // What was not known of this login is known now. A wrong try of any
        // other still counts: whether a good one wipes it out, no make says.
        self.tries
            .retain(|t| t.went == Went::Refused || t.key != *key || is_open(t));
        self.locked_until = None;
        let login = self.login_mut(key);
        *login = Login {
            word: Word::Worked,
            at: now,
            worked_at: Some(now),
            ..Login::new(key.clone())
        };
    }

    pub fn refused(&mut self, key: &Key, word: Word, now: i64) {
        let login = self.login_mut(key);
        // The second refusal after the lock time was waited out: it is no lock.
        login.retried = login.stopped;
        login.word = word;
        login.at = now;
        login.stopped = true;
        login.refusals = login.refusals.saturating_add(1);
    }
}

pub(super) fn is_open(t: &Try) -> bool {
    matches!(t.went, Went::Open { .. })
}

/// Why no try may be made now.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Why {
    /// This login was refused, and nobody has said "try again" since.
    Stopped { word: Word, at: i64 },
    /// The device said that it is locked.
    Locked { until: i64 },
    /// One more wrong try could be the last before it locks.
    Count {
        ours: u32,
        limit: u32,
        read: bool,
        /// A login that works here keeps the one that is left.
        kept: bool,
        /// `None`: it says it never forgets one.
        until: Option<i64>,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub(super) enum Answer {
    Go,
    /// Another try is on its way, and what comes of it decides.
    Wait,
    No(Why),
}

/// The tries and logins that concern one device, from its own book and from
/// those of its copies.
pub(super) struct View<'b> {
    pub own: &'b Book,
    /// Tries that other entries of the list made at this same device.
    pub others: Vec<&'b Try>,
    /// Books that are of this same device, beyond doubt.
    pub copies: Vec<&'b Book>,
    pub manual: Manual,
    pub now: i64,
}

impl View<'_> {
    /// The device's own numbers, the last that were read.
    pub fn lock(&self) -> Option<&Lock> {
        self.books()
            .filter_map(|book| book.lock.as_ref())
            .max_by_key(|lock| lock.read_at)
    }

    fn books(&self) -> impl Iterator<Item = &Book> {
        std::iter::once(self.own).chain(self.copies.iter().copied())
    }

    /// How long a wrong try counts; `None` is for ever.
    fn memory(&self) -> Option<i64> {
        match self.lock() {
            Some(Lock {
                forgets_s: Some(0), ..
            }) => None,
            Some(Lock {
                forgets_s: Some(s), ..
            }) => Some(i64::from(*s) * 1000),
            lock => {
                let minutes = lock.and_then(|lock| lock.minutes).or(self.manual.minutes);
                Some(ASSUMED_MEMORY.max(i64::from(minutes.unwrap_or(0)) * MINUTE))
            }
        }
    }

    /// How long a lock lasts, as far as anybody knows.
    pub fn lock_lasts(&self) -> i64 {
        let minutes = self
            .lock()
            .and_then(|lock| lock.minutes)
            .or(self.manual.minutes);
        minutes.map_or(ASSUMED_MEMORY, |minutes| i64::from(minutes) * MINUTE)
    }

    pub fn locked_until(&self) -> Option<i64> {
        self.books()
            .filter_map(|book| book.locked_until)
            .max()
            .filter(|until| *until > self.now)
    }

    /// When a lock the device spoke of was over: it counts from there.
    fn lock_was_over(&self) -> Option<i64> {
        self.books()
            .filter_map(|book| book.locked_until)
            .max()
            .filter(|until| *until <= self.now)
    }

    /// What is known of a login, whichever entry of the list heard it last.
    pub fn login(&self, key: &Key) -> Option<&Login> {
        self.books()
            .filter_map(|book| book.login(key))
            .max_by_key(|login| login.at)
    }

    /// Whether it works here, as far as is known.
    pub fn is_good(&self, key: &Key) -> bool {
        self.login(key).is_some_and(Login::is_good)
    }

    /// Why a person cannot try this login now either.
    pub fn no_try_by_hand(&self, key: &Key) -> Option<Why> {
        match self.ask(key, By::Hand, Turn::Question) {
            Answer::No(why) => Some(why),
            Answer::Go | Answer::Wait => None,
        }
    }

    /// What counts now, the oldest first.
    fn counted(&self) -> Vec<&Try> {
        let since = self.memory().map(|memory| self.now - memory);
        let over = self.lock_was_over();
        let mut tries: Vec<&Try> = self
            .books()
            .flat_map(|book| &book.tries)
            .chain(self.others.iter().copied())
            .filter(|t| since.is_none_or(|since| t.at > since))
            .filter(|t| over.is_none_or(|over| t.at > over))
            .collect();
        tries.sort_by_key(|t| (t.at, t.id));
        tries
    }

    /// Our wrong tries, those whose end is not known among them.
    pub fn ours(&self) -> u32 {
        self.counted().len() as u32
    }

    /// `None`: it does not lock.
    pub fn limit(&self) -> Option<u32> {
        match self.lock() {
            Some(lock) if !lock.enabled => None,
            Some(lock) => Some(lock.tries.unwrap_or(ASSUMED_TRIES)),
            None => Some(ASSUMED_TRIES),
        }
    }

    /// What the device said of the tries that are left, as long as it can
    /// still be true, less those that were made since. One that ended in the
    /// same millisecond is taken for a later one.
    fn told(&self) -> Option<(u32, i64)> {
        let told = self
            .books()
            .filter_map(|book| book.told.as_ref())
            .max_by_key(|told| told.at)?;
        if self.memory().is_some_and(|m| told.at + m <= self.now) {
            return None;
        }
        let counted = self.counted();
        let since = counted.iter().filter(|t| !is_open(t) && t.at >= told.at);
        Some((told.left.saturating_sub(since.count() as u32), told.at))
    }

    /// Tries left before the lock: what the device said, or what follows from
    /// its own number. Nothing where only the assumption speaks.
    pub fn tries_left(&self) -> Option<u32> {
        let open = self.counted().iter().filter(|t| is_open(t)).count() as u32;
        if let Some((left, _)) = self.told() {
            return Some(left.saturating_sub(open));
        }
        let limit = self.lock().and(self.limit())?;
        Some(limit.saturating_sub(self.ours()))
    }

    /// Whether the numbers come from the device.
    pub fn is_read(&self) -> bool {
        self.lock().is_some() || self.told().is_some()
    }

    /// Wrong tries that may still be made so that one is left. `None`: as many
    /// as one likes.
    fn room(&self) -> Option<i64> {
        if let Some((left, _)) = self.told() {
            return Some(i64::from(left) - 1);
        }
        let ended = self.counted().iter().filter(|t| !is_open(t)).count() as i64;
        Some(i64::from(self.limit()?) - 1 - ended)
    }

    /// How many wrong tries can still come of those that are on their way. A
    /// stream may be asked twice over its one connection, when the device says
    /// that the nonce was used up.
    fn on_their_way(&self) -> i64 {
        let costs = |t: &&Try| match t.went {
            Went::Open { stream: true } => 2,
            Went::Open { stream: false } => 1,
            _ => 0,
        };
        self.counted().iter().map(costs).sum()
    }

    /// Whether two more wrong tries would still leave one. Where they would
    /// not, nothing may be signed of which a no can mean two things.
    pub fn has_two(&self) -> bool {
        self.room()
            .is_none_or(|room| room - self.on_their_way() >= 2)
    }

    /// May this login be offered now?
    pub fn ask(&self, key: &Key, by: By, turn: Turn) -> Answer {
        if let Some(until) = self.locked_until() {
            return Answer::No(Why::Locked { until });
        }
        let login = self.login(key);
        if let Some(login) = login.filter(|login| login.stopped) {
            let waited = login.worked_at.is_some()
                && !login.retried
                && login.word != Word::Refused
                && login.at + self.lock_lasts() <= self.now;
            let allowed = match by {
                By::Hand => true,
                By::Using => waited || login.refusals <= 1,
                By::Itself => waited,
            };
            if !allowed {
                return Answer::No(Why::Stopped {
                    word: login.word,
                    at: login.at,
                });
            }
        }

        let on_their_way = |stream: bool| {
            let is = |t: &&&Try| t.went == Went::Open { stream };
            self.counted().iter().filter(is).count()
        };
        let streams = on_their_way(true);
        let open = streams + on_their_way(false);
        let room = self.room();
        let good = login.is_some_and(Login::is_good);
        let another_works = !good
            && self
                .books()
                .flat_map(|book| &book.logins)
                .any(|other| other.key != *key && other.is_good());
        let needs = if another_works { 2 } else { 1 };
        let enough = room.is_none_or(|room| {
            // Its very first wrong try is always there for a login that
            // works: were it not, a device that locks at once could not be
            // asked anything.
            room >= needs || (good && self.ours() as usize == open)
        });
        if !enough {
            return Answer::No(self.count(needs, another_works));
        }
        if !good {
            // Until it is known to be right one is sent and no other.
            return if open == 0 { Answer::Go } else { Answer::Wait };
        }
        if open == 0 {
            return Answer::Go;
        }
        let fresh =
            login.is_some_and(|login| login.worked_at.is_some_and(|at| at + FRESH > self.now));
        // All that are on their way can come back as wrong tries: this is the
        // moment somebody changes the password at the device.
        let held = self.on_their_way();
        let fits = |more: i64| room.is_none_or(|room| held + more <= room);
        let goes = match turn {
            // It does not wait for the sake of the count either, where the
            // login worked a moment ago: a dome must stop moving.
            Turn::Now => fresh || fits(1),
            Turn::Stream => streams == 0 && fits(1),
            // And leaves one for a picture or a stop, which wait for no
            // question.
            Turn::Question => fresh && fits(2),
        };
        if goes { Answer::Go } else { Answer::Wait }
    }

    fn count(&self, needs: i64, kept: bool) -> Why {
        let counted = self.counted();
        let until = self.memory().map(|memory| {
            if let Some((left, at)) = self.told()
                && i64::from(left) - 1 < needs
            {
                return at + memory;
            }
            // When enough of the oldest are forgotten.
            let missing = (needs - self.room().unwrap_or(needs)).max(1) as usize;
            counted
                .get(missing - 1)
                .or(counted.last())
                .map_or(self.now, |t| t.at + memory)
        });
        Why::Count {
            ours: counted.len() as u32,
            limit: self.limit().unwrap_or(0),
            read: self.is_read(),
            kept,
            until,
        }
    }

    /// Whether waiting changes nothing: the device says that it never forgets
    /// a wrong try.
    pub fn never_ends(&self) -> bool {
        self.memory().is_none()
    }
}

/// The clock of this computer was set, by so much. What was written down by
/// the old one is moved along: a wrong try is as old as it is, and a server
/// that learns the right time a minute after it started must neither forget
/// its tries nor keep them for a year.
pub(super) fn clock_was_set(book: &mut Book, by: i64, now: i64) {
    for t in &mut book.tries {
        t.at = (t.at + by).min(now);
    }
    if let Some(told) = &mut book.told {
        told.at = (told.at + by).min(now);
    }
    if let Some(until) = &mut book.locked_until {
        *until += by;
    }
    not_from_tomorrow(book, now);
}

/// What was written down by a clock that went ahead, before the program was
/// started again, counts from now.
pub(super) fn not_from_tomorrow(book: &mut Book, now: i64) {
    for t in &mut book.tries {
        t.at = t.at.min(now);
    }
    if let Some(told) = &mut book.told {
        told.at = told.at.min(now);
    }
    for login in &mut book.logins {
        login.at = login.at.min(now);
        login.worked_at = login.worked_at.map(|at| at.min(now));
    }
    book.locked_until = book.locked_until.map(|until| until.min(now + DAY));
}

/// Anything that does not count any more. A device that never forgets keeps
/// all of them, and one that locks for longer than a day those of that time.
pub(super) fn prune(book: &mut Book, now: i64) {
    let forever = book
        .lock
        .as_ref()
        .is_some_and(|lock| lock.forgets_s == Some(0));
    if !forever {
        let lock = book.lock.as_ref();
        let forgets = lock.and_then(|lock| lock.forgets_s).unwrap_or(0);
        let locks = lock.and_then(|lock| lock.minutes).unwrap_or(0);
        let longest = (i64::from(forgets) * 1000)
            .max(i64::from(locks) * MINUTE)
            .max(DAY);
        book.tries.retain(|t| is_open(t) || t.at > now - longest);
    }
}

/// A realm that names one device and no second: with a serial number in it.
/// "IP Camera" and "ONVIF" are on a thousand of them.
pub(super) fn names_one_device(realm: &str) -> bool {
    realm
        .split(|c: char| !c.is_ascii_alphanumeric())
        .any(|word| word.len() >= 8 && word.chars().filter(char::is_ascii_digit).count() >= 4)
}

/// Realms by the way they were met.
pub(super) type Realms = BTreeMap<super::Way, String>;
