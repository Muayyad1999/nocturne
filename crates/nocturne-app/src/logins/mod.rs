//! The ledger of logins: who signed in where, who was refused, and whether one
//! more try may be made.
//!
//! A camera locks its account, or the address that asked, after a few wrong
//! tries, for everybody and for a while: for the recorder that films with the
//! same login as well. There are a hundred of them on a network, and one
//! password that was changed in the wrong place would lock them all within
//! minutes. So every sign-in of every protocol takes a [`Place`] here before
//! its request leaves. The place counts as a wrong try from that moment, and
//! is given back only when the login worked or nothing was sent: two visits at
//! the same moment cannot both make the last try, and a program that ends in
//! the middle has not forgotten anything.
//!
//! The ledger is kept by device and login, in the database, one document a
//! device. What it holds of a login is the id of the vault entry, the number
//! the entry has since its password was last typed
//! ([`Credential::login_version`]) and what the device said. There is no
//! password, no hash of one and no account name in it.
//!
//! The arithmetic is in [`book`], the question whether this is still the same
//! device in [`address`]. Not under this ledger yet: the SSH and Telnet
//! sign-ins of switches and routers, which have rules of their own.
//!
//! [`Credential::login_version`]: crate::model::Credential::login_version

mod address;
mod book;
mod rpc;

#[cfg(test)]
mod tests;

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, Instant};

use chrono::{DateTime, Utc};
use nocturne_drivers::web::Make;
use nocturne_onvif::{Secrets, Token};
use nocturne_transport::digest;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::sync::Notify;
use zeroize::Zeroizing;

pub use address::Reach;
use address::{Here, Marks, SignedIn, Tables};
pub(crate) use book::By;
use book::{Answer, Book, Key, Manual, Told, Try, Turn, View, Went, Why};
pub use book::{List, Lock, Word};
pub use rpc::{LoginState, state};

use crate::app::{App, AppBuilder};
use crate::error::{AppError, AppResult};
use crate::model::collections::CREDENTIALS;
use crate::model::{Credential, Device};
use crate::store::Store;
use crate::stream::Lane;
use crate::util::now_ms;
use crate::{certificates, credentials, inventory, profiles};

const LOGINS: &str = "logins";
/// A try whose answer decides about another one is not waited for longer: the
/// answers themselves are bounded, and far below this.
const PATIENCE: Duration = Duration::from_secs(45);

/// The ways in to one device, each with an area of its own that asks for the
/// login.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Way {
    /// The requests of the maker's own page.
    Web,
    Onvif,
    Rtsp,
}

impl Way {
    /// Whose accounts a login of this way is checked against.
    pub(crate) fn list(self, make: Option<&Make>) -> List {
        match make {
            Some(make) if self == Way::Onvif && make.api.login.own_onvif_accounts => List::Onvif,
            _ => List::Device,
        }
    }
}

/// A name and a password, and which one it is for the ledger.
#[derive(Clone)]
pub(crate) struct Offered {
    key: Key,
    login: digest::Login,
    password: Zeroizing<String>,
    /// To be taken out of whatever a device says.
    secrets: Secrets,
}

/// Who asks to sign in, where, and on whose behalf.
#[derive(Clone)]
pub(crate) struct Visitor {
    pub device: Device,
    pub make: Option<Arc<Make>>,
    pub way: Way,
    pub by: By,
    pub lane: Lane,
    /// A person said that whatever is at this address now is this device.
    pub this_one: bool,
}

/// The ledger of every device.
pub(crate) struct Ledger {
    books: Mutex<HashMap<String, Book>>,
    store: Arc<Store>,
    tables: Tables,
    /// Something came of a try.
    settled: Notify,
    clock: Mutex<Clock>,
}

/// What the clock on the wall showed at a moment of the one that cannot be
/// set.
struct Clock {
    steady: Instant,
    wall: i64,
}

/// The two drift apart by less than this between two looks, and a clock that
/// was set by less does no harm.
const SET: i64 = 10_000;

