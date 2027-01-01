//! A device as it is talked to: every question goes to the service that
//! answers it, signed the way this device wants it and no other, and a refusal
//! is told apart from everything that only looks like one.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use chrono::{DateTime, Utc};
use serde_json::Value;

use crate::address::Address;
use crate::answer::{Answer, judge};
use crate::ask::{Args, Request, Sign, question};
use crate::call::Call;
use crate::clock::{Clock, Running};
use crate::contact::{
    Contact, Entry, ServiceAt, Wants, capability_list, entry, first_contact, place, redirect,
    service_list, wants,
};
use crate::failure::{Failure, Word, no_answer};
use crate::fault::{Fault, Kind};
use crate::op::{Class, Op, Purpose, Service};
use crate::words;
use crate::xml::Element;

/// How long the camera's clock is believed before it is looked at again, for
/// the devices that want the time inside the login. A camera that lost its
/// power comes back in the year 2000 and refuses the right password; a look
/// costs one question without a login, a refusal may cost the account.
const CLOCK_GOOD_FOR: Duration = Duration::from_secs(300);

/// How many pull points are remembered as ones a login was taken or refused
/// for. Each has an address of its own, and a program that listens for a year
/// has had thousands.
const PULL_POINTS: usize = 64;

/// After so many refusals that nobody waited out the next one stops the
/// signing without being looked into.
const GIVEN_UP: u8 = 1;

/// A device that speaks the standard, over whatever [`Call`] reaches it.
///
/// It signs with the one login the [`Call`] gives and never looks for another.
/// Once that login is refused nothing more is signed until
/// [`Device::try_again`] says so: a device counts wrong tries and then locks
/// the account for everybody.
///
/// It remembers that refusal for as long as it lives, and no longer: a new
/// `Device` knows nothing of it. Whoever makes one for every question has to
/// keep the refusal itself, by device and login, and look there first.
pub struct Device {
    call: Arc<dyn Call>,
    state: Mutex<State>,
    /// Held by whoever signs while nobody knows whether the login is good:
    /// three questions that start together with a wrong password are three
    /// wrong tries.
    one_by_one: tokio::sync::Mutex<()>,
    /// Held by whoever asks for the list of services that the first contact did
    /// not get.
    listing: tokio::sync::Mutex<()>,
}

/// An operation, where it goes, and the parts of the device it is about. An
/// account may look at the gate and not at the office, and a pull point that
/// was refused says nothing about the next one.
type About = (Op, String, Vec<String>);

fn about(to: &Address, request: &Request) -> About {
    (request.op(), to.path().to_owned(), request.about().to_vec())
}

/// Of pull points only the last ones are of any use. To forget one costs a
/// question more at the next refusal.
fn is_full<'a>(all: impl Iterator<Item = &'a About>) -> bool {
    all.filter(|(op, ..)| op.is_at_pull_point()).count() >= PULL_POINTS
}

struct State {
    contact: Contact,
    clock: Running,
    /// By the stopwatch.
    clock_read: Option<Duration>,
    /// How often the camera's clock was found somewhere else, and how far off
    /// it was the last time. Of two questions signed by the old time only the
    /// first finds out itself.
    moves: u32,
    moved_ms: i64,
    wants: Option<Wants>,
    /// It was asked whether it wants a login at all.
    learned: bool,
    /// Questions it should answer to strangers and does not.
    closed: BTreeSet<Op>,
    accepted: BTreeSet<About>,
    /// The first signed question it answered. Asked again, it tells a login
    /// that is no longer good from one that may not do something.
    proof: Option<Request>,
    barred: BTreeMap<About, Fault>,
    /// A login that had worked was refused, and why is not known yet.
    doubt: bool,
    /// The question that was to clear such a doubt got no answer.
    unproven: bool,
    /// A refusal was put down to the camera's clock, and nothing was accepted
    /// since.
    excused: bool,
    /// How many refusals nobody waited out: what they meant was never found.
    given_up: u8,
    stopped: Option<Fault>,
}

/// What asking once more for something it was let in for says about a login.
enum Login {
    Good,
    Bad,
    /// No answer, or one that says nothing about logins.
    Unknown,
}

impl Device {
    /// Takes up a device that is met for the first time, or again after its
    /// firmware changed.
    pub async fn meet(call: Arc<dyn Call>) -> Device {
        let contact = first_contact(&*call).await;
        Device::known(call, contact)
    }

