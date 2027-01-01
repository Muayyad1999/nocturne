# Nocturne architecture

Nocturne is one Rust application that does the daily work of a network
operations engineer: terminal, discovery, monitoring, configuration backup
and compliance, safe configuration changes, automation, topology, IP address
management, a virtual lab, and an AI assistant that can use all of it. It runs
as a desktop app (Tauri shell around a web UI) and, with the same backend, as
a headless server used from a browser.

This document is the map. Each box below has its own specification under
`docs/dev/`.

## Shape

```
                 ┌──────────────── UI (React + TypeScript, ui/) ────────────────┐
                 │  shell · devices · terminal · topology · monitoring · config │
                 │  changes · automation · lab · IPAM · tools · ops · assistant │
                 └───────────────▲──────────────────────────────▲──────────────┘
        Tauri IPC (desktop)      │  rpc(method, params)          │  events {topic, payload, at}
        HTTP + WebSocket (server)│                               │
┌────────────────────────────────┴───────────────────────────────┴───────────────┐
│ apps/desktop (Tauri 2)                      crates/nocturne-server (axum)       │  thin adapters
├─────────────────────────────────────────────────────────────────────────────────┤
│ crates/nocturne-suite — assembles the core and every feature: start(config)      │
├─────────────────────────────────────────────────────────────────────────────────┤
│ Feature crates (each: pub fn init(&mut AppBuilder); talk only via RPC + events)  │
│  terminal  discovery  monitor  logs  insights  topology  ipam  toolbox           │
│  config    changes    automation    lab    assistant    ops    places  cameras   │
│  radio                                                                           │
│  isp — ISP edition only, compiled in behind an optional feature, absent from     │
│        the free build; see docs/dev/spec-editions.md                             │
├─────────────────────────────────────────────────────────────────────────────────┤
│ Core — crates/nocturne-app                                                       │
│  App (RPC router, event bus, tasks) · Store (SQLite: documents, logs, series,    │
│  config versions) · Vault (XChaCha20-Poly1305, optional master password) ·       │
│  settings · credentials · inventory · profiles · connect · collect · jobs        │
├─────────────────────────────────────────────────────────────────────────────────┤
│ Engines (no app knowledge)                                                       │
│  drivers   device profiles (YAML), CLI session driver, collectors, detection,    │
│            hierarchical config diff/remediation, command policy                  │
│  transport SSH (incl. legacy crypto, jump hosts, SFTP), Telnet, serial, local    │
│  snmp      v1/v2c/v3 client, trap decoding, OID names                            │
│  textfsm   TextFSM engine + bundled ntc-templates (≈980 parsers)                 │
│  netprobe  ping, sweep, traceroute, port scan, DNS, WHOIS, TLS, HTTP, NTP,       │
│            TFTP/syslog/flow servers                                              │
│  tools     subnet/VLSM maths, MAC/OUI, secret decoders, converters, references   │
│  netsim    deterministic network simulator with an IOS-style CLI                 │
│  video     camera streams (RTSP, RTP), clips as MP4, recorders' files, and a     │
│            camera for the lab; decodes no picture (nothing uses it yet)          │
│  design    requirements → complete network design, proven in the simulator       │
│  rf        radio links: channels, surveys, a channel's score, a change's timers  │
│  onvif     the open standard of cameras: writes its questions, reads its answers,│
│            over any pipe handed in; opens no socket and keeps no login           │
│  ai        model providers (Anthropic, OpenAI-compatible, Ollama), agent loop,   │
│            secret redaction                                                      │
└─────────────────────────────────────────────────────────────────────────────────┘
```

## Principles

**One RPC surface, one event stream.** Everything a user can do is a method
on `App::rpc(method, params)`; everything they should see happen is an event.
The desktop shell forwards both over Tauri IPC, the server over HTTP and a
WebSocket, tests call the same methods directly. There is no second API for
the assistant or for scripting — `nocturne-server call devices.list` and the
AI's tools go through the same door as the UI.

**A feature can also be absent on purpose.** `nocturne-isp` — subscribers,
invoices, what the megabit earned — is registered only when `nocturne-suite`
is built with its `isp` feature, so the free edition does not contain the
billing code rather than hiding it. Nothing in the free set may depend on it,
and the suite's own tests assert both halves of that. It is the one
conditional registration in `init`, and `docs/dev/spec-editions.md` explains
why the control is which artefact you have rather than a flag inside one.

