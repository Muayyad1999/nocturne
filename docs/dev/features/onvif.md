# Spec: `nocturne-onvif`, the open standard of cameras

An engine crate (no application knowledge, like `nocturne-snmp`). It writes the
questions of ONVIF and reads its answers, over any pair of pipes. What it is for
and who uses it stands in [`../spec-cameras.md`](../spec-cameras.md), chapters
*Doors* and *Operations of the standard*; this document says how the engine is
used and why it is made as it is.

**It opens no socket and keeps no login.** Whoever uses it hands in a `Call`.
**It was never checked against a real camera.** It was built from the published
schemas and from answers of real devices that other projects recorded
(`tests/recorded/SOURCES.md` names each with its licence).

## The surface (contract)

```rust
// ---- one question, one answer -------------------------------------------------
pub fn question(op: Op, args: &Args, purpose: Purpose, login: Option<&Token>) -> Result<Request, Unasked>;
pub fn answer(op: Op, body: &[u8]) -> Result<Value, Fault>;       // in our words
pub fn tree(op: Op, body: &[u8]) -> Result<xml::Element, Fault>;  // as the device wrote it
impl Op { fn all(); fn listed(); fn from_name(&str) -> Option<Op>; fn name(); fn service(); fn class() -> Class; fn reads_back() -> Option<Op>; }
pub enum Class { Read, Use, Change, Disruptive, Dangerous }
pub enum Purpose { Read, Use, Change }                            // Change holds Disruptive and Dangerous too
impl Request { fn shown() -> String; fn bytes(&Fill) -> Result<Body, Unasked>; fn sign() -> &Sign; fn secrets(); }

// ---- what whoever uses it has to bring ----------------------------------------
#[async_trait] pub trait Call: Send + Sync {
    fn reached(&self) -> Reached;                                 // how, by which names, from which address of ours
    fn now(&self) -> Now;                                         // the clock, and a stopwatch nobody sets
    async fn call(&self, to: &Address, ask: &Request) -> Result<Reply, NoAnswer>;   // sends ONCE
    async fn token(&self, created: DateTime<Utc>) -> Option<Token>;                 // one use of the login
}
pub async fn http::exchange(io, to, ask, body, headers) -> Result<Reply, NoAnswer>; // HTTP/1.1 for it, over any pipes
pub async fn first_contact(call: &dyn Call) -> Contact;           // everything that needs no login

// ---- a device -------------------------------------------------------------------
impl Device {
    async fn meet(Arc<dyn Call>) -> Device;  fn known(call, Contact) -> Device;  fn contact() -> Contact;
    async fn ask(op, args, purpose);  async fn value(op, args, purpose);  async fn send(&Request);
    fn stopped() -> Option<Fault>;  fn try_again();
    async fn lenses();  profiles();  stream_address(&Profile);  still_address(&Profile);  async fn key_picture(&str);
    fn sheet() -> Sheet;  async fn off(&Proof) -> Vec<Off>;
    async fn dome(channel) -> Dome;  pointing(&Dome);  presets(&Dome);  focus_motor(channel);  focus_at(&FocusMotor);
    async fn listen() -> Listening;  hear(&mut Listening, &Names) -> Heard;  hang_up(&Listening);  hang_up_old(&str);
    async fn holdings();  recordings();  film_of(&Recording, from, to);  seen_in(..);  replay_address(&str);
    async fn relays();  inputs();  rules(&str);  modules(&str);
}
impl Sheet { async fn read(property, &Target) -> Found;  limits(..) -> Fields;  change(.., &Fields) -> notes;
             fn steps() -> Result<Vec<Step>, Unasked>;  async fn off(&Device) -> Vec<Off>; }
pub const WAYS: &[Way];                                           // property, writes, reads, field by field
```

Every answer is a value or a `Failure`, and every `Failure` is one of the nine
words of a reading (`Failure::word`). `Reading<T>` holds either.

## Using it

1. Implement `Call`. `call` makes the bytes with `Request::bytes` (secrets are
   fetched by name at that moment, never before), signs when `Request::sign` says
   `Http`, sends once, and puts the secrets that went out into `Reply::secrets`, so
   that a device that repeats them cannot make us print them. A 401 comes back as
   an answer. How long it waits is its own affair, with one rule: a device holds
   `PullMessages` for up to ten seconds, so there it has to wait longer than
   that. `tests/http.rs` holds a whole one in forty lines, with the digest
   of `nocturne-transport`.