/// What of a login changed for whoever shows it.
type Shown = (Word, bool);

impl Ledger {
    fn open(store: Arc<Store>) -> AppResult<Ledger> {
        let now = now_ms();
        let mut books = HashMap::new();
        for doc in store.list::<Value>(LOGINS)? {
            let id = doc["device_id"].as_str().unwrap_or_default().to_string();
            // One that a newer build wrote, or a damaged one, must not keep the
            // whole program from starting. Nothing is known of this device
            // then, and so nothing signs in to it until a person does.
            let mut book = serde_json::from_value(doc).unwrap_or_else(|err| {
                tracing::error!(%err, device_id = %id, "what was known of the logins at a device cannot be read");
                Book {
                    device_id: id,
                    ..Book::default()
                }
            });
            for t in &mut book.tries {
                // The program ended while it was on its way.
                if book::is_open(t) {
                    t.went = Went::Unsure;
                }
            }
            book::not_from_tomorrow(&mut book, now);
            book::prune(&mut book, now);
            books.insert(book.device_id.clone(), book);
        }
        Ok(Ledger {
            books: Mutex::new(books),
            store,
            tables: Tables::default(),
            settled: Notify::new(),
            clock: Mutex::new(Clock {
                steady: Instant::now(),
                wall: now,
            }),
        })
    }

    /// The time, by which the tries are counted. Looked at before every use of
    /// the books, so that a clock that was set moves them along.
    fn now(&self) -> i64 {
        self.look_at(Instant::now(), now_ms())
    }

    fn look_at(&self, steady: Instant, wall: i64) -> i64 {
        let mut clock = self.clock.lock();
        let passed = i64::try_from(steady.saturating_duration_since(clock.steady).as_millis());
        let by = wall - (clock.wall + passed.unwrap_or(0));
        *clock = Clock { steady, wall };
        if by.abs() > SET {
            for (id, book) in self.books.lock().iter_mut() {
                // Written one by one, and of a thousand devices few have
                // anything that goes by the clock.
                if !book.goes_by_the_clock() {
                    continue;
                }
                book::clock_was_set(book, by, wall);
                if let Err(err) = self.store.put(LOGINS, id, book) {
                    tracing::error!(%err, "the ledger of logins could not be moved along with the clock");
                }
            }
        }
        wall
    }

    /// Changes the book of a device and keeps it. Nothing of the change holds
    /// when it cannot be written: a try nobody would remember must not be made.
    fn write<T>(
        &self,
        device_id: &str,
        lightly: bool,
        change: impl FnOnce(&mut Book) -> T,
    ) -> AppResult<T> {
        let now = self.now();
        let mut books = self.books.lock();
        let mut book = books.get(device_id).cloned().unwrap_or_else(|| Book {
            device_id: device_id.to_string(),
            ..Book::default()
        });
        let value = change(&mut book);
        book::prune(&mut book, now);
        if lightly {
            self.store.put_lightly(LOGINS, device_id, &book)?;
        } else {
            self.store.put(LOGINS, device_id, &book)?;
        }
        books.insert(device_id.to_string(), book);
        drop(books);
        Ok(value)
    }

    /// Somebody unlocked this device. The tries of one that was removed from the
    /// list count for it at the same address, and nobody could end those in any
    /// other way. Those of an entry that is there may be another device's.
    fn unlocked_at(&self, app: &App, device: &Device) -> AppResult<()> {
        let known = self.book(&device.id).known;
        let ended = |t: &Try| address::is_at(device, &known, &t.host) && !book::is_open(t);
        let those: Vec<String> = {
            let books = self.books.lock();
            let marks = Marks::of(&known);
            let theirs = books
                .values()
                .filter(|book| marks.same(&book.known).is_none() && book.tries.iter().any(ended));
            theirs.map(|book| book.device_id.clone()).collect()
        };
        for id in those {
            if inventory::get(app, &id).is_ok() {
                continue;
            }
            self.write(&id, false, |book| book.tries.retain(|t| !ended(t)))?;
        }
        Ok(())
    }