**Features do not link to each other.** A feature crate depends on the core
and the engines it needs. When the configuration feature wants a fix applied
it calls `changes.create` by name; when the overview wants alert counts it
calls `alerts.summary` and copes when that method does not exist. This keeps
compile units small, lets features be built and tested in isolation, and
makes "what can the assistant reach" an explicit list of method names.

**A device type is data.** Supporting a platform means a YAML profile: how
its prompts look, how to disable paging, how to enter configuration mode and
save, which commands are read-only and which are dangerous, how to turn its
`show` output into the common model (through bundled TextFSM templates,
regexes, key/value or JSON parsers and small expressions), and how to detect
it. Users and the assistant can add profiles without rebuilding. See
`docs/profiles.md`.

**Nothing changes a device outside the change pipeline.** Reads go through
`connect::Cli::read`, which sends a command only when the platform's policy
classifies it as read-only (default deny). Configuration goes through
`nocturne-changes`: the exact commands are computed (hierarchical diff with
make-before-break ordering), the resulting configuration is predicted, risk
and protected resources are assessed, a human approves that exact plan, and
the apply is backup → dead-man switch → send → verify → rollback on failure.
The AI assistant can draft and plan changes; whether it may apply one is
decided by policy inside the change engine, never by the model.

**No fabricated data.** A read that failed is a recorded failure. "Unknown"
and "empty" are different values everywhere, and reports state their
coverage.

**Secrets stay in the vault.** Credentials are encrypted at rest; Nocturne
puts none of them into documents, events, logs, job output or anything sent
to a model. Device configuration is redacted (stable placeholders) before a
model sees it, and by default before a human does. What a person types to the
assistant is theirs and goes to the model as it was typed.

A vault with a master password is locked after every start. That is a state to
work in, not a failure: what needs a secret waits, says so, and goes on by itself
when somebody has entered the password, on whatever page they are
(`docs/dev/spec-way-back-in.md`).

**Lab devices are devices.** A simulated router is an inventory device with
`transport: sim`. Monitoring, backup, the change pipeline and the assistant
work on it exactly as on hardware — which is how Nocturne can be tried,
demonstrated and tested end to end without a single real switch.

**A lab is a network of its own.** A twin has the names, addresses and VLANs
of the real devices on purpose, so what a device reports is only ever matched
with devices of the same network: the real one, or its own lab
(`Device::network()` in the core). The map, a path, finding a host and the
findings keep to that and say which network they speak of; whatever compares
one device's data with another's has to. `docs/dev/features/topology.md` has
the whole of it.

## Why not Ansible as the engine?

Ansible's ideas are here — idempotent configuration by diffing intended
against running state, check mode with a diff, templates, playbooks — but
not Ansible itself: it has no native Windows control node, is a heavyweight
Python dependency for a desktop application, and its network collections are
GPL-licensed. Nocturne instead interoperates: it imports and exports Ansible
inventories, exports a planned change as an Ansible playbook, and can run an
existing playbook when `ansible-playbook` is installed (credentials passed
only through the environment).

## Data

A single SQLite database in the data directory:

| What | How |
|---|---|
| Documents (devices, credentials metadata, changes, labs, policies, …) | JSON by collection + id |
| Secrets | encrypted blobs, key in `vault.key` (optionally wrapped with Argon2id from a master password) |
| Logs (syslog, traps, audit, events) | append-only table with indexed stream / device / time |
| Time series | raw samples with 5-minute and 1-hour roll-ups, retention per tier |
| Configuration versions | compressed, de-duplicated by hash |

**Durability.** WAL with `synchronous=FULL`: a commit is on the disk
before it returns. Under `NORMAL` the log is synced only at checkpoints,
and SQLite documents that a transaction committed that way can roll back
after a power cut or an OS crash (not after Nocturne alone crashes): an
invoice number already handed to a customer would be handed out again, an
approval or an audit entry would be gone. The one exception is the
monitor's telemetry — samples, the series they belong to, their roll-ups —
which its next poll writes again: those commits are synced by the next
commit that is, or at the next checkpoint, so a power cut can cost their
last seconds (a gap in a chart, never a wrong value).

