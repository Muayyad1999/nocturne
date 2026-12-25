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
* The picture beside the port, live after a second or two, and never a frozen
  picture that looks alive.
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
2. One refused login ends everything automatic for that device, on every
   protocol, until a person acts.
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
| `silent` Silent since | two questions in a row got no answer; the time is that of the first | "off" |
| `off` Off | its port gives no power or is shut, or a person marked it off | a guess |
| `cannot_say` Cannot say | what would tell us does not answer itself: the recorder, the way to that network | fine |
| `not_asked` Not asked | nothing watches it, and why | a fault |
| `refused` Login refused · `locked` Locked until 14:22 · `new` No password yet | three things with three ways out | "offline" |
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
| `address` | its address; empty for a camera that only its recorder can reach |
| `profile` | `dahua_camera`, `uniview_recorder` …; `onvif_camera` where only the standard is known |
| `role` | `camera`, `recorder`, `encoder` or `intercom` |
| `transport` | `none`: it has no command line; `sim` in a lab |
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
  looks_at?: string,         // where it looks. Where it hangs is a place, asked for, not kept
  lenses?: [{ channel, name?, looks_at?, turn?: 0|90|180|270, fisheye?: bool }],  // only where there is more to say than for channel 1
  beside?: { left?: Lens, right?: Lens }, order?: number,   // its neighbours; the order somebody walks past
  sees?: ['street'|'neighbour'|'workplace'|'private'], why?: string, keep_days?: int,
  hands_off?: { why, by, at },             // in no batch, restarted from no list
  powered_by?: 'port'|'own_supply',        // own supply: no watts at the port are then no fault
  ports?: { http?, https?, rtsp?, onvif? },         // where they differ from the profile's
  logins?: { changes?: credential_id, onvif?: credential_id },  // the second is used inside an approved change only
  through?: { recorder: device_id, channel },       // it has no address of its own
  on_box?: { box: device_id, port?, how: 'typed'|'test'|'photo'|'import', by, at },  // until Places is there, "Where it is"
  mount?: { height_m?, lens_mm?, note? }, before?: [{ serial?, mac?, model?, until, change_id? }] }
Lens { device_id, channel }
```

`before` holds the boxes that hung here earlier: number, name, place, views,
rules and film stay with the camera when the box is replaced. Every write is
audited and can be taken back from the camera's history.

### Seen

What a device or its neighbour said, with who said it, when and how. The next
reading replaces it, the one before is kept, nobody edits it.

| What | From | Kept in |
|---|---|---|
| what it is | finders, first look, switches, leases, recorders | `identity.*`, by discovery |
| readings by topic: `facts, clock, network, video_limits, lens, storage, accounts` (names and rights), `sessions, recording` and, of a recorder, `channels` | the device, through its profile | the core's collected documents, kind `cam.<topic>` |
| its settings, all that are read | the device | configuration store, kind `settings`: a version when something changed |
| its port: link, speed, watts, errors, network, addresses | the switch | as today |
| proof of a picture: when the last whole one came, size, codec, how | any viewer, the test, the night check | `camera_proof`, a row for each lens and stream |
| events | its event stream | `camera_event` |
| what was written down when it fell silent | its switch, at the first missed answer | `camera_witness`, the last 20 |

A reading carries one of the nine words of `spec-identify.md` (`value, empty,
refused, needs_login, closed, timeout, not_asked, broken, not_supported`). A
collected document knows `ok`, `failed`, `unsupported` today; it gains `why`
with that word, and the three stay for whoever reads them now.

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
MAC. Never on address, never on name. The same address with **another serial
number** is another camera: "A different device answers at 192.0.2.14 since
today 09:10", with *It replaces Camera 14* and *It is a new one*. A recorder's
channel whose camera is not in the inventory is shown under the recorder, with
what the recorder says of it, and becomes a device when a person takes it in.

### Tables, files, ages

Tables `camera`, `camera_proof`, `camera_witness`, `camera_usual`,
`camera_event`, `camera_watched`, `camera_step` (what *Undo* takes back),
`camera_view`, `camera_tour`, `camera_rule`, `camera_arming`, `camera_inbox`,
`camera_clip`, `camera_case`, `camera_mark`, `camera_reference`,
`camera_setup`, `camera_house`, `camera_firmware`, `camera_night`. Each is one
string appended to `SCHEMA` by the delivery that needs it.

Files under `cameras/` in the data folder: `last/<device_id>-<channel>.jpg`
(the newest only), `reference/`, `clips/` (a `.json` beside each),
`pieces/` (fetched film, 48 h), `copies/`, `firmware/` (by SHA-256). Each
folder has a limit in GB and in days, shown with what it uses. The oldest clip
nobody marked goes first; one that a person kept, or that belongs to a case,
never goes by itself.

**Pictures of rooms are personal.** Keeping last pictures is asked once, in the
first steps, and is off until answered. Lenses marked `private` or `neighbour`
are left out whatever the answer.

**The watch log** is a table of its own, `camera_watched {at, until, who,
device_id, channel, what: live|back|still|clip|copy|listen|talk|steer|use,
reason?, case?}`, kept 365 days, because a wall would flood the audit trail and
the trail is thrown away sooner. The trail gets one line per person, camera and
hour for watching, and one line for every still taken out, clip, copy, talk,
siren, lamp and relay. Nobody deletes lines; shortening the age is audited.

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
   core: connect::stream · connect::api · logins · media   ◄── one door for every byte
```

| Crate | Is | Never |
|---|---|---|
| `nocturne-onvif` (engine) | writes the standard's questions and reads the answers, over any pair of pipes | opens a socket, keeps a login |
| `nocturne-video` (engine) | RTSP, RTP, H.264, H.265, JPEG, sound, MP4 and `.dav` files, and a test camera behind the feature `testing` | decodes or encodes a picture; names a device |
| `nocturne-drivers::web` (module) | the camera part of a profile: checks a file, writes its requests, reads its answers into our words | sends anything |
| `nocturne-cameras` (feature) | everything `cameras.*` | links to another feature; sends a setting |

```rust
// nocturne-onvif
pub fn question(op: &Op, args: &Args, login: Option<&Token>) -> Request;       pub fn answer(op: &Op, body: &[u8]) -> Result<Value, Fault>;
impl Op { pub fn class(&self) -> Class /* Read | Use | Change | Disruptive | Dangerous */; pub fn reads_back(&self) -> Option<Op>; }
pub async fn first_contact(call: &dyn Call) -> Contact;                         // time, services, what it lets in without a login
// nocturne-video
pub async fn open<S: AsyncRead + AsyncWrite>(io: S, ask: Ask) -> Result<Session, Error>;
pub struct Ask { url: Address /* cannot hold a login */, login: Option<Login>, tracks: Tracks, talk: bool, manners: Manners }
impl Session { tracks(); play(Play); pause(); next() -> Option<Result<Unit, Error>>; say(&[i16]); close() }
pub enum Error { Refused { realm }, Full, NotFound, NotOffered(String), Silent, Closed, Garbled { lost: usize } }
// core
connect::stream(app, &device, port, tls) -> ByteStream                         // direct, through a jump host, or into the lab
connect::api(app, &device, Purpose::{Read, Use, Change}) -> Api                // `Change` can be made by the change engine only
logins::{may_try, worked, refused, locked, state, forget}                      // the ledger; every sign-in of every protocol asks it
media::{source, open_view, set, take, close}                                   // tickets, one source for many viewers
app.media().register("cameras", Box<dyn SourceMaker>)                          // the server and the shell know no cameras
```

* **One door for every byte.** `connect::stream` goes direct, through the
  device's jump host, or to `SimConnector::stream`; it remembers a certificate
  the first time and says when it changed; it holds two connections to one
  device at most and 100 ms between two questions to it. HTTP, ONVIF, RTSP and
  a maker's search answer over TCP all use it. No client here follows the
  proxy settings of the computer (`no_proxy`).
* **`connect::api`** renders through the profile, asks the ledger, signs in by
  digest, reads one answer by its length and closes the connection where the
  make needs that. A request is refused unless the profile's policy allows it
  for this purpose, tested on the finished request line. The log holds the
  *name* of a request ("dahua_camera/network"), never its line.
* **No request is repeated by itself.** The one exception is a digest answered
  with a fresh nonce (`stale=true`), which is no refusal.
* **The login ledger**: `LoginState {device_id, credential_id, way:
  web|rtsp|onvif, word: worked|refused|locked|not_tried, at, tries_left?,
  locked_until?, lock_from: device|profile}`. One refusal and everything
  automatic stops for that device. A person's second try is let through, the
  third needs a typed reason, and never more than two in 30 minutes over all
  protocols together. A device that says how many tries are left is believed.
* **Vault**: a login in use is shown with what uses it before it can be
  removed; a password is put into a request when it is sent, not when it is
  planned.

New in the lock file: nothing. `hyper`, `hyper-util`, `quick-xml`, `md-5`,
`sha2` and `rsa` are there already through others.

## A make is a file (contract)

A camera's profile is a profile like every other (`docs/profiles.md`), with
more blocks. The eleven files that ship (the open standard; Dahua, Uniview and
Hikvision, each camera and recorder; a bare stream address) stand whole in the
appendix and go into `crates/nocturne-drivers/profiles/` as they are. They were
checked by a script against the rules below: that proves the files agree with
the format, not that a camera agrees with the files. **No line has met a
device** in Nocturne's hands; every request says `from: doc` (the maker's
published text), `std` (a standard) or `seen` (described by an independent open
project). Nothing in them comes from opening a maker's program or firmware.

| Block | Says |
|---|---|
| `kind` | `camera`, `recorder`, `encoder`, `intercom` |
| `detect.identity` | `{builder: <id of the packs> \| speaks: onvif\|rtsp, kind: […]}`: the file is chosen when builder and kind are at least *likely*. A file that names a builder stands before one that names what is spoken |
| `new`, `forgot`, `page` | factory address; whether a first login exists, who may set the first password, the rule for passwords; the maker's way after a forgotten one, step by step; the path of its own page |
| `values` | every value that may stand in a request: a pattern and an example. What does not fit is refused before it is sent |
| `policy.read_only` | patterns over the finished request line: default deny, as for a command line |
| `api` | schemes, ports, sign-in, lock, pace, how channels are counted, the dialect (what *done*, *refused*, *absent* look like), what is secret, how settings are stored, and every request by name with its class and origin |
| `reads` | the readings by topic, and only what is **not** a setting |
| `settings` | for each property a list of ways |
| `operations` | restart, passwords, firmware …: ways, what they keep, how long they take, the way back |
| `streams`, `use`, `events`, `recordings`, `channels`, `limits` | addresses; steering, lamp, talk; what it reports; how film is found; what a recorder says of its cameras; how much at once |
| `proven` | the recordings of real devices that prove lines of this file. Empty today |

`maturity`, `proven`, `detect` and `description` are not inherited. Else a
child is merged over its parent as today, with one addition: in `settings.*`,
`streams.*`, `use.*`, `operations.*.ways`, `events` and `recordings` the
child's ways stand **before** the parent's, and `only: true` in a way drops
them. So the maker's own interface is tried first and the open standard stands
behind it.

### Requests, reads, ways

```yaml
api.requests.<name>: {get|post|put|delete: <line>, json|xml|file: …, class: read|use|change|disruptive|dangerous, answer: jpeg|file, hide: […], may_hold_secrets: true, from: doc|std|seen}
reads.<topic>:       [{request|onvif: …, with: {…}, set: {stream: main}, rows: "list[*]", map: {<our field>: <path>}, merge_on: …, optional: true}]
settings.<property>: [{doc: <place>, base: …, keys: {<our field>: <field>}, with: {<constants>}, pick: {…}, together: all|[…], limits: video_limits, then: {…}, check: {within_s: 3}, clashes: "…", when: {…}, only: true, from: …}]
#                or  [{request: …, read: …, keys: …}]   or  [{onvif: <operation>, with: …}]   or  [{steps: [<way>, <way>]}]
<field>:             <path>  or  {at: <path>|[<paths>]|{<word>: <path>}, as: {<ours>: <theirs>}, by: <our field>|which: {at, as}, scale, grid, form, line_break, only: address, min, max}
```

* **A request** goes out as written, with its placeholders filled. The program
  makes `{channel}` (from 1), `{index}` (from 0), `{set}` (0 day, 1 night, 2
  normal), `{slot}`, `{pairs}`, `{thing}`, `{from}`, `{to}`, `{clock}`,
  `{secret:<name>}` and `{typed:<name>}`; every other name must stand under
  `values`. A placeholder alone in a JSON or XML value is sent as a number when
  it is made of digits.
* **`reads`** has nine topics (`facts, clock, network, video_limits, lens,
  storage, accounts, sessions, recording`) and, for recorders, `channels`. A
  topic also reads back the settings of its area: `facts` name.device; `clock`
  time.*; `network` network.*, login.lock; `lens` text.*, name.channel,
  picture.*, motion, covered; `video_limits` video.*, still.allowed;
  `recording` record.*. One table is asked once however many properties live in
  it; the union of all is the *settings copy*. `facts` fills `hostname, model,
  serial, os_version`; the rest goes to `extra`. Only here may a field cut text
  (`upto`, `after`), because it need not be written back.