    fn book(&self, device_id: &str) -> Book {
        self.books
            .lock()
            .get(device_id)
            .cloned()
            .unwrap_or_default()
    }

    /// Everything that concerns this device, from every entry of the list that
    /// stands for it. `at` is its address, `manual` what its make's file says.
    fn view<T>(
        &self,
        device: &Device,
        manual: Manual,
        now: i64,
        look: impl FnOnce(&View<'_>) -> T,
    ) -> T {
        let books = self.books.lock();
        let empty = Book::default();
        look(&view(&self.store, &books, &empty, device, manual, now))
    }
}

fn view<'b>(
    store: &Store,
    books: &'b HashMap<String, Book>,
    empty: &'b Book,
    device: &Device,
    manual: Manual,
    now: i64,
) -> View<'b> {
    let own = books.get(&device.id).unwrap_or(empty);
    let here = |t: &&Try| address::is_at(device, &own.known, &t.host);
    let (mut copies, mut others) = (Vec::new(), Vec::new());
    let marks = Marks::of(&own.known);
    for book in books.values().filter(|book| book.device_id != device.id) {
        match marks.same(&book.known) {
            Some(true) => copies.push(book),
            // At one address, and nothing says that they are two: the count
            // goes by the address. A device that was removed and added again
            // is found like this, and its count with it.
            None => {
                let mut theirs = book.tries.iter().filter(here).peekable();
                // Two ports forwarded to two cameras. Looked at last: it is a
                // question to the database.
                if theirs.peek().is_some()
                    && !certificates::of_two_devices(store, &device.id, &book.device_id)
                {
                    others.extend(theirs);
                }
            }
            Some(false) => {}
        }
    }
    View {
        own,
        others,
        copies,
        manual,
        now,
    }
}

fn manual(make: Option<&Make>) -> Manual {
    let lock = make.and_then(|make| make.api.login.lock.as_ref());
    Manual {
        tries: lock.filter(|lock| lock.tries > 0).map(|lock| lock.tries),
        minutes: lock
            .filter(|lock| lock.minutes > 0)
            .map(|lock| lock.minutes),
    }
}

/// The make of a device, where its type is one of a camera or a recorder.
pub(crate) fn make_of(app: &App, device: &Device) -> Option<Arc<Make>> {
    profiles::platform(app, &device.profile)
        .ok()
        .and_then(|platform| platform.profile.web.clone())
}

// ------------------------------------------------------------------- logins

/// The login of a vault entry, as it is now.
pub(crate) fn from_vault(app: &App, credential_id: &str, list: List) -> AppResult<Offered> {
    loop {
        let before: Credential = app
            .store()
            .require(CREDENTIALS, credential_id, "credential")?;
        let resolved = credentials::resolve(app, credential_id)?;
        let after: Credential = app
            .store()
            .require(CREDENTIALS, credential_id, "credential")?;
        // Somebody typed a new password between the two: the old number must
        // not stand beside it.
        if before.login_version != after.login_version {
            continue;
        }
        let Some(password) = resolved.password.filter(|_| !resolved.username.is_empty()) else {
            return Err(AppError::unauthorized(format!(
                "the login `{}` has no user name or no password; a camera wants both",
                before.name
            )));
        };
        return Ok(Offered {
            key: Key {
                credential_id: Some(credential_id.to_string()),
                version: before.login_version,
                list,
            },
            login: digest::Login::new(resolved.username, password.as_str()),
            secrets: Secrets::none().with(&password),
            password,
        });
    }
}