    /// Takes up a device by what the first contact found, now or earlier.
    ///
    /// From an earlier one the clock is not believed: it is read again before
    /// the first login.
    pub fn known(call: Arc<dyn Call>, contact: Contact) -> Device {
        let now = call.now();
        let state = State {
            clock: Running::new(contact.clock.value.as_ref(), now),
            clock_read: None,
            moves: 0,
            moved_ms: 0,
            wants: contact.wants,
            learned: contact.wants.is_some() || contact.open.contains(&Op::GetUsers),
            contact,
            closed: BTreeSet::new(),
            accepted: BTreeSet::new(),
            proof: None,
            barred: BTreeMap::new(),
            doubt: false,
            unproven: false,
            excused: false,
            given_up: 0,
            stopped: None,
        };
        Device {
            call,
            state: Mutex::new(state),
            one_by_one: tokio::sync::Mutex::new(()),
            listing: tokio::sync::Mutex::new(()),
        }
    }

    /// What is known of it by now: the first contact, with the list of services
    /// that came later where that one had not got it. This is the one to keep.
    pub fn contact(&self) -> Contact {
        self.state().contact.clone()
    }

    pub fn call(&self) -> &dyn Call {
        &*self.call
    }

    /// The refusal after which nothing is signed any more, if there was one.
    pub fn stopped(&self) -> Option<Fault> {
        self.state().stopped.clone()
    }

    /// Lets it sign again: a person looked at it, or there is a new login.
    pub fn try_again(&self) {
        let mut state = self.state();
        state.stopped = None;
        state.barred.clear();
        state.accepted.clear();
        state.proof = None;
        state.doubt = false;
        state.unproven = false;
        state.excused = false;
        state.given_up = 0;
        state.clock_read = None;
    }

    /// Asks one question and gives the answer as the device wrote it: a device
    /// that repeats what went out to it may have a password of ours in it.
    /// What is to be shown or kept comes from [`Device::value`].
    pub async fn ask(&self, op: Op, args: Args, purpose: Purpose) -> Result<Element, Failure> {
        let answer = self.answer(op, args, purpose).await?;
        Ok((*answer).clone())
    }

    /// Asks one question and gives the answer in our words, as
    /// [`answer`](crate::answer) does.
    pub async fn value(&self, op: Op, args: Args, purpose: Purpose) -> Result<Value, Failure> {
        let answer = self.answer(op, args, purpose).await?;
        Ok(words::of(op, &answer))
    }

    /// Sends a request that was made, shown and approved before.
    ///
    /// Once. When what comes back does not say whether it was done the answer
    /// is [`Failure::Unknown`], and only reading tells.
    pub async fn send(&self, request: &Request) -> Result<Element, Failure> {
        let to = self.find(request.op().service()).await?;
        let answer = self.send_to(&to, request).await?;
        Ok((*answer).clone())
    }

    pub(crate) async fn answer(
        &self,
        op: Op,
        args: Args,
        purpose: Purpose,
    ) -> Result<Answer, Failure> {
        let request = question(op, &args, purpose, None)?;
        let to = self.find(op.service()).await?;
        self.send_to(&to, &request).await
    }

    fn state(&self) -> MutexGuard<'_, State> {
        // Nothing in here can be left half done by a panic.
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Whether the device named this service among its own. An error when it
    /// has not told its services: then nobody knows.
    pub(crate) async fn has(&self, service: Service) -> Result<bool, Failure> {
        self.know_services().await?;
        let state = self.state();
        let known = state.contact.at(service);
        Ok(known.is_some_and(|known| known.elsewhere.is_none()))
    }

    /// Why a service that is not there is not asked: the device has none, or
    /// it named one somewhere else, which is another thing to look into. To be
    /// said only after [`Device::has`] said no.
    pub(crate) fn lacks(&self, service: Service) -> Failure {
        let state = self.state();
        let known = state.contact.at(service);
        match known.and_then(|known| known.elsewhere.clone()) {
            Some(elsewhere) => Failure::Elsewhere(elsewhere),
            None => Failure::NoService(service),
        }
    }

    /// What the device's own clock shows now, as far as it told; ours else.
    pub(crate) fn its_time(&self) -> DateTime<Utc> {
        self.state().clock.time(self.call.now())
    }

