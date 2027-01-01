# Signing in to devices with a web page (core)

Cameras, recorders and everything else that is asked over HTTP, over the open
standard (ONVIF) or for a stream (RTSP). Not a feature crate: it is part of the
core (`crates/nocturne-app`: `stream/`, `logins/`, `certificates/`,
`change_key.rs`), because every feature that talks to such a device goes
through it. The plan it comes from is `../spec-cameras.md`, "Doors".

**What it is for.** These devices lock an account after a few wrong tries, for
half an hour or until somebody walks to them, and then the recorder is locked
out as well. A program that reads forty cameras every five minutes with a
password that was changed this morning locks forty cameras. So there is one
door, and one count behind it.

**How sure this is.** It was written from what makers publish and tried against
the test camera of `nocturne-video` and small servers of our own that lock, lie,
hang and repeat what they were told. **Nobody here has signed in to a real
camera with it.**

## The door

`stream::stream(app, &device, port, tls, lane)` is the only way to such a
device: direct, through the jump host of the device, or into the lab
(`SimConnector::stream`; no lab answers it in this build, and it says so).
Three ways in stand on it, and all sign by the same rules:

| `way` | What | Whose accounts |
|---|---|---|
| `web` | the maker's own questions, from the file of the device type | the device's |
| `onvif` | the open standard | the device's, or its own where the file says `onvif_accounts: own` |
| `rtsp` | a stream | the device's |

The ways in themselves are `pub(crate)`. What a feature asks with is
`connect::api`, which comes with S6b.

* **Lanes.** A device answers as many questions at once as its file allows, one
  where it says nothing, with 100 ms between two. A stream waits for no
  question, one place for a stream is always left for the recorder, and *stop*
  (`Lane::Now`) waits for nothing at all.
* **TLS.** Nobody signed the certificate of a camera, so no chain and no name is
  looked at: the fingerprint decides, and the device has to prove that it holds
  the key. Certificates of version 1 are read like any other. A key of less
  than 2048 bits proves nothing and is refused with that reason.
* **HTTPS first, and no falling back.** HTTP is used only after a person said so
  for this device (`logins.try {http: true}`), and is remembered then.
* **The password itself** (Basic) is never sent without a yes for this one
  device (`logins.allow`), with TLS or without. Taking the yes back takes effect
  at the next question, also on an open connection.
* **What a device says** has our own secrets taken out of it, in every spelling,
  before anybody sees it. The log holds the name of a request, never its line.
* **Nothing is sent twice by itself**, but for a question whose nonce was used
  up. That takes a second place in the count, because that it was the nonce is
  only what the device says.

## The count

One book for each device, in the database (collection `logins`): which login it
took or refused, every wrong try of ours that still counts, by what it is
recognised. No password, no hash of one and no user name. A login is known by
the number of its entry in the vault and by how often that entry was changed, so
a new password is a login nobody has tried.

1. **A place in the count is taken and written down before the signed request
   leaves**, and given back only when the device let it in or nothing was sent.
   Two visits at the same moment, a second object, a restart and a killed
   program change nothing about it. A try without an answer counts.
2. **The device counts, whatever the login and the way.** So do all entries of
   the list that are the same device: the same MAC address, or the same name
   for itself where that is one of a single device. At an address that two
   entries share, and nobody knows whether they are one device, tries count for
   both. An address and a name that leads to it are one address, and so are an
   address and the same one behind a jump host; the same one behind two jump
   hosts are two. Two cameras to which a router forwards a port each are told
   apart once each has shown a certificate of its own at a port of its own.
   Two that share an address and that nothing tells apart (in clear, and called
   alike) go on sharing their tries: the price is that a wrong login at one
   holds up a try by hand at the other for half an hour.
3. **Three tries are assumed** until the device's own number was read from it
   (`logins::lock_was_read`), whatever the manual says, and the last one before
   the lock is never sent. A device that says how many are left is believed. A
   login that works keeps one try for itself: trying another one cannot use it
   up, and a login that worked once and was refused since is such another one.
   Everything that is on its way counts as if it came back refused, a stream
   twice (its nonce may be used up), because that is what happens when somebody
   changes the password at the device in that moment. So under the assumed
   three the questions to one device go one after the other, whatever its file
   allows. One exception: a *stop* goes out at once where the login worked
   within the last minute, because a dome must stop moving.
4. **How long a try counts**: as long as the device says; else half an hour, or
   the lock time of the manual where that is longer. A lock the device speaks of
   ends when it says so, or after the time it named, a day at most.
5. **A refusal ends everything automatic with that login**, on every way in with
   the same accounts. A person goes on by hand, and lifts it with
   `logins.forget`; until it works again every *no* to it counts. At other
   devices the same login goes on, and the record of the refusal says at how
   many. What is a refusal: a 401 to a nonce that was never used, the
   maker's own word for it inside a 200, and a 403 to a login that never worked
   there. A 403 to one that did means that the account may not do that.
6. **Nobody signs in first but a person.** At an address where nobody signed in
   yet, or where a switch shows another MAC address, or that changed without a
   switch showing the known one there, nothing is signed by itself.
7. **A clock that is set** moves the tries along: each is as old as it is. That
   holds while the program runs. At a start only the clock of the computer says
   how long ago a try was: one that is wrong then by more than half an hour
   makes it forget too early, and so does a database that was put back from a
   copy.