* **A way** names where a property lives: `doc` (one of the maker's settings
  documents, read and written by `api.store`), a `request` with the `read` that
  reads it back, or an operation of the standard, whose reading the engine
  knows. `steps` are done in order; two in a row on the same `doc` are one read
  and one write. The next way is tried only when the device says it **does not
  have** the first; never after a refusal, an error or silence. The way that
  answered is remembered for this device and firmware, and a plan names the way
  it will take, so that what was approved is what is sent.
* **A field can always be read backwards.** `as` is a table one to one; `at`
  with several paths fills them all from one row; `at` with words chooses the
  path `by` another of our fields; `scale` and `grid` are numbers; `form` is
  one of: `mask, device_local, iso, epoch, gmt_text, bit, mac, rows_18x22,
  packbits_22x18, hex_18x22, week_lines, week_objects, posix_zone,
  posix_summer`. Never an expression. A combination that is in no row is shown
  as the maker says it. `pick {list, inside, where, where_any, nth}` says which
  entry of a list.
* **What a way does stands beside it**: `then: {cuts_off, may_restart,
  breaks_streams, answer_may_be_lost}`. The risk, the order in a plan and the
  waiting time come from here. `together` is sent in one request. `limits`
  names the reading that holds what this device allows: a size it does not
  offer cannot be chosen.
* **Writing** reads the document first, changes the fields, sends either only
  those or the whole (`api.store.whole`), and **never sends a field that was
  not in the answer just read**.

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
picture.lamps[c] enabled kind mode level · picture.set[c] mode set · picture.turn[c] turn · picture.masks[c] enabled left top right bottom
motion[c] enabled sensitivity area · motion.smart[c] enabled people vehicles sensitivity · covered[c] enabled sensitivity
record.week[c] week enabled before_s after_s · record.mode[c] mode · record.fill_in[c] enabled send_later · record.keep overwrite days
upkeep.weekly_restart day hour minute
```

* **Operations**: `restart, defaults, factory, firmware, format, password,
  onvif_password, account_add, account_remove, picture_normal, preset_save,
  preset_remove, channel_add, channel_remove, channel_password,
  camera_firmware`. **Uses**: `move, stop, goto, presets, centre, focus,
  focus_auto, lamp, siren, wiper, relay, talk, key_picture`. **Streams**:
  `main, light, third, still, playback`. **Events**: `motion, person, vehicle,
  line, zone, covered, turned, no_signal, input, sound, no_disk, disk_failed,
  disk_full, login_refused, link_lost, address_twice`; a maker's word that is
  on no list is kept and shown in quotes.
* **Operations of the standard** and their class. Read: `GetDeviceInformation,
  GetNetworkInterfaces, GetSystemDateAndTime,
  GetVideoEncoderConfigurationOptions, GetUsers, GetVideoSources, GetPresets,
  GetStreamUri, GetSnapshotUri, GetReplayUri, PullPoint, FindRecordings`. Use:
  `ContinuousMove, Stop, GotoPreset, Move, SetRelayOutputState`. Change:
  `SetHostname, SetOSD, SetDNS, SetNetworkDefaultGateway,
  SetNetworkInterfaces, SetNetworkProtocols, SetIPAddressFilter,
  SetDiscoveryMode, SetNTP, SetSystemDateAndTime,
  SetVideoEncoderConfiguration, SetImagingSettings,
  SetVideoSourceConfiguration, SetMask, SetUser, CreateUsers, DeleteUsers,
  SetPreset, RemovePreset`. Disruptive: `SystemReboot`. Dangerous:
  `SetSystemFactoryDefault, StartFirmwareUpgrade`.
* Properties known by name and without a way yet in any file: `network.https,
  .snmp, .telnet, .lldp` and, but for the standard, `picture.exposure`. They
  become usable the day somebody records what the device answers.

### What the loader refuses

A file with one of these does not load, the one before stays, and the message
names the line:

1. A key it does not know, or one that some YAML readers turn into true or
   false (`on`, `off`, `yes`, `no`, `y`, `n`).
2. A request named and written nowhere, or written and named nowhere; an
   operation the engine does not have, or one of the wrong class for its place.
3. A `read` whose finished line the policy does not know as one; a `change`,
   `disruptive` or `dangerous` the policy would let through. Two makes write
   with `GET`: the HTTP verb proves nothing.
4. A placeholder without a pattern; an example that does not fit its pattern.
5. A property without a way to read it back; text cut in a setting; an
   operation that says nothing about its way back.
6. A table that makes one of theirs out of two of ours, or a row that does not
   fill every field it stands for; several places without `by` or `which`.
7. A setting on something **known by name only** (`api.read_only_docs`). Such
   documents may be recorded, never written.
8. A secret in a request that is not on its `hide` list; answers that may hold
   secrets without patterns that take them out; a login in an address.
9. The standard's calls for accounts without `when: {onvif_accounts: same}`:
   where a make keeps a second list for ONVIF they would change the wrong
   password and report success.
10. `limits` that is not read; a maker or a finder the packs do not have.
11. `proven` without the recording it names, or in a file a person wrote.

### Three levels of trust

| Level | Means | A person reads |
|---|---|---|
| nothing | written after a document or a project | "Not checked against a real camera" |
| **worked here** | sent, read back and seen to hold on this model with this firmware, on this network: how many, since when, which change | "Worked here on 41 cameras of this model and firmware, first on 4 May" |
| `proven` | a recording of a real device is among the fixtures and a test reads it | no remark |

*Worked here* is what counts for the person at the desk; it is earned in the
first of a batch and never changes the file.

**Record a device** (Settings → Device types): a person picks a device they own.
Every `read` of the file is asked once, and the documents known by name only;
secrets are taken out, serials, addresses and names replaced; the result is
shown whole and saved as a file to hand in. Nothing is sent anywhere. This is
how a line gets proven.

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
`places.where {refs}`; without Places `locate.hosts`, else `locate.host`, by
MAC before address, for the rows on the screen, and the switch's *Site* text as
the building; without a switch that can be read: "Not known: no switch has been
read yet". One function, `place/line.rs`, makes the short line below from the
fields; where a whole sentence stands (the card, an alarm, a report), Places'
`text` is taken as it comes. No screen and no message builds its own.

### The cases, and what is shown (contract)

`word` is that of Places. Grey is not known, amber is doubt, and a mark says
how it is known.

| `word` | The short line beside the camera | Building | Exact port | Offered first |
|---|---|---|---|---|
| `port` | SW-B2 port 7 · Building B, floor 1 | yes | yes | – |
| `shared` | SW-B2 port 7, through phone 204 · Building B | yes | yes | – |
| `box_port` | ATTIC-B port 3 (port test, 4 Dec) · hangs on SW-B2 port 12 · Building B | the box's | yes | – |
| `box` | On ATTIC-B, port not known · hangs on SW-B2 port 12 · Building B | the box's | no | *Find its port* |
| `one_of` | On ATTIC-B or ATTIC-EAST · both hang on SW-B2 port 12 · Building B | only the one they share | no | *Which one?* |
| `behind` | Behind SW-CORE Gi1/0/8 with 8 others; nobody has named what is there | **not known** | no | *Name what is there* |
| `recorder` | On port 5 of NVR-2 · Building B; or "on a port of NVR-2's own; it does not say which" | the recorder's | if told | – · *Write the port* |
| `air` | Behind the radio link HQ – Barn, on the Barn side | the far radio's | no | *Name what is there* |
| `wifi` | On the wireless of AP-12 | near the access point | no | – |
| `conflict` | On SW-B2 port 7 and on SW-C1 port 3; reading both again | if both agree | no | *Read now* |
| `behind_switch` | Behind SW-C1, read at 14:02 without it | tilde | no | *Read SW-C1* |
| `placed` | At Gate 3 (Sara, 3 March); no address to look for | the written one | no | *Set its port* |
| `last` | Not seen now. Until Tuesday 14:10 on SW-B2 port 7 | the last one, grey | grey | *Test now* |
| `never` | In no table. 12 of 14 switches were read; not SW-9 (since Tuesday), SW-12 (never) | not known | no | *Why SW-9?* |
| `not_read` · `no_mac` | No switch has been read yet · No router that was read lists its address, so its MAC is not known | not known | no | *Read the switches* · *Give a login* |
| `through` (ours) | Has no address of its own: channel 5 of NVR-2 | the recorder's, tilde, unless its port is known | as `recorder` | – |

* The building is **not** carried past a port with several devices and no name:
  "Behind Gi1/0/8" says nothing about the building at the other end of that
  cable. *It is in Building C too* writes it as assumed by a person.
* Before a line says that a camera has gone from a port, that switch is read
  again without it; until then "not heard", never "gone".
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
a line in its history, the list's filter *Moved this week*, and an alarm only
where a rule asks for one. A written port that no longer fits is doubted by
Places (*It has moved*, *Only for a test*, *That is wrong*). Another serial
number on the old port is a replacement, not a move. A box that moved takes its
cameras with it: one line, not eight. Two cameras that changed places on the
same box leave no trace anywhere; the box's page says that once.

### Before Places is in the build

`locate.*` gives switch and port, `site` the building. A box is an inventory
device without an address (role `switch`, never watched); what it hangs on is
`topology.manual.save`; its *Site* is its building; the port of a camera on it
is `on_box` in the camera's record. When Places lands, one pass hands `on_box`
over through `places.apply` and empties it. From then on it is refused with
"write it in Places". Nothing is kept twice.

### What is still not known

The line on top of the list and on the Overview, from `places.coverage`, or
from the same rules here:

> **40 cameras: 31 have switch and building · 12 the exact port · 9 are behind
> SW-CORE Gi1/0/8, which nobody has named yet.**

Every number is a filter, and every group ends in the button that makes it
smaller. **Open points** lists all of it in one place, most cameras first:
ports nobody has named · boxes without a building · cameras on boxes without a
port · in no table · without a login · with a factory name · with the name of
another place · without a recorder · whose clock was never compared. Naming one
port repairs nine cameras; the page says so on the button.

**Names.** Five may exist: here, in the camera, on its picture, in the
recorder, at the switch port. They are laid side by side, what differs is
marked, and *Write ours everywhere* is a change. A pattern makes names from
what is known, `{building} {floor} {looks_at} {number:2}`, with a preview; a
name that says another building than the port is listed, not corrected.

## The picture

No picture is ever encoded or decoded in Nocturne's own program, and no codec
is shipped. What the camera sent is what the window decodes (WebCodecs, in a
worker), what a clip holds and what is handed out.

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

### The states of a tile (contract: the first true line, these words)

| # | State | Where *Live* stands | Line under the name | Picture | Offers |
|---|---|---|---|---|---|
| 1 | `window` nothing painted, no sign of the worker for 2 s | No pictures here | This window stopped showing pictures at 10:41:07. Starting again | dimmed | by itself, three times in ten minutes; then *Start again* |
| 2 | `no_connection` nothing through the channel for 12 s | No connection | No connection to Nocturne since 10:41 | dimmed | tries after 1, 2, 4 … 30 s |
| 3 | `not_allowed` | Not allowed | You may not watch this camera · You may look back 7 days; this was 12 days ago · Until 10:41 you could | none | *Whom to ask* |
| 4 | `dark` cause known | Dark 12 min | Without power or cable: ATTIC-B and all 8 behind it, since 10:41 | last, dimmed, its time | *Open the cause* · *Tell me when it is back* |
| 5 | `silent` cause not known | Dark 12 min | Silent since 10:41:07. Its port, its cable, or the camera | the same | *Test now* |
| 6 | `refused` | Not signed in | Name or password refused at 10:40. Not tried again until you say so. 1 of 5 tries used | dimmed or none | *Another login* · *Try again* |
| 7 | `locked` | Locked | Locked by the camera until 10:46 · for about 5 minutes; it does not tell | the same | *Who keeps trying?* |
| 8 | `new` | New | This camera has no password yet | none | *Set it up* |
| 9 | `full` | Full | The camera has no free stream. Connected: NVR-1, 192.0.2.77. Asked again in 60 s | dimmed | *Who is watching?* · *Take a still* |
| 10 | `not_here` arrives, cannot be shown on this computer | Still 3 s old · Not shown | The picture is H.265, which this computer cannot show. A still every 5 s | still | *Get it* · *Change the camera to H.264 …* · *Another player* |
| 11 | `stopped` connected, nothing new for 5 s or three intervals | Stopped | Stopped at 10:41:07 (14 s) | last, dimmed | *Test now* |
| 12 | `undecoded` pictures come, none decoded for 2 s | Not decoded | Pictures arrive, but cannot be decoded since 10:41:07 | last | the next rung, by itself |
| 13 | `filler` the recorder says its camera is gone | Camera gone | NVR-1 says this camera is gone since 10:38. What you see is the recorder's own picture | dimmed | *Open the recorder* |
| 14 | `connecting` | … | Connecting · Signed in · Waiting for a whole picture (it sends one every 4 s) | last, dimmed | – |
| 15 | `hesitates` 1.5 to 5 s without a picture | 2 s old | – | as it is | – |
| 16 | `late` | 6 s behind | The way to here is slow | as it is | *Light picture* · *Why?* |
| 17 | `still` on purpose | Still 4 s old | A still every 5 s | as it is | – |
| 18 | `recorded` playing | Recorded 10:31:12 | from NVR-1 · 2× | double frame | *Back to live* |
| 19 | `held` | Held 10:31:12.480 | picture 12 of 25 · Live goes on behind it | double frame | *Back to live* |
| 20 | `nothing_recorded` | Nothing recorded | 10:28 to 10:33: nothing recorded. NVR-1 was asked at 10:44 | none | *To the next recording* |
| 21 | `not_told` | Could not ask | NVR-1 did not answer at 10:44. Whether there is a recording is not known | none | *Ask again* |
| 22 | `covered` | Covered | Pictures are covered on this screen | none | *Show again* |
| 23 | `live` | Live | only what law 6 asks for | as it is | – |

`covered` takes the picture away in every state and leaves the word. A clock
that is off by 2 s or more is a mark beside the state: "camera clock 47 min
behind". The lines are constants in `ui/src/pages/cameras/words.ts` with a test
for each; a builder invents no others.

**How live is measured**, without trusting any clock: the worker knows, on one
monotonic clock, when a record arrived, was decoded and was painted. The
interval is the median of the last 20 pictures by the stream's own clock.
*Behind* is arrival here minus arrival at Nocturne, minus the smallest such
difference in ten minutes, plus the round trip. What happens between the lens
and Nocturne is added only if the camera's clock was compared that day; else
*Why?* says "between the camera and Nocturne: not known". Beside the word four
small dots move on once a second while pictures are painted; the worker paints
them itself, so they cannot move over a picture that stands still.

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
there. A source keeps the newest whole picture and all after it (15 s or 8 MB
at most), so whoever comes second sees a picture in the time of one decode. The
next page of a wall and the next step of a tour are opened 3 s early.

**What it costs is said before**: "This view takes 42 Mbit/s, 31 of them over
SW-CORE Gi1/0/8, a 100 Mbit/s port"; above 60 % of an uplink it asks first.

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
lock is touched. The camera is asked directly where that works; else its
recorder's channel, and the tile says "through NVR-1". While a picture comes
through a recorder, that channel's state is read every 30 s, because a recorder
sends a moving grey picture for a camera that is gone.

### The media channel (contract)

*One RPC surface; the channel carries the media of a stream that an RPC opened
and authorised; nothing can be asked for through it.*

| | |
|---|---|
| **Open** | `cameras.view.open {}` → `{view_id, ticket, expires_at}`: 128 random bits, bound to the caller, good for one attachment within 30 s, never logged. One view a window |
| **Say what** | `cameras.view.set {view_id, tiles: [Tile]}`: the whole list each time, idempotent. Here rights are asked, the watch log is written, sources are opened and closed |
| **Attach, server** | `GET /api/media?ticket=…&token=…`, one WebSocket with the checks of `/api/events` (Host, Origin, token). The page sends every 250 ms eight bytes, how much it has taken; any other message closes it |
| **Attach, desktop** | the page's worker fetches `nocturne-media://localhost/<ticket>/<n>` (Windows `http://nocturne-media.localhost/…`), n = 0, 1, 2 …: everything waiting, 4 MB at most, or after 5 s nothing. The same n repeats the same bytes, any other n ends the view. Between two answers 0 ms up to 8 tiles, 15 ms up to 16, 33 ms above |
| **Close** | `cameras.view.close`; the end of the session, right or visit it stands on; 30 s without a page |