/// A login somebody typed for one try. It is a new one each time: whether it
/// is the one of a minute ago could only be known by keeping it.
pub(crate) fn typed(app: &App, username: &str, password: &str, list: List) -> Offered {
    let ledger = app.state::<Ledger>();
    let newest = ledger
        .books
        .lock()
        .values()
        .flat_map(|book| &book.logins)
        .filter(|login| login.key.credential_id.is_none())
        .map(|login| login.key.version)
        .max();
    Offered {
        key: Key {
            credential_id: None,
            // By the clock, so that it stays a new one when the entry of the
            // last one is gone.
            version: newest.map_or(0, |v| v + 1).max(now_ms().unsigned_abs()),
            list,
        },
        login: digest::Login::new(username, password),
        secrets: Secrets::none().with(password),
        password: Zeroizing::new(password.to_string()),
    }
}

impl Offered {
    /// The login for one visit to a device that calls itself `realm`, where
    /// that is known: it is given to no other. It says for itself whether it
    /// was used.
    pub fn login(&self, realm: Option<&str>) -> digest::Login {
        let login = self.login.unused();
        match realm {
            Some(realm) => login.only_for(realm),
            None => login,
        }
    }

    /// The name and the password, for the one way in that wants both in the
    /// message itself.
    pub fn token(&self, created: DateTime<Utc>) -> Token {
        Token::new(self.login.name(), &self.password, created)
    }

    pub fn secrets(&self) -> &Secrets {
        &self.secrets
    }

    /// What a device calls itself, unless it has our own password in it: one
    /// that was told the password could say it back, and its name is kept.
    fn harmless<'r>(&self, realm: Option<&'r str>) -> Option<&'r str> {
        realm.filter(|realm| !self.secrets.are_in(realm))
    }

    pub fn is(&self, other: &Offered) -> bool {
        self.key == other.key
    }
}

// --------------------------------------------------------------- the ledger

/// What is remembered of the way to a device.
pub(crate) struct Before {
    pub realm: Option<String>,
    pub reach: Option<Reach>,
    /// A person allowed this device to be told the password itself.
    pub basic: bool,
}

/// May anything be signed at the address of this device? Asked before the
/// connection is made, because what answers there learns from a question alone
/// who asks it.
pub(crate) fn recognise(app: &App, visitor: &Visitor) -> AppResult<Before> {
    let ledger = app.state::<Ledger>();
    let device = &visitor.device;
    let now = ledger.now();
    let known = ledger.book(&device.id).known;
    let here = address::look(&ledger.tables, app, device, &known, now);
    address::check(device, &here, visitor.by, visitor.this_one)?;
    // What was known of a device that is not the one any more is not used.
    let forget = matches!(here, Here::Other(_)) || visitor.this_one;
    let basic = known.basic.is_some();
    let known = if forget {
        address::Known::default()
    } else {
        known
    };
    Ok(Before {
        realm: known.realms.get(&visitor.way).cloned(),
        reach: known.reached.get(&visitor.way).copied(),
        basic,
    })
}

/// Whether this device may be asked in a way that can cost two wrong tries: with
/// a nonce it gave for an earlier question. A no to that may mean the nonce, and
/// one more answer is needed to know.
pub(crate) fn has_two(app: &App, visitor: &Visitor) -> bool {
    let ledger = app.state::<Ledger>();
    ledger.view(
        &visitor.device,
        manual(visitor.make.as_deref()),
        ledger.now(),
        |view| view.has_two(),
    )
}

/// The realm, the certificate or the address is another one.
pub(crate) fn stranger(device: &Device, what: &str) -> AppError {
    AppError::conflict(address::other_device(device)).with_details(json!({
        "reason": "other_device",
        "device_id": device.id,
        "address": device.address,
        "another": what,
    }))
}