2. `Device::meet`. It costs five or six questions without a login. Keep the
   `Contact`; `Device::known` takes it up again later. `Device::contact` gives the
   one to keep: with the list of services in it, if that came later.
3. To change a setting: `sheet.change(..)`, show `steps()` (each
   `Request::shown()` is the same text every time, so a plan's hash can be bound
   to it), have it approved, make the sheet again just before sending, compare,
   then `Device::send` for each step. Before the next step prove `Step::first`
   with `Device::off`; send to `Step::at` where it names another address.
   Afterwards `sheet.off(&device)` reads everything anew and says what is not so.
4. Never send a step again because its answer was missing: `Failure::Unknown`
   means "sent, and nobody knows". Read.

## Rules that are easy to break

* **The class is held against the purpose where the question is made**, before
  there is anything that could be sent. A reader cannot even write a change.
* **The clock first.** A token holds the camera's time. It is read before the
  first login, again after five minutes, and when a login is refused although the
  clock has moved since: then the answer is `ClockMoved` and not "wrong password",
  for every question that was on its way with the old time. It excuses one
  refusal: a second one, with nothing accepted in between, counts as a refused
  login, or a camera whose clock never stands would be tried for ever.
* **A refusal is counted although nobody waited for what it means.** Whoever asks
  may drop the question (a screen that is closed). The first refusal left like
  this is forgiven, the next one stops the signing. What the engine cannot count
  is a question dropped *before* its refusal came: it has seen no answer. So let a
  signed question run to its end on a task of its own, whoever waits for it, and
  count the 401 where the answer arrives.
* **"This device has no such service" is said only by a device that told its
  services.** Where the list did not come at the first contact (silence, or a login
  is wanted for it) the next question asks for it again, signed if need be, and a
  list that does not come then either is that failure and not an absence.
* **Digest or token, never both**, and never a second login. After one refusal
  nothing is signed until `try_again`: cameras lock the account for everybody.
  Three questions that start together are one try.
* **A refusal after the login had worked** is either a changed password or
  something this account may not do. One question it was let in for before tells
  the two apart, once for all that were refused together, and meanwhile nothing
  new is signed. What may not be done is remembered by operation and by the lens,
  stream or recording it was about: an account for the gate keeps the gate (of
  pull points the last 64 are remembered, because every one is new). When
  the question that tells gets no answer, nobody knows, and the refusal comes back
  as the device said it; a second one in a row ends the signing.
* **A new `Device` knows nothing of a refused login.** Whoever makes one for every
  question keeps the refusal himself, by device and login.
* **A device leads only to itself.** Every address it names is compared with the
  ones it is known by (`Reached::host`, `Reached::also`) and then *not used*: path
  and port are taken, the host is ours. Anything else is `Failure::Elsewhere`, and
  nothing is sent there.
* **Whole objects go back whole.** The standard has no "change one value": what
  is left out is gone. An object is changed in the tree it was read as, with a
  maker's own elements in it. Two properties in one object are one request.
  The exception is `SetNetworkInterfaces`, where a part that is left out stays:
  only the IPv4 part is sent, so the link and IPv6 cannot be switched by it.
* **A write goes by the service that told the value**, Media 2 or Media 1, and is
  never sent by the other one after silence.
* **Nothing is filled in for the device.** A clock that does not say where it has
  its time from, or whether it is summer time, is not written: every request has to
  say both, and a guess would take it off its time server.
* **A field the device did not tell cannot be changed**, because it could not be
  put back. `null` is a field it told to be none. **What was told can be wanted**:
  each value a sheet reads is accepted by `change` while it is so, also most that
  lie outside of what the device says it takes. The exceptions, when a change is
  taken back: an address the DHCP server gave goes back by `dhcp: true` alone, and
  address, prefix and gateway beside that are refused; a name on the network, a port
  or an address that was *none* cannot be made none again, because the standard has
  no request for it; and a number the device itself does not offer is refused once
  it has another.
