//! A device as it is talked to: every question goes to the service that
//! answers it, signed the way this device wants it and no other, and a refusal
//! is told apart from everything that only looks like one.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use serde_json::Value;

use crate::address::Address;
use crate::answer::{Answer, judge};
use crate::ask::{Args, Request, Sign, question};
use crate::call::Call;
use crate::clock::{Clock, Running};
use crate::contact::{Contact, ServiceAt, Wants, entry, first_contact, place, redirect, wants};
use crate::failure::{Failure, no_answer};
use crate::fault::{Fault, Kind};
use crate::op::{Class, Op, Purpose, Service};
use crate::words;
use crate::xml::Element;

/// How long the camera's clock is believed before it is looked at again, for
/// the devices that want the time inside the login. A camera that lost its
/// power comes back in the year 2000 and refuses the right password; a look
/// costs one question without a login, a refusal may cost the account.
const CLOCK_GOOD_FOR: Duration = Duration::from_secs(300);

/// A device that speaks the standard, over whatever [`Call`] reaches it.
///
/// It signs with the one login the [`Call`] gives and never looks for another.
/// Once that login is refused nothing more is signed until
/// [`Device::try_again`] says so: a device counts wrong tries and then locks
/// the account for everybody.
pub struct Device {
    call: Arc<dyn Call>,
    contact: Contact,
    state: Mutex<State>,
    /// Held by whoever signs before a login has worked: three questions that
    /// start together with a wrong password are three wrong tries.
    first: tokio::sync::Mutex<()>,
}

struct State {
    clock: Running,
    /// By the stopwatch.
    clock_read: Option<Duration>,
    wants: Option<Wants>,
    /// It was asked whether it wants a login at all.
    learned: bool,
    /// Questions it should answer to strangers and does not.
    closed: BTreeSet<Op>,
    accepted: BTreeSet<Op>,
    /// The first signed question it answered. Asked again, it tells a login
    /// that is no longer good from one that may not do something.
    proof: Option<Request>,
    barred: BTreeMap<Op, Fault>,
    stopped: Option<Fault>,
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
            wants: contact.wants,
            learned: contact.wants.is_some() || contact.open.contains(&Op::GetUsers),
            closed: BTreeSet::new(),
            accepted: BTreeSet::new(),
            proof: None,
            barred: BTreeMap::new(),
            stopped: None,
        };
        Device {
            call,
            contact,
            state: Mutex::new(state),
            first: tokio::sync::Mutex::new(()),
        }
    }

    pub fn contact(&self) -> &Contact {
        &self.contact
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
        state.clock_read = None;
    }

    /// Asks one question and gives the answer as the device wrote it.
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
        let to = self.place(request.op().service())?;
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
        let to = self.place(op.service())?;
        self.send_to(&to, &request).await
    }

    fn state(&self) -> MutexGuard<'_, State> {
        // Nothing in here can be left half done by a panic.
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Whether the device named this service among its own.
    pub(crate) fn has(&self, service: Service) -> bool {
        self.contact
            .at(service)
            .is_some_and(|known| known.elsewhere.is_none())
    }

    /// Why a service that is not there is not asked: the device has none, or
    /// it named one somewhere else, which is another thing to look into.
    pub(crate) fn lacks(&self, service: Service) -> Failure {
        let known = self.contact.at(service);
        match known.and_then(|known| known.elsewhere.clone()) {
            Some(elsewhere) => Failure::Elsewhere(elsewhere),
            None => Failure::NoService(service),
        }
    }

    fn place(&self, service: Service) -> Result<Address, Failure> {
        let reached = self.call.reached();
        match self.contact.at(service) {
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
        if let Some(said) = self.state().barred.get(&op) {
            return Err(Failure::NotAllowed { said: said.clone() });
        }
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

    fn is_open(&self, op: Op) -> bool {
        let known_open = self.contact.open.contains(&op) || op.is_open();
        known_open && !self.state().closed.contains(&op)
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
        let waiting = if self.state().accepted.is_empty() {
            Some(self.first.lock().await)
        } else {
            None
        };
        if let Some(said) = self.state().stopped.clone() {
            return Err(Failure::Stopped { said });
        }
        let sign = self.sign().await?;
        let by_token = matches!(sign, Sign::Token(_));
        match self.once(to, request, sign).await {
            Err(Failure::Fault(said)) if said.kind == Kind::NeedsLogin => {
                Err(self.refused(request, said, by_token).await)
            }
            answered => {
                if answered.is_ok() {
                    self.worked(request);
                }
                drop(waiting);
                answered
            }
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
        state.clock = Running::new(Some(&clock), came);
        moved
    }

    fn worked(&self, request: &Request) {
        let mut state = self.state();
        state.accepted.insert(request.op());
        if state.proof.is_none() && request.class() == Class::Read {
            state.proof = Some(request.clone());
        }
    }

    /// Somebody was refused. Is it the login, the clock, or only this account?
    async fn refused(&self, request: &Request, said: Fault, by_token: bool) -> Failure {
        let op = request.op();
        let (worked_before, proof, told) = {
            let state = self.state();
            (
                !state.accepted.is_empty(),
                state
                    .proof
                    .clone()
                    // What was just refused proves nothing about itself.
                    .filter(|_| !state.accepted.contains(&op)),
                state.clock.told,
            )
        };
        if by_token && let Some(moved_ms) = self.read_clock().await {
            return Failure::ClockMoved { moved_ms };
        }
        if let Some(proof) = proof
            && self.still_accepted(&proof).await
        {
            // Not asked again: some devices count a "not allowed" as a wrong
            // password.
            self.state().barred.insert(op, said.clone());
            return Failure::NotAllowed { said };
        }
        self.state().stopped = Some(said.clone());
        Failure::Login {
            said,
            sure: !by_token || told || self.state().clock.told,
            worked_before,
        }
    }

    /// Asks once more what this login was let in for before. One try more, and
    /// the last one if it fails: without it a changed password would look like
    /// one small thing after the other that the account may not do, and every
    /// one of them would count as a wrong try.
    async fn still_accepted(&self, proof: &Request) -> bool {
        let (Ok(to), Ok(sign)) = (self.place(proof.op().service()), self.sign().await) else {
            return false;
        };
        self.once(&to, proof, sign).await.is_ok()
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