```ts
Tile { track: int, device_id, channel, quality: 'auto'|'full'|'light'|'third'|'stills', sound: bool, paused: bool, width: px, reason? }
// a record, little endian: u32 length of what follows · u8 kind · u8 flags · u16 track · f64 stream time µs · f64 arrived (live) or filmed (back) µs since 1970 · body
// kind 1 description, 2 whole picture, 3 other picture, 4 sound, 5 notice, 6 end · flags 1 decode, do not show; 2 something is missing before this; 4 last of the catching up; 8 camera time not known
Description { epoch, media: 'video'|'audio', codec: "avc1.64001E", description?: base64, width?, height?, fps?, rate?, channels?, source: 'full'|'light'|'third'|'still'|'back' }
Notice { code: 'alive'|'dropped'|'stopped'|'resumed'|'reconnecting'|'refused'|'reordered', pictures?, since?, try?, in_ms?, why? }
```

* An unknown or used ticket is answered with 404 and nothing else. The desktop's
  own scheme is not covered by Tauri's permissions, so the ticket is the only
  gate, and `spec-desktop.md` says so; its content policy gains this one
  address in `connect-src`.
* **A slow viewer hurts nobody**: its queue holds one second or 4 MB, then it
  jumps to the next whole picture and says "caught up, 1.4 s left out". Under
  way and not yet acknowledged is half a second at most (64 KB at least).
* `alive` after 5 s without anything; after 12 s the page calls the connection
  dead, which is state 2 and not the camera's fault.
* **Every track holds a lease** on `cameras.watch` where the camera stands;
  when it ends, that track ends with state 3 and the others go on.
* Speaking has a ticket of its own, up only: 20 ms of 16-bit sound at 8 kHz a
  message, 60 s without the button at most.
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
stream's own description. Test vectors, before and after:
`6764001eac2c6a82c0f69b828082a0000003002000000303d08000` →
`6764001eac2c6a82c0f69b828082a0000003002000000303d1b41108d4` and
`674d001ee5405017fca8` → `674d001ee5405017fcb00da08846a0`. A clip keeps the
film untouched.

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
the light picture to H.264 …*: a change, for one camera or for all that need
it, with what it costs in Mbit/s and in days of recording. *Another player*: a
playlist file with a one-time address **of Nocturne**, never the camera's, good
for one start within 60 s. **Settings → Video on this computer** shows what a
self-test of real pictures found, codec by codec, with how many at once; what a
browser claims is not believed.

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
  silence from "no sound in this stream". It is off for everybody where a
  building does not allow listening, which is the default.
* **Speaking**: the button is held; the first time it says "People there will
  hear you". Over plain HTTP a browser gives no microphone, and the button says
  so. Who spoke, where and how long is audited, never what.
* **Steering.** A move is sent for two seconds and renewed every second while
  the key is down; when renewal stops, for whatever reason, *stop* is sent
  twice, 200 ms apart. For a make that goes on until told (`stops_itself:
  false`) the move is written down before it is sent and stopped at the next
  start if Nocturne died in between. If no stop is confirmed in 3 s: "It may
  still be moving: it does not answer". One hand at a time: whoever moves holds
  the lens until 5 s after the last command; others see "R. is steering" and
  *Ask for it*, or *Take it* with the right to arrange. One command under way,
  none queued.
* **Home**: a preset, after how many minutes without a hand it returns, and an
  hour at which it returns in any case. It is a *go to* sent by Nocturne while
  it runs; whoever looks is asked first.
* **Lamp, siren, wiper, relay**: confirmed or held each time, 60 s at most,
  then off; never by the assistant; by a rule only as "Rules" says. A door is
  never opened by a rule.
* A preset saved, renamed or removed is configuration and a change. The motor
  focus stays where it was put; it is *use* all the same, because it is done
  standing at the picture, and the position before is audited.

## Looking back, keeping, handing out

There is no other player. The live tile is taken and led back: `R` the last 30
seconds once more, `J` and `L` ten seconds, typed `-10`, `10:31`, `yesterday
14:30`; `Shift+R` takes the whole wall to the same moment; `Esc` is live again.

**Where the film comes from**, tried in this order and always named on the
tile: the kept group in memory (30 s) → a clip on this machine → the recorder,
or the first of several that has the moment → the card in the camera. If none
has it the two nearest recordings are offered with their times; it never jumps
by itself.

| Source | Way | Whose clock is asked | Speed |
|---|---|---|---|
| memory, clips | file here | ours | 1/8 to 16, picture by picture |
| the standard | RTSP replay, `Range: clock=`, `Rate-Control: no` | UTC | as fast as it sends |
| by address (`streams.playback` of the profile) | a new address for each jump | what `clock:` says: the device's local time on one make, UTC on another | 1 until measured; faster from fetched pieces |
| a file of the recorder | its list, then the file (`.dav` by our own reader) | as the list says | 1/8 to 16 |

* **Never in the recorder's way.** One film and one copy at a time from one
  recorder, unless its profile and its own answer allow more; a jump ends the
  old one first; 60 s without a look closes it. For a whole wall each tile
  first gets one picture of that moment, one after the other, marked *Held*;
  the selected tile plays. Where a source plays at life speed only, the next
  five minutes are fetched as a file meanwhile and kept 48 h.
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
* **Keeping** (`K`): begins with what is in memory and runs until `K` again, or
  10 minutes. Plain MP4 in the camera's own coding, written so that a crash
  costs the last second at most; a gap over 30 s or a new size begins a new
  part. Beside it the facts: camera, serial number, place *then*, both clocks,
  gaps, who, why, SHA-256. The folder has a limit (20 GB, and 5 GB stay free);
  if nothing can go, nothing new is kept and that is an alarm.
* **A stretch that must not be lost**: "Keep 10:28 to 10:36 until 4 August"
  copies it now; where a make documents a lock on the recorder, that is
  offered as a change. On the date it asks once.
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

## What happened: events, alarms, rules

* **Two kinds, two homes.** *Something happened in the picture* (movement, a
  person, a line crossed): `camera_event`, many a day, on the time line and,
  if a rule or a person asks, in the inbox. *Something is wrong* (dark, not
  recorded, login refused, disk bad, clock off): `alerts.raise` with a
  `dedup_key`, like every other trouble; the monitor decides who is told, how
  loud and when. Nothing is told twice.
* **Listening**: one subscription a device, only while a rule, an inbox or an
  open page needs it, by the maker's event stream or the standard's pull point.
  Nothing listens on a port here. Each event keeps when it arrived and what the
  camera's clock said. A stream without its heartbeat for 20 s is opened anew,
  and the gap is stored: "no movement" and "nobody listened" differ on the
  line. A camera that sent 40 to 200 a day and none for 24 h is a finding, not
  an alarm.
* **One cause, one alarm**: a camera behind a dead switch, box or link raises
  nothing of its own. The alert carries number and name, building, port, since
  when, recorded until when, what changed there in the last day, the next step.
  The last picture goes along only where the channel is allowed to have it (off
  by default: a chat group is not a control room).
* **Rules** are one sentence of lists: *When* a person is seen by Gate 3 *while*
  Night *then* show it in the alarm tile, keep a clip from 10 s before to 30 s
  after, go to preset "Gate", *at most* once in 2 minutes a camera. A siren or a
  relay needs the author's right to steer, a tick "this makes noise", 30 s at
  most, and stands on the list *What runs by itself*. No rule changes a setting.
  *Try it on last week* answers "would have rung 14 times" from stored events;
  *Try it now* does each action once with the word test. Where a rule needs the
  camera's own detection and it is off, the change is drafted.
* **Armed**: named states (Open, Night, Closed), a week, holidays, sunset by
  position, for each building; by hand with an end, seen in the status bar.
* **On the wall** an alarm has its own tile; the tiles a person looks at are not
  touched. "Only what moves, rings or is broken": a view that fills itself, 16
  tiles at most, each stays 20 s after its reason ended.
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
the report, the assistant and last month's case all say the same.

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
| 10 picture | does a whole picture come, can it be shown here, does the next one differ? | its light stream | `stopped`, `cannot_show`, `losing_pictures`, `one_colour` |
| 11 clock | how far from ours? | the camera, without a login | `wrong_clock` |
| 12 recording | does the recorder have it now, is the newest film fresh, disks? | the recorder | `recorder_old_password`, `recorder_old_address`, `not_recorded`, `disk`, `hole_since` |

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
| answer | wrong login | "NVR-1 still uses an old password for it; nothing is recorded since …" |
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
Remedy { do, label, costs: string, who_feels: [device_id], change?: Draft /* for cameras.change or ports.change */, method?, params? }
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

### What helps

Each verdict brings its remedies, cheapest first, with what each costs and who
else feels it. What cannot work is one sentence below them.

| Remedy | Offered when | Is | It worked when |
|---|---|---|---|
| Wait | it is starting, about 55 s | – | it answers |
| Try the login again | refused, not locked: one of n tries | use | signed in |
| Take in its new address | same serial number and MAC elsewhere | an edit here | it answers there |
| Give it its address back | at the factory address, same serial number | change | same serial number at the right address |
| Restart the camera | it answers and takes a login, but the picture or a service is broken | change | its running time went back, a new picture |
| Port off and on | read switch, exact port, it gives power, the camera does not answer | change to the **switch** | link, watts, answer, picture |
| The box's power off and on | the box is fed by a port or a socket that can be switched; everybody behind it is named first | change to that switch or socket | all are back, counted |
| Open the port again | shut by hand or stopped by the switch, with who and when | change to the switch | link |
| Free watts | power refused | change to the switch | power is given |
| Tell the recorder | it holds an old address or password | change to the recorder, or a step for a person | the recorder has it and the newest film is fresh |
| Set the clock | wrong clock | change | read again |
| Somebody goes | everything else | the visit sheet | the camera answers |