/// Waits for the turn of this login at this device and takes a place in the
/// count. Called when the request is ready to leave, after every other wait:
/// what was true when a question was put in the queue may not be true now.
pub(crate) async fn place(
    app: &App,
    visitor: &Visitor,
    offered: &Offered,
    realm: Option<&str>,
) -> AppResult<Place> {
    let ledger = app.state::<Ledger>();
    let device = &visitor.device;
    let manual = manual(visitor.make.as_deref());
    let turn = match visitor.lane {
        Lane::Question | Lane::Events => Turn::Question,
        Lane::Stream => Turn::Stream,
        Lane::Now => Turn::Now,
    };
    let leads_to = address::leads_to(device).await;
    let host = leads_to.clone().unwrap_or_else(|| address::host(device));
    let started = tokio::time::Instant::now();
    loop {
        let settled = ledger.settled.notified();
        tokio::pin!(settled);
        // Before the look, or an end in between would be missed.
        settled.as_mut().enable();
        let now = ledger.now();
        let answer = {
            let mut books = ledger.books.lock();
            let empty = Book::default();
            // Two entries for one device are known by its name for itself,
            // and it has just said that.
            let own = books.entry(device.id.clone()).or_insert_with(|| Book {
                device_id: device.id.clone(),
                ..Book::default()
            });
            if leads_to.is_some() {
                own.known.leads_to.clone_from(&leads_to);
            }
            if let Some(realm) = offered.harmless(realm) {
                own.known.asked_by(visitor.way, realm);
            }
            let answer = view(&ledger.store, &books, &empty, device, manual, now).ask(
                &offered.key,
                visitor.by,
                turn,
            );
            if answer == Answer::Go {
                let own = books.get(&device.id).unwrap_or(&empty);
                let seen = view(&ledger.store, &books, &empty, device, manual, now);
                let (good, has_two) = (seen.is_good(&offered.key), seen.has_two());
                let mut book = own.clone();
                let id = book.tries.iter().map(|t| t.id + 1).max().unwrap_or(1);
                book.tries.push(Try {
                    id,
                    at: now,
                    key: offered.key.clone(),
                    host: host.clone(),
                    went: Went::Open {
                        stream: turn == Turn::Stream,
                    },
                });
                // It is written before the request leaves, and the request
                // does not leave when it cannot be.
                if good {
                    ledger.store.put_lightly(LOGINS, &device.id, &book)?;
                } else {
                    ledger.store.put(LOGINS, &device.id, &book)?;
                }
                books.insert(device.id.clone(), book);
                return Ok(Place {
                    app: app.clone(),
                    device: device.clone(),
                    offered: offered.clone(),
                    host,
                    way: visitor.way,
                    by: visitor.by,
                    this_one: visitor.this_one,
                    id,
                    good,
                    has_two,
                    state: Leaves::NotYet,
                });
            }
            answer
        };
        if let Answer::No(why) = answer {
            return Err(refusal(device, &why, now));
        }
        let left = PATIENCE.saturating_sub(started.elapsed());
        if tokio::time::timeout(left, settled).await.is_err() {
            return Err(AppError::timeout(format!(
                "another sign-in at `{}` has no answer yet, and a second one beside it could lock the login",
                device.name
            ))
            .with_details(json!({"reason": "login_busy", "device_id": device.id})));
        }
    }
}

/// How far a try has come.
#[derive(Clone, Copy, PartialEq)]
enum Leaves {
    NotYet,
    Left,
    Ended,
}

/// One try, in the count from the moment this exists. Dropped before the
/// request left it is given back; dropped afterwards without a word it stays:
/// nobody knows what the device made of it.
pub(crate) struct Place {
    app: App,
    device: Device,
    offered: Offered,
    /// As the tries have it.
    host: String,
    way: Way,
    by: By,
    this_one: bool,
    id: u64,
    /// The login was known to work, so nothing is lost when a power cut costs
    /// the last second of this.
    good: bool,
    has_two: bool,
    state: Leaves,
}

impl Place {
    fn now(&self) -> i64 {
        self.app.state::<Ledger>().now()
    }

    /// The next thing that happens is that the login goes out.
    pub fn leaves(&mut self) {
        self.state = Leaves::Left;
    }

    /// Whether the device may be asked in a way that can cost two wrong tries.
    pub fn has_two(&self) -> bool {
        self.has_two
    }

