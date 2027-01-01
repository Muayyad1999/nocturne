# Cameras: find, name, place, watch and set up every camera and recorder

Is camera 14 all right, where does it hang, which port feeds it, does anybody
record it, and what has to be done so that it works again? The programs of the
camera makers know their own cameras and nothing of the network they hang on.
Nocturne knows the network. This feature joins the two: every camera and
recorder, of whatever make, with its switch, port and building beside its
picture, and one place to set up one of them or two hundred. The menu calls it
**Cameras**; it is in both editions.

**What a person gets**

* Every camera and recorder found without typing an address, whatever its
  make: model, serial number, firmware, "no password yet". Sixty new cameras at
  one factory address are sixty rows (`spec-identify.md`).
* Switch, port and building beside every camera. The building is written once,
  on the switch. A camera behind an unmanaged switch has its building all the
  same; what is not known is counted, and each number is one click from being
  repaired.
* The picture beside the port: a still at once, live with the next whole
  picture, and never a frozen one that looks alive.
* One sentence when something is wrong: state and since when, where, why, what
  next.
* A wall with tours and further monitors, steering, sound, speaking, and "ten
  minutes ago" on the same tile, from recorders and from cards.
* A copy for the police that opens on any computer and says itself where, when
  and by whose clock.
* First password, address, name, time, picture, streams, recorder: for one
  camera or for two hundred, as one plan that is approved once, checked camera
  by camera and taken back camera by camera.
* Whether yesterday was recorded, how far back, and when a disk is full.
* Another make is a file. A make nobody has heard of works as far as the open
  standards carry it.

**What this is not.** Not a recorder: it does not record all cameras day and
night, though it can stand in for a broken recorder for some days. Not a judge
of people: no faces, no detection of its own. No cloud, no account, nothing
sent out. Not a second way to change a device: every setting goes through the
change pipeline. It never tries a login nobody chose. What a thing *is* belongs
to `spec-identify.md`, places and ports to `spec-physical.md`, roles and visits
to `spec-people.md`; this file says what it takes from each and works without
the last two.

**Words.** *Camera*: one box with one or more lenses. *Lens*: `{device_id,
channel}`, what one tile shows; most cameras have channel 1 only. *Recorder*:
holds film of other cameras; its *channels* are the cameras it knows. *Full*,
*light*, *third*: the streams of a lens; makers say main and sub. *Way*: how
one make reads or writes one thing. *Property*: a setting in our words,
`video.light.codec`. *Tile*: a place on the screen that shows one lens.
*Source*: one connection to one stream of one lens, however many look at it.
*View*: what one window shows. *Still*: one picture. *Clip*: film kept on this
machine. *Copy*: film handed out. *Case*: a folder of what belongs together.
*Box*: a switch whose ports nobody can read, as in `spec-physical.md`.
*Everyday login*: the one for reading and watching.

**Ten rules that decide the hard choices**

1. The network is asked first, the camera second. A switch answers without the
   camera's login, cannot be locked by us, and knows about a camera that is
   dead.
2. One refused login ends everything automatic that signs in from the same list
   of accounts, on every protocol, until a person acts.
3. A place is never copied. It is asked for, so one corrected building corrects
   two hundred cameras.
4. *Not known*, *not asked*, *cannot be asked* and *could not ask* are four
   answers and look different.
5. The first thing that is wrong is said, once. One dead uplink is one alarm,
   not forty.
6. Nothing is offered that cannot work: no "restart at the port" on a switch
   that takes no orders.
7. Nothing repairs itself, unless a person approved that exact plan beforehand,
   for that exact case, for a limited time.
8. What is still true after the camera was switched off and on is
   configuration, and goes through the change pipeline. Watching, steering and
   a lamp for a minute are not.
9. A device type is a file. No maker's name stands in Rust or in the screens.
10. The simple thing that is always right wins over the clever thing that is
    sometimes wrong. A guess is offered with its evidence and never written.

## The sentence

About every camera there is one sentence, in lists, reports, alarms and for the
assistant, always in this order: **state and since when, where, why, what
next**.

> **Camera 14, Gate 3 is silent since 17:42.** Building B, on ATTIC-B port 3,
> which hangs on SW-B2 port 12. The other seven on ATTIC-B answer, so it is
> this camera, its cable, or port 3; ATTIC-B cannot be asked which. **Next:**
> have somebody pull and plug port 3. It cannot be restarted from here.

> **Camera 22, Yard east is off since 17:05.** Building B, SW-B2 port 7. SW-B2
> refuses it power: 368 of 370 W are in use since the lamps came on. **Next:**
> take one device off SW-B2; ports 3 and 16 feed nobody.

What is not known stands in the same place, in the same size of letter. The
first part is one of these words, and no screen has others:

| Word | Is said when | Is never |
|---|---|---|
| `answers` Answers | the last question was answered; the time is shown | "its picture is good" |
| `silent` Silent since | two questions in a row got no answer; the time is that of the first. Until monitoring hands that time out (S9a) it is "Silent, last answer 17:42" | "off" |
| `off` Off | its port gives no power or is shut, or a person marked it off | a guess |
| `cannot_say` Cannot say | what would tell us does not answer itself: the recorder, the way to that network | fine |
| `not_asked` Not asked | nothing watches it, and why | a fault |
| `refused` Login refused · `locked` Locked until 14:22 · `new` No password yet | three things with three ways out; a make that does not tell the first two apart is "Refused or locked: it does not say which" | "offline" |
| `stopped` Picture stopped at 14:03 | connected, and no new picture since | live |
| `not_recorded` Not recorded · `not_told` Could not ask | the recorder says there is nothing · the recorder did not answer | each other |

Beside the word stand **four lamps**, always the same four in the same order:
*Network* (its port and its address), *Login*, *Picture* (a whole picture came,
when), *Recorded*. A lamp is green with its age, amber, red, or grey with a
reason; grey is not green. Colour is never the only sign: each lamp has a shape
and a word.

**Marks of a fact** are those of Places: an eye (seen, with its age), a pen
(written, with name and date), a chain (follows from others), a tilde (assumed,
or learned from fewer than five cases).

## The model (contract)

One camera is **one inventory device**; its `device_id` is the only key used by
monitoring, alerts, jobs, changes, maps, search and the assistant. There is no
second list. Of the inventory's record:

| Field | For a camera |
|---|---|
| `name` | the one name. What the camera, its picture and the recorder say are *seen* names, compared with this one |
| `address` | its address; empty for a camera that only its recorder can reach. The inventory takes an empty address with `transport: none`, and an empty text finds no device ("Asked of others") |
| `profile` | `dahua_camera`, `uniview_recorder` …; `onvif_camera` where only the standard is known |
| `role` | `camera`, `recorder`, `encoder` or `intercom` |
| `transport` | `none`: it has no command line. In a lab too: there its field `lab` leads every connection into the lab |
| `port` | the port the monitor knocks at where echoes are not answered: 554 |
| `credential_id` | the everyday login |
| `site` | free text as today, **never written by this feature**: the building comes from the switch |

### Written by a person

```ts
Camera {                     // table `camera`, one row per device_id
  device_id, kind: 'camera'|'recorder'|'encoder'|'intercom', rev,
  number?: int,              // "fourteen", what people say; unique, proposed, never forced
  also?: [string],           // nicknames and earlier names; search finds them
  state: 'in_use'|'spare'|'not_mounted'|'retired', state_at,
  looks_at?: string,         // where it looks, in words; a gate or a door as a thing is `sees` of Places. Where it hangs is a place, asked for, not kept
  lenses?: [{ channel, name?, looks_at?, turn?: 0|90|180|270, fisheye?: bool }],  // only where there is more to say than for channel 1
  beside?: { left?: Lens, right?: Lens, opposite?: Lens }, order?: number,   // its neighbours; the order somebody walks past
  shows?: ['street'|'neighbour'|'workplace'|'private'], why?: string, keep_days?: int,     // for the register, and for what is kept
  label?: { maker?, model?, serial?, mac?, by, at },   // what a list or a person says it is, kept apart from what it says itself, which wins where both are there
  hands_off?: { why, by, at, only?: [property] },          // in no batch, restarted from no list; `only`: just these settings are left alone
  powered_by?: 'port'|'own_supply',        // own supply: no watts at the port are then no fault
  ports?: { http?, https?, rtsp?, onvif? },         // where they differ from the profile's
  streams?: { main?: Address, light?: Address },    // typed for a make without a file, kept without a login: one that stood in it is taken out and offered to the vault
  logins?: { changes?: credential_id,               // used inside an approved change only
    onvif?: credential_id },                        // where the make keeps a second list of accounts for the open standard; without it the standard is not asked there
  through?: { recorder: device_id, channel },       // it has no address of its own
  on_box?: { box: device_id, port?, how: 'typed'|'test'|'photo'|'import', by, at },  // until Places is there, "Where it is"
  direct?: { switch: device_id, port, by, at },     // a person said "plugged in directly": that port is its own. Saved with switch and port, as they stood on the screen
  mount?: { height_m?, lens_mm?, note? }, before?: [{ serial?, mac?, model?, until, change_id? }] }
Lens { device_id, channel }
```

`before` holds the boxes that hung here earlier: number, name, place, views,
rules and film stay with the camera when the box is replaced. Every write is
audited and can be taken back from the camera's history. Which key opens its
cabinet and whom to call are the inventory's note and the contact of the place;
the sheet for whoever goes there shows both.

### Seen

What a device or its neighbour said, with who said it, when and how. The next
reading replaces it, the one before is kept, nobody edits it.

| What | From | Kept in |
|---|---|---|
| what it is | finders, first look, switches, leases, recorders | `identity.*`, by discovery |
| readings by topic: `facts, clock, network, video_limits, lens, storage, accounts` (names and rights), `sessions, recording, log` and, of a recorder, `channels` | the device, through its profile | the core's named readings, topic `cam.<topic>` (below) |
| its settings, all that are read | the device | configuration store, kind `settings`: a version when something changed (`store.config_insert(device_id, "settings", …)`) |
| its port: link, speed, watts, errors, network, addresses | the switch | as today |
| proof of a picture: when the last whole one came, size, codec, how | any viewer, the test, the night check | `camera_proof`, a row for each lens and stream |
| events | its event stream | `camera_event` |
| what was written down when it fell silent | its switch, at the first missed answer | `camera_witness`, the last 20 |

A reading carries one of the nine words of `spec-identify.md` (`value, empty,
refused, needs_login, closed, timeout, not_asked, broken, not_supported`).

**Named readings** stand in the core beside the twelve kinds of network
document, whose list stays closed: `collect::note(app, device_id, topic, word,
why?, value)` and `collect::noted(app, device_id?, topic)`, a table
`readings {device_id, topic, at, word, why?, value, before}`, announced by the
`collect.updated` that exists, as `{device_id, kinds: [], topic, at, source}`. A failed reading keeps the
last value and says since when it is the last. Discovery takes `cam.facts` and
`cam.channels` from there, through the core and not from this feature. What
`cam.facts` says is written as `Kind::Facts` as well, so that the device's page,
search and Insights know model, serial number and firmware of a camera as of
everything else.

### Follows, and is never stored

Place, building, box and port; the sentence; the lamps; the cause; counts; days
until film is overwritten; names and settings that differ; watts on a plain
switch by arithmetic. They are plain functions over the two above, kept in
memory and thrown away when a source changes. *Learned* values are derived too,
with the number of cases beside them (`camera_usual`): start-up time by model
and firmware, watts by hour, link speed, errors a day, events a day. With fewer
than five cases a learned value carries a tilde and only makes Nocturne wait
longer; it never raises an alarm.

### One camera, once

Found by two finders, read from its recorder and typed by a person is one row:
joined on serial number with maker, then ONVIF number with serial or MAC, then
MAC. Never on address, never on name. A list is about the real network: it joins no
camera of a lab, a copy of the network with its serial numbers and all, and a
switch of a lab says nothing about a real camera. What a list says of a camera
that is here fills what is empty. Where it says something else, or a number or
an address that another camera has, nothing is written and the difference is in
`differs`. The same address with **another serial
number** is another camera: "A different device answers at 192.0.2.14 since
today 09:10", with *It replaces Camera 14* and *It is a new one*. A recorder's
channel whose camera is not in the inventory is shown under the recorder, with
what the recorder says of it, and becomes a device when a person takes it in.
What a recorder says joins nothing while it calls that channel disconnected: its
list may be from before the last swap.

**A claim changes nothing.** An answer to a search is a claim anybody in that
network can make. One that would give a camera of the inventory another MAC or
another address is shown ("somebody at 192.0.2.60 says he is Camera 14"), with
*Yes, it moved*, and joined by a person, or by a switch or router that shows
this MAC there.

### Tables, files, ages

Each module of the crate makes its own tables in its `init`, with `CREATE TABLE
IF NOT EXISTS`, so that no two deliveries meet in the core's list of steps:
`camera`, `camera_step` and `camera_edit` (what *Undo* takes back),
`camera_doing` (a step that is being written), `camera_last` (S8a); `camera_clock_day` (one
difference a device and day) (S8b); `camera_proof`, `camera_watched` (S10);
`camera_usual`, `camera_witness` (S13); `camera_view` (S16a), `camera_tour`
(S16b); `camera_span` (S17); `camera_clip`, `camera_copy`, `camera_case`,
`camera_mark` (S18); `camera_template` (S19); `camera_setup`,
`camera_reference` (S20); `camera_night`, `camera_bridge` (S21);
`camera_event`, `camera_rule`, `camera_arming`, `camera_inbox` (S22);
`camera_firmware`, `camera_house` (S24); `camera_round` (S25). In changes:
`change_consent`, `change_worked` (S14), `change_port_login` (S29),
`change_standing` (S31). Only the core's `readings` (S8b) is a step of `SCHEMA`;
its `logins` and `certificates` (S6a) are collections.

Files under `cameras/` in the data folder: `last/<device_id>-<channel>.jpg`
(the newest only), `reference/`, `clips/` (a `.json` beside each),
`pieces/` (fetched film, 48 h), `copies/`, `standin/`, `firmware/` (by SHA-256).
**Every folder has a limit in GB and in days** (a setting each, "Settings"), and
all of them obey one floor of free space (`disk_floor_gb`, 5): what stands in
for a recorder stops first, then what is kept by itself, and a person is told
before. The page names what each folder uses, the largest thing and the oldest.

**Film has an end.** A clip and a case are kept for `keep_clips_days` (90), a
week before that somebody is told; *Keep without an end* is an act of its own
with a reason, and the page lists what is kept so. When a folder is full the
oldest that nobody marked goes first; of clips only the oldest of the person who
keeps the new one, never somebody else's.

**Pictures of rooms are personal.** Keeping last pictures is asked once, in the
first steps, and is off until answered. Lenses marked `private` or `neighbour`
are left out whatever the answer. Switching the keeping off, marking a lens as
one of the two, taking a camera out, replacing it, or giving a lens another
direction deletes what is kept of that lens at once, the last picture and the
reference, with one line in the audit.

**The watch log** is a table of its own, `camera_watched {at, until, who, from,
device_id, channel, what: live|back|still|clip|copy|listen|talk|steer|use,
reason?, case?}`, kept 365 days, because a wall would flood the audit trail and
the trail is thrown away sooner. `from` is the address the viewer came from, or
"this computer"; what Nocturne looks at by itself stands there too, as
"Nocturne, nightly proof". The trail gets one line per person, camera and hour
for watching, and one line for every still taken out, clip, copy, talk, siren,
lamp and relay. Nobody deletes lines; shortening the age is audited.

**Sizes**, by arithmetic for 200 cameras: readings 20 MB; settings 40 MB a
year; last pictures 12 MB; watch log 5 MB a year; events at 200 a camera and
day 0.9 GB in 90 days, so they are off until asked for and stop at 500,000
rows, which the page says.

## Doors: crates, and what the core gains

```
      discovery ── nocturne-identify (packs) · nocturne-netprobe (finders, traces)
          │
nocturne-cameras ── nocturne-onvif · nocturne-video · nocturne-drivers::web (a make is a file)
          │                              │
          ├── settings, operations ──► nocturne-changes ──► approve ──► send ──► prove
          ▼                              ▼
   core: stream::stream · connect::api · logins · media   ◄── one door for every byte
```

| Crate | Is | Never |
|---|---|---|
| `nocturne-onvif` (engine) | writes the standard's questions and reads the answers, over any pair of pipes | opens a socket, keeps a login |
| `nocturne-video` (engine) | RTSP, RTP, H.264, H.265, JPEG, sound, MP4 and `.dav` files; behind the feature `camera` a test camera that speaks RTSP, sends JPEG and misbehaves on command, which ships with the lab; behind the feature `testing` its own H.264 and H.265 pictures as well, which nothing that ships switches on | decodes a camera's picture; names a maker or a device |
| `nocturne-drivers::web` (module) | the camera part of a profile: checks a file, writes its requests, reads its answers into our words | sends anything |
| `nocturne-cameras` (feature) | everything `cameras.*` | links to another feature; sends a setting |

```rust
// nocturne-onvif
pub enum Purpose { Read, Use, Change }                                           // a plain word of this crate; the core puts its own here, whose `Change` holds the key
pub fn question(op: Op, args: &Args, purpose: Purpose, login: Option<&Token>) -> Result<Request, Unasked>;  // refuses an operation that is of another class than `purpose`
pub fn answer(op: Op, body: &[u8]) -> Result<Value, Fault>;                     // in our words; `tree` gives the same answer as the device wrote it
impl Op { pub fn class(self) -> Class /* Read | Use | Change | Disruptive | Dangerous */; pub fn reads_back(self) -> Option<Op>; }
pub struct Args(BTreeMap<String, Value>);                                       // the fields of the table in "Operations of the standard"; what no row names is refused. A secret goes in by the name it is kept under, never as text
#[async_trait] pub trait Call {                                                 // the pipe, the clock and the login, handed in by whoever has them
    fn reached(&self) -> Reached;                                               // host and port, other addresses known to be this device, and our own as it sees it: without that nobody can say whether a new address shuts us out
    fn now(&self) -> Now /* {utc, steady} */;                                   // steady is a stopwatch: our own clock may be set while a login by token is counted in seconds
    async fn call(&self, to: &Address, ask: &Request) -> Result<Reply, NoAnswer>;   // once; a 401 is an answer
    async fn token(&self, created: Utc) -> Option<Token>;                       // one use of the login, at the camera's time
}
pub async fn first_contact(call: &dyn Call) -> Contact;
pub struct Contact { clock: Reading<Clock>, services: Reading<Vec<ServiceAt>>, door: Option<Door> /* where the device believes it was reached, behind a forwarded port */,
    open: Vec<Op> /* answered without a login */, wants: Option<digest|token|basic>, endpoint: Reading<String>, hostname: Reading<String>, facts: Reading<Facts> }
pub struct Reading<T> { word: Word, value: Option<T>, why: Option<String> }     // a silent camera and one without a clock are two things
pub struct Device;                                                              // one login at one device: it signs, asks once, and after a refusal signs nothing until `try_again`. A new one knows nothing of that: the ledger does
// nocturne-video
pub async fn open<S: AsyncRead + AsyncWrite>(io: S, ask: Ask) -> Result<Session, Error>;
pub struct Ask { url: Address /* cannot hold a login */, login: Option<Login>, basic: Basic /* a person's yes for this device */, tracks: Tracks, talk: bool, manners: Manners }
pub struct Tracks { video: bool, sound: bool, metadata: bool }                  // what is not asked for is not set up, so nothing behind it can hold it
pub struct Play { from: Now|Npt(f64)|Clock{start, end}, scale: Option<f32>, rate_control: Option<bool>, frames: All|Whole|WholeEvery(ms), at_once: bool }
pub struct Manners { agent: String, keep_alive: GetParameter|Options, every_s: u16, onvif_replay: bool }        // what a make needs, from its file
impl Session { tracks(); counts(); play(Play); pause(); next() -> Option<Result<Unit, Error>> /* None: the film is over, and another play can follow */; say(&[i16]); close() }
pub struct Unit { track: u8, kind: Key|Picture|Sound|Metadata, stream_us: i64, filmed: Option<Utc>, gap_before: Option<u32>,
    behind: Option<Duration> /* how far arriving has fallen behind the stream's own clock */, description: Option<Arc<Description>>, body: Bytes }
pub enum Error { Refused { realm }, OnlyBasic { realm }, NotAllowed /* 403: locked, or not this account; no password was refused */, Full, NotFound, NotOffered(String), Elsewhere { ours, named }, TooLarge { width, height }, Silent, Closed, Garbled { lost: usize } }
// core
stream::stream(app, &device, port, tls, Lane::{Question, Stream, Events, Now}) -> ByteStream    // direct, through a jump host, or into the lab; inside the core only (`features/sign-in.md`)
connect::api(app, &device, Purpose::{Read, Use, Change(&ChangeKey)}) -> Api
impl Api { async fn ask(&self, name: &str /* a request of the profile, or an operation of the standard */, values: &Values) -> Said; }
pub struct Said { word: Word /* one of the nine */, why: Option<String>, value: Value, at: i64, way: maker|standard, raw: Option<Bytes> /* stills only */ }
builder.change_key() -> ChangeKey                                              // once, in `init`: a second caller stops the start
logins::{recognise, place, state}; Place::{worked, refused, doubted, not_allowed, unclear, unsent}      // the ledger: a place in the count before the request leaves, and what became of it
media::{source, open_view, set, take, close}                                   // tickets, one source for many viewers
app.media().register("cameras", Box<dyn SourceMaker>)                          // the server and the shell know no cameras
#[async_trait] pub trait SourceMaker { async fn make(&self, app: &App, what: &Value /* {device_id, channel, stream} */) -> AppResult<Source>; }
pub struct Source { key: String /* two viewers of one key share it */, units: BoxStream<Unit>, manners: {idle_s, ring_bytes} }
// what the lab answers for connections into it; both with a body here that says "not in this build"
trait SimConnector { open(..); async fn stream(&self, app, lab_id, to: IpAddr, port, tls) -> AppResult<ByteStream>;
    async fn ask(&self, app, lab_id, to: Everybody|IpAddr, udp_port, bytes, for_s) -> AppResult<Vec<(IpAddr, Vec<u8>)>>; }
```

* **One door for every byte.** `stream::stream` goes direct, through the
  device's jump host, or to `SimConnector::stream` for a device with `lab` set;
  it remembers a certificate the first time and says when it changed. HTTP,
  ONVIF, RTSP and a maker's search answer over TCP all use it. A search or a
  first look with a `lab_id` asks `SimConnector::ask` instead of opening a
  socket. No client here follows the proxy settings of the computer
  (`no_proxy`).
* **Four lanes to one device**, so that a slow answer holds up no picture, and
  nothing holds up a *stop*:

  | Lane | For | At once |
  |---|---|---|
  | `Question` | every reading and every setting | as many as `api.pace.at_once` says, one where it says nothing; 100 ms between two; closed after 5 s without use |
  | `Stream` | live, film, a copy, speaking | `limits.streams`, one of them always left for its recorder; film begins at `limits.films` and learns more ("Looking back") |
  | `Events` | its event stream | one; it counts as one of `limits.users` |
  | `Now` | *stop* of a movement, *off* of a lamp | never waits for the others |

* **What may go out.** `connect::api` renders through the profile, asks the
  ledger, signs in by digest, reads one answer by its length and closes the
  connection where the make needs that. A request is refused unless the
  profile's policy allows it for this purpose, tested on the finished request.
  **The standard goes through the same door**: all its questions are the same
  `POST` to the same address, so there the class of the operation decides, where
  the question is made. `stream::stream` with the lane `Stream` serves video
  only: its verbs are a closed list (`OPTIONS, DESCRIBE, SETUP, PLAY, PAUSE,
  GET_PARAMETER, TEARDOWN`), its addresses those of the profile's `streams` or
  of `Camera.streams`. `Purpose::Change` needs the key that the core hands out
  once, to the change engine, when the program starts; port power over SNMP
  (`Session::set`) needs the same key. The log holds the *name* of a request
  ("dahua_camera/network"), never its line.
* **No request is repeated by itself.** The one exception is a digest answered
  with a fresh nonce, which is no refusal. That it was the nonce is only what the
  device says, so the second question takes a place of its own in the count, and
  where one try is left no nonce is used a second time.
* **Who is asked before anything is signed.** At a new address, or one that
  changed, nothing signs in by itself until a switch or a router shows this MAC
  there, and the realm of its challenge and its certificate are the remembered
  ones where there are any. Else a person is asked: "Something else may be at
  192.0.2.14 now."
* **How it is signed.** The scheme that worked is remembered for each device,
  HTTPS tried before HTTP; there is no falling back by itself, least of all
  after another certificate: one that was refused closes every way in to the
  device, those in clear as well. HTTP is asked when a person said so for this
  device. The first certificate of a device is shown with its
  fingerprint in the dialog or plan that signs in there first. Basic sign-in
  gives the password itself away: it needs a person's yes for this one device,
  with TLS or without.
* **What a device answers may hold our own secret** (an error page that repeats
  the request, an address with a login in its path or its query). Before
  anything it said is stored, logged or shown, the secrets of that request, as
  they are, percent-encoded and in base64, are replaced in it.

**The login ledger**: `LoginState {device_id, credential_id, list: device|onvif,
word: worked|refused|locked|refused_or_locked|not_tried, at, tries, tries_left?,
locked_until?, lock_from: device|assumed}`, and what a page needs beside it
(`features/sign-in.md`). Four rules:

1. **What a refusal is.** A 401 to a request signed with a nonce never used
   before, or the maker's own word for it: some answer 200 with the refusal
   inside. A 401 to a nonce used before is signed once anew. A 403 from a login
   that never worked here counts as a refusal. A 403, or "no
   permission", for a login that has worked here means *not allowed for this
   account*: that reading ends, nothing else.
2. **What it ends**: everything automatic that signs in from the same list of
   accounts, whatever the protocol. Where a make keeps a second list for the
   open standard (`onvif_accounts: own`), a refusal there ends the standard's
   way only. A refusal of another login than the everyday one is counted and
   leaves the everyday one alone.
3. **How many.** Every wrong try of ours counts, whatever the way, for as long
   as the device says it remembers (`login.lock.forgets_s`; 0 is for ever).
   Until its lock was read from this very device three tries are assumed,
   whatever a manual says, and the third is never sent; once it was read, never
   the last one before the lock. So a person may try once more by hand, and the
   page says what is known: "our 2nd try; the manual says it locks at 5; what
   other programs tried we cannot see". `logins.forget` lifts the stop, never
   the count; only where a count never ends, or the device said that it is
   locked, a person who unlocked it there can say so, and it begins anew. A
   device that says how many tries are left is believed. Where it does not say
   how long it remembers a try, that is half an hour, or the lock time of the
   manual where that is longer.
4. **Locked.** Where a make does not say so, the word is *Refused or locked: it
   does not say which*, and a login that has worked here before is tried once
   more when the lock time is over.

**Vault**: a login in use is shown with what uses it before it can be removed.
An entry that an unfinished change names, a device whose state is *Login
unknown*, or an open step of a recorder or of a stand-in cannot be removed at
all: the refusal names it. A password is put into a request when it is sent, not
when it is planned.

New in the lock file: nothing. `hyper`, `hyper-util`, `quick-xml`, `md-5`,
`sha2` and `rsa` are there already through others.

## A make is a file (contract)

A camera's profile is a profile like every other (`docs/profiles.md`), with
more blocks. The eleven files that ship (the open standard; Dahua, Uniview and
Hikvision, each camera and recorder; a bare stream address) stand whole in the
appendix and go into `crates/nocturne-drivers/profiles/` as they are: loading
them is S5's first test, and where its loader refuses a line, the line is
corrected here. **No line has met a device** in Nocturne's hands. Every request
says `from: doc` (the maker's published text), `std` (a standard) or `seen`
(described by an independent open project, published by no maker), and a single
field says it where it differs. Nothing in them comes from opening a maker's
program or firmware.

| Block | Says |
|---|---|
| `kind` | `camera`, `recorder`, `encoder`, `intercom` |
| `detect.identity` | `{builder: <id of the packs> \| speaks: onvif\|rtsp, kind: […]}`: the file is chosen when builder and kind are at least *likely*, and the kind is one and not a set. A file that names a builder stands before one that names what is spoken |
| `new`, `forgot`, `page` | factory address; whether a first login exists, who may set the first password, the rule for passwords; the maker's way after a forgotten one, step by step; the path of its own page, and what the page needs where that is known |
| `says` | the maker's own words for ours ("sub stream", "I-frame interval"), for the search box, the filter and the hints; so no maker's name stands in Rust |
| `values` | every value that may stand in a request: a pattern and an example. What does not fit is refused before it is sent |
| `policy` | patterns over the finished request, anchored at both ends: `read_only`, and `use`, which may also name the codes allowed in one field of the body. Default deny, as for a command line |
| `api` | schemes, ports, sign-in, lock, pace, how channels are counted, the dialect (what *done*, *refused*, *absent* look like), what is secret, how settings are stored, and every request by name with its class and origin |
| `reads` | the readings by topic, and only what is **not** a setting |
| `settings` | for each property a list of ways |
| `operations` | restart, passwords, firmware …: ways, what they keep, how long they take, the way back |
| `streams`, `use`, `events`, `recordings`, `channels`, `limits` | addresses; steering, lamp, talk; what it reports; how film is found, and where a recorder can search by itself (`search`; none of the files has one yet); what a recorder says of its cameras; how much at once |
| `proven` | the recordings of real devices that prove lines of this file. Empty today |

**Inheritance.** `maturity`, `proven`, `detect` and `description` are not
inherited. A child is merged over its parent as today: maps key by key, lists
and single values replaced. For files with a `kind`, and only for them, four
things differ. In `settings.*`, `streams.*`, `use.*`, `operations.*.ways`,
`events` and `recordings` the child's ways stand **before** the parent's, and
`only: true` in one of them, or beside `ways`, drops the parent's. The patterns
of `policy` are added to the parent's. `login.lock` replaces the parent's whole.
A test loads every profile there was before and finds the same value.

**The maker's interface first, the standard behind it**, with one exception.
Where a make keeps a second list of accounts for the standard (`onvif_accounts:
own`) every `onvif:` way counts as *not there* until somebody has chosen a login
for it on this device: "not asked: ONVIF has accounts of its own here". So
nothing of the standard is signed with the wrong account, and no refusal is
earned. What such a make can do by itself stands in its own file.

### Every key

A key that is not here does not load. `<path>` is a path in the device's answer
(`Network.eth0.IPAddress`, `list[*]`, `"{*}"` for the number of the row). `[*]`
behind a name that is no list means that name followed by a number
(`NETCAMERA_INFO_[*]`: `NETCAMERA_INFO_0`, `NETCAMERA_INFO_1`).

```yaml
# at the top: id, name, vendor, kind, extends, maturity, proven: [text], description
detect:  {identity: {builder: <maker of the packs> | speaks: onvif|rtsp, kind: [kind]}}
new:     {address: ip, dhcp: bool, first_login: none|printed, password: {min: n, max: n, kinds: n, of: [letters|digits|signs], never: <signs>},
          first_password: {way: page|request, watch: {finder: <id>, field: <word>, becomes: <value>}, by_itself: text}}
forgot:  [text]                                   # `{clock}` may stand in it
page:    {path: text, needs: text}
says:    {<property|property.field|use|operation>: [text]}
values:  {<name>: {is: <pattern>, like: <example>, number: true}}
policy:  {read_only: [<pattern>], use: [<pattern> | {line: <pattern>, field: <path in the body>, is: [value]}]}
api:
  schemes: [https, http]                          # tried in this order the first time, then remembered
  ports:   {http: n, https: n, rtsp: n, maker: n}
  login:   {ways: [digest, token], basic: ask, onvif_accounts: same|own, refused: [status], refused_in_answer: {<path>: [value]},
            not_allowed: [status], not_allowed_in_answer: {<path>: [value]},      # refused, for a login that never worked here; else "not for this account"
            lock: {tries: n, minutes: n, locks: [account|address], ask: login.lock, assumed: true},
            tells_tries_left: {request: <name>, tries: <path>, unlock_s: <path>, locked: {at: <path>, as: {"true": value, "false": value}}}}
  pace:    {at_once: n, gap_ms: n, answer_s: n, answer_kib: n}
  channel: {asks_from: 0|1, tells_from: 0|1}
  dialect: {answers: keys|json|xml, strip: text, inside: <path>, done: <pattern>|{<path>: value|[value]}, refused: <pattern>,
            absent: {status: [n], codes: {<path>: [value]}, empty: true, broken: true}, restart_needed: {<path>: value}, plain: <signs left as they are>,
            empty_body_needs_length: true, encrypt: {key: <request>, scheme: rsa_pkcs1, encoding: base64, send_key_as: <field>}}
  secrets: [<pattern over the names of fields>]
  store:   {read: <request>, write: <request>, whole: bool}
  read_only_docs: [<name>]
  requests: {<name>: {get|post|put|delete: <line>, json: value | xml: text | file: <name of the part>|body, class: read|use|change|disruptive|dangerous,
            login: none, answer: jpeg|file, done: {<path>: value}, hide: [<placeholder>], may_hold_secrets: true, from: doc|std|seen}}
reads:      {<topic>: [<read>]}
settings:   {<property>: [<way>]}
operations: {<operation>: {ways: [<way>], only: true, by_hand: text, keeps: [address|accounts], way_back: <operation>|old_password|old_position|settings_copy|none_needed|none,
             evidence: text, back_within_s: n, takes_min: n, assumed: true, becomes: new, then_try: [web|rtsp|onvif],
             watch: {request: <name>, pick: <pick>, state: <path>, percent: <path>, good: [value], has_it: [value], ask_again: [value], bad: [value], says: {<value>: text}}}}
streams:    {main|light|third|still|together: [{rtsp: <path>} | {ask: <request>, with: {…}, at: <path>} | {onvif: <operation>, with: {…}} | {request: <name>, needs: <property>}],
             playback: [{rtsp: <path> | onvif: GetReplayUri, clock: utc|device_local, format: epoch|<strftime>, speed: reopen|scale}]}
use:        {<use>: [{request: <name> | onvif: <operation> | rtsp_back: true, code: value, codes: {<word>: value}, with: {…}, args: [<argument>|n], range: [n, n], grid: n,
             stops_itself: bool, always_send_both: true, start: {…}, stop: {…}, state: {request: <name>, at: <path>}, can: {request: <name>, at: <path>},
             ask_each_time: true, rows: <path>, map: {…}, codec: pcma|pcmu, rate: n, only: true, from: seen}]}
events:     [{request: <name>, read: multipart_lines|multipart_xml, beat_s: n, beat: {<their kind>: <state>}, map: {what, state, channel, at}, names: {<theirs>: <ours>}} | {onvif: PullPoint, names: {<their topic>: <our word>}}]
recordings: [{find: <request> | open, start, next, close: <request>, token: <path>, rows: <path>, map: {from, to, kinds, path, bytes}, clock: utc|device_local, sorted: bool,
             read_until: found_none|first_row_again|{at: <path>, not: value}, days: [{request: <name>, at: <path>, as: {none, event, some}}], fetch: <request>, fetch_span: <request>, container: dav|mp4} | {onvif: FindRecordings, clock: utc}
             | {search: [{by: words|plate|colour|text, request: <name>, with: {…}, rows: <path>, map: {channel, at, what}, clock: utc|device_local}]}]     # what was asked for is the argument named like `by`
channels:   {steps: [<read>], states: {here|gone|trying|nothing|asleep: [value]}, reasons: {<ours>: [value]}, power: {good|too_little|overloaded|needs_none: [value]},
             says_state: bool, own_network: {addresses: <network>, says_port: bool}}
             # reasons, ours: fine, trying, wrong_login, refused_unknown, unreachable, new_camera, no_stream, no_power, too_much, weak_password, address_twice
limits:     {streams: n, films: n, users: n, assumed: true}
```

```yaml
<read>:  {request: <name> | onvif: <operation> | open, next, close: <request>, with: {<placeholder>: value}, token: <path>, login: none, set: {<our field>: value}, rows: <path>|[<path>],
          map: {<our field>: <path> | {at: <path>|[<path>, <path>], form: <form>, as: {<ours>: <theirs>|[<theirs>]}, scale: n, upto: text, after: text, nothing_when: [value], from: seen}}, clock: utc|device_local, merge_on: <our field>, optional: true}
<way>:   {doc: <document>, base: <path>, keys: {<our field>: <field>}, with: {<their field>: value}, pick: <pick>, <what it does>}
   or    {request: <name>, read: <request>, keys: {…}, <what it does>}    or {onvif: <operation>, with: {…}, <what it does>}    or {steps: [<way>], only: true}
   or    {open: <request>, task: <path>, request: <name>}                                                          # firmware: ask for a number, then send the file
<what it does>: together: all|[<our field>], limits: video_limits, then: {cuts_off: true|rtsp, needs_restart: true, may_restart: true, breaks_streams: true, answer_may_be_lost: true},
          check: {within_s: n}, clashes: text, when: {onvif_accounts: same|own, joins: [<maker>]}, only: true, from: seen
<field>: <path> | {at: <path> | [<path>] | {<word>: <path>}, as: {<ours>: <theirs>|[<theirs>]}, by: <our field>, which: {at: <path>, as: {<word>: <theirs>}},
          scale: n | [lowest, highest], grid: n, form: <form>, line_break: <sign>, only: address, min: n, max: n, from: seen}
<pick>:  {list: <path>, inside: <path>, where: {<path>: value}, where_any: {<path>: value}, nth: n | "{slot}"}      # which entry of a list; "{channel}" may be a value in `where`: the number the device itself gives that camera
form week_lines:   beside it line: "{kinds} {from}-{to}", days: {mon: 1, …}, kinds: {always: 1, …}                  # one text a piece, a list a day
form week_objects: beside it day: <path>, days: {…}, slots: <path>, count: <path>, from: <path>, to: <path>, kinds: {at: <path>, always: 0, …}      # count: how many of the slots are used
```

* **A request** goes out as written, with its placeholders filled (next
  section). It is one line without a name twice in its query: a device that gets
  two values for one name chooses for us. 8 KiB at most.
* **The class of a request** (`read, use, change, disruptive, dangerous`) says
  through which door it may go; the policy says it a second time about the
  finished line. Where a picture comes by `GET` like every reading it may match
  both lists: the class decides, and a `use` never goes through the door for
  reading.
* **`reads`** has ten topics (`facts, clock, network, video_limits, lens,
  storage, accounts, sessions, recording, log`) and, for recorders, `channels`.
  A topic also reads back the settings of its area: `facts` name.device; `clock`
  time.*, upkeep.*; `network` network.*, login.lock; `lens` text.*,
  name.channel, picture.*, motion.*, covered; `video_limits` video.*,
  still.allowed; `recording` record.*. One table is asked once however many
  properties live in it; the union of all is the *settings copy*. The fields of
  each topic are a closed list ("The common words"). Only here may a field cut
  text (`upto`, `after`), because it need not be written back. `open`, `next`,
  `close` are a series: read until it gives nothing, 1,000 rows at most, always
  closed. `log` is asked when somebody looks, for the last 24 hours or the span
  they chose, never by the clock.
* **A way** names where a property lives: `doc` (one of the maker's settings
  documents, read and written by `api.store`), a `request` with the `read` that
  reads it back, or an operation of the standard, whose reading the engine
  knows. `steps` are done in order; two in a row on the same `doc` are one read
  and one write. The next way is tried only when the device says it **does not
  have** the first; never after a refusal, an error or silence. The way that
  answered is remembered for this device and firmware, and a plan names the way
  it will take, so that what was approved is what is sent.
* **What *does not have* looks like** is `dialect.absent`: a status, a code, and
  **for a `read` only** an empty body (`empty`) or a broken one (`broken`: no
  JSON or XML, from an address this firmware does not serve). A write whose
  answer is empty, broken or missing is *unknown*: it is judged by reading, and
  never sent a second time, by this way or another.
* **Nothing is *empty* unless this device said so.** A page for people with
  status 200 (a login page, a proxy, another device at the old address), an
  answer in XML from a make of JSON or the other way round, and an answer that
  has neither the data (`inside`) nor the place where this make says that it is
  `done`, are *broken*: "this recorder has no cameras" would be a lie. Only a
  make of lines (`keys`) may answer in JSON or XML as well.
* **What a good answer looks like** is `dialect.done`, or the request's own.
  Where it is a text (`OK`), that text is a good answer to a read too: opening
  and closing a search is answered with it. An error inside an answer with
  status 200 is an error also where a picture or a film was asked for, and
  whatever else comes instead of one is *broken*, never done. Without
  any `done` the status alone decides, and the guide says so.
* **A login that was refused is not offered again**, whatever is still to be
  asked. Only what a person does with the camera right now (`use`) tries it once
  more, and then no more either. The engine counts the refusals in
  `web::Refusals`, which whoever implements `web::Device` has to hand out. It is
  kept **beside the login**, for that device and that login, over every visit
  and every restart of the program: out of the ledger and back into it. One that
  is made anew for each visit lets a poller offer a wrong password every minute,
  until the camera locks. Only another login, a new password typed for this one,
  or a person (`logins.forget`) empties it, never an answer of the device. Two
  visits at once both look before either has its answer: whoever lets questions
  wait for each other looks again when the turn of one comes. *Not allowed* is
  not counted there; for a login that never worked here the ledger does it
  (rule 1 of the ledger).
* **What a list adds to another** (`merge_on`) is asked only where that other
  one gave a row, and a reading with nothing in it is *empty* only where nothing
  that was asked for it failed (`optional` ones aside).
* **A field can always be read backwards.** `as` is a table one to one; `at`
  with several paths fills them all from one row; `at` with words chooses the
  path, `by` another of our fields or by `which` of theirs. `scale: 60`: theirs
  is ours times 60; `scale: [0, 255]`: our 0 to 100 laid upon theirs; `grid`:
  our 0 to 1 laid upon 0 to that number. `form` is one of: `mask, device_local,
  iso, epoch, gmt_text, bit, mac, rows_18x22, packbits_22x18, hex_18x22,
  week_lines, week_objects, posix_zone, posix_summer`. The last two change one
  half of one text and keep the other: there the field is called `all`. In
  readings there are three more: `list` (one text cut at its commas), `sizes`
  (`1920x1080` from "1920 x 1080", from a name in `as`, or from two paths whose
  widths and heights belong together by their place) and `range` (lowest and
  highest, from "448,2560" or from two paths). Never an expression. A
  combination that is in no row, and a place off the `grid`, is shown as the
  maker says it, and cannot be chosen. `as` on a list read with `[*]` translates each entry; in a setting
  that is refused, because there the entries are written as they are.
* **What a way does stands beside it**: `then`. The risk, the order in a plan
  and the waiting time come from here. **`needs_restart`** means *written, works
  after a restart*: the restart is a step of the same plan, said beforehand, and
  the proof comes after it. `together` is sent in one request. `limits` names
  the reading that holds what this device allows: a size it does not offer
  cannot be chosen.
* **Writing** reads the document first, changes the fields, sends either only
  those or the whole (`api.store.whole`), and **never sends a field that was
  not in the answer just read**. That binds our own fields. What stands in `with`
  is the file's own and is sent even where the device did not answer that field;
  an entry of a list that is sent back alone carries its other fields as they
  were read, beside those of `with`. When a way of several requests, of a
  setting or an operation, breaks off after the first was sent, the step says
  that a part of it is written, whatever ended it (a refused login, an answer
  that was lost): it is never "the device does not have it", and no other way is
  tried.
* **A `move` sends 0** for an axis nobody pushed. A `stop` is told no values:
  where its request carries some, the file says them in `with`.

### What the program fills in

| Placeholder | Is | From |
|---|---|---|
| `{channel}` · `{index}` | the lens, counted from `asks_from` · from 0 | the target |
| `{set}` · `{slot}` | 0 day, 1 night, 2 normal · which of several texts or masks, from 0 | the setting |
| `{doc}` | which document | `doc` of the way, or `with`; a list there is one request each |
| `{pairs}` | `name=value` for each field that changes, joined with `&`, made from the way's `keys` and `with` and from nothing else | the plan |
| `{thing}` | the whole document as just read, with the fields changed | the step itself; it lives in memory between its read and its write, and stands in no plan, copy or log |
| `{from}`, `{to}` in `streams.playback`; `{<value>:from}`, `{<value>:to}` | the span asked for, in the `clock` and `format` beside the address, or in the form of that value: `time` is the device's own clock, `epoch` and `utc` are UTC | the caller |
| `{num:offset}` | where the next page begins, 0 at first | the rows so far |
| `{token}`, `{task}` | what the first request of a series answered, at the path beside it (`token: result`) | that answer |
| `{path}` | the name of a disk or a film | a row just read, never typed |
| `{uuid}` | a new number for every search | the program |
| `{secret:<name>}` | `new`, `old`, `manager`, `camera` | the vault, at the moment of sending |
| `{user}`, `{user:manager}`, `{group}`, `{level}` | the account in question · the one that signs in | the plan |
| `{host}`, `{port:http}`, `{port:rtsp}`, `{port:maker}` | address and ports of the camera that is joined | the inventory and `Camera.ports`, else the ports in its own file |
| `{code}` | what `code` or `codes` beside the use says for the word asked for | the file |
| `{num:1}` … `{num:4}` | the places of `args`, in their order | the caller of the use |
| `{<value>:<argument>}`, `{<value>}` | any other: the argument of that name, which must fit the pattern of the value (`{place:x1}`, `{sub:stream}`: 0 the full picture, 1 the light one, 2 the third) | the plan, the caller of the use, or `with`, `start`, `stop` beside it |
| `{typed:main}`, `{typed:light}` | an address a person typed | `Camera.streams` |
| `{clock}` | in `forgot` only: what the device's clock says | `reads.clock` |

* **How a value is written.** It must fit its pattern; then every sign but the
  unreserved ones (letters, digits, `-._~`) is percent-encoded in a line, except
  those of `dialect.plain` and a `/` in `{doc}` and `{path}`, where `..` is
  refused; in a body it is escaped for JSON or XML. A name, a password or a
  typed text that holds `&`, `=`, `+`, `%`, `#`, a quotation mark, a line break
  or a blank at its end arrives as it was typed, or is not sent. The finished
  request is looked at once more before it goes out: one with a name twice, with
  `.` or `..` among its folders in any spelling, or of class `read` or `use` and
  an order by rule 12, is not sent, whatever filled it in.
* **A pattern** is one for the crate `regex`: anchored at both ends, without
  looking ahead or behind.
* **`{channel}`** is a whole number from `asks_from` to 1024: a make's −1 for
  "all" cannot be sent.
* **Numbers.** A value stands in JSON as a number only where `values` says
  `number: true` (refused when the pattern admits anything but digits, a sign
  and a point), and for the program's own `{channel} {index} {set} {slot}`.
  User names, passwords, hosts and typed texts are always texts, also
  `12345678`.
* **A part nobody gives is 0** in `args`; anywhere else a placeholder without a
  value stops the request.
* **Passwords Nocturne makes** use unreserved signs only.

### The common words (closed lists, types in `drivers/src/camera.rs`)

`[c]` for each lens. Numbers are 0 to 100, places on the picture 0 to 1 from
the upper left, zones minutes from UTC, bit rates kbit/s, in every make.

```
name.device text · name.channel[c] text · text.name[c] enabled left top · text.clock[c] enabled left top week_day · text.own[c] enabled text left top
network.ipv4 dhcp address prefix gateway dns1 dns2 · network.behind[c] dhcp address prefix gateway · network.ports http https rtsp
network.{https ssh telnet upnp cloud phone_app lldp search safe_login} enabled · network.onvif enabled login · network.snmp enabled version
network.allow enabled kind only never · login.lock enabled tries minutes forgets_s
time.source kind server port every_min · time.zone offset_min · time.now now
time.summer enabled shift_min from_month from_week from_day from_hour to_month to_week to_day to_hour
video.{main light third}[c] enabled codec width height fps kbps rate quality key_every sound · video.smart[c] main light · video.hz hz · still.allowed[c] enabled
picture.look[c] brightness contrast saturation hue gamma · picture.sharp[c] sharpness noise · picture.white[c] mode red blue
picture.exposure[c] mode shortest_ms longest_ms gain_max · picture.backlight[c] mode level · picture.hz[c] hz · picture.daynight[c] mode delay_s
picture.lamps[c] enabled kind mode level · picture.set[c] mode set · picture.hours[c] week · picture.turn[c] turn · picture.masks[c] enabled left top right bottom
motion[c] enabled sensitivity area · motion.week[c] enabled week · motion.smart[c] enabled people vehicles sensitivity · covered[c] enabled sensitivity
record.week[c] week enabled before_s after_s · record.mode[c] mode · record.fill_in[c] enabled send_later · record.keep overwrite days
upkeep.weekly_restart day hour minute
```

`picture.daynight.mode` is one of `auto, colour, bw, by_input`; by the clock is
`picture.set.mode: by_clock` with the hours in `picture.hours`, where the make
switches whole sets of settings. A `week` is a list of pieces for each day:
`{day, from, to, kinds: [always|motion|alarm|motion_and_alarm|motion_or_alarm]}`.
IPv6, the speed of the network port, the gain and the codec of the sound have no
word here: they are changed on the device's own page, or as one raw setting ("A
typed change").

**Readings**, one row or several, with only these fields:

```
facts         hostname model serial os_version · maker mac hardware built type_number (kept in `extra`)
clock         now                                     network      mbps up
video_limits  stream codecs sizes kbps fps_max        lens         motor_focus masks focus zoom
storage       name state total_mb used_mb free_mb maker failed     # state: good, bad, unformatted, asleep, starting
accounts      name group                              sessions     name from with since
recording     index recording                         log          at what who text
channels      index name address serial mac model firmware maker by enabled own_port power state why
recordings    from to kinds path bytes
```

**Operations** and what each is told, in `Operate {operation, args}`:

| Operation | Arguments |
|---|---|
| `restart`, `defaults`, `factory` | – |
| `picture_normal` | `{channel}` |
| `format` · `film_lock` | `{path}` of a disk just read · `{channel, path, locked: bool}` of a film just read; its way back is the same with the other word |
| `firmware` · `camera_firmware` | `{sha256}` from the shelf · `{channel, sha256}`: a camera only its recorder can reach |
| `password`, `onvif_password` | `{user, credential_id}`: the vault's entry that holds the new one |
| `account_add` · `account_remove` | `{user, group \| level, credential_id}` · `{user}` |
| `preset_save`, `preset_remove` | `{channel, number}` |
| `channel_add` | `{channel, camera: device_id, credential_id}`; host, ports and the make come from that camera |
| `channel_remove` | `{channel, expect: {address, serial?}}`: read back under this very number just before |
| `channel_password` | `{channel, credential_id}` |

This is the `operations:` block of `spec-completion.md`, whose type has either
`commands` (a command line) or `ways` (an `api`), written once and owned by the
change engine (`changes`). For a device with an `api` its intents `Restart` and
`Login` are carried out by the ways here; `Operate` is for what has no intent of
its own.

**Uses**: `move, stop, goto, presets, centre, focus, focus_auto, iris, patrol,
lamp, heater, siren, wiper, relay, talk, key_picture`. **Streams**: `main,
light, third, still, playback`, and `together`: a recorder's combined picture of
all its cameras, asked without a channel (none of the files has one yet).
**Events**: `motion, person, vehicle, line,
zone, covered, turned, no_signal, input, sound, no_disk, disk_failed, disk_full,
login_refused, link_lost, address_twice`; a maker's word that is on no list is
kept and shown in quotes. A relay that switched has no word here: the engine
tells it apart (`Event::relay`), because the standard has no other way to say how
a relay stands.

Properties known by name and without a way yet in any file: `network.https,
.snmp, .telnet, .lldp` and, but for the standard, `picture.exposure`. They
become usable the day somebody records what the device answers.

### Operations of the standard

The class is enforced where the question is made. A write names the operation
that reads it back; `Media 2` twins are used where the device has them, and a
write that went unanswered is never sent by the other twin.

| Class | Operations |
|---|---|
| read | `GetServices, GetDeviceInformation, GetSystemDateAndTime, GetHostname, GetNetworkInterfaces, GetNetworkDefaultGateway, GetNetworkProtocols, GetDNS, GetNTP, GetDiscoveryMode, GetIPAddressFilter, GetUsers, GetProfiles, GetVideoSources, GetVideoSourceConfigurations, GetVideoEncoderConfigurations, GetVideoEncoderConfigurationOptions, GetOSDs, GetMasks, GetImagingSettings, GetPresets, GetStreamUri, GetSnapshotUri, GetReplayUri, PullPoint` (`CreatePullPointSubscription, PullMessages, Renew, Unsubscribe`), `FindRecordings` (`GetRecordingSearchResults, EndSearch`) |
| use | `ContinuousMove, Stop, GotoPreset, Move, SetRelayOutputState, SetSynchronizationPoint` |
| change | `SetHostname, SetOSD, SetDNS, SetNetworkDefaultGateway, SetNetworkInterfaces, SetNetworkProtocols, SetIPAddressFilter, SetDiscoveryMode, SetNTP, SetSystemDateAndTime, SetVideoEncoderConfiguration, SetImagingSettings, SetVideoSourceConfiguration, SetMask, SetUser, CreateUsers, DeleteUsers, SetPreset, RemovePreset` |
| disruptive · dangerous | `SystemReboot` · `SetSystemFactoryDefault, StartFirmwareUpgrade` |

These a file may name. **The engine asks a few more by itself**, and a file that
names one does not load. To read: `GetCapabilities` (a device that has no
`GetServices`), `GetServiceCapabilities`, `GetOptions` of the picture,
`GetOSDOptions`, `GetMaskOptions`, `GetVideoSourceConfigurationOptions` (what
this device allows), `GetNodes`, `GetConfigurationOptions` of the dome,
`GetStatus` (what the dome can, where it stands), `GetMoveOptions` and
`GetStatus` of the picture (the same of the focus), `GetRelayOutputs`,
`GetDigitalInputs` (the tokens that `SetRelayOutputState` wants, and that events
name), `GetEndpointReference`, `GetScopes` (which device this is),
`GetEventProperties`, `GetRules`, `GetAnalyticsModules` (which events it can
send), `GetRecordingSummary`, `FindEvents`, `GetEventSearchResults` (where a
recording has gaps), and `GetServiceCapabilities` of the replay. The open search
ends by `EndSearch`, and `SetSynchronizationPoint` at a pull point makes the
device say once more how things stand. None of these changes a setting. To use:
`AbsoluteMove` (a dome goes back to where it watched) and `Stop` of the focus,
which the standard gives no end of its own, so that no *move* is handed out
without its *stop*. To change, and of that class: `CreateOSD`, `DeleteOSD`,
`CreateMask`, `DeleteMask`, because `enabled` of a text or a mask means here
that the entry is there. So a plan may name four operations that no file names,
and is approved with them.

| Property | Written by · read by | Our field: theirs |
|---|---|---|
| `name.device` | `SetHostname` · `GetHostname` | `text`: `Name` |
| `name.channel`, `text.name`, `text.clock`, `text.own` | `SetOSD`, and `CreateOSD`, `DeleteOSD` for `enabled` · `GetOSDs` | `text`: `TextString.PlainText`; `enabled`: the entry is there; `left`, `top`: `Position.Pos` (x, y from −1 to 1, y upwards); the clock is the entry of type `DateAndTime` |
| `network.ipv4` | `SetNetworkInterfaces`, `SetNetworkDefaultGateway`, `SetDNS` · `GetNetworkInterfaces`, `GetNetworkDefaultGateway`, `GetDNS` | `dhcp`: `IPv4.Config.DHCP`; `address`, `prefix`: `IPv4.Config.Manual[0].{Address, PrefixLength}`; `gateway`: `IPv4Address[0]`; `dns1`, `dns2`: `DNSManual[0..1]`. Name servers that came by DHCP are `null` with their addresses in a note, and both `null` with `dhcp` on is `FromDHCP`; a third one goes back as it was. To go back to DHCP send `dhcp: true` alone |
| `network.ports` | `SetNetworkProtocols` · `GetNetworkProtocols` | `http`, `https`, `rtsp`: `Port[0]` of the entry of that name |
| `network.allow` | `SetIPAddressFilter` · `GetIPAddressFilter` | `kind`: `Type` (`Allow` only, `Deny` never); the list: `IPv4Address[]`; `enabled`: the list has entries. The standard has no switch: *off* is written as `Deny` with an empty list, which holds nobody back, while `Allow` with an empty one could hold back everybody. `kind` is `null` while it is off; *on* needs a kind, and *off* takes neither a kind nor a list |
| `network.search` | `SetDiscoveryMode` · `GetDiscoveryMode` | `enabled`: `Discoverable` |
| `time.source` | `SetNTP`, `SetSystemDateAndTime` · `GetNTP`, `GetSystemDateAndTime` | `server`: `NTPManual[0].{IPv4Address\|DNSname}`; `kind`: `DateTimeType` (`NTP`, `Manual`). `server: null` while it follows a server is the one the DHCP server names (`FromDHCP`) |
| `time.zone`, `time.summer`, `time.now` | `SetSystemDateAndTime` · `GetSystemDateAndTime` | `TimeZone.TZ` (POSIX text: `posix_zone`, `posix_summer`), `DaylightSavings`, `UTCDateTime`. Summer time that is on without a rule in the zone is told as `enabled` with `null` for each part of the rule, and goes back the same way. `time.now` takes the one word `now`, filled in when it is sent: a time typed into a plan is over when somebody approves it |
| `video.main`, `video.light` | `SetVideoEncoderConfiguration` · `GetVideoEncoderConfigurations` | `codec`: `Encoding`; `width`, `height`: `Resolution`; `fps`: `RateControl.FrameRateLimit`; `kbps`: `RateControl.BitrateLimit`; `rate`: `RateControl.ConstantBitRate`, where it is told; `quality`: `Quality`; `key_every`: `GovLength`. With another codec, what is kept has to fit its limits too |
| `picture.look`, `.sharp`, `.backlight`, `.exposure`, `.daynight` | `SetImagingSettings` · `GetImagingSettings` | `Brightness`, `Contrast`, `ColorSaturation`, `Sharpness`, `BacklightCompensation` and `WideDynamicRange`, `Exposure`, `IrCutFilter` (`AUTO` auto, `ON` colour, `OFF` bw), all laid upon the range of `GetOptions` |
| `picture.turn` · `picture.masks` | `SetVideoSourceConfiguration` · `GetVideoSourceConfigurations`; `SetMask`, `CreateMask`, `DeleteMask` · `GetMasks` | `Extension.Rotate` (a picture that turns itself, `AUTO`, is told as a sentence and not changed: it could not be put back); the corners of `Polygon`, a rectangle only |
| accounts · presets | `SetUser, CreateUsers, DeleteUsers` · `GetUsers`; `SetPreset, RemovePreset` · `GetPresets` | `Username`, `UserLevel`; `PresetToken`, `Name` |

**Whole objects go back whole**, with every part of the maker's that we do not
know. The one exception is `SetNetworkInterfaces`, where the standard says that a
part left out stays as it is: only IPv4 is sent, so that an old value of IPv6 or
of the port's speed is not set again.

The test `the_standards_requests_are_one_list_in_both_engines` compares this
table with the one in `nocturne-onvif` and the one the loader checks against.

**What was read can be written back.** Each value the sheet tells, a `null`
included, is accepted as a wish while it is so. An *Undo* therefore works, with
four exceptions that a plan has to name: the address a DHCP server gave (above); a
name on the network, a port or an address that was none before, because the
standard has no request for taking one away; and a number the device had without
offering it itself. **Nothing is filled in for the device**: a clock that does
not say where it has its time from, or whether it is summer time, is not
written, because every request has to say both. A text in a code nobody can read (it
holds U+FFFD) is not written over, and neither is the object it stands in.

**An address by the standard** is three writes whose order decides whether the
camera can still be reached. The order is a rule of the engine, with a test for
both cases: name servers first; the gateway before the address when it lies in
the old network too, and is then **read back before the address is sent**; else
the gateway last, from the new address. Where neither can work from here (the
new address and the gateway are both out of reach of this computer) the plan is
refused: "only from a computer in that network". A camera that leaves DHCP is
sent its gateway although it is the same, because the one it names may have come
from there. A gateway that carries our own questions is not taken away. And **a
new port of HTTP or HTTPS never stands in one plan with a new address or
gateway**: after either the device is somewhere else, and the next step would go
to nobody. The list of who may talk to it goes out before a new port.

**A refusal is no answer about the password alone.** A login that had worked and
is refused for something new is asked once more for something it was let in for:
only if that is refused too is it a refused login. Else this account may not do
this one thing, for this one lens, and is not asked for it again. A device that
refuses a login by token while its clock was unknown or moved is told apart as
well; a moved clock excuses one refusal and not a second in a row. **The list of
services may want the login too**, or not come at all: then it is asked for again
before the next question, and until it has come no door says that the camera has
no such service.

### What the loader refuses

A file with one of these does not load, the one before stays, and the message
names file and place (`dahua_camera.yaml: settings.time.zone[0].keys.all`; a
line only for a mistake of YAML itself, because a merged file has no lines):

1. A key that is not under "Every key", or one that some YAML readers turn into
   true or false (`on`, `off`, `yes`, `no`, `y`, `n`).
2. A request named and written nowhere, or written and named nowhere; an
   operation or a use the engine does not have, or one of the wrong class for
   its place; a `done` with nothing in it; a `move` that goes on until it is
   told to stop (`stops_itself: false`), and no `stop` of its own or under
   `use` that tells it the same way (the maker's or the standard's): the dome
   would turn for ever.
3. A `read` or a `use` whose finished line, and for a use whose code, the policy
   does not know as one; a `change`, `disruptive` or `dangerous` the policy
   would let through as either. Two makes write with `GET`: the HTTP verb proves
   nothing.
4. A placeholder without a pattern or without a source; an example that does not
   fit its pattern; `number: true` over a pattern that admits a letter.
5. A property without a way to read it back; text cut in a setting; an
   operation that says nothing about its way back.
6. A table that makes one of theirs out of two of ours, or a row that does not
   fill every field it stands for; several places without `by` or `which`.
7. A setting on something **known by name only** (`api.read_only_docs`). Such
   documents may be recorded, never written: also where a request that changes
   something names one in its line or its body, and where single fields go back
   (`store.whole: false`) and a `base`, a key or a `with` begins with one.
8. A secret in a request that is not on its `hide` list; answers that may hold
   secrets without patterns that take them out; a login in an address; a `page`
   that is not on the device itself.
9. The standard's calls for accounts without a `when` on `onvif_accounts`:
   where a make keeps a second list for ONVIF they would change the wrong
   password and report success.
10. `limits` that is not read; a maker or a finder the packs do not have.
11. `proven` without the recording it names, or in a file a person wrote.
12. A policy that is not anchored at both ends; a `read` sent with `PUT` or
    `DELETE`, a `use` sent with `DELETE`; a `read` or a `use` whose line or
    whose `action` is, or begins with, one of `set, reboot, reset, delete, add,
    modify, restore, format, upload, shutdown, remove, erase, clear` (followed
    by a capital letter or its end), or is `getCameraAll`, which answers every
    camera's password in clear and is refused in every class, wherever it
    stands in the line or in the body: this list is the
    program's own and no file lifts it. An order is looked for in the path,
    behind `action, code, method, cmd, command, op, operation, function`, in a
    JSON body and among the names of the elements of an XML one. `empty` or
    `broken` meant for anything but a read; a line with two slashes at its
    beginning, one name twice, a blank, a control sign, `@`, `#` or a backslash;
    `;` in `dialect.plain`.

**A file that is not ours** (a person's own, in the data folder) shows every
line it can send, by class, before it is used, and is agreed to once: the
agreement is bound to the file's SHA-256, named in the audit, and asked for
again when the file changes.

**A make has no command line.** `profiles.list` gives its rows a `kind`
(`camera, recorder, encoder, intercom`); a screen that offers a type for a
switch or a router leaves those rows out, by one helper (`commandLineTypes`),
and detection never comes to one. Where a device has such a type, everything
that opens a command line (backup, collection, playbooks, changes, *Test*)
refuses before it connects: to a camera a login typed at a prompt is one of the
few tries after which it locks the account for everybody.

### Three levels of trust

| Level | Means | A person reads |
|---|---|---|
| nothing | written after a document or a project | "Not checked against a real camera" |
| **worked here** | sent, read back and seen to hold on this model with this firmware, on this network: how many, since when, which change | "Worked here on 41 cameras of this model and firmware, first on 4 May" |
| `proven` | a recording of a real device is among the fixtures and a test reads it | no remark |

*Worked here* is what counts for the person at the desk; it is earned in the
first of a batch and never changes the file. A number from a manual is never
more than `assumed`: it is not this device's.

**Record a device** (Settings → Device types, `profiles.record`, S6b): a person
picks a device they own. Every `read` of the file is asked once, and the
documents known by name only; secrets are taken out, serials, addresses and
names replaced; the result is shown whole and saved as a file to hand in.
Nothing is sent anywhere, nothing is written on the device. This is how a line
gets proven, so it comes early: one camera and one recorder of each make tell
more than another month of documents.

**Another make**: with only the standard, `onvif_camera` and `onvif_recorder`
work from the first day (picture, clock, address, names, restart). With not
even that, `rtsp_camera` holds a stream address typed by a person, without its
login: it is watched, tested, placed and named like any other. A maker with an
interface of its own is a file of 50 to 200 lines: the third make in the
appendix has another search, another language (XML) and whole-object writes, and
needed no line of Rust about the make.

## Where it is

A camera is never told where it is. The place comes from the port, the port
from the switches' tables, the building from what a person set on the switch;
all three belong to Places. This feature asks and shows.

**It asks in this order**, for everything on the page in one call:
`places.where {refs}`; without Places `locate.hosts {queries, lab_id?}`, by MAC
address, and by IP address only what no switch lists by that; once for the real
network and once for every lab that has a camera, and the switch's *Site* text
as the building; without a switch that can be read: "Not known: no switch has been
read yet". One function, `place/line.rs`, makes the short line below from the
fields; where a whole sentence stands (the card, an alarm, a report), Places'
`text` is taken as it comes. No screen and no message builds its own, and
**whatever names a camera carries this line**: every row, tile, menu, message,
printed page and answer to the assistant ("Everywhere", under "Screens"). Whose
rights do not reach the network gets building and floor of it, and no switch.

### The cases, and what is shown (contract)

`word` is that of Places. Grey is not known, amber is doubt, and a mark says
how it is known.

| `word` | The short line beside the camera | Building | Exact port | Offered first |
|---|---|---|---|---|
| `port`, with a proof | SW-B2 port 7 · Building B, floor 1 | yes | yes | – |
| `port`, without one | SW-B2 port 7, alone there: directly, or through something nobody can read · Building B, floor 1 | yes | tilde | *Plugged in directly* · *A small switch stands between: name it*, which opens the form of that switch with port and building filled in; in the list it is one press, the button *Small switch* beside the line, in every row the offer is made for and in no other |
| `shared` | SW-B2 port 7, through phone 204 · Building B | yes | yes | – |
| `box_port` | ATTIC-B port 3 (port test, 4 Dec) · hangs on SW-B2 port 12 · Building B | the box's | yes | – |
| `box_port`, doubted | ATTIC-B port 3, written 4 Dec, doubted since 10:42: the box moved | the box's, tilde | amber | *Still right* · *Test again* |
| `box` | On ATTIC-B, port not known · hangs on SW-B2 port 12 · Building B | the box's | no | *Find its port* |
| `one_of` | On ATTIC-B or ATTIC-EAST · both hang on SW-B2 port 12 · Building B | only the one they share | no | *Which one?* |
| `behind` | Behind SW-CORE Gi1/0/8 with 8 others; nobody has named what is there. Or: that port leads to SW-C1, which does not list it; or one MAC address answers for several cameras there | **not known** | no | *Name what is there* |
| `recorder` | On port 5 of NVR-2 · Building B; or "on a port of NVR-2's own; it does not say which", also where the MAC address of NVR-2 answers at the address of the camera | the recorder's | if told | – · *Write the port* |
| `air` | Behind the radio link HQ – Barn, on the Barn side | the far radio's | no | *Name what is there* |
| `wifi` | On the wireless of AP-12 | near the access point | no | – |
| `conflict` | On SW-B2 port 7 and on SW-C1 port 3; reading both again. Also on one of several crowded ports whose order nobody knows, and after a move for as long as the old switch still lists it | if both agree and the nearer port is its own; tilde where the other has several or is glass | no | *Read now* |
| `behind_switch` | Behind SW-C1, read at 14:02 without it | tilde | no | *Read SW-C1* |
| `placed` | At Gate 3 (Sara, 3 March); no address to look for | the written one | no | *Set its port* |
| `last` | Not seen now. Until Tuesday 14:10 on SW-B2 port 7 | the last one, grey; none where others were on that port too, or where the address it was found by has been corrected since | grey | *Test now* |
| `never` | In no table. 12 of 14 switches were read; not SW-9 (since Tuesday), SW-12 (never) | not known | no | *Why SW-9?* |
| `not_read` · `no_mac` | No switch has been read yet · No router that was read lists its address, so its MAC is not known; or what answers there is another device, by name | not known | no | *Read the switches* · *Give a login* |
| `through` (ours) | Has no address of its own: channel 5 of NVR-2 | the recorder's, tilde, unless its port is known | as `recorder` | – |

* **When a port is exact.** A small switch with one living camera on it looks,
  in every table, just like that camera on the port. So `exact` needs a proof:
  the port gives the camera its power (what it feeds, it can also restart), a
  port test, or a person's *Plugged in directly* (`direct`; for one camera, for
  what is selected, or for a whole building at once). A person's word falls when
  a second device shows on that port, and it is said of one port: after a move
  the line names the port it was said of, as a doubt.
* The building is **not** carried past a port with several devices and no name:
  "Behind Gi1/0/8" says nothing about the building at the other end of that
  cable. *It is in Building C too* writes it as assumed by a person.
* **When a building is sure.** On copper the camera is in the building of its
  switch, give or take a hundred metres. Through glass, or on a port that
  carries many networks, it may be anywhere, so the building carries a tilde.
  One living camera on a small switch nobody can read looks the same as one on
  the port: the line says "directly, or through something nobody can read".
* **Which port is its own** is not the one with the fewest others. A port that
  leads to another switch, by what the two say of each other or because the
  other one's own address is learnt there, is on the way; the last one on the
  way counts. Where two ports are not on one way, a table read more than five
  minutes after the other is believed, and else both are said, or all three. A
  port with several neighbours has no switch to lead to: none of them is said to
  have the camera.
* An address is believed after a MAC address: what answers at the address of a
  camera may be its recorder, or something else since yesterday. Where nothing
  but a router says which device it is, and that router was read more than a day
  before the switch, or another one read with it says something else, that is
  said and the building carries a tilde.
* **Not every neighbour is a switch.** A camera, a telephone or a computer that
  speaks LLDP or CDP is the end of its port: one of the cameras by name,
  address or MAC address, or by what it says it is. Whatever else speaks leads
  on.
* **A camera on a box** is doubted where it is seen on a port that is neither
  the box's nor on the way there, and the box's own port does not list it or
  listed it earlier. The doubt stays when the camera falls silent afterwards:
  that nobody lists it any more does not bring it back to the box. The same
  holds where a later table lists it on a switch that reaches the box by another
  port. Where the box's port is one of several that list the camera, the box is
  said with a tilde. What is listed on the port of a box with other switches
  behind it that nobody has read may be on one of those: "Behind ATTIC-B, which
  leads to another switch", without a building. A box without a written uplink hangs where more than half
  of its cameras are seen; where no port has as many, each of them is doubted.
* A table older than a day is named with its day in the line. Boxes that hang on
  one another are all on the port the first one hangs on.
* Before a line says that a camera has gone from a port, that switch is read
  again without it; until then "not heard", never "gone".
* The line is never cut before the port. Below a heading that names the switch
  or the building already, a row says only the rest (`where.under`: "port 3
  (list, today)"); the whole line comes with pointing and behind the press.
* A click on the line opens *How do we know*: hop by hop, with the age of each
  table.
* A camera with two network ports, or one that carries its recorder's MAC, is
  shown on each; a camera whose MAC is that of its recorder has the recorder's
  place and says so.

### Unmanaged switches

They are the ordinary case at the edge, not a fallback. Boxes, their ports, the
port test, the plug test, photographed labels, "vanished together" and the list
of ports with several nameless devices belong to Places, tab **Unmanaged**
(`unmanaged.*`, `porttest.*`, `monitor.watch.*`). Cameras add what only they
know:

* **It can be watched.** The port a camera is knocked at (554, in its inventory
  record) lets a port test hear cameras that answer no echo.
* **Pictures beside the test**, where Places shows them (`cameras.still`): the
  last picture of the camera that just went ("this one?") and a new one when it
  is back; the usual start-up time of its model instead of "about a minute";
  before the test, which recorder loses film and for how long. The test's
  maintenance window holds the cameras' own alarms too.
* **The box as a view**: *All eight pictures* on every box, port and switch.
* **Figures by arithmetic**, always with a tilde: "~46 of 65 W by day, ~68 W
  with the lamps on" from the cameras' data sheets or their usual watts on a
  switch that tells them; "~34 of 100 Mbit/s". With the box's slide switch on
  *Extend* its ports run at 10 Mbit/s, which two full streams fill; on *VLAN*
  or *isolate* a recorder on the same box cannot see its cameras.
* **Honest about power**: a camera on such a box is restarted only through its
  own interface. The button at the port says instead "ATTIC-B takes no orders.
  Camera 14 can be restarted itself, if it answers; else somebody pulls port 3".
* **A plan before something goes dark**: SW-B2 port 12 off takes eight cameras
  with it, by name, wherever that port is changed.

### Recorders with ports of their own

`cameras.attachments {recorder_ids?}` → `[{recorder_id, channel, own_socket:
bool, socket?, name?, mac?, id?}]` is what Places asks for. `own_socket` comes
from the recorder's own answer; **which** socket a make tells nowhere in a
published document, so `socket` is missing, the line says "NVR-2 does not say
which port", and a person writes it or a port test finds it (the recorder's own
list, asked every 5 s, is then the witness). Private addresses behind a
recorder are never looked for on the network. A recorder's place is the place
of its cameras on its own ports.

### Moves

`locate.moved` and `places.where_changed` come from their owners. For a camera:
a line in its history, and on its row, page and tile, right after the line,
"moved today 10:42, was SW-B2 port 7" (`where.moved {from, at}`) until somebody
ticks it off or for seven days; the list's filter *Moved this week*; under *Open
points* the group *Moved: are name and place still right?*, because the name on
the picture may now belong to another gate; and an alarm only where a rule asks
for one. A written port that no longer fits is doubted by Places (*It has
moved*, *Only for a test*, *That is wrong*). Another serial number on the old
port is a replacement, not a move. A box that moved takes its cameras with it:
one line, not eight. Two cameras that changed places on the same box leave no
trace anywhere; the box's page says that once.

### Before Places is in the build

`locate.*` gives switch and port, `site` the building. A box is an inventory
device without an address (`transport: none`, role `switch`, never watched; the
inventory takes that since whichever of S8a and Places' D2 and D3 came first);
what it hangs on is `topology.manual.save`; its *Site* is its building; the port
of a camera on it is `on_box` in the camera's record. When Places lands, one
pass hands `on_box` over through `places.apply` and empties it. From then on it
is refused with "write it in Places". Nothing is kept twice. Where a camera was
last seen is remembered in `camera_last`: port, when, how many others were
there, and the address it was found by.

### What is still not known

The line on top of the list and on the Overview, from `places.coverage`, or
from the same rules here:

> **40 cameras: 31 have switch and building, 12 of them the exact port as well.
> 6 hang on a port directly or through something nobody can read, 13 on a box,
> the port not known or in doubt. 9 are behind SW-CORE Gi1/0/8, which nobody has named
> yet.**

Every camera is in one of these numbers and in one only, every number is a
filter, and every group ends in the button that makes it smaller. (The `exact`
of Places counts everything that is alone on a port; ours asks for the proof
above, and says how many lack it.) **Open points** lists all of it in one place,
most cameras first: ports nobody has named · boxes without a building · cameras
on boxes without a port · on a port, directly or not · moved, name and place not
looked at · in no table · without a login · with a factory name · with the name
of another place · without a recorder · whose clock was never compared. Naming
one port repairs nine cameras; the page says so on the button.

**Names.** Five may exist: here, in the camera, on its picture, in the
recorder, at the switch port. They are laid side by side, what differs is
marked, and *Write ours everywhere* is a change. A pattern makes names from
what is known, `{building} {floor} {looks_at} {number:2}`, with a preview; a
name that says another building than the port is listed, not corrected.

## The picture

No camera's picture is ever decoded or encoded in Nocturne's own program, and no
codec is shipped: what the camera sent is what the window decodes (WebCodecs, in
a worker), what a clip holds and what is handed out. Only the test camera of our
own tests writes pictures, its own ("Wire facts"); the lab that ships sends
JPEG.

### Eight laws of the tile

Each has a test, none has an exception.

1. **Live is earned.** The word stands only while the newest picture *decoded
   and painted* is younger than 1.5 s, or three of this stream's own intervals
   if that is longer, and was painted at most 2 s after it reached Nocturne.
2. What is not live carries its time, in digits, on the tile, always.
3. The past looks different: a recording has a double frame and "Recorded
   10:31:12" where *Live* would stand. Colour is never the only sign.
4. Never black, never empty. A tile without a picture shows the last one it
   had, dimmed, with its time, the reason in one line and what can be done;
   where there never was one, or it may not be shown, the reason, large. Never a
   picture of another moment to fill a hole.
5. A tile shows one lens. It changes its camera by itself only where its frame
   says so (*Tour 3 of 8*, *Alarm*). What a person holds, looks back in or
   steers is never replaced.
6. Less than asked is said: "light picture", "a still, 4 s old", "through
   NVR-1", "6 s behind", "cut-out".
7. Silence is not calm: if Nocturne itself cannot know, every tile says so, in
   another sentence than "the camera is silent".
8. It never judges a quiet picture. An empty corridor looks like that.

### The states of a tile (contract: the first true line of the 24, these words)

| # | State | Where *Live* stands | Line under the name | Picture | Offers |
|---|---|---|---|---|---|
| 1 | `window` nothing painted, no sign of the worker for 2 s | No pictures here | This window stopped showing pictures at 10:41:07. Starting again | dimmed | by itself, three times in ten minutes; then *Start again* |
| 2 | `no_connection` nothing through the channel for 12 s | No connection | No connection to Nocturne since 10:41 | dimmed | tries after 1, 2, 4 … 30 s |
| 3 | `not_allowed` | Not allowed | You may not watch this camera · You may look back 7 days; this was 12 days ago · Until 10:41 you could · Pictures over the network have not been allowed yet; that is done once, at the computer Nocturne runs on | none | *Whom to ask* |
| 4 | `needs_https` a browser on another computer, over plain http; tested before any codec | Still, received 4 s ago | Pictures need https here. This browser shows moving pictures only over https, or on the computer itself. A still every 5 s | still | *How to switch https on* |
| 5 | `dark` cause known | Dark 12 min | Without power or cable: ATTIC-B and all 8 behind it, since 10:41 | last, dimmed, its time | *Open the cause* · *Tell me when it is back* |
| 6 | `silent` cause not known | Dark 12 min | Silent since 10:41:07. Its port, its cable, or the camera | the same | *Test now* |
| 7 | `refused` | Not signed in | Name or password refused at 10:40. Not tried again until you say so (our 1st try; the manual says it locks at 5) · Refused or locked: it does not say which | dimmed or none | *Another login* · *Try again* |
| 8 | `locked` | Locked | Locked by the camera until 10:46 · for about 5 minutes; it does not tell | the same | *Who keeps trying?* |
| 9 | `new` | New | This camera has no password yet | none | *Set it up* |
| 10 | `full` | Full | The camera has no free stream. Connected: NVR-1, 192.0.2.77 (without `see`: NVR-1 and one more). Asked again in 60 s | dimmed | *Who is watching?* · *Take a still* |
| 11 | `not_here` arrives, cannot be shown on this computer | Still, received 3 s ago · Not shown | The picture is H.265, which this computer cannot show. A still every 5 s · This picture claims 20,000 × 20,000 points and is not opened | still | *Get it* · *Change the camera to H.264 …* · *Another player* (in a browser) |
| 12 | `stopped` connected, nothing new for 5 s or three intervals | Stopped | Stopped at 10:41:07 (14 s) | last, dimmed | *Test now* |
| 13 | `undecoded` pictures come, none decoded for 2 s | Not decoded | Pictures arrive, but cannot be decoded since 10:41:07 | last | the next rung, by itself |
| 14 | `filler` the recorder says its camera is gone | Camera gone | NVR-1 says this camera is gone since 10:38. What you see is the recorder's own picture | dimmed | *Open the recorder* |
| 15 | `connecting` | … | Connecting · Signed in · Waiting for a whole picture (it sends one every 4 s) | the still asked for in the same moment, "Still, received 1 s ago"; else the last, dimmed | – |
| 16 | `hesitates` 1.5 to 5 s without a picture | 2 s old | – | as it is | – |
| 17 | `late` | 6 s behind | The way to here is slow · The camera falls behind: its way to Nocturne is full | as it is | *Light picture* · *Why?* |
| 18 | `still` on purpose | Still, received 4 s ago | A still every 5 s | as it is | – |
| 19 | `recorded` playing | Recorded 10:31:12 | from NVR-1 · 2× | double frame | *Back to live* |
| 20 | `held` | Held 10:31:12.480 | picture 12 of 25 · Live goes on behind it | double frame | *Back to live* |
| 21 | `nothing_recorded` | Nothing recorded | 10:28 to 10:33: nothing recorded. NVR-1 was asked at 10:44 | none | *To the next recording* |
| 22 | `not_told` | Could not ask | NVR-1 did not answer at 10:44. Whether there is a recording is not known | none | *Ask again* |
| 23 | `covered` | Covered | Pictures are covered on this screen | none | *Show again* |
| 24 | `live` | Live · through a recorder: Live from NVR-1, asked 12 s ago | only what law 6 asks for | as it is | – |

`covered` takes the picture away in every state and leaves the word. The age of
a still counts from when it was received; the camera's own time stands beside it
only where the answer carries one. A clock that is off by 2 s or more is a mark
beside the state: "camera clock 47 min behind". The lines are constants in
`ui/src/pages/cameras/words/tile.ts` with a test for each; a builder invents no
others.

**How live is measured**, without trusting any clock: the worker knows, on one
monotonic clock, when a record arrived, was decoded and was painted. The
interval is the median of the last 20 pictures by the stream's own clock.
*Behind* is two delays together:

* from Nocturne to here: arrival here minus arrival at Nocturne, minus the
  smallest such difference in ten minutes, plus the round trip;
* from the camera to Nocturne: how far arrival minus the stream's own time has
  **grown** above its smallest value since this connection began. No two clocks
  run alike, so that smallest value may creep up by 0.2 ms a second. A way that
  slowly fills therefore takes the word *Live* away too, above 2 s like any
  other delay, although every picture is painted the moment it comes.

What lay between lens and Nocturne at the very beginning stays unknown unless
the camera's clock was compared that day; *Why?* says so. A stream without
usable times says "age not known". Beside the word four small dots move on once
a second while pictures are painted; the worker paints them itself, so they
cannot move over a picture that stands still. Where the system asks for less
movement the seconds count in digits instead.

### Which stream

| Tiles in sight | Stream |
|---|---|
| 1 | full |
| 2 to 4 | full where the tile is wider than 1.3 light pictures and this computer keeps up; else light |
| 5 to 16 | light |
| 17 to 64 | light, or third where there is one; painted 12 times a second at most if painting is the limit |
| more | pages of 64 |
| out of sight | none after 2 s; the picture stays, "paused while not in sight, 10:41" |

`Q` sets it for one tile: automatic, full, light, a still every 5 s. **Enlarging
never waits**: the light picture is stretched at once and says so; the full one
takes its place at the same moment of the film when its first whole picture is
there. The next page of a wall and the next step of a tour are opened 3 s early.

**What is kept in memory.** Every source keeps its newest whole picture and all
after it, 8 MB at most, so whoever comes second sees a picture in the time of
one decode. **The last 30 seconds** of the selected tile are kept by its *light*
stream, which for that runs on beside the full one: 30 s or 16 MB, whichever is
reached first. The tile's bar says how far back it reaches while it fills: "`R`:
14 s". These two numbers hold everywhere in this document.

**What it costs is said before**: "This view takes 42 Mbit/s, 31 of them over
SW-CORE Gi1/0/8, a 100 Mbit/s port". Above 60 % of an uplink it asks, once for a
view: the answer is kept with its figure, and it asks again only when the figure
grew by a fifth or the way changed. Where nobody sits to answer (a wall that
starts by itself) it opens with light pictures and says so on its bar.

### One connection, many viewers

A source is `(device_id, channel, stream)`. Tiles, windows, viewers on other
computers, clips and stills share it; it closes 10 s after the last of them.
Its states go out as `cameras.stream.changed`:

```
asked_for → connecting → signed_in → waiting_key → live ⇄ stopped (5 s or three intervals) → lost → connecting …
connecting → refused   stays until a person acts          connecting → locked   stays until the time the device names
connecting → full      asks again after 60 s, then every 5 min                  connecting → not_offered   stays
```

*Lost* tries again after 1, 2, 4, 8, 15, 30, 60 s, each ±30 %, at once when the
monitor hears the device again, one at a time to one recorder, eight a second in
all: two hundred cameras after a power cut return in half a minute and nobody's
lock is touched. When a source starts and nothing of it is kept, the camera is
asked **once** for a whole picture (`key_picture`), where its make has a way; no
timer repeats that. The first tile without any picture takes a still in the same
moment.

The camera is asked directly where that works; else its recorder's channel. A
recorder sends a moving grey picture for a camera that is gone, so through a
recorder the word is never plain *Live*: it is "Live from NVR-1, asked 12 s
ago", the age of what it last said about this channel. That is what it pushes
by itself where its make does so (`no_signal` with the number of the channel),
else a question every 30 s, and one at once when size or rate of the pictures
jumps.

### The media channel (contract)

*One RPC surface; the channel carries the media of a stream that an RPC opened
and authorised; nothing can be asked for through it.*

| | |
|---|---|
| **Open** | `cameras.view.open {}` → `{view_id, ticket, expires_at}`: 128 random bits, bound to the caller, good for one attachment within 30 s, never logged. One view a window |
| **Say what** | `cameras.view.set {view_id, tiles: [Tile]}`: the whole list each time, idempotent. Here rights are asked, the watch log is written, sources are opened and closed |
| **Attach, server** | `GET /api/media?ticket=…`, one WebSocket with the checks of `/api/events` for Host and Origin; the ticket stands for the session, and nothing else secret is in the address. Only over https, or from this computer itself. Down: binary messages of one or more whole records. Up, every 250 ms: one binary message of eight bytes, a u64 little endian, how many bytes of records the page has taken so far; any other message closes it |
| **Attach, desktop** | the page's worker fetches `nocturne-media://localhost/<ticket>/<n>` (Windows `http://nocturne-media.localhost/…`), n = 0, 1, 2 …: the body is every record that waits, 4 MB at most, or after 5 s nothing. Asking for n + 1 says that n arrived; the same n repeats the same bytes, any other n ends the view. Between two answers 0 ms up to 8 tiles, 15 ms up to 16, 33 ms above. Its answers carry `Access-Control-Allow-Origin` with the page's own origin, `Cache-Control: no-store` and `Content-Type: application/octet-stream` |
| **When it breaks** | the page opens a **new** view, sets the same tiles and attaches with the new ticket. The sources stay open for ten seconds, so the pictures go on with the next whole one and no camera notices |
| **Close** | `cameras.view.close`; the end of the session, right or visit it stands on; 30 s without a page |

```ts
Tile { track: int, device_id, channel, quality: 'auto'|'full'|'light'|'third'|'stills'|'quiet' /* a still a minute, live while something moves */, sound: bool, paused: bool, width: px, reason? }
// a record, little endian: at 0 u32 length of what follows (20 + body) · at 4 u8 kind · at 5 u8 flags · at 6 u16 track · at 8 f64 stream time µs ·
//   at 16 f64 arrived (live) or filmed (back), µs since 1970 · at 24 the body
// kind 1 description (JSON), 2 whole picture, 3 other picture, 4 sound, 5 notice (JSON), 6 end of this track · flags 1 decode, do not show; 2 something is
//   missing before this; 4 last of the catching up; 8 camera time not known
// the body of a picture: its units, each with a length of four bytes (big endian) before it, without parameter sets and delimiters; of a JPEG: the file
Description { epoch /* counts up when the camera changes size or codec */, media: 'video'|'audio', codec: "avc1.64001E" | "hvc1.…" | "jpeg" | "alaw" | "ulaw" | "mp4a.40.2",
    description?: base64 /* avcC, hvcC, or the sound's own */, width?, height?, fps?, rate?, channels?, source: 'full'|'light'|'third'|'still'|'back' }
Notice { code: 'alive'|'dropped'|'stopped'|'resumed'|'reconnecting'|'refused'|'reordered', pictures?, since?, try?, in_ms?, why? }
```

* An unknown or used ticket is answered with 404 and an empty body. The
  desktop's own scheme is not covered by Tauri's permissions, so the ticket is
  the only gate, and `spec-desktop.md` says so.
* **The two content policies**, each pinned letter by letter by a test. In
  `crates/nocturne-server/src/headers.rs` after `font-src 'self' data:;` comes
  `media-src 'self' blob:;`. In `apps/desktop/src-tauri/tauri.conf.json`
  `connect-src` ends in `ipc: http://ipc.localhost nocturne-media:
  http://nocturne-media.localhost`, and after it comes `media-src 'self' blob:
  nocturne-media: http://nocturne-media.localhost`.
* **Pictures over the network are off** until somebody at the computer Nocturne
  runs on has allowed them once (`pictures_over_server`), under one sentence:
  "Everybody who can sign in here and holds the right to watch will see these
  cameras from other computers; that is …" and the names. Over plain http from
  another computer no ticket is given out at all, for no picture, film or copy;
  stills through `cameras.still` go on (state 4).
* **A size is read before a picture is opened**, from the parameter set or the
  JPEG's own header: above 64 megapixels that tile says so (state 11), and
  nothing else is touched.
* **A slow viewer hurts nobody**: its queue holds one second or 4 MB, then it
  jumps to the next whole picture and says "caught up, 1.4 s left out". Under
  way and not yet acknowledged is half a second at most (64 KB at least).
* `alive` after 5 s without anything; after 12 s the page calls the connection
  dead, which is state 2 and not the camera's fault.
* **Every track holds a lease** on `cameras.watch` where the camera stands;
  when it ends, that track ends with state 3 and the others go on.
* **Speaking** has a ticket of its own, up only: messages of 320 bytes, 20 ms of
  16-bit sound at 8 kHz, little endian; on the server a WebSocket on
  `/api/media`, on the desktop a `POST` to
  `nocturne-media://localhost/<ticket>/<n>`. It ends 1 s after the last message,
  after 60 s in any case.
* **Films and copies as files** (S18): `GET /api/media/file?ticket=`, on the
  desktop `nocturne-media://localhost/file/<ticket>`, with `Range`, one ticket
  for one file.
* **Another player** (a browser only): `GET /api/media/play?ticket=` gives this
  stream as one MP4 file without an end, for a player that can show what the
  browser cannot. One start within 60 s, then the same source, the same lease
  and the same line in the watch log; it ends with the right. On the desktop
  there is no such address, because Nocturne opens no port there; a kept clip is
  opened by the computer's own player.
* Refused, because each would be a way in that no RPC authorised: a port on
  127.0.0.1, a second API, a token that opens all video.

### In the window

One worker decodes and paints for the whole window; the page's thread owns
layout, words and keys and never touches a picture. A tile's canvas is handed
over once and moves with the tile. The worker reports four times a second at
most: `{track, state, age_ms, behind_ms, shown, dropped, size, codec}`. Held
pictures, steps and zoom need no server. A window the system hides tells the
page so (`window.seen`, from the shell), because WebView2 does not.

When a computer cannot keep up, the wall gives in and says so, in this order:
light instead of full → 12 pictures a second → whole pictures only → a still
every 2 s for the tiles not selected. The selected tile, an alarm and a tile
being steered give in last.

One rule is worth more than any tuning: many cameras do not say that their
pictures arrive in order, and decoders then hold several back, a constant delay
of half a second. The engine writes the missing statement into the H.264
stream's own description ("The parameter set that makes a decoder wait", under
"Wire facts", with test vectors). A clip keeps the film untouched.

### When it cannot be shown: the ladder

| Rung | Shown | The tile says |
|---|---|---|
| 1 | the stream asked for | – |
| 2 | another stream of this lens that can be shown, mostly the light one | "Light picture (H.264, 704×480)" |
| 3 | an MJPEG stream, two pictures a second at most | "Simple moving picture" |
| 4 | stills: one a second for one open camera, one every 5 to 10 s on a wall, one question at a time | "A still, 4 s old" |
| 5 | the last picture and the reason | "H.265, which this computer cannot show" |

It climbs by itself and never changes the camera to do so. Three ways out stand
beside the reason. *Get it*: exactly what is missing on this computer and what
it costs (Windows: *HEVC Video Extensions* from the Microsoft Store). *Change
the light picture to H.264 …*: a change, for one camera or for all that need it,
with what it costs in Mbit/s and in days of recording. *Another player*, in a
browser: a small file that opens the computer's own player on a one-time address
**of Nocturne**, never the camera's.

**Settings → Video on this computer** shows what a self-test of real pictures
found, codec by codec, with how many at once; what a browser claims is not
believed. The first time *Look* is opened on a computer that test runs before
the first picture, about a second, and says once, with the number and with the
three ways out: "This computer cannot show H.265. That concerns the full picture
of 31 of your 40 cameras; their light pictures play."

### Why does it stutter?

`I` on a tile answers with one sentence chosen from figures, and the figures
under it with where each was measured:

| The figures say | The sentence |
|---|---|
| packets missing, the port above near its limit | The way from ATTIC-B is full: 96 of 100 Mbit/s. All 8 cameras there share it |
| packets missing, the port has errors | The cable of Gi1/0/7 loses data: 4,120 errors today, 10 Mbit/s instead of 100 |
| fewer pictures than set | The camera itself sends 9 of 25 pictures a second: overloaded, or too dark |
| all arrive, the queue to this window is full | The way to this computer is slow: 6 of 14 Mbit/s |
| decoded late | This computer cannot decode 16 of these at once |
| painted late | The graphics of this computer paint 300 pictures a second and are asked for 480 |
| a whole picture every 10 s | Opening takes up to 10 s: the camera sends a whole picture every 10 s |

### Sound, speaking, steering, lamp

* **Sound** is off until a person switches on one lens (`M`); a level bar tells
  silence from "no sound in this stream". Where a building does not allow
  listening, which is the default, **the sound track is not even set up**: it
  never reaches this computer, and no clip or copy made here can hold it.
* **Speaking**: the button is held; who cannot hold one presses once to open and
  once to close. The seconds stand large beside it, 60 at most. The first time
  it says "People there will hear you". Over plain http a browser gives no
  microphone, and the button says so. *Speak to these …* takes up to eight
  chosen lenses, names each in its dialog and is confirmed each time; there is
  no button for *all*. Who spoke, where and how long is audited, a line a lens,
  never what.
* **Steering with the mouse**: a click brings that spot to the middle, where the
  make can (`centre`); dragging turns, the further the faster; the wheel zooms.
  At the edge of the tile stand a pad with its speed, the presets as small
  pictures with their numbers (the still taken when a preset was saved),
  focus and iris, and a button for each of *patrol*, *heater*, *lamp*, *wiper*
  that this device type has. One press of an arrow is one step of half a second;
  holding it goes on.
* **How a move is sent**: for two seconds, renewed every second while the key is
  down; when renewal stops, for whatever reason, *stop* is sent twice, 200 ms
  apart. For a make that goes on until told (`stops_itself:
  false`) the move is written down before it is sent and stopped at the next
  start if Nocturne died in between. If no stop is confirmed in 3 s: "It may
  still be moving: it does not answer". One hand at a time: whoever moves holds
  the lens until 5 s after the last command; others see "R. is steering" and
  *Ask for it*, or *Take it* with the right to arrange. One command under way,
  none queued.
* **Home** (`cameras.ptz.home`): a preset, after how many minutes without a hand
  it returns, and an hour at which it returns in any case. It is a *go to* sent
  by Nocturne while it runs; whoever looks is asked first.
* **Lamp, siren, wiper, heater, relay**: confirmed or held each time, 60 s at
  most, then off; never by the assistant; by a rule only as "Rules" says. What
  the make can time itself it is given with its duration; everything else is
  written down before it is sent and switched off first thing at the next start
  if Nocturne died in between. A siren and a relay want a reason each time. **A
  relay is off** until a person has written what it switches ("relay 1: the lamp
  at Gate 3"), and it has a right of its own. A door is never opened by a rule.
* A preset saved, renamed or removed is configuration and a change. The motor
  focus stays where it was put; it is *use* all the same, because it is done
  standing at the picture, and the position before is audited.

## Looking back, keeping, handing out

There is no other player. The live tile is taken and led back: `R` the last 30
seconds once more, `J` and `L` ten seconds, typed `-10`, `10:31`, `yesterday
14:30`; `Shift+R` takes the whole wall to the same moment; `Esc` is live again.

**Where the film comes from**, tried in this order and always named on the
tile: the 30 seconds in memory (the light picture, at once) → a clip on this
machine → the recorder, or the first of several that has the moment → the card
in the camera. If none has it the two nearest recordings are offered with their
times; it never jumps by itself.

| Source | Way | Whose clock is asked | Speed |
|---|---|---|---|
| memory, clips | file here | ours | 1/8 to 16, picture by picture |
| the standard | RTSP replay, `Range: clock=`, `Rate-Control: no` | UTC | as fast as it sends |
| by address (`streams.playback` of the profile) | a new address for each jump | what `clock:` says: the device's local time on one make, UTC on another | 1 until measured; faster from fetched pieces |
| a file of the recorder | its list, then the file (`.dav` by our own reader) | as the list says | 1/8 to 16 |

* **As many films as this recorder gives.** No maker says how many that is, so
  it is learned, as with live streams. The selected tile plays at once. The
  light films of the others are added one after the other, as long as nothing is
  refused, every film comes at its pace and the recorder goes on recording (its
  newest film still grows); a refusal takes that one film away and nothing else.
  What worked is kept for this recorder ("9 at once worked here") and is where
  the next look begins; `limits.films` is only the first guess, 1 where nobody
  knows. The bar says "plays 4 of 16, the others show this moment": every tile
  that does not play holds one picture of the same moment, marked *Held*. A jump
  ends the old films first, 60 s without a look closes them, and a copy counts
  as one film and gives way to a person who looks.
* **Where a source plays at life speed only**, the next five minutes are fetched
  meanwhile as a file, by from and to where the make has that (`fetch_span`),
  and kept 48 h. Where it has not, that is said before anybody starts: "This
  recorder gives film at life speed: one hour takes one hour", with the minutes
  beside the count, and with the light picture offered, of which more run at
  once.
* **Backwards, and picture by picture**, goes from what lies here: memory, a
  clip, a fetched piece, a file. A group is decoded forwards and shown from its
  end. Where film only streams, the minutes before are fetched first, and the
  bar says so.
* **Whose clock** is one module with a table of cases (`back/clock.rs`). Ours is
  typed, shown, linked and stored. Theirs is compared at every sign-in and once
  a day; for a moment in the past the comparison *of that day* counts. A device
  that thinks in local time is asked with its own zone and its own summer rule.
  The hour that exists twice is shown twice. A clock that was set in between:
  "This moment is at 10:31 or at 11:18 on NVR-1. [Look at both]". Never one of
  two in silence. The tile shows theirs small beside ours from 2 s on.
* **The time line**, one for each lens, all sources in one:

  | Look | Means |
  |---|---|
  | filled · filled light | recorded · recorded on the camera's card only |
  | empty, thin line | **not recorded**: every source known was asked and has nothing; "asked NVR-1 at 10:44" |
  | hatched | **could not ask** at least one, and no other has it |
  | dotted | still asking |

  Above it marks, events, clips, and the **network's story** of this camera:
  port down, power refused, switch restarted, moved, changed. A hole with
  "SW-CORE restarted" above it is no riddle.
* **A still** (`S`, or `F8`) is taken at once and written down, not questioned.
  For ten seconds a bar offers *Copied · Save as · Ticket · Case*, and the last
  choice is remembered. A reason is asked for film and for packages; for stills
  only where the setting `reason_for_stills` says so (off).
* **Keeping** (`K`): begins with what is in memory and runs until `K` again, or
  10 minutes. Plain MP4 in the camera's own coding, written so that a crash
  costs the last second at most; a gap over 30 s or a new size begins a new
  part. Beside it the facts: camera, serial number, place *then*, both clocks,
  gaps, who, why, SHA-256. Folder and film have an end ("Tables, files, ages");
  if nothing can go, nothing new is kept and that is an alarm. One person may
  keep two clips at a time and 2 GB in all (`clips_each_gb`), and is told when
  that is reached; what others kept never goes to make room for it.
* **A stretch that must not be lost**: "Keep 10:28 to 10:36 until 4 August"
  copies it now; a lock on the recorder itself is the operation `film_lock`,
  offered as a change where its file has a way for it, which none has yet. On the date it asks once.
* **A film file from elsewhere** (*Open a film file …*): `.dav` and `.mp4`, from
  a stick or from a colleague. It plays, steps, and is saved as MP4 with the
  original beside it. On the desktop it is read where it lies; to a server it
  goes in pieces and is deleted when the tile closes. Its clock is "not known"
  until somebody says whose recorder it is from. The readers are those of the
  recorders' own files, and trust nothing in it.
* **Cases**: a folder with a number, clips, stills, marks, notes, who opened it
  and who looked. In a still, faces and plates can be covered before it goes
  out; the original stays. *Moving* film cannot be covered: it would have to be
  encoded anew, and one face missed for ten pictures would go out as covered.
* **Handing out** is planned, then done: cameras with their neighbours, from
  and to on both clocks, holes, size, how long it will take, for whom and why.
  The package holds `READ ME FIRST.html` (one page, no script, plain words),
  `film/*.mp4`, the recorder's own files byte for byte, stills, `facts.json`
  and `SHA256SUMS.txt`. *Done* is said only after the finished files were read
  back from where they lie. The sums stand in the audit trail.
  * **Sound.** Our MP4 of a building that does not allow listening has none. The
    recorder's own files may: then plan, page, package and audit say "contains
    sound", and to hand them out needs the right to listen there.
  * **Out of Nocturne**: on the desktop into a folder a person picks; from a
    server file by file, each with its size and sum and a ticket of its own
    (`cameras.copy.fetch`).
  * A camera called `=cmd` or `<script>` or `..\CON` does no harm: every name
    that goes into a file name, a page, a table, a playlist or a list of sums
    passes one function that knows them all ("What must hold").

## What happened: events, alarms, rules

* **Two kinds, two homes.** *Something happened in the picture* (movement, a
  person, a line crossed): `camera_event`, many a day, on the time line and,
  if a rule or a person asks, in the inbox. *Something is wrong* (dark, not
  recorded, login refused, disk bad, clock off): `alerts.raise` with a
  `dedup_key`, like every other trouble; the monitor decides who is told, how
  loud and when. Nothing is told twice.
* **Listening**: one subscription a device, only while a rule, an inbox or an
  open page needs it, by the maker's event stream or the standard's pull point.
  Nothing listens on a port here. A pull point is kept in the store, without a
  login, from the moment it was made until it was ended: a camera has room for
  few, and one that was left behind by a crash is ended at the next start. Each
  event keeps when it arrived and what the camera's clock said. A stream without
  its heartbeat for 20 s is opened anew, and the gap is stored: "no movement"
  and "nobody listened" differ on the line. A camera that sent 40 to 200 a day
  and none for 24 h is a finding, not an alarm.
* **One cause, one alarm**: a camera behind a dead switch, box or link raises
  nothing of its own. The alert carries number and name, building, port, since
  when, recorded until when, what changed there in the last day, the next step,
  and a link that opens the picture here for whoever may see it. **No picture
  goes along**: messages are text, and a chat group is not a control room.
* **Rules** are one sentence of lists: *When* a person is seen by Gate 3 *while*
  Night *then* show it in the alarm tile, keep a clip from 10 s before to 30 s
  after, go to preset "Gate", *at most* once in 2 minutes a camera. A siren
  needs the author's right to steer, a tick "this makes noise", 30 s at most,
  and stands on the list *What runs by itself*. No rule switches a relay, which
  may open a gate, and none changes a setting. *Try it on what was kept* answers
  from stored events, and the dialog says first what there is: "Events are kept
  since Tuesday: 3 days" or "Nothing is kept yet [Keep them from now on]". A
  number never stands without its days: "would have rung 14 times in 3 days".
  *Try it now* does each action once with the word test. Where a rule needs the
  camera's own detection and it is off, the change is drafted.
* **Armed**: named states (Open, Night, Closed), a week, holidays, sunset by
  position, for each building; by hand with an end, seen in the status bar.
* **On the wall** an alarm has its own tile, with *Take · Done · False alarm ·
  Ten seconds before* as buttons that arrows reach; their keys work only while
  that tile has the frame. The tiles a person looks at are not touched. "Only
  what moves, rings or is broken": a view that fills itself, 16 tiles at most,
  each stays 20 s after its reason ended.
* **Less noise**: many of one kind within ten minutes are one row with a number;
  *Quiet for this until 07:00* ends by itself; every row has *False alarm*,
  counted by rule and camera. `F9`, *Something is wrong here*, marks the second,
  keeps what is in sight, opens a case and tells the people on the list.

## Why it is dark

`cameras.test {device_id}` (*Test now*, key `R`) answers within ten seconds. It
walks a ladder **from the building inwards to the picture and stops at the first
rung that is broken**; what lies behind it is "not asked, because …". It is one
pure function, `why(facts) → Verdict`, beside one that collects the facts, so
that every combination is tested without a network and the button, the alarm,
the report, the assistant and last month's case all say the same. Rungs 0 to 6
come with S9a, the first time a camera has a place; the rest with S13. A rung
that is not built yet is "not asked: not in this version".

| Rung | Asks | Whom | Causes it can name |
|---|---|---|---|
| 0 us | is it being changed, tested, restarted, in a window? Is this computer on the network? | own records | `being_changed`, `restarting`, `we_are_cut_off` |
| 1 others | who else fell silent in the same round, and what do they share? | monitor, Places | `building`, `switch_above`, `uplink`, `radio_link`, `box_or_supply`, `recorder_down` |
| 2 port | shut by hand, stopped by the switch, right network? | the switch | `port_shut`, `port_stopped`, `wrong_network` |
| 3 power | watts given, refused, over budget, none drawn? | the switch | `power_refused`, `power_fault`, `power_off`, `draws_nothing` |
| 4 cable | link, speed fallen, errors, up and down? | the switch; else the camera's own network card | `no_link`, `slow_link`, `bad_cable`, `flapping` |
| 5 thing | is its MAC heard, and where? another MAC on its port? | the switches | `moved`, `replaced`, `not_heard` |
| 6 address | at its address, at the factory address, somebody else there? | finders, the routers' ARP | `other_address`, `factory_state`, `address_taken`, `no_lease` |
| 7 answers | echo, a knock, its page | the camera; the recorder as second witness | `silent`, `answers_slowly`, `our_way` |
| 8 login | none chosen, refused, locked by whom, no password yet? | the ledger; the camera once | `no_login`, `refused`, `locked`, `new`, `weak_login_only` |
| 9 service | stream service or interface off, all places taken? | the camera | `stream_off`, `interface_off`, `full` |
| 10 picture | do pictures arrive, whole ones among them, how often, how many lost? Only what bytes can tell. That it is of one colour, or cannot be shown, comes from a window that shows this camera now, with its name and time ("seen in Sara's window, 10:41"), else it is left out | its light stream; a window | `stopped`, `losing_pictures`; from a window `one_colour`, `cannot_show` |
| 11 clock | how far from ours? | the camera, without a login | `wrong_clock` |
| 12 recording | does the recorder have it now, is the newest film fresh, disks? | the recorder | `recorder_refused`, `recorder_old_password` (only when a change of ours is on record since), `recorder_old_address`, `not_recorded`, `disk`, `hole_since` |

Rungs 0 to 6 need no login and speak about a camera that is dead. Rung 8 sends
one signed question, and only with a login that worked last time.

**Behind an unmanaged switch** rungs 2 to 4 cannot be asked. They are one line,
not three question marks: "ATTIC-B cannot be asked about its ports". What is
known is put to work instead, and the verdict is honest:

| Known | The first line | Next |
|---|---|---|
| one silent, the others on the box answer | Camera 14 is silent, the other seven on ATTIC-B are fine: this camera, its cable, or port 3 | pull and plug port 3; bring a tested cable and a spare |
| all silent, the port above has no link | **ATTIC-B is without power or its cable is cut: 8 cameras dark** | SW-B2 port 12, and the socket it hangs on |
| all silent, the port above has a link | ATTIC-B has link, and nobody behind it answers: it hangs | pull its plug for ten seconds; how often this month |
| some on one box, again at dusk | 12, 13 and 15 fall silent together after dark, for the third time: the supply of ATTIC-B may be too weak with the lamps on (~63 of 65 W) | – |

**Two witnesses.** The recorder looks at the same camera over another way, with
its own login; its word costs one question for all channels.

| We | The recorder | Then |
|---|---|---|
| no answer | has it | our way to it is broken, the camera is fine: `our_way`, and it is not called silent |
| no answer | lost it | camera, cable, port or box: on with rungs 1 to 5 |
| answer | wrong login | "NVR-1 is refused with the login it holds; nothing is recorded since …"; "an old one" only when we changed the password since; where the maker's word leaves the reason open, that word in quotes |
| answer | lost it | the way between them, or an old address in the recorder: both are compared |
| answer | does not know it | nobody records it: a fact, said once; an alarm only where it should be recorded |

**Evidence is caught at the first missed answer.** Switches forget an address
after five minutes, and an hour later a port says little. So at
`monitor.polled {ok: false}` after a good one its port, power and address table
are read at once and kept as a *witness*: "17:05:09, SW-B2 port 7: no link since
17:05:05; power refused, 368 of 370 W". Forty that fall silent together ask each
switch once; one such reading a switch in ten seconds at most. The alarm still
waits for the second missed answer.

```ts
Verdict { device_id, at, took_ms, word: 'fine'|'worth_a_look'|'broken'|'cannot_say',
    cause?: Cause /* the words of the ladder */, rung?: 0..12, sure: 'proven'|'points_to'|'cannot_tell',
    whose: 'network'|'power'|'camera'|'recorder'|'settings'|'us'|'nobody', since?, until?,
    text: { state, where, why, before, next } /* the parts of the sentence, each ready to read aloud */,
    facts: [{ rung, word: 'good'|'bad'|'not_asked'|'cannot_be_asked'|'could_not_ask', text, source, at }],
    others: { silent: [device_id], fine: [device_id], share?: string },
    same_before?: [{ at, cause, fixed_by? }], changed_before?: [{ at, what, change_id? }],
    tries: [Remedy], cannot: [{ what, why }] }
Remedy { do, label, costs: string, who_feels: [device_id], change?: Draft /* for cameras.change or ports.change */, method?, params?, not_before? }
```

`proven` only where one device says so itself ("the port is shut"); `points_to`
where several facts fit; `cannot_tell` names what is left. *Before* gives the
usual watts, speed and errors and the last good picture. *What changed before*
sets the last changes on camera, switch and port beside it by time, never as
"because of". The verdict is kept as a case: a week later it still says what was
known that minute. `Y` copies it as text for a ticket.

**The four lamps**

| | Good | Bad | Grey, and why |
|---|---|---|---|
| Network | it answers and its port is clean | silent, off, refused power · amber: link slower than usual, errors rising | not asked yet; we are cut off; only its recorder reaches it |
| Login | it worked, when | refused; locked | none chosen · *new*: no password yet, its own sign |
| Picture | a whole picture in the last 24 h | asked and none came; stopped | not asked in 24 h; no login |
| Recorded | the newest film is fresh, seen today | a hole since; disk; wrong login in the recorder | the recorder did not answer · nobody records it: a dash, red only where a house rule says it must be |

A camera shows its trouble once: behind the first broken lamp the others are
rings with the time they were last good. Only *Recorded* is crossed as well,
because the hole it leaves is a damage of its own.

**One cause, one alarm.** The alarm is about the highest thing that is broken
(building, uplink, switch, box, then camera) and lists the cameras under it.
When that is back and three are still silent after their usual start-up time,
those three become alarms, each with its own verdict. `alerts.raise {dedup_key:
"camera:<id>:<cause>"}`; who stands above whom is `monitor.parents.*`, and
without it "the same port above" groups. Own doings are held back:
a change, a restart, a port test or a window keeps its cameras quiet until
their usual start-up time has passed.

**Announced by cause as well**, on the screen and to a screen reader: "ATTIC-B
without power: 8 pictures dark", one line in two seconds at most, never a line a
camera.

### What helps

Each verdict brings its remedies, cheapest first, with what each costs and who
else feels it. What cannot work is one sentence below them.

| Remedy | Offered when | Is | It worked when |
|---|---|---|---|
| Wait | it is starting, about 55 s | – | it answers |
| Try the login again | refused, not locked: one of n tries | use | signed in |
| Take in its new address | same serial number and MAC elsewhere | an edit here | it answers there |
| Give it its address back | at the factory address, same serial number | change | same serial number at the right address |
| Restart the camera | it answers and takes a login, but the picture or a service is broken | change | the link of its port went down and came back, or its answers stopped and returned; then its stream began anew with a whole picture. No make publishes a running time, so none is asked |
| Port off and on | read switch, exact port, this port gives it its power, the camera does not answer, and no change touches it or did in the last 30 minutes | change to the **switch** | link, watts, answer, picture |
| The box's power off and on | the box is fed by a port or a socket that can be switched; everybody behind it is named first | change to that switch or socket | all are back, counted |
| Open the port again | shut by hand or stopped by the switch, with who and when | change to the switch | link |
| Free watts | power refused | change to the switch | power is given |
| Tell the recorder | it holds an old address or password | change to the recorder, or a step for a person | the recorder has it and the newest film is fresh |
| Set the clock | wrong clock | change | read again |
| Somebody goes | everything else | the visit sheet | the camera answers |

**Never offered**: a restart at a port of an unmanaged switch; switching the
port *above* a box that has its own supply (it cuts everybody behind it off and
restarts nobody); anything but waiting on a locked camera; a factory reset.
**While its firmware may be being written nothing cuts its power**: during a
firmware change, after a failed or unknown one, and as long as its profile's
longest `takes_min` plus its start-up time last, every remedy that would is
missing, and in its place stands "Do not switch it off". Where a person switches
a port by hand that carries a camera that is silent for less than that, the
dialog says: "If its firmware is being written right now, this destroys it."

* **A restart is one dialog**, and the dialog is the plan: "Restart Camera 14,
  Gate 3? About 55 s without picture; NVR-1 will have a hole of about a minute.
  It is the only camera on the gate. Afterwards: same serial number, new
  picture, recording again. [Restart now] [Tonight at 02:00]". Planned, hashed,
  approved by that press, sent, proven, written down: no side door.
* **A standing permission** ("if it hangs, switch its port once") comes last
  (S31); until then the alarm offers the restart as one press. It is one
  approved plan for one port of one read switch, by somebody who may approve,
  for 30 days at most. The change engine keeps the rule and asks it each time.
  It runs only when this port gives this very camera its power, one MAC was ever
  seen there, the port carries no traffic, nothing around it is silent, no
  window is open, no change touched the camera in the last 30 minutes, and it
  has been silent for longer than the longest write its profile knows plus its
  start-up (about 20 minutes for most). At most twice a day; a third time, a
  failed proof, another MAC, another switch at the other end or the last day end
  it and raise an alarm. Off by default, listed on one page with all it did,
  never for *hands off*, and not to be had where the vault needs a person to
  open it after a restart.
* **The visit sheet**: what is broken and why it is believed; building, floor,
  closet, box, port, photo; what to bring; what to try, in order; what Nocturne
  will see at once when it worked. Several in one building are one sheet in
  walking order, a ticket of Places where there are tickets.

### A port's power, on any switch (contract, in `nocturne-changes`)

The one remedy that needs no login on the camera. It is the operation
`Intent::Port {interface, do: 'power_cycle'|'bounce'}` of `spec-physical.md` ("A
port's settings, power and fibre"; its `blink` and `cable_test` are not
repeated here), and it lives in one folder, `crates/nocturne-changes/src/port/`,
begun by whichever of S29 and Places' D15 comes first; the other adds its kinds
and changes none. The pause is five seconds for `bounce`, ten for
`power_cycle`, in both documents.
The commands come from `operations:` of the switch's profile. **A switch without
them is told over SNMP**, and that way is specified here:

| `do` | The one object written | Off · on |
|---|---|---|
| `power_cycle` | `pethPsePortAdminEnable`, 1.3.6.1.2.1.105.1.1.1.3.`<group>`.`<port>` | 2 · 1 |
| `bounce` | `ifAdminStatus`, 1.3.6.1.2.1.2.2.1.7.`<ifIndex>` | 2 · 1 |

One function of the core writes them, takes nothing but these two and these two
values, and is reached only by the change engine. A maker whose own table has
the switch names its column in the profile (`snmp.poe[].admin: {oid, enabled: 1,
disabled: 2}`, the numbers that maker uses); that is the third and last kind of
object it takes. The row is the one the reading of port power has tied to this
interface (`PoePort.row {group, port}`); a port it could not tie is not offered.
The table is read once more right before the first write, and the step stops
when row and interface no longer belong together.

* **A login that may write** is a vault entry of its own, chosen by a person for
  this switch and used for nothing else (`changes.port_login`, asked for on the
  page of the port and in the plan that needs it, named in the vault's list of
  what uses a login); v3 with encryption stands first, and of a 2c word the plan
  says "readable on the wire".
* **Refused while planning**, each with its sentence: an uplink; a neighbour
  that is a network device; a port with a second MAC, unless that is a box which
  gets its power there (then everybody behind it is listed and the words are
  typed); a port that `ports.leads` or a person keeps off; our own way to that
  switch; no login that may write.
* **Order.** The step stands in the journal · state, MACs and neighbours are
  read again and are those of the plan · *on* is written while it still is on: a
  switch that refuses this has refused before anything went dark · *off*, read
  back · the pause · *on*, sent until it is read back · proof: power, link,
  the same MAC, and the thing answers within its usual start-up time.
* **The way back is *on*, and it is sent as soon as the vault is open**: after a
  crash it is the first thing sent at the next start, before any question. Where
  the vault opens by itself that needs nobody. Where a person must unlock it,
  the page that asks for the master password says first what waits: "Port 7 of
  SW-B2 is still switched off, since 17:05". The plan says all this beforehand:
  "If this computer dies in these ten seconds, port 7 stays dark until Nocturne
  runs again **and somebody has unlocked it**". Most switches forget what was
  not saved, and nothing is saved here; the plan says what the profile knows of
  that: "one that restarts meanwhile comes up as it was stored", or "not known
  for this make".

Unverified until recorded on a switch of that make, and agreed to as such by
make and operation.

### Watched all day

| Asked | How often | Of 200 cameras |
|---|---|---|
| does it answer | 60 s, by the monitor | 3.3 a second |
| what the recorder says of all channels, disks | 1 min; 5 min; not asked where the make pushes it | one question a recorder |
| clocks | 1 h, without a login where it can | 3 a minute |
| a whole picture (`picture_proof`) | nightly; one, not kept | 200 a night |
| readings, settings copy | 12 h; nightly | 1 at a time a device |
| switch tables, ports, power | as Places and the monitor do | – |

**Is it recorded?** Every night, camera by camera, **against the recorder's own
plan** (`record.mode`, `record.week`): *as planned, always*: without a hole, or
with holes, each with the network's story · *on movement*: "41 pieces, the last
05:12; whether something is missing nobody can say" · nothing although planned ·
the plan was not read: "cannot say" · could not ask. It also opens five seconds
of each and counts whole pictures, because a list of files is not yet film. In
the morning one line: "38 of 40 recorded yesterday as planned; 22 has a hole
03:10 to 03:14 (SW-CORE restarted); 31: NVR-2 could not be asked." How far back
each recorder reaches is read once a night, against the days that were promised,
with the trend: "NVR-1: 22 days, promised 30; it was 31 in March". The hour that
vanishes next stands on the line, and a mark, a case or a stretch in its way
warns three days ahead.

**A recorder is broken.** *Record here meanwhile* (`cameras.bridge.*`): its
cameras' light or full stream is kept on this machine, for seven days at most
and up to a size, and both are said before, with what it takes from the network
and the disk. It wants a reason, keeps no sound where listening is not allowed,
and is the first to stop when room runs out. It asks the cameras directly, one
connection each, shared with whoever looks. It ends by itself when time or room
is over, or ten minutes after the recorder has fresh film of all of them again.
As long as it runs every page says so: "Recording 14 cameras of NVR-1 here since
09:12, begun by Sara · 61 of 200 GB · until Friday 09:12 · missed 22:10 to
22:14, this computer slept". Looking back finds its film like that of a
recorder, under its own name; what it missed is a hole with a cause. It is never
called a recorder.

## Setting up

### Where the line is

**What is still true after the camera was switched off and on is
configuration.** It goes through plan, approval, copy, sending, proof and way
back, and so does everything that interrupts recording. The rest is *use*:
allowed to whoever has the right, logged, never planned.

| Use: goes directly | Use that asks each time | A change |
|---|---|---|
| look, listen, a still, look back, keep, copy | speak; lamp, siren, wiper, relay, 60 s at most; the relay and the siren with a typed reason | every setting: names, texts, picture, streams, time, network, services, accounts, detection, recording, the recorder's list |
| move, zoom, focus, go to a preset | | save, rename or remove a preset; restart (one press: the dialog is the plan) |
| read any setting; wait for events | | defaults, factory state, firmware, formatting a card |

The class stands beside each request in the profile, and beside each operation
of the open standard in the engine; three purposes of `connect::api` enforce it.
A test sends every request of every shipped file and every operation of the
standard through the two wrong doors and expects a refusal with its name.

**One camera, one dialog.** A change of one camera that is low or medium and
hits nothing protected is one dialog, and the dialog is the plan: what changes,
who feels it, the way back, [Do it] [Tonight]. It has the same hash, steps,
proof and record as every other; the press is the approval, by somebody who may
approve. What is protected, critical or for many goes the long way.

**Trying a value.** Dragging a slider sends nothing. *Try* sends this one value
as such a small plan and puts the picture before and after side by side; *Back*
writes the old value as the next one; who leaves is asked *Keep or back?* Where
that is too slow for finding a value by eye, one approved plan names the picture
settings, their limits and ten minutes; inside it values go out as they are
tried, and the old ones return by themselves unless somebody presses *Keep*.

### A typed change (contract, in `nocturne-changes`)

A caller names **what**, never **how**: no request, no maker's word, no path.

```rust
Intent::Settings { set: Vec<Set>, expect: Expect }
Intent::Operate  { operation, args, expect: Expect }          // an operation of the closed list that has no intent of its own
Intent::Login    { credential_id, … }  Intent::Restart { … }  // those of spec-completion.md; on a device with `api` they are carried out by the profile's `ways`
Set    { property, channel?, picture_set?, value }            // never a password: that is `Login`, and names only its entry in the vault
Expect { serial?, mac? }                                      // who must answer at that address when we send; `serial` is required for address, password, firmware and
                                                              // both resets, and a plan without it is refused
Plan  += properties: [{ property, channel?, from: Said, to, effect?, near_ok: bool }], steps: [{ n, on: device_id, text, way, proof, way_back }],
         who_feels: [{ device_id, text }], by_hand: [{ n, text, open?: url, green_when }], no_way_back?: string, needs_consent?: [{ profile, operation }]
```

**One type for an operation.** What a profile's `operations:` hold, `commands`
for a command line or `ways` for an interface, is one Rust type, owned by
`nocturne-changes` and written by the delivery of `spec-completion.md` that
comes first. What is common to typed changes (properties, steps, consent by
operation, one typed line for a batch, stages) belongs to S14 and carries these
names; the radio links keep their own types until they want to change over.

* **What a person reads** is a short table, property, now, then, never requests:
  "Light picture · H.265, 704×480, 25/s → **H.264**, 704×480, 12/s · the picture
  stops for some seconds". Below it, always in this order: who else feels it ·
  what cannot be taken back · what a person does by hand · the requests as they
  will be sent, folded, secrets shown as the name of the vault entry. For many
  cameras a row a camera and a column a setting, equal columns folded: "Time
  source: 192.0.2.5 on all 200".
* **Planning reads the device**, takes its limits from it, refuses with the
  property's name and what is possible, and leaves out what is already so.
* **The hash** binds device, serial number, MAC, profile with its version, HTTPS
  or HTTP, the properties with the values read, the rendered requests, the vault
  entries with their versions, and a firmware file's SHA-256. It covers only the
  settings concerned: a new event voids nothing, a changed time source does.
  Just before sending all of it is read again; a difference stops this camera:
  "changed since the plan".
* **An object that is written whole** (one make takes its settings only so) is
  read right before the write and lives in the memory of that one step: the
  field that changes is changed, everything else goes back as it came, its
  secrets with it, and it is dropped. Plan, hash, copy and log see the cleaned
  one.
* **Every device a step touches is taken**, not only those the change is for:
  recorders and switches in `steps[].on` belong to the change from its start to
  its end, and a second change that needs one of them is refused with the name
  of the first.
* **A write is sent once.** An answer that is empty, broken or missing is
  *unknown*, and reading decides. *Written, works after a restart* is a word of
  its own, for ports and what else needs one: then the restart is a step of the
  same plan, said beforehand, and the proof comes after it.
* **The copy** is the settings copy, cleaned of secrets and sorted, as kind
  `settings`. The maker's own export file is full of passwords and cannot be
  read here: fetched and kept in the vault's class only where a profile knows
  how, never the only copy.
* **There is no dead-man switch in a camera.** Nobody inside it takes a wrong
  address back. A plan that can cut it off says so in its first line.
* **One raw setting**, for whoever knows a maker's table by heart: its own page,
  one camera, a document and a key of `api.store`, always high, read before and
  after; never one known by name only, never one on the secret list.

**Each setting** ● through the maker's own interface, with the open standard
behind it where that has one · ○ by the open standard only (on Dahua and
Hikvision that needs a login of the standard's own list) · – no published way: a
step by hand, or "not on this device". D Dahua, U Uniview, H Hikvision, O any
other. Every row is read back before it counts as done; from top to
bottom it is also the order inside one plan.

| Setting | D U H O | Level | Meanwhile | Also looked at | Way back |
|---|---|---|---|---|---|
| name of the device · of the channel | ● ○ ● ○ · ● ● ○ ○ | low | – | a fresh still for the eye | old text |
| texts on the picture: name, clock · own lines | ● ● ○ ○ · ● ● ○ ○ | low | – | the same | old text and place |
| time source, zone, summer rule | ● ● ● ○ | low; a step over a minute medium | a clock that jumps leaves a hole or a double stretch in the film | the clock after a minute and after an hour | old values |
| the clock itself | ● ● ● ○ | as above | as above | within 3 s | none needed |
| brightness, contrast, sharpness, backlight | ● ● ○ ○ | low | – | before and after, side by side | old values |
| day and night · its hours, by the clock · lamps · white balance, sets, mains frequency | ● ● ● ○ · ● – – – · ● ● – – · ● – – – | low | – | the picture after dark becomes an open point | old values |
| turned, mirrored | ● ● ○ ○ | medium | may restart | a fresh still; masks and drawn areas are listed to be looked at again | old value |
| privacy masks | ● ○ ○ ○ | medium; one removed or smaller is high | – | drawn over a fresh still, a person ticks | old rectangles |
| motion, covered · its hours · people and vehicles | ● ● ● – · ● ● – – · ● – – – | medium | – | an event within a day | old area and numbers |
| presets | ● ○ ○ ○ | low; one overwritten is named | the dome moves | the list | the old position where the camera tells it; else none |
| full and light stream · third · smart coding | ● ● ● ○ · ● ● ● – · ● ● – – | medium | the picture stops for seconds, some restart | the stream itself has this codec, size and rate; the recorder has the channel; this computer can show it | old values, by itself if no picture comes |
| what is recorded · in which hours (Uniview: on its recorder) | ● – – – · ● ● – – | medium; recording less is high and *evidence* | – | the newest film an hour later | old plan |
| how long it is kept | on a Dahua recorder ●, else – | high, *evidence* when shorter | – | days in reach the next day | old number; what was erased is gone |
| cloud, phone app, UPnP, SSH, safe sign-in, ONVIF sign-in · found by the standard's search | ● – – – · ○ ○ ○ ○ | medium; stricter or off is high | – | answers from here, yes or no | old value, over a way still open |
| lock after wrong tries · weekly restart | ● – ● – · ● – – – | medium | – | – | old numbers |
| accounts | ● ● ○ ○ | high | – | the new one signs in once | remove it; one removed comes back only with a new password |
| ports · allowed addresses | ● ○ ● ○ · ● ○ ○ ○ | high, *own path* | cut off; ports work after a restart | this computer and every recorder still get in, under the address the camera itself names for our session (`sessions`); one that is not known: refused | old values over the new way |
| **password** · the ONVIF list's own | ● ● – ○ · ● ○ ○ ○ | high, *recorded by* | – | "A password" | the same |
| **address** | ● ● ● ○ | high, *own path*, *recorded by* | cut off | "An address" | the same |
| recorder: add or remove a camera · its password there | ● – – – · – | high, *recorded by*; removing also *evidence* | – | the recorder says *here*, its newest film is fresh, all other channels are as before | the old entry; needs the camera's password in the vault |
| restart | ● ● ● ○ | low for one, medium for many | dark for its start-up time | same serial number, picture, clock | not needed |
| firmware | ● ● ● ○ | critical | dark for ten minutes; nothing cuts its power for `takes_min` and its start-up | the new version, read after the restart | none, said before |
| defaults · factory state | ● ○ ● ○ | high · critical | dark | the settings read before are put back · it is found again as new | the copy · none |
| a film locked on the recorder · freed again | – – – – | low · high, *evidence* | – | the recorder's own list says so | the other word |
| format a card | ● – – – | critical, *evidence* | – | empty, and recording | none |

**Protected** (`protected_hits`): admin right and typed words whatever the
level. `recorded_by`: a recorder uses the address or login being changed ("NVR-1
channel 14 will lose it", with what is done about it) · `own_path`: we may not
get in afterwards · `evidence`: recordings go, or go sooner; how much, from when
to when · `hands_off`: the camera's own mark, who wrote it and why ·
`last_admin`: nobody could administer it afterwards, which is refused. The
engine asks this feature by name while it plans, `cameras.guards {device_ids,
properties} → [{device_id, hit, text}]`; no answer is a hit too: "it could not
be checked whether a recorder uses this".

### An address

The dangerous one: a mistake is a ladder. The same procedure for one and for two
hundred.

1. **Before**: serial number, MAC, port, present network values.
   * *Refused*: the network's own, the broadcast's, the gateway's and this
     computer's address; one twice in the batch, in the inventory, reserved
     (`ipam.search`), in a router's ARP, answering an echo or a maker's search;
     one inside a range that is given out by lease, unless it is reserved there.
   * *Listed as taken*: an address last held by something that is dark now.
   * What is left is "not in use as far as can be seen", with what was asked. A
     run of free ones comes from `ipam.next_address {prefix_id, count}`.
   * It fits the network of the port the camera is on, else: "it will answer
     only when port 7 is moved to VLAN 20", offered as the next change.
   * **Can this computer reach it afterwards?** If not, the plan is refused; or,
     with typed words, proven by others: the switch (its MAC on its port) and
     the recorder that has it again.
2. **Order**: everything else first, the address last and alone. The first
   camera of each target network always goes alone and has to answer there
   before the next is sent, however well its model is known. The exception:
   cameras that share one address get their own first, one at a time.
3. **At a shared address** nobody can say whom the next packet reaches. So the
   serial number is read and the address written **over one and the same
   connection**. Where a make hangs up after each answer it is written only
   while the switch shows exactly one MAC for that address (the other ports get
   their power back afterwards), or while one camera is plugged in at a time;
   the page says which of the two and counts along.
4. **Send** once. By the open standard gateway and address are two writes; their
   order is the engine's ("A make is a file"), and the gateway is read back
   before the address goes. Where neither order can work from here the plan is
   refused: "only from a computer in that network". Silence means *unknown*,
   never *failed*.
5. **Look** for three minutes: at the new address, by the makers' search and the
   standard's, at the old one, at the factory one, by its MAC on the port.

| Found | Means | Then |
|---|---|---|
| new address, same serial number | done | the inventory's address and IPAM follow, the recorder is told or listed |
| old address, same serial number | it kept the old one | *back as before*; no second try by itself |
| another address, same serial number | a lease, or an address it made up | shown, with a button to use it |
| new address, **another** serial number | somebody else is there | nothing is sent to that device; stop |
| nowhere | **lost** | the batch stops: "Camera 72: SW-C1 port 7, Building C. Last seen 14:02:11 at 192.168.1.108. The switch still hears its MAC", and what to do on the spot |

The way back is the old values, written where the camera now is. Two that swap
go over a free third address. *By DHCP* is offered after the lease server holds
its reservation. A new network is port, camera and recorder in step; behind an
unmanaged switch everything on it moves, and the plan names it all.

### A password

1. **Who else signs in with it?** Recorders that hold this camera, programs in
   its list of connected users, other cameras with the same vault entry. Each is
   a line in the plan, and the first line of every such plan is ticked
   beforehand: ***Give each recorder and Nocturne an account of its own
   first***. That is done once; from then on a new administrator's password
   locks nobody out.
2. **While a recorder signs in with the very login being changed and no request
   for its side is published, the plan is not made.** First the accounts, then
   the password. Typed words override that for one camera at a time and never in
   a batch; the next camera then waits until the recorder has the one before
   again, and nothing runs at night while steps by hand are open. For a Dahua
   recorder there is a third way, offered with its doubt: take the channel out
   and add it again with the new login, one channel first, its name, its
   recording plan and its film compared afterwards, because nobody publishes
   whether its recordings stay (*evidence*).
3. The new one exists in the vault **before** anything is sent, typed twice or
   made inside the maker's rule (length, kinds, forbidden signs), of signs that
   need no escaping. One for all or one each; where it travels readable, one
   each is what a batch proposes, because whoever hears one hears no other.
4. The old one is proven with one read; refused is stop. HTTPS where the camera
   has it; where not, the plan says "readable on the wire", also where the maker
   encrypts it with a key that came over the same open line.
5. Sent once. The new one is tried once on the maker's own way, and once for the
   open standard where a login for that had been chosen; else "ONVIF not asked:
   it has accounts of its own here". A refusal there is a line, "ONVIF still has
   the old one", and no reason to try again.
6. Refused on the first way: the old one is tried once. It works: *back as
   before*. Neither works: stop, **both are kept**, "Login unknown since 14:02:
   one of two", and nothing automatic signs in there until a person decides.
7. The recorders get it in the same change where a request is published; else as
   a numbered step by hand that turns green when the recorder has the camera
   again, with how many seconds there are before its old tries lock the account.
8. Only then does the inventory point to the new entry. The old one stays 30
   days. Until the change has ended neither can be removed from the vault.

**Forgotten**: the page names the maker's own ways in steps (`forgot`), shows
the serial number and the date the camera believes it is, and which recorder
still gets in. No way around a password is ever tried.

### The first password

Dahua and Uniview publish no request for it; Hikvision describes one, and nobody
here has seen it work. So for every make the plan's first step is a person's,
and Nocturne does everything around it: it opens the page, watches the maker's
search turn from *no password yet* to *set up*, signs in once with the entry
chosen for it, and goes on by itself.

| Way, in the order offered | When | By hand |
|---|---|---|
| its recorder | the camera hangs on a port of a recorder that gives new cameras its own password by itself (Dahua calls it Plug and Play) | once for all of them |
| `page`, the camera's own | always | three presses a camera, "+3 each" in every count: 180 for sixty |
| the maker's tool | many at once and no such recorder | once for all, in another program; the page says so without shame |
| `printed` | the manual prints a factory login. A person marks the boxes as new and types it; one try on each of these and nowhere else; the first thing sent is the new password. The program does not hold it | once |
| `request` | locked (S30) | none |

**`request` stays locked** until somebody has recorded the first set-up of one
camera of his own, with a password he throws away, and what we send was proven
byte by byte against that recording; where the maker describes the exchange, one
camera on which it worked is enough. Then it is one more step of the plan, for
that make and firmware. Nothing of it is written from guesses, and no way that
was found by taking a maker's program apart is ever used.

### Many at once

* **Prepared as a table** (`cameras.setup.*`, `cameras.change`): pasted, filled
  down, patterns, undo; red cells say why; no plan while one is red. *Rehearse*
  does everything but send: reach, sign in, read, limits, recorders, addresses.
* **Every model earns its batch.** The first of each model and firmware goes
  alone; when it took the setting and shows a picture its group goes on, three,
  ten, then eight at a time. *Worked here* skips that round next time, but never
  for an address in a network not yet used, a login or a firmware file. Never
  two at once on one recorder, never two neighbours, at most a third of a
  building or box: no place is blind on both sides.
* **One login over many** is tried on two cameras alone first. If both refuse it
  the batch stops there and asks, because the next thirty would lock thirty
  accounts.
* **Consent is narrow**: a list "Uniview cameras: time, names, streams", given
  by whom and when. Opening cameras opens no switch.
* **One typed line for one operation**: `change 200 addresses`. A mixed change
  keeps the names. What has no way back is a change of its own.
* **It stops itself**: at the first *lost* or *needs a hand*; when one in ten or
  three in a row failed; when two cameras refuse one login; when a recorder
  stops answering; at the end of its window. A value a model refuses is not sent
  to the others of that model.
* **Approve by day, run at night**: `changes.apply {id, at, until}`; each camera
  is compared with its plan again just before. Not where the vault waits for a
  person after a restart: a computer that restarts at two in the morning would
  leave cameras half way. There it says so and offers the hours in which
  somebody is here; the same holds for every step that goes on until it is told
  to stop.

**No row can half fail.** Before a byte leaves, the step stands in the journal,
`change_steps {change_id, device_id, n, on_device, state:
planned|sending|answered|unknown|proven|refused|undoing|undone|undo_failed|already,
tries, at, saw}`, committed. What happened is decided by reading the camera,
never by its answer. A write is repeated only after a read proved it had no
effect. So a row ends as exactly one of: *done* · *done, near value* ("asked
4096, it took 3072": rates and picture values only) · *written, works after a
restart* (only where the person left the restart out) · *already so* · *back as
before* · *needs a hand* · *lost* · *not started*; the counts always add up,
also after a power cut: at the next start the change is *interrupted*, every
camera that was in flight is looked at first, and a person chooses *Go on*, *Put
the 42 back* or *Leave it*. Afterwards there is no "some failed" but 193 done, 4
back as before, 2 login refused, 1 not reachable, each with its cause and place,
and [Again for these 7].

### The set-up list

One job with an end: *these cameras, there, by then*. Rows a person fills once,
boxes tied to rows, lamps that turn green by proof and never by a click. It can
be left on Tuesday and gone on with on Thursday by somebody else. It proves
before it can write: the lamps work while the settings are still made with the
makers' tools.

* **Start** with five questions: which cameras (new, already there, a
  replacement) · which addresses (a free run from IPAM, typed, DHCP) · which
  logins · which template · which recorder. Then **a look at the bench**: has
  this computer an address where new cameras answer (else the exact line for
  this system to add a second one, and *Lend it*, both as
  `discovery.lend_address` of `spec-identify.md` does it: with a yes, for
  minutes, written down, taken back), is the time server there, is there a lease
  server, enough watts for so many at once. Nothing blocks; each line says what
  will not work without it.
* **Six ways to tie a box to a row**, always by serial number and MAC: *next one
  plugged in* (spoken: "Camera 7, loading dock") · *the label*, scanned · *bench
  port*: port 1 is row 1, where the bench switch can be read · *any order* for
  equal models, the label says which it became · *paste* from the delivery note
  · *by hand*. Two that appear within seconds are not guessed.
* **Nine lamps** for each row, and one sentence with one button, the next thing:

| Lamp | Green when | Amber when |
|---|---|---|
| Seen | the box announced itself or answered | not for ten minutes; another model than planned |
| Password | it says it has one, or a login works | *no password yet*: the ways that exist here |
| Login | the set-up login worked, once | refused: another, or wait until 10:42 |
| Address | the right box answers at the wanted one | it *says* so on the bench; to be proven on site |
| Name | device, picture and channel read back | a character it does not take |
| Settings | nothing differs from the template but named exceptions | "2 values it does not have"; written, works after a restart |
| Place | seen behind the planned switch, or written | elsewhere; swapped with row 9; port to be named |
| Recorder | the recorder says *here* and holds film of the last ten minutes | channel taken; wrong login there; records nothing |
| Checked | a person looked and said it shows what it should | – |

* **On site**, as each camera is plugged in: said aloud and on every screen, its
  place compared with the plan, its recorder looked at; on the phone its
  picture, a sharpness bar with the best value reached, what it should see, and
  one large **Looks right**, which keeps today's still as its reference.
* **Closing** asks for what is left and writes one report: rows, pictures,
  serial numbers, MACs, places, addresses, who did what. Labels and the sheet
  for the electrician print from it; no password is on either.

### A new box for an old camera

"A new camera is behind SW-B1 Gi1/0/5 since 12:04, and Camera 14 is silent since
11:51. Is it the new 14?" *Yes* makes one plan from the last settings copy:
address, name, texts, time, streams, picture, detection, services, logins,
recorder channel; what the new model does not have is listed, not dropped in
silence. **Not carried over**: privacy masks and motion areas (they must be
looked at in the new picture), focus. Number, name, place, port, views, marks,
rules and film stay with the camera; the old serial number goes to `before`. Two
that hang in each other's place: exchange the boxes here (nothing is sent), or
exchange the settings (a plan).

### Templates, house rules, copies

* **A template** is a set of properties by name, made from a good camera or by
  hand, for a purpose (entrance, corridor, yard), with its cost beside it ("+200
  kbit/s, 2 GB a day"). It never holds address, password, name, masks, motion
  areas; the page lists them as not part of it.
* **House rules** say what *right* is here: time source, zone, light picture in
  H.264, name and time on the picture, cloud and UPnP off, lock after five
  tries, recorded by somebody, days kept. Limited to a building, make or tag.
  Differences are counted by rule, each count one button from a change; nothing
  repairs itself; a camera can be excused with a reason and an end.
* **Copies** nightly and before every change, only when something changed,
  compared in words: "light picture 704×480 → 352×288; motion switched off".
  Beside it who did it: a change of ours, or "**not by Nocturne**" with the
  camera's own log lines of that hour where it has a log. Restoring picks
  settings and makes a change; a copy can be put on a successor of another make
  as far as the common words reach.

### The other hard ones

* **Firmware**: the maker's file from a person's disk, kept by SHA-256 on a
  shelf that both the change engine and this feature know, and **with a note
  that says who wrote which models, regions and hardware versions it fits, and
  from where**. An empty note is refused. The plan puts note and camera side by
  side: "Sara, 3 March: fits IPC-A, region 'EU' · the camera says IPC-A,
  hardware 1.0". The first of each model goes alone, however often another file
  worked here, then ten minutes of watching; never two on one box, never while
  its recorder copies; settings compared before and after. *Done* is the new
  version read after the restart; a make that says "ask me again" is asked
  again, one that says "this one or a newer one is on it" is *already so*. While
  it runs, and after a failed or unknown one, the page says **"Do not switch it
  off"** and nothing of ours does. Way back: *none*, above the button.
* **Recorder**: *join* is a table camera → recorder → free channel, with an
  account of the recorder's own in the camera, and with the way it will be
  asked: a camera of the recorder's own make by that maker's port, any other by
  the open standard. Proven in three steps: all other channels as before, the
  new one *here* within two minutes, film ten minutes later. *Leave* says
  whether anybody else records it, and "not known whether its recordings stay";
  just before, address and serial number are read back under exactly the number
  that will be sent, and a number that means *all of them* is never sent. *Move*
  joins there, proves film there, and only then leaves here; looking back goes
  on asking the old recorder for the old days. Where a make publishes no request
  (Uniview's and Hikvision's recorders) the page is one click away, the login
  prepared, the order given, and the same three proofs.
* **What does it cost?** (`cameras.cost`, on every plan that touches streams or
  recording, and as a page): Mbit/s for each uplink, days of recording before
  and after, disk for so many cameras and days, watts by day and night. Measured
  rates where there are any, else the set ones, and it says which.

## Methods, events, settings (contract)

A list takes `limit` (200, at most 1,000) and `cursor` and answers `{rows,
total, next?, reading?, left_out?}`: `reading` names the sources that were not
reached and since when, `left_out` what this person may not see. **Every row
that names a camera carries `where: Short`**, the line of `place/line.rs`;
whoever has no `see` gets building and floor in it and nothing of the network.
A file comes in as `text`, as `path` on the desktop, or in pieces (`Piece`);
until the last one is here the answer is `{want: offset}`. A `job_id`
belongs to `jobs.*`; one row a device, at most eight at a time, one at a time a
recorder. Times are ms. Unknown is `null` with a word beside it, never 0. **R**
is the right of `spec-people.md` (`watch`, `back`, `copy`, `steer` stand for
`cameras.watch` and so on); a `*` puts the method on the assistant's list, `?`
only after it has asked the person, everything else is on its "never" list.
**Reach** as there. **D**: delivery. Until People is there everybody at this
computer, or with the server's token, may do all of it.

```ts
Row { device_id, name, number?, kind, state, maker?, model?, address?, looks_at?, channels: int, tags, shows?, hands_off?: bool, through?,
    rev, also?, serial?, mac?, written?: ['maker'|'model'|'serial'|'mac'] /* these only stand on a list */, at? /* last answer */, says /* "Silent, last answer 17:42" */,
    word /* "The sentence" */, since?, sentence: string, tone,
    lamps?: { network: Lamp, login: Lamp, picture: Lamp, recorded: Lamp },       // from S8b on; before it there is no such column, and no grey one in its place
    where: Short & { building?: { ref?, name, sure }, floor?, switch?: { device_id, name, port? }, box?: { device_id, name, port? }, at?, moved?: { from, at }, offers?: [Offer] },
    recorders?: [{ recorder_id, name, channel, state }], still?: { channel, at }, clock_off_ms?, differs?: int }
Short { line, word, exact: bool, under? }                                     // "SW-B2 port 7 · Building B, first floor"; `under`: the same below a heading that names the building and the switch, "port 7"
Lamp { tone: 'ok'|'warn'|'bad'|'unknown'|'behind', word, at?, why? }          // 'behind': it lies behind an earlier broken lamp
Offer { label, does: { method, params } | { go: path }, beside?, costs?, needs?: right, why_not? }   // a button: what it says and what it calls. It does nothing before the press. `beside`: its short name in a list, where it stands beside the line and is one press
Piece { name, offset, data /* base64, 1 MiB at most, in order */, last: bool }
LoginState { device_id, credential_id, list: 'device'|'onvif', word: 'worked'|'refused'|'locked'|'refused_or_locked'|'not_tried', at, tries, tries_left?, locked_until?, lock_from: 'device'|'assumed', .. }   // all of it in `features/sign-in.md`; what nobody knows is null
// looking
View { id, name, shared, rev, layout: "1"|"4"|"6"|"8"|"9"|"16"|"25"|"36"|"64"|{cols, rows, areas}, tiles: [Tile], tour?: { every_s, pages: [view_id | [Tile]], when?: Week }, start?: bool }
Tile { at, lens? | lenses?: [Lens] /* in turn */, every_s?, does?: 'alarm'|'fills_itself', quality?, cut?: [x, y, w, h], turn?: 0|90|180|270, look?: { brightness, contrast, saturation } /* this window only */ }
Week { days: [{ day: 0..7 /* 7: holidays */, from: "18:00", to: "07:00" }] }
Span { from, to, kinds: ['always'|'motion'|'alarm'|'by_hand'|string] }
Clip { id, device_id, channel, name, where: Short /* then */, from, to?, state: 'growing'|'kept'|'failed', why?, bytes, codec, sound: bool, by, reason?, note?, goes_at? /* none: kept without an end */, no_end_why? }
Mark { id, device_id, channel, at, until?, text, by }
Case { id, number, title, state: 'open'|'closed', items: [{ kind: 'clip'|'still'|'span'|'event'|'test', ref, note?, at }], by, at, goes_at?, no_end_why?, ticket? }
Copy { id, state: 'waiting'|'running'|'done'|'failed'|'cancelled', done, of, files: [{ name, bytes, sha256 }], holes: [{ lens, from, to, why }], sound: bool, for_whom, why, by, at, goes_at }
DiskUse { folder, bytes, files, oldest_at?, largest?: { name, bytes }, limit: { gb?, days? }, goes_next: [{ name, at }], no_end: [{ ref, by, why }] }
Watched { at, until?, who, from, device_id, channel, where: Short, what, reason?, case? }
// what happens
Rule { id, rev, name, on: bool, lenses? | place?, kinds: [event], when?: Week, armed?: ['open'|'night'|'closed'|string], do: [{ do: 'alarm_tile'|'inbox'|'message'|'clip'|'still'|'sound'|'preset'|'lamp'|'siren', args }], pause_s, by, last_at?, times_today }
Arming { place?, state, until?, by, at, week?: [Week & { state }], sunset?: bool }
// setting up
Draft { title, targets: [{ device_id, set?: [Set], do?: [{ operation, args }] }] } | { title, device_id, interface, do: 'bounce'|'power_cycle' }     // the first is for cameras.change, the second for changes.create
SetupList { id, rev, title, kind: 'new'|'present'|'replace', until?, addresses: { prefix_id?, first?, how: 'run'|'typed'|'dhcp' }, credential_id?, changes_credential_id?, template?, recorder_id?, bench?: { switch_id, ports: [interface] },
    look: [{ text, word: 'fine'|'missing'|'cannot_say', without?, fix?: Offer }], rows: [SetupRow], counts: { <lamp>: { green, amber, grey } }, closed?: { at, by } }
SetupRow { id, rev, n, name?, number?, model?, place?, switch?: { device_id, port? }, address?, recorder?: { device_id, channel? }, template?, tied?: { ref, serial?, mac?, how: 'next'|'label'|'bench_port'|'any'|'paste'|'by_hand', at, by },
    device_id?, lamps: [{ lamp, tone, word, at? }], next?: { sentence, offer?: Offer }, left_out?: why, change_ids: [id] }
Template { id, rev, name, for, settings: [Set], costs: { kbps, gb_a_day }, used_by: int }
// keeping it so
Firmware { sha256, name, bytes, version?, fits: { models: [string], regions?: [string], hardware?: [string] }, said_by, from /* where the file is from */, at, worked: [{ model, count, last_at }] }     // an empty `models` is refused
HouseRule { id, rev, property, field?, is? | not? | between?, in?: { place?, maker?, tag? }, on: bool, excused: [{ device_id, why, until?, by }] }
Round { id, rev, name, lenses, when?: Week, last?: { at, by, fine: int, needs_a_visit: int } }
Standing { id, change_id, switch: { device_id, interface }, camera: device_id, by, until, runs: [{ at, worked: bool, proof }], ended?: why }
```

| Method | Parameters → result | R | Reach | D |
|---|---|---|---|---|
| `cameras.list` | `{q?, place?, on? /* switch, box, recorder */, kind?, state?, word?, group? /* of the coverage */, lamp? /* 8b */, maker?, tag?, moved_since? /* 9a */, ids?, any? /* names, numbers, addresses as pasted */, sort?}` → rows of Row, and with the first page `{coverage: {total, placed, exact, head, text, groups: [{group, count, text, fix?}]}, facets, fits_nothing? /* of any */}`; coverage and facets count every camera, whatever is filtered | see* | narrow | 8a |
| `cameras.get` | `{device_id}` → `{camera, row, identity, where /* Places' own */, names: {device?, picture?, recorder?, port?}, readings: [{topic, word, at, value?}], lenses: [{channel, name?, streams: [{stream, codec?, width?, height?, fps?, kbps?}], can: [use]}], logins: [LoginState], clock?: {off_ms, uncertain_ms, at}, page?: {url, needs?}, profile: {id, name, maturity, worked_here: [{what, model, firmware, count, first_at, change_id}]}, may: [right]}` | see* | thing | 8a |
| `cameras.switches` | → `[{device_id, name, what: 'switch'\|'box', building, address?, cameras: int, read_at?, why?, login: bool, lab: bool}]`: what every place follows from; who fills in `building` has placed every camera | see | narrow | 8a |
| `cameras.save` | `{rows: [{device_id, rev, set}], title?}` → `{step?, rows: [{device_id, rev}], conflicts: [{device_id, field, now, by}], login_left_out, removed, kept}`; `set` takes the written fields only. A step is done whole, but for its conflicts, or not at all. `login_left_out`: a login stood in an address and was not kept | arrange | thing | 8a |
| `cameras.undo` | `{step}` → a new step, answered as `.save`; `removed` and `kept` say which added cameras went, and which stay because somebody has worked on them since. What was written goes back first, and only then is anything deleted. Passwords the step had put into the vault go too; `logins_kept` names those that stay, because something else uses them or somebody changed them. A program ended in the middle of any step puts back at its next start what was written, and an undo it carries to its end (`camera_doing`), with a line in the audit log: removed, kept, `logins_kept`. One thing that cannot be put back is logged and does not keep the rest from it. A device that was made a camera by mistake gets the role back it had, whatever it was | arrange | thing | 8a |
| `cameras.add` | `{things?: [ref], channels?: [{recorder_id, channel}], rows?: [{row?, name, kind?, address?, stream?, maker?, model?, serial?, mac?, number?, building?, hangs_on?, port?, looks_at?, tags?, notes?, credential_id?, login?}], boxes?: [{name, building?, hangs_on?, port?}], logins? /* the word of the import: the tick */, how?: 'typed'\|'import', credential_id?, site?, dry_run?}` → `{job_id}`, its result `{added, joined: [{row, device_id, by, differs: [{field, here, list}]}], refused: [{row, field?, word, why, device_id?, where?, propose?}], remarks: [{row, field, why}], boxes: [{name, rows, known, building?}], step?, logins: int}`; with `dry_run` that at once. Only the logins of cameras that are taken in go into the vault | arrange | whole | 8a |
| `cameras.import.read` | `{text \| path \| piece: Piece, columns?, take?: [line]}` → `{columns: [{heading, field?, sure, held?}], rows, problems, held?: [line], passwords: int, logins?, notice?}`: passwords in a list are dropped unless the person ticks *put them into the vault*. They wait in memory for that, for ten minutes and for one use, under the word in `logins`. What cannot be read as an address is left out and not repeated: it may be a login. In a line with blanks between its words and no headings (`Gate 3 192.0.2.14 admin secret`) what stands before the address is the name; what stands behind it is never taken for one, is counted and not shown (`held`), and becomes a note when a person says so of that line (`take`), or a login when he calls the column *Password*. Cells that say nothing (`-`, `N/A`, six bytes of zero) are empty ones. The list itself is deleted as soon as it is read, whatever came of it, and the page says so. 16 MB, 20,000 lines and 200 columns at most; more is refused with a word and not cut | arrange, logins | whole | 8a |
| `cameras.sign_in` | `{device_ids, credential_id, for: 'everyday'\|'changes'\|'onvif', reason?}` → `{job_id}`; per device `{word: 'took_it'\|'refused'\|'locked'\|'refused_or_locked'\|'not_tried', why?, tries_left?}`: one try each, two devices first and the others only when one of them took it, and the entry is set where it took it | logins | thing | 8b |
| `logins.state`, `logins.forget` | `{device_ids?}` → [LoginState and `who_else: [{from, device_id?, since}]`, that part for `logins` only]; `{device_id, unlocked?}`: tried again from now on, the count stays (`features/sign-in.md` has all of it) | see*, logins | narrow, thing | 6a |
| `logins.try`, `logins.allow` | `{device_id, credential_id? or username and password, way?, http?, port?, path?, this_one?}` → `{ended, why, way, reached, certificate, state}`: one try by hand; `{device_id, basic}`: the password itself may be sent to this device | logins | thing | 6a |
| `profiles.record` | `{device_id, topics?}` → `{job_id}`: "Record a device", a folder with questions and answers, secrets and names of accounts replaced, for a person to read before it leaves | logins | thing | 6b |
| `certificates.list`, `.refused`, `.trust`, `.forget` | as `hostkeys.*` of `spec-way-back-in.md`, by device: `{device_ids?}` → `[{device_id, port, sha256, subject, until, first_seen}]`; → `[{device_id, port, known, presented: {sha256, subject, issuer, until}, since, at}]`; `{device_id, port, sha256}`: exactly this one; `{device_id, port?}` | see; the last two logins | narrow, thing | 6a |
| `cameras.read` | `{device_ids, topics?}` → `{job_id}`; `accounts` and `sessions` only with `logins` and never for the assistant, else named in `left_out` | ask* | thing | 8b |
| `cameras.still` | `{device_id, channel?, from: 'last'\|'now', width?, reason?}` → `{type, data, at, by: 'camera'\|'recorder'\|'stream', width, height}` | watch | thing | 8b |
| `cameras.holding` | `{device_id}` → `{word, at, users: int, who?: [{name, from, device_id?, with?, since?}] /* with logins */, left_out?}` | ask* | thing | 8b |
| `cameras.words` | → `{properties: [{name, per_channel, per_set, fields: [{name, kind: 'text'\|'bool'\|'number'\|'choice'\|'time'\|'area'\|'week', unit?, min?, max?, choices?, says, also: [string]}], says, also: [string]}], operations, uses, events, states, makers: [{profile, has: [property\|operation]}]}`: forms, help and search are built from it; `also` is what Dahua and Uniview call the same thing | see* | any | 8b |
| `cameras.summary` | `{in?}` → `{total, words: {<word>: n}, lamps, coverage: {text, groups: [{word, count, refs, near?, fix: [Offer]}]}, needs_a_look}` | see* | narrow | 9a |
| `cameras.open_points` | `{in?}` → `[{what, count, refs, text, fix: [Offer]}]` | see* | narrow | 9a |
| `cameras.names`, `.names.propose` | `{in?}` → `[{device_id, where: Short, here, device?, channel?, picture?, recorder?, port?, differs}]`; `{device_ids, pattern, start?}` → `[{device_id, name, number?, problem?}]`, nothing saved | see*, arrange* | narrow, thing | 9a |
| `cameras.recorders` | → `[{device_id, name, where: Short, word, channels: {used, of}, at}]`, from S9c on also `disks: [{name, state, total_gb, used_gb}], reach?: {days, promised?}, load?: {kbps, limit?, films?}, clock_off_ms?` | see* | narrow | 9b |
| `cameras.channels`, `.match` | `{recorder_id}` → `[{channel, name?, state: 'here'\|'gone'\|'nothing'\|'not_told', why?, device_id?, where?: Short, address?, mac?, serial?, maker?, model?, own_socket, socket?, newest_at?, joined_by?}]`; `{recorder_id, channel, device_id\|null, socket?}` | see*, arrange | thing | 9b |
| `cameras.attachments` | `{recorder_ids?}` → `[{recorder_id, channel, own_socket, socket?, name?, mac?, id?}]` | see | narrow | 9b |
| `cameras.guards` | `{device_ids, properties}` → `[{device_id, hit: 'recorded_by'\|'hands_off'\|'evidence', text, by?}]`: asked by the change engine while it plans | see | thing | 9b |
| `cameras.history` | `{device_id, since?}` → `[{at, kind: 'moved'\|'box'\|'change'\|'state'\|'edit'\|'film'\|'note', text, by?, refs?}]` | see* | thing | 9a |
| `cameras.watchable` | `{place?, q?, ids?}` → `[{device_id, channel, number?, name, also?, place? /* words */, word, since?, line}]`: for walls and guards, **no** address, MAC, serial, switch or port in it | watch | narrow | 10 |
| `cameras.view.open`, `.set`, `.close` | "The media channel", with the address the viewer comes from written down; `.set` → `{tiles: [{track, state, why?, stream}], refused: [{track, why}]}` | watch | own, a lease a track | 10 |
| `cameras.streams` | `{ids?}` → `[{device_id, channel, stream, state, since, why?, viewers, codec?, width?, height?, fps?, kbps?, way: 'direct'\|'recorder', lost, late_ms}]` | see* | narrow | 10 |
| `cameras.why` | `{view_id, track}` → `{sentence, figures: [{what, value, unit, measured_at}]}` | watch | own | 10 |
| `cameras.player` | `{device_id, channel, stream}` → `{url, until}`: one start within 60 s, for another player at the same browser's computer; with a server only | watch | thing | 18 |
| `cameras.test` | `{device_id}` → Verdict within 10 s; `{device_ids}` → `{job_id}`. Rungs 0 to 6 with S9a, the others with S13 | ask* | thing | 9a |
| `cameras.tests`, `.test_note` | `{device_id}` → `{cases: [Verdict and {id, fixed_by?}], witnesses}`; `{case, fixed_by, text?}` | see*, field | thing | 13 |
| `cameras.health` | `{in?}` → `[{cause, share?, line, refs, since, tries}]`, one row a cause | see* | narrow | 13 |
| `cameras.clocks` | `{ids?}` → `[{device_id, where: Short, off_ms, uncertain_ms, at, zone_min?, summer?, source?, agrees}]` | see* | narrow | 13 |
| `cameras.visit_sheet` | `{device_ids}` → `{rows, html}` in walking order | see | thing | 13 |
| `cameras.settings.get` | `{device_id, now?}` → `{at, values: [{property, channel?, set?, word, value?, limits?, way?: 'maker'\|'standard'\|'by_hand', way_back?, house?: {value, agrees}}]}` | read*; `now` also ask | thing | 15 |
| `cameras.settings.compare`, `.find` | `{a: {device_id, version?}, b: …}` → `[{property, channel?, a, b}]`; `{property, field?, is? \| not? \| between? \| unknown?}` → `{rows, not_read: [{device_id, why}]}` | read* | thing, narrow | 15 |
| `cameras.change` | `{title, targets: [{device_id, set?: [Set], do?: [{operation, args}]}], ticket?, rehearse?}` → `{change_id?, rows: [{device_id, ok, problems: [{property?, why}]}], by_hand}`: a drafted, planned change; never approved here | propose? | thing | 15 |
| `cameras.cost` | `{targets? \| need?: {cameras, stream, days, raid?: 0\|1\|5\|6\|10, disks?}}` → `{uplinks: [{port, now, then, limit?, basis}], recorders: [{recorder_id, days_now, days_then, basis}], watts?, sentence}` | see* | thing | 15 |
| `cameras.views.list`, `.get`, `.save`, `.remove`, `.made` | [View]; `.made {of: ref}` → the ready view of a place, switch, box, port or recorder. Tours, several lenses in one tile and `when` with S16b | watch; a shared one arrange | narrow, own | 16a |
| `cameras.recorded` | `{lenses ≤ 16, from, to, again?}` → `[{lens, where: Short, source: {kind, recorder_id?, name}, word: 'recorded'\|'nothing'\|'could_not_ask'\|'not_asked', why?, asked_at, spans: [Span], clock: {off_ms, uncertain_ms, of_day}}]` | back* | thing | 17 |
| `cameras.back.open`, `.move`, `.thumbs`, `.close` | `{view_id, lenses: [{track, device_id, channel}], at, source?}` → `{back_id, sources, plays: int, of: int}`; `{back_id, at? \| speed? \| step? \| hold? \| backwards?}`; `{back_id, lens, times ≤ 60}`: pictures come through the view | back | own, a lease | 17 |
| `cameras.motion` | `{lens, from, to, box}` → `{job_id}`: by the recorder where it can; else whole pictures for the window to compare, and it says how closely it looked | back | thing | 17 |
| `cameras.stream.keep` | `{seconds 0–30}` for the caller's views | watch | own | 17 |
| `cameras.clips.start`, `.stop`, `.list`, `.get`, `.save`, `.remove` | `.start {device_id, channel, before_s ≤ what the memory holds, reason?}` → `{clip_id, before_s}`; [Clip]; `.save {clip_id, note?, until? \| no_end_why?}` | the first two watch, else back | thing | 18 |
| `cameras.marks.*`, `cameras.cases.*` | `list, save, remove`: [Mark]; `list, get, save, add, close, remove`: [Case] | back; copy, `.add` watch | thing | 18 |
| `cameras.film.open`, `.close` | `{path \| piece: Piece}` → `{film_id, tracks, from?, to?, clock: 'known'\|'not_known'}`, then played through a view like any other source | back | own | 18 |
| `cameras.copy.plan`, `.start`, `.list`, `.cancel`, `.fetch` | `{lenses, from, to, with: ['mp4'\|'original'\|'stills'], for_whom, why, case_id?}` → `{copy_id, size, about: bool, minutes?, holes, clocks, sound: bool, problems}`; [Copy]; `.fetch {copy_id, name}` → `{ticket, bytes, sha256}`, one ticket a file ("The media channel"); the desktop writes into a folder a person picks instead | copy; with sound also the right to listen there | thing, own | 18 |
| `cameras.disk` | → `{free_gb, floor_gb, folders: [DiskUse]}` | see* | any | 18 |
| `cameras.watched` | `{device_id?, who?, from, to}` → [Watched]; one's own lines are open to everybody | audit | narrow | 10 |
| `cameras.setup.list`, `.get`, `.save`, `.close` | SetupList | arrange | thing | 20 |
| `cameras.setup.paste`, `.row`, `.next`, `.check`, `.draft`, `.looks_right` | `{id, text, columns?, dry_run}`; `{id, row_id, rev, set \| tie: {ref, how} \| untie \| leave_out: {why}}`; `{id, row_id?}`; `{id}` → the look at the bench; `{id, row_ids?}` → `{change_id, left_out}`; `{device_id, still_at, ok, note?}` | arrange; ask; propose; field | thing | 20 |
| `cameras.templates.list`, `.save`, `.remove`, `.from` | [Template]; `.from {device_ids}` → what they have in common | see*, arrange | any, whole | 19 |
| `cameras.replace` | `{old: device_id, ref, dry_run?}` → `{change_id?, carried, not_carried: [{what, why}]}` | propose? | thing | 20 |
| `cameras.night`, `.night.run`, `cameras.reach` | `{day?, in?}` → `{text, rows: [{lens, word: 'whole'\|'holes'\|'nothing'\|'could_not_ask', holes: [{from, to, story?}], played?}]}`; `{recorder_ids?}` → `[{recorder_id, channel, oldest_at, days, promised?, a_month_ago?, next_lost_at}]` | see*, ask, see* | narrow | 21 |
| `cameras.bridge.start`, `.stop`, `.list` | `{lenses ≤ 64, stream: 'light'\|'full', until, max_gb, why, recorder_id?}` → `{bridge_id, mbps, gb_a_day, full_at?}`; `{bridge_id}`; → `[{bridge_id, by, why, sound: bool, lenses, stream, since, until, gb, missed: [{lens, from, to, why}], ended?: why}]` | copy; `.list` see* | thing | 21 |
| `cameras.events.list` | `{lenses, kinds?, from, to}` → `{rows: [{id, lens, where: Short, kind, from, to?, camera_at?, more?, still?}], gaps: [{from, to, why}]}` | back | narrow | 22 |
| `cameras.inbox.list`, `.act` | `{state?, in?}`; `{ids, do: 'take'\|'pass'\|'done'\|'false_alarm'\|'note'\|'quiet', to?, text?, until?}` | watch | narrow | 22 |
| `cameras.rules.list`, `.save`, `.remove`, `.rehearse`, `.try` | [Rule]; `.rehearse {rule}` → `{kept_since?, days, times, by_hour, stills}` | see*, arrange | narrow, thing | 22 |
| `cameras.ask_recorder` | `{recorder_id, by: {words? \| plate? \| colour? \| text?}, lenses?, from, to}` → `{job_id}`, rows as of `cameras.events.list` with `said_by`: the recorder's own search, its answer as it is | back | thing | 22 |
| `cameras.arming.get`, `.set`, `.save` | [Arming]; `.set {place, state, until?}` | watch, shift, arrange | narrow | 22 |
| `cameras.wrong_here` | `{view_id, text?}` → `{case_id}` | watch | own | 22 |
| `cameras.ptz.get`, `.move`, `.stop`, `.goto`, `.point`, `.focus`, `.iris`, `.take`, `.release` | `{lens}` → `{held_by?, presets: [{n, name, picture?: {at}}], patrols, can, position?, home?}`; `{lens, pan, tilt, zoom}` −1 to 1, two seconds each; `{lens, preset \| patrol, on?}`; `{lens, x, y, w?, h?}`; `{lens, by? \| auto? \| back?}` | steer | thing, a lease | 23 |
| `cameras.ptz.home` | `{lens, preset, after_min?, at?}`: where it goes back to by itself, by us, while Nocturne runs | steer, arrange | thing | 23 |
| `cameras.use` | `{lens, what: 'lamp'\|'siren'\|'wiper'\|'heater'\|'relay', on, for_s ≤ 60, reason, confirmed: true}`; the siren and the relay without a reason: refused; a relay nobody has described: refused | steer; the relay a right of its own | thing | 23 |
| `cameras.talk.open`, `.close` | `{lens}` → `{talk_id, ticket}` | steer | own | 23 |
| `cameras.firmware.list`, `.add`, `.remove` | [Firmware]; `.add {path \| piece: Piece, version?, fits, from}`: a file whose `fits` names no model is refused | see*, arrange | any, whole | 24 |
| `cameras.house.list`, `.save`, `.remove`, `.differences`, `.excuse` | [HouseRule]; `.differences {in?}` → `[{rule, count, refs, fix}]` | read*, arrange | any, whole, narrow | 24 |
| `cameras.accounts` | `{device_ids?}` → who may sign in where, as read, and logins used by many | logins | narrow | 24 |
| `cameras.sheet`, `.sheet.mark` | `{in?}` → `[{lens, reference: {at}, today: {at}, measured?}]`; `{lens, ok, note?}` | watch | narrow, thing | 24 |
| `cameras.job`, `cameras.fitted` | `{id}` of a camera or a selection ≤ 20 → `[{number, name, looks_at, place, port?, photo?, done}]`; `{device_id, still_at, note?}` | see, field | thing | 25 |
| `cameras.rounds.list`, `.save`, `.start`, `.answer`, `.get` | [Round]; a round of pictures to be looked at, each answered *fine* or *needs a visit* | watch | narrow, own | 25 |
| `cameras.cones` | `{place}` → `[{lens, angle, width_deg?, far_m?, basis}]` for the plan | see | thing | 26 |
| `cameras.report` | `{kind, in?, from?, to?, as: 'html'\|'csv'}` → `{job_id}` | see; read for settings; audit for *who watched* | narrow | 27 |

**In `nocturne-changes`**, each with the delivery that brings it:

* S14: `changes.consent.list` → `[{profile, operations, by, at, worked: [{model,
  firmware, count, last_at}]}]`, right see · `.give {profile, operations}`,
  `.take {profile, operations?}`, right approve: consent to requests no real
  device has confirmed yet, and how often each worked here.
* S19, for a batch that stopped or was cut off: `changes.go_on {id, without?:
  [device_id]}` · `changes.look_again {id, device_id, address?}` → what is there
  now, sending nothing · *Put back* is a change of its own, as today.
* S29: `Intent::Port`, planned by `changes.create` like the others ·
  `changes.port_offers {device_id, interface}` → `[{do, way: 'commands'|'snmp',
  ok, why_not?, verified, who_feels: [device_id]}]`, right see, for a button
  that says why it is grey · `changes.port_login {device_id, credential_id?}`,
  right logins: the login that may write this switch's port power, and nothing
  else.
* S31: `changes.standing.list` → [Standing], right see · `.allow {change_id,
  until}`, right approve · `.end {id}` · `.use {id, seen}`, called by the camera
  feature alone; the engine reads the port once more, counts, and refuses when
  one condition of "What helps" does not hold.

Called by name, each may be absent: `places.where, .coverage, .set, .apply,
.search`, `locate.hosts, .history, .host`, `unmanaged.*`, `porttest.*`,
`ports.card, .change`, `plans.get`, `topology.manual.save`,
`monitor.parents.save`, `monitor.outages`, `monitor.watch.start`, `alerts.raise,
.clear`, `maintenance.save`, `changes.create, .plan, .get, .apply`,
`config.versions, .get, .diff`, `ipam.next_address {prefix_id, count}`,
`ipam.search`, `tickets.save`, `files.*` (photos only: it takes no film, no
firmware and no list), `reports.*`, `identity.*`, `discovery.*`.

**Errors** as everywhere, `details.why` beside the code: `refused`
(`{tries_left?}`), `locked` (`{until?}`), `no_login`, `not_set_up`, `full`
(`{users}`), `not_offered`, `not_supported`, `read_only` (a request of the wrong
class), `busy` (`{by, until?}`: somebody steers, a copy runs), `changed`
(`{property, planned, now}`), `lost`, `needs_local`, `needs_https`. A device's
own words are kept in `details.said`, cut to 200 signs, secrets taken out.

**Events** carry ids, never a picture, an address with a login, or what a device
answered; a screen reads what it shows.

| Topic | Carries | Heard with |
|---|---|---|
| `cameras.changed` | `{device_ids ≤ 500, what: ['record'\|'state'\|'where'\|'login'\|'recorder'\|'settings'], more}`, gathered for 500 ms. Ports that monitoring reads all day are told every 15 s at most: two hundred switches would otherwise have every open page ask for the list all the time. An address table that was read is told at once | see |
| `cameras.stream.changed` | `{device_id, channel, stream, state, since, why?, viewers}` | watch |
| `cameras.view.ended`, `cameras.view.changed` | `{view_id, why}`; `{id}` of a saved view | who opened it; watch |
| `cameras.test.changed` | `{device_id, word, cause?, since?}` | see |
| `cameras.setup.changed` · `cameras.setup.said` | `{id, row_ids, counts}` · `{id, text}`, what is spoken | arrange |
| `cameras.recorded.changed` · `cameras.night.done` · `cameras.bridge.changed` | `{device_ids}` · `{day, text}` · `{bridge_id, word, text}` | see |
| `cameras.event` | `{device_id, channel, kind, phase: 'begins'\|'ends'\|'once', at}`; two a second a camera at most | watch |
| `cameras.inbox.changed` · `cameras.arming.changed` | `{ids}` · `{place?, state, until?, by}` | watch |
| `cameras.ptz.changed` | `{device_id, channel, by?, until?}` | watch |
| `cameras.clip.changed` · `cameras.copy.changed` | `{id, state, done?, of?}` | who it belongs to |
| `logins.changed` · `certificates.changed` · `connect.certificate_changed` | `{device_id, list, word}` · `{device_id, port}` · `{device_id, port, known, presented, reason}` | see |
| `window.seen` (from the desktop) | `{seen}` | that window |

**Settings**, section `cameras`; those marked m need `manage`, because kept
things go away with them or people are concerned:

| Key | Default |
|---|---|
| `start_page` | `look` (or `list`, `wall`); `list` as long as the first is not built (S13) |
| `pictures_over_server` | off, until somebody at that computer allows it (m) |
| `last_picture` | not answered: off (m) |
| `knock_s` · `clock_every_min` · `recorder_every_min` · `read_every_h` · `picture_proof` | 60 · 60 · 1 · 12 · `nightly` |
| `clock_note_from_s` · `clock_alarm_from_s` | 2 · 30 |
| `wall_max_mbps` · `ring_seconds` · `letter_box` | 200 · 30 (at most; 0 keeps none) · `whole` (or `fill`, `stretch`) |
| `disk_floor_gb`, which every folder obeys | 5 (m) |
| `clips_max_gb` · `clips_each_gb` · `keep_clips_days` · `rule_clips_days` · `clip_ends_after_min` | 20 (m) · 2 · 90 (m) · 30 (m) · 10 |
| `pieces_max_gb` · `pieces_hours` · `copies_max_gb` · `copies_days` | 20 · 48 · 50 (m) · 30 (m) |
| `standin_max_gb` · `standin_days` · `firmware_max_gb` · `firmware_days` | 200 (m) · 7 · 5 · 730 |
| `last_max_gb` · `last_days` · `reference_max_gb` · `reference_days` | 1 · 30 (m) · 1 · 730 (m) |
| `events_keep` · `events_days` | off · 90 (m) |
| `watched_days` | 365 (m), shortening is audited |
| `reason_for` · `reason_for_stills` | `copy` (also `back`, `live`) (m) · off (m) |
| `listen_allowed_in` | nowhere (m) |
| `viewer_name_on_picture` | off |
| `days_promised` | not set; then *kept too short* cannot be said |
| `time_source` | asked once, used by templates and house rules |
| `name_pattern` | `{building} {looks_at} {number:2}` |
| `batch_stop_at` · `at_once` | 10 % · 8 (at most 16) |
| `restart_at_port` | off: whether a standing permission may exist at all (m) |

What belongs to one computer stays in its window: decoder test, smoothness,
sound device, keys, windows and monitors, *start with this wall*. Consent to
unverified writes lives with the change engine, by profile and operation.

**Audit**, by `cameras.<verb>` with a title a person reads and up to 200
devices: records and undo, taken in, logins tried, set and forgotten, a
certificate trusted, a device recorded, an address of this computer lent and
given back, a device type file taken into use, stills taken out, clips, copies
(files, sums, for whom, why), a film file opened, another player started, a
recorder's stand-in begun and ended with its reason, cases opened and looked at,
steering (one line a hold), lamp, siren, wiper, heater, relay, talk, rules,
arming, views shared, templates, house rules and excuses, firmware files and
their notes, standing permissions and each use of one, pictures over the server
allowed, settings of this section. A title names the field, never a secret. A
test of the suite walks every method that is not on its short list of plain
reads and fails on one that leaves no line.

## Screens

One entry in the rail, **Cameras**, group Operate, after Places, with a badge
that counts causes, not cameras. Its tabs, each with an address that holds tab,
filter, moment and selection: `Needs a look · List · Wall · Look back · What
happened · Recorders · Set up`. A tab, a button and a menu line appear with the
delivery that makes them work, never before. The first one opens with one line
that counts all the others, each number a link: "3 causes, 2 events not taken, 9
open points, 5 unknown things". *Clips* and *cases* are in Look back, *rules*
and *arming* in What happened, the floor plan is the one of Places. A camera
opened from Devices, Topology, an alert or a search opens its page here: there
is one page a device.

**Everywhere** the rules of `spec-ui-pages.md` and "Everywhere" of
`spec-physical.md` hold, and besides:

* A page opens with what was known, each value with its age, and corrects itself
  while one reads. A small line on top says what is being asked now.
* **Five kinds of nothing** differ: loading (one second at most, then the last
  known) · *none* · *not known*, and why · *could not ask*, and whom · *not
  allowed*, and who may.
* The sentence comes first, figures second, raw answers only behind *What it
  said*, cleaned of secrets.
* Trouble is on top; the order does not jump while the pointer is over a list.
* What cannot be done for a selection says for how many and why, before it is
  tried. A doubtful cell is a door: *port not known* opens *Test the ports ·
  Write it*; *not recorded* opens the cause.
* **No camera is named without its place.** List, tile, event, alarm, clip,
  recorder line, search result, dialog: beside the name stands the short line of
  `place/line.rs`. On a tile it is under the name where there is room, else it
  comes with pointing, focus and `I`. Whoever has no `see` reads building and
  floor.
* **Within one second of saving**, a building, a name or a number is right on
  every open list, page, wall and plan, and no device is asked for it. What is
  in sight stays where it is; a line says "Building B has 8 more [Show]".
* Address, MAC, serial number, port and the sentence are copied with one click.
  A word with a dotted line is explained where it stands, with what Dahua and
  Uniview call it: search box, settings page and hint find *sub stream*, *OSD*,
  *WDR*, *ANR* as well as our words (`says`, `also`). A date field takes
  `yesterday 14:30`, `mon 9`, `-10`; a field for a building offers the names
  already in use.

**Keys.** Two sets. A small badge on the frame of a picture names the set that
is active, and `?` shows only that one. *On lists and pages* the letters of
Places, with the same meaning: `/ Enter Esc P E L J Y V A I K S N [ ] Space`,
`T` the way to it, `D` what goes dark, `R` read now (its button says *Test
now*), `mod+A`, `mod+Z`, `mod+Enter`, `?`; ours are `W` picture beside the list,
on a list held long: on the wall; `B` look back; `U` bring it back; `X` cover
all pictures, and show them again. *On a picture*, once it has the frame (a
click, `W`, or arrows on a wall; `Esc` leaves):

| Key | Does | Key | Does |
|---|---|---|---|
| digits, `Enter` | the camera with this number | `S` or `F8` · `Shift+S` | still · still of the whole wall |
| arrows · with `Alt` | next tile · the neighbour on that side | `K` · `Shift+K` | keep, and end · the whole wall |
| `Enter`, double click · `Esc` | enlarge · one step back: from back to live, from large to wall | `G` | hand out |
| `F` | full screen | `N` | a mark with a note |
| `R` · `Shift+R` | the last 30 s again · the whole wall to this moment | `C` | into the open case |
| `J` `L`; with `Shift`, `Alt` | 10 s back, on; a minute; an hour | `H` | its neighbours |
| `-` digits `Enter` | so many minutes ago | `I` | why does it stutter, what is it |
| `Space` · `,` `.` | hold · one picture | `M` · `Ctrl+Shift+V` held | sound · speak |
| `[` `]` | begin and end of what is kept or handed out | `P` | steer: arrows move, `+` `−` zoom, digits go to a preset, `Home`, `Esc` lets go |
| `<` `>` · `PgUp` `PgDn`, with `Shift` | slower, faster · event to event, hole to hole | `Q` · `E` | which stream · edit the view |
| wheel, `Z` | zoom at the pointer; twice, four times, whole | `X` · `F9` | cover · something is wrong here |

They are read with `lib/keyboard.ts`, can be changed and switched off as a
whole, and are silent while typing. Speaking lies on keys that mean nothing
else, because a word said by mistake is heard by strangers. A gamepad or
joystick can be given any of them, where the window has a gamepad interface.

**Nobody has to know a key.** On pointing or focus a bar stands at the foot of a
tile: *Still · Keep · 30 s back · Sound · Steer · ⋯*, each with its key in the
hint. The right button, `Shift+F10` or a long press opens the same list with
everything in it; a test compares it with the table above.

| Screen | Layout | States, extras |
|---|---|---|
| **List** `/cameras` | on top the counting line and *New 61*; search, *Group by* (place first; recorder, make and model, network, cause, tag, state), *Rows · Pictures*; left the tree of places, *Not known* always last; rows: small picture with its age, four lamps, number, name with where it looks, the state in words, building, switch and port with their marks, recorder and days | under an unmanaged switch its cameras; its row carries its own sentence. Selecting (also by pasting a list of names, addresses, MACs; what fits nothing is listed) opens a bar: Watch · Test · Name… · Login… · Place… · Change… · Recorder… · Tag · Export · Report. A selection can be kept by name. Empty: *Your switches · Find cameras · Read a recorder's list · Paste or import · Try with a lab*, and "38 addresses of camera makers in the tables of 4 switches" when that is so |
| **Picture beside** `W` | the picture right of the list, live where possible; under it place, address, recorder, the last line of its history | arrows go on through the list. Nobody leaves the list to look at one |
| **A camera** `/cameras/c/:id` | previous and next in walking order; name, sentence with *Copy*; the way from the core to it in one line; the picture; right of it the four lamps opened, each with facts, sources and ages; three buttons: *Test now · Bring it back · ⋯* | tabs **Now** (the ladder of causes, what changed in the last two hours, who is connected, remedies with their cost, and what cannot be done) · **Where** (hops with source and age, its box with the pictures of the others, moves) · **Settings** (below) · **Recordings** (lines, calendar, newest, oldest, promise) · **Events** · **History** (moves, changes, silences, renames, the boxes that hung here, notes, on one line of time) · **About** (what it is and why, serial number, firmware, *worked here*, lens, mount, own web page, papers). "This is not the camera that was here": another serial number at its address; nothing is sent to it until a person says which it is |
| **Its settings** | in groups by purpose: Name and text · Picture · Streams · Time · Network · Services · Accounts · Detection · Recording · Upkeep; each line: in the camera, with its age · house rule · *shall be* | an edit is a tray at the foot, "3 changes, not sent" [Clear] [Plan]. Only what the camera allows is offered; what was never read cannot be edited and says who refused. *Not on this model*, *by hand, on its own page*. A filter finds a setting by our word and by the maker's. Picture settings show live left, *before* right, with *Try* and *Back* ("Trying a value") |
| **Steering** `P` | on the picture itself: drag or click turns, the wheel zooms, a frame drawn is filled; at its edge a pad with the speed, focus and iris, the presets as small pictures with their numbers, patrols | one press is one step of half a second. Who holds it stands there, with the seconds; *Take over* where the right allows it. Lamp, wiper, heater, siren, relay are buttons with what they switch, never keys |
| **Needs a look** `/cameras/look` | one row a **cause**, heaviest first: "No power · SW-B2: 368 of 370 W since 17:04 · 3 cameras · Building B [Free watts…]"; then *Worth a look*, *Cannot say*, *Excused until*, *Fine*; and *last night* | the morning page; can be the start page. *Cannot say* is never added to *Fine*. `V` with a name and a time until the cause changes. "Nothing is broken. 38 of 40 were asked in the last minute, 2 could not be" |
| **Open points** `/cameras/open` | everything not known or not done, counted, each with the one button that makes it smaller: no building, port not known, box without a name, no name, the name is the maker's, no login, refused, recorded by nobody, clock never read, no copy, picture never seen, no reference | finished ones are struck through |
| **New** | the page *New now* of Discovery, limited to cameras, with *Take in…*, *Set-up list*, *It replaces Camera 14* | `spec-identify.md` |
| **Wall** `/cameras/wall/:view` | tiles without borders, one bar that goes away: view, layout, "31 live · 2 stand still · 1 not signed in · 2 stills", Mbit/s and over which uplink, *Edit*, full screen; left a drawer with places and views to drag from | views make themselves for each building, floor, box, switch and recorder, and two more: *All cameras* and *Without a place*; own ones by dragging or *Keep this as a view*. Layouts 1, 4, 6, 8, 9, 16, 25, 36, 64, one's own, upright. *One follows*: the large tile shows what is chosen in the small ones. A second window for a second monitor, placed where it was. Tours turn pages every so many seconds, by day and hour if wanted, and hold with `Space`; the next page is opened before it is shown; one tile can go through several cameras by itself. *Speak to these …* names up to eight chosen cameras one by one and asks each time. *Start with this wall* says what it needs: "With a master password somebody must unlock Nocturne after a power cut". The name goes before the state when a tile gets small; the state never goes. In both themes the wall is dark and nothing blinks. While it is open the computer stays awake, and says so |
| **Look back** `/cameras/back` | the tiles on top, on one clock; below, one time line a lens with the network's story over it; day and time as a field; a calendar with the days that have film; *Day as 24 pictures*, *Movement in a part…*, *Keep*, *Hand out…*; beside it Clips and Cases | up to 16 lenses, as many of them playing as the recorder gives: "plays 4 of 16, the others show this moment". One can be let go from the common clock and set to another time; *Open a film file …* is here. Over a hole one can point: why. "NVR-1's clock is 61 min slow: the line is corrected, the text in the picture is not" |
| **Clips and cases** | clips with who, why, until when, size, whether it plays here; a case: its content by time, facts, who looked | a file gone or changed since it was written is said by its sum. The folder's limit and what goes next stand at the foot |
| **Hand out** | three steps on one page: what (lenses, neighbours, from, to), for whom and why, what will be in it with size, holes and clocks | runs behind; *Done* only after reading back; the receiver's page can be looked at first |
| **Recorders** `/cameras/recorders/:id` | list: channels used, days kept and promised, disks, load, clock, place; one: a table a channel with *the recorder says* beside *we say* and *recorded*, and one button a line | a line where both disagree is the finding: "wrong login there since 02:10 · answers us" [Tell NVR-1…]. A recorder that does not answer keeps its list, with the time; its cameras are *could not ask*. Its own sockets drawn as sockets. *Read its list*, *Join cameras…*, *Move cameras…* |
| **Set up** `/cameras/setup/:id` | the list of rows with nine lamps; on top counts that add up; *Tray*: boxes that belong to no row; the last column is one sentence with one button | `N` the next one to plug in, `L` scan a label, voice on or off. While a change runs the same rows move. *Next one plugged in* is one large sentence readable from three metres. Somebody else edits this row: shown. Templates, house rules, firmware files, *What does it cost?* are buttons here |
| **Many at once** `/cameras/change` | first question: what do you want to do; then the sheet, a row a camera, a column a setting; grey now, black shall be, red with its reason and, where there is one, the way out as a button | paste, fill down, count up; "11 of 18 would change 19 settings. +2.1 Mbit/s over SW-B2 Gi1/0/5 (62 of 100). 22 days of film become 21"; *Rehearse*, *Plan*. Then the page of the change takes over |
| **A change of settings**, in Changes | the table property, now, then; below it who feels it, what cannot be taken back, steps by hand; one typed line; order, window, what stops it | while it runs: seven counts that always add up, a row a camera with its step, and at a stop one box: what is known, where, *Look again · It answers at… · Go on without it · Put the 14 back* |
| **What happened** `/cameras/events` | open ones, mine, all; one row a thing, several of a kind folded with a number; a click plays from ten seconds before; *Take · Pass on · Note · Quiet until · False alarm · Keep · Into a case* | "Nobody was watching 22:10 to 06:55: Nocturne was not running". Rules as sentences, each with its count and the days that count is from, and *Try*; arming as a week; *What runs by itself*: every job with its last result |
| **The watching page** `/watch` | views, alarm strip, inbox, plan if allowed; large; no settings, no address, nothing that can be broken | works with `watch` alone. At its start: what the last shift left |
| **Settings → Cameras · Video on this computer** | groups: Watching · Kept here, with how much and how old · Clocks · Reasons and people · Alarms · Set-up; and the self-test with *Run again* | each line one sentence, checked when written; what needs `manage` says so |

**First steps**: an empty page is six lines, one button each; each can be left
out and stays in *Open points*.

1. ***Your switches***, because they say where everything is: which were found,
   which can be read, one login for those that want one (SNMP or command line,
   tried on two first), and the building beside each, in cells that take a
   pasted column.
2. ***Find the cameras***: by asking the network, and from what the switches
   know.
3. ***Sign in***: one login a make, tried on two cameras first.
4. ***Look***: the test of this computer runs first and says its result once,
   with the number: "This computer cannot show H.265. That concerns 31 of 40
   full pictures; the light ones play", its three ways out beside it. Then the
   first picture that arrives, large.
5. ***Name the crowded ports***: a port with several cameras behind it, with
   their small pictures, because who sees them knows the place.
6. ***Keep the newest picture of each here?*** Yes or no.

At the end: "40 cameras, 31 with switch and building. The nine others are behind
one port. [Name it now]". Nobody has to know a word of camera language.

**The sixteen tasks.** All begin on the first page of Nocturne. A press is a
key, a click or one thing typed; *by hand* is what remains to be done at a
device or its own page; *waits* is what a person waits for. A test clicks
through every one in the lab and counts; what the lab cannot do (a plug pulled,
a first password set on the camera's page) it does as the lab, from outside, and
says so.

| Task | The way | Presses | By hand | Waits |
|---|---|---|---|---|
| from an empty program to forty cameras with building and picture | the six lines above | 14, and 2 for each crowded port | – | the search 10 s, the switches' tables, one login after the other |
| why is camera 14 down | `mod+K` · 14 · `Enter` | 3 | – | the sentence at once; *Test now* 10 s |
| the morning round, by cause | *Cameras* | 1 | – | – |
| where is it, and its picture | `mod+K` · its name or number · `Enter` | 3 | – | the picture |
| nine cameras behind one unnamed port get their building | *Cameras* · *9 open points* · *Name it* · the building · `Enter` | 5 | – | – |
| take in forty found cameras with one login | *Cameras* · *New 61* · `mod+A` · *Take in …* · the login (2) · `Enter` | 7 | – | two cameras, then the others |
| ports of a box with eight ports | `mod+K` · its name · `Enter` · *Test the ports* · *Start* | 5 | eight plugs out and in | each camera's start-up, where the box gives power |
| forty unmanaged switches from a list | *Places* · *Paste or import* · the list · *Looks right* · *Take in* | 5 | – | – |
| wrong clocks set right | *Cameras* · *Set right …* on the line · *Plan* · the typed line · *Approve and run* | 5 | – | the first of each model alone |
| the light picture to H.264 for all that need it | the same, from the line "31 cannot be shown here" | 5 | – | the same |
| new password for a building | *Cameras* · the building · `mod+A` · *Login …* · *New password* · *Plan* · the typed line · *Approve and run*; before it, once for ever, *an account of its own for each recorder*, 3 more | 8 | on recorders without a published request (Uniview, Hikvision): their page, once a channel | the first alone |
| sixty new cameras, addresses by DHCP | *Cameras* · *Set up* · *New list* · the pasted list · DHCP · login (2) · template · recorder (2) · *Plan* · the typed line · *Approve and run* | 13 | the first password: 3 a camera, 180 in all, on their pages; once where a recorder does it | the first of each model, then groups; nobody has to stay |
| exchange a broken camera | *Cameras* · *Yes, the new 14* · login (2) · *Plan* · the typed line · *Approve and run* | 7 | its first password, 3 | its address, 3 min at most |
| one camera's address | `mod+K` · 14 · `Enter` · *Settings* · the field, typed (2) · *Plan* · the typed line · *Approve and run* | 9 | – | 3 min at most |
| restart one | `mod+K` · 14 · `Enter` · `U` · *Restart* · *Do it* | 6 | – | its usual start-up time |
| yesterday 14:02 at the gate, handed out | `mod+K` · gate · `Enter` · `yesterday 14:02` · `Enter` · `[` · `]` · `G` · for whom · why · `Enter` | 11 | – | a minute for each minute of film where the recorder sends at life speed |

**On other screens**, in one line each: *Devices* cameras in the list, a small
picture if wanted, and in the menu of a device *Live view*, *Test now* and
*Where is it* (`deviceActions` of `pieces`, given by `u/offers.ts`) · *a switch*
the strip "Cameras on this switch" by port, and before a port is shut "Camera 21
hangs here", with its picture · *alerts and incidents* cause and place, last
picture, *Test now* · *Topology* a camera is a leaf of its box or port, folded
into a number until asked · *Places*: a box with the pictures of what hangs
there, the port test with the picture of the one that went dark, the floor plan
with state, cone and live picture · *Overview and boards* the counting line, "38
of 40 recorded last night", causes, one camera · *Changes* the table above ·
*Search* number, name, nickname, old name, address, serial number, the last four
of a MAC in any spelling; "b nrth" is found; `W` shows the picture right there ·
*Assistant* the sentence, the verdict, tables.

**On the phone**, from 360 px, in the frame Places builds for `/go`: `/go/c/:id`
is a camera, and comes with the first live picture: picture on top, sentence,
place, *Note*, and *Test now* once that exists. `/go/aim/:id` is the page for
the ladder: the picture as large as it goes, "Sharp now 71, best 78" as figure
and bar (worked out in this window from the picture; it helps turning, it judges
nothing), what it should see, by day and by night, **Looks right**. The box, its
pictures and the port test are cards of Places. One thumb, screen kept awake,
steps kept while the network is gone and marked so. Looking back works here too,
one camera at a time; handing out stays at the desk, where the file can be kept.

**For everybody.** Every picture has its words as text: "Camera 14, Gate 3,
live, light picture"; what changes is announced by its cause, one line in two
seconds at most ("ATTIC-B without power: 8 pictures dark"), politely, an alarm
at once; four lamps differ by shape (circle, cross, triangle, ring) and are read
as words; the wall is a grid that arrows walk; a drag has its key; the time line
is a slider with its list as an equal, and its stretches differ by pattern, not
only by colour; the plan is a list too; 200 % type keeps every state word; with
movement switched off nothing fades and a picture's age counts in digits instead
of moving dots. What needs a held key has a button that is pressed once to begin
and once to end. Speech and sounds have a switch and stand as text.

### When something is missing

| Missing | What a person sees | What goes on |
|---|---|---|
| Places | its box pages and *Test the ports* are not there | building as written on each switch, boxes by name and building from here |
| People | nothing | everybody at this computer, or with the token, may do all of it |
| the change engine | "This build can read settings, not change them" | everything else |
| a managed switch, anywhere | "No switch here can say where a camera hangs. Write building and box by hand, or let the port test find it" | everything else; the counting line counts what is written |
| a switch that lets nobody read it | the word for it, counted, with the button that repairs it | the rest of the sentence |
| a recorder | nothing: the lamp *Recorded* is left out, and *recorded by nobody* is not a trouble until a house rule says so | live, the card in the camera |
| the recorder's answer | "NVR-1 does not answer since 09:12: its list is from then, what it records is not known" | live pictures straight from the cameras, the network's words |
| a way to the camera but through its recorder | "Reached through NVR-1 only": one stream less there, settings on its page | picture and film through it |
| a way into the camera's network | "From here nothing in 192.0.2.0/24 answers, not even its gateway" [Through which device?] | what switches and recorders say |
| a file for this make | "By the open standard only": what that can do stands there, and [Record a device] | picture, name, time, texts |
| the right time on this computer | "This computer's clock is 14 min off: no camera's clock is judged" | everything else |
| Nocturne itself, for a while | "Nobody was watching 22:10 to 06:55" on the line, in events and in the night's proof | the recorder's film of that time |
| HTTPS, in a browser elsewhere | "This browser shows moving pictures only over HTTPS or on this computer itself", the two ways (a certificate, the desktop program), and nothing about how to switch a protection off | a still every few seconds |
| a server, and a phone in the hand | "A phone needs the server edition of Nocturne, or this computer to serve it": the two ways, one link each | the desk |
| discovery | *Add by address*, *Import* | everything else |
| the monitor | "Nothing watches these cameras by itself" | *Test now* |
| the vault locked | "The vault is locked: no picture, no reading" [Unlock] | lists, places, network causes, clips |
| the makers' search port taken, a firewall here | "Another program on this computer holds the search port 37810" · "Nothing at all was heard, not even a switch: probably the firewall of this computer" [How to allow it] | reading switches |
| no H.265 on this computer | the ladder above | light pictures, stills |
| sound or gamepad in this window | the button is not there, *Video on this computer* says why | everything else |

## Rights, visits and the assistant

The names are those of `spec-people.md`; until it lands everybody is "This
computer", or whoever holds the server's token, and may do all: Settings says
so in one sentence. What holds before that: a ticket is the secret of one view,
good once, for half a minute and for nothing else; whose session it belongs to
is checked from P1b on, and so is every line below that names a right.

* **Who watches need not see the network.** A guard holds `cameras.watch` and
  `cameras.steer` and not `see`. So all a wall and `/watch` need answers to
  `watch` alone and holds no address, MAC, serial number, switch or port. Her
  sentence is the short one: "ATTIC-B without power or cable, 8 cameras, since
  10:41. R. is on it."
* **Without `see` or `watch` no name, without `watch` no picture**, not even a
  small one in a list, an alert or a search.
* **Keeping is not taking.** Keep, *Something is wrong here* and *into the open
  case* need `watch`: whoever sees something must be able to hold it. Opening
  what was kept needs `back`; whatever leaves this machine needs `copy`: film
  and a package with a reason, a still written down and not questioned. *Asked
  of People: this line, split so.*
* **Who else signs in** (`accounts`, `sessions`, the names of whoever holds a
  full camera) is for `logins`. Others read "NVR-1 and one more", and
  `left_out` says what they were not given.
* **Listening** is `watch` and the building's own switch. Where it is not
  allowed the sound track is not even set up, so no view, clip, copy or stand-in
  can hold it.
* **A relay may open a gate.** It has a right of its own, asked of People;
  before People it is `manage`, and it answers nobody until a person has written
  what it switches.
* **Pictures leave this computer only when that was allowed once**, at that
  computer (`pictures_over_server`), under the sentence who will be able to see
  them. Over plain HTTP from elsewhere no ticket is given at all.
* **Days**: the number of days a grant of `back` carries holds for film, small
  pictures, clips and copies alike. Beyond it: "You may look back 7 days", never
  "nothing recorded".
* **Held to Building B**: cameras whose place there a person *wrote* (Places
  answers nothing else). A place that only follows from the network gives nobody
  a right; "write it for these 40" is offered to whoever may. Everything counts
  only what the caller may see and says so: "18 of 40 shown".
* **What stays open holds a lease** (`app.hold`), a track, a film, a dome in
  hand, a talk, a copy, each on its right where its camera stands. A right taken
  away ends it within a second, one run out within ten.
* **Work for everybody** runs as Nocturne itself: readings, causes, alerts, the
  nightly proof. A rule may do only what its author may do, asked anew each time
  it runs; when the author is gone it stands still and says so.
* **Called beyond the caller's rights**, for the list of People, a test each:

| Serving | May call | Only |
|---|---|---|
| `cameras.view.*`, `cameras.still`, `cameras.back.*` | the vault, for the everyday login | for this one lens; no answer holds it |
| `cameras.wrong_here`, `cameras.clips.start` | `cameras.cases.save`, `alerts.raise` | the case it opens, the clip it begins |
| `cameras.fitted` | `cameras.save`, `porttest.act` | the reference picture, the note, the port of this one camera |

* **Visits.** Kind `camera`: one camera, or a chosen selection of 20 at most,
  until a date: `cameras.job`, the view (these lenses, no sound),
  `cameras.fitted`. Ticks: *picture* · *what it should see* · *where it hangs* ·
  *may say "done"*. Never the past, another camera, a recorder, an address, a
  setting, a login; and a visit keeps nothing here. Its page asks every five
  seconds, for a visit hears no events. Kind `package`: one finished copy, five
  fetches, a password beside the link, an end. That is an exception from "no
  visit reaches a recording", off until the owner allows it; without it the file
  is handed over by hand.
* **The assistant** has `look_up_cameras` (one tool over the starred methods),
  `why_is_it_down` (`cameras.test`, asks first) and `draft_camera_change` (asks
  first, ends as a draft in Changes). It never opens a stream, takes a still,
  steers, speaks, plays, copies, tries a login, touches rules or arming, and
  sees no ticket, no account name and no reason a person gave for watching. A
  picture reaches it when a person puts one into the question; the dialog shows
  the picture and says where it goes, each time. Names and notes reach it as
  quoted data.

## What must hold

**Speed**, with 1,000 cameras, 40 recorders and 200 switches made by the test:
200 rows of `cameras.list` with place and lamps in 100 ms, `cameras.summary` 20,
search 50; the place lines of all of them 300 ms after a switch was read; one
device read again rebuilds its own row. A round of readings in which nothing
changed writes nothing but its time. A time line of a day for 16 lenses from
what is kept: 100 ms. 100 of 500,000 events: 100 ms. *Test now*: ten seconds,
whatever hangs. The plan for 200 addresses: 60 s, eight at a time, the store's
lock held half a second at most.

**The picture**: a tile somebody else already watches shows its first picture in
300 ms, any other one second after its first whole picture came. 64 light
streams of 512 kbit/s to 16 windows cost Nocturne one processor core at most,
because it passes bytes and touches no picture. 200 lost streams are back 30 s
after the power, with at most eight sign-ins a second. A source keeps 8 MB at
most, that of the selected tile 16 for its last 30 seconds, all together 128;
the test sends 8 Mbit/s.

**Limits**, each refused in words with its number: 2,000 cameras, 256 channels a
recorder; 64 tiles a window, 4 windows a session, 64 attached to a server; per
device the streams its profile allows, one of them always left for its recorder;
as many films as a recorder was seen to give, and one copy; 500 devices a
change; 24 hours and 16 lenses a copy, with the space looked at before; names
cut nowhere: what a make does not take is refused before it is sent.

**How a camera is asked.** By the four lanes of "Doors", and by nothing else:
one question at a time (more only where its file says so), 100 ms between two,
connections closed after 5 s without use; streams, its events and a *stop*
beside them, never behind them. A question is never repeated by itself but the
one with a used-up challenge, a setting never. At most two questions a second to
all recorders together in the nightly round; nothing at all to a device marked
*leave alone*. A restart, a firmware change and a copy each keep the round away
from that device, and **while its firmware may be being written nothing of ours
cuts its power**. *What Nocturne asks devices* lists every question with its
rhythm and a switch.

**Security.** A camera is not trusted, and neither is what claims to be one.

* An address a device names (in a redirect, a stream description, a snapshot or
  service address) is used only if it is this device's own; else it is an error
  with both addresses. The search's answers are claims and nothing signs in on
  their strength; at a new or changed address nothing signs in by itself until a
  switch or a router shows this MAC there.
* Digest only. Basic gives the password away and needs a person's yes for this
  one device, with TLS or without. The first certificate is shown with its
  fingerprint where somebody signs in there first; another one later stops every
  sign-in there, as a changed host key does, and in the same dialog: "another
  certificate, or another device" [Keep refusing] [Trust the new one]. From
  HTTPS nothing falls back to HTTP by itself.
* **Answers are data, and each has its limit**, a constant with its reason where
  it is read:

  | What | At most |
  |---|---|
  | XML, no DTD, no entities | 4 MiB, 32 levels, 200,000 elements, 64 KiB a text, 512 attributes on one element; a search 20,000 results and two minutes |
  | JSON, `key=value` text | 4 MiB, 32 levels, 200,000 lines or fields |
  | the head of an answer | HTTP 64 KiB, RTSP 16 KiB and 100 lines; an address 2 KiB |
  | a stream's description · its tracks | 64 KiB · 16 |
  | one part of a many-part answer (events) | 1 MiB, and a beat every 20 s |
  | one picture as it travels | 8 MiB; no viewer is sent a larger record |
  | one picture as it is decoded | 64 megapixels and 16,888 points a side, read from the stream's own parameter sets or the JPEG's head before anything opens it; more is refused on that tile alone |
  | bytes that are not the protocol | 1 MB, then the connection is closed |
  | a fetched stretch of film · a film file from elsewhere | what its list says and a tenth more · 8 GB |

  A picture is shown only if its first bytes say JPEG or PNG. All parsers are
  fuzzed for a few seconds in each run, from a fixed seed, and a hostile test
  camera sends one of each.
* **One function a form** makes foreign text harmless, `spec-physical.md`'s
  `escape` with five more: a file name on Windows (`CON`, a trailing dot, `:`),
  a line of a list of sums, XML as text and as an attribute, a value in a
  request, a line of a playlist. The same hostile names go through every one.
* A device's own web page opens in the system's browser, without a login in its
  address, never inside our window.
* Secrets: one list of what carries one (`secret` in the profiles) for answers,
  copies, logs, errors, exports and the assistant; and before anything a device
  said is kept or shown, the very secrets of that request are taken out of it
  as they are, percent-encoded and in base64. A login in the path or the query
  of an address is recognised and goes to the vault. A stream address with a
  login exists only inside the engine; its `Debug` and `Display` leave it out.
* **Nothing here waits for a caller**: no TCP port at all, and UDP only while a
  search runs.

**Privacy.** Watching, looking back, listening and copying are written down for
a year: who, which lens, from, to, why; one's own lines are open to everybody,
those of others to `audit` alone. The newest picture of each camera is kept only
after a person said yes. Privacy masks are never worked around, and one that is
gone or smaller is a finding. Listening is off for each building until somebody
allows it. No face, gait or plate is recognised, no person counted, by us.
Clips, copies, cases and events have an end; what goes is said a week before.
Marking a lens as private, switching the keeping off, exchanging or taking out a
camera deletes what is kept of that lens at once.
The *register* (S27) says for each camera what it is for, which area it sees,
how long film is kept, and whether a sign hangs there.

### To try it, and how continuous integration proves video

**Lab nodes** `camera` and `recorder` (kinds of the simulator; the unmanaged
switch comes with Places): a MAC that can be set, an address or the factory
one, watts by day and with lamps, a start-up time, a small frame a minute,
nothing but seed and lab time in it; the recorder with sockets of its own and a
private network behind them, channels, spans it recorded, a clock. As a device
each has a real profile, `transport: none` and its `lab`: that field, not the
transport, leads `connect::stream` into the lab. It is marked LAB on every tile
and stays out of the counts of the real network. The monitor asks it as it asks
a real one, by a knock at port 554, only through the lab. Connections and
searches start at the lab's own node `nms`, and `SimConnector::stream` and
`.ask` open only what that node can reach: a pulled cable cuts the picture in
the middle, and a search hears nobody behind it.

**The test camera** is one small server in `nocturne-video`, feature `camera`,
that speaks RTSP over any byte stream and hands every web request to a function
it is given. The answers are data beside the profiles, one documented answer a
request ("What a simulated device answers"), compiled in with the same feature,
and a small table for each make: paths, clock, dialect. So it proves our reading
of the document, not the camera, and never lifts *unverified*. It misbehaves on
command, by a word in a test and a menu in the lab:

`refuses` · `locks after five, by account, by address, tells until when or not`
· `full` · `silent, connection open` · `closes in the middle` · `rubbish between
messages` · `second answer stuck behind the first` · `used-up challenge` · `400
to a keep-alive` · `loses packets` · `starts without a whole picture`, `never
sends one`, `sends one every ten seconds` · `another size from now on` · `grey
filler of a recorder` · `clock 47 min behind`, `jumps`, `no summer rule` · `film
with a hole`, `film in local time over the autumn night` · `says yes and does
nothing`, `takes a near value`, `restarts when told a stream` · `new address,
the answer lost`, `comes back at another one`, `never comes back` · `another
serial number at its address` · `event stream dead without a word` · `goes on
turning` · `one TCP connection reaches another camera than the last` · `repeats
the request in its error` · `one thing too large`, for each line of the limits
above

**The picture.** No camera's picture is ever decoded or encoded here; the test
camera writes its own. **What ships with the lab sends JPEG** (blocks of one
brightness each, which need no encoder): every window can show it, and nobody
asks a licence for it. **In the tests** it writes H.264 and H.265 as well, about
350 lines of our own, behind the feature `testing`, which nothing that ships
switches on: a whole picture of raw 16×16 blocks, then pictures that say
"nothing changed" but where something did; legal, uncompressed, no codec
library. In both the top row is 20 cells, black or white: the picture's number
in bits; below it the camera's number, its clock and LAB. A program can so read
from the *painted canvas* which camera, which picture, which second is shown: a
frozen, swapped, skipped or falsely live picture cannot pass.

| Layer | Runs | Proves |
|---|---|---|
| engine, no network | every `cargo test` | packets, parameter sets, MP4 and `.dav`, by bytes |
| engine against others | the same, skipped with a reason where it is missing | `ffprobe` reads our camera and our files; a tool of the test, never of the product. Small files it judged once lie beside the tests, so that a computer without it still compares bytes |
| feature through `App::rpc`, time held | every run | one connection for ten viewers, tickets, leases, refusals, reconnecting |
| page, by unit tests | vitest | the record parser on cut and joined pieces, every line of the tile table, the ladder |
| **whole way** | Playwright against a real server with the ready lab | below |
| by hand, once a release | the self-test page | WebView2, H.265, chips, sound, real cameras: a table in `docs/STATUS.md` with the date each was last seen working, and by nobody claimed before |

*The whole way*, begun by S10 on its own page and lengthened by whoever adds a
part: nine tiles open; the numbers are read off the canvases (`sample(track)`,
in test builds and the self-test): they rise, none comes twice, the newest is at
most 15 behind what the camera sent; one camera falls silent: its tile says
*Stopped* within 8 s and eight go on; it comes back within 5; one camera behind
a slow pipe loses the word *Live*; a hidden page has no viewer after 12 s; an
H.265 lens shows its light picture and says why (S10) · another layout makes no
new connection (S16a) · five seconds are kept, fetched and played in a
`<video>`, and the number read again (S18). The Chromium that Playwright brings
decodes H.264 on every system: if it is missing the test *fails*, it does not
skip. Judged by numbers and counts, never by "within 100 ms". These tests are a
project of their own in `ui/playwright.config.ts`, with one worker, because the
others run side by side; no sound device is needed.

**The ready lab "Two buildings, twenty cameras"**, offered on the empty page, is
what all browser tests here use: SW-CORE and SW-B2, both read by command line,
because nothing in the lab answers SNMP yet · SW-B2 with PoE and a budget of 60
W · ATTIC-B, a box of 8 + 2 on SW-B2 port 12 with eight cameras · ATTIC-EAST, 4
+ 1, on ATTIC-B with three · **one camera alone behind a third box** on SW-B2
port 9, which looks exactly like a camera plugged in directly · **one camera plugged in
directly**, SW-B2 port 7, which gives it its power · a radio link to
a gate house with a box and two cameras · NVR-1 and NVR-2, one of them with
three cameras on its own sockets; the one gives a single film at a time, the
other four · one camera with an old password in NVR-1, one with a clock 61 min
slow, two still at the factory address · a printer, a telephone, an unknown
thing · `nms`, where Nocturne stands. Switches have their buildings; names,
boxes and who hangs where are not filled in: that is the exercise. *Pull a plug
· Cut the power · Move a camera · Make it misbehave*.

## Tests

By name, by delivery; those of S1, S2, S7 and S12 stand in `spec-identify.md`. A
test that would still pass if the feature were deleted is not one. *(canvas)*
reads the number painted in the picture; everything of a feature goes through
`App::rpc`. Each delivery adds its rows to the suite's method test, and its
browser test is `ui/tests/cameras-<delivery>.spec.ts`. Three tests belong to all
of them. They walk a folder, one file a delivery, so that nobody edits a list
somebody else has open (`ui/tests/cameras/<delivery>.ts` and
`crates/nocturne-cameras/tests/walk/<module>.rs`): **the sixteen tasks**,
counted (`ui/tests/cameras-tasks.spec.ts`, begun by S8a; a task counts from the
day its last part is built) ·
`no_camera_is_named_without_its_place`, which walks every screen and every
method that names one (S8a) · `no_method_event_log_or_file_carries_a_secret`,
which looks for a marked password and a marked user name in all of them (S8a).
Two belong to the suite: `the_change_key_is_given_once` (S6a, with two features of the test's own; from
S29 on the change engine is the one that asks),
`every_method_that_changes_something_leaves_a_line` (S8a).

**S3, ONVIF** (`crates/nocturne-onvif`):
`every_question_is_the_bytes_the_standard_writes`,
`an_operation_of_another_class_is_refused_where_it_is_written`,
`an_answer_under_other_prefixes_reads_the_same`,
`the_clock_is_read_before_the_first_login`,
`a_wrong_camera_clock_is_not_taken_for_a_wrong_password`,
`digest_first_then_the_token_never_both`,
`a_service_address_that_leads_elsewhere_is_refused`,
`a_faults_own_reason_survives`, `a_document_type_is_refused`,
`deep_wide_and_endless_documents_are_refused`,
`every_odd_sign_goes_through_every_text_field`,
`a_setting_without_an_answer_is_sent_once_and_stays_unknown`,
`gateway_and_address_go_out_in_the_order_that_keeps_the_way_open` (both
networks),
`a_pull_point_is_renewed_before_it_ends`,
`motion_is_understood_in_three_dialects`, `a_whole_object_goes_back_whole`,
`a_move_always_carries_its_end`.

**S4, video** (`crates/nocturne-video`):
`units_cut_into_packets_come_back_whole_and_in_order`,
`a_lost_packet_waits_for_the_next_whole_picture_and_is_counted`,
`a_real_parameter_set_stops_telling_decoders_to_wait` (both vectors),
`the_changed_parameter_set_differs_in_nothing_else`,
`rubbish_between_messages_is_skipped`,
`a_megabyte_that_is_no_rtsp_closes_the_connection`,
`a_picture_above_the_limit_is_refused_before_anything_opens_it`,
`each_limit_is_met_by_a_camera_that_breaks_it`,
`a_second_answer_is_not_taken_for_the_first`,
`a_keep_alive_refused_is_tried_another_way`, `an_address_never_shows_a_login`,
`a_password_with_every_odd_sign_signs_in`,
`sound_nobody_asked_for_is_not_set_up`,
`a_picture_that_falls_behind_says_by_how_much`,
`a_dav_file_gives_the_pictures_it_holds_and_their_times`,
`a_recording_cut_at_any_byte_keeps_every_whole_second`,
`a_finished_recording_is_a_plain_mp4`, `our_streams_are_legal_h264_and_h265`,
`what_was_judged_once_has_not_changed_by_a_byte`,
`the_camera_that_ships_sends_jpeg_and_nothing_else`, and, where it is installed,
`ffprobe_reads_our_camera_and_our_files`.

**S5, makes as files** (`crates/nocturne-drivers/src/web`):
`the_eleven_files_load` first, then one test for each of the twelve refusals of
the loader, `a_request_called_read_that_writes_does_not_load` before the others;
`every_profile_that_was_there_loads_to_the_same_value`,
`each_built_in_file_says_what_it_never_met`,
`every_request_has_its_documented_answer_beside_it`,
`every_table_agrees_with_the_makers_number_by_number`,
`a_new_make_is_a_file` (an invented one in a folder: loaded, its requests
written, its answers read, a setting rendered),
`a_child_replaces_one_field_and_keeps_the_rest`,
`a_field_the_device_did_not_send_is_never_written_back`,
`channel_one_is_nought_where_the_make_counts_so`,
`an_error_inside_a_good_answer_is_an_error`,
`a_local_time_and_utc_give_the_same_moment`,
`a_password_of_digits_stays_a_text` (`12345678`),
`every_odd_sign_is_written_as_the_make_wants_it` (a name, a login, a password
and a time, in each file, against a test camera that decodes),
`where_the_standard_has_its_own_accounts_nothing_of_it_is_signed` (every topic,
setting, use and operation of such a file),
`a_secret_of_the_list_never_reaches_a_value`,
`every_example_in_the_guide_loads`.

**S6a, streams, logins, certificates** (`crates/nocturne-app`,
`nocturne-transport`): `a_question_waits_for_the_one_before_it`,
`a_stream_never_waits_for_a_question`,
`a_stop_is_sent_while_a_question_hangs`,
`no_more_questions_at_once_than_its_file_allows`,
`a_recorder_gives_sixteen_streams_while_it_is_asked`,
`one_refused_login_stops_every_automatic_question_on_every_protocol`,
`a_list_of_its_own_stops_its_own_way_only`,
`the_third_try_is_never_sent_until_the_lock_was_read`,
`once_it_was_read_the_last_try_is_never_sent`,
`forgetting_lifts_the_stop_and_not_the_count`,
`not_allowed_for_this_account_is_no_refusal`,
`a_used_challenge_is_no_refusal`, `a_refusal_is_remembered_across_a_restart`,
`a_new_address_is_signed_in_to_only_after_a_switch_showed_its_mac`,
`another_certificate_stops_every_sign_in`,
`https_never_falls_back_to_http_by_itself`,
`a_password_in_clear_needs_a_yes_for_this_device`,
`a_stream_goes_through_the_jump_host_of_its_device`,
`what_a_device_repeats_of_our_secret_is_taken_out` (a camera that echoes the
request in its error), `a_login_in_use_is_not_deleted_in_silence`,
`a_connection_into_a_lab_without_a_lab_says_not_in_this_build`.

**S6b, questions in a make's own words** (`crates/nocturne-app`):
`every_request_of_every_file_and_the_standard_is_refused_at_the_two_wrong_doors`,
`a_redirect_never_receives_a_login`, `our_requests_never_go_through_a_proxy`,
`the_log_names_the_request_and_not_its_line`,
`a_make_that_hangs_up_after_each_answer_is_asked_again_by_a_new_call`,
`a_recording_of_a_device_writes_nothing_and_holds_no_secret`.

**S8a, my cameras** (`crates/nocturne-cameras`):
`a_camera_is_one_row_from_whichever_way_it_came`,
`a_camera_nobody_signed_in_to_has_its_switch_port_and_building`,
`the_row_says_where_it_hangs_or_why_that_is_not_known`,
`a_list_from_a_spreadsheet_becomes_cameras_and_its_passwords_do_not`,
`a_list_is_gone_from_the_disk_once_it_was_read` (the marked password is looked
for in every file), `an_address_typed_with_a_login_is_kept_without_it`,
`a_camera_without_an_address_is_no_failure`,
`an_empty_text_finds_no_camera_without_an_address` (in the core),
`a_claim_never_moves_a_camera_of_the_inventory`,
`a_name_with_letters_missing_is_found`,
`an_undone_edit_leaves_what_others_wrote`,
`a_name_that_wants_to_be_code_does_no_harm_in_any_form`,
`a_step_refused_at_its_second_camera_leaves_the_first_as_it_was`, and in
`wrong_place.rs` a test for each way to be sent to the wrong building. In the
browser, on rows that are typed and pasted: this delivery needs no lab.

**S8b, signed in and read**:
`one_login_is_tried_on_two_and_then_once_on_each_and_the_sum_is_said`,
`refused_empty_and_could_not_ask_are_three_things`,
`the_same_address_with_another_serial_is_another_camera`,
`a_camera_that_moved_to_a_new_address_is_the_same_camera`,
`each_reading_carries_its_age`,
`who_else_signs_in_is_told_to_whoever_keeps_the_logins`,
`a_reading_that_failed_leaves_the_last_one_with_its_age` (in the core, for any
topic), `what_a_camera_says_of_itself_stands_on_the_page_of_every_device`,
`a_still_is_kept_only_where_somebody_allowed_it`,
`marking_a_lens_private_deletes_what_was_kept_of_it` (one case each: private,
neighbour, keeping switched off, taken out, exchanged, another direction),
`a_lamp_that_was_never_asked_is_not_green`,
`the_standards_requests_are_one_list_in_both_engines`.

**S9a, where they are**:
`a_building_set_on_a_switch_reaches_every_camera_behind_it`,
`a_building_saved_is_right_on_every_open_page_within_a_second` (a list and a
page open, from S16a on a wall as well; no device asked),
`a_box_nobody_can_ask_gives_its_building_and_no_port`,
`a_lone_camera_behind_a_box_is_not_called_exact`,
`a_port_is_exact_when_it_gives_this_camera_its_power_or_a_person_said_so`,
`naming_one_port_places_nine_cameras`,
`the_counts_exclude_each_other_and_add_up`,
`a_move_needs_the_old_switch_read_again_without_it`,
`a_camera_that_moved_says_so_until_somebody_has_seen_it`,
`a_camera_that_announces_itself_makes_no_uplink`,
`without_places_the_switches_site_is_the_building`,
`what_was_written_here_goes_over_to_places_once`,
`the_first_rungs_stop_at_the_broken_one`,
`forty_names_by_a_pattern_are_seen_before_they_are_kept`.

**S9b, a recorder's list**:
`a_channel_joins_its_camera_by_serial_or_mac_never_by_address`,
`a_channel_the_recorder_calls_disconnected_joins_nothing`,
`one_camera_on_two_recorders_is_one_row`,
`a_recorders_own_sockets_are_told_and_unknown_ones_said`,
`a_recorder_that_is_silent_says_nothing_about_its_cameras`,
`the_change_engine_is_told_which_recorder_uses_a_login`.

**S9c, recorders**: `five_names_of_one_camera_stand_side_by_side`,
`a_channel_whose_camera_is_gone_is_an_open_point`,
`a_disk_in_trouble_is_said_once_with_its_recorder`,
`a_line_where_both_disagree_is_the_finding`.

**S10, live picture** (core `media`, server, shell, page):
`a_ticket_opens_once_within_thirty_seconds_and_for_one_view`,
`nothing_can_be_asked_for_through_the_media_channel`,
`pictures_leave_this_computer_only_after_somebody_allowed_it_there`,
`no_ticket_is_given_over_plain_http_from_elsewhere`,
`ten_viewers_are_one_connection_at_the_camera`,
`a_slow_viewer_does_not_slow_the_others`,
`closing_the_last_viewer_hangs_up_after_ten_seconds`,
`two_hundred_cameras_do_not_come_back_in_the_same_second`,
`the_same_piece_can_be_fetched_twice_and_another_ends_the_view`,
`live_is_taken_away_a_second_and_a_half_after_the_last_picture` (canvas),
`a_picture_that_falls_behind_is_not_called_live` (canvas; a camera behind a slow
pipe), `one_picture_that_is_too_large_leaves_the_other_tiles_alone`,
`every_state_has_its_words_and_no_others` (all 24),
`the_dots_stand_when_the_painter_stands`,
`a_quiet_corridor_is_not_called_frozen`,
`h265_nobody_can_show_falls_to_the_light_picture_and_says_so`,
`the_list_of_a_tile_holds_every_key`,
`looking_never_writes` (a day of watching against a camera that counts writes:
none), and *the whole way* of "What must hold".

**S11, cameras in the lab** (`nocturne-netsim`, `nocturne-lab`):
`a_lab_with_cameras_replays_the_same`,
`a_pulled_cable_cuts_the_picture_in_the_middle`,
`a_connection_and_a_search_begin_where_nocturne_stands`,
`a_new_address_moves_the_camera_in_every_table`,
`a_switch_over_its_budget_refuses_the_last_port`,
`every_way_to_misbehave_is_seen_by_who_should_see_it`,
`a_search_in_a_lab_sends_nothing_to_the_real_network`,
`the_monitor_knocks_at_a_lab_camera_as_at_a_real_one`,
`the_ready_lab_holds_what_its_page_says`,
`a_lab_camera_counts_nowhere_among_real_ones`; and the lab tests of whatever
landed before it (in the order for few hands: those of S7 and S9a).

**S13, why it is dark**: `one_test_for_each_cause_of_the_ladder` (a table: facts
in, first line out), `nothing_behind_the_broken_rung_is_asked`,
`a_box_without_power_is_one_alarm_naming_eight`,
`the_first_missed_answer_keeps_what_the_port_said`,
`a_recorder_that_is_refused_is_found_from_its_own_word`,
`an_old_password_is_said_only_after_a_change_of_ours`,
`one_colour_is_said_only_by_a_window_that_shows_it`,
`our_own_broken_way_is_not_the_cameras_fault`,
`a_restart_we_made_rings_nobody_until_its_usual_time_is_over`,
`three_left_behind_after_the_power_is_back_become_alarms`,
`power_is_named_only_where_a_switch_was_asked`,
`a_restart_at_a_box_is_never_offered`,
`a_silent_camera_in_the_middle_of_a_firmware_change_keeps_its_power`,
`a_clock_is_compared_with_its_own_doubt`,
`the_answer_comes_within_ten_seconds_whatever_hangs`.

**S14, settings through the pipeline** (`crates/nocturne-changes`), each kind
with its success and its way back: `old_plans_keep_their_hash`,
`the_hash_covers_only_what_the_plan_touches`,
`https_or_http_is_part_of_the_hash`,
`a_setting_changed_since_the_plan_leaves_this_camera_alone`,
`done_is_what_was_read_back_not_what_was_answered`,
`a_yes_that_did_nothing_is_tried_once_more_and_then_put_back`,
`a_refused_step_puts_the_earlier_ones_back_in_reverse`,
`every_setting_of_every_file_is_sent_exactly_once` (answered with nothing, with
half an answer, with rubbish),
`a_write_is_repeated_only_after_a_read_showed_no_effect`,
`killed_at_every_byte_it_knows_afterwards_what_happened`,
`only_the_fields_asked_for_change_and_whole_objects_go_back_whole`,
`an_object_with_a_secret_in_it_comes_back_with_the_same_secret`,
`a_near_value_is_said`, `another_serial_number_is_never_written_to`,
`a_plan_for_an_address_without_a_serial_number_is_refused`,
`two_changes_that_share_a_recorder_wait_for_each_other`,
`no_answer_about_a_recorder_is_a_hit`,
`unverified_is_agreed_to_by_make_and_operation`,
`a_setting_of_a_make_that_came_as_a_file_goes_the_whole_way`,
`shorter_keeping_asks_for_typed_words`,
`the_last_administrator_cannot_be_removed`,
`the_assistant_cannot_apply_either_kind`,
`a_step_by_hand_turns_green_only_by_reading`.

**S15, set up one**: `every_group_shows_value_age_and_what_it_shall_be`,
`what_was_never_read_cannot_be_edited`, `nothing_the_camera_refuses_is_offered`,
`a_picture_setting_is_seen_before_and_after_and_taken_back`,
`dragging_sends_nothing_and_trying_is_a_small_plan`,
`the_cost_names_the_uplink_and_the_days`,
`one_dialog_is_the_plan_where_nothing_protected_is_hit`,
`a_new_address_is_proven_by_its_serial_number_there`,
`an_address_in_use_is_refused_before_the_approval`,
`an_address_no_device_may_have_is_refused` (network, broadcast, gateway, ours, a
lease range), `an_address_out_of_reach_wants_other_witnesses`,
`the_gateway_is_read_back_before_the_address_goes`,
`a_camera_nowhere_to_be_found_is_lost_with_its_port_named`,
`whoever_is_let_in_is_the_address_the_camera_sees`,
`ports_work_after_a_restart_and_the_plan_says_so`,
`a_password_a_recorder_signs_in_with_waits_until_it_has_its_own`,
`the_new_password_is_in_the_vault_before_it_is_sent`,
`a_login_is_not_deleted_while_its_change_runs`,
`the_standard_is_not_asked_with_a_login_it_never_had`,
`when_neither_password_works_nothing_more_is_tried`,
`a_first_password_nobody_published_is_a_step_by_hand_that_is_noticed`,
`copies_are_compared_in_words_and_name_who_did_it`.

**S16a, the wall**: `a_view_of_a_building_follows_the_building`,
`another_layout_makes_no_new_connection`,
`a_tile_that_stays_keeps_its_stream`, `enlarging_shows_a_picture_at_once`
(canvas), `hidden_tiles_get_nothing`,
`a_full_uplink_is_said_before_the_view_opens`,
`what_a_view_costs_is_asked_once_and_again_when_it_grew`,
`a_wall_gives_in_in_the_written_order_and_says_so`,
`one_key_covers_every_picture`,
`the_state_word_stays_when_the_tile_is_small`, `the_wall_by_keys_alone`,
`from_an_empty_program_to_forty_cameras_with_building_and_picture` (it signs in,
so it comes with S8b where that lands later than this).

**S16b, tours, windows, the guard's page**: `a_tour_never_takes_a_held_tile`,
`the_next_page_is_open_before_it_is_shown`,
`a_window_comes_back_where_it_stood`,
`a_restart_ends_in_the_wall_or_in_the_sentence_why_not` (a vault that opens by
itself, and one that waits for a person).

**S17, looking back**: `ten_minutes_ago_is_by_our_clock` (a camera 47 min
behind; canvas), `not_recorded_and_could_not_ask_never_look_alike`,
`the_autumn_hour_is_there_twice`, `a_clock_that_was_set_offers_both_moments`,
`the_difference_of_that_day_counts_and_not_todays`,
`it_never_jumps_to_another_time_in_silence`,
`a_recorder_that_gives_one_film_plays_one_and_shows_the_moment_on_the_others`,
`a_recorder_that_gives_four_plays_four`,
`backwards_goes_from_what_lies_here`,
`the_whole_wall_goes_back_to_one_moment`,
`the_last_seconds_need_no_recorder_and_the_tile_says_how_many`,
`film_older_than_allowed_is_not_called_unrecorded`,
`one_shaky_answer_does_not_empty_the_line`,
`a_card_fills_the_hole_the_recorder_has`.

**S18, keeping and handing out**: `a_clip_cut_off_plays_to_its_last_second`,
`a_clip_from_a_building_without_listening_has_no_sound`,
`the_recorders_own_file_says_that_it_holds_sound`,
`a_full_folder_takes_nothing_a_person_kept`,
`nobodys_clip_makes_room_for_another_persons`,
`film_has_an_end_and_keeping_without_one_wants_a_reason`,
`a_clip_says_where_the_camera_hung_then`,
`a_copy_is_done_only_when_it_was_read_back`,
`a_copy_goes_on_after_a_restart_with_what_is_missing`,
`one_changed_byte_is_found_with_the_sums`, `a_copy_without_a_reason_is_refused`,
`the_page_for_the_receiver_names_both_clocks`,
`a_covered_face_cannot_be_uncovered`,
`a_film_file_from_elsewhere_plays_steps_and_becomes_mp4`,
`another_player_gets_one_start_in_a_minute`,
`the_package_opens_in_another_browser` (the film played, its numbers read).

**S19, set up many at once**:
`whatever_breaks_at_whatever_step_the_word_is_true` (every step × every fault),
`the_counts_always_add_up`, `the_first_of_every_model_goes_alone`,
`the_first_camera_of_every_new_network_goes_alone`,
`a_lost_camera_stops_new_ones`, `two_that_swap_go_over_a_free_address`,
`cameras_that_share_an_address_go_one_at_a_time`,
`two_cameras_that_change_places_between_read_and_write_are_never_mixed_up`,
`a_value_one_model_refuses_is_asked_once`, `two_refused_logins_stop_the_batch`,
`one_line_approves_these_two_hundred_and_no_other`,
`a_night_run_needs_a_vault_that_opens_by_itself`,
`the_recorder_never_disagrees_about_a_password_after_a_change`,
`joining_one_camera_leaves_the_other_channels_as_they_were`,
`a_camera_of_another_make_joins_by_the_open_standard`,
`the_channel_taken_out_is_the_one_that_was_read`,
`a_template_carries_no_address_password_name_or_mask`.

**S20, the set-up list**: `a_lamp_is_green_by_proof_only`,
`two_boxes_that_appear_together_are_not_guessed`,
`the_list_goes_on_tomorrow_where_it_stopped`,
`two_hung_in_each_others_place_are_one_sentence`,
`a_new_box_gets_everything_and_a_list_of_what_it_could_not`,
`it_proves_what_another_program_has_set`. In the browser: sixty new cameras,
faults included.

**S21, is it recorded**: `five_seconds_are_opened_not_only_listed`,
`a_hole_carries_the_networks_story_or_says_none_is_known`,
`a_quiet_night_on_movement_is_not_called_a_hole`,
`a_plan_nobody_could_read_says_cannot_say`,
`a_recorder_not_asked_is_not_a_bad_night`,
`days_kept_too_short_need_a_promise_to_be_said`,
`a_marked_stretch_warns_before_it_is_overwritten`,
`the_round_never_disturbs_a_copy`,
`the_stand_in_ends_by_itself_and_says_what_it_missed`,
`the_stand_in_makes_room_first_and_holds_no_sound_nobody_may_hear`.

**S22, what happened**: `a_dead_event_stream_is_a_gap_and_not_calm`,
`forty_of_a_kind_are_one_row`, `a_rule_tried_on_what_was_kept_tells_nobody`,
`a_number_of_rings_names_its_days`,
`no_rule_opens_a_door_or_changes_a_setting`,
`an_alarm_never_replaces_the_picture_somebody_holds`,
`the_alarm_tiles_keys_work_only_with_its_frame`,
`nothing_for_so_long_counts_only_while_somebody_listened`,
`quiet_ends_by_itself`, `something_is_wrong_keeps_the_minute_before`.

**S23, steer, hear, speak**: `a_dome_stops_when_the_page_is_gone`,
`a_dome_stops_after_nocturne_was_killed`, `a_second_hand_is_told_who_steers`,
`an_unconfirmed_stop_is_said`, `one_press_is_one_step`,
`the_lamp_goes_out_by_itself`, `a_lamp_left_on_goes_out_at_the_next_start`,
`a_relay_nobody_described_is_refused`, `the_siren_wants_a_reason`,
`listening_is_off_until_a_building_allows_it`,
`speaking_ends_with_the_button_and_is_written_down`,
`speaking_to_eight_names_each_of_them`,
`a_click_in_the_picture_turns_there_only_where_the_dome_can`.

**S24, care**: `firmware_goes_to_one_of_a_model_first`,
`a_file_without_a_note_is_refused`, `a_file_for_another_model_is_refused`,
`done_is_the_new_version_after_the_restart`,
`a_camera_being_written_is_never_switched_off_by_us`,
`a_firmware_change_compares_settings_after`,
`house_rules_change_nothing_by_themselves`, `an_excuse_ends`,
`a_turned_lens_is_seen_beside_its_reference`,
`a_fault_of_a_whole_model_is_said_with_its_numbers`,
`accounts_a_person_does_not_know_are_shown`.

**S25, on site**: `a_visitor_sees_one_camera_and_nothing_else`,
`a_visit_keeps_nothing`, `the_best_sharpness_is_kept`,
`looks_right_keeps_the_reference`,
`steps_without_a_network_are_kept_and_that_is_said`.
**S26, plans**: `a_spot_names_the_cameras_that_see_it_and_says_estimate`,
`a_plan_has_its_list`, `thin_mode_takes_a_tenth`,
`the_neighbours_show_the_same_moment`.
**S27, papers**: `every_report_says_who_could_not_be_asked`,
`no_paper_holds_a_password`, `a_figure_not_measured_has_its_tilde`,
`the_support_file_names_no_secret`.
**S28, more makes**: `a_make_needs_no_line_of_rust`, and for each file its
recorded or documented answers under `crates/nocturne-drivers/tests/web/<id>/`.

**S29, a port's power** (`crates/nocturne-changes/src/port`):
`a_port_is_switched_on_again_after_the_program_was_killed`,
`a_vault_that_waits_says_which_port_is_still_dark`,
`a_login_that_may_not_write_is_found_while_the_port_is_still_on`,
`on_is_sent_until_it_is_read_back`,
`a_port_with_a_second_address_is_not_switched_off`,
`an_uplink_is_refused_with_its_reason`,
`an_address_that_changed_since_the_plan_stops_it`,
`port_and_row_are_tied_again_right_before_the_write`,
`nothing_but_these_objects_is_ever_written` (an agent that writes down every
SET), `commands_and_snmp_make_the_same_plan`,
`the_reading_login_is_never_used_to_write`.

**S30, first password by request**: `it_stays_locked_without_a_recording`,
`what_is_sent_is_the_recording_byte_by_byte`,
`the_first_password_is_in_the_vault_before_it_is_sent`.

**S31, a standing permission**: `it_stops_after_two_a_day`,
`another_address_on_the_port_ends_it`,
`it_waits_longer_than_the_longest_write_of_the_profile`,
`it_is_refused_where_a_person_must_open_the_vault`,
`every_use_is_one_line_with_whose_permission_it_was`.

**With People.** Four tests wait for the caller to have a name; until then the
deliveries they belong to say in their answer that these are open. With P1b:
`a_ticket_opens_only_for_whom_it_was_made`,
`who_watched_what_is_for_audit_and_oneself` (S10). With P2:
`a_guard_sees_names_and_pictures_and_no_address` (S16b),
`a_rule_may_do_only_what_its_author_may` (S22).

## Compared with the four programs of the two makers

ConfigTool and EZTools set up (A), SmartPSS and EZStation watch (V), and both
do things that are not about cameras (X). From their public manuals, read on 25
December 2026; only names and ideas were taken. Every feature found there has
its line; "**not**" gives the reason.

| | What they have | Here | D |
|---|---|---|---|
| A1, A2 | search of one's own segment; ranges, 40 at once | all makes in one search, every network card, all networks the routers know, and the tables of the switches without a packet; a search that finds nothing says why | S7 |
| A3 | add by address or by the maker's cloud number; one default login for all | by address, name, list, from the search, from a recorder's list; a login is tried once and only if chosen. **Not** by cloud number: it needs the maker's cloud | S8a, S8b |
| A4–A6 | lists in and out, filter, sort, select | any table pasted or read, columns recognised; export with switch, port, building and what is not known; filter by place, state, cause; IPv6 devices like others | S8a, S9a |
| A7 | projects, one for a customer | sites and tags; an interrupted search or set-up is there tomorrow; a second network is a second data folder | S7, S20 |
| A8–A10 | details; own web page; a look at the picture | the page of a camera, its page in the system's browser, its picture beside its port | S8b, S10 |
| A11 | cameras behind a recorder's own sockets | each listed with recorder, channel, and socket where the recorder tells | S9b |
| A12 | first password, recovery address, for many | the ways in order, each with its presses: once for all through a recorder that gives new cameras its own; on the camera's page, three presses each, which Nocturne notices and goes on by itself; with the maker's tool once for all. **Not** by a request of ours: neither maker publishes one; it comes when a recording proves it (S30). The recovery address is set on the camera's page | S15, S20, S30 |
| A13 | one address; IPv6; speed of the network port | checked before, exact serial number expected, proven, one way back. IPv6 and the port's speed are shown where read, and set on the camera's page or as one raw setting | S15 |
| A14 | a run of addresses, counted up | from what is free, cell by cell if wanted, one approval, proven one by one; the order is that of the list, the shelf or the walk. **Not** all to one address, except back to DHCP | S19 |
| A15 | DNS, ports, SNMP, ONVIF sign-in | settings like all others where published; SNMP by hand | S15 |
| A16, A17 | cloud switch, code for the phone app; safe or old sign-in | cloud on or off, by house rule; safe sign-in as a setting, old one never fallen back to in silence. **Not** the code for the maker's app: it leads into their cloud | S15 |
| A18 | change a password, for many | different old ones, one new or one each, both kept until proven. First each recorder and Nocturne get accounts of their own, once; then nothing is locked out. Where a recorder signs in with the very login: a Dahua recorder by taking the channel out and adding it again, one first; a Uniview or Hikvision recorder on its page, once a channel, each step green by proof | S15, S19 |
| A19 | forgotten password by the maker's procedure | its steps, serial number, the camera's own date, which recorder still gets in. **Not** the code itself: it comes from the maker | S15 |
| A20 | passwords from a table | made by rule, straight into the vault, never in a table | S19 |
| A21, A22 | accounts with fewer rights; allowed and blocked addresses | both, for many, with ourselves and the recorder checked against the list before it is sent | S15, S19 |
| A23, A61 | password of an exported film; player, converter, reader of a recorder's disk | a film file from a stick or a colleague opens here, `.dav` and MP4: it plays, steps and is saved as MP4, the original beside it. A copy from here needs no converter. The package gets no password of its own: a folder of files that open everywhere, with their sums. **Not** the disk reader: the format is not published, and a disk taken out of a recorder is evidence for a laboratory | S18 |
| A24, A25 | time by hand, from this computer, from a time server; summer rule | time server, zone and rule by house rule; the clock compared every hour; set once by a change. **Not** pushing this computer's time every day in silence: it spreads one wrong clock to all | S13, S15 |
| A26 | 50 or 60 Hz | a setting | S15 |
| A27, A28 | names and texts, place on the picture, for many | five names of one camera beside each other, one press to make them one; text and place by drag, for many | S9a, S9c, S15, S19 |
| A29–A32 | coding, picture, day and night by clock, scenes | settings with the camera's own limits, before and after beside each other, cost in megabits and days; day and night by the camera's light, by its input, or by hours of the clock where the make has them (`picture.hours`); scenes only as raw settings where a make has them | S15, S19 |
| A33, A34 | focus helper; motor lens | sharpness as a figure in this window, for the ladder too; motor focus and back to before | S23, S25 |
| A35 | sound input, gain, codec | whether a stream carries sound is a setting; input, gain and codec as one raw setting or on the camera's page: no two makes mean the same by them | S15 |
| A36 | motion: area, how sensitive, when | area drawn on the picture, how sensitive, and its week (`motion.week`), for many; kept when a box is replaced only after a look | S15 |
| A37 | line, zone, objects, faces, counting, heat map | their events are received, shown, used in rules; people and vehicles switched here; the drawing of lines and zones on the camera's page | S15, S22 |
| A38 | card: format, level, what is recorded, filling gaps | state and film of the card; what is recorded, filling gaps; format as a change of its own | S15, S17 |
| A39 | the recorder's week | recording plan as a setting: Dahua on camera or recorder, Uniview on its recorder, Hikvision on its page | S15 |
| A40 | add and remove cameras | join, leave, move. A Dahua recorder by request, a camera of another make by the open standard; a Uniview or Hikvision recorder on its page, one click away, in the order given. Everywhere the same three proofs: all other channels as before, the new one here, film ten minutes later | S19 |
| A41, A42 | mail, dynamic names, file server, multicast, platforms | shown where read; as raw settings, secrets never read; on the device's page else | S15 |
| A43 | restart now, or weekly | now, at night, spread out, with hole announced; a weekly one is a setting of the camera | S15, S24 |
| A44, A58 | defaults, factory state, for one or many | far apart from everything else, each says what it costs, typed name; factory state for one at a time | S15 |
| A45 | configuration out and in | our copy, in words, compared and put back in part, on another model too; the maker's own file kept in the vault where a request is published | S14, S15 |
| A46 | diagnosis file | what it said, cleaned of secrets, beside our own view | S27 |
| A47, A48, A50–A52 | firmware for one, for many kinds, through a recorder, window | file by hash and model, one of each first, at night, settings compared after; through a recorder where its make publishes it | S24 |
| A49 | newest firmware from the maker's servers | the version in use beside what the file shelf holds, and the maker's page one click away. **Not** a silent look at their servers | S24 |
| A53–A56 | templates, *apply to*, replay of one camera's settings, table of operations | *Make like* for any selection, only words every make knows, the whole table with preview, results beside each row | S19 |
| A57 | raw commands to many | one raw setting, one camera, read before and after. **Not** a free line to many: nobody could check it | S15 |
| A59, A60 | disk, RAID, days, lens calculators | from the real settings of real cameras, before each change; disks in a RAID by the usual factor of each level, and it says so; lens by pixels a metre | S15, S26 |
| A62 | houses, doors and stations of intercoms | **not**: the systems made for it do that. An intercom's camera is a camera here | – |
| A63 | simple and full view | one calm page; the rare things behind `⋯` | S8a |
| V1 | open a camera | one press from any list, map, port, alarm; from its number | S10, S16a |
| V2–V4 | layouts, saved views, groups and trees | the same layouts, own ones; views and trees make themselves from places, switches, recorders; shared or one's own; *All cameras* and *Without a place* are ready | S16a |
| V5, V6 | which stream; full screen | by itself, with a key to set it; enlarging shows a picture at once | S10, S16a |
| V7 | tours | pages and single tiles that go through several cameras, by day and hour if wanted, held under the mouse; the next page is opened before it is shown | S16b |
| V8 | a recorder's combined picture | as a stream of a recorder, in thin mode, where the profile has its address (`streams.together`; none has one yet) | S26 |
| V9 | digital zoom, cut-outs | zoom everywhere, live and back; cut-outs as tiles of their own | S16a |
| V10 | snapshots, one or three in a row | one key for one, `Shift+S` for the whole wall. One at an interval is the time-lapse. **Not** three in a row by one press: three presses make three, and any picture of the last 30 s can still be taken afterwards | S10, S16a, S18 |
| V11 | recording here, one or all | *keep* begins up to 30 s earlier and ends by itself; `Shift+K` the whole wall | S18 |
| V12 | the last minutes at once | the last 30 s of the chosen tile without a recorder; further back from the recorder in the same tile | S17 |
| V13 | listen, talk, broadcast, speakers | listen and talk where the camera can; speak to up to eight chosen ones, each named in the question. **Not** to all: one wrong press would speak to a whole site | S23 |
| V14 | dome, box to zoom, presets, scan, iris | the same: click or frame on the picture, pad with its speed, focus and iris, presets as small pictures, a camera's own patrols started and stopped; they are set up on its page | S23 |
| V15 | guard position, hand-over | *home* after so many minutes, or at an hour, sent by us while Nocturne runs; one hand at a time, asked for and given; a dome that always stops | S23 |
| V16, V17 | fisheye made flat; several lenses | flattened in this window; all lenses of a box as one row | S16a, S26 |
| V18 | a fixed camera leads a dome | a click on the plan or the neighbour's picture sends the dome to the preset that sees it. **Not** following by itself on our side: the camera's own function is switched on its page | S26 |
| V19 | colours for this window only | brightness, contrast and colour of one tile (`look`), which says so on the tile; the camera is not touched | S16a |
| V20, V22–V24 | proportions; play style; graphics chip; stream facts | whole, filled, stretched; newest first, always; the self-test chooses; *Why does it stutter?* in one sentence | S10, S16a |
| V21 | rules and boxes over the picture | where the camera sends them over the standard, drawn; else its own burnt-in ones by its light stream | S22 |
| V25 | relays | with a reason, for 60 s, by a hand, and only when somebody wrote what it switches | S23 |
| V26 | several monitors | windows placed where they were | S16b |
| V27 | start where one stopped | start with this wall; what stands in the way after a power cut is said before | S16b |
| V28, V29 | joystick; hot keys | gamepad and joystick; every key can be changed; nobody has to know one | S16a, S23 |
| V30, V31 | text of tills, density, curves | what a recorder or camera delivers as events with text is shown and searched. **Not** drawn over the picture by us: we would have to read what they mean | S22 |
| V32–V35 | maps, maps in maps, picture from the map, alarm on the map | the floor plans of Places with state, cone, live picture; a click says who sees this spot | S26 |
| V36, V37 | film by day and kind; time line | one line a lens with the network's story on it, a calendar with the days that have film; hole and *could not ask* differ | S17 |
| V38 | the same moment on several cameras | up to 16 on one clock, ours. As many play as this recorder gives, which is learned; the others show the same moment as a picture | S17 |
| V39 | speed, picture by picture, backwards | 1/8 to 16, both ways, picture by picture, from what lies here: the next five minutes are fetched meanwhile; where a make gives film at life speed only it is said before | S17 |
| V40 | motion in a part of the picture | by the recorder where it can, else from whole pictures, and it says how closely it looked | S17 |
| V41 | pictures the camera stored | as marks on the time line, where its list of recordings names them (`kinds`). **Not** as a folder of their own: none of the eleven files has a documented list of stored pictures yet | S17 |
| V42, V43 | clip and download; formats | runs behind, goes on after a break, the recorder's own recording comes first; MP4, the original, a page that explains it | S18 |
| V44 | clips kept here | the same time line, and a list with who, why and until when; the day as 24 pictures | S17, S18 |
| V45, V46, V49, V57 | full or light recording; from live to back; a view played back; around an alarm | the same tile led back; the whole wall at one moment; from 10 s before the event | S17, S22 |
| V47 | search by words or by a cut-out | asked of a recorder that can, answered as its answer. **Not** by us for others: we see no content | S22 |
| V48 | lock, bookmark | marks and stretches kept here; a lock on the recorder where its file has one (`film_lock`; none yet) | S18 |
| V50 | events as pictures | the inbox with stills, kept over a restart | S22 |
| V51–V56 | causes, actions, times, list, handling, levels | rules in sentences, tried on what was kept; states with holidays; take, pass on, note; levels by building, hour and thing | S22 |
| V58, V60, V61 | hold my picture; counter when small; alarm by hand | an alarm has its own tile and takes nobody's picture; the desktop's symbol counts; `F9` | S16a, S22 |
| V59, V62 | history; mail with a test | both clocks named; *Try it now* tests the whole way | S22 |
| V63 | this computer as recorder | **not** day and night: a desktop that sleeps, updates and is switched off must not be believed to record. *Record here meanwhile*: while a recorder is broken, up to seven days, ends by itself, says what it missed | S21 |
| V64 | video walls through decoder boxes | browser windows on any screen do it. **Not** the boxes: their protocols are not published | S16b |
| V65, V68 | users, roles, screen lock | `spec-people.md` | – |
| V66, V67, V69 | logs, settings out and in, tidying | audit trail and watch log; the backup of the program; limits by size and age | S10, S18 |
| V70 | start habits | which page comes first; start with this wall. That the program starts with the computer is asked of the desktop, with a switch that is off | S8a, S16b |
| V71 | way back into the program | the core's business, not that of cameras | – |
| V72 | check of this computer | *Video on this computer* and its figures; *why nothing answered* | S7, S10 |
| V73 | first steps | six lines that lead to the first picture, each can be left out | S8a |
| V74 | looks and languages | light and dark; English | S8a |
| V75 | cloud devices, sharing with an end | **not** the clouds; a visit with an end, a package with five fetches | S18, S25 |
| X1–X3 | doors, attendance, intercom | **not**: people, cards and hours belong to the systems made for them. Such a device is named, watched, placed; its camera is a camera; a camera can be linked to the door it sees | S12 |
| X4, X5 | libraries of faces and plates | **not**: data about identified people. An event another system sends is shown as that system's | S22 |
| X6–X8, X10 | counting, alarm panels, thermal curves, foreign doors | what they send as events is shown and used in rules; the devices are named and watched. **Not** their charts | S12, S22 |
| X9 | signage, display controllers | named, watched, placed | S12 |

What none of the four has: the switch, port and building of a camera; the reason
why it is dark; one cause for forty; a proof after each setting and a way back;
five seconds of last night opened to see whether they are film.

## Every small thing

350 things that make a day easier, gathered from what people who install, watch
and repair cameras complain about: F finding, I installing, N naming, U switches
nobody can ask, W watching, B looking back, E events, H health, M many at once,
O handing over, R papers, C comfort. Each stands once, with the delivery that
brings it; it is done when somebody can do on the screen what its words say, not
when a method exists. Most are explained in the chapters above; what those leave
open follows the table.

| D | Area | Items |
|---|---|---|
| **S6a** | F | 27 only logins you chose, tries counted, the last one never sent |
| **S6b** | C | 28 looking never writes |
| **S7** | F | 01 one search for every make; 02 networks this PC is not in, from switches and routers; 03 a wrong or factory address, found anywhere; 04 sixty at one address are sixty rows; 05 the state of each as a word, counted; 06 why it believes so, how sure, the family behind a label; 08 *Plug it in now*, newest on top, with a sound; 14 listens first, asks seldom, tries no password; 15 a range typed, pasted, by VLAN, by building, from a file; 16 everything ever seen, first and last time; 17 a second address for this PC, lent and taken back; 18 nothing answers: this PC is looked at first; 20 everything else sorted out by the same proof |
| **S8a** | F | 10 found by anything, also by a part of it; 21 lists of other programs, and what they name that is not there |
|  | N | 06 where it hangs, and what it looks at; 11 a short number for each; 18 old names, still found; 21 notes: key, height, lens, power; 25 sees a street, a neighbour, a break room; 26 retired, spare, not mounted yet: not "missing"; 28 words of your own: folder, filter, view, rule |
|  | W | 40 finds while you type, and forgives |
|  | M | 25 a selection with a name |
|  | R | 11 any list to a spreadsheet, with the columns you see |
|  | C | 01 one box for everything: "cam 14"; 02 comes back where you were; 03 copies with one click, never a password; 05 a word explained where it stands, with two small pictures; 10 dark, light, large, read aloud; each map also a list; 11 right button and keys, the same everywhere; 13 opens with the last known, with its age; 14 no account, no cloud, no e-mail address; 16 date and units as this PC has them; all words in one place, so that a language can come whole; 19 nicknames; 21 last used on top; 22 twenty pasted addresses are selected; 30 several sites in one list, each with its state; 31 undo for what is done here; 32 first steps in minutes, each can be skipped |
| **S8b** | F | 28 one login for a selection: who took it, who did not |
|  | H | 01 four lamps, grey with a reason |
|  | C | 04 the camera's own page, and that it wants an old plug-in, where its file knows; 27 an error says what to do next; 29 who holds the camera's connections |
| **S9a** | N | 01 names from a pattern, shown before use; 03 where the names differ, and which is newest; 04 closet, floor and building from the switch, a plain one too; 05 says how it was worked out; a person's word wins; 07 folders by place, switch, port, recorder, make, VLAN, by themselves; 08 a move, and whether name and place shall follow; 17 a name that cannot be true; 19 two called the same; 22 the building of forty switches at once, their cameras follow; 23 how exact a place is, in words; 24 a Wi-Fi camera's place from its access point; 27 a silent one keeps its last place, with the time |
|  | U | 04 on a box: switch and building, port not known, and why; 05 what is not known, counted, each number a click from mended; 06 on this box or that one, until something tells; 11 a written port has date and writer, and is doubted when it moves; 17 behind a radio: the place of the far side; 18 who else hangs there |
|  | H | 33 a logbook for each camera |
|  | R | 05 every answer says its coverage; 17 what is still open, a list that gets shorter |
| **S9b** | F | 11 cameras on a recorder's own sockets; 12 one entry, however many recorders know it; 22 a recorder's list, read once |
| **S9c** | F | 25 recorded by nobody; channels whose camera is gone |
| **S10** | W | 01 the picture where it is needed: port, alert, plan, device; 02 light on the wall, full when opened, and it says which; 04 how old each picture is; "stopped at 10:41"; 05 no H.265 here: another stream, or stills; 14 a still by one key: clipboard, file, ticket, case; 24 one stream for all viewers, and who is watching; 29 why does it stutter, with figures; 42 the last picture before it went dark; 44 nobody looks, nothing is decoded |
|  | R | 04 who watched, looked back, took copies |
|  | C | 12 gentle to the PC; 15 one program, no plug-in, no codec pack; 25 checks its PC |
| **S11** | C | 24 cameras from the lab, marked LAB |
| **S12** | F | 07 power drawn by something that never speaks; 13 a camera nobody entered: where, since when, what make; 24 what is different since Monday |
|  | I | 21 the delivery list: 57 of 60 seen, these three missing |
| **S13** | F | 09 *Which one is it?*: its port goes dark for a moment; 19 how far a missing one got; 26 both sides of an address conflict, with their ports |
|  | U | 12 whose fault it is, without asking the switch; 13 what cannot be done from the desk, and what can; 15 watts by arithmetic, and marked so; 20 the one cable that feeds a box is watched |
|  | W | 43 a camera clock that is wrong, and by how much |
|  | E | 02 one cause, one alarm, with its list; 03 picture, place, last sign of life, what to try; 14 the first line says which: power, port, cable, address, login, recorder; 15 "someone is working in closet B-2"; 20 who keeps locking camera 14; 22 quiet about our own doings; 27 waits the usual start-up time before it shouts |
|  | H | 04 clock watch: camera, recorder, us; 29 *Test now*: one word each, within seconds; 30 the radio link in front: now and as usual; 31 what is normal for each, learned; 32 what changed before it broke; 34 says when Nocturne could not ask, and since when |
|  | O | 11 visit plan by building |
|  | C | 18 "tell me when it is back"; 20 the assistant: "which in C are not recording, and why?" |
| **S14** | M | 04 settings kept before; one press back, for one or for all |
| **S15** | I | 05 answers at its new address before anything goes on; 11 one time source, zone and summer rule, never this PC's clock; 14 a light stream that plays everywhere; 15 a whole picture every second where opening must be quick; 37 50 or 60 Hz, and the rate that goes with it |
|  | N | 20 letters the picture text can show, and a spelling that works |
|  | W | 30 before and after, side by side; 31 where a mask lies, and who puts it there |
|  | H | 35 every settings copy, compared in words |
|  | M | 14 two cameras compared, or one with last month; 15 found by a setting; 22 one raw setting, for experts; 23 what it costs, before approval |
|  | R | 08 disk and network worked out from your own cameras' rates |
|  | C | 07 reset, format, delete: apart, with the loss said, name typed |
| **S16a** | N | 14 in the order people walk; 15 neighbours: left, right, opposite |
|  | U | 16 what its cameras send against the uplink of a box |
|  | W | 06 views that make themselves; 10 everything by keyboard; 13 zoom everywhere; cut-outs beside each other; 19 upright, upside down, true proportions; 21 four lenses, one camera; 23 what the wall draws over each uplink, said before; 26 dark, dimmed, no flashes; 33 name and place over the picture, or hidden; 37 the same wall in a browser on another screen; 41 favourites in your order, one camera twice; 45 one key covers all pictures; 46 the viewer's name over the picture, if wanted; 47 one large tile follows the small ones; 48 a new layout keeps the streams that stay |
|  | C | 17 dragged onto wall, plan, case, ticket |
| **S16b** | W | 07 tours that stop under the mouse, and stay where something moves; 08 windows put back on their monitors; 09 straight into the wall after a power cut; 25 a plain page for the guard |
|  | C | 26 the PC stays awake while a wall runs, and says so |
| **S17** | W | 15 "what was that?": the last 30 s in the same tile; 35 the same gestures live and back |
|  | B | 01 recorder, card and clips in one search; says from which; 02 your clock and the camera's; the autumn hour twice; 03 recorded, not recorded, could not ask, still asking; 04 small pictures along the line; 05 a day as 24 pictures, then 60 minutes, then 60 seconds; 06 movement in a part of the picture; 07 the network's story on the same line; 08 sixteen on one clock, the neighbour at the same second; 09 the time as one says it: "yesterday 14:30"; 11 an eighth to 16 times, picture by picture, both ways; 20 a reason before looking back, if wanted; 23 from the card, when the recorder was out; 26 one camera at two times; 27 a building at one moment, as stills |
| **S18** | W | 16 "keep this", ends by itself, within a limit |
|  | B | 12 a clip anybody can play, the original beside it, a page with the facts; 13 copies run behind and go on after a break; 14 a case: all in one place, with a summary; 15 on a still: faces and plates covered, an arrow, a circle; 16 played to its end before it says "done"; 17 a stretch kept from being overwritten, with an end date; 19 marks with a name, by one key; 21 opens in any browser; H.265 is said beforehand; 25 size and time said before, and whether it fits the stick; 28 time-lapse, from whole pictures |
|  | O | 12 the evidence pack |
|  | C | 23 a backup that brings everything back, tried by opening it; 33 what is kept here, how old, how large |
| **S19** | I | 03 free addresses from the building's block, checked four ways; 04 the whole plan as a table first, clashes marked; 06 or by DHCP, with the reservation written; 07 a strong password each, inside the maker's rule; 09 accounts of their own: to watch, for the recorder, for ONVIF; 12 a baseline of services, chosen once; 13 settings by purpose, with what each costs; 22 stop, sleep, go on; 23 why one failed, in words; 29 *Make it like this one*, by groups; 30 every make in one table, one set of words; 34 joined to the recorder in the order of the building, the others kept; 35 the camera's card, and filling in after a loss |
|  | N | 02 one name written everywhere |
|  | H | 25 address block nearly full |
|  | M | 01 edited like a spreadsheet; 02 rehearsal: what would change, what each would refuse; 03 in waves; stops by itself; 05 different passwords do not matter; 06 a password everywhere it is used, in the right order; 07 a new network: port, camera, recorder in step; 08 to a new recorder with names, order, schedule; 11 picture text for all, shown on real pictures first; 13 approved by day, runs by night; 16 the last batch taken back, as a change of its own; 17 one order, each make in its own words; 18 never "some failed"; 20 the assistant drafts, a person approves; 21 kept out of batches, a camera or one setting |
|  | C | 08 long jobs run behind; leaving the page stops nothing |
| **S20** | F | 23 the code on a label ticks the box |
|  | I | 01 sixty at once: everything as one plan; 02 one port at a time on the bench; 08 the recovery address as a step, and who has none; 10 a check of each at the end; 24 the port is looked at before the camera is blamed; 25 watts counted before they hang; 27 a new camera in an old one's place; 28 two hung in each other's place, exchanged from here; 31 works in a cellar without internet; 32 bench port 1 is camera 1; 33 "done, next one", by sound and colour; 36 needs PoE+, the port gives PoE: said before mounting; 38 what will stop it, said before the start |
| **S21** | B | 18 "overwritten in 3 days 4 hours"; 22 last week's holes and their cause |
|  | E | 24 disk trouble, said every day until it is mended; 25 wear of the cards in the cameras |
|  | H | 02 five seconds of yesterday played, every night; 03 oldest film against the days promised; 05 recorder disks: state, heat, hours, errors; 26 recorder load against its limits |
| **S22** | W | 03 a still a minute, live as soon as something moves; 27 a wall that fills itself; 32 alarm frame and the camera's boxes on the tile |
|  | B | 10 from an alert to ten seconds before it; 24 the recorder's own search: words, plate, colour, till text |
|  | E | 01 one inbox for cameras, recorders and network; 04 many of a kind are one; quiet until a time; 05 armed by clock, sunset, holiday, building, hand; 06 comes up, and never over the picture you hold; 07 taken, passed on, never twice; 08 weight by camera, kind and hour; 09 if this, then that; 10 a rule tried on last week; 11 a camera that stopped sending events; 12 the camera's own detection switched on where a rule needs it; 13 covered, turned, dark: as the camera reports it; 16 sounds by kind, until seen, with quiet hours; 17 a small counter while the window is hidden; 18 false alarms counted, the worst rule tamed; 19 every event has an address to paste; 23 rings for quiet where there should be life; 28 ten minutes untaken: the next person; 29 "something is wrong here", one key; 30 *Try it now*, with the real camera and the real mail |
|  | O | 08 the shift note writes itself |
| **S23** | W | 11 steered on the picture, by keys, by joystick; presets with a picture; 12 domes sent home; one hand at a time; 17 listen and talk, the open microphone unmistakable; 38 a level bar for sound; 39 lamp, siren, wiper, heater, relay, with a second click |
| **S24** | I | 18 the first evening's picture beside the day's; 20 the site's firmware before it goes up the wall |
|  | W | 28 a slider between now and the reference |
|  | E | 21 a setting or account changed behind our back; 26 dusk watch |
|  | H | 06 watts by day and night, and what dusk does to a switch; 07 worst cables first; 09 weekly sheet: reference beside today, a person ticks; 10 regular restarts, one after another; 13 firmware by model: in use, on the shelf, who differs; 14 passwords: age, who uses them, never by trying; 15 safety sheet; 16 Mbit/s against the setting, and the sum per uplink; 17 cameras that restart on their own; 18 heat, where given; 19 cleaning round; 20 patterns: same model, closet, box, hour, firmware; 21 loops and multicast on the camera network; 24 slow to come back: not an edge port; 27 two masters giving one camera different orders; 28 certificates about to end |
|  | M | 09 house rules, exceptions, who has drifted; 10 firmware for mixed models in one run, by night; 24 a closet restarted in steps |
|  | O | 04 the installer goes: his accounts out, the owner's in |
| **S25** | I | 16 the picture on the phone on the ladder; 17 a figure for sharpness, the best so far marked |
|  | N | 12 "I am in front of it": photo, place set |
|  | W | 49 a round from the chair, written down |
|  | B | 30 a clip by link, with password and end |
|  | O | 05 a technician's link: these cameras, until Friday |
|  | C | 09 fits a phone in the closet |
| **S26** | I | 39 notice, recognise or identify, in pixels a metre |
|  | N | 09 floor plan: drop, turn, widen; state by colour and shape; 10 all cameras of a closet on the plan at once; 16 a name from a picture a person hands over |
|  | W | 18 a click on the plan opens who sees that spot; 20 fisheye flattened, several views of one; 22 thin mode for a slow way; 34 what no camera sees, as an estimate; 36 a small window that stays on top |
|  | B | 29 who else could have seen him |
| **S27** | H | 08 availability of the whole way; 22 spares and warranty: what to take along |
|  | O | 01 the as-built book writes itself; 02 passwords apart, sealed, logged; 03 acceptance list, by day, by night, on the recording; 07 everything to another PC; 09 one page for the porter's wall; 10 before and after a cabling job; 13 open files: CSV, JSON, PNG, PDF; 14 register for data protection; 16 support pack without secrets |
|  | R | 01 the Monday page; 02 availability by building, switch, model; the worst ten; 03 age, model, firmware: what to replace next year; 06 by mail or as a file, on a schedule; 09 the story of a power cut; 10 from dark to bright: time to repair; 12 one sheet of proof for the auditor; 13 which plain switch to replace first; 14 visits this year by cause; 15 watts and cost by building; 16 a sheet for each closet door |
| **S29** | H | 11 restart at the port: one press, approved, watched |
| **S31** | H | 12 restart at the port by itself, if allowed |
| **Places D3** | U | 01 a plain switch is an entry of its own, never "down" by itself; 02 proposed by its shadow, named by one click; 03 forty in one paste; 10 labels of all ports in one row, or from a photo; 14 its slide switches, used in advice |
| **Places D4** | U | 07 learns from what falls silent together; 08 the pull test; 09 the plug test |
| **Places D6** | O | 15 order, price, supplier, warranty |
| **Places D7** | N | 13 photos of camera, mount and label |
| **Places D9** | I | 19 labels with a code, no secret on them |
|  | U | 19 a sticker for the grey box, a strip for its ports |
| **Places D15** | I | 26 the ports prepared in one change |
|  | M | 19 names of 48 ports follow |
| **Places D16** | H | 23 which cameras outlive a power cut, and how long |
|  | R | 07 where can I add six cameras in B |
| **People** | O | 06 four ready roles |
| **Out** | M | 12 time source, zone and summer rule for all: repeats I11 |
|  | C | 06 one word for one thing in both makes: repeats I30 |

**Not on that list, and here all the same**: who else signs in to a camera, and
who holds its places (S6a, S8b) · *Record a device* (S6b) · the sentence as text
for a ticket (S8a) · where our view ends, by the name of the switch (S9a) · the
page of everything Nocturne would ask (S7) · two witnesses, the recorder's word
against ours (S13) · what the port said, caught at the first missed answer (S13)
· free watts on a full switch, by name of who has been silent for a month (S13)
· *worked here* (S14) · "8 cameras hang behind this port" before anybody changes
a switch, whatever the change (S14) · an account of its own for each recorder,
offered before the first password is changed (S15) · the clock difference of
*that* day (S17) · a film file from a stick, whoever made it (S18) · another
player with an address that works once (S18) · a set-up list that proves what
another program has set (S20) · the stand-in for a broken recorder (S21) ·
speaking to up to eight at once (S23).

### What the chapters leave open

| D | Item | What it does |
|---|---|---|
| **S8a** | W40, C1 | Every typed word is found at the beginning of a word of number, name, nickname, old name, place, address, serial number, MAC; else as its letters in this order inside one word (`nrth` is *north*). Order: number, name, nickname, place, the rest; among equals what was opened last (C21). |
|  | N21 | Key and height are the note and the mount of its record. Whom to call is the contact of its place: it comes with the delivery that joins Places. |
|  | F21 | After reading a list: "62 rows: 57 are here, 3 answer nowhere, 2 stand there twice", each a filter. |
|  | M25 | A selection is kept as the filter that gave it; one picked by hand becomes a tag. Tags (N28) are those of the inventory and work as folder, filter, view and rule. |
|  | R11 | *Export* writes the list as it stands on the screen, with the words for what is not known, comma or semicolon as this computer's region has it. |
|  | C16 | All words of the feature stand in two folders, `k/say/` and `u/words/`, a file a module, as functions of named values: nothing a person reads is put together elsewhere. |
| **S8b** | C4 | `page` of its file: the address, and "needs" only where the maker's manual says it; where nothing is known the button opens the page and says nothing. |
| **S9a** | N8 | After a move: "Its name says Building B, it hangs in Building C now": *Rename… · It is right · It goes back*. |
|  | N3 | Which name is newest comes from our changes and from the days the readings differed. |
|  | N19 | Two of one name are marked while typing and stand in *Open points*. |
| **S9c** | F25 | Recorded by nobody is a line, never an alarm by itself; a channel whose camera is gone since a day is an open point with the recorder's own words. |
| **S10** | C9 | `/go/c/:id` begins here with the picture; the page for the ladder and the visit come with S25. |
|  | W14 | A still is the camera's own JPEG of this moment where it gives one within a second, else the painted picture: `14 Gate 3 2026-05-04 17-42-05.jpg`. Into a ticket or a case it goes with its facts. |
|  | W24 | The number of viewers is seen by all, their names by whoever may read the watch log. |
|  | C25 | *Video on this computer* shows besides: this clock against the time source, free disk, sound and microphone, the firewall for the makers' searches. |
| **S13** | F9 | *Which one is it?* on a port or a nameless find: after the approval its port gives no power for ten seconds (S29), and whoever falls silent stands there large, with its last picture. |
|  | F26 | Two MACs for one address: both with port and place, and who was there first. |
|  | E15 | Three devices of one closet that go and come back one after the other: "Somebody is working in Closet 2 since 10:12", one quiet line, their alarms wait ten minutes longer. All at once is power, not work. |
|  | E20 | Who keeps trying: the address in the camera's own log (read when somebody asks), its event or its list of users, turned into device, port and place: "NVR-1 tries the old password every 30 s". |
|  | H4 | Off by a whole hour: its summer rule. Jumping between two offsets: two sources set it. A few seconds more each day: nobody does. |
|  | H30 | Signal and rate of the link in front, now and as usual, from the radio feature by name. |
|  | C18 | *Tell me when it is back*: once, to whoever asked, for a week at most. |
| **S15** | N20 | Signs the make's text does not take (its pattern stands in the profile) are marked while typing, with a spelling that fits: "Süd" → "Sued". |
|  | C5 | Two small drawings of our own for backlight, wide range, gamma, smart coding, whole pictures, bit rate; every property has its sentence (`says`), which a test counts. |
|  | W31 | *Where are the masks?* draws the camera's own as outlines; Nocturne puts none on a picture. |
|  | R8 | `cameras.cost {need}` as a page: so many cameras like these, so many days: disk, Mbit/s, watts, from measured rates where there are any. |
| **S16a** | N14 | The order is dragged in the list, or counted up on a walk. |
|  | W33 | Above the picture, over it, or away: for each view. |
| **S16b** | W7 | A page of a tour on which something moves stays up to twice as long. |
|  | W9 | The program that starts with the computer, and the vault that opens by itself, belong to the desktop; what is missing of the two is said when the wall is chosen, not after the power cut. |
|  | W25 | `/watch`: views, alarm strip, state; no address, no setting, no switch. |
| **S17** | B4, B5 | Small pictures are the whole pictures nearest to their time, asked one after the other and kept with the pieces. |
|  | B6 | Where no recorder can search a part of the picture, `cameras.motion` fetches whole pictures and the window compares that part: "looked at one picture every 4 s". |
| **S18** | B28 | One whole picture every so many minutes, from a recording or from now on until a date, written as MP4 without being encoded anew; how many are missing is said. |
|  | B15 | Box, arrow, circle and a line of text are drawn into a copy for good; the picture itself stays. |
|  | C23 | The backup of everything takes these folders along if ticked, their size beside the tick. |
| **S19** | I3, H25 | Before the plan: "60 needed, 48 free in 192.0.2.0/24"; a camera network with fewer than ten free addresses is an open point. |
|  | I13 | Four templates come along as offers, each value with its reason: corridor (upright, 12/s), entrance (backlight on, shutter 1/100 s, 20/s), car park (lamps automatic, shutter not over 1/50 s, 12/s), till (25/s, shutter 1/100 s); all with a light picture in H.264, at most 704×576, 12/s, 512 kbit/s, a whole picture every second. |
|  | M21 | One setting can be kept out as well: `hands_off.only: [property]`. |
| **S20** | I2 | On a bench switch that takes orders one approved plan opens its ports in turn; on any other the voice says "plug in the next one". |
|  | I8 | No make publishes a request for the recovery address: a step on the camera's page, ticked by a person, and a count of those without the tick. |
|  | I24, I36 | Before a row says "the camera failed" its port's speed, errors and watts are read; at a plain switch it says "try another cable first". What a model needs comes from its class at a port that tells it, else typed once a model. |
|  | F23 | The code on the label is read in the window by the scanner of Places; the serial number in it ticks the box. |
| **S21** | E25 | State, hours and wear only where the camera gives them; else no column, never a green one. |
| **S22** | W3 | `quality: 'quiet'` in a tile: a still a minute, live from the first event until 20 s after the last. |
|  | B24 | `cameras.ask_recorder` asks where the profile has `recordings.search`; none of the eleven files has it yet, and others say "this recorder cannot be asked". |
|  | E8 | Camera, kind and hour raise or lower one of three levels, which are the monitor's. |
|  | E16, E17 | The sounds are those of `spec-local-alerts.md`; the number stands on the window's symbol and in its title. |
|  | E19 | `/cameras/events/<id>`. |
|  | E23 | A rule *nothing for 60 min*, in chosen hours, counting only time in which the camera was listened to. |
|  | O8 | The shift note of the handover gains: dark now and why, quiet until when, taken by whom, still open. |
| **S24** | I18 | On the first evening after *Looks right* a still is taken an hour after sunset and waits beside the day's for a tick. |
|  | I20 | A row of the set-up list shows its firmware beside the one chosen for the model; the update is a step before the ladder. |
|  | E21 | A setting that changed without a change of ours is a finding that night; an account nobody here knows is an alarm. |
|  | E26 | From half an hour before sunset to an hour after it, answers every 5 minutes and the watts of ports that tell them; what is worth a line: who fell silent, whose lamps did not come on, which switch is above 90 %. |
|  | H6 | Two figures a camera, day and night; a figure a switch: "dusk adds 62 W, 340 of 370". |
|  | H7 | A row a port: errors a day, speed below the usual, ups and downs, power restarts; for a box only its one cable up. |
|  | H10, M24 | One plan with an order: the next one only when the one before answers, shows a picture and is recorded; never two neighbours, never during an alarm or a copy; the start-up watts counted. |
|  | H14 | Age from our own changes, else *not known*; how many cameras and recorders use an entry. |
|  | H15 | A row a camera, a question a column: cloud, UPnP, weak sign-in, page without TLS, no lock, SSH, a picture without a login, unknown accounts, and whether a router's configuration leads to it from outside. |
|  | H16 | Measured beside set, the sum for each uplink. |
|  | H17 | Its port's link went down and up, or its answers stopped and returned, while the port kept giving power, and no restart was ours. No make publishes a running time, so none is asked. |
|  | H19 | Lenses a person ticked as dirty in the weekly sheet, by building. |
|  | H20 | From five cases on, and only where one group has three times the share of the rest: "6 of 7 this month hang on ATTIC-B". |
|  | H21 | Floods, an address that jumps between ports, multicast nobody asks for, as far as the switches tell. |
|  | H24 | Its start-up takes 25 s longer than that of its like, and its port, or the port above its box, waits before it forwards: the change to an edge port is offered. |
|  | H27 | A setting that went back and forth three times in a week, with who was signed in. |
|  | O4 | One plan: the owner's account made and proven on each, then the installer's removed; who could not be asked is listed. |
| **S26** | I39 | Pixels per metre at the spot, from lens, height and picture size or from two marks a known distance apart, in words: from 40 *notice*, from 125 *recognise*, from 250 *identify*, for certain from 500 (steps of IEC 62676-4 in its edition of 2025); an estimate, and said so. |
|  | N10 | Cameras of this floor without a place on the plan wait beside it; *Put them all* lays them around their closet. |
|  | W20 | Ceiling or wall, and three points on the rim, make the circle; one, two or four flat views are drawn by the graphics chip from one stream. |
|  | W22 | Thin mode, for one window: light or third at 5/s, or stills, under a limit one types; the word *thin* on every tile. |
|  | W34 | What no cone covers, hatched: "an estimate; walls count only where they are drawn". |
|  | W36 | On the desktop a window that stays on top; in a browser its picture-in-picture window, where it has one. |
|  | B29 | The neighbours by order and distance, each at the second a walker would be there (1.4 m/s, else 20 s a camera). |
| **S27** | all | Each is one page and one file, and begins with who was asked and who could not be. |
|  | O1 | A sheet a camera: picture by day and by night, plan, number, address, MAC, serial number, firmware, recorder and channel, switch and port as read or as written, with the date. |
|  | O2 | Logins only as the vault's own sealed file, or one print after its password was typed. |
|  | O3 | A row a camera; columns day, night, on the recording; who ticked. |
|  | O7 | Is the backup of `spec-completion.md` with these folders. |
|  | O9 | How to find film in five steps, with this site's names, and whom to call. |
|  | O10 | Stills and ports at the start and at the end of a job, side by side. |
|  | O13 | CSV and JSON for lists, PNG and JPEG for pictures, pages as HTML that print to PDF. |
|  | O14 | What each is for, what it sees, how long film is kept, whether a sign hangs there; what is empty is an open point. |
|  | O16, A46 | Model, firmware, verdicts, its log, figures; names and addresses replaced, shown whole before it is saved. |
|  | R1 | Recorded all week, with holes, not, could not be asked; longest dark; what is open. |
|  | R2, H8 | Time answered of time asked, for camera, switch or box, uplink and recorder each, so that the one at fault is seen; planned work apart. |
|  | R3 | By age, model, firmware. |
|  | R6 | By the schedules of `routines`. |
|  | R9 | Who went, in what order, who came back when, who did not. |
|  | R10 | From dark to bright, by cause, building, month: the middle one and the longest. |
|  | R12 | Largest clock error, days kept against promised, what was added, moved, removed. |
|  | R13 | Boxes by cameras without a port, drops and visits. |
|  | R14 | By what fixed it. |
|  | R15 | Watts measured, else with a tilde, times a price one types. |
|  | R16 | The door sheet of Places with small pictures. |
|  | H22 | Spares of the same model, else the nearest, and warranty where it is written. |

## Not building, and why

The comparison above gives its reasons where it says "not". Of the small things
two repeat others (M12, C6) and these are out in part:

| Part of | Out | Why |
|---|---|---|
| F23 | reading the printed text of a label by itself | no model sees a picture without a hand, and one wrong character in a serial number is worse than typing it. The code on the label is read |
| I1, I8 | first password and recovery address by a request of ours, where the maker publishes none | not known how, and not guessed: a wrong request leaves a new camera locked. Its page is one click away, and the list notices when it is done. The first password comes as S30 once somebody has recorded the set-up of a camera of his own; the recovery address as soon as the same is true of it |
| E9 | a relay, or any setting, as the result of a rule | a spider before the lens would open a gate. Lamp, siren, a preset, a clip and a message a rule may do |
| E13 | "covered", "turned", "blurred" as our own judgement | we would compare two pictures and call it knowledge. The camera's own report stands as its report, and a person ticks reference beside today |
| B6, B24, W22 | searching by content, or one combined picture, where the recorder has neither | nothing here understands a picture; an answer would be a guess |
| N16 | a picture to the assistant without a hand | whoever is on it never agreed to that |
| C16 | a second language now | all words stand in two folders, so that a language can come whole; one page in it inside an English application makes it worse |

And on no list at all, whoever asks:

* **Passwords nobody chose**: defaults, common ones, one-day and "master" codes,
  programs that work out a reset code. That a camera has none yet it says
  itself.
* **Another region's or brand's firmware.** It kills cameras.
* **The port of an unmanaged switch, guessed and written down**; a restart at a
  port there; reading a switch that has only a web page by picking its pages
  apart. One whose maker documents a way becomes a profile.
* **Judging people**: detection of our own, faces, plates, moods, attendance,
  masks, fever; libraries of any of them. It would claim more than it knows, and
  needs a legal ground for each person that no network program can check.
* **Covering faces in moving film.** That needs an encoder, and none may come
  along. On a still it works.
* **Recording all cameras day and night here.** A computer that sleeps, updates
  and is switched off must not be believed to record. The bridge stands in for
  days, and says what it missed.
* **Reading a disk taken out of a recorder, driving decoder boxes and LED
  walls.** Nothing about them is published.
* **Adding every camera that is found; restarting ports as delivered.** The
  neighbour's camera would be in the list, and a wrong guess cuts off a good
  one. The first asks, the second needs a standing permission.
* **Moving pictures over plain HTTP.** An older way of the browser (Media Source)
  would show them without https, a second or more behind. It never says when a
  picture was painted, so the word *Live* could not be earned; and everybody on
  the way could look along, hour after hour. A still every 5 s is the most that
  goes over an open way; beside it stand the two ways to https.
* **Speaking to all cameras at once.** One wrong press would speak to a whole
  site. Up to eight chosen ones, each named.
* **An address for another player on the desktop.** It would need a port open on
  that computer, for every program on it. There a kept clip is opened by the
  computer's own player; in a browser one address works for one start.
* **The makers' clouds.** Pictures of people would leave the house through a
  third party. Whether one is switched on is shown, and is a setting.

## Build plan

`k/` is `crates/nocturne-cameras/src/`, `u/` is `ui/src/pages/cameras/`; the
name of a crate stands for its `src/` (the desktop's is
`apps/desktop/src-tauri/src/`), beside which `profiles/` and `tests/` lie.

**Folders, so that nobody meets.** S8a creates the crate with a folder and an
empty `init` for every module below. A module's `init` makes its own tables
(`CREATE TABLE IF NOT EXISTS`), names its own settings with their limits, its
methods and its words (`k/say/<module>.rs`). The page finds its tabs, columns,
cards, rows of a camera, lines of the phone's page and groups of settings by
`import.meta.glob`. So a delivery fills folders nobody else touches; its types
are `ui/src/api/types/cameras/<module>.ts`, its words `u/words/<module>.ts`, its
browser test `ui/tests/cameras-<delivery>.spec.ts`. Only the core's table
`readings` (S8b) is a step at the end of `SCHEMA`; nobody else writes there.
`logins` and `certificates` (S6a) are collections of documents, one document for
a device and one for a device and a port, and need none.

**Lines beside each other** (a `mod`, a call, a route, a component in a list)
are the merge's business and not named in the table. What a delivery needs in
the workspace's manifest, the lock file and the suite it writes on its own
branch, because nothing compiles without. Rows for the assistant's lists and for
the access table are quoted in its report. `docs/STATUS.md`, `README.md` and
`.github/` are not touched: the report says what they need. This file is the
feature's specification: whoever changes a method corrects its line here, and
whoever finds that a maker's document says otherwise corrects the line in the
file.

Deliveries of `spec-completion.md` and of the tracks under way stand here as
`name`, those of `spec-physical.md` as Places D and a number, of
`spec-people.md` as P and a number. **Needs**: not before these are merged.
**After**, in the column *Outside*: start from that one's merge if it is on its
way or done; nothing waits for one that has not begun. Until `pieces` is there,
an entry in the menu of a device is a button on its page; until Places is there,
"Where it is" says what stands in for it. *Contract* names the chapters that
bind; the tests stand under the delivery's own number in "Tests" (S1, S2, S7,
S12 in `spec-identify.md`).

| S | A person has | Needs | Owns | Outside, and after whom | Contract | Size |
|---|---|---|---|---|---|---|
| **S1** Telling what a thing is | what a thing is, how sure, and why, from anything that was seen of it | – | `nocturne-identify` with the packs; `docs/dev/features/identify.md` | – | `spec-identify.md`: the model, how sure, the packs, the appendix | L |
| **S2** Finders, traces | sixty new cameras at one address are sixty answers | S1, of which the first commit with `Packet`, `WebQuestion` and `Observation` is enough | netprobe `finders/`, `traces/` | netprobe: the names of five ports (not beside `kinds`) | `spec-identify.md`: where the evidence comes from, the makers' questions, manners | M |
| **S3** ONVIF | any make that speaks the standard | – ; signs in with `digest/` of S4 | `nocturne-onvif`; `docs/dev/features/onvif.md` | – | Doors; Operations of the standard; limits in What must hold | L |
| **S4** Video | streams, clips and the test camera, by bytes | – ; its first commit is transport `digest/` alone, merged at once, because S3 and S6a sign in with it | `nocturne-video` (feature `camera`: RTSP and JPEG, ships; feature `testing`: our own H.264 and H.265, does not); transport `digest/`; `docs/dev/features/video.md` | – | Doors; The picture; wire facts; The test camera | L |
| **S5** Makes as files | eleven device types, and a guide to write the twelfth | – | drivers `web/`, `camera.rs`, `profiles/{the eleven files}`; `tests/web/<id>/`, one documented answer a request | drivers `profile.rs`: the merge learns the path it is at, ways of a child stand before its parent's, the new blocks (after `base`; not beside `changes`); `docs/profiles.md`, its chapter on cameras | A make is a file, whole; the eleven files; What a simulated device answers | L |
| **S6a** Streams, logins, certificates | every make is signed in to through one door; we stop one try before the lock the device names | – ; signs in with `digest/` of S4 | core `stream/`, `logins/`, `certificates/`, `change_key.rs`; transport `tunnel.rs`; `ui/src/pages/settings/certificates/` | core: `connect.rs` (`SimConnector::stream` and `.ask`, each with a body that says "not in this build"), two steps in `store.rs` (after `vault`, `base`) | Doors; the login ledger; methods `logins.*`, `certificates.*` | L |
| **S6b** Questions in a make's words | reading that cannot write; *Record a device* | S3, S5, S6a | core `api/`, `record.rs`; `ui/src/pages/settings/record/` | core `profiles.rs`: a file that is not ours is agreed to (after `settings`) | Doors, What may go out; Three levels of trust; `profiles.record` | M |
| **S7** Found and named | *Find devices*: everything on the network with kind, make, model, port and building, and a live search for new boxes | S1, S2; its tests in a lab need S11; better with S5 | discovery `seen/`, `finders/`, `live/`, `identity/`, `lend/`; `ui/src/pages/discovery/{everything,live}/`; `ui/src/things/` | discovery `scan.rs`, `add.rs`, `settings.rs` (after `discovery`) | `spec-identify.md`: methods, screens, manners, a lent address | L |
| **S8a** My cameras | every camera in one list with number, name, switch, port and building; added, pasted, found by half a word | – ; device types with S5, finds with S7 | the crate's frame; `k/{model,db,list,one,save,add,import,search,place}`; `u/{frame,list,add,first,settings}`, `u/one/{frame,about}`, `u/offers.ts`; assistant `tools/cameras/` with `look_up.rs`; `ui/src/pages/settings/sections/cameras/` | core `inventory.rs`: an empty address with `transport: none`, and an empty text finds nothing (Places D2 or D3 or this, whoever comes first); `routes.tsx`, `destinations.ts`; its section in Settings (after `settings`; before it a link on the page) | The model; Where it is; screens List, A camera, First steps; methods marked 8a | L |
| **S8b** Signed in and read | one login on forty cameras, who took it; four lamps; settings, clock, card, accounts as they are | S3, S5, S6b, S8a, S11 | core `noted.rs`; `k/{signin,read,still,holding,words,lamps}`; `u/signin`, `u/list/lamps`, `u/one/lamps` | core `collect.rs`, one step in `store.rs` (after `snmp-l2`, `monitor-says`); config `versions.rs`: the kind `settings` (after `cfg-all`, `twins`) | Named readings; Pictures of rooms; The four lamps; methods marked 8b | L |
| **S9a** Where they are | what is not known, counted, each number a click from mended; who moved; names by a pattern; *Test now* as far as the network knows | S8a; its tests in a lab need S11; better with Places D1, D2, D3 | `k/{coverage,open,moves,names,history,why}`; `u/{open,names}`, `u/one/{where,history,now}` | Places takes over what was written here, once (D3) | Where it is; rungs 0 to 6 of Why it is dark; methods marked 9a | L |
| **S9b** A recorder's list | which recorder and channel, whose socket, and who uses a login | S8b | `k/{recorders,attach,guards}`; `u/recorders/list` | – | Recorders with ports of their own; One camera, once; methods marked 9b | M |
| **S9c** Recorders | five names side by side, recorded by nobody, disks, load, the line where both disagree | S9b | `k/{differs,load}`; `u/recorders/{one,disks}`, `u/one/names` | changes S9b's `k/recorders`: disks, days, load in its answer | screen Recorders; Names; the lines S9c of What the chapters leave open | M |
| **S10** Live picture | the picture beside the port, and it never lies about being live | S4, S5, S6a, S8a, S11; stills with S8b; with S6b also the makes that are asked for the stream's address | core `media/`; server `media/`; desktop `media/`; `ui/src/media/`; `k/{watch,watched}`; `u/live`; `ui/src/go/camera/`; `ui/src/pages/settings/video/`; the project of browser tests with one worker in `ui/playwright.config.ts` | server `headers.rs`, `tauri.conf.json`: the two content policies and their pinned tests; desktop `lib.rs`: `window.seen` (after `vault`, `alerts-5`); `ARCHITECTURE.md`, `spec-server.md`, `spec-desktop.md`: what the channel is, and is not | The picture, whole but sound and steering; `/go/c`; methods marked 10 | XL: first the engine side with server and shell, then the page |
| **S11** Cameras in the lab | two buildings and twenty cameras to try it all on, without one camera | S3, S4, S5, S6a | netsim `device/camera/`, `device/recorder/`; lab `cameras/`; the ready lab | netsim: two kinds, the unmanaged switch (Places D2 or this, whoever comes first); lab `devices.rs`, `runtime.rs` (after radio C, H, `lab-*`, `twins`); monitor `poll.rs`: a knock goes through the lab (after `monitor-says`); core `testing.rs` | To try it; What a simulated device answers; the lab tests of whatever landed before it | L |
| **S12** Everything else named | "what are these fourteen", asked once; since Monday; the delivery note | S7 | discovery `wants/`, `teach/`, `delivered/`, `changes/`; `ui/src/pages/discovery/{wants,since,asks}/` | – | `spec-identify.md`: what is not known yet, teaching, since when | L |
| **S13** Why it is dark | one sentence with the cause, one alarm for eight cameras, what to try, a sheet for whoever goes | S8b, S9a; better with S9b, S29 | `k/{witness,usual,clocks,health,visit_sheet}`; `u/look`, `u/clocks`; assistant `tools/cameras/why.rs` | changes S9a's `k/why` and `u/one/now`; monitor: a knock at a port for hundreds without a process each, where `parents` has not brought it | Why it is dark, whole but the port; methods marked 13 | L |
| **S14** Settings through the pipeline | nothing yet but the door: approved, copied, sent, proven, put back | S5, S6b, `eng-defects`, S29; better with S9b: until `cameras.guards` answers, every address and login counts as protected | changes `things/` (the common typed part: properties, steps, consent, journal); `ui/src/pages/changes/properties/` | changes, one arm each: `model, plan, risk, protect, apply, verify, rollback, redact, rpc, autonomy, settings, db` (after `changes`, S29, radio F1a, which keeps its own types) | A typed change; No row can half fail; `changes.consent.*` | XL: first plan and journal against the lab, then every kind with its way back |
| **S15** Set up one | every group of settings, a picture before and after, address, password, restart | S8b, S14 | `k/{settings,copies,remedies,cost}`; `u/one/settings`; changes `things/{address,password}/`; assistant `tools/cameras/draft.rs` | changes: `Intent::Login` is that of `logins`; where that has not come, this delivery brings the type and `logins` takes it over | Setting up: each setting, an address, a password, the other hard ones; methods marked 15 | XL: settings first, then address and password |
| **S16a** The wall | views that make themselves, own ones, everything by keys, what it costs the network | S10 | `k/views`; `u/wall`, `u/tiles.ts` | – | screen Wall; Which stream; In the window; Keys | L |
| **S16b** Tours, windows, the guard's page | a wall that turns its pages, stands on its screens after a power cut, and a page where nothing can be broken | S16a; `wall` for windows put back, awake, a dead page loaded again | `k/tours`; `u/tours`; `ui/src/pages/watch/` | – ; windows and *awake* are called as `wall` built them | screen Wall, The watching page | M |
| **S17** Looking back | "ten minutes ago" on the same tile; a line that knows why there is a hole | S9b, S10 | `k/{back,recorded}`; `u/back`, `u/one/recordings`; core `media/back.rs` | changes S10's `ui/src/media/`: speed, steps, backwards | Looking back, up to *Keeping*; methods marked 17 | XL: first one lens, then many on one clock |
| **S18** Keeping, handing out | keep this; a copy that opens anywhere and explains itself; cases; a film file from elsewhere | S10, S17 | `k/{clips,marks,cases,handout,film,disk}`; `u/{clips,cases,handout}`; server `media/{file,play}.rs`; desktop `media/file.rs` | desktop: a folder a person picks (after `backup`) | Looking back, from *Keeping* on; Tables, files, ages; methods marked 18 | XL: clips and disk first, then the package, then files from elsewhere |
| **S19** Set up many | two hundred as one plan, first of each model alone, never "some failed"; templates; joined to a recorder | S9b, S15 | `k/{many,templates,joins}`; `u/{change,templates}`; changes `things/batch/`, `things/recorder/` | changes: `rpc.rs`, one typed line for one operation, `changes.go_on`, `.look_again` (after `changes`, P6) | Many at once; Recorder; Templates | XL: the batch, and templates with joins, are two pieces of work |
| **S20** The set-up list | new boxes tied to rows, nine lamps green by proof, on Tuesday and on Thursday | S7, S12, S19 | `k/{setup,replace,reference}`; `u/setup` | – | The set-up list; A new box for an old camera; methods marked 20 | L |
| **S21** Is it recorded | "38 of 40 recorded yesterday as planned", and a stand-in for a broken recorder | S9c, S17, S18 | `k/{night,reach,bridge}`; `u/night` | changes S16a's `u/tiles.ts`: *recorded last night* for a board | Watched all day; methods marked 21 | L |
| **S22** What happened | one inbox, rules tried on what was kept, armed by the clock | S10, S13, S16a, S18, S23 | `k/{events,inbox,rules,arming,wrong,ask}`; `u/events`, `u/one/events`, `u/wall/alarm` | desktop: the number on its symbol (after `notices`) | What happened; methods marked 22 | XL: events and inbox first, then rules and arming |
| **S23** Steer, hear, speak | a dome that always stops, a microphone that is never open unnoticed | S6b, S8b, S10 | `k/{steer,talk,uses}`; `ui/src/media/{talk,steer}/`; core `media/talk.rs`; server `media/talk.rs`; desktop `media/talk.rs` | desktop: the window may ask for the microphone | Sound, speaking, steering, lamp; methods marked 23 | L |
| **S24** Care | firmware, house rules, accounts, the weekly look, what breaks in patterns | S13, S19; the weekly sheet better with S20 | `k/{firmware,house,accounts,sheet,patterns}`; `u/{house,firmware,sheet}`; core `shelf.rs`; changes `things/firmware/` | – | Firmware; House rules; the lines S24 of What the chapters leave open; methods marked 24 | XL: firmware is a piece of its own |
| **S25** On site | the picture on the ladder, *Looks right*, a technician's link | S10, S20, Places D4, P9 | `k/{onsite,rounds}`; `ui/src/go/aim/`; `ui/src/visit/camera/` | `ui/src/visit/kinds.ts` | On the phone; Visits; methods marked 25 | M |
| **S26** Plans, other ways to look | who sees this spot; fisheye; a slow line | S16a, S23, Places D7 | `k/cones`; `u/{plan,fisheye,thin,small}` | Places: angle and reach on a pin; desktop: a window that stays on top (after `wall`) | the lines S26 of What the chapters leave open; `cameras.cones` | L |
| **S27** Papers | the Monday page, the as-built book, the acceptance list | S13, S21, S24 | `k/papers`; `u/papers` | ops: kinds of report by name (after `routines`) | the lines S27 of What the chapters leave open; `cameras.report` | L |
| **S28** More makes | Axis, Hanwha, Reolink, TP-Link, Tiandy and others, each a file | S5 | one `profiles/<make>.yaml` and `tests/web/<make>/` each | no line of Rust | Every key; Three levels of trust | S each |
| **S29** A port's power | a hanging camera restarted from the desk, without its password, on any switch that speaks SNMP | `snmp-l2`, `eng-defects`, S6a (the change key) | changes `port/`; core `snmp/set.rs`; `ui/src/pages/changes/port/` | changes: one arm each, as S14, the journal and its table in `db.rs` (after `changes`; Places D15 puts its kinds beside it); core `snmp/session.rs`: `set` with the key; snmp `agent.rs`: a test agent with a list of what may be written; drivers `profile.rs`: `snmp.poe[].admin` (after `base`, S5) | A port's power, on any switch; `changes.port_*` | L |
| **S30** The first password by request | sixty new cameras without going to sixty pages | S15, and a recording that whoever runs the place made of a camera of his own | changes `things/first_password/` | `new.first_password.way` and one request in the file of that make (after S28 in the same file) | The first password | S once it is recorded |
| **S31** A standing permission | "if it hangs, switch its port once", by night too | S13, S29 | changes `standing/`; `k/standing`; `ui/src/pages/changes/standing/` | changes: where an approval is checked, one line in `rpc.rs` (after S19). **It gets a review of its own**, because one approval is used more than once; here it is counted, conditional and ends | What helps, *A standing permission*; `changes.standing.*` | M |

**Waves.** What stands in one line can be built at the same time: no two of a
line own or change the same file.

| | Deliveries | At its end a person can say |
|---|---|---|
| 1 | S1 and then S2, S4 (its `digest/` first), S3, S5, S6a, S8a | "Here are my cameras, with switch, port and building", for those typed, pasted, or already among the devices |
| 2 | S11, S6b; S28 from here on | "I can try all of it without a camera" |
| 3 | S7, S9a, **S10**, S8b, S29 | "It found all of them, says what is not known, shows me the picture beside the port, and restarts one that hangs" |
| 4 | S16a, S9b, S12, S14 | "The gate is on the second screen. That grey box is a UPS. Camera 14 is on channel 5 of NVR-1" |
| 5 | S9c, S13, S15, S16b, S17, S23 | "Camera 14 is dark because ATTIC-B has no power. Now it has the right name, time and picture. Ten minutes ago he came in there" |
| 6 | S18, S19, S30 | "Here is the copy. All two hundred have the new time source" |
| 7 | S20, S21, S22, S24, S31 | "The sixty new ones are done but for two. Yesterday was recorded without a hole" |
| 8 | S25, S26, S27 | "The electrician hung it himself, and the report is in the mail" |

**With few hands**, in this order: S8a, S1, S2, S7, S9a: found, named and
placed, which needs no login of any camera; the lab tests of S7 and S9a then
come with S11. Then S4, S5, S6a, S3, S11, S10, S16a: the picture, and the wall.
Then S6b, S8b, S9b, S29, S13. **As early as anybody can**: *Record a device*
(S6b) on one camera and one recorder of each make. What it shows is worth more
than the next three deliveries.

**In the crates several plans want**, one at a time as `spec-completion.md`
keeps it under "Who works where, and after whom": the core S6a, then S6b, S10,
S8b, S29, each in its own folders; changes: engine track → `changes` → S29 →
S14 → S15 → S19, S30 → S24, S31; drivers S5, then one line of S29; config S8b;
netsim and lab: radio, `lab-*`, `twins`, then S11; monitor: S11 in one line of
`poll.rs`, S13; discovery: its screen → S7 → S12 → `last`; server S10 → S23 →
S18; the desktop shell: `vault`, `alerts-5`, `backup`, `wall`, and between them
S10, S23, S16b, S18, S22, S26.

**When a delivery is done**: its tests by the names above, and that they fail
without it; `cargo fmt`, `clippy -D warnings`, the crate's tests; the
interface's unit tests, build and its own browser test; a run on Windows
(`try.yml`); pictures of each new screen in both themes at 1440 × 900, 1280 ×
720 and 390 × 844; its rows for the access table and the assistant's lists; and
a report that says what was not checked. Nothing about a make counts as working
because the test camera took it: a recording of a real device is named in the
profile's `proven`, with the date in `docs/STATUS.md`.

## Asked of others

One line each. Without it the delivery named still works, in the smaller way
that stands in its chapter.

| Whose | Asked | For |
|---|---|---|
| SNMP track (`snmp-l2`) | the table of addresses of **one** switch on demand, within seconds; a switch's own addresses and its neighbours' chassis numbers; port power with *no watts left* told apart from *switched off*; **the row of the power table beside each port** (`PoePort.row {group, port}`), missing where it could not be tied | S7, S9a, S13, S29 |
| inventory (Places D2 and D3, P8a) | a device with `transport: none` may have an empty address; an empty name, address or number finds nothing. Whoever comes first writes it, with the test `an_empty_text_finds_no_camera_without_an_address` | S8a |
| monitor (`monitor-says`, `parents`) | `first_failed_at` and `last_ok_at` in `device_down` and `device_up`; what hangs above what; watching a device by a port (554), hundreds at once and without a process each; a lab device knocked at through its lab | S11, S13; both are built there if nobody has |
| topology (Places D2) | a device is found by its name even when its address changed; **only a network device makes an uplink**: a camera that announces itself by LLDP does not turn its port into one | S9a, S29 |
| drivers (`base`, `changes`) | neighbours that nobody knows are told apart by chassis number, not by their name; `operations:` of a profile as **one type**, `commands` or `ways`, owned by `nocturne-changes` | S9a, S5, S14 |
| devices (`dev-import`) | lists with commas, semicolons or tabs | S8a uses the same reader |
| logs, People (`access.trail_days`) | an age of its own for the audit trail, a year | S10 to S18 |
| `pieces`, `settings`, `files`, `wall`, `backup`, `notices`, `routines` | an entry *Live view* in the menu of a device by `deviceActions`; a section of Settings by a file; photos (it takes no film and no firmware: those have folders of their own here); a tile `camera` and one `recorded last night` by `u/tiles.ts`, windows put back, a screen kept awake, a dead page loaded again; the folders under `cameras/` ticked or not; the next person after ten minutes, and **a link, not a picture**, in a message; reports by schedule | S8a, S10, S16b, S18, S22, S27 |
| changes (engine track, `changes`, `logins`) | applying at a time, within a window; `Intent::Login` that names the vault's entry and can be carried out by a profile's `ways`; *strike pictures in messages*, as above; a sentence "8 cameras hang behind this port" at every change that touches a port, from `cameras.list {on}`. One approval for several uses is **not** asked: S31 brings its own rule and has it reviewed | S14, S15, S19, S31 |
| IPAM | `ipam.next_address {prefix_id, count}`: a run that is free in every table at once, held for a day. Until then *Reserve…* takes them one beside the other (`ipam-true`) | S19 |
| simulator and lab (Places D2) | `switch-unmanaged`, whoever comes first; a lab device may have `transport: none` | S11 |
| server and desktop | the routes `GET /api/media`, `/api/media/file`, `/api/media/play`; the scheme `nocturne-media`, and in `spec-desktop.md` that its ticket is the only gate; `window.seen`; the microphone asked for; *Start with this computer*, a switch that is off. Their pinned tests change by exactly these lines | S10, S16b, S18, S23 |
| Places | **one word for *alone there, directly or through something nobody can read***, with D3, and its card says it as our line does; `port/` of the changes, begun by whoever comes first, pauses of 5 s for `bounce` and 10 s for `power_cycle` in both documents, with D15; whom to call, from a place; pictures beside the port test from `cameras.still {from: 'last'}`; the frame of `/go`; angle and reach on a pin; `places.apply` taking over `on_box` once; a port above a box is a remedy only where it gives that box its power | S8a, S9a, S10, S13, S26, S29 |
| People | the rows of its table; *keeping is not taking* ("Rights, visits and the assistant"), **and a still that is taken out is written down, not questioned**; a right of its own for the relay; the three routes of `/api/media` in P3's list of what a session opens; the visit kinds `camera` and `package`; a lease for each track | S10, S18, S23, S25 |
| page of licences | the sources of the packs with their texts (`spec-identify.md`); nothing for video: no codec comes along | S1, S4 |
| documents | `docs/ARCHITECTURE.md`: one RPC surface, one event stream, and a media channel that carries only what an RPC opened; `docs/profiles.md`: the blocks of a camera; `docs/STATUS.md`: what was seen on which real camera, and when | S5, S10 |

**What others may ask of us**, by name: `cameras.list {on}` and
`cameras.summary` (who hangs behind a port, how all are) · `cameras.attachments`
(a recorder's own sockets, for Places) · `cameras.still` · `identity.of` (what a
MAC is) · `logins.state` · in the core the stream, the ledger and
`media`, which know no camera and serve whatever comes next.

## Decisions

* **A camera is a device of the inventory**, not an entry of a second list. So
  monitoring, alerts, changes, search and rights have it from the first day.
* **The place is asked, never kept**: one building corrected on a switch
  corrects two hundred cameras.
* **A port is exact only with a proof.** One camera behind a small switch looks,
  in every table, like one plugged in directly. The line says "directly, or
  through something nobody can read" until the port's power, a test or a person
  settles it.
* **The first page is what needs a look, not the wall.** Most mornings somebody
  wants to know what is wrong; whoever watches chooses the wall as start page.
* **The network is asked before the camera**: it answers without a login, cannot
  be locked, and knows about the dead.
* **Requests stand in files, by name, with their class said twice** (beside the
  request and as a pattern): two of the makes write with `GET`. What no file can
  lift is a short list of the program's own.
* **The maker's own interface first, the standard behind it**: it says more, and
  on many cameras the standard is off or has its own list of accounts. Where it
  has, nothing of it is signed until somebody chose a login for it.
* **Only tables that can be read backwards.** What cannot be read back is not
  offered as a setting.
* **The first of each model goes alone.** Documents are wrong now and then; one
  camera finds out, not two hundred. The first of each new network too.
* **Accounts first, then the password.** A recorder that has a login of its own
  never notices that the administrator's password changed.
* **One typed line for one operation** on many devices, because nobody reads two
  hundred names before typing them.
* **No codec comes along.** The window's own decoder plays, the engine passes
  bytes; what the computer cannot play is said and stepped around. The camera of
  the lab sends JPEG, which every window shows.
* **The desktop's picture is pulled, not pushed**: the shell's own channel takes
  every message twice through two main threads, reaches no worker, and nothing
  holds it back when the page is slow. On a server it is one WebSocket.
* **How many films a recorder gives is learned**, never assumed: one plays at
  once, the next are added until one is refused, and the number is kept for this
  recorder.
* **A port is restarted by the same engine as every change**, although it takes
  ten seconds: it is the one remedy that cuts somebody off. *On* is written
  before *off*, so that a login that may not write is found while the port still
  gives power.
* **The change engine knows no camera, this feature sends nothing.** The key to
  the door for changes is given once, to the engine.
* **Each module makes its own tables** in its `init`. Thirty deliveries beside
  each other would otherwise number the same step of the core's list.
* **The wall is two deliveries**: looking first, then tours, windows and the
  guard's page, which wait for what the desktop learns from `wall`.

**Asked for by a reader, and not done, or done otherwise**, each with its
reason:

* *Moving pictures over plain HTTP by Media Source*: the word *Live* could not
  be earned, and film would cross an open way by the hour.
* *Three stills by one press*: three presses make three, and the last 30 seconds
  can be stepped through afterwards.
* *Fields of our own for IPv6, the speed of the network port, and gain and codec
  of the sound*: no two of the makes' documents mean the same by them; one raw
  setting reaches them.
* *Pictures a camera stored, as a list of their own*: none of the eleven files has
  a documented request for it; where the list of film names them, they are marks
  on the time line.
* *Speaking to all*: one wrong press would speak to a whole site; eight at most.
* *Another player on the desktop*: it would need an open port on that computer.
* *A running time as the proof of a restart*: no make publishes one; the link,
  the answers and the stream prove it.
* *A picture in a message*: a chat group is not a control room; the link opens
  it for whoever may see it.

## Not known

Nothing about a make was tried on a real camera while this was written. Each
line has its safe answer until it is settled.

| Open | Until then | Settled by |
|---|---|---|
| whether the requests in the eleven files do what the documents say | *not checked against a real camera* stands beside them; the first of each model goes alone | *Record a device*, once a model |
| how Dahua's and Uniview's first password travels | a step on the camera's page, noticed by itself | a recording of one's own new camera, proven byte by byte (S30) |
| whether a channel's recordings stay on a Dahua recorder when it is taken out and added again | the plan counts it as *evidence*, one channel first, its film compared afterwards | the first such channel |
| after how many wrong tries a device locks, for how long, and when it forgets | three are assumed, and the third is never sent | its own `login.lock`, read after the first sign-in |
| which socket of a recorder a camera is on | "NVR-2 does not say which port", and a person writes it | the recorder's list while one plug is pulled |
| H.265 in the desktop's window, and how many at once | the self-test decides, not a list | *Video on this computer*, on two or three machines |
| how fast the pull channel is in WebView2 | measured first in S10, before anything is built on it: 16 light and 1 full stream, one core at most. If it is dear: larger answers at longer pauses, then fewer pictures. A listener on this computer stays refused until each objection to it is answered here | S10 |
| whether cameras say that their pictures arrive in order | the engine writes it into the stream's description | the test vectors, then real streams |
| whether a recorder sends film faster than life, and how many films at once | one plays, more are added until one is refused; speed from fetched pieces | each recorder by itself, the first time somebody looks back |
| whether our own H.264 and H.265 test pictures need a licence when they are given out | nothing that ships can write them: the lab sends JPEG, and the writers stand behind the feature `testing` | a lawyer, if anybody ever wants them in the lab |
| how many streams a model gives before it refuses | three, one of them left for its recorder | *all places taken*, remembered by model |
| how long 200 addresses take | half an hour by arithmetic, said in the plan as an estimate | the first batch |
| many canvases in WebKitGTK crash it | Linux comes later; `willReadFrequently` avoids it | then |

**Questions to whoever runs the place**, each with the answer that holds until
there is another: may one spare camera and one recorder of each make be recorded
(*Record a device*, nothing is written on them)? *Not yet: everything stays "not
checked against a real camera".* · May the first set-up of one new camera, on
its own page, with a password thrown away afterwards, be recorded? *No: then it
stays three presses a camera.* · May pictures leave the computer Nocturne runs
on? *No.* · Keep the newest picture of each camera here? *No.* · Accounts of
their own for the recorder and for Nocturne? *Recommended, not done.* · May a
port be switched off and on by itself? *No.* · How many days of film are
promised? *Shown, not judged.* · In which buildings may one listen? *In none.* ·
Camera names into port descriptions? *Offered at each change.* · How long is the
watch log kept? *A year.* · May a visit get a finished copy by a link? *No.*

**Sources of the files**, read on 25 December 2026; `doc`, `std` and `seen` in
the profiles mean these. Facts were taken, no text and no code.

| Make | `doc` | `seen` |
|---|---|---|
| Dahua | *API of HTTP Protocol Specification* V3.35 (2023) as Intelbras publishes it, V2.12 (2017) as Amcrest does; *ConfigTool User's Manual* V1.2.6; web manuals 3.0 and 5.0; comments in the published SDK headers | `rroller/dahua`, `Valeritylive/CamScout`, `wojciehm/open-dahua-h5a` (its lists of names only), `cogini/onvif` (a recorded answer) |
| Uniview | *LightAPI InterFace User Guide* v3.00 (2017), *Network Camera User Manual* V3.00 (2022), *EZTools 3.0 User Manual* V1.13, *How to Get the URLs for Uniview IPC and NVR* V1.1 (2023) | `killlowkey/video-sim`, `C-Damo/uniview-nvr-events`, `mandgeo/uniview-ha`, `ixian-ukraine/blueos-extension-cam-bridge` |
| Hikvision | *Intelligent Security API (General Application) Developer Guide* (2019), ISAPI 2.6. Newer ones are for its partners: access is to be asked for before this file grows | `hiktools`, Home Assistant |
| all | ONVIF Core 26.06, Profiles S, T, G; WS-Discovery (2005); RFC 2326, 3550, 6184, 7798, 7616; IEC 62676-4:2025 for pixels per metre, as Axis quotes it | `retina`, `go2rtc`, FFmpeg's reader of `.dav` (facts only: LGPL) |

## Appendix: the profile files

Eleven files for `crates/nocturne-drivers/profiles/`, to be copied as they
stand; a file whose name begins with `_` is a parent and no device type of its
own.

`_onvif_device.yaml`

```yaml
id: _onvif_device                  # abstract: what the open standard gives, for every make
name: ONVIF device
kind: camera
maturity: community

api:
  schemes: [https, http]
  ports: {http: 80, https: 443, rtsp: 554}
  login:
    ways: [digest, token]          # never both on one request; the token uses the device's own clock
    onvif_accounts: same
    lock: {tries: 3, minutes: 30, locks: [account], assumed: true}     # nobody said: be careful
  pace: {at_once: 1, gap_ms: 100, answer_s: 10, answer_kib: 1024}

reads:                             # `onvif:` names an operation of the engine; its answer comes in the common words
  facts:        [{onvif: GetDeviceInformation}, {onvif: GetNetworkInterfaces, optional: true}]
  clock:        [{onvif: GetSystemDateAndTime, login: none}]
  video_limits: [{onvif: GetVideoEncoderConfigurationOptions}]
  accounts:     [{onvif: GetUsers, optional: true}]

settings:                          # each property is a list of ways; the first the device knows is used and remembered
  name.device:    [{onvif: SetHostname}]
  name.channel:   [{onvif: SetOSD}]    # the plain text of the picture; where there are several, a person says which is the name
  text.name:      [{onvif: SetOSD}]
  text.clock:     [{onvif: SetOSD}]
  text.own:       [{onvif: SetOSD}]
  network.ipv4:                    # which of the last two goes first is the engine's rule; the gateway is read back before the address is sent
    - steps: [{onvif: SetDNS}, {onvif: SetNetworkDefaultGateway}, {onvif: SetNetworkInterfaces, then: {cuts_off: true, may_restart: true}}]
  network.ports:  [{onvif: SetNetworkProtocols, then: {cuts_off: true}}]
  network.allow:  [{onvif: SetIPAddressFilter, then: {cuts_off: true}}]
  network.search: [{onvif: SetDiscoveryMode}]
  time.source:                     # naming a time server does not switch it on: that is the second call
    - steps: [{onvif: SetNTP}, {onvif: SetSystemDateAndTime, with: {kind: ntp}}]
  time.zone:      [{onvif: SetSystemDateAndTime}]
  time.summer:    [{onvif: SetSystemDateAndTime}]
  time.now:       [{onvif: SetSystemDateAndTime}]
  video.main:     [{onvif: SetVideoEncoderConfiguration, limits: video_limits, then: {breaks_streams: true}}]
  video.light:    [{onvif: SetVideoEncoderConfiguration, limits: video_limits, then: {breaks_streams: true}}]
  picture.look:   [{onvif: SetImagingSettings}]
  picture.sharp:  [{onvif: SetImagingSettings}]
  picture.backlight: [{onvif: SetImagingSettings}]
  picture.daynight:  [{onvif: SetImagingSettings}]
  picture.turn:   [{onvif: SetVideoSourceConfiguration, then: {may_restart: true}}]
  picture.masks:  [{onvif: SetMask}]

operations:
  restart:  {ways: [{onvif: SystemReboot}], back_within_s: 180, assumed: true, way_back: none_needed}
  defaults: {ways: [{onvif: SetSystemFactoryDefault, with: {level: Soft}}], keeps: [address], way_back: settings_copy}
  factory:  {ways: [{onvif: SetSystemFactoryDefault, with: {level: Hard}}], keeps: [], way_back: none, becomes: new}
  # Some makes keep a second list of accounts for ONVIF. There the first of these calls would change the wrong password
  # and report success: hence `when`. The second needs a login that was chosen for the standard on this device.
  password:       {ways: [{onvif: SetUser, when: {onvif_accounts: same}}], way_back: old_password, then_try: [web, rtsp, onvif]}
  onvif_password: {ways: [{onvif: SetUser, when: {onvif_accounts: own}}], way_back: old_password, then_try: [onvif]}
  account_add:    {ways: [{onvif: CreateUsers, when: {onvif_accounts: same}}], way_back: account_remove}
  account_remove: {ways: [{onvif: DeleteUsers, when: {onvif_accounts: same}}], way_back: none}
  firmware:       {ways: [{onvif: StartFirmwareUpgrade}], takes_min: 10, way_back: none}
  preset_save:    {ways: [{onvif: SetPreset}], way_back: old_position}
  preset_remove:  {ways: [{onvif: RemovePreset}], way_back: old_position}

streams:
  main:     [{onvif: GetStreamUri, with: {profile: best}}]
  light:    [{onvif: GetStreamUri, with: {profile: light}}]
  still:    [{onvif: GetSnapshotUri}]
  playback: [{onvif: GetReplayUri, clock: utc}]

use:
  move:    [{onvif: ContinuousMove, stops_itself: true}]
  stop:    [{onvif: Stop}]
  goto:    [{onvif: GotoPreset}]
  presets: [{onvif: GetPresets}]
  focus:   [{onvif: Move}]
  relay:   [{onvif: SetRelayOutputState}]
  talk:    [{rtsp_back: true}]
  key_picture: [{onvif: SetSynchronizationPoint}]

events:     [{onvif: PullPoint}]   # we ask, nothing listens here
recordings: [{onvif: FindRecordings, clock: utc}]
limits: {streams: 3, films: 1, assumed: true}
```

`onvif_camera.yaml`

```yaml
id: onvif_camera                   # any make without a file of its own
name: Camera (open standard)
kind: camera
extends: _onvif_device
maturity: community
detect: {identity: {speaks: onvif, kind: [camera, encoder, intercom]}}     # a file that names a builder stands before this one
```

`onvif_recorder.yaml`

```yaml
id: onvif_recorder
name: Recorder (open standard)
kind: recorder
extends: _onvif_device
maturity: community
detect: {identity: {speaks: onvif, kind: [recorder]}}
channels: {steps: [{onvif: GetVideoSources, map: {index: number, name: name}}], says_state: false, own_network: {says_port: false}}
limits: {streams: 8, films: 1, assumed: true}
```

`rtsp_camera.yaml`

```yaml
id: rtsp_camera                    # a stream address a person typed, and nothing else
name: Picture by address
kind: camera
maturity: community
detect: {identity: {speaks: rtsp, kind: [camera, encoder]}}
api:
  ports: {rtsp: 554}
  login: {ways: [digest], basic: ask, lock: {tries: 3, minutes: 30, locks: [account], assumed: true}}
  pace: {at_once: 1, gap_ms: 100, answer_s: 10, answer_kib: 1024}
streams:                           # the address is kept with the camera; a login found in it is taken out and offered to the vault
  main:  [{rtsp: "{typed:main}"}]
  light: [{rtsp: "{typed:light}"}]
limits: {streams: 2, assumed: true}
```

`_dahua.yaml`

```yaml
id: _dahua                         # abstract: what cameras and recorders with this maker's firmware share
name: Dahua firmware
vendor: Dahua
extends: _onvif_device             # the standard's ways stay as the second choice behind the maker's
maturity: community
proven: []                         # recordings of real devices, by name; only the fixture test may fill it

new:                               # a device fresh out of the box
  address: 192.168.1.108
  dhcp: false
  first_login: none                # there is no password until somebody sets one
  first_password:
    way: page                      # the maker publishes no request for it: its page or its recorder does it
    watch: {finder: dahua_search, field: maker.state, becomes: set_up}       # the finder stands in the identification packs
    by_itself: "A recorder of this maker with Plug and Play on sets one by itself, on its PoE ports and in its network."
  password: {min: 8, max: 32, kinds: 2, never: "'\";:& "}

forgot:
  - "Open the camera's own page and choose Forgot password. It shows a code to scan."
  - "A number comes by e-mail to the address given at the first setup. It is good for 24 hours."
  - "No address was given, or the function is off: hold the button inside the camera. It is new afterwards."

page: {path: "/", needs: "Old firmware (web page 3.0): a plug-in and an old browser. New (5.0): a current Chrome or Edge."}

says:                              # the maker's words for ours, from its manuals: for the search box, the filter and the hints
  video.light: [Sub Stream, Extra Stream]
  video.smart: [Smart Codec]
  video.main.key_every: [I Frame Interval]
  video.main.rate: [Bit Rate Type, CBR, VBR]
  text.name: [Channel Title]
  text.clock: [Time Title]
  text.own: [Text Overlay]
  picture.masks: [Privacy Masking]
  picture.hz: [Anti-flicker]
  picture.lamps: [Illuminator]
  picture.backlight: [WDR, BLC, HLC, SSA]
  motion.smart: [SMD]
  covered: [Video Tampering]
  network.allow: [IP Filter, Firewall]
  network.cloud: [P2P]
  network.safe_login: [Private Protocol]
  record.fill_in: [ANR]
  upkeep.weekly_restart: [Auto Reboot]
  patrol: [Tour]

values:                            # what may be put into a request, with an example; anything else is refused before it is sent
  doc:   {is: '^[A-Za-z0-9_]{1,40}$', like: Network}
  time:  {is: '^\d{4}-\d{1,2}-\d{1,2} \d{1,2}:\d{1,2}:\d{1,2}$', like: "2026-12-25 9:05:00"}
  user:  {is: '^[A-Za-z0-9_@.-]{1,31}$', like: nocturne}
  group: {is: '^(admin|user)$', like: user}
  path:  {is: '^/[A-Za-z0-9_/.\[\]@-]{1,200}$', like: "/mnt/sd/2026-12-25/001/dav/19/19.57.12-19.58.25[M][0@0][0].dav"}
  token: {is: '^\d{1,12}$', like: "08137"}
  sub:   {is: '^[012]$', like: "0"}                        # 0 the full picture, 1 the light one, 2 the third

policy:                            # said a second time, on purpose: a request must match here as well as carry its class
  read_only:
    - '^GET /cgi-bin/[A-Za-z]+\.cgi\?action=get\w+(&[A-Za-z0-9_.\[\]]+=[A-Za-z0-9_.~%\[\]-]*)*$'
    - '^GET /cgi-bin/eventManager\.cgi\?action=attach&codes=\[All\]&heartbeat=\d{1,2}$'
    - '^GET /cgi-bin/mediaFileFind\.cgi\?action=(factory\.create|findFile|findNextFile|close)(&[A-Za-z.]+=[A-Za-z0-9.~%-]*)*$'
    - '^GET /cgi-bin/log\.cgi\?action=(startFind|doFind|stopFind)(&[A-Za-z.]+=[A-Za-z0-9.~%-]*)*$'
    - '^POST /cgi-bin/api/\w+/get[A-Z]\w*$'
  use:
    - '^GET /cgi-bin/snapshot\.cgi\?channel=\d{1,4}$'
    - '^GET /cgi-bin/RPC_Loadfile/[A-Za-z0-9_/.%\[\]-]{1,400}$'
    - '^GET /cgi-bin/loadfile\.cgi\?action=startLoad&channel=\d{1,4}&startTime=[0-9%A-]+&endTime=[0-9%A-]+&subtype=[012]&Types=dav$'

api:
  schemes: [https, http]
  ports: {http: 80, https: 443, rtsp: 554, maker: 37777}
  login:
    ways: [digest]                 # SHA-256 or MD5, as the device offers
    basic: ask                     # very old firmware only: the password would travel readable; a person decides
    onvif_accounts: own            # a second list on many versions
    refused: [401]
    not_allowed: [403]
    lock: {tries: 5, minutes: 5, locks: [account, address], ask: login.lock, assumed: true}   # the device tells its own numbers there
  pace: {at_once: 2, gap_ms: 100, answer_s: 10, answer_kib: 2048}
  channel: {asks_from: 1, tells_from: 0}             # {channel} counts from 1, {index} from 0
  dialect:
    answers: keys                  # table.General.MachineName=Gate 3
    strip: "table."
    done: '^OK\s*$'                # nothing else is success
    refused: '^\s*Error'           # comes with status 200
    absent: {status: [404, 501], empty: true}        # "not on this device", never "device down"
    plain: "[]."                   # must not be percent-encoded
  secrets: ['(?i)(pass(word|wd)?|pwd|token|secret|authkey)$', '(?i)\bkeys?(\[\d+\])?$']
  store: {read: config, write: set_config, whole: false}      # only the changed fields are sent
  read_only_docs: [LLDPGlobal, DeviceDiscovery, VSP_ONVIF, Https, Web, DVRIP, PwdReset, LoginRestriction,
                   DigestAlgorithm, Multicast, IPv6]          # known by name only: may be recorded, never written
  requests:
    model:       {get: "/cgi-bin/magicBox.cgi?action=getDeviceType",      class: read, from: doc}
    serial:      {get: "/cgi-bin/magicBox.cgi?action=getSerialNo",        class: read, from: doc}
    version:     {get: "/cgi-bin/magicBox.cgi?action=getSoftwareVersion", class: read, from: doc}
    hardware:    {get: "/cgi-bin/magicBox.cgi?action=getHardwareVersion", class: read, from: doc}
    clock:       {get: "/cgi-bin/global.cgi?action=getCurrentTime",       class: read, from: doc}
    config:      {get: "/cgi-bin/configManager.cgi?action=getConfig&name={doc}", class: read, from: doc, may_hold_secrets: true}
    link:        {get: "/cgi-bin/netApp.cgi?action=getInterfaces",        class: read, from: doc}
    disks:       {get: "/cgi-bin/storageDevice.cgi?action=getDeviceAllInfo", class: read, from: doc}
    accounts:    {get: "/cgi-bin/userManager.cgi?action=getUserInfoAll",  class: read, from: doc, may_hold_secrets: true}
    sessions:    {get: "/cgi-bin/userManager.cgi?action=getActiveUserInfoAll", class: read, from: doc}
    recording:   {post: "/cgi-bin/api/recordManager/getStateAll", json: {}, class: read, from: doc}
    listen:      {get: "/cgi-bin/eventManager.cgi?action=attach&codes=[All]&heartbeat=5", class: read, from: doc}
    find_open:   {get: "/cgi-bin/mediaFileFind.cgi?action=factory.create", class: read, from: doc}
    find_start:  {get: "/cgi-bin/mediaFileFind.cgi?action=findFile&object={token}&condition.Channel={channel}&condition.StartTime={time:from}&condition.EndTime={time:to}", class: read, from: doc}
    find_next:   {get: "/cgi-bin/mediaFileFind.cgi?action=findNextFile&object={token}&count=100", class: read, from: doc}
    find_close:  {get: "/cgi-bin/mediaFileFind.cgi?action=close&object={token}", class: read, from: doc}
    log_start:   {get: "/cgi-bin/log.cgi?action=startFind&condition.StartTime={time:from}&condition.EndTime={time:to}", class: read, from: doc}
    log_next:    {get: "/cgi-bin/log.cgi?action=doFind&token={token}&count=100", class: read, from: doc}
    log_close:   {get: "/cgi-bin/log.cgi?action=stopFind&token={token}",  class: read, from: doc}
    upgrade_state: {get: "/cgi-bin/upgrader.cgi?action=getState",         class: read, from: doc}
    still:       {get: "/cgi-bin/snapshot.cgi?channel={channel}", class: use, answer: jpeg, from: doc}
    fetch:       {get: "/cgi-bin/RPC_Loadfile{path}", class: use, answer: file, from: doc}
    fetch_span:  {get: "/cgi-bin/loadfile.cgi?action=startLoad&channel={channel}&startTime={time:from}&endTime={time:to}&subtype={sub:stream}&Types=dav", class: use, answer: file, from: doc}
    set_config:  {get: "/cgi-bin/configManager.cgi?action=setConfig&{pairs}", class: change, hide: [pairs], from: doc}
    set_clock:   {get: "/cgi-bin/global.cgi?action=setCurrentTime&time={time}", class: change, from: doc}
    set_normal:  {get: "/cgi-bin/configManager.cgi?action=restore&names[0]={doc}", class: change, from: doc}
    password:    {get: "/cgi-bin/userManager.cgi?action=modifyPassword&name={user}&pwd={secret:new}&pwdOld={secret:old}", class: change, hide: [secret:new, secret:old], from: doc}
    onvif_password: {get: "/cgi-bin/userManager.cgi?action=modifyPasswordByManager&userName={user}&pwd={secret:new}&managerName={user:manager}&managerPwd={secret:manager}&accountType=1", class: change, hide: [secret:new, secret:manager], from: doc}
    account_add: {get: "/cgi-bin/userManager.cgi?action=addUser&user.Name={user}&user.Password={secret:new}&user.Group={group}&user.Sharable=true&user.Reserved=false", class: change, hide: [secret:new], from: doc}
    account_del: {get: "/cgi-bin/userManager.cgi?action=deleteUser&name={user}", class: change, from: doc}
    reboot:      {get: "/cgi-bin/magicBox.cgi?action=reboot", class: disruptive, from: doc}
    reset_soft:  {get: "/cgi-bin/magicBox.cgi?action=resetSystemEx&type=1", class: dangerous, from: doc}
    reset_hard:  {get: "/cgi-bin/magicBox.cgi?action=resetSystemEx&type=0", class: dangerous, from: doc}   # `type` is always sent: without it the device takes 0
    upgrade:     {post: "/cgi-bin/upgrader.cgi?action=uploadFirmware", file: upgrade, class: dangerous, from: doc}
    format:      {get: "/cgi-bin/storageDevice.cgi?action=setDevice&type=FormatPatition&path={path}", class: dangerous, from: doc}   # the document's own spelling

reads:
  facts:
    - {request: model,    map: {model: type}}
    - {request: serial,   map: {serial: sn}}
    - {request: version,  map: {os_version: {at: version, upto: ","}, built: {at: version, after: "build:"}}, optional: true}
    - {request: hardware, map: {hardware: version}, optional: true}
    - {request: config, with: {doc: Network}, map: {mac: {at: Network.eth0.PhysicalAddress, form: mac}}, optional: true}
  clock:     [{request: clock, map: {now: {at: result, form: device_local}}}]
  network:   [{request: link, map: {mbps: "netInterface[0].Speed", up: {at: "netInterface[0].ConnStatus", as: {"true": Connected, "false": [Disconn, Down]}}}, optional: true}]
  storage:   [{request: disks, rows: "list.info[*]", map: {name: Name, state: {at: State, as: {good: Success, bad: Error, starting: Initializing}}, total_mb: {at: "Detail[0].TotalBytes", scale: 1048576}, used_mb: {at: "Detail[0].UsedBytes", scale: 1048576}, failed: "Detail[0].IsError"}, optional: true}]
  accounts:  [{request: accounts, rows: ["user[*]", "users[*]"], map: {name: Name, group: Group}, optional: true}]
  sessions:  [{request: sessions, rows: "users[*]", map: {name: name, from: ip, with: clienttype, since: {at: logintime, form: device_local}}, clock: device_local, optional: true}]
  recording: [{request: recording, rows: "state[*]", map: {index: "{*}", recording: {at: Main.State, form: bit}}, optional: true}]
  log:       [{open: log_start, next: log_next, close: log_close, token: token, rows: "items[*]", map: {at: {at: Time, form: device_local}, what: Type, who: User, text: Detail.Data}, clock: device_local, optional: true}]

settings:
  name.device:  [{doc: General, keys: {text: General.MachineName}}]
  name.channel: [{doc: ChannelTitle, keys: {text: {at: "ChannelTitle[{index}].Name", line_break: "|"}}}]
  network.ipv4:
    - doc: Network
      base: Network.eth0
      keys: {dhcp: DhcpEnable, address: IPAddress, prefix: {at: SubnetMask, form: mask}, gateway: DefaultGateway,
             dns1: "DnsServers[0]", dns2: "DnsServers[1]"}
      together: all                # one request, or the camera moves half set
      then: {cuts_off: true, answer_may_be_lost: true}
  network.ports:      [{doc: RTSP, keys: {rtsp: RTSP.Port}, then: {cuts_off: rtsp, needs_restart: true}}]
  network.onvif:      [{doc: UserGlobal, keys: {login: UserGlobal.OnvifLoginCheck}}]
  network.ssh:        [{doc: SSHD, keys: {enabled: SSHD.Enable}}]
  network.upnp:       [{doc: UPnP, keys: {enabled: UPnP.Enable}}]
  network.cloud:      [{doc: T2UServer, keys: {enabled: T2UServer.Enable}, from: seen}]
  network.phone_app:  [{doc: VSP_PaaS, keys: {enabled: VSP_PaaS.Enable}, from: seen}]
  network.safe_login: [{doc: LoginAuthCtrl, keys: {enabled: {at: LoginAuthCtrl.PriSvrPolicy, as: {"true": 1, "false": 2}}}}]
  network.allow:
    - doc: AccessFilter
      keys: {enabled: AccessFilter.Enable, kind: {at: AccessFilter.Type, as: {only: TrustList, never: BannedList}}, only: "AccessFilter.TrustList[*]", never: "AccessFilter.BannedList[*]"}
      then: {cuts_off: true}       # the plan refuses a list that shuts this computer or a recorder out
  login.lock:   [{doc: General, keys: {enabled: General.LockLoginEnable, tries: General.LockLoginTimes, minutes: {at: General.LoginFailLockTime, scale: 60}, forgets_s: General.CheckDuration}}]
  time.source:  [{doc: NTP, keys: {kind: {at: NTP.Enable, as: {ntp: true, manual: false}}, server: NTP.Address, port: NTP.Port, every_min: NTP.UpdatePeriod}}]
  time.zone:
    - doc: NTP
      keys:
        offset_min:                # the maker counts zones; 33 and above are missing on old firmware
          at: NTP.TimeZone
          as: {"0": 0, "60": 1, "120": 2, "180": 3, "210": 4, "240": 5, "270": 6, "300": 7, "330": 8, "345": 9, "360": 10,
               "390": 11, "420": 12, "480": 13, "540": 14, "570": 15, "600": 16, "660": 17, "720": 18, "780": 19, "-60": 20,
               "-120": 21, "-180": 22, "-210": 23, "-240": 24, "-300": 25, "-360": 26, "-420": 27, "-480": 28, "-540": 29,
               "-600": 30, "-660": 31, "-720": 32, "-270": 33, "630": 34, "840": 35, "-570": 36, "510": 37, "525": 38, "765": 39}
  time.summer:
    - doc: Locales
      base: Locales
      keys: {enabled: DSTEnable, from_month: DSTStart.Month, from_week: {at: DSTStart.Week, as: {first: 1, second: 2, third: 3, fourth: 4, last: -1}},
             from_day: {at: DSTStart.Day, as: {sun: 0, mon: 1, tue: 2, wed: 3, thu: 4, fri: 5, sat: 6}}, from_hour: DSTStart.Hour,
             to_month: DSTEnd.Month, to_week: {at: DSTEnd.Week, as: {first: 1, second: 2, third: 3, fourth: 4, last: -1}},
             to_day: {at: DSTEnd.Day, as: {sun: 0, mon: 1, tue: 2, wed: 3, thu: 4, fri: 5, sat: 6}}, to_hour: DSTEnd.Hour}
  time.now:     [{request: set_clock, read: clock, keys: {now: {at: time, form: device_local}}, check: {within_s: 3}}]
  record.week:
    - doc: Record
      keys: {week: {at: "Record[{index}].TimeSection", form: week_lines, line: "{kinds} {from}-{to}", days: {sun: 0, mon: 1, tue: 2, wed: 3, thu: 4, fri: 5, sat: 6}, kinds: {always: 1, motion: 2, alarm: 4}}, before_s: "Record[{index}].PreRecord"}
  record.mode:  [{doc: RecordMode, keys: {mode: {at: "RecordMode[{index}].Mode", as: {by_plan: 0, always: 1, never: 2}}}}]
  upkeep.weekly_restart: [{doc: AutoMaintain, base: AutoMaintain, keys: {day: {at: AutoRebootDay, as: {never: -1, sun: 0, mon: 1, tue: 2, wed: 3, thu: 4, fri: 5, sat: 6, daily: 7}}, hour: AutoRebootHour, minute: AutoRebootMinute}}]

operations:
  restart:   {ways: [{request: reboot}], back_within_s: 180, assumed: true, way_back: none_needed}
  defaults:  {ways: [{request: reset_soft}], keeps: [address, accounts], way_back: settings_copy}
  factory:   {ways: [{request: reset_hard}], keeps: [], way_back: none, becomes: new}
  password:  {ways: [{request: password}], way_back: old_password, then_try: [web, rtsp]}     # the list for ONVIF is another one
  onvif_password: {ways: [{request: onvif_password}], way_back: old_password, then_try: [onvif]}
  account_add:    {ways: [{request: account_add}], way_back: account_remove}
  account_remove: {ways: [{request: account_del}], way_back: none}        # its password is not known to us
  picture_normal: {ways: [{request: set_normal, with: {doc: [VideoColor, VideoInSharpness, VideoInBacklight, VideoInDayNight, VideoInWhiteBalance]}}], way_back: settings_copy}
  format:    {ways: [{request: format}], way_back: none}
  firmware:
    ways: [{request: upgrade}]
    watch: {request: upgrade_state, state: state.State, percent: state.Progress, good: [Succeeded], bad: [DownloadFailed, Failed, Invalid, NotEnoughMemory, Cancelled]}
    takes_min: 10
    way_back: none

streams:                           # the login never stands in an address; the sound comes with the picture
  main:     [{rtsp: "/cam/realmonitor?channel={channel}&subtype=0"}]
  light:    [{rtsp: "/cam/realmonitor?channel={channel}&subtype=1"}]
  still:    [{request: still}]
  playback: [{rtsp: "/cam/playback?channel={channel}&starttime={from}&endtime={to}", clock: device_local, format: "%Y_%m_%d_%H_%M_%S", speed: reopen}]

events:
  - request: listen
    read: multipart_lines          # Code=VideoMotion;action=Start;index=0;data={…}
    beat_s: 5
    names: {VideoMotion: motion, SmartMotionHuman: person, SmartMotionVehicle: vehicle, VideoBlind: covered, VideoLoss: no_signal,
            VideoAbnormalDetection: turned, CrossLineDetection: line, CrossRegionDetection: zone, AlarmLocal: input,
            StorageNotExist: no_disk, StorageFailure: disk_failed, StorageLowSpace: disk_full, LoginFailure: login_refused,
            NetAbort: link_lost, IPConflict: address_twice}
    # `index` is the channel, counted from 0; a code that is not in the list is kept under the maker's own name

recordings:                        # not sorted, pages shorter than asked: read until nothing is found, sorted here, always closed
  - {open: find_open, start: find_start, next: find_next, close: find_close, token: result, rows: "items[*]", clock: device_local, sorted: false,
     read_until: found_none, map: {from: StartTime, to: EndTime, kinds: "Events[*]", path: FilePath, bytes: Length}, fetch: fetch, fetch_span: fetch_span, container: dav}

limits: {streams: 6, films: 1, users: 10, assumed: true}         # the manual says ten people at once; the rest is learned from a refusal
```

`dahua_camera.yaml`

```yaml
id: dahua_camera
name: Dahua camera
kind: camera
extends: _dahua
description: >-
  Cameras, domes and door stations with Dahua's firmware, whatever the label on them says. Read and set over the maker's
  published HTTP interface, over ONVIF where that says more. Not checked against a real device yet.
maturity: community

detect: {identity: {builder: dahua, kind: [camera, encoder, intercom]}}

values:
  code: {is: '^(Continuously|GotoPreset|ZoomTele|ZoomWide|IrisLarge|IrisSmall|StartTour|StopTour)$', like: GotoPreset}
  io:   {is: '^[12]$', like: "1"}
  num:  {is: '^-?\d{1,5}(\.\d{1,4})?$', like: "0.5"}
  place: {is: '^\d{1,4}$', like: "4096"}

policy:                            # saving and clearing a preset go by the same address: there the code decides
  use:
    - '^GET /cgi-bin/ptz\.cgi\?action=start&channel=\d{1,4}&code=(Continuously|GotoPreset|ZoomTele|ZoomWide|IrisLarge|IrisSmall|StartTour|StopTour)(&arg[1-4]=-?\d{1,5}(\.\d{1,4})?){4}$'
    - '^GET /cgi-bin/ptz\.cgi\?action=stop&channel=\d{1,4}&code=(Continuously|ZoomTele|ZoomWide|IrisLarge|IrisSmall)&arg1=0&arg2=0&arg3=0&arg4=0$'
    - '^GET /cgi-bin/ptzBase\.cgi\?action=moveDirectly&channel=\d{1,4}(&(start|end)Point\[[01]\]=\d{1,5}){4}$'
    - '^GET /cgi-bin/devVideoInput\.cgi\?action=adjustFocus&channel=\d{1,4}&focus=\d(\.\d{1,4})?&zoom=\d(\.\d{1,4})?$'
    - '^GET /cgi-bin/devVideoInput\.cgi\?action=autoFocus&channel=\d{1,4}$'
    - '^GET /cgi-bin/coaxialControlIO\.cgi\?action=control&channel=\d{1,4}&info\[0\]\.Type=[12]&info\[0\]\.IO=[12]&info\[0\]\.TriggerMode=2$'
    - '^GET /cgi-bin/rainBrush\.cgi\?action=moveOnce&channel=\d{1,4}$'

api:
  requests:
    encode_caps: {get: "/cgi-bin/encode.cgi?action=getConfigCaps&channel={channel}",     class: read, from: doc}
    video_caps:  {get: "/cgi-bin/devVideoInput.cgi?action=getCaps&channel={channel}",    class: read, from: doc}
    lens:        {get: "/cgi-bin/devVideoInput.cgi?action=getFocusStatus&channel={channel}", class: read, from: doc}
    can_move:    {get: "/cgi-bin/ptz.cgi?action=getCurrentProtocolCaps&channel={channel}", class: read, from: doc}
    presets:     {get: "/cgi-bin/ptz.cgi?action=getPresets&channel={channel}",           class: read, from: doc}
    lamp_state:  {get: "/cgi-bin/coaxialControlIO.cgi?action=getstatus&channel={channel}", class: read, from: doc}
    ptz:         {get: "/cgi-bin/ptz.cgi?action=start&channel={channel}&code={code}&arg1={num:1}&arg2={num:2}&arg3={num:3}&arg4={num:4}", class: use, from: doc}
    ptz_stop:    {get: "/cgi-bin/ptz.cgi?action=stop&channel={channel}&code={code}&arg1=0&arg2=0&arg3=0&arg4=0", class: use, from: doc}
    ptz_centre:  {get: "/cgi-bin/ptzBase.cgi?action=moveDirectly&channel={channel}&startPoint[0]={place:x1}&startPoint[1]={place:y1}&endPoint[0]={place:x2}&endPoint[1]={place:y2}", class: use, from: doc}
    focus:       {get: "/cgi-bin/devVideoInput.cgi?action=adjustFocus&channel={channel}&focus={num:focus}&zoom={num:zoom}", class: use, from: doc}
    focus_auto:  {get: "/cgi-bin/devVideoInput.cgi?action=autoFocus&channel={channel}",  class: use, from: doc}
    lamp:        {get: "/cgi-bin/coaxialControlIO.cgi?action=control&channel={channel}&info[0].Type=1&info[0].IO={io}&info[0].TriggerMode=2", class: use, from: doc}
    siren:       {get: "/cgi-bin/coaxialControlIO.cgi?action=control&channel={channel}&info[0].Type=2&info[0].IO={io}&info[0].TriggerMode=2", class: use, from: doc}
    wiper:       {get: "/cgi-bin/rainBrush.cgi?action=moveOnce&channel={channel}",       class: use, from: doc}
    preset_save: {get: "/cgi-bin/ptz.cgi?action=start&channel={channel}&code=SetPreset&arg1=0&arg2={num:preset}&arg3=0", class: change, from: doc}
    preset_del:  {get: "/cgi-bin/ptz.cgi?action=start&channel={channel}&code=ClearPreset&arg1=0&arg2={num:preset}&arg3=0", class: change, from: doc}

reads:
  video_limits:                    # one row a stream
    - request: encode_caps         # its sizes come as "2048 x 1536,1080,SXGA,720,D1": numbers, or names from the document's table
      set: {stream: main}
      map:
        codecs: {at: "caps.MainFormat[0].Video.CompressionTypes", form: list, as: &codecs {h264: H.264, h265: H.265, mjpeg: MJPG}}
        sizes: {at: "caps.MainFormat[0].Video.ResolutionTypes", form: sizes, as: &sizes {352x288: [CIF], 640x360: [NHD], 640x480: [VGA], 704x576: [D1], 1280x720: [720P, "720"], 1280x960: [1_3M],
                1280x1024: [SXGA], 1600x1200: [UXGA], 1920x1080: [1080P, "1080"], 2048x1536: [3M], 2560x1920: [5_1M], 3840x2160: [QFHD]}}     # CIF and D1 as where the mains has 50 Hz
        kbps: {at: "caps.MainFormat[0].Video.BitRateOptions", form: range}
        fps_max: "caps.MainFormat[0].Video.FPSMax"
    - request: encode_caps
      set: {stream: light}
      map:
        codecs: {at: "caps.ExtraFormat[0].Video.CompressionTypes", form: list, as: *codecs}
        sizes: {at: "caps.ExtraFormat[0].Video.ResolutionTypes", form: sizes, as: *sizes}
        kbps: {at: "caps.ExtraFormat[0].Video.BitRateOptions", form: range}
        fps_max: "caps.ExtraFormat[0].Video.FPSMax"
      optional: true
  lens:         [{request: video_caps, map: {motor_focus: caps.ElectricFocus, masks: caps.CoverCount}}, {request: lens, map: {focus: status.Focus, zoom: status.Zoom}, optional: true}]

settings:                          # {set} is 0 day, 1 night, 2 normal
  text.name:    [{doc: VideoWidget, base: "VideoWidget[{index}].ChannelTitle", keys: {enabled: EncodeBlend, left: {at: "Rect[0]", grid: 8191}, top: {at: "Rect[1]", grid: 8191}}}]
  text.clock:   [{doc: VideoWidget, base: "VideoWidget[{index}].TimeTitle", keys: {enabled: EncodeBlend, left: {at: "Rect[0]", grid: 8191}, top: {at: "Rect[1]", grid: 8191}, week_day: ShowWeek}}]
  text.own:     [{doc: VideoWidget, base: "VideoWidget[{index}].UserDefinedTitle[{slot}]", keys: {enabled: EncodeBlend, text: {at: Text, line_break: "|"}, left: {at: "Rect[0]", grid: 8191}, top: {at: "Rect[1]", grid: 8191}}}]
  picture.masks: [{doc: VideoWidget, base: "VideoWidget[{index}].Covers[{slot}]", keys: {enabled: EncodeBlend, left: {at: "Rect[0]", grid: 8191}, top: {at: "Rect[1]", grid: 8191}, right: {at: "Rect[2]", grid: 8191}, bottom: {at: "Rect[3]", grid: 8191}}}]
  video.main:
    - doc: Encode
      base: "Encode[{index}].MainFormat[0]"
      keys: &stream                # the same names in every stream
        enabled: VideoEnable
        codec: {at: Video.Compression, as: {h264: H.264, h265: H.265, mjpeg: MJPG}}
        width: Video.Width
        height: Video.Height
        fps: Video.FPS
        kbps: Video.BitRate
        rate: {at: Video.BitRateControl, as: {cbr: CBR, vbr: VBR}}
        quality: {at: Video.Quality, scale: [1, 6]}
        key_every: Video.GOP
        sound: AudioEnable
      together: [codec, width, height, fps, kbps]
      limits: video_limits
      then: {may_restart: true, breaks_streams: true}
  video.light:  [{doc: Encode, base: "Encode[{index}].ExtraFormat[0]", keys: *stream, together: [codec, width, height, fps, kbps], limits: video_limits, then: {breaks_streams: true}}]
  video.third:  [{doc: Encode, base: "Encode[{index}].ExtraFormat[1]", keys: *stream, together: [codec, width, height, fps, kbps], limits: video_limits, then: {breaks_streams: true}}]
  video.smart:  [{doc: SmartEncode, keys: {main: "SmartEncode[{index}].Enable"}, then: {may_restart: true}, clashes: "a key frame distance of its own, a region of interest, a quarter turn"}]
  video.hz:     [{doc: VideoStandard, keys: {hz: {at: VideoStandard, as: {"50": PAL, "60": NTSC}}}, then: {may_restart: true}}]
  picture.hz:   [{doc: VideoInExposure, keys: {hz: {at: "VideoInExposure[{index}][{set}].AntiFlicker", as: {"0": 0, "50": 1, "60": 2}}}}]
  picture.look: [{doc: VideoColor, base: "VideoColor[{index}][{set}]", keys: {brightness: Brightness, contrast: Contrast, saturation: Saturation, hue: Hue, gamma: Gamma}}]
  picture.sharp: [{doc: VideoInSharpness, keys: {sharpness: "VideoInSharpness[{index}][{set}].Sharpness"}}]
  picture.white: [{doc: VideoInWhiteBalance, base: "VideoInWhiteBalance[{index}][{set}]", keys: {mode: {at: Mode, as: {auto: Auto, indoor: Indoor, outdoor: Outdoor, natural: Natural, street: StreetLamp, manual: Manual}}, red: GainRed, blue: GainBlue}}]
  picture.backlight: [{doc: VideoInBacklight, base: "VideoInBacklight[{index}][{set}]", keys: {mode: {at: Mode, as: {none: "Off", blc: Backlight, wdr: WideDynamic, hlc: GlareInhibition, auto: SSA}}, level: WideDynamicRange}}]
  picture.daynight:  [{doc: VideoInDayNight, base: "VideoInDayNight[{index}][{set}]", keys: {mode: {at: Mode, as: {colour: Color, auto: Brightness, bw: BlackWhite}}, delay_s: Delay}}]
  picture.lamps:     [{doc: Lighting, keys: {mode: {at: "Lighting[{index}][{set}].Mode", as: {auto: Auto, none: "Off", manual: Manual}}}}]
  picture.turn:                    # one value of ours, three fields of theirs; another combination is shown as it is, never guessed
    - doc: VideoImageControl
      base: "VideoImageControl[{index}]"
      keys: {turn: {at: [Mirror, Flip, Rotate90], as: {none: [false, false, 0], mirror: [true, false, 0], flip: [false, true, 0],
                                                       half: [true, true, 0], right: [false, false, 1], left: [false, false, 2]}}}
      then: {may_restart: true}
  picture.set:                     # which of the three sets is live
    - {doc: VideoInMode, base: "VideoInMode[{index}]", keys: {mode: {at: Mode, as: {fixed: 0, by_clock: 1, by_light: 2}}, set: {at: "Config[0]", as: {day: 0, night: 1, normal: 2}}}, from: seen}
  picture.hours:                   # the document shows the form with a 0 in front and does not say which set the hours belong to: look at the first camera
    - {doc: VideoInMode, keys: {week: {at: "VideoInMode[{index}].TimeSection", form: week_lines, line: "{kinds} {from}-{to}", days: {sun: 0, mon: 1, tue: 2, wed: 3, thu: 4, fri: 5, sat: 6}, kinds: {always: 0}, max: 6}}}
  motion:       [{doc: MotionDetect, base: "MotionDetect[{index}]", keys: {enabled: Enable, sensitivity: "MotionDetectWindow[0].Sensitive", area: {at: "MotionDetectWindow[0].Region", form: rows_18x22}}}]
  motion.week:
    - {doc: MotionDetect, keys: {week: {at: "MotionDetect[{index}].EventHandler.TimeSection", form: week_lines, line: "{kinds} {from}-{to}", days: {sun: 0, mon: 1, tue: 2, wed: 3, thu: 4, fri: 5, sat: 6}, kinds: {always: 1}, max: 6}}}
  motion.smart: [{doc: SmartMotionDetect, base: "SmartMotionDetect[{index}]", keys: {enabled: Enable, people: ObjectTypes.Human, vehicles: ObjectTypes.Vehicle}}]
  covered:      [{doc: BlindDetect, keys: {enabled: "BlindDetect[{index}].Enable"}}]
  record.fill_in: [{doc: RecordStoragePoint, base: "RecordStoragePoint[{index}].TimingRecord", keys: {enabled: LocalForEmergency, send_later: AutoSync}}]

operations:
  preset_save:   {ways: [{request: preset_save}], way_back: old_position}
  preset_remove: {ways: [{request: preset_del}], way_back: old_position}

streams:                           # main, light, still and playback stand in `_dahua`
  third: [{rtsp: "/cam/realmonitor?channel={channel}&subtype=2"}]

use:
  move:                            # which field of the answer says "it turns" is not recorded: a refusal or an empty answer means no
    - {request: ptz, code: Continuously, args: [pan, tilt, zoom, seconds], range: [-8, 8], stops_itself: true, can: {request: can_move}}
  stop:   [{request: ptz_stop, code: Continuously, only: true}]
  goto:   [{request: ptz, code: GotoPreset, args: [0, preset, 0, 0]}]
  iris:   [{request: ptz, codes: {open: IrisLarge, close: IrisSmall}, args: [0, 0, 0, 0], stop: {request: ptz_stop}}]
  patrol: [{request: ptz, codes: {start: StartTour, stop: StopTour}, args: [patrol, 0, 0, 0]}]
  presets: [{request: presets, rows: "presets[*]", map: {number: Index, name: Name}}]
  centre: [{request: ptz_centre, grid: 8192}]
  focus:  [{request: focus, always_send_both: true}]          # -1 resets the motor: the value just read is sent
  focus_auto: [{request: focus_auto}]
  lamp:   [{request: lamp, start: {io: 1}, stop: {io: 2}, state: {request: lamp_state, at: status.whitelight}}]
  siren:  [{request: siren, start: {io: 1}, stop: {io: 2}, state: {request: lamp_state, at: status.speaker}, ask_each_time: true}]
  wiper:  [{request: wiper}]
  talk:   [{rtsp_back: true, codec: pcma, rate: 8000, from: seen}]
```

`dahua_recorder.yaml`

```yaml
id: dahua_recorder
name: Dahua recorder
kind: recorder
extends: _dahua
maturity: community

detect: {identity: {builder: dahua, kind: [recorder]}}

values:
  host: {is: '^[A-Za-z0-9.:-]{1,253}$', like: 192.0.2.31}
  port: {is: '^\d{1,5}$', like: "37777", number: true}

api:
  requests:
    channel_list:  {get: "/cgi-bin/configManager.cgi?action=getConfig&name=RemoteDevice", class: read, from: seen, may_hold_secrets: true}
    channel_names: {get: "/cgi-bin/configManager.cgi?action=getConfig&name=ChannelTitle", class: read, from: doc}
    channel_state: {post: "/cgi-bin/api/LogicDeviceManager/getCameraState", json: {uniqueChannels: [-1]}, class: read, from: doc}
    # adding answers OK with a number for each camera inside: 0 is success, 1 "this channel cannot", and both come with status 200
    channel_add:   {post: "/cgi-bin/LogicDeviceManager.cgi?action=addCameraByGroup", json: {group: [{DeviceInfo: {UserName: "{user}", Password: "{secret:camera}", ProtocolType: Private, Port: "{port:maker}", Address: "{host}"}, cameras: [{uniqueChannel: "{channel}"}]}]}, class: change, done: {"group[0].cameras[0].failedCode": 0}, hide: [secret:camera], from: doc}
    channel_add_onvif: {post: "/cgi-bin/LogicDeviceManager.cgi?action=addCameraByGroup", json: {group: [{DeviceInfo: {UserName: "{user}", Password: "{secret:camera}", ProtocolType: Onvif, HttpPort: "{port:http}", RtspPort: "{port:rtsp}", Address: "{host}"}, cameras: [{uniqueChannel: "{channel}"}]}]}, class: change, done: {"group[0].cameras[0].failedCode": 0}, hide: [secret:camera], from: doc}
    channel_del:   {post: "/cgi-bin/api/LogicDeviceManager/deleteCameraByGroup", json: {group: [{uniqueChannels: ["{channel}"]}]}, class: dangerous, done: {"info[0].failedCode": 0}, from: doc}
    # `getCameraAll` is left out on purpose: it answers every camera's password in clear, and the first two say what is needed

channels:                          # what the recorder says of each of its cameras: one question for all of them
  steps:
    - {request: channel_list, rows: ["RemoteDevice.uuid:System_CONFIG_NETCAMERA_INFO_[*]", "RemoteDevice.System_CONFIG_NETCAMERA_INFO_[*]", "RemoteDevice[*]"], map: {index: "{*}", address: Address, serial: SerialNo, model: DeviceType, mac: {at: Mac, form: mac, nothing_when: ["", "ff:ff:ff:ff:ff:ff"]}, enabled: Enable, by: ProtocolType}}
    - {request: channel_names, rows: "ChannelTitle[*]", map: {index: "{*}", name: Name}, merge_on: index}
    - {request: channel_state, rows: "states[*]", map: {index: channel, state: connectionState, why: errorMessage}, merge_on: index, optional: true}
  states:
    here:      [Connected]
    gone:      [Unconnect, UnInited]
    trying:    [Connecting]
    nothing:   [Empty, Disable]
    asleep:    [Hibernation]
  reasons:                         # the maker's word -> ours; a new word is shown as it came
    wrong_login:  [UserOrPwdNotValid]
    refused_unknown: [LoginFailure]                          # refused, and it does not say why
    unreachable:  [LoginConnectFailed, LoginConnectTimeout]
    new_camera:   [ErrorHasNotInit]
  own_network: {addresses: 10.1.1.0/24, says_port: false}    # cameras on its own PoE ports; which port is in no document

settings:
  record.keep: [{doc: StorageGroup, base: "StorageGroup[0]", keys: {overwrite: OverWrite, days: FileHoldTime}}]

operations:
  channel_add:    {ways: [{request: channel_add, when: {joins: [dahua]}}, {request: channel_add_onvif}], way_back: channel_remove}
  channel_remove: {ways: [{request: channel_del}], way_back: channel_add, evidence: "Whether this channel's recordings stay is not known."}
  channel_password:
    ways: []                       # no published request: a step for a person, with the page to open; or the channel is taken out and added again
    way_back: none
    by_hand: "Open the recorder's page, Camera list, edit channel {channel}, type the new password."

limits: {streams: 16, films: 1, assumed: true}         # not published; a refusal teaches the real number for this device
```

`uniview_camera.yaml`

```yaml
id: uniview_camera
name: Uniview camera
vendor: Uniview
kind: camera
extends: _onvif_device
description: >-
  Uniview (UNV) cameras. Found by the open standard's search, read and set over the maker's published HTTP interface
  (LAPI), over ONVIF where that document is silent. Not checked against a real device yet.
maturity: community

detect: {identity: {builder: uniview, kind: [camera, encoder]}}

new:
  address: 192.168.1.13
  dhcp: true                       # with a DHCP server in the network it has another address at once
  first_login: printed             # the maker prints it in the manual. Never tried by itself: a person marks the device
                                   # as new and types it; one try, on that device only, audited
  password: {min: 9, max: 32, kinds: 3, of: [letters, digits, signs]}

forgot:
  - "Open the maker's reset form (address in the manual). It asks for serial number, model, the seller, and the date the camera itself shows."
  - "The date is read here without a login: {clock}."
  - "Or use the recovery address given at the first login. A locked account is free again after a restart."

page: {path: "/", needs: "The manuals ask for Internet Explorer 10 or later with a plug-in. What newer pages need is not known."}

says:                              # the maker's words for ours, from its manuals: for the search box, the filter and the hints
  video.light: [Sub Stream]
  video.smart: [U-Code]
  video.main.key_every: [I Frame Interval]
  text.own: [OSD]
  picture.masks: [Privacy Mask]
  picture.lamps: [Smart Illumination]
  picture.daynight: [Day/Night Mode]
  picture.turn: [Image Rotation]
  picture.backlight: [WDR]
  covered: [Tampering Alarm]
  network.allow: [IP Address Filtering]
  network.cloud: [EZCloud, P2P]

values:
  doc:     {is: '^/[A-Za-z0-9/_.-]{1,120}$', like: /System/Time}
  code:    {is: '^\d{3,4}$', like: "1026", number: true}
  num:     {is: '^\d{1,4}$', like: "5", number: true}
  task:    {is: '^[A-Za-z0-9@_-]{1,80}$', like: 2b188bd214ae1e2b@1504663113}
  user:    {is: '^[A-Za-z0-9_@.-]{1,31}$', like: nocturne}
  level:   {is: '^[124]$', like: "2", number: true}                # 0 would be an administrator: never made from here

policy:
  read_only: ['^GET /LAPI/V1\.[01](/[A-Za-z0-9_-]+)+(\?[A-Za-z0-9=&-]+)?$']        # here every GET is a read
  use:
    - '^GET /LAPI/V1\.0/Channels/\d{1,4}/Media/Video/Streams/0/Snapshot$'
    - '^PUT /LAPI/V1\.0/Channels/\d{1,4}/PTZ/Presets/\d{1,4}/Goto$'
    - '^PUT /LAPI/V1\.0/Channels/\d{1,4}/PTZ/Patrols/\d{1,4}/(Start|Stop)$'
    - line: '^PUT /LAPI/V1\.0/Channels/\d{1,4}/PTZ/PTZCtrl$'      # one address for everything a dome can do: the code decides
      field: PTZCmd
      is: [1026, 1028, 1282, 1284, 1794, 1796, 2050, 2052, 2305,   # turn, and stop
           770, 769, 772, 771, 514, 513, 516, 515, 260, 259, 258, 257,   # nearer, wider, focus, iris: each with its own stop
           2817, 2818, 2561, 2562, 3073, 3074]                     # lamp, wiper, heater: on, off

api:
  schemes: [https, http]
  ports: {http: 80, https: 443, rtsp: 554}
  login:
    ways: [digest]
    onvif_accounts: same           # one list for the page and for ONVIF
    refused: [401]
    refused_in_answer: {Response.StatusCode: [11, 12]}
    not_allowed_in_answer: {Response.ResponseCode: [3]}            # "not signed in", said to an account without the right too
    lock: {tries: 5, minutes: 5, locks: [account], assumed: true}  # an older manual says 6 and 10; a restart frees it
  pace: {at_once: 1, gap_ms: 100, answer_s: 10, answer_kib: 2048}
  channel: {asks_from: 0, tells_from: 0}
  dialect:
    answers: json
    inside: Response.Data
    done: {Response.ResponseCode: 0, Response.StatusCode: 0}       # both, or it did not happen
    absent: {status: [404, 599], codes: {Response.ResponseCode: [4], Response.StatusCode: [8]}, broken: true}
    empty_body_needs_length: true
    # every {secret:…} in a body goes out encrypted with the device's own key, read just before; the key changes at a restart
    encrypt: {key: public_key, scheme: rsa_pkcs1, encoding: base64, send_key_as: RSAPublicKey}
  secrets: ['(?i)(password|passwd|pin|secret|token)$']
  store: {read: get_thing, write: put_thing, whole: true}          # read, change, send the whole thing, read back
  requests:
    get_thing:   {get: "/LAPI/V1.0{doc}", class: read, may_hold_secrets: true, from: doc}
    put_thing:   {put: "/LAPI/V1.0{doc}", json: "{thing}", class: change, may_hold_secrets: true, from: doc}
    who:         {get: "/LAPI/V1.0/System/DeviceInfo",      class: read, from: doc}
    who_more:    {get: "/LAPI/V1.0/System/DeviceBasicInfo", class: read, from: seen}       # published for door terminals only
    public_key:  {get: "/LAPI/V1.0/System/Security/RSA",    class: read, login: none, from: seen}
    accounts:    {get: "/LAPI/V1.1/System/Security/User",   class: read, from: seen}
    limits:      {get: "/LAPI/V1.0/Channels/{channel}/Media/Video/Capabilities", class: read, from: doc}
    live_url:    {get: "/LAPI/V1.0/Channels/{channel}/Media/Video/Streams/{num:stream}/LiveStreamURL?TransType=0&TransProtocol=0", class: read, from: doc}
    presets:     {get: "/LAPI/V1.0/Channels/{channel}/PTZ/Presets",       class: read, from: doc}
    can_move:    {get: "/LAPI/V1.0/Channels/{channel}/PTZ/Capabilities",  class: read, from: doc}
    still:       {get: "/LAPI/V1.0/Channels/{channel}/Media/Video/Streams/0/Snapshot", class: use, answer: jpeg, from: doc}
    ptz:         {put: "/LAPI/V1.0/Channels/{channel}/PTZ/PTZCtrl", json: {PTZCmd: "{code}", Para1: "{num:pan}", Para2: "{num:tilt}", Para3: 0}, class: use, from: doc}
    goto:        {put: "/LAPI/V1.0/Channels/{channel}/PTZ/Presets/{num:preset}/Goto", class: use, from: doc}
    patrol_start: {put: "/LAPI/V1.0/Channels/{channel}/PTZ/Patrols/{num:patrol}/Start", class: use, from: doc}
    patrol_stop: {put: "/LAPI/V1.0/Channels/{channel}/PTZ/Patrols/{num:patrol}/Stop", class: use, from: doc}
    reboot:      {put: "/LAPI/V1.0/System/Reboot",        class: disruptive, from: doc}
    upgrade_open: {put: "/LAPI/V1.0/System/Upgrade", json: {UpgradeType: 3}, class: dangerous, from: doc}
    upgrade:     {post: "/LAPI/V1.0/System/UploadFirmware?UpgradeTaskID={task}", file: UpgradeFile, class: dangerous, from: doc}
    upgrade_state: {get: "/LAPI/V1.0/System/UpgradeStatus", class: read, from: doc}
    password:    {put: "/LAPI/V1.1/System/Security/User", json: {UserName: "{user}", OldPIN: "{secret:old}", NewPIN: "{secret:new}"}, class: change, hide: [secret:old, secret:new], from: seen}
    account_add: {post: "/LAPI/V1.1/System/Security/User", json: {UserName: "{user}", Level: "{level}", PIN: "{secret:new}"}, class: change, hide: [secret:new], from: seen}
    account_del: {delete: "/LAPI/V1.1/System/Security/User", json: {Num: 1, UserNameList: ["{user}"]}, class: change, from: seen}

reads:
  facts:
    - {request: who,      map: {hostname: DeviceName, type_number: DeviceType, model: DeviceModel, serial: SerialNumber, os_version: FirmwareVersion, hardware: HardwareID}}
    - {request: who_more, map: {maker: Manufacturer, mac: {at: MAC, form: mac}}, optional: true}
  clock:        [{onvif: GetSystemDateAndTime, login: none}, {request: get_thing, with: {doc: /System/Time}, map: {now: {at: DeviceTime, form: epoch}}}]
  video_limits: [{request: limits, rows: "StreamCapabilityList[*]", map: {stream: {at: ID, as: {main: 0, light: 1, third: 2}}, fps_max: MaxFrameRate,
                    sizes: {at: ["ResolutionCapabilityList[*].Width", "ResolutionCapabilityList[*].Height"], form: sizes}, kbps: {at: ["ResolutionCapabilityList[*].MinBitRate", "ResolutionCapabilityList[*].MaxBitRate"], form: range}}}]
  accounts:     [{request: accounts, rows: "UserInfoList[*]", map: {name: UserName, group: Level}, optional: true}, {onvif: GetUsers, optional: true}]

settings:                          # where a way is missing here, the standard's way of `_onvif_device` stands behind it
  network.ipv4:
    - steps:                       # the name servers first: after the second step we are cut off
        - {doc: /Network/DNS, keys: {dns1: "DNSList[0].IPAddress", dns2: "DNSList[1].IPAddress"}}
        - doc: /Network/Interfaces
          base: "NetworkInterfaceList[0].IPv4"
          keys: {dhcp: {at: IPGetType, as: {"false": 0, "true": 2}}, address: "AddressList[0].Address",
                 prefix: {at: "AddressList[0].Netmask", form: mask}, gateway: "AddressList[0].Gateway"}
          then: {cuts_off: true, answer_may_be_lost: true}
  time.source:
    - steps:                       # two things, in this order
        - {doc: /System/Time/SyncMode, keys: {kind: {at: Mode, as: {manual: 0, ntp: 3}}}}
        - {doc: /System/Time/NTP, base: "NTPServerInfos[0]", with: {Enabled: 1, AddressType: 0}, keys: {server: {at: IPAddress, only: address}, every_min: {at: SynchronizeInterval, scale: 60, min: 1, max: 60}}}
        # the document: a camera takes an address, not a name, and no port of its own; a recorder takes both
  time.zone:    [{doc: /System/Time, keys: {offset_min: {at: TimeZone, form: gmt_text}}}]          # GMT+08:00
  time.summer:
    - doc: /System/Time/DST
      keys: {enabled: {at: Enabled, form: bit}, shift_min: DSTBias,
             from_month: BeginTime.Month, from_week: {at: BeginTime.WeekNum, as: {first: 1, second: 2, third: 3, fourth: 4, last: 5}},
             from_day: {at: BeginTime.WeekDay, as: {mon: 1, tue: 2, wed: 3, thu: 4, fri: 5, sat: 6, sun: 7}}, from_hour: BeginTime.Hour,
             to_month: EndTime.Month, to_week: {at: EndTime.WeekNum, as: {first: 1, second: 2, third: 3, fourth: 4, last: 5}},
             to_day: {at: EndTime.WeekDay, as: {mon: 1, tue: 2, wed: 3, thu: 4, fri: 5, sat: 6, sun: 7}}, to_hour: EndTime.Hour}
  time.now:     [{doc: /System/Time, keys: {now: {at: DeviceTime, form: epoch}}, check: {within_s: 3}}]
  name.channel:                    # the text of kind 12 on the picture is the channel's name
    - {doc: "/Channels/{channel}/Media/OSDs/Contents", pick: {list: ContentList, inside: ContentInfo, where: {ContentType: 12}}, keys: {text: Value}}
  text.name:    [{doc: "/Channels/{channel}/Media/OSDs/Contents", pick: {list: ContentList, where_any: {ContentInfo.ContentType: 12}}, keys: {enabled: {at: Enabled, form: bit}, left: {at: Area.TopLeft.X, grid: 9999}, top: {at: Area.TopLeft.Y, grid: 9999}}}]
  text.clock:   [{doc: "/Channels/{channel}/Media/OSDs/Contents", pick: {list: ContentList, where_any: {ContentInfo.ContentType: 2}}, keys: {enabled: {at: Enabled, form: bit}, left: {at: Area.TopLeft.X, grid: 9999}, top: {at: Area.TopLeft.Y, grid: 9999}}}]
  text.own:     [{doc: "/Channels/{channel}/Media/OSDs/Contents", pick: {list: ContentList, where_any: {ContentInfo.ContentType: 1}, nth: "{slot}"}, keys: {enabled: {at: Enabled, form: bit}, text: "ContentInfo[0].Value", left: {at: Area.TopLeft.X, grid: 9999}, top: {at: Area.TopLeft.Y, grid: 9999}}}]
  video.main:
    - doc: "/Channels/{channel}/Media/Video/Streams/DetailInfos"
      base: "VideoStreamInfos[0]"
      keys: &stream
        enabled: {at: Enabled, form: bit}
        codec: {at: VideoEncodeInfo.EncodeFormat, as: {mjpeg: 0, h264: 1, h265: 2}}
        width: VideoEncodeInfo.Resolution.Width
        height: VideoEncodeInfo.Resolution.Height
        fps: VideoEncodeInfo.FrameRate
        kbps: VideoEncodeInfo.BitRate
        rate: {at: VideoEncodeInfo.BitRateType, as: {cbr: 0, vbr: 1}}
        quality: {at: VideoEncodeInfo.ImageQuality, scale: [1, 9]}
        key_every: VideoEncodeInfo.IFrameInterval
      limits: video_limits
      then: {breaks_streams: true}
  video.light:  [{doc: "/Channels/{channel}/Media/Video/Streams/DetailInfos", base: "VideoStreamInfos[1]", keys: *stream, limits: video_limits, then: {breaks_streams: true}}]
  video.third:  [{doc: "/Channels/{channel}/Media/Video/Streams/DetailInfos", base: "VideoStreamInfos[2]", keys: *stream, limits: video_limits, then: {breaks_streams: true}}]
  video.smart:  [{doc: "/Channels/{channel}/Media/Video/Streams/DetailInfos", keys: {main: {at: "VideoStreamInfos[0].VideoEncodeInfo.SmartEncodeMode", as: {"false": 0, "true": 1}}}, then: {breaks_streams: true}}]
  still.allowed: [{doc: "/Channels/{channel}/Media/Snapshot/Info", keys: {enabled: {at: Enabled, form: bit}}}]      # off: the single picture fails
  picture.look: [{doc: "/Channels/{channel}/Image/Enhance", keys: {brightness: {at: Brightness, scale: [0, 255]}, contrast: {at: Contrast, scale: [0, 255]}, saturation: {at: Saturation, scale: [0, 255]}}}]
  picture.sharp: [{doc: "/Channels/{channel}/Image/Enhance", with: {NeedSetEnhanceInfo: 1}, keys: {sharpness: {at: Sharpness, scale: [0, 255]}}}]
  picture.turn: [{doc: "/Channels/{channel}/Image/Enhance", with: {NeedSetEnhanceInfo: 1}, keys: {turn: {at: ImageRotation, as: {none: 0, flip: 1, mirror: 2, half: 3, right: 4, left: 5}}}}]
  picture.backlight:               # two spellings of one address: the one that answers is remembered for this model and firmware
    - {doc: "/Channels/{channel}/Image/Advanced/Exposure", keys: {mode: {at: WideDynamic.Mode, as: {none: 0, wdr: 1, auto: 2}}, level: {at: WideDynamic.Level, scale: [1, 9]}}}
    - {doc: "/Channels/{channel}/Image/Exposure", keys: {mode: {at: WideDynamic.Mode, as: {none: 0, wdr: 1, auto: 2}}, level: {at: WideDynamic.Level, scale: [1, 9]}}, from: seen}
  picture.daynight:
    - {doc: "/Channels/{channel}/Image/Advanced/Exposure", keys: {mode: {at: DayNight.Mode, as: {auto: 0, colour: 1, bw: 2, by_input: 3}}, delay_s: DayNight.Time}}
    - {doc: "/Channels/{channel}/Image/Exposure", keys: {mode: {at: DayNight.Mode, as: {auto: 0, colour: 1, bw: 2, by_input: 3}}, delay_s: DayNight.Time}, from: seen}
  picture.lamps:
    - {doc: "/Channels/{channel}/Image/LampCtrl", keys: {enabled: {at: Enabled, form: bit}, kind: {at: Type, as: {white: 1, infrared: 2, laser: 3}}, mode: {at: Mode, as: {auto: 0, soft: 1, manual: 3, always: 7}}, level: NearLevel}}
  motion:
    - steps:
        - {doc: "/Channels/{channel}/Alarm/MotionDetection/AreaType", keys: {}, with: {Type: 1}}
        - {doc: "/Channels/{channel}/Alarm/MotionDetection/Areas/Grid", keys: {enabled: {at: Enabled, form: bit}, sensitivity: Sensitivity, area: {at: Grid, form: packbits_22x18}}}
  motion.week:                     # four pieces a day on a camera, eight on a recorder
    - {doc: "/Channels/{channel}/Alarm/MotionDetection/WeekPlan", keys: {enabled: {at: Enabled, form: bit}, week: {at: Days, form: week_objects, day: ID, days: {mon: 1, tue: 2, wed: 3, thu: 4, fri: 5, sat: 6, sun: 7}, slots: TimeSectionInfos, count: Num, from: Begin, to: End, kinds: {at: ArmingType, always: 0}, max: 4}}}
  covered:      [{doc: "/Channels/{channel}/Alarm/TamperDetection/Rule", keys: {enabled: {at: Enabled, form: bit}, sensitivity: Sensitivity}}]

operations:
  restart:  {ways: [{request: reboot}], back_within_s: 180, assumed: true, way_back: none_needed}
  password: {ways: [{request: password}], way_back: old_password, then_try: [web, rtsp, onvif]}
  account_add:    {ways: [{request: account_add}], way_back: account_remove}
  account_remove: {ways: [{request: account_del}], way_back: none}
  firmware:
    ways: [{open: upgrade_open, task: UpgradeTaskID, request: upgrade}]
    watch: {request: upgrade_state, state: Status, percent: Percent, good: [8], has_it: [6, 7], ask_again: [9, 12], bad: [5, 10, 11],
            says: {5: "it reports an error", 6: "it has this one already", 7: "it has a newer one", 10: "wrong version for this model", 11: "it is busy with another"}}
    takes_min: 10
    way_back: none

streams:                           # the device is asked for the address; the printed form is the second way
  main:  [{ask: live_url, with: {stream: 0}, at: URL}, {rtsp: "/media/video1"}]
  light: [{ask: live_url, with: {stream: 1}, at: URL}, {rtsp: "/media/video2"}]
  third: [{ask: live_url, with: {stream: 2}, at: URL}, {rtsp: "/media/video3"}]
  still: [{request: still, needs: still.allowed}]

use:
  presets: [{request: presets, rows: "PresetInfos[*]", map: {number: ID, name: Name}}]
  move:                            # goes on until told to stop: the engine sends stop on release, on lost focus and after 2 s
    - {request: ptz, codes: {up: 1026, down: 1028, right: 1282, left: 1284, up_left: 1794, down_left: 1796, up_right: 2050, down_right: 2052, nearer: 770, wider: 772}, range: [1, 9], stops_itself: false, can: {request: can_move, at: IsSupportPTZ}}
  stop:    [{request: ptz, with: {pan: 0, tilt: 0}, codes: {move: 2305, nearer: 769, wider: 771}}]
  goto:    [{request: goto}]
  focus:   [{request: ptz, with: {pan: 0, tilt: 0}, codes: {near: 514, near_stop: 513, far: 516, far_stop: 515}}]
  iris:    [{request: ptz, with: {pan: 0, tilt: 0}, codes: {open: 260, open_stop: 259, close: 258, close_stop: 257}}]
  patrol:  [{request: patrol_start, stop: {request: patrol_stop}}]
  lamp:    [{request: ptz, with: {pan: 0, tilt: 0}, codes: {start: 2817, stop: 2818}}]
  wiper:   [{request: ptz, with: {pan: 0, tilt: 0}, codes: {start: 2561, stop: 2562}}]
  heater:  [{request: ptz, with: {pan: 0, tilt: 0}, codes: {start: 3073, stop: 3074}}]

# events: the standard's pull point, inherited. The maker's own way posts to an address of ours and needs an open port on
# this computer; it is left out, because asking gives the same events and opens nothing.

limits: {streams: 6, films: 1, users: 32, assumed: true}
```

`uniview_recorder.yaml`

```yaml
id: uniview_recorder
name: Uniview recorder
kind: recorder
extends: uniview_camera
maturity: community

detect: {identity: {builder: uniview, kind: [recorder]}}

new: {address: 192.168.1.30}

values:
  epoch: {is: '^\d{9,10}$', like: "1477104949"}

policy:
  read_only: ['^POST /LAPI/V1\.0/System/Logs$']                   # a question whose conditions stand in its body

api:
  channel: {asks_from: 1, tells_from: 1}
  requests:
    channel_list:  {get: "/LAPI/V1.0/Channels/System/ChannelDetailInfos", class: read, from: doc}
    channel_boxes: {get: "/LAPI/V1.0/Channels/System/DeviceInfos",        class: read, from: doc}
    disks:         {get: "/LAPI/V1.0/Storage/Containers/DetailInfos",     class: read, from: doc}
    find:          {get: "/LAPI/V1.0/Channels/{channel}/Media/Video/Streams/0/Records?Begin={epoch:from}&End={epoch:to}&Limit=100&Offset={num:offset}", class: read, from: doc}
    days:          {get: "/LAPI/V1.0/Channels/{channel}/Media/Video/Streams/Records/DailyDistribution?Year={num:year}&Month={num:month}", class: read, from: doc}
    days_stream:   {get: "/LAPI/V1.0/Channels/{channel}/Media/Video/Streams/0/Records/DailyDistribution?Year={num:year}&Month={num:month}", class: read, from: seen}
    logs:          {post: "/LAPI/V1.0/System/Logs", json: {Num: 0, Limit: 200, Offset: "{num:offset}"}, class: read, from: doc}
    camera_upgrade: {put: "/LAPI/V1.0/Channels/System/Upgrade", json: {Channels: ["{channel}"], UpgradeType: 3}, class: dangerous, from: doc}
    camera_file:   {post: "/LAPI/V1.0/Channels/System/UploadFirmware?UpgradeTaskID={task}", file: UpgradeFile, class: dangerous, from: doc}
    camera_states: {get: "/LAPI/V1.0/Channels/System/UpgradeStatuses", class: read, from: doc}

channels:
  steps:
    - {request: channel_list, rows: "DetailInfos[*]", map: {index: ID, name: Name, state: Status, why: OffReason, address: AddressInfo.Address, mac: {at: AddressInfo.MAC, form: mac, from: seen}, maker: Manufacturer, model: DeviceModel, by: AccessProtocol, own_port: {at: IsPoEPort, form: bit}, power: PoEStatus}}
    - {request: channel_boxes, rows: "DeviceInfos[*]", map: {index: ID, serial: SerialNumber, firmware: FirmwareVersion}, merge_on: index, optional: true}
  states:  {here: [1], gone: [0], nothing: [2]}
  reasons: {trying: [0], fine: [1], wrong_login: [2], unreachable: [3, 7], no_stream: [4, 5, 6], no_power: [10], too_much: [11], weak_password: [12]}
  power:   {good: [1], too_little: [2], overloaded: [4], needs_none: [8]}
  own_network: {addresses: 172.16.0.0/16, says_port: false}

reads:
  storage: [{request: disks, rows: "LocalHDDList[*]", map: {name: ID, state: {at: Status, as: {good: 3, unformatted: 1, asleep: 4, bad: 5}}, total_mb: TotalCapacity, free_mb: RemainCapacity, maker: Manufacturer}, optional: true}]
  log:     [{request: logs, rows: "Logs[*]", map: {at: {at: Time, form: epoch}, what: SubType, who: LoginName, text: DetailInfo}, clock: utc, optional: true}]

settings:
  network.behind:                  # the address of a camera on the recorder's own PoE network
    - {doc: "/Channels/{channel}/Network/Interfaces", base: "NetworkInterfaceList[0].IPv4", keys: {dhcp: {at: IPGetType, as: {"false": 0, "true": 2}}, address: "AddressList[0].Address", prefix: {at: "AddressList[0].Netmask", form: mask}, gateway: "AddressList[0].Gateway"}, then: {breaks_streams: true}}
  time.source:                     # a recorder takes a name as well as an address, and a port
    - steps:
        - {doc: /System/Time/SyncMode, keys: {kind: {at: Mode, as: {manual: 0, ntp: 3}}}}
        - {doc: /System/Time/NTP, base: "NTPServerInfos[0]", with: {Enabled: 1}, keys: {server: {at: {address: IPAddress, name: DomainName}, which: {at: AddressType, as: {address: 0, name: 2}}}, port: Port, every_min: {at: SynchronizeInterval, scale: 60, min: 5, max: 10080}}}
      only: true                   # the camera's way does not stand behind it: it takes no name
  record.week:
    - doc: "/Channels/{channel}/Storage/Schedule/Record"
      keys:
        enabled: {at: Enabled, form: bit}
        before_s: RecordRule.PreRecordTime
        after_s: RecordRule.PostRecordTime
        week: {at: WeekPlan.Days, form: week_objects, day: ID, days: {mon: 1, tue: 2, wed: 3, thu: 4, fri: 5, sat: 6, sun: 7}, slots: TimeSectionInfos, count: Num, from: Begin, to: End, kinds: {at: ArmingType, always: 0, motion: 1, alarm: 2, motion_and_alarm: 3, motion_or_alarm: 4}}

operations:
  camera_firmware: {ways: [{open: camera_upgrade, task: UpgradeTaskID, request: camera_file}], watch: {request: camera_states, pick: {list: UpgradeStatuses, where: {ID: "{channel}"}}, state: Status, percent: Percent, good: [8], has_it: [6, 7], bad: [5, 10, 11, 12]}, takes_min: 10, way_back: none}     # for a camera only the recorder can reach
  channel_password:
    ways: []                       # the document has no request that adds, removes or edits a channel
    way_back: none
    by_hand: "Open the recorder's page, Camera, edit channel {channel}, type the new password."

streams:
  main:     [{ask: live_url, with: {stream: 0}, at: URL}, {rtsp: "/unicast/c{channel}/s0/live"}]
  light:    [{ask: live_url, with: {stream: 1}, at: URL}, {rtsp: "/unicast/c{channel}/s1/live"}]
  playback: [{rtsp: "/c{channel}/b{from}/e{to}/replay/", clock: utc, format: epoch, speed: reopen}]

recordings:
  # the two pages of the search are "for cameras only" in the document: a recorder may answer the first page for ever
  - {find: find, rows: "RecordInfos[*]", clock: utc, read_until: first_row_again, map: {from: Begin, to: End, kinds: RecordType},
     days: [{request: days, at: DailyStatuses, as: {none: 0, event: 1, some: 2}}, {request: days_stream, at: DailyStatus, as: {none: 0, event: 1, some: 2}}]}
  # no `fetch`: the document has no request for a file. One independent project describes a download of an older kind, with a
  # session and a port of its own; nothing is written here until a recorder has been recorded. Film comes at life speed.

limits: {streams: 16, films: 1, assumed: true}
```

`hikvision_camera.yaml`

```yaml
id: hikvision_camera
name: Hikvision camera
vendor: Hikvision
kind: camera
extends: _onvif_device
description: >-
  Hikvision cameras and the many labels on the same firmware. Read and set over the interface the maker describes for its
  partners (ISAPI). ONVIF is off from the factory since version 5.5 and has a list of accounts of its own, so here it only
  stands behind. Not checked against a real device yet.
maturity: community

detect: {identity: {builder: hikvision, kind: [camera, encoder, intercom]}}

new:
  first_login: none                # "activation": nothing works until somebody sets a password
  first_password:
    way: page
    watch: {finder: hikvision_search, field: maker.state, becomes: set_up}
    by_itself: "A recorder of this maker can activate the cameras on its own ports."
  password: {min: 8, max: 16, kinds: 2}

forgot:
  - "Export the request file from the camera with the maker's own search tool."
  - "Send it to the maker or the seller and load the answer into the camera. Old programs that promise a code are not used here."

page: {path: "/"}                 # what it needs in a browser is not known here

says:
  video.light: [Sub Stream]
  video.main.key_every: [I Frame Interval]
  covered: [Video Tampering]

values:
  user:   {is: '^[A-Za-z0-9_@.-]{1,31}$', like: nocturne}
  doc:    {is: '^/[A-Za-z0-9/_-]{1,120}$', like: /System/time}
  num:    {is: '^-?\d{1,4}$', like: "25"}
  code:   {is: '^0[1-3]$', like: "01"}
  uuid:   {is: '^[0-9A-Fa-f-]{36}$', like: 6f1c2d3e-0000-4000-8000-000000000001}
  utc:    {is: '^\d{4}-\d\d-\d\dT\d\d:\d\d:\d\dZ$', like: "2026-12-25T09:30:00Z"}

policy:
  read_only: ['^GET /ISAPI(/[A-Za-z0-9_-]+)+$', '^POST /ISAPI/ContentMgmt/search$']
  use:
    - '^GET /ISAPI/Streaming/channels/\d{3,5}/picture$'
    - '^PUT /ISAPI/Streaming/channels/\d{3,5}/requestKeyFrame$'
    - '^PUT /ISAPI/PTZCtrl/channels/\d{1,3}/continuous$'
    - '^PUT /ISAPI/PTZCtrl/channels/\d{1,3}/presets/\d{1,4}/goto$'

api:
  schemes: [https, http]
  ports: {http: 80, https: 443, rtsp: 554}
  login:
    ways: [digest]
    onvif_accounts: own
    refused: [401]
    tells_tries_left: {request: login_state, tries: retryLoginTime, unlock_s: unlockTime, locked: {at: lockStatus, as: {"true": locked, "false": unlock}}}
    lock: {tries: 5, minutes: 30, locks: [account], assumed: true}
  pace: {at_once: 1, gap_ms: 100, answer_s: 10, answer_kib: 2048}
  channel: {asks_from: 1, tells_from: 1}
  dialect:
    answers: xml                   # local names only: the name space differs between the guide and the devices
    done: {ResponseStatus.statusCode: [0, 1, 7]}
    restart_needed: {ResponseStatus.statusCode: 7}
    absent: {status: [404], codes: {ResponseStatus.subStatusCode: [notSupport, methodNotAllowed]}}
  secrets: ['(?i)(password|secret|token)$']
  store: {read: get_thing, write: put_thing, whole: true}          # what is not known goes back as it came
  read_only_docs: [/System/Network/Integrate]                      # the ONVIF switch: known by name only
  requests:
    get_thing:   {get: "/ISAPI{doc}", class: read, may_hold_secrets: true, from: doc}
    put_thing:   {put: "/ISAPI{doc}", xml: "{thing}", class: change, may_hold_secrets: true, from: doc}
    login_state: {get: "/ISAPI/Security/userCheck", class: read, login: none, from: doc}
    accounts:    {get: "/ISAPI/Security/users", class: read, from: doc}
    sessions:    {get: "/ISAPI/Security/onlineUser", class: read, from: doc}
    limits:      {get: "/ISAPI/Streaming/channels/{channel}01/capabilities", class: read, from: doc}
    disks:       {get: "/ISAPI/ContentMgmt/Storage/hdd", class: read, from: doc}
    listen:      {get: "/ISAPI/Event/notification/alertStream", class: read, from: doc}
    presets:     {get: "/ISAPI/PTZCtrl/channels/{channel}/presets", class: read, from: seen}
    find:        {post: "/ISAPI/ContentMgmt/search", xml: "<CMSearchDescription><searchID>{uuid}</searchID><trackIDList><trackID>{channel}01</trackID></trackIDList><timeSpanList><timeSpan><startTime>{utc:from}</startTime><endTime>{utc:to}</endTime></timeSpan></timeSpanList><maxResults>50</maxResults><searchResultPostion>{num:offset}</searchResultPostion></CMSearchDescription>", class: read, from: doc}
    still:       {get: "/ISAPI/Streaming/channels/{channel}01/picture", class: use, answer: jpeg, from: doc}
    key_picture: {put: "/ISAPI/Streaming/channels/{channel}{code}/requestKeyFrame", class: use, from: doc}
    ptz:         {put: "/ISAPI/PTZCtrl/channels/{channel}/continuous", xml: "<PTZData><pan>{num:pan}</pan><tilt>{num:tilt}</tilt><zoom>{num:zoom}</zoom></PTZData>", class: use, from: seen}
    goto:        {put: "/ISAPI/PTZCtrl/channels/{channel}/presets/{num:preset}/goto", class: use, from: seen}
    reboot:      {put: "/ISAPI/System/reboot", class: disruptive, from: doc}
    reset_soft:  {put: "/ISAPI/System/factoryReset?mode=basic", class: dangerous, from: doc}
    reset_hard:  {put: "/ISAPI/System/factoryReset?mode=full", class: dangerous, from: doc}      # the mode is always sent: without it the device takes `full`
    upgrade:     {put: "/ISAPI/System/updateFirmware", file: body, class: dangerous, from: doc}
    upgrade_state: {get: "/ISAPI/System/upgradeStatus", class: read, from: doc}

reads:
  facts:        [{request: get_thing, with: {doc: /System/deviceInfo}, map: {hostname: deviceName, model: model, serial: serialNumber, mac: {at: macAddress, form: mac}, os_version: firmwareVersion, built: firmwareReleasedDate, hardware: hardwareVersion}}]
  clock:        [{request: get_thing, with: {doc: /System/time}, map: {now: {at: localTime, form: iso}}}]
  video_limits: [{request: limits, set: {stream: main}, map: {codecs: {at: Video.videoCodecType.opt, form: list, as: {h264: H.264, h265: H.265, mjpeg: MJPEG}},
                    sizes: {at: [Video.videoResolutionWidth.opt, Video.videoResolutionHeight.opt], form: sizes}, fps_max: {at: Video.maxFrameRate.opt, form: range, scale: 100}}}]
  storage:      [{request: disks, rows: "hdd[*]", map: {name: hddName, state: {at: status, as: {good: ok, unformatted: unformatted, bad: error, asleep: idle}}, total_mb: capacity, free_mb: freeSpace}, optional: true}]
  accounts:     [{request: accounts, rows: "User[*]", map: {name: userName, group: userLevel}, optional: true}]
  sessions:     [{request: sessions, rows: "OnlineUser[*]", map: {name: name, from: clientAddress.ipAddress, since: {at: loginTime, form: iso}}, optional: true}]

settings:
  name.device:  [{doc: /System/deviceInfo, keys: {text: deviceName}}]
  network.ipv4:
    - doc: /System/Network/interfaces/1/ipAddress
      keys: {dhcp: {at: addressingType, as: {"true": dynamic, "false": static}}, address: ipAddress, prefix: {at: subnetMask, form: mask},
             gateway: DefaultGateway.ipAddress, dns1: PrimaryDNS.ipAddress, dns2: SecondaryDNS.ipAddress}
      then: {cuts_off: true, may_restart: true, answer_may_be_lost: true}
  network.ports:                   # steps on one thing are read and sent as one
    - steps:
        - {doc: /Security/adminAccesses, pick: {list: AdminAccessProtocol, where: {protocol: HTTP}},  keys: {http: portNo}}
        - {doc: /Security/adminAccesses, pick: {list: AdminAccessProtocol, where: {protocol: HTTPS}}, keys: {https: portNo}}
        - {doc: /Security/adminAccesses, pick: {list: AdminAccessProtocol, where: {protocol: RTSP}},  keys: {rtsp: portNo}, then: {cuts_off: true}}
  login.lock:   [{doc: /Security/illegalLoginLock, keys: {enabled: enabled}}]
  time.source:
    - steps:
        - {doc: /System/time/ntpServers/1, keys: {server: {at: {address: ipAddress, name: hostName}, which: {at: addressingFormatType, as: {address: ipaddress, name: hostname}}}, port: portNo, every_min: synchronizeInterval}}
        - {doc: /System/time, keys: {kind: {at: timeMode, as: {manual: manual, ntp: NTP}}}}
  time.zone:    [{doc: /System/time, keys: {all: {at: timeZone, form: posix_zone}}}]     # one text holds the zone and the summer rule:
  time.summer:  [{doc: /System/time, keys: {all: {at: timeZone, form: posix_summer}}}]   # each form changes its half and keeps the other
  time.now:     [{doc: /System/time, with: {timeMode: manual}, keys: {now: {at: localTime, form: iso}}, check: {within_s: 3}}]
  video.main:
    - doc: "/Streaming/channels/{channel}01"
      keys: &stream
        enabled: enabled
        codec: {at: Video.videoCodecType, as: {h264: H.264, h265: H.265, mjpeg: MJPEG}}
        width: Video.videoResolutionWidth
        height: Video.videoResolutionHeight
        fps: {at: Video.maxFrameRate, scale: 100}
        rate: {at: Video.videoQualityControlType, as: {cbr: CBR, vbr: VBR}}
        kbps: {at: {cbr: Video.constantBitRate, vbr: Video.vbrUpperCap}, by: rate}     # two fields of theirs; ours chooses
        key_every: Video.GovLength
      limits: video_limits
      then: {may_restart: true, breaks_streams: true}
  video.light:  [{doc: "/Streaming/channels/{channel}02", keys: *stream, limits: video_limits, then: {breaks_streams: true}}]
  video.third:  [{doc: "/Streaming/channels/{channel}03", keys: *stream, limits: video_limits, then: {breaks_streams: true}}]
  picture.daynight: [{doc: "/Image/channels/{channel}/IrcutFilter", keys: {mode: {at: IrcutFilterType, as: {auto: auto, colour: day, bw: night}}}, from: seen}]
  motion:       [{doc: "/System/Video/inputs/channels/{channel}/motionDetection", keys: {enabled: enabled, sensitivity: MotionDetectionLayout.sensitivityLevel, area: {at: MotionDetectionLayout.layout.gridMap, form: hex_18x22}}, from: seen}]
  covered:      [{doc: "/System/Video/inputs/channels/{channel}/tamperDetection", keys: {enabled: enabled}, from: seen}]

operations:
  restart:   {ways: [{request: reboot}], back_within_s: 180, assumed: true, way_back: none_needed}
  defaults:  {ways: [{request: reset_soft}], keeps: [address, accounts], assumed: true, way_back: settings_copy}
  factory:   {ways: [{request: reset_hard}], keeps: [], way_back: none, becomes: new}
  password:                        # the maker's guide encrypts it in some firmware and not in others: nothing is sent until one is recorded
    ways: []
    way_back: old_password
    by_hand: "Open the camera's page, Configuration, User management, change the password of {user}."
  firmware:  {ways: [{request: upgrade}], watch: {request: upgrade_state, state: upgrading, percent: percent, good: ["false"], bad: []}, takes_min: 10, way_back: none}

streams:
  main:     [{rtsp: "/ISAPI/Streaming/channels/{channel}01"}, {rtsp: "/Streaming/Channels/{channel}01"}]
  light:    [{rtsp: "/ISAPI/Streaming/channels/{channel}02"}, {rtsp: "/Streaming/Channels/{channel}02"}]
  third:    [{rtsp: "/ISAPI/Streaming/channels/{channel}03"}]
  still:    [{request: still}]
  playback: [{rtsp: "/ISAPI/Streaming/tracks/{channel}01?starttime={from}&endtime={to}", clock: utc, format: "%Y%m%dT%H%M%SZ", speed: reopen}]

use:
  move:    [{request: ptz, args: [pan, tilt, zoom], range: [-100, 100], stops_itself: false}]
  stop:    [{request: ptz, with: {pan: 0, tilt: 0, zoom: 0}}]
  goto:    [{request: goto}]
  presets: [{request: presets, rows: "PTZPreset[*]", map: {number: id, name: presetName}, from: seen}]
  key_picture: [{request: key_picture, codes: {main: "01", light: "02", third: "03"}}]

events:
  - request: listen
    read: multipart_xml            # EventNotificationAlert, one part an event
    map: {what: eventType, state: {at: eventState, as: {start: active, stop: inactive}}, channel: channelID, at: dateTime}
    beat: {videoloss: inactive}    # sent every few seconds to say "still here"; no event
    names: {VMD: motion, tamperdetection: covered, shelteralarm: covered, videoloss: no_signal, linedetection: line, fielddetection: zone,
            regionEntrance: zone, regionExiting: zone, IO: input, diskfull: disk_full, diskerror: disk_failed, illaccess: login_refused,
            nicbroken: link_lost, ipconflict: address_twice}

recordings:
  - {find: find, rows: "matchList.searchMatchItem[*]", clock: utc, map: {from: timeSpan.startTime, to: timeSpan.endTime, path: mediaSegmentDescriptor.playbackURI}, read_until: {at: responseStatusStrg, not: MORE}}

limits: {streams: 6, films: 1, users: 32, assumed: true}
```

`hikvision_recorder.yaml`

```yaml
id: hikvision_recorder
name: Hikvision recorder
kind: recorder
extends: hikvision_camera
maturity: community

detect: {identity: {builder: hikvision, kind: [recorder]}}

api:
  requests:
    channel_list:  {get: "/ISAPI/ContentMgmt/InputProxy/channels",        class: read, from: doc}
    channel_state: {get: "/ISAPI/ContentMgmt/InputProxy/channels/status", class: read, from: doc}

channels:
  steps:
    - {request: channel_list,  rows: "InputProxyChannel[*]", map: {index: id, name: name, address: sourceInputPortDescriptor.ipAddress, serial: sourceInputPortDescriptor.serialNumber, model: sourceInputPortDescriptor.deviceTypeName, firmware: sourceInputPortDescriptor.firmwareVersion, by: sourceInputPortDescriptor.adminProtocol}}
    - {request: channel_state, rows: "InputProxyChannelStatus[*]", map: {index: id, state: online, why: chanDetectResult}, merge_on: index}
  states:  {here: ["true"], gone: ["false"]}
  reasons: {fine: [connect], trying: [connecting], wrong_login: [errorUserNameOrPasswd], unreachable: [netUnreachable], no_stream: [ipcStreamFail, ipcStreamTypeNotSupport, ipcResolutionNotSupport],
            too_much: [overSysBandwidth], address_twice: [ipAddrConflicWithIpc, cipAddrConflictWithDev]}          # the maker's own spelling
  own_network: {says_port: false}

limits: {streams: 16, films: 1, assumed: true}
```

## Appendix: wire facts

What a builder must know bit by bit and finds in no single document. Each part
is carried into the engine's own page under `docs/dev/features/` by whoever
builds it, and corrected there when a test or a device says otherwise. Marks:
*std* a standard, *doc* a maker's published text, *project* an independent open
project's description (the facts, not its code), *measured* tried here against
ffmpeg, Chromium and WebKitGTK with streams we wrote ourselves.

### The parameter set that makes a decoder wait (S4; *measured*)

H.264 may send pictures in another order than they are shown. A stream that does
not say how far that goes obliges a careful decoder to keep back as many
pictures as its level allows: `min(16, floor(MaxDpbMbs(level) / (blocks across ×
blocks down)))` with MaxDpbMbs 8,100 for level 3.0, 18,000 for 3.1, 32,768 for
4.0 and 4.1, 34,816 for 4.2, 110,400 for 5.0, 184,320 for 5.1. Cameras send no
such pictures and many do not say so: a 704×480 light stream was held back six
pictures, 400 ms at 15 a second.

**The rule**, before anything leaves the engine: when an H.264 stream does not
say `max_num_reorder_frames`, whatever its order type, and no B slice has been
seen (slice type 1 or 6), write a new SPS: everything up to the end of the VUI
copied bit for bit, then `bitstream_restriction_flag` 1,
`motion_vectors_over_pic_boundaries_flag` 1, `max_bytes_per_pic_denom` 2,
`max_bits_per_mb_denom` 1, both `log2_max_mv_length` 16,
`max_num_reorder_frames` 0, `max_dec_frame_buffering` = max(1,
`max_num_ref_frames`). Without a VUI: VUI flag 1, eight zero bits, then the
same. Stop bit, zero bits, emulation bytes. The new set goes into the
description and in place of the set inside the stream; a recording keeps the
camera's own set, so that the film in it is untouched. If a B
slice appears later, the stream's own set is sent again with a new description
and the stream is marked *reordered*. **H.265 is left as it is**: it always says
how much it reorders. Test vectors (the first is what a real camera's light
stream says):

```
in   6764001eac2c6a82c0f69b828082a0000003002000000303d08000
out  6764001eac2c6a82c0f69b828082a0000003002000000303d1b41108d4
in   674d001ee5405017fca8                                        (no VUI at all)
out  674d001ee5405017fcb00da08846a0
```

In the page always `optimizeForLatency: true`; the worker counts pictures in and
out and says so when more than two stay inside for a second.

### Names for the decoder and the head of the file (S4; *std*, *measured*)

* `avc1.` and bytes 1 to 3 of the SPS in hex: `avc1.64001E`. `hvc1.` profile `.`
  compatibility flags with their bits reversed, in hex `.` `L` or `H` and the
  level `.` the constraint bytes in hex without trailing zeros:
  `hvc1.1.6.L90.B0`. In files always `hvc1`, never `hev1`: some players refuse
  it.
* `avcC`: 1, profile, compatibility, level, 0xFF, 0xE1, length and SPS, 1,
  length and PPS; for profiles 100, 110, 122, 144 also 0xFC | chroma format,
  0xF8 | (depth − 8) twice, 0.
* `hvcC`: 1, the 12 bytes of the general profile, tier, constraints and level
  (bytes 3 to 14 of the SPS without emulation bytes), 0xF0 0x00, 0xFC, 0xFC |
  chroma format, 0xF8 | (depth − 8) for brightness and for colour, 0 0,
  (sub-layers << 3) | 4 | 3, 3, then for 32, 33, 34: 0x80 | type, 0 1, length
  and unit.

### The film file (S4 writes it, S18 uses it; *std*, *measured*)

A plain MP4 written in pieces, so that a power cut leaves a good file, and
finished into one index. `[ ]` is a full box with version and flags; big endian.

```
ftyp  'isom' 0x200  'isom' 'iso2' 'iso5' 'iso6' 'mp41'
free  8 zero bytes                                      16 bytes in all: becomes the head of one large mdat when finished
moov  [mvhd 0,0]  created, changed (seconds since 1904, UTC), timescale 1000, duration 0, rate 0x00010000, volume 0x0100, 10 zero bytes, matrix, 24 zero bytes, next track
      trak  [tkhd 0,3]  created, changed, track, 0, duration 0, 8 zero bytes, layer 0, group 0, volume (picture 0, sound 0x0100), 0, matrix, width<<16, height<<16
            mdia  [mdhd 0,0]  created, changed, timescale (picture 90000, sound its rate), duration 0, language 0x55C4, 0
                  [hdlr 0,0]  0, 'vide' | 'soun', 12 zero bytes, name, 0
                  minf  [vmhd 0,1] 8 zero bytes | [smhd 0,0] 4 zero bytes
                        dinf → [dref 0,0] 1 → [url  0,1]
                        stbl  [stsd 0,0] 1, sample entry   [stts] 0   [stsc] 0   [stsz] 0,0   [stco] 0
      mvex  [trex 0,0]  track, 1, default duration, default size, 0        (picture 0,0; 16-bit sound 1,2)
── once a second and at every key picture:
moof  [mfhd 0,0] number from 1
      traf  [tfhd 0,0x020000] track   [tfdt 1,0] time of the first sample (64 bit)
            [trun 0,0x000701] count, offset, then per picture: duration, size, flags (key 0x02000000, other 0x01010000)
      traf  [tfhd 0,0x020000] track   [tfdt 1,0] …   [trun 0,0x000001] count, offset          (16-bit sound: all samples alike)
mdat  the pictures, then the sound
```

* `offset` counts from the start of the `moof`. Picture entry: 6 zero bytes, 1,
  16 zero bytes, width, height, 0x00480000 twice, 0, 1, 32 zero bytes, 0x18,
  0xFFFF, then `avcC` or `hvcC`. Sound: AAC goes in as it comes; G.711, G.726
  and L16 become 16-bit samples with the entry `sowt`: 6 zero bytes, 1, 8 zero
  bytes, channels, 16, 0, 0, rate << 16. It plays everywhere we tried; `ipcm`
  was silent in one engine without an error. A JPEG stream is `mp4v` with an
  `esds` of object type 0x6C, of which a browser plays only the sound
  (*measured*, Chromium 159): a page shows such a clip picture by picture, as it
  shows the live stream. Opus has no place in it: the clip is made without.
* **Finishing**: write a second `moov` at the end, without `mvex`, with
  durations and full tables (`stts`, `stss` for key pictures, `stsc`, `stsz`,
  `co64`: one chunk for each piece and track); sync. Then overwrite `free` with
  `00 00 00 01 'mdat'` and, in 64 bits, the length from there to the second
  `moov`; sync. If the power fails between the two, the file is still a good one
  in pieces. **Repair** at the next start: walk the boxes, drop a last piece
  that is not whole, build the tables, finish.
* **Time** comes from the stream's own clock, `created` from ours. In a lost
  stretch the last picture stands until the next; over 30 s, or when the
  parameter set changes, a new part begins. Never an invented picture. For film
  of a recorder the moments of filming count too: a recorder leaves its holes
  out. A clip that never had a picture is *Empty* and its file goes.

### `.dav` (S4 reads it; *project*, *measured* with files of our own)

Little endian. After rubbish, look for the next `DHAV`; some files begin with
`DAHUA` and 1,024 bytes of head.

| At | Size | Field |
|---|---|---|
| 0 | 4 | `DHAV` |
| 4 | u8 | 0xFD key picture, 0xFC other picture, 0xF0 sound, 0xF1 information (its head is 20 bytes; skipped by its length) |
| 5, 6, 7 | u8 | sub-kind, channel, sub-number |
| 8 · 12 | u32 | number of the frame · length of the whole frame with its tail |
| 16 | u32 | date: seconds 6 bits, minutes 6, hours 5, day 5, month 4, year − 2000 6: **the device's local time** |
| 20 | u16 | a running count of milliseconds that runs over: the date gives the second, the differences of this count place the pictures inside it |
| 22 · 23 | u8 | length of the extension · sum of the 23 bytes before |
| 24 | … | extension, then units with start codes, or sound |
| end | 8 | `dhav`, length again: a file can be read from behind |

Extension: 0x81 (4 bytes: –, codec, pictures a second; codec 2, 4, 8 H.264, 0x0C
H.265, 3 JPEG); 0x82 (8: –, –, –, width u16, height u16); 0x80 (4: –, width/8,
height/8); 0x83 (4: channels, codec, index of the rate; 0x0E A-law, 0x0A and
0x16 µ-law, 0x1A AAC, 0x0C and 0x10 16-bit), 0x8C the same in 8 bytes; 0x88,
0x91 to 0x93, 0x95, 0x9A, 0x9B, 0xB3 are 8 bytes long, 0x84, 0x85, 0x8B, 0x94,
0x96, 0xA0, 0xB2, 0xB4 are 4; anything else: skip the rest. Rates by index:
8000, 4000, 8000, 11025, 16000, 20000, 22050, 32000, 44100, 48000, 96000,
192000,
64000. The file does not say in which zone its time is: whoever opens it does. A
hole over 10 s is not waited through; the picture behind it says so. A date that
goes back a few seconds is a clock put right: the count places the pictures. In
some files the count stands still: then the dates and the pictures a second do.
Encrypted recordings exist: 26 pictures in a row that are none are said to be
unreadable and *most likely* encrypted. AAC is taken out of heads of its own
(ADTS); assumed, for no such file was seen.

### What cameras do with RTSP (S4; *std*, *project*)

* An address a device names (`Content-Base`, `a=control`) gives its path and
  query only, for the connection that stands. A redirect to the same place is
  followed once; one to another host is *Elsewhere*, and the login stays here.
* A used-up challenge often comes without `stale`. So a second 401 is a refusal
  only if the login was not taken before; "no such stream" behind a signed
  question means that it was.
* A picture of I slices alone behind a recovery point of 0 counts as whole in
  H.264: some cameras send no other.
* A camera that writes `a=sendonly` at its *pictures* means itself; then the
  word says nothing of its sound either.

### Film from a recorder that follows the standard (S4, S17; *std*)

`Require: onvif-replay` in `SETUP` and `PLAY` (551: not offered). `Range:
clock=20261225T093000.000Z-` in UTC; the stream begins at the key picture at or
before that moment, in a gap at the next stretch. `Rate-Control: no`: as fast as
the wire allows, we pace. `Scale: -1.0` backwards where offered: groups come
newest first, pictures inside a group forwards. `Frames: intra` or `intra/4000`:
key pictures only. `Immediate: yes`: jump and drop what is under way. The first
packet of a picture carries the extension **0xABAC**, length 3: 64 bits NTP time
of the picture, then the bits C (key), E (end of a stretch), D (a gap lies
before), T (nothing more), then the low byte of the `PLAY`'s `CSeq`. Sender
reports hold zeros then, and answers to a keep-alive may wait behind unread
film: go on reading while paused, or send `PAUSE`. Dahua, Uniview and Hikvision
play over addresses of their own instead (their files, `playback`).

### Speaking back over RTSP (S23; *std*, *project*)

`Require: www.onvif.org/ver20/backchannel` in `DESCRIBE`, `SETUP`, `PLAY`,
`TEARDOWN`; `551`: not this way. The answer holds one more sound section with
`a=sendonly`, written from our side. Take **one** of its formats, set up that
section too, play, and send only after the 200: 20 ms of G.711 are 160 bytes a
packet, marker on the first, our own source number, real pace; silence is not
sent, or as 0xFF (µ-law), 0xD5 (A-law). With Dahua a second talk fails while one
is open, and the button of a door station is dead until it is closed: open late,
close at once.

### Uniview's key for passwords (S5; *project*)

`GET /LAPI/V1.0/System/Security/RSA`, without a login, answers `{RSAPublicKeyE,
RSAPublicKeyN}` in hex; some recorders write `E` in decimal instead: the text
`65537` is that spelling, `010001` the usual one, and any third is refused. The
field carries the base64 of the RSA text (PKCS#1 v1.5), and the key goes along
as `RSAPublicKey`. The key changes at every restart: it is read just before it
is used.

### Pictures we write ourselves (S4, feature `testing`; *std*, *measured*)

Legal streams without a codec: a key picture of raw blocks, later pictures of
*nothing changed* blocks and raw ones where something did change. Blocks of
16×16. The top row is 20 cells, bit k of the picture's number white (235) or
black (16), each ⌊blocks across ÷ 20⌋ blocks wide; the second row holds one
white block that walks; the rest are grey steps with a little colour, the
camera's name and time in block letters, and "LAB". A page reads the number back
by drawing the top 16 lines on a canvas and taking the middle of each cell at
line 8.

* **H.264** (fields in order; ue, se are Exp-Golomb). SPS: `66, 0xE0, level,
  ue0, ue0, ue2 (order type 2), ue1 (one reference), 0, ue(w−1), ue(h−1), 1, 1,
  cropping, VUI: 1, 0,0,0,0, timing 1, 1:32, 2·fps:32, 1, 0,0,0, restriction 1:
  1, ue0, ue0, ue16, ue16, ue0, ue1`. PPS: `ue0, ue0, 0, 0, ue0, ue0, ue0, 0,
  00, se0, se0, se0, 1, 0, 0`. Slice: `ue0, ue7 (key) | ue5, ue0, frame number 4
  bits, [key: ue(group mod 2), 0, 0 | other: 0, 0, 0], se0, ue1`. Blocks of a
  key picture: `ue25`, zero bits to the byte, 256 + 64 + 64 bytes; of others:
  `ue(run of unchanged blocks)`, `ue30`, zero bits, 384 bytes, a last run if
  any. Unit heads 0x67, 0x68, 0x65, 0x41.
* **H.265**: tree block = smallest coding block = 16, so no split is coded;
  `pcm_enabled`, 8 bits, size 16 only, not loop filtered; one reference, no
  temporal vectors, one merge candidate, deblocking off in the PPS, qp 26. For
  each block, in the arithmetic coder of 9.3.4: in other pictures `cu_skip_flag`
  (contexts by left and upper neighbour, start values 197, 185, 201), 1 for
  unchanged and nothing else, else `pred_mode_flag` 1 (149); then `part_mode` 1
  (start 184 in key pictures, 154 in others), `pcm_flag` 1 by the terminating
  bin, flush, zero bits to the byte, 384 raw bytes, the coder started anew,
  contexts kept; after every block `end_of_slice_segment_flag`. Unit heads 0x40
  01, 0x42 01, 0x44 01, 0x26 01, 0x02 01.
* One whole and one following picture of each, at 352×288, written once and
  judged by an outside decoder sample by sample, lie beside the tests as files
  with their SHA-256; the test compares the writer's bytes with them. Variants
  for one test each: no VUI, H.265 that announces reordering, another size in
  the middle, a missing picture, a slice marked B.

### What a simulated device answers (S5 delivers, S11 serves)

For every request of a file there is one documented answer with its source under
`crates/nocturne-drivers/tests/web/<id>/<request>.txt`; the simulated camera
serves these with the lab's own values put in. Beyond them:

| Device | Also |
|---|---|
| Dahua camera | search on 37810 (one address, and the group), states 0, 1, 2; the challenge with the three kinds of realm; `configManager` over a store with the names of its file; `OK`, `Error` with status 200, an empty 200; the lock after five, by account and address, for five minutes; `setConfig&Network…` that drops the connection and moves; `reboot`; `resetSystemEx` back to the factory address and *not set up*; `snapshot`; `attach` with its beat; `mediaFileFind` with unsorted short pages; the states of `upgrader` |
| Dahua recorder | `RemoteDevice` in both spellings with a MAC of all `ff`; `getCameraState` with each reason; cameras on 10.1.1.x that nothing else can reach; one that sets a new camera's password behind our back |
| Uniview camera | the answer to the standard's search; a challenge with the MAC as realm, and code 3; `DeviceInfo`; `Network/Interfaces` with DHCP on; whole objects only; the lock by account; the single picture switched off; a key that changes at every restart |
| Uniview recorder | `ChannelDetailInfos` with and without MACs, PoE states and every `OffReason`; an events subscription that ends; 599 for an address it does not know; recordings in UTC with a clock that drifts |
| any, badly behaved | a second answer stuck behind the first; an answer cut in the middle; ten seconds of silence; a used nonce; MD5 switched off (500); SHA-256 only; HTTPS only with its own certificate; a redirect to another address (never followed with a login); the wrong device at the address; the request repeated in its own error page |