**Never offered**: a restart at a port of an unmanaged switch; switching the
port *above* a box that has its own supply (it cuts everybody behind it off and
restarts nobody); anything but waiting on a locked camera; a factory reset.

* **A restart is one dialog**, and the dialog is the plan: "Restart Camera 14,
  Gate 3? About 55 s without picture; NVR-1 will have a hole of about a minute.
  It is the only camera on the gate. Afterwards: same serial number, new
  picture, recording again. [Restart now] [Tonight at 02:00]". Planned, hashed,
  approved by that press, sent, proven, written down: no side door.
* **A standing permission** ("if it hangs, switch its port once") is one
  approved plan for one port of one read switch, by somebody who may approve,
  for 30 days at most. It runs only when the port is exact, one MAC was ever
  seen there, the camera is silent for five minutes, the port carries no
  traffic and gives power, nothing around it is silent and no window is open;
  at most twice a day, then it stops and raises an alarm. Off by default,
  listed on one page with all it did, never for *hands off*.
* **The visit sheet**: what is broken and why it is believed; building, floor,
  closet, box, port, photo; what to bring; what to try, in order; what Nocturne
  will see at once when it worked. Several in one building are one sheet in
  walking order, a ticket of Places where there are tickets.

### Watched all day

| Asked | How often | Of 200 cameras |
|---|---|---|
| does it answer | 60 s, by the monitor | 3.3 a second |
| what the recorder says of all channels, disks | 1 min; 5 min | one question a recorder |
| clocks | 1 h, without a login where it can | 3 a minute |
| a whole picture (`picture_proof`) | nightly; one, not kept | 200 a night |
| readings, settings copy | 12 h; nightly | 1 at a time a device |
| switch tables, ports, power | as Places and the monitor do | – |

**Is it recorded?** Every night, camera by camera: recorded without a hole ·
with holes, each with the network's story · nothing · could not ask. It also
opens five seconds of each and counts whole pictures, because a list of files
is not yet film. In the morning one line: "38 of 40 recorded yesterday without
a hole; 22 has a hole 03:10 to 03:14 (SW-CORE restarted); 31: NVR-2 could not be
asked." How far back each recorder reaches is read once a night, against the
days that were promised, with the trend: "NVR-1: 22 days, promised 30; it was 31
in March". The hour that vanishes next stands on the line, and a mark, a case or
a stretch in its way warns three days ahead.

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

The class stands beside each request in the profile and three purposes of
`connect::api` enforce it. A test sends every request of every shipped file
through the two wrong doors and expects a refusal with the request's name.

### A typed change (contract, in `nocturne-changes`)

A caller names **what**, never **how**: no request, no maker's word, no path.

```rust
Intent::Settings { set: Vec<Set>, expect: Expect }
Intent::Operate  { operation, args, expect: Expect }          // an operation of the closed list
Set    { property, channel?, picture_set?, value }  |  { property: "login", credential_id }     // never a password, only its entry in the vault
Expect { serial?, mac? }                                      // who must answer at that address when we send
Plan  += properties: [{ property, channel?, from: Said, to, effect?, near_ok: bool }], steps: [{ n, on: device_id, text, way, proof, way_back }],
         who_feels: [{ device_id, text }], by_hand: [{ n, text, open?: url, green_when }], no_way_back?: string, needs_consent?: [{ profile, operation }]
```

`Settings` and `Operate` are shared with the other typed changes: what is common
to them and to the radio's (properties, steps, consent by operation, one typed
line for a batch, stages) is built once, by whoever comes first. A new password
is `Login {credential_id}` of `spec-completion.md`.

* **What a person reads** is a short table, property, now, then, never requests:
  "Light picture · H.265, 704×480, 25/s → **H.264**, 704×480, 12/s · the picture
  stops for some seconds". Below it, always in this order: who else feels it ·
  what cannot be taken back · what a person does by hand · the requests as they
  will be sent, folded, secrets shown as the name of the vault entry. For many
  cameras a row a camera and a column a setting, equal columns folded: "Time
  source: 192.0.2.5 on all 200".
* **Planning reads the device**, takes its limits from it, refuses with the
  property's name and what is possible, and leaves out what is already so.
* **The hash** binds device, serial number, MAC, profile with its version, the
  properties with the values read, the rendered requests, the vault entries
  with their versions, and a firmware file's SHA-256. It covers only the
  settings concerned: an hour more of running time voids nothing, a changed
  time source does. Just before sending all of it is read again; a difference
  stops this camera: "changed since the plan".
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
behind it where that has one · ○ by the open standard only · – no published
way: a step by hand, or "not on this device". D Dahua, U Uniview, H Hikvision,
O any other. Every row is read back before it counts as done; from top to
bottom it is also the order inside one plan.

| Setting | D U H O | Level | Meanwhile | Also looked at | Way back |
|---|---|---|---|---|---|
| name of the device · of the channel | ● ○ ● ○ · ● ● ○ ○ | low | – | a fresh still for the eye | old text |
| texts on the picture: name, clock · own lines | ● ● ○ ○ · ● ● – – | low | – | the same | old text and place |
| time source, zone, summer rule | ● ● ● ○ | low; a step over a minute medium | a clock that jumps leaves a hole or a double stretch in the film | the clock after a minute and after an hour | old values |
| the clock itself | ● ● ● ○ | as above | as above | within 3 s | none needed |
| brightness, contrast, sharpness, backlight | ● ● ○ ○ | low | – | before and after, side by side | old values |
| day and night · lamps · white balance, sets, mains frequency | ● ● ● ○ · ● ● – – · ● – – – | low | – | the picture after dark becomes an open point | old values |
| turned, mirrored | ● ● ○ ○ | medium | may restart | a fresh still; masks and drawn areas are listed to be looked at again | old value |
| privacy masks | ● ○ ○ ○ | medium; one removed or smaller is high | – | drawn over a fresh still, a person ticks | old rectangles |
| motion, covered · people and vehicles | ● ● ● – · ● – – – | medium | – | an event within a day | old area and numbers |
| presets | ● ○ ○ ○ | low; one overwritten is named | the dome moves | the list | the old position where the camera tells it; else none |
| full and light stream · third · smart coding | ● ● ● ○ · ● ● ● – · ● ● – – | medium | the picture stops for seconds, some restart | the stream itself has this codec, size and rate; the recorder has the channel; this computer can show it | old values, by itself if no picture comes |
| what is recorded and when | ● –, on its recorder ● – – | medium; recording less is high and *evidence* | – | the newest film an hour later | old plan |
| how long it is kept | on a Dahua recorder ●, else – | high, *evidence* when shorter | – | days in reach the next day | old number; what was erased is gone |
| cloud, phone app, UPnP, SSH, safe sign-in, ONVIF sign-in | ● – – – | medium; stricter or off is high | – | answers from here, yes or no | old value, over a way still open |
| lock after wrong tries · weekly restart | ● – ● – · ● – – – | medium | – | – | old numbers |
| accounts | ● ● – ○ | high | – | the new one signs in once | remove it; one removed comes back only with a new password |
| ports · allowed addresses | ● ○ ● ○ · ● ○ ○ ○ | high, *own path* | cut off | this computer and the recorder still get in | old values over the new way |
| **password** · the ONVIF list's own | ● ● – ○ · ● ○ ○ ○ | high, *recorded by* | – | "A password" | the same |
| **address** | ● ● ● ○ | high, *own path*, *recorded by* | cut off | "An address" | the same |
| recorder: add or remove a camera · its password there | ● – – – · – | high, *recorded by* | – | the recorder says *here*, its newest film is fresh, all other channels are as before | the old entry; needs the camera's password in the vault |
| restart | ● ● ● ○ | low for one, medium for many | dark for its start-up time | same serial number, picture, clock | not needed |
| firmware | ● ● ● ○ | critical | dark for ten minutes | "The other hard ones" | none, said before |
| defaults · factory state | ● ○ ● ○ | high · critical | dark | the settings read before are put back · it is found again as new | the copy · none |
| format a card | ● – – – | critical, *evidence* | – | empty, and recording | none |