    /// It answered 401 so many times more than once to this one try, and may
    /// have counted each.
    pub fn and_more(&self, times: u32) {
        let (id, key, host) = (self.id, self.offered.key.clone(), self.host.clone());
        let now = self.now();
        let ledger = self.app.state::<Ledger>();
        let written = ledger.write(&self.device.id, false, |book| {
            let newest = book.tries.iter().map(|t| t.id).max().unwrap_or(id);
            for more in 1..=u64::from(times) {
                book.tries.push(Try {
                    id: newest + more,
                    at: now,
                    key: key.clone(),
                    host: host.clone(),
                    went: Went::Unsure,
                });
            }
        });
        if let Err(err) = written {
            tracing::error!(%err, device = %self.device.name, "a wrong try could not be kept");
        }
    }

    /// Nothing that holds the login left this computer.
    pub fn unsent(mut self) {
        let id = self.id;
        self.end(|book| book.tries.retain(|t| t.id != id));
    }

    /// The device let it in, at this address and by this name of its own.
    pub fn worked(mut self, realm: Option<&str>, reach: Reach) {
        let (id, key, way) = (self.id, self.offered.key.clone(), self.way);
        let offered = self.offered.clone();
        let realm = offered.harmless(realm);
        let (now, host) = (self.now(), address::host(&self.device));
        let shown = {
            let ledger = self.app.state::<Ledger>();
            ledger.tables.shown(&self.app, &self.device, now)
        };
        let shown = shown.map(|(mac, _)| mac);
        let afresh = self.this_one;
        self.end(|book| {
            book.tries.retain(|t| t.id != id);
            book.worked(&key, now);
            book.known.signed_in(SignedIn {
                way,
                realm,
                reach,
                host,
                shown,
                afresh,
                now,
            });
        });
    }

    /// The device refused it, in the sense the word says.
    pub fn refused(mut self, word: Word) {
        let (id, key) = (self.id, self.offered.key.clone());
        let now = self.now();
        let locked = (word == Word::Locked).then(|| {
            let make = make_of(&self.app, &self.device);
            let ledger = self.app.state::<Ledger>();
            ledger.view(&self.device, manual(make.as_deref()), now, |view| {
                now + view.lock_lasts()
            })
        });
        // This one is news, and no power cut may cost it.
        self.good = false;
        self.end(|book| {
            for t in book.tries.iter_mut().filter(|t| t.id == id) {
                (t.went, t.at) = (Went::Refused, now);
            }
            book.refused(&key, word, now);
            if locked.is_some() {
                book.locked_until = book.locked_until.max(locked);
            }
        });
    }

    /// It was refused, and whoever asked looks into why: the clock of the
    /// device, or a right this account does not have. That is worth one more
    /// question only for a login that works here; of any other this is the
    /// answer.
    pub fn doubted(self, word: Word) {
        if !self.good {
            self.refused(word);
        }
    }

    /// "This account may not do that." Of a login that works here it says
    /// nothing about the login; of any other it may as well mean that the
    /// password is wrong, and counts.
    pub fn not_allowed(self) {
        if self.good {
            self.unsent();
        } else {
            self.refused(Word::RefusedOrLocked);
        }
    }

    /// An answer that does not say what the device made of the login. From one
    /// that works here a status other than "well done" is about the question:
    /// this device has words for a refusal, and used none of them.
    pub fn unclear(self, done: bool) {
        if self.good && !done {
            self.unsent();
        }
    }

    fn end(&mut self, change: impl FnOnce(&mut Book)) {
        self.state = Leaves::Ended;
        let ledger = self.app.state::<Ledger>();
        let key = self.offered.key.clone();
        let shown = |book: &Book| -> Option<Shown> {
            book.login(&key).map(|login| (login.word, login.stopped))
        };
        let written = ledger.write(&self.device.id, self.good, |book| {
            let before = shown(book);
            change(book);
            (before, shown(book))
        });
        ledger.settled.notify_waiters();
        match written {
            Ok((before, after)) => self.tell(before, after),
            // The try was written when it was made, so nothing is forgotten:
            // it goes on counting as one whose end nobody knows.
            Err(err) => {
                tracing::error!(%err, device = %self.device.name, "what came of a sign-in could not be kept")
            }
        }
    }