What it costs was measured on 3 Dec 2026: a lab of 20 simulated switches,
monitored, in a debug `nocturne-server` on a shared 4-core VM whose disk
acknowledges a flush in 25–150 µs (real disks are slower); syncs counted
with strace over 120 s while a client made two `settings.set` writes and
two `detections.list` reads a second (its writes are ~118 of the synced
commits a minute):

| Syncs a minute | 1–3 min after the lab started | 5–7 min after |
|---|---|---|
| `NORMAL` (before) | 13.5 | 1.5 |
| `FULL` for every commit | 1,626 | 323 |
| `FULL`, telemetry relaxed (now) | 313 | 303 |

A second run of the shipped setting on a later build of the same day, by
the review, counted 313 a minute in the first window again.

With every commit synced, 94% of the syncs in the first minutes were the
creation of one metric series each (attributed with gdb at the sync), which
is why telemetry is relaxed. As built, the lab and its monitor make about
three synced commits a second (~190 a minute): on a disk where a flush takes
1 ms that is ~0.2 s of syncing a minute, on a spinning disk at 10 ms ~2 s,
during which the store's one connection is held. `settings.set` p50/p95 was
2.4/3.4 ms under `NORMAL` and 3.2/7.1 ms as built (the machine was building
other crates meanwhile, so these are indicative). The per-poll writes that
are not telemetry (the device's record and state, collected tables) are
synced like everything else, and scale with the inventory.

**Upgrades.** Before a migration upgrades data of an earlier schema, the
database is copied beside itself as `nocturne.db.schema-<n>` (a `VACUUM
INTO` snapshot, which includes what is still in the log, written as
`….partial`, synced, renamed into place and the folder synced); without the
copy nothing is upgraded. A copy that cannot be made — a disk too full for
it, say — stops the start with a sentence that names the copy, the reason,
and how much room to make on which disk, and leaves the data and the folder
as they were (the server prints it; the desktop shows it in its "cannot
start" dialog). Once an upgrade has gone through, the copies earlier
upgrades made and anything an interrupted copy left are deleted: one copy
at a time, the newest, never one per upgrade. A build that finds data of a
newer schema refuses it, changes nothing, and names the copy made for its
own schema when there is one.

**The vault key file** is replaced by writing a new file — private from its
first byte, never one found lying there — syncing it, renaming it over the
old one and syncing the directory: after a power cut it is the old key file
or the new one, never an empty one. (Windows cannot sync a directory
without `unsafe`; there the rename's own durability is left to NTFS.)

**Settings** are written one at a time: a write reads the section, merges
its keys in and stores the result under one lock, and a feature that
decides its change from what is stored does so under that lock
(`settings::update`, used by `detections.set_enabled`), so two writes at
once cannot both start from the same value.

## What time it is

The clock of the computer is wrong more often than one thinks: an empty
battery starts it in 2015, a slip of the hand makes it 2036. Whatever follows
it then deletes by age what is not old, moves schedules years away, and numbers
an invoice in a year that is not. So one place asks the computer,
`nocturne_app::clock`, and `util::now_ms()` is what it says
(`tests/one_clock.rs` holds the list of who else may ask, and why). Nocturne
counts the time itself: the last time it believed, and what has gone by since
on the clock that only measures how long something takes. Two numbers, written
down once a minute:

* **The time Nocturne goes by.** The computer's clock, as long as it can be
  believed; Nocturne's own count otherwise.
* **The time that has certainly come.** Everything that is deleted for its age
  (samples and roll-ups, log lines, traps, the audit trail, alerts that are
  over, results of checks, addresses seen long ago) is measured from this one,
  less three days (`clock::for_deleting`). It grows by what really went by, by
  at most one day for any step of the computer's clock, and then by two more
  days for each day Nocturne runs with a clock it believes, until it has
  caught up.

**The computer's clock is not believed** when it says a day before this version
was written; when it is more than three days behind the time that has certainly
come; when it is more than three days ahead of Nocturne's count while it runs;
and when it is more than sixty days ahead at a start. Then a band on every
screen asks, once, whether that date is right; confirming it asks a second time
with the day in the question, because what is too old by it is deleted from then
on. A clock that is put right is believed by itself, and nothing has to be
pressed. Both are in the audit trail (`clock.changed`, `clock.confirm`).

| | |
|---|---|
| `clock.status {}` | → `{doubt: "ahead"\|"behind"\|null, computer, counted\|null, kept_longer_ms, can_confirm}`. `counted` is the time Nocturne goes by, `null` on a new installation whose computer's date cannot be right. `kept_longer_ms` is how much longer than set old records are kept at present, beyond the three days. `can_confirm` is false for a date that cannot be right |
| `clock.confirm {computer}` | → the same, after. `computer` is what `clock.status` said the computer's clock says; `conflict` if that is an hour off by now, or cannot be right |
| event `clock.changed` | the same payload, when a doubt begins or ends (looked at every five seconds) |

What this does and what it costs:

* One wrong stretch of up to a day, however wrong, ends with nothing deleted
  that was not old. The one day at once and the two a day are what makes three:
  neither can be made larger without the three days in `for_deleting`
  (`no_wrong_stretch_of_up_to_a_day_moves_deleting_past_what_has_really_gone_by`
  plays it through with random lives). A clock that is wrong by less than
  three days, or wrong after a pause of weeks, and stays so for longer than
  a day, cannot be told from a right one and is followed.
* Everything is therefore kept three days longer than set, and after a pause
  longer still, by the length of the pause less a day: a month of holiday is
  made up for after about two weeks of running. Who must have old records gone
  in time presses "The date is right" in Settings, General, which is offered
  while it is more than a week.
* A computer that was closed for more than sixty days is asked about. If nobody
  looks at it, its clock is believed again after it has run evenly for three
  days with Nocturne running beside it, and nothing is deleted for that. This
  is so for a clock that is ahead after a pause only: one that jumped ahead
  while Nocturne ran, or that is behind, waits for a person.
* Lists that keep their newest by number (jobs, runs of automation, scans, runs
  of the toolbox) neither count nor delete what is dated on a day that has not
  come (`clock::surplus`), and configurations are in the order they were stored
  in, whatever their dates.
* While in doubt, a paper that keeps its date for good is not given one: an
  invoice, a credit note, a payment, and the first or last day of a plan want
  it typed, and are refused otherwise (`conflict`, with `details.clock`).
  The certificate a server made for itself is judged by Nocturne's time.
* The first start of a version that counts goes on from the newest log entry or
  sample that is not later than the computer's clock.
* While in doubt the interface asks by the engine's time (`appNow()`), or a
  chart of the last hour would be empty.
* `now_ms()` takes 70 ns instead of 25, and under a microsecond when four
  threads do nothing but ask (an optimised build, January 2027).
* Not helped: other machines and servers that judge by the computer's clock
  itself (certificates of web sites, for one), and a browser on another
  computer whose clock is wrong.

## Process model

Async Rust on tokio. The core owns the event bus and a cancellation token
every background task observes; long operations are jobs (progress, log,
cancel, history). Device access is serialised per device (one automated CLI
session at a time by default) and bounded globally by each feature. TLS is
rustls with the ring provider throughout — no OpenSSL, no C toolchain beyond
what ring and SQLite need — so the same code builds on Windows, macOS and
Linux.

## Repository layout

```
crates/            engines, core, features, suite, server (one crate each)
apps/desktop/      Tauri 2 shell
ui/                React + TypeScript interface (also embedded in the server)
docs/              ARCHITECTURE.md, profiles.md (user guide to device types)
docs/dev/          specifications: spec-*.md (engines, UI, server), features/*.md
```

## Verification

Engines are tested against the real thing where one exists on a build
machine: the SSH transport against OpenSSH (modern and legacy-only
configurations), SNMP against net-snmp (every v3 auth/priv combination), the
TextFSM engine against the upstream ntc-templates corpus (1,897 cases) and
the Python reference implementation, the simulator's output against the same
templates. Device profiles are tested against recorded device output.
Features are tested through the RPC surface against a stateful fake device
and the simulator; the UI is tested with Playwright against the real backend
in server mode.