    /// Where a service answers. Asks for the list of them when there is none
    /// yet: that it could not be read is no word about what the device has.
    async fn find(&self, service: Service) -> Result<Address, Failure> {
        // This one needs no list, and is the one that is asked for it.
        if service != Service::Device {
            self.know_services().await?;
        }
        self.place(service)
    }

    /// Reads the list of services if the first contact did not get it: the
    /// device was silent then, or it wants a login for it.
    async fn know_services(&self) -> Result<(), Failure> {
        let known = || {
            let word = self.state().contact.services.word;
            matches!(word, Word::Value | Word::Empty)
        };
        if known() {
            return Ok(());
        }
        let _listing = self.listing.lock().await;
        if known() {
            return Ok(());
        }
        let entries = self.service_entries().await?;
        let reached = self.call.reached();
        self.state().contact.know(entries, &reached);
        Ok(())
    }

    /// The same two questions as at the first contact, signed where it wants
    /// that.
    async fn service_entries(&self) -> Result<Vec<Entry>, Failure> {
        let to = self.place(Service::Device)?;
        let args = Args::none().with("with_capabilities", false);
        let request = question(Op::GetServices, &args, Purpose::Read, None)?;
        match self.send_to(&to, &request).await {
            Ok(answer) => {
                let entries = service_list(&answer);
                if !entries.is_empty() {
                    return Ok(entries);
                }
            }
            Err(Failure::Fault(_) | Failure::NotAllowed { .. }) => {}
            Err(failure) => return Err(failure),
        }
        let request = question(Op::GetCapabilities, &Args::none(), Purpose::Read, None)?;
        let answer = self.send_to(&to, &request).await?;
        Ok(capability_list(&answer))
    }

    fn place(&self, service: Service) -> Result<Address, Failure> {
        let reached = self.call.reached();
        match self.state().contact.at(service) {
            Some(ServiceAt {
                elsewhere: Some(elsewhere),
                ..
            }) => Err(Failure::Elsewhere(elsewhere.clone())),
            Some(known) => place(&reached, &known.path, known.door),
            // The device service is where the first questions went, whether or
            // not it stands on the list.
            None if service == Service::Device => entry(&reached),
            None => Err(Failure::NoService(service)),
        }
    }

    /// Sends to a given address of this device: a service's, or the one a pull
    /// point was given.
    pub(crate) async fn send_to(&self, to: &Address, request: &Request) -> Result<Answer, Failure> {
        let op = request.op();
        self.not_barred(&about(to, request))?;
        if self.is_open(op) || !self.wants_a_login(op).await? {
            match self.once(to, request, Sign::Nothing).await {
                Err(Failure::Fault(fault)) if fault.kind == Kind::NeedsLogin => {
                    self.state().closed.insert(op);
                    if op.class() != Class::Read {
                        // It said no, clearly. How it wants to be asked is
                        // known now; asking again is for whoever decided this.
                        return Err(Failure::Fault(fault));
                    }
                }
                other => return other,
            }
        }
        self.signed(to, request).await
    }

    fn not_barred(&self, about: &About) -> Result<(), Failure> {
        match self.state().barred.get(about) {
            Some(said) => Err(Failure::NotAllowed { said: said.clone() }),
            None => Ok(()),
        }
    }

    fn is_open(&self, op: Op) -> bool {
        let state = self.state();
        let known_open = state.contact.open.contains(&op) || op.is_open();
        known_open && !state.closed.contains(&op)
    }

    /// Finds out how the device wants to be signed in to, with questions that
    /// change nothing and carry no password. Once a device.
    async fn wants_a_login(&self, op: Op) -> Result<bool, Failure> {
        {
            let state = self.state();
            if state.wants.is_some() {
                return Ok(true);
            }
            if state.learned || matches!(op, Op::GetDeviceInformation | Op::GetUsers) {
                return Ok(false);
            }
        }
        let to = self.place(Service::Device)?;
        for op in [Op::GetDeviceInformation, Op::GetUsers] {
            let request = question(op, &Args::none(), Purpose::Read, None)?;
            match self.once(&to, &request, Sign::Nothing).await {
                Err(Failure::Fault(fault)) if fault.kind == Kind::NeedsLogin => break,
                // Silence says nothing about logins, and one question less is
                // asked into it.
                Err(failure @ (Failure::NoAnswer(_) | Failure::Moved(_))) => return Err(failure),
                _ => {}
            }
        }
        let mut state = self.state();
        state.learned = true;
        Ok(state.wants.is_some())
    }