    fn tell(&self, before: Option<Shown>, after: Option<Shown>) {
        let Some((word, stopped)) = after.filter(|_| before != after) else {
            return;
        };
        changed(&self.app, &self.device.id, self.offered.key.list, word);
        // A person who tries a login is told at once and writes an entry of
        // their own.
        if stopped && self.by != By::Hand {
            write_down(&self.app, &self.device, &self.offered.key, word);
        }
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        let id = self.id;
        match self.state {
            Leaves::Ended => {}
            Leaves::NotYet => self.end(|book| book.tries.retain(|t| t.id != id)),
            Leaves::Left => {
                self.good = false;
                let now = self.now();
                self.end(|book| {
                    for t in book.tries.iter_mut().filter(|t| t.id == id) {
                        (t.went, t.at) = (Went::Unsure, now);
                    }
                });
            }
        }
    }
}

/// A login was stopped at a device. One login is often that of a recorder and
/// of all its cameras, and whoever reads this wants to know where else it ends
/// and where it goes on.
fn write_down(app: &App, device: &Device, key: &Key, word: Word) {
    let ledger = app.state::<Ledger>();
    let make = make_of(app, device);
    let also: Vec<String> = ledger.view(device, manual(make.as_deref()), ledger.now(), |view| {
        view.copies.iter().map(|b| b.device_id.clone()).collect()
    });
    let goes_on = match &key.credential_id {
        Some(_) => {
            let books = ledger.books.lock();
            let elsewhere = books
                .values()
                .filter(|book| book.device_id != device.id && !also.contains(&book.device_id))
                .filter(|book| book.login(key).is_some_and(|login| !login.stopped));
            elsewhere.count()
        }
        None => 0,
    };
    let and = match goes_on {
        0 => String::new(),
        1 => ". It goes on being used at 1 other device".to_string(),
        n => format!(". It goes on being used at {n} other devices"),
    };
    app.audit(
        "login.refused",
        Some(&device.id),
        format!(
            "`{}` refused the login; nothing signs in there with it by itself until somebody says so{and}",
            device.name
        ),
        json!({
            "credential_id": key.credential_id, "list": key.list, "word": word,
            "same_device": also, "goes_on_at": goes_on,
        }),
    );
}

/// What was not known of this login is known now: it was no broken line and no
/// clock, the device refuses it. The tries that were made to find out are in
/// the count already.
pub(crate) fn refused_after_all(app: &App, device: &Device, offered: &Offered) -> AppResult<()> {
    let ledger = app.state::<Ledger>();
    let word = Word::RefusedOrLocked;
    let now = ledger.now();
    let book = ledger.book(&device.id);
    if book.login(&offered.key).is_some_and(|login| login.stopped) {
        return Ok(());
    }
    ledger.write(&device.id, false, |book| {
        for t in book.tries.iter_mut().filter(|t| t.key == offered.key) {
            if t.went == Went::Unsure {
                t.went = Went::Refused;
            }
        }
        book.refused(&offered.key, word, now);
    })?;
    ledger.settled.notify_waiters();
    changed(app, &device.id, offered.key.list, word);
    write_down(app, device, &offered.key, word);
    Ok(())
}