* **What cannot be read is not written over.** A text in a code nobody here can
  read holds the mark U+FFFD; a request that holds one is refused, because whole
  objects would carry it into the device. `NaN` and `INF` are words of XML for a
  number and count as not told.
* **Address and gateway**: name servers first; the gateway before the address when
  it lies in the old network, proven by reading before the address is sent; else
  the address, then the gateway from there. Refused when this computer is not in
  the new network, and when the gateway is to go that carries our own questions.
  A new gateway that carries our own questions is said with the change.
  A camera that leaves DHCP is sent its gateway too: the one it names may be the
  DHCP server's. Of several interfaces the one is meant that has the address we
  reached it by; where none has, the first is taken and a note says so. No gateway
  at all is refused unless this computer is in the camera's own network.
  Neither may it have the address of this computer.
* **The port of HTTP or HTTPS, and the address, are two changes.** After either the
  device is somewhere else, and the other could not be sent. The list of who may
  talk to it goes out before a new port.
* **Every move carries its end**, a whole number of seconds, ten at most. Every
  axis the dome has is in the order: one that is left out goes on turning. The
  focus has no such end in the standard, so its stop comes with its start (`Run`).
* **A pull point lives two minutes** and is heard from every ten seconds. It is
  renewed in time, on a stopwatch. After an error the next `hear` renews it and
  has the device say again how everything stands. Once its time has run out without
  an answer it is over (`Listening::is_over`), whatever the device says: a camera
  that was started anew may have no word for that. What `Listening::kept` gives
  has to be stored, or a crash leaves one of a camera's few places taken. It
  holds no login: one in the address is left out, and a secret of ours that stands
  in the path is starred. Such a pull point cannot be ended after a crash and ends
  by itself.
* **Film ends at the device's own present.** A stretch that is still being filmed
  has no end in the answer, and it is told until now, never until the end of the
  day that was asked for. Where the search was cut off in the middle, it is told up
  to the last change that came: what lies behind it nobody has looked at.
* **Makers' own topics are data.** `Names::with` takes them from a device type's
  file; no maker stands in this crate.

## Limits

| What | Limit | Why |
|---|---|---|
| an answer | 4 MiB, 200,000 elements, 32 levels, 64 KiB a text, 512 attributes | a recorder of 256 channels needs a little over 3 MB and 85,000 elements; the deepest honest answer known has 12 levels |
| its head | 64 KiB, 8 times "wait" | honest ones have a few hundred bytes |
| a document type | refused | the only way to make a small document large |
| a search | 20,000 results, 12 empty answers in a row, two minutes | a busy day has a few thousand stretches, and somebody waits for it; `Search::whole` says when there may be more |
| one argument | 1,024 signs | a name, a mark, an address; whole objects are not arguments in this sense |

Everything that reads a stranger's bytes is broken on purpose in every test run,
from a fixed seed (`tests/hostile.rs`; `FUZZ=20 cargo test -p nocturne-onvif --test
hostile` goes on for longer and begins elsewhere).

## What it cannot tell

* H.265 by the older media service: it has no word for it, and `Streams::unsure`
  says that the order of the list was believed.
* Whether a relay is on: only its event says so (`Event::relay`).
* What a dome can do, when it was not asked well: `Dome::unsure` is for a dome that
  has no answer or refuses one. A line that broke is an error and no dome.
* Whether a device kept a value it accepted. Cameras bend numbers to steps of
  their own; `Sheet::off` shows what was wanted and what is there.
* `time.now` takes one word, `now`. A time typed into a plan is over when it is
  approved.

## Tests

| File | Holds |
|---|---|
| `questions.rs`, `questions.txt` | every question to the byte, one line each, checked once against the published schemas with a validator that is no part of this crate (`RECORD=1` writes the file anew: read the difference) |
| `answers.rs`, `accounts.rs` | recorded answers in our words, other prefixes, faults, limits |
| `session.rs`, `http.rs` | clock, login, refusals, the list of services; the whole way through a pair of pipes, and once through a socket and TLS |
| `setup.rs` | all 22 properties written and read back, whole objects, the order of an address |
| `events.rs`, `looking.rs`, `steering.rs` | pull points and dialects; streams and film; dome and focus |
| `hostile.rs` | broken answers, over and over; a flood of names |