    async fn signed(&self, to: &Address, request: &Request) -> Result<Answer, Failure> {
        let about = about(to, request);
        let unsure = {
            let state = self.state();
            state.accepted.is_empty() || state.doubt
        };
        let waiting = if unsure {
            let waiting = self.one_by_one.lock().await;
            // Whoever was first may have found out what this would ask.
            self.not_barred(&about)?;
            Some(waiting)
        } else {
            None
        };
        self.not_stopped()?;
        let sign = self.sign().await?;
        let by_token = matches!(sign, Sign::Token(_));
        let moves = self.state().moves;
        match self.once(to, request, sign).await {
            Err(Failure::Fault(said)) if said.kind == Kind::NeedsLogin => {
                // From here on nothing new is signed until it is known why.
                // Those that are on their way cannot be called back, but they
                // ask the question that tells only once.
                self.state().doubt = true;
                let _waiting = match waiting {
                    Some(waiting) => waiting,
                    None => self.one_by_one.lock().await,
                };
                self.not_stopped()?;
                let moved = {
                    let state = self.state();
                    (by_token && state.moves != moves).then_some(state.moved_ms)
                };
                if let Some(moved_ms) = moved {
                    return Err(Failure::ClockMoved { moved_ms });
                }
                // Whoever asked may leave while this is looked into: a screen is
                // closed, and opened again. Counted before the first wait, or
                // every opening would be one more wrong try.
                let given_up = {
                    let mut state = self.state();
                    state.given_up += 1;
                    state.given_up > GIVEN_UP
                };
                if given_up {
                    self.state().stopped = Some(said.clone());
                    return Err(Failure::Login {
                        said,
                        // Only a token holds a time that may have been wrong.
                        sure: !by_token,
                        worked_before: !self.state().accepted.is_empty(),
                    });
                }
                let why = self.refused(about, said, by_token).await;
                let mut state = self.state();
                state.given_up = state.given_up.saturating_sub(1);
                drop(state);
                Err(why)
            }
            answered => {
                if answered.is_ok() {
                    self.worked(about, request);
                }
                drop(waiting);
                answered
            }
        }
    }

    fn not_stopped(&self) -> Result<(), Failure> {
        match self.state().stopped.clone() {
            Some(said) => Err(Failure::Stopped { said }),
            None => Ok(()),
        }
    }

    async fn sign(&self) -> Result<Sign, Failure> {
        let wants = self.state().wants;
        if wants != Some(Wants::Token) {
            return Ok(Sign::Http);
        }
        let now = self.call.now();
        let fresh = self
            .state()
            .clock_read
            .is_some_and(|read| now.steady.saturating_sub(read) < CLOCK_GOOD_FOR);
        if !fresh {
            // A camera that does not tell its time gets ours, or what it told
            // before; there is nothing better.
            self.read_clock().await;
        }
        let now = self.call.now();
        let created = self.state().clock.time(now);
        match self.call.token(created).await {
            Some(token) => Ok(Sign::Token(token)),
            None => Err(Failure::NoLogin),
        }
    }

    /// Reads the camera's clock without a login and sets ours by it. Gives how
    /// far it had moved.
    async fn read_clock(&self) -> Option<i64> {
        let to = entry(&self.call.reached()).ok()?;
        let request =
            question(Op::GetSystemDateAndTime, &Args::none(), Purpose::Read, None).ok()?;
        let asked = self.call.now();
        let answer = self.once(&to, &request, Sign::Nothing).await;
        let came = self.call.now();
        let mut state = self.state();
        // Also when it did not answer: once in five minutes is enough.
        state.clock_read = Some(came.steady);
        let clock = Clock::read(&*answer.ok()?, asked, came)?;
        let moved = state
            .clock
            .told
            .then(|| state.clock.moved(&clock, came))
            .flatten();
        if let Some(moved_ms) = moved {
            state.moves += 1;
            state.moved_ms = moved_ms;
        }
        state.clock = Running::new(Some(&clock), came);
        moved
    }