/// The device said how many tries are left, and whether it is locked: for so
/// long as it says, or else as long as its locks last as far as is known.
pub(crate) fn told(
    app: &App,
    visitor: &Visitor,
    left: Option<u32>,
    locked: Option<bool>,
    for_s: Option<u32>,
) -> AppResult<()> {
    let ledger = app.state::<Ledger>();
    let device = &visitor.device;
    let now = ledger.now();
    let manual = manual(visitor.make.as_deref());
    let (usual, copies): (i64, Vec<String>) = ledger.view(device, manual, now, |view| {
        let locked = view.copies.iter().filter(|b| b.locked_until.is_some());
        (
            view.lock_lasts(),
            locked.map(|b| b.device_id.clone()).collect(),
        )
    });
    if locked == Some(false) {
        for id in copies {
            ledger.write(&id, false, |book| book.locked_until = None)?;
        }
    }
    let lasts = for_s.filter(|seconds| *seconds > 0);
    let lasts = lasts.map_or(usual, |seconds| i64::from(seconds) * 1000);
    ledger.write(&device.id, false, |book| {
        if let Some(left) = left {
            book.told = Some(Told { left, at: now });
        }
        if let Some(locked) = locked {
            // Somebody may have unlocked it there before its time was over.
            book.locked_until = locked.then(|| now + lasts.min(book::DAY));
        }
    })
}

/// The device's own numbers were read from it (`login.lock`).
pub fn lock_was_read(app: &App, device_id: &str, lock: Lock) -> AppResult<()> {
    app.state::<Ledger>()
        .write(device_id, false, |book| book.lock = Some(lock))
}

fn changed(app: &App, device_id: &str, list: List, word: Word) {
    app.publish(
        "logins.changed",
        &json!({"device_id": device_id, "list": list, "word": word}),
    );
}

/// Why no try is made, for a person: what is known, and what can be done.
fn refusal(device: &Device, why: &Why, now: i64) -> AppError {
    let minutes = |until: i64| {
        let minutes = (until - now).max(0) / 60_000 + 1;
        if minutes < 90 {
            format!("in {minutes} min")
        } else {
            format!("in {} h", (minutes + 59) / 60)
        }
    };
    let name = &device.name;
    let (reason, message, until) = match why {
        Why::Stopped { word, .. } => (
            "stopped",
            match word {
                Word::Locked => format!(
                    "`{name}` said that this login is locked; it is not tried again by itself"
                ),
                Word::Refused => {
                    format!("`{name}` refused this login before; it is not tried again by itself")
                }
                _ => format!(
                    "`{name}` refused this login before, or it is locked: it does not say which. It is not tried again by itself"
                ),
            },
            None,
        ),
        Why::Locked { until } => (
            "locked",
            format!(
                "`{name}` says that it is locked; it opens again {}",
                minutes(*until)
            ),
            Some(*until),
        ),
        Why::Count {
            ours,
            limit,
            read,
            kept,
            until,
        } => {
            let number = if *read {
                format!("it locks after {limit}")
            } else {
                format!("its own limit is not known, so {limit} are assumed")
            };
            let tries = if *ours == 1 {
                "1 wrong or unanswered try of ours counts".to_string()
            } else {
                format!("{ours} wrong or unanswered tries of ours count")
            };
            let stake = if *kept {
                "The one that can still go wrong without a lock is kept for the login that works there."
            } else {
                "One more could lock it for everybody."
            };
            let again = match until {
                Some(until) => format!("The next one can be made {}.", minutes(*until)),
                None => {
                    "It says that it never forgets one: unlock it on its own page, and say so here."
                        .to_string()
                }
            };
            (
                "count",
                format!(
                    "`{name}` is not signed in to now: {tries} there, and {number}. {stake} {again}"
                ),
                *until,
            )
        }
    };
    AppError::unauthorized(message).with_details(json!({
        "reason": format!("login_{reason}"),
        "device_id": device.id,
        "until": until,
    }))
}

pub fn init(builder: &mut AppBuilder) {
    let ledger = Ledger::open(builder.store().clone())
        // Without it nothing would know which logins were refused, and the
        // next poll would try them all again.
        .expect("the ledger of logins can be read");
    builder.state(ledger);
    rpc::register(&mut builder.router);
}