**Protected** (`protected_hits`): admin right and typed words whatever the
level. `recorded_by`: a recorder uses the address or login being changed ("NVR-1
channel 14 will lose it", with what is done about it) · `own_path`: we may not
get in afterwards · `evidence`: recordings go, or go sooner; how much, from when
to when · `hands_off`: the camera's own mark, who wrote it and why ·
`last_admin`: nobody could administer it afterwards, which is refused.

### An address

The dangerous one: a mistake is a ladder. The same procedure for one and for two
hundred.

1. **Before**: serial number, MAC, port, present network values. The new address
   fits its network and gateway, is not twice in the batch, not in the
   inventory, not reserved (`ipam.search`), not in a router's ARP, answers no
   echo and no maker's search: "not in use as far as can be seen", with what was
   asked. It fits the network of the port the camera is on, else: "it will
   answer only when port 7 is moved to VLAN 20", offered as the next change. Can
   this computer reach it afterwards? Who has the old one written down?
2. **Order**: everything else first, the address last and alone. The exception:
   cameras that share one address get their own first, one at a time.
3. **Send** once, in one request. Silence means *unknown*, never *failed*.
4. **Look** for three minutes: at the new address, by the makers' search and the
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
   a line in the plan. The safer way stands above it: *an account of its own for
   Nocturne and for each recorder*, once for all cameras; then a new
   administrator's password locks nobody out.
2. The new one exists in the vault **before** anything is sent, typed twice or
   made inside the maker's rule (length, kinds, forbidden signs), one for all or
   one each.
3. The old one is proven with one read; refused is stop. HTTPS where the camera
   has it; where not, the plan says "readable on the wire".
4. Sent once. The new one is tried once for each way that keeps its own list
   (web, RTSP, ONVIF). A refusal there is a line, "ONVIF still has the old one",
   and no reason to try again.
5. Refused on the first way: the old one is tried once. It works: *back as
   before*. Neither works: stop, **both are kept**, "Login unknown since 14:02:
   one of two", and nothing automatic signs in there until a person decides.
6. The recorders get it in the same change where a request is published; else as
   a numbered step by hand that turns green when the recorder has the camera
   again, with how many seconds there are before its old tries lock the account.
7. Only then does the inventory point to the new entry. The old one stays 30
   days.

**Forgotten**: the page names the maker's own ways in steps (`forgot`), shows the
serial number and the date the camera believes it is, and which recorder still
gets in. No way around a password is ever tried.

### The first password

| Way | Offered |
|---|---|
| `page`, or its recorder, or the maker's tool | where the maker publishes no request for it. The plan's first step is a person's; Nocturne opens the page, watches the maker's search turn from *no password yet* to *set up*, signs in once with the entry chosen for it and does the rest by itself: "sixty cameras: once the maker's tool, once ours" |
| `printed` | where the manual prints a factory login. A person marks the boxes as new and types it; one try on each of these and nowhere else; the first thing sent is the new password. The program does not hold it |
| `request` | where the maker publishes the exchange (Hikvision). One more step of the plan |

The exchange of a make that does not publish it is not written from guesses. It
can be added to the profile when it has been recorded on a camera of one's own
and proven byte by byte.

### Many at once

* **Prepared as a table** (`cameras.setup.*`, `cameras.change`): pasted, filled
  down, patterns, undo; red cells say why; no plan while one is red. *Rehearse*
  does everything but send: reach, sign in, read, limits, recorders, addresses.
* **Every model earns its batch.** The first of each model and firmware goes
  alone; when it took the setting and shows a picture its group goes on, three,
  ten, then eight at a time. *Worked here* skips that round next time. Never two
  at once on one recorder, never two neighbours, at most a third of a building
  or box: no place is blind on both sides.
* **Consent is narrow**: a list "Uniview cameras: time, names, streams", given by
  whom and when. Opening cameras opens no switch.
* **One typed line for one operation**: `change 200 addresses`. A mixed change
  keeps the names. What has no way back is a change of its own.
* **It stops itself**: at the first *lost* or *needs a hand*; when one in ten or
  three in a row failed; when two cameras refuse one login; when a recorder stops
  answering; at the end of its window. A value a model refuses is not sent to
  the others of that model.
* **Approve by day, run at night**: `changes.apply {id, at, until}`; each camera
  is compared with its plan again just before.

**No row can half fail.** Before a byte leaves, the step stands in the journal,
`change_steps {change_id, device_id, n, on_device, state:
planned|sending|answered|unknown|proven|refused|undoing|undone|undo_failed|already,
tries, at, saw}`, committed. What happened is decided by reading the camera,
never by its answer. A write is repeated only after a read proved it had no
effect. So a row ends as exactly one of: *done* · *done, near value* ("asked
4096, it took 3072": rates and picture values only) · *already so* · *back as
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
  logins · which template · which recorder. Then **a look at the bench**: has this
  computer an address where new cameras answer (else the exact line for this
  system to add a second one, and on the desktop *Lend it*, asked first, written
  down and taken away afterwards), is the time server there, is there a lease
  server, enough watts for so many at once. Nothing blocks; each line says what
  will not work without it.
* **Six ways to tie a box to a row**, always by serial number and MAC: *next one
  plugged in* (spoken: "Camera 7, loading dock") · *the label*, scanned · *bench
  port*: port 1 is row 1, where the bench switch can be read · *any order* for
  equal models, the label says which it became · *paste* from the delivery note ·
  *by hand*. Two that appear within seconds are not guessed.
* **Nine lamps** for each row, and one sentence with one button, the next thing:

| Lamp | Green when | Amber when |
|---|---|---|
| Seen | the box announced itself or answered | not for ten minutes; another model than planned |
| Password | it says it has one, or a login works | *no password yet: three ways* |
| Login | the set-up login worked, once | refused: another, or wait until 10:42 |
| Address | the right box answers at the wanted one | it *says* so on the bench; to be proven on site |
| Name | device, picture and channel read back | a character it does not take |
| Settings | nothing differs from the template but named exceptions | "2 values it does not have" |
| Place | seen behind the planned switch, or written | elsewhere; swapped with row 9; port to be named |
| Recorder | the recorder says *here* and holds film of the last ten minutes | channel taken; wrong login there; records nothing |
| Checked | a person looked and said it shows what it should | – |

* **On site**, as each camera is plugged in: said aloud and on every screen, its
  place compared with the plan, its recorder looked at; on the phone its
  picture, a sharpness bar with the best value reached, what it should see, and
  one large **Looks right**, which keeps today's still as its reference.
* **Closing** asks for what is left and writes one report: rows, pictures,
  serial numbers, MACs, places, addresses, who did what. Labels and the sheet for
  the electrician print from it; no password is on either.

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

* **Firmware**: the maker's file from a person's disk, kept by SHA-256 with its
  note; model and region compared with the camera's own words, and "the camera
  will refuse a wrong one, or not" said; one of each model first, then ten
  minutes of watching; never two on one box, never while its recorder copies;
  settings compared before and after. Way back: *none*, above the button.
* **Recorder**: *join* is a table camera → recorder → free channel, with an
  account of the recorder's own in the camera; proven in three steps: all other
  channels as before, the new one *here* within two minutes, film ten minutes
  later. *Leave* says whether anybody else records it. *Move* joins there, proves
  film there, and only then leaves here; looking back goes on asking the old
  recorder for the old days. Where a make publishes no request the page is one
  click away, the login prepared, the order given, and the same three proofs.
* **What does it cost?** (`cameras.cost`, on every plan that touches streams or
  recording, and as a page): Mbit/s for each uplink, days of recording before and
  after, disk for so many cameras and days, watts by day and night. Measured
  rates where there are any, else the set ones, and it says which.

## Methods, events, settings (contract)

A list takes `limit` (200, at most 1,000) and `cursor` and answers `{rows,
total, next?, reading?, left_out?}`: `reading` names the sources that were not
reached and since when, `left_out` what this person may not see. A `job_id`
belongs to `jobs.*`; one row a device, at most eight at a time, one at a time a
recorder. Times are ms. Unknown is `null` with a word beside it, never 0. **R**
is the right of `spec-people.md` (`watch`, `back`, `copy`, `steer` stand for
`cameras.watch` and so on); a `*` puts the method on the assistant's list, `?`
only after it has asked the person, everything else is on its "never" list.
**Reach** as there. **D**: delivery. Until People is there everybody at this
computer, or with the server's token, may do all of it.

```ts
Row { device_id, name, number?, kind, state, maker?, model?, address?, looks_at?, channels: int, tags, sees?, hands_off?: bool, through?,
    word /* "The sentence" */, since?, sentence: string, tone,
    lamps: { network: Lamp, login: Lamp, picture: Lamp, recorded: Lamp },
    where: { line, word, exact: bool, building?: { ref?, name, sure }, floor?, switch?: { device_id, name, port? }, box?: { device_id, name, port? }, at?, offers?: [Offer] },
    recorders?: [{ recorder_id, name, channel, state }], still?: { channel, at }, clock_off_ms?, differs?: int }
Lamp { tone: 'ok'|'warn'|'bad'|'unknown'|'behind', word, at?, why? }          // 'behind': it lies behind an earlier broken lamp
LoginState { device_id, credential_id, way, word, at, tries_left?, locked_until?, lock_from }
View { id, name, shared, rev, layout: "1"|"4"|"6"|"8"|"9"|"16"|"25"|"36"|"64"|{cols, rows, areas}, tiles: [{ at, lens?, does?: 'alarm'|'fills_itself', quality?, cut?: [x, y, w, h], turn? }], tour?: { every_s, pages: [view_id | tiles] }, start?: bool }
Span { from, to, kinds: ['always'|'motion'|'alarm'|'by_hand'|string] }
```

| Method | Parameters → result | R | Reach | D |
|---|---|---|---|---|
| `cameras.list` | `{q?, place?, on? /* switch, box, recorder */, kind?, state?, word?, lamp?, maker?, tag?, moved_since?, ids?, sort?}` → rows of Row | see* | narrow | 8 |
| `cameras.get` | `{device_id}` → `{camera, row, identity, where /* Places' own */, names: {device?, picture?, recorder?, port?}, readings: [{topic, word, at, value?}], lenses: [{channel, name?, streams: [{stream, codec?, width?, height?, fps?, kbps?}], can: [use]}], logins: [LoginState], clock?: {off_ms, uncertain_ms, at}, page?: {url, needs?}, profile: {id, name, maturity, worked_here: [{what, model, firmware, count, first_at, change_id}]}, may: [right]}` | see* | thing | 8 |
| `cameras.save` | `{rows: [{device_id, rev, set}], title?}` → `{step, rows: [{device_id, rev}], conflicts: [{device_id, field, now, by}]}`; `set` takes the written fields only | arrange | thing | 8 |
| `cameras.undo` | `{step}` → a new step | arrange | thing | 8 |
| `cameras.add` | `{things?: [ref], channels?: [{recorder_id, channel}], rows?: [{name, address?, stream?, maker?, model?, number?, building?, hangs_on?, credential_id?}], credential_id?, site?, dry_run?}` → `{job_id}`, its result `{added, joined: [{device_id, by}], refused: [{row, field?, why}]}`; with `dry_run` that at once | arrange | whole | 8 |
| `cameras.import.read` | `{file_id? \| text?, columns?}` → `{columns: [{heading, field?, sure}], rows, problems, passwords: int}`: passwords in a file are dropped unless the person ticks *put them into the vault* | arrange, logins | whole | 8 |
| `cameras.sign_in` | `{device_ids, credential_id, for: 'everyday'\|'changes'\|'onvif', reason?}` → `{job_id}`; per device `{word: 'took_it'\|'refused'\|'locked'\|'not_tried', why?, tries_left?}`: one try each, and the entry is set where it took it | logins | thing | 8 |
| `logins.state`, `logins.forget` | `{device_ids?}` → [LoginState and `who_else: [{from, device_id?, since}]`]; `{device_id}` | see*, logins | narrow, thing | 6 |
| `cameras.read` | `{device_ids, topics?}` → `{job_id}` | ask* | thing | 8 |
| `cameras.still` | `{device_id, channel?, from: 'last'\|'now', width?, reason?}` → `{type, data, at, by: 'camera'\|'recorder'\|'stream', width, height}` | watch | thing | 8 |
| `cameras.holding` | `{device_id}` → `{word, at, users: [{name, from, device_id?, with?, since?}]}` | ask* | thing | 8 |
| `cameras.words` | → `{properties: [{name, per_channel, per_set, fields: [{name, kind: 'text'\|'bool'\|'number'\|'choice'\|'time'\|'area'\|'week', unit?, min?, max?, choices?}], says}], operations, uses, events, states, makers: [{profile, has: [property\|operation]}]}`: forms, help and search are built from it | see* | any | 8 |
| `cameras.summary` | `{in?}` → `{total, words: {<word>: n}, lamps, coverage: {text, groups: [{word, count, refs, near?, fix: [Offer]}]}, needs_a_look}` | see* | narrow | 9 |
| `cameras.open_points` | `{in?}` → `[{what, count, refs, text, fix: [Offer]}]` | see* | narrow | 9 |
| `cameras.names`, `.names.propose` | `{in?}` → `[{device_id, here, device?, channel?, picture?, recorder?, port?, differs}]`; `{device_ids, pattern, start?}` → `[{device_id, name, number?, problem?}]`, nothing saved | see*, arrange* | narrow, thing | 9 |
| `cameras.recorders` | → `[{device_id, name, word, channels: {used, of}, disks: [{name, state, total_gb, used_gb}], reach?: {days, promised?}, load?: {kbps, limit?}, clock_off_ms?, at}]` | see* | narrow | 9 |
| `cameras.channels`, `.match` | `{recorder_id}` → `[{channel, name?, state: 'here'\|'gone'\|'nothing'\|'not_told', why?, device_id?, address?, mac?, serial?, maker?, model?, own_socket, socket?, newest_at?, joined_by?}]`; `{recorder_id, channel, device_id\|null, socket?}` | see*, arrange | thing | 9 |
| `cameras.attachments` | `{recorder_ids?}` → `[{recorder_id, channel, own_socket, socket?, name?, mac?, id?}]` | see | narrow | 9 |
| `cameras.history` | `{device_id, since?}` → `[{at, kind: 'moved'\|'box'\|'change'\|'state'\|'edit'\|'film'\|'note', text, by?, refs?}]` | see* | thing | 9 |
| `cameras.watchable` | `{place?, q?, ids?}` → `[{device_id, channel, number?, name, also?, place? /* words */, word, since?, line}]`: for walls and guards, **no** address, MAC, serial, switch or port in it | watch | narrow | 10 |
| `cameras.view.open`, `.set`, `.close` | "The media channel"; `.set` → `{tiles: [{track, state, why?, stream}], refused: [{track, why}]}` | watch | own, a lease a track | 10 |
| `cameras.streams` | `{ids?}` → `[{device_id, channel, stream, state, since, why?, viewers, codec?, width?, height?, fps?, kbps?, way: 'direct'\|'recorder', lost, late_ms}]` | see* | narrow | 10 |
| `cameras.why` | `{view_id, track}` → `{sentence, figures: [{what, value, unit, measured_at}]}` | watch | own | 10 |
| `cameras.player` | `{device_id, channel, stream}` → `{file, text, expires_at}` | watch | thing | 10 |
| `cameras.test` | `{device_id}` → Verdict within 10 s; `{device_ids}` → `{job_id}` | ask* | thing | 13 |
| `cameras.tests`, `.test_note` | `{device_id}` → `{cases: [Verdict and {id, fixed_by?}], witnesses}`; `{case, fixed_by, text?}` | see*, field | thing | 13 |
| `cameras.health` | `{in?}` → `[{cause, share?, line, refs, since, tries}]`, one row a cause | see* | narrow | 13 |
| `cameras.clocks` | `{ids?}` → `[{device_id, off_ms, uncertain_ms, at, zone_min?, summer?, source?, agrees}]` | see* | narrow | 13 |
| `cameras.visit_sheet` | `{device_ids}` → `{rows, html}` in walking order | see | thing | 13 |
| `cameras.settings.get` | `{device_id, now?}` → `{at, values: [{property, channel?, set?, word, value?, limits?, way?: 'maker'\|'standard'\|'by_hand', way_back?, house?: {value, agrees}}]}` | read*; `now` also ask | thing | 15 |
| `cameras.settings.compare`, `.find` | `{a: {device_id, version?}, b: …}` → `[{property, channel?, a, b}]`; `{property, field?, is? \| not? \| between? \| unknown?}` → `{rows, not_read: [{device_id, why}]}` | read* | thing, narrow | 15 |
| `cameras.change` | `{title, targets: [{device_id, set?: [Set], do?: [{operation, args}]}], ticket?, rehearse?}` → `{change_id?, rows: [{device_id, ok, problems: [{property?, why}]}], by_hand}`: a drafted, planned change; never approved here | propose? | thing | 15 |
| `cameras.cost` | `{targets? \| need?: {cameras, stream, days, …}}` → `{uplinks: [{port, now, then, limit?, basis}], recorders: [{recorder_id, days_now, days_then, basis}], watts?, sentence}` | see* | thing | 15 |
| `cameras.views.list`, `.get`, `.save`, `.remove`, `.made` | `.made {of: ref}` → the ready view of a place, switch, box, port or recorder | watch; a shared one arrange | narrow, own | 16 |
| `cameras.recorded` | `{lenses ≤ 16, from, to, again?}` → `[{lens, source: {kind, recorder_id?, name}, word: 'recorded'\|'nothing'\|'could_not_ask'\|'not_asked', why?, asked_at, spans: [Span], clock: {off_ms, uncertain_ms, of_day}}]` | back* | thing | 17 |
| `cameras.back.open`, `.move`, `.thumbs`, `.close` | `{view_id, lenses: [{track, device_id, channel}], at, source?}` → `{back_id, sources}`; `{back_id, at? \| speed? \| step? \| hold?}`; `{back_id, lens, times ≤ 60}`: pictures come through the view | back | own, a lease | 17 |
| `cameras.motion` | `{lens, from, to, box}` → `{job_id}`: by the recorder where it can; else whole pictures for the window to compare, and it says how closely it looked | back | thing | 17 |
| `cameras.stream.keep` | `{seconds 0–120}` for the caller's views | watch | own | 17 |
| `cameras.clips.start`, `.stop`, `.list`, `.get`, `.save`, `.remove` | `.start {device_id, channel, before_s ≤ 30, reason?}` → `{clip_id}`; `.save {clip_id, note?, pinned?, until?}` | the first two watch, else back | thing | 17 |
| `cameras.marks.*`, `cameras.cases.*` | `list, save, remove`; `list, get, save, add, close, remove` | back; copy, `.add` watch | thing | 17 |
| `cameras.copy.plan`, `.start`, `.list`, `.cancel`, `.fetch` | `{lenses, from, to, with: ['mp4'\|'original'\|'stills'], for_whom, why, case_id?}` → `{copy_id, size, about: bool, minutes?, holes, clocks, problems}`; the files leave through `files.get` | copy | thing, own | 17 |
| `cameras.disk` | → what is kept here, how old, how large, what goes next | see* | any | 17 |
| `cameras.watched` | `{device_id?, who?, from, to}`; one's own lines are open to everybody | audit | narrow | 17 |
| `cameras.setup.list`, `.get`, `.save`, `.close` | SetupList | arrange | thing | 18 |
| `cameras.setup.paste`, `.row`, `.next`, `.check`, `.draft`, `.looks_right` | `{id, text, columns?, dry_run}`; `{id, row_id, rev, set \| tie: {ref, how} \| untie \| leave_out: {why}}`; `{id, row_id?}`; `{id}` → the look at the bench; `{id, row_ids?}` → `{change_id, left_out}`; `{device_id, still_at, ok, note?}` | arrange; ask; propose; field | thing | 18 |
| `cameras.templates.list`, `.save`, `.remove`, `.from` | `.from {device_ids}` → what they have in common | see*, arrange | any, whole | 18 |
| `cameras.replace` | `{old: device_id, ref, dry_run?}` → `{change_id?, carried, not_carried: [{what, why}]}` | propose? | thing | 18 |
| `cameras.lend_address` | `{interface, address, prefix, on}`: a second address of this computer, desktop only, written down first, taken away with the list or at the next start | manage | any | 18 |
| `cameras.night`, `.night.run`, `cameras.reach` | `{day?, in?}` → `{text, rows: [{lens, word: 'whole'\|'holes'\|'nothing'\|'could_not_ask', holes: [{from, to, story?}], played?}]}`; `{recorder_ids?}` → `[{recorder_id, channel, oldest_at, days, promised?, a_month_ago?, next_lost_at}]` | see*, ask, see* | narrow | 19 |
| `cameras.events.list` | `{lenses, kinds?, from, to}` → `{rows: [{id, lens, kind, from, to?, camera_at?, more?, still?}], gaps: [{from, to, why}]}` | back | narrow | 20 |
| `cameras.inbox.list`, `.act` | `{state?, in?}`; `{ids, do: 'take'\|'pass'\|'done'\|'false_alarm'\|'note'\|'quiet', to?, text?, until?}` | watch | narrow | 20 |
| `cameras.rules.list`, `.save`, `.remove`, `.rehearse`, `.try` | `.rehearse {rule, days}` → `{times, by_hour, stills}` | see*, arrange | narrow, thing | 20 |
| `cameras.arming.get`, `.set`, `.save` | `.set {place, state, until?}` | watch, shift, arrange | narrow | 20 |
| `cameras.wrong_here` | `{view_id, text?}` → `{case_id}` | watch | own | 20 |
| `cameras.ptz.get`, `.move`, `.stop`, `.goto`, `.point`, `.focus`, `.take`, `.release` | `{lens}` → `{held_by?, presets, can, position?, home?}`; `{lens, pan, tilt, zoom}` −1 to 1, two seconds each; `{lens, x, y, w?, h?}`; `{lens, by? \| auto? \| back?}` | steer | thing, a lease | 21 |
| `cameras.use` | `{lens, what: 'lamp'\|'siren'\|'wiper'\|'relay', on, for_s ≤ 60, reason?, confirmed: true}` | steer | thing | 21 |
| `cameras.talk.open`, `.close` | `{lens}` → `{talk_id, ticket}` | steer | own | 21 |
| `cameras.firmware.list`, `.add`, `.remove` | files on this machine, by hash, with what they fit | see*, arrange | any, whole | 22 |
| `cameras.house.list`, `.save`, `.remove`, `.differences`, `.excuse` | `.differences {in?}` → `[{rule, count, refs, fix}]` | read*, arrange | any, whole, narrow | 22 |
| `cameras.accounts` | `{device_ids?}` → who may sign in where, as read, and logins used by many | logins | narrow | 22 |
| `cameras.sheet`, `.sheet.mark` | `{in?}` → `[{lens, reference: {at}, today: {at}, measured?}]`; `{lens, ok, note?}` | watch | narrow, thing | 22 |
| `cameras.standing.list`, `.save`, `.stop` | "What helps"; `.save` takes the id of a change approved for it | see*, approve | thing | 22 |
| `cameras.job`, `cameras.fitted` | `{id}` of a camera or a selection ≤ 20 → `[{number, name, looks_at, place, port?, photo?, done}]`; `{device_id, still_at, note?}` | see, field | thing | 23 |
| `cameras.rounds.list`, `.save`, `.start`, `.answer`, `.get` | a round of pictures to be looked at, each answered *fine* or *needs a visit* | watch | narrow, own | 23 |
| `cameras.cones` | `{place}` → `[{lens, angle, width_deg?, far_m?, basis}]` for the plan | see | thing | 24 |
| `cameras.report` | `{kind, in?, from?, to?, as: 'html'\|'csv'}` → `{job_id}` | see; read for settings; audit for *who watched* | narrow | 25 |

Called by name, each may be absent: `places.where, .coverage, .set, .apply,
.search`, `locate.hosts, .history, .host`, `unmanaged.*`, `porttest.*`,
`ports.card, .change`, `plans.get`, `topology.manual.save`,
`monitor.parents.save, .outages, .watch.start`, `alerts.raise, .clear`,
`maintenance.save`, `changes.create, .plan, .get, .apply`, `config.versions,
.get, .diff`, `ipam.next_address, .search`, `tickets.save`, `files.*`,
`reports.*`, `identity.*`, `discovery.*`.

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
| `cameras.changed` | `{device_ids ≤ 500, what: ['record'\|'state'\|'where'\|'login'\|'recorder'\|'settings'], more}`, gathered for 500 ms | see |
| `cameras.stream.changed` | `{device_id, channel, stream, state, since, why?, viewers}` | watch |
| `cameras.view.ended`, `cameras.view.changed` | `{view_id, why}`; `{id}` of a saved view | who opened it; watch |
| `cameras.test.changed` | `{device_id, word, cause?, since?}` | see |
| `cameras.setup.changed` · `cameras.setup.said` | `{id, row_ids, counts}` · `{id, text}`, what is spoken | arrange |
| `cameras.recorded.changed` · `cameras.night.done` | `{device_ids}` · `{day, text}` | see |
| `cameras.event` | `{device_id, channel, kind, phase: 'begins'\|'ends'\|'once', at}`; two a second a camera at most | watch |
| `cameras.inbox.changed` · `cameras.arming.changed` | `{ids}` · `{place?, state, until?, by}` | watch |
| `cameras.ptz.changed` | `{device_id, channel, by?, until?}` | watch |
| `cameras.clip.changed` · `cameras.copy.changed` | `{id, state, done?, of?}` | who it belongs to |
| `logins.changed` | `{device_id, way, word}` | see |
| `window.seen` (from the desktop) | `{seen}` | that window |

**Settings**, section `cameras`; those marked m need `manage`, because kept
things go away with them or people are concerned:

| Key | Default |
|---|---|
| `start_page` | `list` (or `wall`) |
| `last_picture` | not answered: off (m) |
| `knock_s` · `clock_every_min` · `recorder_every_min` · `read_every_h` · `picture_proof` | 60 · 60 · 1 · 12 · `nightly` |
| `clock_note_from_s` · `clock_alarm_from_s` | 2 · 30 |
| `wall_max_mbps` · `ring_seconds` · `letter_box` | 200 · 30 · `whole` (or `fill`, `stretch`) |
| `clips_max_gb` · `clips_free_gb` · `clip_ends_after_min` · `rule_clips_days` | 20 (m) · 5 (m) · 10 · 30 (m) |
| `pieces_hours` · `pieces_max_gb` | 48 · 20 |
| `events_keep` · `events_days` | off · 90 (m) |
| `watched_days` | 365 (m), shortening is audited |
| `reason_for` | `copy` (also `back`, `live`) (m) |
| `listen_allowed_in` | nowhere (m) |
| `viewer_name_on_picture` · `picture_in_messages` | off · off (m) |
| `days_promised` | not set; then *kept too short* cannot be said |
| `time_source` | asked once, used by templates and house rules |
| `name_pattern` | `{building} {looks_at} {number:2}` |
| `batch_stop_at` · `at_once` | 10 % · 8 (at most 16) |
| `restart_at_port` | off: whether a standing permission may exist at all (m) |

What belongs to one computer stays in its window: decoder test, smoothness,
sound device, keys, windows and monitors, *start with this wall*. Consent to
unverified writes lives with the change engine, by profile and operation.

**Audit**, by `cameras.<verb>` with a title a person reads and up to 200
devices: records and undo, taken in, logins tried and set, stills taken out,
clips, copies (files, sums, for whom, why), cases opened and looked at, steering
(one line a hold), lamp, siren, wiper, relay, talk, rules, arming, views shared,
templates, house rules and excuses, standing permissions, settings of this
section. A title names the field, never a secret.

`_onvif_device.yaml`

```yaml
id: _onvif_device                  # abstract: what the open standard gives, for every make
name: ONVIF device
kind: camera
maturity: community

api:
  schemes: [http, https]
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
  name.channel:   [{onvif: SetOSD}]
  text.clock:     [{onvif: SetOSD}]
  network.ipv4:                    # the gateway goes first when it fits the old address too, else last, from the new one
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
  # Some makes keep a second list of accounts for ONVIF. There these calls would change the wrong password and
  # report success: hence `when`.
  password:       {ways: [{onvif: SetUser, when: {onvif_accounts: same}}], way_back: old_password, then_try: [web, rtsp, onvif]}
  onvif_password: {ways: [{onvif: SetUser}], way_back: old_password, then_try: [onvif]}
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

events:     [{onvif: PullPoint}]   # we ask, nothing listens here
recordings: [{onvif: FindRecordings, clock: utc}]
limits: {streams: 3, assumed: true}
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
limits: {streams: 8, assumed: true}
```

`rtsp_camera.yaml`

```yaml
id: rtsp_camera                    # a stream address a person typed, and nothing else
name: Picture by address
kind: camera
maturity: community
detect: {identity: {speaks: rtsp, kind: [camera, encoder]}}
api:
  schemes: [http]
  ports: {http: 80, rtsp: 554}
  login: {ways: [digest], basic: ask, lock: {tries: 3, minutes: 30, locks: [account], assumed: true}}
  pace: {at_once: 1, gap_ms: 100, answer_s: 10, answer_kib: 1024}
streams:                           # the address is kept with the camera, without a login; one with a login in it is refused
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

page: {path: "/"}

values:                            # what may be put into a request, with an example; anything else is refused before it is sent
  doc:   {is: '^[A-Za-z0-9_]{1,40}$', like: Network}
  time:  {is: '^\d{4}-\d{1,2}-\d{1,2} \d{1,2}:\d{1,2}:\d{1,2}$', like: "2026-12-25 9:05:00"}
  user:  {is: '^[A-Za-z0-9_@.-]{1,31}$', like: nocturne}
  group: {is: '^(admin|user)$', like: user}
  path:  {is: '^/[A-Za-z0-9_/.\[\]@-]{1,200}$', like: "/mnt/sd/2026-12-25/001/dav/19/19.57.12-19.58.25[M][0@0][0].dav"}
  token: {is: '^\d{1,12}$', like: "08137"}

policy:                            # said a second time, on purpose: a request classed `read` must match here as well
  read_only:
    - '^GET /cgi-bin/[A-Za-z]+\.cgi\?action=(get\w+|attach\w*|findFile|findNextFile|factory\.create|close|destroy)\b'
    - '^POST /cgi-bin/api/\w+/get[A-Z]\w*$'

api:
  schemes: [https, http]
  ports: {http: 80, https: 443, rtsp: 554, maker: 37777}
  login:
    ways: [digest]                 # SHA-256 or MD5, as the device offers
    basic: ask                     # very old firmware only: the password would travel readable; a person decides
    onvif_accounts: own            # a second list on many versions
    refused: [401, 403]
    lock: {tries: 5, minutes: 5, locks: [account, address], ask: login.lock}   # the device tells its own numbers there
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
    accounts:    {get: "/cgi-bin/userManager.cgi?action=getUserInfoAll",  class: read, from: doc}
    sessions:    {get: "/cgi-bin/userManager.cgi?action=getActiveUserInfoAll", class: read, from: doc}
    recording:   {post: "/cgi-bin/api/recordManager/getStateAll", json: {}, class: read, from: doc}
    listen:      {get: "/cgi-bin/eventManager.cgi?action=attach&codes=[All]&heartbeat=5", class: read, from: doc}
    find_open:   {get: "/cgi-bin/mediaFileFind.cgi?action=factory.create", class: read, from: doc}
    find_start:  {get: "/cgi-bin/mediaFileFind.cgi?action=findFile&object={token}&condition.Channel={channel}&condition.StartTime={time:from}&condition.EndTime={time:to}", class: read, from: doc}
    find_next:   {get: "/cgi-bin/mediaFileFind.cgi?action=findNextFile&object={token}&count=100", class: read, from: doc}
    find_close:  {get: "/cgi-bin/mediaFileFind.cgi?action=close&object={token}", class: read, from: doc}
    upgrade_state: {get: "/cgi-bin/upgrader.cgi?action=getState",         class: read, from: doc}
    still:       {get: "/cgi-bin/snapshot.cgi?channel={channel}", class: use, answer: jpeg, from: doc}
    fetch:       {get: "/cgi-bin/RPC_Loadfile{path}", class: use, answer: file, from: doc}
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
  network:   [{request: link, map: {bps: "netInterface[0].Speed", up: "netInterface[0].ConnStatus"}, optional: true}]
  storage:   [{request: disks, rows: "list.info[*]", map: {name: Name, state: {at: State, as: {good: Success, bad: Error, starting: Initializing}}, total: "Detail[0].TotalBytes", used: "Detail[0].UsedBytes", failed: "Detail[0].IsError"}, optional: true}]
  accounts:  [{request: accounts, rows: ["user[*]", "users[*]"], map: {name: Name, group: Group}, optional: true}]
  sessions:  [{request: sessions, rows: "users[*]", map: {name: name, from: ip, with: clienttype, since: logintime}, optional: true}]
  recording: [{request: recording, rows: "state[*]", map: {index: "{*}", recording: {at: Main.State, form: bit}}, optional: true}]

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
  network.ports:      [{doc: RTSP, keys: {rtsp: RTSP.Port}, then: {cuts_off: rtsp}}]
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
  password:  {ways: [{request: password}], way_back: old_password, then_try: [web, rtsp, onvif]}
  onvif_password: {ways: [{request: onvif_password}], way_back: old_password, then_try: [onvif]}
  account_add:    {ways: [{request: account_add}], way_back: account_remove}
  account_remove: {ways: [{request: account_del}], way_back: none}        # its password is not known to us
  picture_normal: {ways: [{request: set_normal, with: {doc: [VideoColor, VideoInSharpness, VideoInBacklight, VideoInDayNight, VideoInWhiteBalance]}}], way_back: settings_copy}
  format:    {ways: [{request: format}], way_back: none}
  firmware:
    ways: [{request: upgrade}]
    watch: {request: upgrade_state, state: state.State, percent: state.Progress, good: [Succeeded], bad: [Failed, Invalid, NotEnoughMemory, Cancelled]}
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
  - {open: find_open, start: find_start, next: find_next, close: find_close, rows: "items[*]", clock: device_local, sorted: false,
     read_until: "found == 0", map: {from: StartTime, to: EndTime, kinds: "Events[*]", path: FilePath, bytes: Length}, fetch: fetch, container: dav}

limits: {streams: 6, users: 10}    # the camera's own web page says ten people at once; streams are assumed until one is refused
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
  code: {is: '^(Continuously|GotoPreset|ZoomTele|ZoomWide)$', like: GotoPreset}
  io:   {is: '^[12]$', like: "1"}
  num:  {is: '^-?\d{1,5}(\.\d{1,4})?$', like: "0.5"}

api:
  requests:
    encode_caps: {get: "/cgi-bin/encode.cgi?action=getConfigCaps&channel={channel}",     class: read, from: doc}
    video_caps:  {get: "/cgi-bin/devVideoInput.cgi?action=getCaps&channel={channel}",    class: read, from: doc}
    lens:        {get: "/cgi-bin/devVideoInput.cgi?action=getFocusStatus&channel={channel}", class: read, from: doc}
    can_move:    {get: "/cgi-bin/ptz.cgi?action=getCurrentProtocolCaps&channel={channel}", class: read, from: doc}
    presets:     {get: "/cgi-bin/ptz.cgi?action=getPresets&channel={channel}",           class: read, from: doc}
    lamp_state:  {get: "/cgi-bin/coaxialControlIO.cgi?action=getstatus&channel={channel}", class: read, from: doc}
    ptz:         {get: "/cgi-bin/ptz.cgi?action=start&channel={channel}&code={code}&arg1={num:1}&arg2={num:2}&arg3={num:3}&arg4={num:4}", class: use, from: doc}
    ptz_centre:  {get: "/cgi-bin/ptzBase.cgi?action=moveDirectly&channel={channel}&startPoint[0]={num:x1}&startPoint[1]={num:y1}&endPoint[0]={num:x2}&endPoint[1]={num:y2}", class: use, from: doc}
    focus:       {get: "/cgi-bin/devVideoInput.cgi?action=adjustFocus&channel={channel}&focus={num:focus}&zoom={num:zoom}", class: use, from: doc}
    focus_auto:  {get: "/cgi-bin/devVideoInput.cgi?action=autoFocus&channel={channel}",  class: use, from: doc}
    lamp:        {get: "/cgi-bin/coaxialControlIO.cgi?action=control&channel={channel}&info[0].Type=1&info[0].IO={io}&info[0].TriggerMode=2", class: use, from: doc}
    siren:       {get: "/cgi-bin/coaxialControlIO.cgi?action=control&channel={channel}&info[0].Type=2&info[0].IO={io}&info[0].TriggerMode=2", class: use, from: doc}
    wiper:       {get: "/cgi-bin/rainBrush.cgi?action=moveOnce&channel={channel}",       class: use, from: doc}
    preset_save: {get: "/cgi-bin/ptz.cgi?action=start&channel={channel}&code=SetPreset&arg1=0&arg2={num:preset}&arg3=0", class: change, from: doc}
    preset_del:  {get: "/cgi-bin/ptz.cgi?action=start&channel={channel}&code=ClearPreset&arg1=0&arg2={num:preset}&arg3=0", class: change, from: doc}

reads:
  video_limits:                    # one row a stream
    - {request: encode_caps, set: {stream: main},  map: {codecs: "caps.MainFormat[0].Video.CompressionTypes", sizes: "caps.MainFormat[0].Video.ResolutionTypes", kbps: "caps.MainFormat[0].Video.BitRateOptions", fps_max: "caps.MainFormat[0].Video.FPSMax"}}
    - {request: encode_caps, set: {stream: light}, map: {codecs: "caps.ExtraFormat[0].Video.CompressionTypes", sizes: "caps.ExtraFormat[0].Video.ResolutionTypes", kbps: "caps.ExtraFormat[0].Video.BitRateOptions", fps_max: "caps.ExtraFormat[0].Video.FPSMax"}, optional: true}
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
        quality: Video.Quality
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
  motion:       [{doc: MotionDetect, base: "MotionDetect[{index}]", keys: {enabled: Enable, sensitivity: "MotionDetectWindow[0].Sensitive", area: {at: "MotionDetectWindow[0].Region", form: rows_18x22}}}]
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
  goto:   [{request: ptz, code: GotoPreset, args: [0, preset, 0, 0]}]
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

api:
  requests:
    channel_list:  {get: "/cgi-bin/configManager.cgi?action=getConfig&name=RemoteDevice", class: read, from: seen, may_hold_secrets: true}
    channel_names: {get: "/cgi-bin/configManager.cgi?action=getConfig&name=ChannelTitle", class: read, from: doc}
    channel_state: {post: "/cgi-bin/api/LogicDeviceManager/getCameraState", json: {uniqueChannels: [-1]}, class: read, from: doc}
    channel_add:   {post: "/cgi-bin/LogicDeviceManager.cgi?action=addCameraByGroup", json: {group: [{DeviceInfo: {UserName: "{user}", Password: "{secret:camera}", ProtocolType: Private, Port: 37777, Address: "{host}"}, cameras: [{uniqueChannel: "{channel}"}]}]}, class: change, hide: [secret:camera], from: doc}
    channel_del:   {post: "/cgi-bin/api/LogicDeviceManager/deleteCameraByGroup", json: {group: [{uniqueChannels: ["{channel}"]}]}, class: dangerous, from: doc}
    # `getCameraAll` is left out on purpose: it answers every camera's password in clear, and the first two say what is needed

channels:                          # what the recorder says of each of its cameras: one question for all of them
  steps:
    - {request: channel_list, rows: ["uuid:System_CONFIG_NETCAMERA_INFO_[*]", "RemoteDevice[*]"], map: {index: "{*}", address: Address, serial: SerialNo, model: DeviceType, mac: {at: Mac, form: mac, nothing_when: ["", "ff:ff:ff:ff:ff:ff"]}, enabled: Enable, by: ProtocolType}}
    - {request: channel_names, rows: "ChannelTitle[*]", map: {index: "{*}", name: Name}, merge_on: index}
    - {request: channel_state, rows: "states[*]", map: {index: channel, state: connectionState, why: errorMessage}, merge_on: index, optional: true}
  states:
    here:      [Connected]
    gone:      [Unconnect, UnInited]
    trying:    [Connecting]
    nothing:   [Empty, Disable]
    asleep:    [Hibernation]
  reasons:                         # the maker's word -> ours; a new word is shown as it came
    old_password: [UserOrPwdNotValid, LoginFailure]
    unreachable:  [LoginConnectFailed, LoginConnectTimeout]
    new_camera:   [ErrorHasNotInit]
  own_network: {addresses: 10.1.1.0/24, says_port: false}    # cameras on its own PoE ports; which port is in no document

settings:
  record.keep: [{doc: StorageGroup, base: "StorageGroup[0]", keys: {overwrite: OverWrite, days: FileHoldTime}}]

operations:
  channel_add:    {ways: [{request: channel_add}], way_back: channel_remove}
  channel_remove: {ways: [{request: channel_del}], way_back: channel_add}      # its recordings stay; the plan says so
  channel_password:
    ways: []                       # no published request: the plan lists it as a step for a person, with the page to open
    by_hand: "Open the recorder's page, Camera list, edit channel {channel}, type the new password."

limits: {streams: 16, assumed: true}         # not published; a refusal teaches the real number for this device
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

page: {path: "/"}

values:
  doc:     {is: '^/[A-Za-z0-9/_.-]{1,120}$', like: /System/Time}
  command: {is: '^\d{3,4}$', like: "1026"}
  num:     {is: '^\d{1,4}$', like: "5"}
  task:    {is: '^[A-Za-z0-9]{1,64}$', like: 2b188bd214ae1e2b}
  user:    {is: '^[A-Za-z0-9_@.-]{1,31}$', like: nocturne}
  level:   {is: '^[124]$', like: "2"}                              # 0 would be an administrator: never made from here

policy:
  read_only: ['^GET /LAPI/V1\.[01]/[A-Za-z0-9/._-]+(\?[A-Za-z0-9=&.-]+)?$']        # here every GET is a read

api:
  schemes: [https, http]
  ports: {http: 80, https: 443, rtsp: 554}
  login:
    ways: [digest]
    onvif_accounts: same           # one list for the page and for ONVIF
    refused: [401]
    refused_in_answer: {Response.ResponseCode: [3], Response.StatusCode: [11, 12]}
    lock: {tries: 5, minutes: 5, locks: [account]}                 # a restart frees it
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
  secrets: ['(?i)(password|passwd|pin|secret|token|loginname)$']
  store: {read: get_thing, write: put_thing, whole: true}          # read, change, send the whole thing, read back
  requests:
    get_thing:   {get: "/LAPI/V1.0{doc}", class: read, from: doc}
    put_thing:   {put: "/LAPI/V1.0{doc}", json: "{thing}", class: change, from: doc}
    who:         {get: "/LAPI/V1.0/System/DeviceInfo",      class: read, from: doc}
    who_more:    {get: "/LAPI/V1.0/System/DeviceBasicInfo", class: read, from: doc}
    public_key:  {get: "/LAPI/V1.0/System/Security/RSA",    class: read, login: none, from: seen}
    accounts:    {get: "/LAPI/V1.1/System/Security/User",   class: read, from: seen}
    limits:      {get: "/LAPI/V1.0/Channels/{channel}/Media/Video/Capabilities", class: read, from: doc}
    live_url:    {get: "/LAPI/V1.0/Channels/{channel}/Media/Video/Streams/{num:stream}/LiveStreamURL?TransType=0&TransProtocol=0", class: read, from: doc}
    presets:     {get: "/LAPI/V1.0/Channels/{channel}/PTZ/Presets",       class: read, from: doc}
    can_move:    {get: "/LAPI/V1.0/Channels/{channel}/PTZ/Capabilities",  class: read, from: doc}
    still:       {get: "/LAPI/V1.0/Channels/{channel}/Media/Video/Streams/0/Snapshot", class: use, answer: jpeg, from: doc}
    ptz:         {put: "/LAPI/V1.0/Channels/{channel}/PTZ/PTZCtrl", json: {PTZCmd: "{command}", Para1: "{num:pan}", Para2: "{num:tilt}", Para3: 0}, class: use, from: doc}
    goto:        {put: "/LAPI/V1.0/Channels/{channel}/PTZ/Presets/{num:preset}/Goto", class: use, from: doc}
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
  video_limits: [{request: limits, rows: "StreamCapabilityList[*]", map: {stream: {at: ID, as: {main: 0, light: 1, third: 2}}, fps_max: MaxFrameRate, sizes: "ResolutionCapabilityList[*]"}}]
  accounts:     [{request: accounts, rows: "UserInfoList[*]", map: {name: UserName, level: Level}, optional: true}, {onvif: GetUsers, optional: true}]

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
        quality: VideoEncodeInfo.ImageQuality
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
    - {doc: "/Channels/{channel}/Image/Advanced/Exposure", keys: {mode: {at: WideDynamic.Mode, as: {none: 0, wdr: 1, auto: 2}}, level: WideDynamic.Level}}
    - {doc: "/Channels/{channel}/Image/Exposure", keys: {mode: {at: WideDynamic.Mode, as: {none: 0, wdr: 1, auto: 2}}, level: WideDynamic.Level}, from: seen}
  picture.daynight:
    - {doc: "/Channels/{channel}/Image/Advanced/Exposure", keys: {mode: {at: DayNight.Mode, as: {auto: 0, colour: 1, bw: 2, by_clock: 3}}, delay_s: DayNight.Time}}
    - {doc: "/Channels/{channel}/Image/Exposure", keys: {mode: {at: DayNight.Mode, as: {auto: 0, colour: 1, bw: 2, by_clock: 3}}, delay_s: DayNight.Time}, from: seen}
  picture.lamps:
    - {doc: "/Channels/{channel}/Image/LampCtrl", keys: {enabled: {at: Enabled, form: bit}, kind: {at: Type, as: {white: 1, infrared: 2, laser: 3}}, mode: {at: Mode, as: {auto: 0, soft: 1, manual: 3, always: 7}}, level: NearLevel}}
  motion:
    - steps:
        - {doc: "/Channels/{channel}/Alarm/MotionDetection/AreaType", keys: {}, with: {Type: 1}}
        - {doc: "/Channels/{channel}/Alarm/MotionDetection/Areas/Grid", keys: {enabled: {at: Enabled, form: bit}, sensitivity: Sensitivity, area: {at: Grid, form: packbits_22x18}}}
  covered:      [{doc: "/Channels/{channel}/Alarm/TamperDetection/Rule", keys: {enabled: {at: Enabled, form: bit}, sensitivity: Sensitivity}}]

operations:
  restart:  {ways: [{request: reboot}], back_within_s: 180, assumed: true, way_back: none_needed}
  password: {ways: [{request: password}], way_back: old_password, then_try: [web, rtsp, onvif]}
  account_add:    {ways: [{request: account_add}], way_back: account_remove}
  account_remove: {ways: [{request: account_del}], way_back: none}
  firmware:
    ways: [{open: upgrade_open, task: UpgradeTaskID, request: upgrade}]
    watch: {request: upgrade_state, state: Status, percent: Percent, good: [8], bad: [5, 10, 11, 12], says: {5: "it reports an error", 10: "wrong version for this model", 11: "it is busy", 12: "too slow"}}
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
  stop:    [{request: ptz, codes: {move: 2305, nearer: 769, wider: 771}}]
  goto:    [{request: goto}]
  focus:   [{request: ptz, codes: {near: 514, near_stop: 513, far: 516, far_stop: 515}}]
  lamp:    [{request: ptz, codes: {start: 2817, stop: 2818}}]
  wiper:   [{request: ptz, codes: {start: 2561, stop: 2562}}]

# events: the standard's pull point, inherited. The maker's own way posts to an address of ours and needs an open port on
# this computer; it is left out, because asking gives the same events and opens nothing.

limits: {streams: 6, users: 32}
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

api:
  channel: {asks_from: 1, tells_from: 1}
  requests:
    channel_list:  {get: "/LAPI/V1.0/Channels/System/ChannelDetailInfos", class: read, from: doc}
    channel_boxes: {get: "/LAPI/V1.0/Channels/System/DeviceInfos",        class: read, from: doc}
    disks:         {get: "/LAPI/V1.0/Storage/Containers/DetailInfos",     class: read, from: doc}
    find:          {get: "/LAPI/V1.0/Channels/{channel}/Media/Video/Streams/0/Records?Begin={epoch:from}&End={epoch:to}&Limit=100&Offset={num:offset}", class: read, from: doc}
    days:          {get: "/LAPI/V1.0/Channels/{channel}/Media/Video/Streams/0/Records/DailyDistribution?Year={num:year}&Month={num:month}", class: read, from: doc}
    camera_upgrade: {put: "/LAPI/V1.0/Channels/System/Upgrade", json: {Channels: ["{channel}"], UpgradeType: 3}, class: dangerous, from: doc}
    camera_file:   {post: "/LAPI/V1.0/Channels/System/UploadFirmware?UpgradeTaskID={task}", file: UpgradeFile, class: dangerous, from: doc}
    camera_states: {get: "/LAPI/V1.0/Channels/System/UpgradeStatuses", class: read, from: doc}

channels:
  steps:
    - {request: channel_list, rows: "DetailInfos[*]", map: {index: ID, name: Name, state: Status, why: OffReason, address: AddressInfo.Address, mac: {at: AddressInfo.MAC, form: mac}, maker: Manufacturer, model: DeviceModel, by: AccessProtocol, own_port: {at: IsPoEPort, form: bit}, power: PoEStatus}}
    - {request: channel_boxes, rows: "DeviceInfos[*]", map: {index: ID, serial: SerialNumber, firmware: FirmwareVersion}, merge_on: index, optional: true}
  states:  {here: [1], gone: [0], nothing: [2]}
  reasons: {trying: [0], fine: [1], old_password: [2], unreachable: [3], no_stream: [4, 5, 6], too_slow: [7], no_power: [10], too_much: [11], weak_password: [12]}
  power:   {good: [1], too_little: [2], overloaded: [4], needs_none: [8]}
  own_network: {addresses: 172.16.0.0/16, says_port: false}

reads:
  storage: [{request: disks, rows: "LocalHDDList[*]", map: {name: ID, state: {at: Status, as: {good: 3, unformatted: 1, asleep: 4, bad: 5}}, total_mb: TotalCapacity, free_mb: RemainCapacity, maker: Manufacturer}, optional: true}]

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
        week: {at: WeekPlan.Days, form: week_objects, day: ID, days: {mon: 1, tue: 2, wed: 3, thu: 4, fri: 5, sat: 6, sun: 7}, slots: TimeSectionInfos, from: Begin, to: End, kinds: {at: ArmingType, always: 0, motion: 1, alarm: 2, motion_and_alarm: 3, motion_or_alarm: 4}}

operations:
  camera_firmware: {ways: [{open: camera_upgrade, task: UpgradeTaskID, request: camera_file}], watch: {request: camera_states, state: Status, percent: Percent, good: [8], bad: [5, 10, 11, 12]}, takes_min: 10, way_back: none}     # for a camera only the recorder can reach
  channel_password:
    ways: []                       # the document has no request that adds, removes or edits a channel
    by_hand: "Open the recorder's page, Camera, edit channel {channel}, type the new password."

streams:
  main:     [{ask: live_url, with: {stream: 0}, at: URL}, {rtsp: "/unicast/c{channel}/s0/live"}]
  light:    [{ask: live_url, with: {stream: 1}, at: URL}, {rtsp: "/unicast/c{channel}/s1/live"}]
  playback: [{rtsp: "/c{channel}/b{from}/e{to}/replay/", clock: utc, format: epoch, speed: reopen}]

recordings:
  - {find: find, rows: "RecordInfos[*]", clock: utc, map: {from: Begin, to: End, kinds: RecordType}, days: {request: days, at: DailyStatus, as: {none: 0, event: 1, some: 2}}}

limits: {streams: 16, assumed: true}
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

page: {path: "/"}

values:
  doc:    {is: '^/[A-Za-z0-9/_-]{1,120}$', like: /System/time}
  num:    {is: '^-?\d{1,4}$', like: "25"}
  uuid:   {is: '^[0-9A-Fa-f-]{36}$', like: 6f1c2d3e-0000-4000-8000-000000000001}
  utc:    {is: '^\d{4}-\d\d-\d\dT\d\d:\d\d:\d\dZ$', like: "2026-12-25T09:30:00Z"}

policy:
  read_only: ['^GET /ISAPI/[A-Za-z0-9/_-]+$', '^POST /ISAPI/ContentMgmt/search$']

api:
  schemes: [https, http]
  ports: {http: 80, https: 443, rtsp: 554}
  login:
    ways: [digest]
    onvif_accounts: own
    refused: [401]
    tells_tries_left: {request: login_state, tries: retryLoginTime, unlock_s: unlockTime, locked: {at: lockStatus, as: {"true": lock, "false": unlock}}}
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
    get_thing:   {get: "/ISAPI{doc}", class: read, from: doc}
    put_thing:   {put: "/ISAPI{doc}", xml: "{thing}", class: change, from: doc}
    login_state: {get: "/ISAPI/Security/userCheck", class: read, login: none, from: doc}
    accounts:    {get: "/ISAPI/Security/users", class: read, from: doc}
    sessions:    {get: "/ISAPI/Security/onlineUser", class: read, from: doc}
    limits:      {get: "/ISAPI/Streaming/channels/{channel}01/capabilities", class: read, from: doc}
    disks:       {get: "/ISAPI/ContentMgmt/Storage/hdd", class: read, from: doc}
    listen:      {get: "/ISAPI/Event/notification/alertStream", class: read, from: doc}
    presets:     {get: "/ISAPI/PTZCtrl/channels/{channel}/presets", class: read, from: seen}
    find:        {post: "/ISAPI/ContentMgmt/search", xml: "<CMSearchDescription><searchID>{uuid}</searchID><trackIDList><trackID>{channel}01</trackID></trackIDList><timeSpanList><timeSpan><startTime>{utc:from}</startTime><endTime>{utc:to}</endTime></timeSpan></timeSpanList><maxResults>50</maxResults><searchResultPostion>{num:offset}</searchResultPostion></CMSearchDescription>", class: read, from: doc}
    still:       {get: "/ISAPI/Streaming/channels/{channel}01/picture", class: use, answer: jpeg, from: doc}
    key_picture: {put: "/ISAPI/Streaming/channels/{num:stream}/requestKeyFrame", class: use, from: doc}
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
  video_limits: [{request: limits, set: {stream: main}, map: {codecs: Video.videoCodecType.opt, widths: Video.videoResolutionWidth.opt, heights: Video.videoResolutionHeight.opt, fps_x100: Video.maxFrameRate.opt}}]
  storage:      [{request: disks, rows: "hdd[*]", map: {name: hddName, state: {at: status, as: {good: ok, unformatted: unformatted, bad: error, asleep: idle}}, total_mb: capacity, free_mb: freeSpace}, optional: true}]
  accounts:     [{request: accounts, rows: "User[*]", map: {name: userName, group: userLevel}, optional: true}]
  sessions:     [{request: sessions, rows: "User[*]", map: {name: userName, from: clientAddress}, optional: true}]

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
  key_picture: [{request: key_picture}]

events:
  - request: listen
    read: multipart_xml            # EventNotificationAlert, one part an event
    map: {what: eventType, state: {at: eventState, as: {start: active, stop: inactive}}, channel: channelID, at: dateTime}
    beat: {videoloss: inactive}    # sent every few seconds to say "still here"; no event
    names: {VMD: motion, tamperdetection: covered, shelteralarm: covered, videoloss: no_signal, linedetection: line, fielddetection: zone,
            regionEntrance: zone, regionExiting: zone, IO: input, diskfull: disk_full, diskerror: disk_failed, illaccess: login_refused,
            nicbroken: link_lost, ipconflict: address_twice}

recordings:
  - {find: find, rows: "matchList.searchMatchItem[*]", clock: utc, map: {from: timeSpan.startTime, to: timeSpan.endTime, path: mediaSegmentDescriptor.playbackURI}, more: {at: responseStatusStrg, is: MORE}}

limits: {streams: 6, assumed: true, users: 32}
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
  reasons: {fine: [connect], old_password: [errorUserNameOrPasswd], unreachable: [netUnreachable], address_twice: [ipAddrConflictWithIpc]}
  own_network: {says_port: false}

limits: {streams: 16, assumed: true}
```