    fn worked(&self, about: About, request: &Request) {
        let mut state = self.state();
        if about.0.is_at_pull_point() && is_full(state.accepted.iter()) {
            state.accepted.retain(|(op, ..)| !op.is_at_pull_point());
        }
        state.accepted.insert(about);
        state.doubt = false;
        state.unproven = false;
        state.excused = false;
        state.given_up = 0;
        if state.proof.is_none() && request.class() == Class::Read {
            state.proof = Some(request.clone());
        }
    }

    /// Somebody was refused. Is it the login, the clock, or only this account?
    async fn refused(&self, about: About, said: Fault, by_token: bool) -> Failure {
        let (worked_before, proof, told) = {
            let state = self.state();
            (
                !state.accepted.is_empty(),
                state
                    .proof
                    .clone()
                    // Refused for what it was let in for until now: that is a
                    // changed password, and asking again a second wrong try.
                    .filter(|_| !state.accepted.contains(&about)),
                state.clock.told,
            )
        };
        let moved = match by_token {
            true => self.read_clock().await,
            false => None,
        };
        // Once. A clock that is somewhere else at every look would excuse one
        // wrong password after the other, until the account is locked.
        if let Some(moved_ms) = moved
            && !std::mem::replace(&mut self.state().excused, true)
        {
            return Failure::ClockMoved { moved_ms };
        }
        let login = match proof {
            Some(proof) => self.still_accepted(&proof).await,
            None => Login::Bad,
        };
        let mut state = self.state();
        match login {
            Login::Good => {
                state.doubt = false;
                state.unproven = false;
                state.excused = false;
                if about.0.is_at_pull_point() && is_full(state.barred.keys()) {
                    state.barred.retain(|(op, ..), _| !op.is_at_pull_point());
                }
                // Not asked again: some devices count a "not allowed" as a
                // wrong password.
                state.barred.insert(about, said.clone());
                return Failure::NotAllowed { said };
            }
            // A line that broke just now is no wrong password. Once: a second
            // refusal without a word about why would be a guess, and the next
            // may lock the account.
            Login::Unknown if !state.unproven => {
                state.unproven = true;
                return Failure::Fault(said);
            }
            Login::Unknown | Login::Bad => {}
        }
        state.stopped = Some(said.clone());
        Failure::Login {
            said,
            // The time that went into it, not the one that was read since.
            sure: !by_token || (told && moved.is_none()),
            worked_before,
        }
    }

    /// Asks once more what this login was let in for before. One try more, and
    /// the last one if it fails: without it a changed password would look like
    /// one small thing after the other that the account may not do, and every
    /// one of them would count as a wrong try.
    async fn still_accepted(&self, proof: &Request) -> Login {
        let (Ok(to), Ok(sign)) = (self.place(proof.op().service()), self.sign().await) else {
            return Login::Unknown;
        };
        match self.once(&to, proof, sign).await {
            Ok(_) => Login::Good,
            Err(Failure::Fault(fault)) if fault.kind == Kind::NeedsLogin => Login::Bad,
            Err(_) => Login::Unknown,
        }
    }

    /// One request, one answer, and what that means.
    async fn once(&self, to: &Address, request: &Request, sign: Sign) -> Result<Answer, Failure> {
        let op = request.op();
        let writes = op.class() != Class::Read;
        let signed = sign != Sign::Nothing;
        let request = request.clone().signed(sign);
        let reply = match self.call.call(to, &request).await {
            Ok(reply) => reply,
            Err(no) if writes && !no.is_unheard() => {
                return Err(Failure::Unknown {
                    op,
                    word: no_answer(&no),
                    why: no.to_string(),
                });
            }
            Err(no) => return Err(no.into()),
        };
        if let Some(failure) = redirect(&reply, &self.call.reached()) {
            return Err(failure);
        }
        judge(op, &reply).map_err(|fault| match fault.kind {
            Kind::Broken if writes => Failure::Unknown {
                op,
                word: crate::Word::Broken,
                why: fault.to_string(),
            },
            Kind::NeedsLogin => {
                if !signed {
                    let mut state = self.state();
                    if state.wants.is_none() {
                        state.wants = Some(wants(&reply.challenges));
                    }
                }
                Failure::Fault(fault)
            }
            _ => Failure::Fault(fault),
        })
    }
}
