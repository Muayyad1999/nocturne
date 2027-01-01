# Status

What is built, and how it has been checked. Written to be read sceptically:
where something has only been tested against the simulator or against
recorded device output, it says so, and where a part is not written yet it
says that rather than nothing.

Every count here is a number that passed on this machine, not an estimate.
**2,672 Rust tests across 168 targets, 970 interface tests and 203
end-to-end tests** pass as this is written, with no failures. Those Rust and
interface figures are from a full run on Linux; what the other two platforms
do with the same suite is its own section below, because for a while the
answer was "nobody had looked".

## Legend

| | |
|---|---|
| **done** | implemented, tested, and the tests pass here |
| **partial** | usable, with named gaps |
| **planned** | specified in `docs/dev/`, not yet written |

## Engines

These have no knowledge of the application; each was built against a written
specification in `docs/dev/` and tested against something real.

| Crate | Status | Tests | How it was checked |
|---|---|---|---|
| `nocturne-textfsm` | **done** | 67 | The full upstream ntc-templates corpus (1,897 cases) parses identically to the Python reference, and a regex oracle of 543,000 evaluations taken from CPython agrees. |
| `nocturne-snmp` | **done** | 169 | Live against net-snmp: v1, v2c, and all 43 SNMPv3 authentication × privacy combinations this build supports. Traps and informs decoded from `snmptrap`/`snmpinform`. |
| `nocturne-transport` | **done** | 217 | Live against OpenSSH 9.6 (password, keyboard-interactive, public key, exec, SFTP, jump hosts, keepalives) and against legacy-only algorithm sets, plus GNU telnetd. Back-pressure tests verified to fail when the pump is made naive. |
| `nocturne-tools` | **done** | 181 | Cross-checked against Python's `ipaddress` and the system tools. |
| `nocturne-netprobe` | **done** | 289 | A network-namespace lab (client–router–router–target), cross-checks against nmap and the system tools. Certificate validity is judged from the moment the caller asked about, in both the inspecting and the verifying path, because the platform verifiers on macOS and Windows judge against the *system* clock and cannot be told otherwise. On Windows an echo is asked of the system itself (its ICMP call, no administrator's rights; `winping-rs`, pinned), then a raw socket, then `ping.exe`: 500 loopback echoes took 46 ms instead of 3.1 s on Windows Server 2025, GitHub's machine. Not tried on Windows 10 or 11, on ARM, or against a real firewall rule that refuses echoes. |
| `nocturne-netsim` | **done** | 286 | The demo campus converges, survives the loss of a distribution switch, and all five teaching labs behave as documented. A lab can hold point-to-point radios with neighbours on the air, radar, a schedule that takes a change back, and the ways a radio can fail. No figure comes from a real radio, and no screen offers any of it yet. |
| `nocturne-ai` | **done** | 71 | Provider wire formats against local HTTP fixtures; the agent loop and the secret redactor against fixed scripts, including a configuration with one line per rule that must redact identically twice over, and a proof that a careless pattern from any one device type changes nothing. |
| `nocturne-design` | **done** | 70 | Every design in the suite is booted in the simulator and every check it declares is probed. A 240-case matrix of sites × redundancy × WAN × routing, head-counts from 5 to 2,000. Redundancy proved by removing a core. |
| `nocturne-identify` | **done** | 141 | What a thing on the network is, how sure, and why: 324 makers, some 1,680 rules with their examples, 80 whole devices, among them 38 from answers others published and a RouterOS asked here, and evidence thrown together by chance. Nothing of it has been checked against a real camera yet. |
| `nocturne-onvif` | **partial** | 144 | The open standard of cameras (ONVIF), written and read over any pipe. Every question was compared once with the published schemas by a validator that is no part of this repository; the answers are those of real cameras that four other projects recorded, and where nobody has recorded one it was written after the schema and the test says so. Broken on purpose in every run. **Never checked against a real camera**; over a real socket and TLS only once, to a device inside the test. Nothing in the program uses it yet. |
| `nocturne-video` | **partial** | 166 | Takes a camera's stream apart (RTSP; H.264, H.265, JPEG and sound) into pieces a browser can decode, writes clips that survive a power cut, reads MP4 and the `.dav` files of recorders, and holds a camera that is none, which misbehaves on command. ffmpeg read its streams, clips and files, and it read ffmpeg's. Chromium decoded its H.264 and JPEG unit by unit and played its clips, but for those made of JPEG, of which a browser plays the sound alone. Broken on purpose in every run. **Never checked against a real camera, a real recorder or a file of one.** Nothing in the program uses it yet. |

## Core

| Crate | Status | Tests | |
|---|---|---|---|
| `nocturne-app` | **done** | 53 | The RPC router and event bus, SQLite store, the encrypted vault, settings, credentials, the device inventory with CSV / SSH-config / Ansible import and export, jobs, the device-type registry, the connection layer (host-key trust, jump hosts, the read-only command gate, probe-based identification) and the collected-data store. |
| `nocturne-drivers` | **done** | 474 | Collectors, platform detection, hierarchical configuration diff and remediation, the command policy, nine built-in profiles. Every line is looked at before it is typed: what a console would take for a key, a help request or another command is refused, not sent. Tried with changes on real RouterOS 6.49.17 and 7.16.2; the other makers' rules come from their documentation and a console that misbehaves on purpose. |

### Device types

Nine, and what each claims is deliberately different:

| Profile | Maturity | Captures | Model rows | Command classifications |
|---|---|---|---|---|
| `cisco_ios` (IOS and IOS-XE) | **verified** | 20 | 83 | 54 |
| `mikrotik_routeros` (v6 and v7) | **verified** | 10 | 62 | 84 |
| `cisco_nxos` | community | 8 | 38 | 61 |
| `arista_eos` | community | 7 | 34 | 51 |
| `cisco_xr` | community | 6 | 36 | 54 |
| `hp_procurve` / Aruba ProVision | community | 5 | 22 | 63 |
| `juniper_junos` | community | 5 | 21 | 116 |
| `linux` | community | 3 | 20 | 87 |
| `generic` | community | — | — | 28 |

Together 64 capture cases over 316 model rows, 339 prompt lines, 598 command
classifications, 203 error samples and 134 detection cases. Every capture is
a verbatim copy of real device output from the ntc-templates corpus, cited
file by file; the running-configuration fixtures for the seven community
profiles were written by hand, and say so.

A tenth device type, `nocturne_sim_host`, is shipped by `nocturne-lab` rather
than by the profile pack: it is what a simulated end host in a lab is, and it
has no hardware to be verified against.

`verified` means this repository's tests check the profile against recorded
output of that platform. `community` means it was written from documentation
and a real corpus but nobody has pointed it at a device — and `community`
profiles get no write access by default. `docs/profiles.md` is the guide for
adding more; about twenty platforms remain.

**Not verified against real hardware.** Everything above rests on recorded
output and the simulator. Nobody has pointed this at a production switch yet.

## Features

| Crate | Status | Tests | Notes |
|---|---|---|---|
| `nocturne-terminal` | **done** | 79 | Sessions live in the backend with scrollback and re-attach; SFTP tested against a real sshd it starts itself. |
| `nocturne-config` | **done** | 80 | Backups, diff, network-wide search, two built-in hardening policies, intended-state drift. |
| `nocturne-changes` | **done** | 288 | Plan, approve against a plan hash, apply, verify, roll back; risk and protected resources. On MikroTik nothing Nocturne works out by itself is sent (an intended configuration, a restore, a fix, an undo): it is refused with the reason until that is proven right. Lines a person types go through there and stay; nothing takes them back, the plan says so first, and the record says which lines are in, which one was refused and which were never sent. Tried on real RouterOS 7.16.2 and 6.49.17 in virtual machines. The plan of a channel change of a radio link has a view of its own, which nothing fills yet. |
| `nocturne-lab` | **done** | 124 | Virtual labs on the simulator, consoles, exposure as ordinary devices, and the `design.*` surface including `design.export`. A copy of real devices is read, built, started, signed in to and backed up in one job, and says what it lacks; the simulator speaks Cisco IOS only, so the copy of a MikroTik is an empty device of its name. Tried against a real RouterOS 7.16.2, never against a real Cisco. |
| `nocturne-monitor` | **done** | 195 | Polling, time series, alert rules with hysteresis and damping, maintenance windows, five notification channels. Rates are computed from device time, never the poller's clock. Per-host service checks (ICMP, TCP, DNS, HTTP, HTTPS, TLS, NTP, SNMP) on the same scheduler, each with its own state, history and alert; a check that *could not run* is a fifth state, never an outage, and tested against servers the tests start on loopback — including certificates generated to expire in nine days and three days ago. |
| `nocturne-assistant` | **done** | 75 | 43 tools behind a 45-method allow-list the model cannot name, redaction at the gate, approvals, four provider kinds including local models. |
| `nocturne-insights` | **done** | 109 | 34 checks with measured precision and recall on a planted campus, and no false positive on a clean 500-device fleet. |
| `nocturne-topology` | **done** | 83 | Link matching with stated confidence, three layouts, path tracing that says why it stopped, host location, five export formats. |
| `nocturne-discovery` | **done** | 128 | Sweep, crawl, preview before anything joins the inventory, an ignore list, and the Discovery screen. Tried on a real RouterOS 7.16.2 and 6.49.17 in a virtual machine; no other maker's device. A new device met at several of its addresses in one scan is still one find per address. |
| `nocturne-automation` | **done** | 94 | The command runner with comparison, templates, playbooks, saved tasks, schedules, event triggers, Ansible interoperability — which states on every run which of the change pipeline's guarantees do not apply to it. |
| `nocturne-logs` | **done** | 68 | A syslog receiver and the log store, queries, histograms, live follow, rules. |
| `nocturne-ops` | **done** | 263 | The overview, incidents with a timeline, shift handover, shift log, reports, notes, audit and job history. A handover belongs to its writer, tells the shift on one sheet, and waits until somebody takes it over by name; whose doing a configuration was follows from the stored versions, never from the clock. |
| `nocturne-ipam` | **done** | 193 | A plan and a network kept in different tables that never merge: records written only by a person, observations only by a sync, and `reconcile` reporting what it refuses to decide. Every address remembers who had it for 400 days, a conflict names both holders, and a computer clock that is surely wrong moves and deletes nothing. Re-read from real RouterOS 7 and 6; DHCP leases are not read yet, and the plan says so beside the free addresses. |
| `nocturne-toolbox` | **done** | 78 | 52 methods: offline calculators, probes from this machine and from a device, a TFTP server, a syslog staging window, and a history. `reversible` and `decodable` are answered separately, because Cisco type 6 is the first and not the second. |
| `nocturne-rf`, `nocturne-radio` | **planned** | — | Radio links (`docs/dev/spec-radio.md`): the best channel for a point-to-point link, both ends changed safely. Built so far: the arithmetic of levels, channels, surveys and timers, and the score that says which channel would carry most and what that rests on, which nothing calls yet; a lab radio bridge whose links form and follow, with neighbours in its air, radar and a scan; radios and their peers in the common model; and a class of commands that take a radio off the air, which the terminal asks about in its own words and which the runner, playbooks, command templates, the configuration backup and the assistant refuse with the reason. No device type that ships lists such a command yet, there is no screen, and nothing has met a real radio. |
| `nocturne-places`, `nocturne-cabling` | **partly** | 184 + 154 | Buildings, closets, racks, the things in them, ports and cables (`docs/dev/features/places.md`). In the program: the record with one door for every write (looked at first, done once, taken back), names in any spelling, door codes in the vault, forgetting a name for good, and pasted lists in five languages that become rows, questions and one step. No screen for it yet, and the assistant reaches none of it. Nothing here sends anything to a device. |
| `nocturne-cameras` | **partly** | 122 | IP cameras of any make (`docs/dev/spec-cameras.md`, `docs/dev/spec-identify.md`). Built: the page of every camera with number, name, state, building, switch and port, or why one of them is not known; lists pasted or read from a file, looked at first and taken back in one step; names for the small switches nobody can ask. The place follows from what the switches have learnt and from the site a person wrote on them, and no camera is asked for it. Beneath it, for the pieces that follow: signing in by digest (`nocturne-transport`), and the engines of the open standard (`nocturne-onvif`, above), of telling what a device is (`nocturne-identify`, above) and of video (`nocturne-video`, above), and what Dahua, Uniview, Hikvision, the open standard and plain RTSP streams are asked, as eleven device types written from the makers' documents (`nocturne-drivers`, `web`). Nothing uses those yet: no login is tried and no picture is opened. Nothing has met a real camera, and the list no real switch. |
| `nocturne-app`, `access/` | **planned** | — | People, rights and visits of limited time, kept in the core so that every call passes one door (`docs/dev/spec-people.md`). |

`nocturne-suite` assembles the core and all sixteen features: **484 RPC
methods across 52 namespaces, with no duplicate name** (445 counted on the built
program on 1 January 2027, the 18 of places, two of the lab, six of the address
plan, seven of the cameras, one of the topology and
five of the handover and the shift log), and its tests assert every feature's methods are registered. One of them joins the two halves
nothing else can: a prompt reaches the real assistant, which calls the real
change engine, which configures a simulated switch — and the switch is read
back.

## The ISP edition

One feature crate exists outside that set, for an internet provider rather
than an engineer looking after one network. It is **not in the free build at
all** — not disabled, absent — and `docs/dev/spec-editions.md` says why that
is a distribution decision rather than a licence check in the code.

| Crate | Status | Tests | How it was checked |
|---|---|---|---|
| `nocturne-isp` | **done** | 208 | Subscribers, tariffs, subscriptions, invoices, payments, credit notes, arrears ageing, revenue, usage against what was sold, oversubscription and margin per megabit. Plans are counted in whole days of the business's calendar; no day is on two bills; a run names everybody it leaves out; bills can be rounded per currency. Held against a separate reckoning over 10,000 random histories in the past and 10,000 around today, and against books of the version before. |

What has been checked about it, specifically:

* **Money cannot become a float.** There is no float field; the deserialiser
  refuses a JSON float (`1000.0` as firmly as `25.5`); no schema column is
  `REAL`, which a test reads back through `pragma_table_info`; and a test
  greps the crate's own source and fails if `f64` appears on a money path.
* **IQD has no minor digits and USD has two**, so `1000` is a thousand dinars
  or ten dollars depending on the currency beside it. Each customer is billed
  in their own currency.
* **A total across currencies is not a number**, so there is nowhere to put
  one: the reports return one amount per currency with no scalar, and a test
  asserts the arrears result has no `total_minor` or `grand_total` field. One
  figure requires rates passed in the request, and the answer says it is a
  conversion rather than the ledger.
* **A payment keeps the rate it settled at.** A 33,000 IQD payment against a
  $25 invoice at 1,320 still reads 1,320 after a later payment uses 1,500.
* **A write-off is never a payment.** A credit note is its own document with
  a required reason, in its own table rather than a negative payment — a
  negative payment would be counted as revenue by every report that sums
  payments. An invoice cleared by one reads `credited`, not `paid`, and one
  part credited with nothing paid is still `issued`, because money is owed
  and nobody has paid any of it. Voiding a credit note puts the debt back.
  There is deliberately **no tax and no refund**: a tax model invented on an
  operator's behalf is worse than none, and this crate has no way to know
  whether money went back out of the business.
* **It is bookkeeping and nothing else.** Arrears are tracked; no customer is
  disconnected. A test greps the crate for every way the core can reach a
  device and for the change pipeline's method names and fails if any appears
  — a billing bug that cuts off a paying customer is a worse failure than a
  late suspension. Usage is read through two method names, both reads.

The edition line itself is checked from both sides: the free build registers
**484** methods and none beginning `isp.` and declares no `isp` settings
section; the same source with `--features isp` registers 38 more, all of
them `isp.` (counted on two built programs on 1 January 2027). Reading the two binaries agrees: the free one contains
no `isp.` method string and no currency table. A tag builds both and the
release refuses an artefact that is not the edition it is named for.

The screens are built (`ui/src/pages/isp/`): customers, invoices, payments,
arrears, the four reports, and the tariffs and links, with a page per
customer. They keep the edition's rules rather than restating them — an
amount is formatted from its own currency's minor digits and entered as whole
minor units, a total across currencies is several figures and there is no
function in the screen's code that could add them, a row with no usage figure
says which of the nine nothings it is in words, a billing run is a preview
until it is explicitly told otherwise, and nothing anywhere offers to
disconnect a customer. The free edition shows no sign of any of it: the
navigation item declares the method it needs (`isp.customers`) and is left out
when the build does not answer it, which is checked against a method list with
the `isp.*` entries taken out of it.

Checked: 57 unit tests over the screens' React-free modules (money, coverage,
ageing, invoice lifecycle, the words about an account's state) and 9
end-to-end tests against a real `nocturne-server --features isp` seeded
through `/api/rpc` — a dinar customer and a dollar customer shown side by side
and never summed, a run previewed with nothing written, a customer whose
interface nobody has collected saying so in words, an issued invoice that
offers no edit, a void-and-reissue, and a payment taken in dinars against a
dollar invoice keeping the rate it was quoted at. Every screen was looked at
in both themes; that found a duplicated page heading, a customer list that
jumped back to the first page a moment after it opened, truncated coverage
sentences, a device shown by its id, and an invoice row that could only be
opened by double-clicking it (`ui/src/pages/isp/NOTES.md`).

Driven by hand through a running ISP server, not only through its own tests:
two customers, one billed in dinars and one in dollars; a tariff priced *per
megabit* in each; a billing run that previewed and issued nothing; then an
invoice each. 100 Mbit at 15,000 IQD came to `1500000` and 50 Mbit at
\$12.00 came to `600.00` — the same field, formatted to its own currency's
digits. A 790,000 IQD bank transfer against the \$600 invoice at a rate of
1,320 settled **\$598.48**, said `settled_exact: false` because it had to
round, and left exactly **\$1.52** outstanding; arrears then aged 1,500,000
IQD and \$1.52 in separate reports, each with its own buckets, and the
result carries no field in which a total across them could be put. A payment
with no method was refused ("a payment with no method cannot be reconciled
against anything"), and so was one against an invoice still in draft.

## Interface

**Done** — 970 unit tests, a production build with no warnings, design
tokens, both themes, about fifty components, the app shell (nav, header,
status bar, assistant dock, command palette), and the RPC and event client
with Tauri and HTTP transports.

**No route is a stub.** Every screen in `docs/dev/spec-ui-pages.md` is built:
Overview, Devices, Terminal, Topology, Monitoring (with Charts, Insights and
Logs as tabs), Configuration, Changes, Automation, Lab, IPAM, Tools,
Operations, Assistant and Settings — and, in the ISP edition only, ISP.

203 end-to-end tests in 20 files run the real interface against a real
`nocturne-server`. They build real state rather than fixtures — a real alert
raised by a real rule, a real change planned and applied, real syslog
datagrams on the wire, a real lab collected from — and every one of them
asserts the browser console is clean.

One of them used to fail about once a suite, and chasing it was worth the
hour. `terminal.spec.ts`'s "splits into panes and can type into both at
once" passed on its own and failed in full runs, so the suspicion was the
usual timing. It was not. Reproduced under deliberate CPU load — six busy
loops on four cores, failing three times out of three — and made to print
what the device had actually received, it turned out the keystrokes arrived
**transposed**: `say TO-BOTH` reached the device as `sya TO-BOTH`,
identically in both panes, which also proved the broadcast was correct and
the typing was not. Playwright's `keyboard.type` with no delay does not
guarantee ordering into xterm's input path on a loaded machine. Every test
that types into a terminal now leaves 15 ms between keystrokes, and the two
suites pass twenty out of twenty under the same load that broke them.

Every screen was also looked at, in both themes, at 1440×900 and 1280×720
with the assistant dock open and closed. That found about fifty things no
test would have: a panel one word wide, a timeline rendering one word per
line, answered pings drawn as one-pixel slivers, a proven zero drawn like an
unmeasured gap, and a handover box pre-filled with invented example notes.

## Shells

| | Status | Notes |
|---|---|---|
| `nocturne-server` | **done** | 134 tests. HTTP + WebSocket over the RPC surface, token authentication, Host and Origin checks, TLS with rustls, the interface embedded in the binary, and a `call` subcommand for scripting. |
| Desktop (Tauri 2) | **done** | 6 tests. Starts the backend in process, one `rpc` command and one event channel, icons and bundling configured. Run here under a virtual display: the window opens at 1440×900, renders the interface, and the status bar reports the in-process engine online. |

## Checked by hand, not only by its own tests

The server holds the credentials of a network, so its refusals were tried
directly against a running instance:

| | |
|---|---|
| A public bind without TLS | refused, with the reason and three ways forward |
| `server.token`, `vault.key` | mode `600` |
| No token / a wrong token / the right one | `401` / `401` / `200` |
| A request carrying another site's `Origin` | `403` |
| A request carrying another `Host` (DNS rebinding) | `403` |
| `/api/health` without a token | answers, and says nothing about the data |
| Every response | `nosniff`, `DENY`, `no-referrer`, and a strict content-security policy |
| A decoded secret or a generated password | appears nowhere in what the server writes to disk — checked by searching all of it |
| A documented address nothing has ever answered on | reported `documented: false, observed: false`, never "free" |

TLS is rustls with the ring provider and nothing else: `aws-lc-rs`,
`aws-lc-sys`, `openssl-sys` and `native-tls` are all absent from the
dependency graph, and exactly one version of rustls is linked. The project
therefore builds on Windows, macOS and Linux without a C toolchain beyond
what ring and SQLite need.

## Continuous integration

CI runs on every push: formatting, clippy with `-D warnings`, the whole test
suite, the interface's unit tests and build, the end-to-end suite against a
real server, and a compile of the desktop shell.

**Since 25 December 2026 the tests and the installers are for Windows only.**
Linux and macOS wait for their turn. What is written below about three systems
describes the runs up to that day, and nothing newer has been run on macOS.
The tests that need net-snmp, OpenSSH or telnetd skip on Windows; they are run
by hand on a Linux machine.

Installers and server binaries are built on a tag, and the release workflow
starts the server it just built to check that it runs and is carrying the real
interface rather than the fallback page.

It has found real faults rather than only confirming ours, which is the point
of it:

- a build break on a platform without raw sockets;
- certificates too long-lived for macOS, then an extended-key-usage rule, then
  the discovery that a verified handshake was judging validity by the system
  clock rather than the moment it was asked about;
- a closed UDP port reported differently on Windows, and then a junk flood
  that could stall the TFTP server for ten seconds there, because every
  undeliverable reply came back as a receive error and the loop slept on each
  one;
- a path alias that resolved in a working tree but not in a fresh checkout;
- **a real secret reaching a model.** One profile's secret pattern captured a
  key *number* from another vendor's configuration; because the placeholder
  table is numbered in insertion order, that renumbered every placeholder
  after it, so a placeholder the model wrote restored a different secret —
  into a line nothing re-redacts on the way back.

### What the other two platforms did with the same suite

**All three are green now**, along with both interface jobs, the desktop
shell and the end-to-end suite. Getting there took thirteen rounds, because
each run only reveals the first failure it meets, and the honest summary of
those thirteen is this: **every single one was a test asserting one
platform's habits, and not once was it a defect in the code.** That is worth
stating plainly in both directions — the product was right every time, and
the suite was quietly measuring Linux rather than Nocturne.

Here is what they actually were:

| | was asserted | what the platform actually does |
|---|---|---|
| Windows | a connection to a port with nothing on it is `refused` | it is dropped, so the check times out — and the service was still correctly reported as **down** |
| Windows | a local shell prints what it was told to | ConPTY first asks the terminal where the cursor is and *waits*; in the application xterm.js answers, and a test with no terminal in it has to answer for itself |
| Windows | a digest from coreutils is the first field | GNU prefixes the line with `\` when the filename needs escaping, and every Windows path has backslashes |
| macOS | 200 concurrent loopback echoes mostly come back | it throttles ICMP far harder than Linux: 133 of 200 |
| macOS | a 65464-byte TFTP block can be transferred | `net.inet.udp.maxdgram` is 9216 by default and the send fails with EMSGSIZE before anything reaches the wire |
| macOS | a closed UDP port is refused | the ICMP port unreachable is not delivered for loopback, so it times out |
| macOS | `snmpd` enforces the configuration it was handed | its build answered a community it was never given, which inverts "the wrong community is met with silence" and "the read-only community may not write" |
| macOS | the loopback interface is called `lo` | the BSDs call it `lo0` |
| macOS | `sysDescr` says "Linux" and the agent is netSnmpAgentOIDs**.10** | it says "Darwin" and carries its own platform number — the arc is the claim, the leaf is which machine runs the daemon |
| macOS | a net-snmp build offers 13 v3 auth/privacy combinations | this one offers 7; which algorithms a distribution compiles in is its business, and net-snmp's own tools say which are supported |
| macOS | an agent can answer a 1000-object GETBULK | the reply is one datagram past `maxdgram`, so it is never sent and the walk times out |
| macOS | the `tftp` client takes `-m mode` | it ships BSD's, which takes neither `-m` nor `-c` and cannot be driven from a command line |
| macOS | `nc -N` closes the sending side at end of input | Apple's netcat reads the next argument as a timeout and rejects the address |
| macOS | a pseudo-terminal can stand in for a serial port | opening the far end of a pty pair by its path as a serial device gives ENOTTY, "Not a typewriter" |
| Windows **and macOS** | a device's last words survive input it never read | Windows resets a socket closed while unread input sits in its buffer, and the reset discards what was already in flight the other way |
| Linux | a port is bindable the instant its server stops | closing a socket and the port becoming free are not the same moment |

Four of those rows are the same fact wearing different clothes — macOS will
not send a UDP datagram over `net.inet.udp.maxdgram`, so a 64 KiB TFTP
block, a 60000-byte filename, a bulk reply carrying four hundred objects and
a 65000-byte hostile datagram all fail at the sender rather than on the
wire. Each is now asked by trying rather than assumed, and the rest of the
workspace was searched for the same shape rather than waiting for it to turn
up a fifth time: every other large buffer is either a receive buffer, an
in-memory value, or sent over TCP, where size is not a limit.

A theme runs through half of it: **"is the tool installed" was never the
right question.** `logger`, `tftp`, `base64`, `nc` and `snmpd` are all
present on macOS as different implementations wearing the same name, and
each one answered a flag by doing something else with it. The guards now ask
whether it is the tool the test was written against, and say which one they
found when it is not.

One consequence survives all the fixing and is worth carrying: **on Windows
a refused connection and an unreachable host look more alike than they do on
Linux**, so Nocturne will say "timed out" where Linux says "refused". That
is the host's doing, it is not asserted away anywhere, and it is the one
thing in this section that changes how you read a device that did not
answer.

The rest of it is a lesson about test suites rather than about networks: a
test that passes only on the machine it was written on is not yet a test of
the thing it names.

## Known gaps worth stating plainly

- No part of this has talked to real production hardware.
- Seven of the nine device profiles are `community`: written from
  documentation and a real capture corpus, never run against a device.
- `arista_eos` has no `neighbours` collector — no EOS capture or template
  exists — so the topology sees nothing on an EOS device. Its
  `show interfaces status` step, and ProCurve's, are the least-verified things
  in the pack: the only captures available come from different devices than
  the rows they enrich, so no expectation has ever seen a value they wrote.
  The collector now *says* so — a step offered rows that places none is a
  `Partial` problem naming the command and the key, and both capture cases
  expect it — but `mode`, `vlan`, `duplex` and `speed_bps` on those two
  platforms remain unproven.
- A collector expression that fails at *runtime* is silently left out rather
  than reported. An unknown filter is caught when a profile loads, and a
  genuine evaluation error is counted — but an unknown *name* is simply
  absent, which is deliberate (a template that does not capture a field
  should leave it empty) and therefore makes a typo indistinguishable from an
  absent field. Catching it properly means checking a map's names against the
  parser's at load time.
- Junos and IOS-XR have the ideal dead-man switch (`commit confirmed`) and
  cannot use it: `config.guard` runs its commands before configuration mode is
  entered, and `commit confirmed` is only valid inside it.
- Nocturne is proprietary, by the owner's decision: nobody else may use,
  copy or modify it without asking. That is not a gap, but it is worth
  knowing before you read the rest as though it were an open-source project.
  The bundled third-party components keep their own permissive licences
  (`THIRD-PARTY-NOTICES.md`), which also records what those notices require
  should the licensing ever change.