**When a password changes.** First at the devices and then once in the vault:
nobody presses anything, because a new password is a login nobody has tried and
each device is known already. First in the vault: each device refuses it once
and it stops there; afterwards one press under Settings → Security ("Use all 40
again…") is for all of them.

## RPC — contract

| Method | Params | Result |
|---|---|---|
| `logins.state` | `{device_ids?}` | `[LoginState]`, by the name of the device. A device whose type signs in and that has a login is listed before it was tried |
| `logins.try` | `{device_id, credential_id?, username?, password?, way?, http? = false, port?, path?, this_one? = false}` | `Tried`. One try by hand, at most one question with the login. Without a login the one of the device. A typed one is kept nowhere. `http`: ask over HTTP. `path`: of a stream. `this_one`: whatever is at the address now is this device |
| `logins.forget` | `{device_id, unlocked? = false}` or `{device_ids}` | `[LoginState]` of the devices. Signed in to by itself again; **the count stays**. `unlocked`, of one device: somebody unlocked it there, and the count begins anew. `conflict` where the count ends by itself. Several: all or none |
| `logins.allow` | `{device_id, basic}` | `[LoginState]` of the device |
| `certificates.list` | `{device_ids?}` | `[{device_id, port, sha256, subject, until, first_seen}]` |
| `certificates.refused` | `{}` | `[{device_id, port, known, presented: {sha256, subject, issuer, until}, since, at}]`, the newest first. Not kept across a restart |
| `certificates.trust` | `{device_id, port, sha256}` | the entry. Exactly this one: `conflict` when it has shown another since |
| `certificates.forget` | `{device_id, port?}` | `{forgotten}`. The next one is taken |

```
LoginState { device_id, credential_id | null /* typed by hand */, list: device|onvif,
  word: worked|refused|locked|refused_or_locked|not_tried, at | null, worked_at | null,
  stopped /* nothing signs in with it by itself */,
  tries /* ours that count now */, tries_left | null /* nobody knows */, limit | null /* it locks nobody out */,
  locked_until | null, lock_from: device|assumed, lock: {enabled, tries, minutes, forgets_s, read_at} | null,
  manual_tries | null, manual_minutes | null /* shown, and not relied on */,
  may_try, again_at | null /* beside may_try: false: once it was unlocked there */,
  basic, reached: {<way>: {tls, port}}, who_else | null /* its own list was not read */ }
Tried { ended: worked|refused|not_allowed|not_asked|unclear, why | null, way, reached: {tls, port},
  certificate | null, state: [LoginState] }
```

Times are milliseconds. What nobody knows is `null`, and never 0.

**Events.** `logins.changed {device_id, list, word}` (of `logins.allow` only
`{device_id}`), `certificates.changed {device_id, port}`,
`connect.certificate_changed {device_id, port, known, presented, reason}`.

**Audit.** `login.try`, `login.refused`, `login.forget`, `login.allow`,
`certificate.trust`, `certificate.forget`, `connect.certificate_changed`.
`login.refused` holds the other entries of the same device, where the login
stopped as well (`same_device`), and the number of other devices at which it goes
on (`goes_on_at`).

**Errors** carry `details.reason`, and a screen goes by that:

| `reason` | Means | What a person can do |
|---|---|---|
| `login_stopped` | it was refused, nobody has said "again" since | `logins.forget`, or try by hand |
| `login_count` | one more wrong one could be the last | wait until `until`, or unlock it there |
| `login_locked` | the device says it is locked | wait |
| `login_refused` | refused just now; `word` says how | another login |
| `first_sign_in` | nobody signed in here yet | `logins.try` |
| `other_device` | something else may have the address | `logins.try {this_one: true}` |
| `login_busy` | another try has no answer yet, and both could be the lock. Nothing was sent | try again |
| `certificate` | it shows another certificate at `port`. Every way in is closed then, those in clear and ports nobody has seen before as well | `certificates.trust` |
| `no_https` | nobody answers over HTTPS, or only in TLS that is too old to be spoken here; `message` says which | `logins.try {http: true}` |
| `old_tls` | the same device, asked by the program: TLS 1.0 or 1.1, or ciphers of that time | `logins.try {http: true}` |
| `only_basic` | it takes the password itself only | `logins.allow` |
| `needs_login` | it asks for a login, and there is none | |
| `not_allowed` | a stream: the login is right, the account may not see it | |
| `no_way_to_sign_in` | it asks in a way nobody here knows | |
| `jump_host` | the jump host in front of it was not reached; `code` and `details` are its own | |
| `full`, `no_stream`, `no_answer` | too many streams, no such stream, no usable answer | |

`credentials.delete` of a login in use is refused with `in_use` and the list of
who uses it. A feature that uses credentials in documents of its own registers
with `credentials::Users`.

**The assistant** reaches none of these methods (`tools/boundary.rs`).

## Beside the command line

A device whose type is that of a camera or a recorder is refused the command line
(`connect::cli`), so it is signed in to through this door and no other. One of an
unknown type is tried with SSH or Telnet, which are not in this count: that it is
looked at from outside before comes with the piece that tells what a device is
(`../spec-identify.md`, `connect::contact::before_signing_in`).

## The change key

`Purpose::Change` takes a reference to a `ChangeKey`. There is one:
`AppBuilder::change_key()` gives it out, and stops the start of the program when
it is asked a second time. It is for `nocturne-changes`, which takes it when its
first change of a camera is built; until then nobody holds it.

## Screen

Settings → Security: "Logins at cameras and recorders" and "Certificates of
devices" (`ui/src/pages/settings/certificates/`). A changed certificate is a
question that comes up on any page, as a changed host key does
(`ui/src/app/CertificateDialog/`).

## For who comes next

* **S6b** (`connect::api`) uses `stream::maker::read` and `stream::standard`;
  `By::Itself` and `By::Using` are there for it, and until then only the tests
  ask like that.
* **S10** keeps a stream running for hours. A refusal *inside* a running session
  (the password changed, and the camera asks again) ends in `nocturne-video` and
  has to be given to the count; there is no function for it yet.
* **Who else signs in** (`who_else`) is `null` until a delivery reads the list of
  a device.
