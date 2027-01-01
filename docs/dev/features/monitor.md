# Feature: monitoring (`nocturne-monitor`)

Is everything up, how loaded is it, and what needs a human right now.
Polls devices (ICMP, SNMP, and the CLI where there is nothing else — and
for per-class QoS statistics, which only the CLI has), keeps time series,
evaluates alert rules, and notifies.

Engines: `nocturne-netprobe` (`ping::Pinger`, `tcp::check`, and for service
checks `dns::lookup`, `http::check`, `tls::inspect`, `ntp::query`),
`nocturne-snmp`
(`Client`, `Auth`, `oids`), core `collect` (CLI/sim fallback), `store`
time-series API (`series_id`, `samples_insert`, `samples_query`,
`sample_latest`, `samples_maintain`).

## Polling

One scheduler task; each device with `monitor.enabled` is polled every
`monitor.interval_s` (jittered, spread across the interval; global
concurrency cap from settings, default 32 probes in flight; a slow device
never delays others).

**Cadence does not depend on the time of day.** Whether a poll, a check, a
CLI read or the next look at the inventory is due is a difference of two
readings of a clock that only goes forwards (`Clock::monotonic_ms`), never of
two timestamps. The time of day (`Clock::now_ms`) is what samples, alerts and
history rows are *stamped* with, and it can be stepped — by NTP, by a person,
by a machine that boots an hour fast — in either direction without a poll or
a run being skipped or bunched. (A rule's `for_s` wait is still measured in
timestamps; if the time of day is set back during one, the wait starts over
rather than lasting for the size of the step.)

* **Reachability** (`monitor.icmp`): 3 echoes (`Pinger`), loss and RTT.
  Where ICMP is not possible on this machine or the device does not answer
  ping but its management port does, fall back to a TCP connect to the
  management port and say which was used (`via`). Lab devices: reachability
  is "the node is powered and has a console" — ask the simulator through
  `connect::open` cheaply or `collect`; never ping a lab address on the real
  network.
* **Up/down with damping**: `down` after `down_after` consecutive failed
  polls (default 2), `up` on the first success. Transitions update
  `DeviceState` (`inventory::update_state`: `reachable`, `rtt_ms`,
  `last_seen`, `last_checked`, `last_error`) — which publishes
  `devices.state` — and are recorded in the `event` log stream.
* **SNMP** (`monitor.snmp`, credential from `monitor.snmp_credential_id` or
  the device credential's SNMP half; one long-lived `Client` per device):
  `sysUpTime`; IF-MIB `ifName/ifDescr/ifAlias/ifOperStatus/ifAdminStatus/
  ifHighSpeed` + HC octet counters (32-bit fallback on v1 or when the HC
  columns are absent), errors and discards; health from the profile's
  `snmp:` block (CPU, memory, temperature; the next point). Rates are
  computed from counter
  deltas over `sysUpTime` deltas, with counter wrap and device reboot
  (uptime went backwards → discard the interval, never a spike) handled.
  A poll stores no document: what topology and IPAM see of the interfaces
  of a device without a command line comes round with its tables (below).
* **Health over SNMP** reads the profile's `snmp:` block as
  `docs/profiles.md` (section `snmp`) defines it, the same way for every
  vendor: which object, which rows and which unit are the profile's to
  say, and nothing is scaled, turned round or filtered that the entry does
  not ask for. `cpu`: the first entry that gives a number, its rows
  combined by its `combine` (`mean`, or `max` for separate processors);
  the entries after it are not read. `memory_*`: per list, the first number
  of the first entry that gives one; the figure is used ÷ total, else
  used ÷ (used + free), else (total − free) ÷ total, else the first number
  of `memory_percent`. `temperature`: every row of every entry is a sensor,
  the `temp.c` instance its name (the entry's `label`, `label.<row>`, the
  row index, or empty for one object), except that an entry marked
  `fallback` is read only when no entry above it that is not one gave a
  sensor (an older object for the same sensors). An object the agent does not have
  is an answer: that figure is unknown. On SNMPv1, where one missing object
  fails the whole GET with noSuchName, the GET is asked again without the
  object the error names, so the interfaces and the other figures are still
  read. A timeout in a health request fails the SNMP read like any other.
  What the agent answered and cannot be what the entry says is not stored,
  and is said in `sources.snmp.error` while `sources.snmp.ok` stays `true`
  (the device page shows it beside the source): a CPU or memory percentage
  outside 0–100 (each CPU row is judged, not only their mean), a temperature
  outside −100–300 °C, a negative amount of memory, a Gauge32 amount of
  4294967295 (RFC 2578: the most it holds, given for that much or more), a
  health walk that brings back as many rows as one walk takes
  (`SNMP_TABLE_LIMIT`), and two sensors of one name in one poll — neither
  is stored, whatever their values, so a series and its alert cannot flip
  between two sensors from one poll to the next. Sensors of one entry
  refused for being out of range, and names shared by the same entries, are
  each one problem with a count, so a large table read in the wrong unit
  costs one sentence, not one per row. An entry marked `signed` reads a
  32-bit unsigned value of 2^31 or more as the negative number an agent
  meant by it (RouterOS before 7.12 sends its gauge table that way).
* **The tables** of devices with an SNMP agent are read round after round
  without anybody asking, because "which port is it on" is asked when the
  thing is dark and its switch may have forgotten it. The reading is the
  core's (`collect::run_within`), with its rules about which source a kind
  has; here is when. The MAC and ARP tables are read every
  `tables_interval_s` — 300 s, the time after which a bridge forgets an
  address (`dot1dTpAgingTime` in IEEE 802.1D), so that none comes and goes
  between two reads unseen — and with them which ports give power
  (`poe`, `poe_budget`), since whether a dark camera still has any is the
  next question after which port it is on, and the interfaces, by whose
  state every map draws its links. What changes when somebody configures
  the device, moves a cable or puts another part in (`neighbors`, `vlans`,
  `facts`, `inventory`) is read every `tables_slow_interval_s`, and so are
  the routes: nobody looks for a host by them, and a long table is a
  minute's work for a small agent. Each device has its turn at its own place in
  the first third of a round, which leaves whatever draws the network from
  the tables a quiet stretch in every round; it is never read twice at once,
  and no more than eight devices are read together, at a gate of their own
  so that a long table holds up no poll. A device that is down is not asked
  until it is back, and then at once. A kind the agent has failed to bring three
  times in a row is asked for at the slower pace until it works, or until
  there is reason to think that it does: the agent answers a poll again after
  it left as many in a row unanswered as make a device down (`down_after`, two
  at least; one that misses every other poll has not come back), or somebody
  has changed a device or a credential or unlocked the vault. Then the next
  round asks for everything. While the vault is locked, a device whose SNMP
  access is in it is not asked and has not failed: its turn waits for the
  opening, by the rule of the polls below. A device that waits behind others
  for its turn is looked at again before it is read.
  Nobody is logged in to for the tables unless somebody asks for it
  (`tables_over_cli`, off by default): it signs in to each device every five
  minutes, which stands in the devices' logs and in those of a RADIUS or
  TACACS+ server. With it off the agent brings every kind it can, and what
  somebody collected by hand over the command line stays until it has grown
  old (a quarter of an hour, or three hours for what changes seldom). What the
  agent has no table for and the command line could say is in
  `collect.absent` with `over_cli`, and the device's page says so and offers
  the setting. With it on, where a device has a login and the profile reads
  the table over it, that is the source, asked every `cli_interval_s` — but
  not for the routing table, and not on a platform nobody has named. (The QoS
  read below is a login of its own, on the platforms whose profile has one,
  and has nothing to do with this setting.) A device that let nobody in is not logged in to
  again before `tables_slow_interval_s` has passed, and a credential that
  three attempts in a row were turned away with is not tried on any device
  for as long: where one account opens every switch, a few wrong passwords
  lock it. A change of a device, a credential or the vault ends both. No
  jobs are made of these reads; what fails is in `collect.failures`.
* **What a port is called** is one rule for the interface table, the
  metrics, the ifIndex map and every document read over SNMP
  (`snmp::interfaces::called` in the core): its `ifName`, or its `ifDescr`,
  written out in Cisco's long form only on a device whose type has
  `interface_names: cisco`. The type is the one the device was given, or
  the one it was found to be of; a device without a type — none known, or
  `generic` — keeps the names it gives itself, so that a server's `eth0`
  never becomes `Ethernet0` and its charts go on when somebody says what it
  is. As long as nobody knows, a poll begins by asking the agent
  (`sysDescr`, `sysObjectID`): a Cisco switch is recognised before its
  first port is written down.
* **The ifIndex map** (`monitor.ifindex`). A trap says `ifIndex=3` and a
  flow record says "input interface 3"; the poller is what knows that 3 is
  `GigabitEthernet0/3`. After an SNMP poll the agent's interface-name
  columns are read by row index and the pairing is stored per device
  (collection `monitor_ifindex`), so it is there after a restart, before
  the device has been polled again. That request is the last thing a poll
  does, after its samples, the device's state and `monitor.polled` are
  out: it is for other features, and an agent that stops answering between
  two requests must not make the poll's own results wait for it. A pair is in the map only if the agent
  gave the row a name *and* the poll knows an interface by that name,
  spelled as `monitor.interfaces` and the metrics spell it; a row the agent
  left nameless (shown on screen as `ifIndex 7`) is not in it. The map is
  read again when the device restarted (uptime went backwards — the one
  moment an agent may renumber), when the poll read other interface names
  than last time, and otherwise every five minutes; `at` is when it was
  last read. A read that fails leaves the stored map as it was and never
  fails the poll. A device that has never answered SNMP has no map: `at` is
  absent and the list is empty, which is a different answer from a map read
  off an agent with no interfaces (`at` set, list empty). Deleted with the
  device.
* **The type in force** is the one a device was given, or else the one it was
  found to have: for the names of ports, the health an agent is asked for and
  QoS alike (`connect::which_platform`).
* **CLI fallback** (devices with CLI access but no SNMP, devices whose SNMP
  is switched on but not answering, and lab devices): `collect::run` for
  `interfaces` + `health` at a slower cadence (`cli_interval_s`, default
  300; lab devices 30) and derive the same metrics from counters.
* **A counter that goes down** while the uptime went forwards: a 32-bit
  counter wrapped (modulo 2^32). A 64-bit counter wrapped only if it had
  reached the top of its range (the wrapped difference is at most 2^56);
  otherwise it was started again on the device — statistics cleared, a line
  card re-seated — and the interval is a gap. A counter read off CLI text
  has no known width and never wraps: `clear counters` is a gap, not
  10^17 bit/s.
* **A restart is told however many polls it took.** The counters go with the
  first poll that cannot read them; the last uptime each source gave stays,
  so that the first answer after a restart is the one that tells it. A
  `sysUpTime` that ran off the end of its 32 bits meanwhile is no restart:
  the time that passed says whether that was due.
* **An uptime printed to the minute** (`uptime is 3 hours, 12 minutes`, as
  IOS and a lab device print it) says whether the device restarted, but its
  difference is the real interval rounded by up to a minute either way: 0
  or 60 s for two reads half a minute apart, four to six minutes for five.
  Where both readings are whole minutes and the poller's own clock (the one
  that is never set back) agrees with their difference to within 90 s, the
  poller's clock measures the interval. Where they disagree — the poller was
  held up, or it is not a rounding at all — the device's account stands, as
  it always does for an uptime printed to the second and for `sysUpTime`.
  This is one rule (`rates::interval`) for interface rates read over the CLI
  and for QoS.
* A failed SNMP/CLI poll is a recorded gap, not zeros. The counters held
  from the last reading are dropped when the source that produced them was
  asked again and did not answer — not when the other source failed, and
  not on a poll at which the CLI was simply not due.
* **Not asked is not silent** (`Poll::unknown`). Three kinds of poll find out
  nothing, and none is a device that did not answer. *The vault is
  locked*, and what the device would have been asked with (its SNMP access,
  its login) is in it; one that answered echoes when it was last seen is
  still judged by those, and by nothing else: one that was failing or down
  is not failing once more. *Nothing was due*: a device that is only ever
  logged in to is polled every `interval_s` and logged in to every
  `cli_interval_s`. So is one with SNMP switched on whose agent was silent,
  or had no credential, while a login found the device well: that it is
  silent in between as well is no news. *This machine did not send the
  echo requests*: its own firewall refuses them, or it has no way left to
  send one. Then only the silence of something else that answered when the
  device was last seen (`answered.port`, its management port; `answered.snmp`)
  is a failure. So a firewall rule here never raises *Device down* for a
  device that only answers echoes, also not while a refusal is remembered
  (`docs/dev/spec-netprobe.md`, `ping/refused.rs`), and `last_error` says
  that it was this machine.
  Such a poll writes no `up`, counts as neither a failure nor a success,
  raises, repeats and resolves no alert, and publishes `monitor.polled` with
  `ok: null`. Behind a locked vault or such a firewall `reachable` is then `null`, unless the
  device was down, which it stays; and it stays `null` after an opening until
  the device has answered or is down: one failure is not "down" yet, and not
  "up" either. So it is with a device that has never answered. A poll nothing
  was due in leaves the device's state, and what `sources.cli` says with its
  own time, as the last login left them.
* **A login that failed is tried again at the very next poll**, where a
  login is the only way to find out that the device is there, until
  `down_after` has its answer: somebody may have held the last free line, and
  the minutes in between are no second opinion when nobody asks in them.
  After that the usual cadence holds, because every try is a login on
  somebody's device. `monitor.poll_now` always logs in to such a device.
* **A device is polled by one poll at a time.** One that somebody asks for
  while another is at work waits for it: a login takes seconds, and the older
  of two uptimes coming in last would be a restart that never was.
* **When the vault is opened**, every device and check that was left unasked
  because of it is due at once instead of at the end of its interval: 50 ms
  apart, and over a minute at most.

Metrics (series = device + metric + instance):
`icmp.rtt_ms`, `icmp.loss_pct`, `up` (1/0), `uptime_s`, `cpu.pct`,
`mem.pct`, `temp.c` (instance = sensor), and per interface (instance = its
name in `monitor.interfaces`) `if.in_bps`, `if.out_bps`, `if.util_pct`,
`if.in_err_ps`, `if.out_err_ps`, `if.in_disc_ps`, `if.out_disc_ps`,
`if.oper` (1/0), and per QoS class (instance = the class, see QoS below)
`qos.bps`, `qos.drop_ps`, `qos.queue_drop_ps`, `qos.drop_pct`,
`qos.queue_len`.

Settings section `monitoring`: `{enabled: true, concurrency: 32,
down_after: 2, cli_interval_s: 300, retention_days_raw: 7,
retention_days_rollup: 365, ping_timeout_ms: 1000, checks_enabled: true,
check_history_days: 90, cert_warn_days: 14, notify_for_lab: false,
qos_interval_s: 300, qos_max_series: 256, tables_enabled: true,
tables_interval_s: 300, tables_slow_interval_s: 3600, tables_over_cli: false}`. A
maintenance task calls `samples_maintain` hourly and prunes service-check
history. `notify_for_lab` decides whether an alert about a lab device is
announced at all (see Notifications). `qos_interval_s` (30 s to a day) and
`qos_max_series` (0 to 10,000; 0 is a table and no series) are the QoS
read's cadence and its series cap (see QoS). `tables_interval_s` (a minute
to a day) and `tables_slow_interval_s` (that to a week) are explained under
"The tables".

**Reading the series never writes one.** `Store::series_id` creates the
row it is asked about, which is right for a poll writing a sample and
wrong for anything that only looks: a row left behind by a read reads
afterwards as a series that exists. So a series row is created only where a
sample is written (`poll::write_samples`), and every read — `metrics.query`
and `query_many`, the RTT baseline of the alert rules, `alerts.rules.test`
— finds a series with `metrics::recorded_series`, which creates nothing and
counts a series as recorded only while it holds a point at some resolution
(rows that earlier reads left empty are not). `metrics.series` and
`metrics.top` list only series holding samples.

## QoS

What each class of each attached policy is doing. The contract shared with
the other crates — the read, the five series, `monitor.qos`, the rule — is
`docs/dev/spec-qos.md`; this section is how the poller keeps it, and what
that specification leaves to it.

**The read** is the collector's `qos` kind over the command line, in the
poll's own session: a poll at which the CLI fallback is also due asks for
interfaces, health and QoS in one login, not three. It has its own cadence
(`qos_interval_s`, default 300; lab devices 30), counted like every other
cadence here on the clock that is never set back, and it does not look at
whether SNMP answered: SNMP carries no QoS, so a device whose interfaces are
polled over SNMP every minute is still logged in to every five. Where the
last read that worked found no policy at all, which is so on most switches
and stays so, the next one is `tables_slow_interval_s` later (a lab device
keeps its 30 s, where nobody counts the logins), or when somebody asks with
`monitor.poll_now`. A device is asked only if its profile defines the kind and it has a command line
(`transport` other than `none`); and, like the CLI fallback, not while it
does not answer the poll's reachability probe. A session that is only for
QoS waits at most five seconds for another automated session on the device
(a change, a backup, a collection) to finish, where one that stands in for
SNMP waits as long as any caller does: the poll it sits in has usually read
the device over SNMP already, and its results, its slot and its share of the
concurrency are not held behind somebody's change. Past the wait the read
is a failed one, and the coverage says the device was busy.

**The interval** is the device's own, by `rates::interval`, the rule the
interface rates use. The uptime is the one the session itself reads when it
reads one — it was taken beside the counters — which it does whenever the
CLI fallback is due in the same poll, and whenever SNMP has not just
answered (`health` is then asked together with `qos`). On a device whose
SNMP answered, the session asks for QoS alone and the uptime is the
`sysUpTime` that poll has just read: to the hundredth of a second, and for
no further command. A device that prints no uptime leaves the poller's
clock. A device that restarted, a read after one that failed, a different
source of the uptime than last time, and the first read of all have no
interval. The counters are kept in memory only and apart from the interface
counters, which have another source and another cadence.

**The rates**, per class, from two readings of the row's counters
(`nocturne_drivers::model::QosClass`). All of them are read off text, so
none wraps: one that went down was cleared, and what it measures is a gap
for that class while the other counters keep their rates.

| Series | From | Written |
|---|---|---|
| `qos.bps` | `bytes` | when the interval and the counter were measured |
| `qos.drop_ps` | `dropped_packets` | the same |
| `qos.queue_drop_ps` | `queue_dropped_packets` | the same — so never for a platform that keeps one drop counter, nor for a class that has a policer and no queue |
| `qos.drop_pct` | `dropped_packets` over `packets` | the same, and only when a packet was offered in the interval and no more were dropped than offered |
| `qos.queue_len` | `queued_packets` | at every read that prints it: a gauge needs no interval |

`packets` is what the device classified into the class, before anything is
dropped from it, so the drops are among them and the share is drops over
packets. No share is given of nothing offered (an idle class has no drop
percentage, not 0 %), nor where more was dropped than offered: that is a
packet counter that leaves drops out, and a percentage built on it would be
a guess at what the device means.

**The instance** is `<interface>|<in|out>|<policy>/<class>`, and it reads
back to exactly those four names although interface names are full of
slashes, policies are named after interfaces (`AutoQoS-Policy-Se0/0/0`) and
a RouterOS queue can be called anything. The separators are found from the
outside in: the interface ends at the **first** `|`, so a `|` in an
interface name is written `%7C`; the direction is `in` or `out`; the class
begins after the **last** `/`, so a `/` in a class name is written `%2F`;
the policy is everything in between, exactly as the device spells it. A `%`
in the interface or the class is written `%25`. Names without those
characters are spelled as they are, so `GigabitEthernet0/0|out|WAN-QUEUE/VOICE`
is what it looks like (`qos::instance`, `qos::parse_instance`). A consumer
that splits at the first two pipes and the last slash without undoing the
escapes still gets the right four parts, with `%2F` where the class has its
slash.

One spelling can name two classes: a child policy used under two classes of
one parent (`class VLAN10` and `class VLAN20`, each with `service-policy
PER-VLAN`) puts `PER-VLAN/VOICE` on the interface twice. Where that happens
the classes that have a parent are written with it before the policy —
`Gi0/1|out|VLAN10/PER-VLAN/VOICE` — and only there, so every other class
keeps the plain spelling. Classes that even that does not tell apart (the
same in interface, direction, policy, class and parent) get no series and no
rates: which of two counters held from last time belongs to which is not
known. They are still in the table, with their counters. `QosStatus.instance`
is the instance the row's series are under, or `null` when it has none, so
nothing has to rebuild the spelling to chart a row.

**The table and the cap.** `monitor_qos` holds every class of the last read
of every device, in a stable order — interface (natural order: `Gi0/2`
before `Gi0/10`), direction (`in` first), policy, class, parent — which is a
function of the names alone, whatever order the device lists in. Series are
written for the first `qos_max_series` classes of that order that can have
them (default 256, so at most 1,280 series a device). The rest have their
rates in the table and `instance: null`; the device's coverage says
`series_capped: true` with `classes` and `series`. Alert rules and
`metrics.*` see series, so a class past the cap is listed, is shown as
dropping, and is not alerted on.

A page carries on from the place its last row has among the names, not
from a position. Each read replaces the device's rows, and on a router with
a queue per subscriber some have come or gone at every read: a class that
came or went before the reader's place would move every position after it,
and the next page would repeat or skip as many classes. So a class that is
there before and after a read between two pages is listed exactly once, one
that arrived after the reader's place is listed, and one that left before
the reader got to it is not. The cursor is opaque; it holds the names it
stopped at, so it is as long as they are.

**What the absence of rows means** is the coverage `monitor.qos` returns
with every page, one entry per device:

* `unsupported` — nothing can be asked: the profile has no QoS read, or the
  device has no command line. Decided from the device as it is now; rows
  read under a profile it no longer has are deleted at its next poll.
* `never` — it can be asked and has not been yet. `unverified` is already
  the profile's, so a screen can say it above an empty table.
* `ok` — the last read worked, at `at`. No rows is then an answer: no policy
  is attached. `error` is `null`, or what the read could not place and left
  out, in the collector's words (a row that does not say which way it
  faces): the rows that are there are sound, and nothing was dropped
  without a word.
* `failed` — the last read did not work, at `at`, and `error` says why.
  Also when the read was due and the device was not answering, so that it
  was not asked: once, when it stops answering, not at every poll after.

**A failed read** writes no sample, drops the counters held (the read after
it is a baseline, not a rate across the hole), and takes the rates off the
device's rows while keeping the rows: the classes are still the last ones
known and their counters still what was read at the row's `at`, but what
they are doing now is not known, and a rate left standing would go on saying
"dropping 40 a second" for as long as the read kept failing.

**`problem_only`** lists the rows whose `dropping` is true: classes that are
losing packets to congestion as far as the device can tell. That is
`queue_drop_ps` above zero or, where the row says nothing to tell
congestion from policing (no queue counter and no policer counter: one drop
counter for the class), `drop_ps` above zero. A class whose drops are all a
policer's is not: the flag is on the row so that a screen does not have to
work this out from counters it is not given.

**The rule.** `builtin.qos_class_dropping`, "QoS class is dropping
(congestion)": `qos.queue_drop_ps` above 10/s for 300 s, clearing below 1/s,
severity `medium`, editable and disableable like the others. It is an
ordinary threshold rule, so its alerts are raised, counted, muted, held back
for lab devices and resolved by the one path every alert takes. The QoS
measures are among the poll's measures only at a poll that read QoS; at the
polls in between the rule has nothing to judge and neither fires nor
resolves. A read that worked also says which classes exist, measured or not,
and every threshold rule whose metric begins `qos.` goes by it: a class that
is there with no value at this read — a counter cleared, the read after a
restart or after a failed read — is a gap, and its alert stays as it is
rather than being resolved as no longer reported (and raised again as a new
alert after its `for_s`); a class that is not there is gone, and its alert is
resolved, also when no class at all is left: the policy taken off the
interface, or the device's type no longer having the read. A class pushed
past the cap has no series and is resolved the same way. There is no
built-in rule on `qos.drop_ps`: a policer that drops is the policy working. A
class that holds a child policy counts its children's drops, so one
congested class under a shaper is over the threshold twice, on its own row
and on the shaper's.

Names are the device's, and nothing limits their length or what they hold:
a RouterOS queue is named by whoever configured it, a dynamic one after a
subscriber's login. A name with every separator in it, an empty one or one
of a hundred thousand bytes is listed, charted, paged and judged like any
other; matching a rule's instance glob against it is linear in its length.

## Service checks

One reachability verdict per device is not enough: "the web server on
10.0.0.5 is down but the box answers ping" is a different fact, and a
different alert. A **service check** is a named check attached to a device,
with its own parameters, interval, timeout, state, history and alert. A
device acquires none by itself — a check exists because somebody asked for
it.

Kinds and parameters (`CheckSpec`, tagged by `kind`):

| Kind | Engine | Parameters |
|---|---|---|
| `icmp` | `ping::ping` through the poller's `Reachability` | `count` (1–16, default 3), `loss_pct_down` (0–100, default 100; `0` means *any* loss is down, never that no loss is) |
| `tcp` | `tcp::check` | `port` |
| `dns` | `dns::lookup`, asked **of the target** | `name`, `record` (default `A`), `expect`, `port` (53) |
| `http` | `http::check` | `path`, `port` (80), `method`, `expect_status` (default any 2xx/3xx), `expect_text`, `follow_redirects` (3) |
| `https` | `http::check` over TLS | the same, plus `verify_tls` (true), `warn_days`, `port` (443) |
| `tls` | `tls::inspect` | `port` (443), `sni`, `require_trusted` (true), `require_hostname` (true), `warn_days` |
| `ntp` | `ntp::query` | `port` (123), `max_offset_ms` |
| `snmp` | the device's own SNMP session | `oid` (default `sysUpTime`); no `host` |

A check's `host` is empty by default, meaning the device's own address; set
it for a service on a virtual address or under a name. An `snmp` check cannot
have one: it goes over the device's own session, to the device's address and
SNMP port with the device's credential, so a host on it would be a target the
check claimed and never contacted. `checks.save` refuses it (`invalid`); a
host left on a stored SNMP check by a version that accepted one is ignored
when the check runs (it does not get the check past the simulated-device
guard either) and dropped when the check is next saved. Interval 5 s–24 h
(default 60); timeout defaults per kind and may not exceed the interval. No
request headers are stored: one of them would eventually carry a token.

**Five states** (`CheckStatus`), because three cannot tell the truth:

* `unknown` — it has never run. Nothing is known.
* `up` — it ran and the service answered properly.
* `warning` — it ran, the service answered, and something it measures is
  inside its warning margin: a certificate that expires in nine days.
  Available now, and **counted as up** in every availability figure.
* `down` — it ran and the service did not answer, or answered wrongly (a
  503, an `NXDOMAIN` from the server that should serve the name, a
  certificate that expired yesterday, a stratum-16 time server). The
  measurement is kept: a 503 still has a response time and a status.
* `cannot_run` — the check could not be attempted at all: no credential
  (`no_credential`), one that is in a locked vault (`vault_locked`; it runs
  as soon as that is open), nothing to aim at (`no_address`), a name that will not
  resolve (`dns_resolve`), a machine that may not send ICMP (`permission`),
  a simulated device (`sim`), parameters that are not valid (`invalid`), an
  object the agent does not have (`snmp_no_such_object`). This says nothing
  about the service. It is **never** an outage, it writes **no** `check.up`
  sample, and it does **not** resolve an open outage alert — "we cannot tell
  any more" is not "it recovered".

Each state carries a stable `code` and the engine's own sentence as
`message`, plus the measurements the run produced (`CheckFacts`: loss, HTTP
status and final URL, DNS rcode and record count, NTP offset and stratum,
certificate subject / issuer / `not_after` / days left / trusted, TLS
protocol, the SNMP value). Every field is `null` until something measured it.

Metrics, with the **check's id** as the instance so that renaming a check
does not split its series: `check.up` (1/0, only for a run that reached a
verdict), `check.rtt_ms`, `check.cert_days`, `check.loss_pct`. Charted
through `metrics.query` like anything else.

History is the **changes**, not the runs: one row per transition with the
previous status and how long it had lasted (`held_s`), which is what answers
"when did it last go down and for how long" without keeping every run for
ever. `checks.history` adds a summary whose five figures are kept apart —
`up_s`, `warning_s`, `down_s`, `cannot_run_s`, `unknown_s` — and
`availability_pct = (up + warning) / (up + warning + down)`, which is `null`
when nothing in the window was measured. Time that could not be measured is
excluded from it rather than counted as either.

Keeping only the changes makes every figure an inference — "up from nine to
ten" rests on the runs in between having happened — so the history has rules
for where the inference stops. **Time nobody measured is `unknown`, never the
last status:**

* **A watch that was broken is closed where it broke.** When a run begins
  more than `2 × interval + timeout + 30 s` after the previous one ended
  (one run may be late or skipped; two may not), nobody was looking in
  between: the application was closed, the machine asleep, the check or its
  device's monitoring switched off. The run first appends a row
  `previous → unknown` dated at the **last run** (code `not_measured`), then
  records itself with `previous = unknown`, `held_s = null` and `since` =
  now. So `down` at 18:00, application closed, `up` at 09:00 reads as an
  outage seen until 18:00 and fifteen hours unknown, not as fifteen hours of
  downtime. A status found again after such a gap is a new change (a `down`
  before and after it counts twice in `down_count`: nothing says it was one
  outage). The device's timeline gets a line for the run only if it found
  something other than what was last heard.
* **An edit is not a hole, and does not hide one.** The silence is counted
  from the last run or, if it is later, from the last time the check was
  saved while switched on: a save is when a cadence begins (the scheduler
  gives a saved check a fresh slot in its interval), so an hourly check made
  a one-minute check forty minutes after it ran has not gone forty minutes
  unmeasured, and its `since` does not start again. That is only sound
  because `checks.save` closes a hole that is already there when it is
  called, judged by the cadence the check had until then: it appends the
  same `previous → unknown` row at the last run and leaves the state
  `unknown` (keeping `last_ok_at` / `last_down_at`) until the next run. A
  check renamed in the morning before its first run does not vouch for the
  night. A save that leaves a check switched off moves nothing: a check
  that is off has no cadence to restart.
* **The stretch after the last change** in a window is closed by the next
  change on record when there is one after the window: the status lasted
  until then, as between any two rows, whatever the check is doing now (a
  check repointed last week still says how it spent the week before).
  Where there is none the summary closes it itself, since no row does: the
  status counts up to `until` only while the check is being watched (below)
  and its last run — or last save, as above — is no older than that same
  allowance, and otherwise up to the last run. A check switched off for
  three days has three days of `unknown`, not three days of whatever it last
  said.
* **Pointing a check somewhere else** — a different kind, host, port or
  device — drops what it found and appends `previous → unknown` (code
  `repointed`) at its last run. The history rows stay with the check; when
  it moves to another device they are re-homed to it.
* **Pruning keeps what a window needs.** The hourly pass deletes changes
  older than `check_history_days` except, per check, the newest of them:
  that row is the status the retention opens on. (It also deletes rows whose
  check no longer exists.) Where a window still opens before the oldest row
  — an installation pruned by an earlier version, a window longer than the
  retention — the oldest row's own `previous` and `held_s` are used, and
  with no row at all the check's `since`: a check that has been up for a
  year reads as up, not as unknown.
* **The summary is added up from every change in the window**, whatever
  `limit` is. `events` is the newest `limit` changes (default 500, at most
  5,000), oldest first, with `events_total` and `truncated` beside it; to
  page back, ask again with `until` just before the oldest row returned.

A run records against the definition it was started from. If the check was
edited, repointed or deleted while its probe was out, the result is dropped:
no state, no history row, no sample, no log line, no rule evaluation.
`checks.run_now` reports such a check with an `error`.

Scheduling is the existing poller's: the same one-second tick, the same
`jitter` hashed from the id so a thousand checks do not all run on the first
tick, and the same concurrency semaphore, so service checks cannot escape
the cap by being a different kind of work. A check already running is not
started again.

**A check is watched** when it is switched on, its device has
`monitor.enabled`, and `monitoring.enabled` and `monitoring.checks_enabled`
are on (`checks::watched` — the one place this is written). Switching
monitoring off for a device switches off everything about it, and everything
that asks whether a check is live asks the same question:

* the scheduler does not run an unwatched check;
* `checks.run_now` does not either: it lists the check with `skipped`
  (`disabled`, `monitoring_off` or `checks_off`) and a sentence, and counts
  only what it ran — a run by hand would record a verdict and raise an alert
  that no later run would ever take back;
* `monitor.status` counts it under `disabled`, whatever it last found, and
  it is not among the `checks` / `checks_blind` problems;
* `checks.history` stops crediting its last status with time (above);
* the rules say nothing about a device whose monitoring is off, and what
  they had open on it is resolved when it is switched off (see Evaluation).

What a check last found stays on the check (`checks.list` still shows it,
with its `last_run_at`); it is a record, not a claim about now.

Alerting goes through the rules engine, with its hysteresis, `for_s` damping,
maintenance windows and device-down suppression. There is no second alerting
path.

What a check found **before its device came back from being down** is not a
verdict on the device that came back. While a device is down its checks go
`down` too and are recorded without an alert (one cause, one alert); the
poller is then usually first to see the device answer, and judging the
stored `down` at that moment would raise a service-down alert per check
after the outage is over. So a check whose `last_run_at` is older than the
device's last down→up transition (`DeviceRecord.up_since`, stamped when the
device is declared up) yields no verdict — it neither raises nor resolves —
until the check's own next run, on its own schedule.

## RPC (contract)

| Method | Params → Result |
|---|---|
| `monitor.status` | → `{enabled, devices_monitored, polls_per_min, last_cycle_ms, ping_method, checks: {total, up, warning, down, unknown, cannot_run, disabled}, problems: [..]}` — `problems` has `checks` for what is down and `checks_blind` for what cannot run, counted apart because a blind spot is not a failure; `disabled` is every check that is not being watched (switched off itself, or by its device's or the installation's monitoring switch), and those are in none of the other figures. `vault_locked` comes first when something waits for a locked vault, with the sentence that says how much does and `count` the devices: one problem for the one cause, and none for each device it is the cause for |
| `monitor.poll_now` | `{device_ids}` → `{job_id}`. The job's result is `{polled, up, down, unknown, failed}`: `unknown` is a device that could not be asked because the vault is locked or this machine sends no echo requests, `failed` one whose poll broke down. The job did not work for either (`Job.failed`); when the vault kept any of them from being asked, the whole job has failed and names it as the reason |
| `monitor.device` | `{device_id}` → `{state: DeviceState, health: {cpu_pct?, mem_pct?, temp_c?, uptime_s?, at?}, interfaces: [IfStatus], checks: [ServiceCheckView], sources: {icmp, snmp, cli}}`. A source is `{enabled, ok, at, via, error}`; `at` is when that source was last asked, which for `sources.cli` can be minutes before the last poll; `sources.snmp` can have `ok: true` and an `error`, which then says which health figures the agent's answer could not make (Health over SNMP, above) |
| `monitor.interfaces` | `{device_id?, filter?, problem_only?, sort?, limit?, cursor?}` → `[IfStatus{device_id, device, name, description, admin_up, oper_up, speed_bps, in_bps, out_bps, util_pct, in_err_ps, out_err_ps, at}]` |
| `monitor.qos` | `{device_id?, interface?, problem_only?, limit?: 200, cursor?}` → `{rows: [QosStatus], next_cursor, coverage: {devices: [{device_id, state: ok\|unsupported\|failed\|never, at?, unverified, series_capped, error?, classes, series}]}}` — the current QoS table, one row per class, by device and then in the stable class order. `interface` is matched by any spelling of the name (`Gi0/1`), and `""` asks for the classes attached to no interface. `limit` at most 5,000; `next_cursor` is `null` after the last page and is otherwise passed back as `cursor` (`invalid` for anything else); a read that lands between two pages neither repeats nor skips a class that is there before and after it. The coverage is of the device named, or of every device monitoring watches and any other it still holds a read of, and comes with every page. `not_found` for an unknown device. See QoS |
| `monitor.ifindex` | `{device_id}` → `{at?, interfaces: [{index, name}]}` — the SNMP ifIndex of each interface the agent named, sorted by index, with when the map was last read. `at` is absent (not null) and the list empty for a device that was never read over SNMP. `not_found` for an unknown device. For the trap and flow decoders |
| `metrics.query` | `{device_id, metric, instance?, since, until?, step_s?}` → `{device_id, metric, instance, points: [[t, v]..], step_s, rollup: raw|5m|1h, recorded: bool}` (gaps are gaps). `recorded` says which of two empty answers an empty `points` is: `true` — the series is held and nothing in it falls in this window; `false` — the store holds no point of it at any resolution (the device never recorded it, or all it recorded has aged out), so nothing is known, which is not a quiet window. A read never writes: asking for a series nobody records creates no series row (Polling, *Reading the series never writes one*) |
| `metrics.query_many` | `{series: [{device_id, metric, instance?}], since, until?, step_s?}` → `[Series]`, the `metrics.query` shape, `recorded` included, in the order asked (at most 200). A device that does not exist is a series with `recorded: false`, not an error |
| `metrics.series` | `{device_id}` → `[{metric, instance, latest: [t, v]?}]` |
| `metrics.top` | `{metric, limit?: 10, filter?}` → highest current values across devices/interfaces ("top talkers", "hottest", "busiest CPU") |
| `alerts.list` | `{state?: firing|acknowledged|resolved|open, severity?, device_id?, since?, limit?, cursor?}` → `[Alert]` |
| `alerts.get` / `alerts.ack {id, note?}` / `alerts.resolve {id, note?}` / `alerts.snooze {id, minutes}` | `alerts.resolve` resolves the alert with that id (not whatever is open under its key) |
| `alerts.raise` | `{rule?: String, device_id?, instance?, severity, title, detail?, dedup_key, notify?: [channel_id]}` → `Alert` — for other features (log rules, detections, insights, config). `notify` absent or `null` is the usual routing (every enabled channel), `[]` is nobody, a list is those channels and no others; `not_found` for an id that is not a channel, and then nothing is raised |
| `alerts.clear` | `{dedup_key, note?}` → `{cleared: bool}` — the condition another feature raised an alert for is over: resolves the open alert (firing or acknowledged) under that key, with `note` as its `detail`. `false` when nothing is open under the key. `forbidden` when the open alert belongs to an alert rule. Audited as `alert.clear` when it closed something |
| `alerts.rules.list` / `.save` / `.delete` / `.test` | |
| `checks.list` | `{device_id?, status?: up|warning|down|unknown|cannot_run|problem, kind?, filter?, enabled?, limit?, cursor?}` → `[ServiceCheckView{..ServiceCheck, kind, device, state: CheckState}]` |
| `checks.get` | `{id}` → `ServiceCheckView` |
| `checks.save` | `{id?, device_id, name, spec: CheckSpec, host?, enabled?, interval_s?, timeout_ms?}` → `ServiceCheckView`; `conflict` on a duplicate name, `invalid` for a timeout longer than the interval, a `loss_pct_down` outside 0–100, or a `host` on an SNMP check. Repointing a check (kind, host, port, or moving it to another `device_id`) drops what it found at the old target. A save made after the check had already gone unrun for longer than its cadence allows closes that stretch in the history and returns `state.status = unknown`. The check rules are evaluated at once for its device (and for the one it was moved from), so switching a check off or moving it closes its alert without waiting for a poll. |
| `checks.delete` | `{id}` → `{deleted}`; the rules engine then resolves the alerts it had raised |
| `checks.run_now` | `{id? , ids?, device_id?}` → `{ran, checks: [{check_id, name, kind, status, previous, changed, code, message, rtt_ms, facts} \| {check_id, name, kind, skipped, error} \| {check_id, name, kind, error}]}` — runs inline, bounded by `concurrency`, at most 50. `ran` counts the checks that ran and were recorded. A check that is not being watched is not run: `skipped` is `disabled`, `monitoring_off` or `checks_off` and `error` says which switch. A check edited or deleted while it ran has `error` alone. |
| `checks.history` | `{id, since?, until?, limit?}` → `{current: CheckState, events: [{at, status, previous, held_s?, code, message}], events_total, truncated, summary: {up_s, warning_s, down_s, cannot_run_s, unknown_s, measured_s, availability_pct?, down_count, last_down_at?, last_down_for_s?}, series}` — `events` is the newest `limit` changes in the window, oldest first; `summary` is computed from all `events_total` of them |
| `checks.kinds` | → what a form can offer: each kind with its default timeout and whether it sees certificates |
| `alerts.summary` | → `{open, by_severity, newest, on_screens: {firing, worst}}` — every open alert is counted, however many there are (`alerts.list` gives at most 2,000). `on_screens.firing` counts the open alerts in state `firing` (snoozed ones included: a snooze silences, it does not answer) whose `screens` holds at least one screen channel that exists and is switched on now; `worst` is the highest severity among them, `null` when there are none. It is what the desktop's tray and badge show, so a channel switched off takes its alerts out at once (Notifications, *Screen channels*) |
| `maintenance.list` / `.save` / `.delete` | windows that mute alerts: `{id, name, scope, starts_at, ends_at, recurring?: weekly}` |
| `notify.channels.list` / `.save` / `.delete` / `.test` | `.list` → `[Channel & {refused: String?, locked: bool, held: n}]` by name; `refused` is why nothing is sent to the channel as it is stored (the words of `nothing was sent: <why>`), or why an open vault does not give its secret, or `null` — always `null` for a screen channel. `locked`: its URL or its password is in a locked vault, so nothing is sent to it until that is opened; never for a screen channel. `held` is how many notices would go out then. `.save {id?, name, kind, enabled?, min_severity?, email?, url?, password?, own_network?, screen?}` → `Channel`. `url` (the URL kinds) and `password` (e-mail) go to the vault and are never returned: absent leaves what is stored, `""` clears it. `min_severity` left out of a new channel is `info`, and `high` for a screen channel. `screen` is a screen channel's settings: absent or `null` keeps what is stored (the defaults for a new one), given it replaces what is stored whole, a field it leaves out taking its default; `builtin` is not a parameter. The kind changes only within a family — the URL kinds, e-mail, screen. A refusal is `invalid` with `details.field` naming the field it is about (`name`, `kind`, `url`, `own_network`, `host`, `from`, `to`, `starttls`, and for screen channels `password`, `email`, `screen`, `repeat_every_s`, `repeat_max`, `quiet`); nothing is written when a save is refused. `.delete {id}` → `{deleted: true}`; `forbidden` for the built-in screen channel. `.test {id}` → `{sent: true, attempts}`, or `unavailable` saying what happened in words; when the channel as stored may not be sent to, the message starts `nothing was sent:` and says why, and no attempt is made; `unauthorized` with `details.reason: "vault_locked"` at once, with no attempt, when the channel waits for the vault. A screen channel's test sends nothing over the network: it publishes `notify.screen_tested` and answers `{sent: true, attempts: 1}`. See Notifications, below |

```rust
struct Alert { id, rule_id?, rule_name, device_id?, device?, instance?, severity: info|low|medium|high|critical,
    state: firing|acknowledged|resolved, title, detail, value?, started_at, last_seen_at, resolved_at?,
    acked_at?, ack_note?, snoozed_until?, count, muted_by_maintenance: bool, notified_at?,
    notify?: [channel_id],   // what `alerts.raise` named: null = the usual routing, [] = nobody
    lab: bool,               // about a simulated device (a lab's, or any with `transport: sim`)
    dedup_key,
    screens: [channel_id] }  // the screen channels its firing notice went to; [] when none (Notifications)
struct AlertRule { id, name, enabled, builtin, severity, scope: {sites, roles, tags, device_ids, include_lab: false},
    condition: Condition, for_s, notify: [channel_id] }
enum Condition {                                   // #[serde(tag = "type", rename_all = "snake_case")]
    DeviceDown,
    InterfaceDown { only: uplinks|described|all },  // admin up + oper down; `uplinks` = has a collected LLDP/CDP neighbour
    Threshold { metric, instance?: glob, op: gt|lt, value, clear_value? },   // hysteresis via clear_value
    NoData { metric, for_s },
    CheckState { check?: glob, kinds?: [CheckKind], state: down|warning|cannot_run },
    ConfigChanged,                                  // on the event `config.changed`
}
struct QosStatus { device_id, interface, direction: in|out, policy, class, parent?, instance?, rate_bps?,
    bps?, drop_ps?, queue_drop_ps?, drop_pct?,   // null = not measured over the last interval
    queue_len?, packets?, dropped_packets?,      // as last read; null = the platform does not print it
    dropping: bool,                              // what `problem_only` selects
    at, unverified: bool }                       // every key is always present
struct ServiceCheck { id, device_id, name, spec: CheckSpec, host, enabled, interval_s, timeout_ms }
struct CheckState { check_id, device_id, status: unknown|up|warning|down|cannot_run, code, message,
    rtt_ms?, facts: CheckFacts, since?, last_run_at?, last_ok_at?, last_down_at?, runs }
```

Built-in rules (editable copies, can be disabled): device down (critical,
for 0 s after damping), uplink down (high), CPU > 90 % for 5 min, memory
> 90 % for 10 min, temperature > 70 °C, interface errors > 10/s for 5 min,
interface utilisation > 90 % for 10 min, a QoS class dropping to congestion
(`qos.queue_drop_ps` > 10/s for 5 min, medium), packet loss > 20 % for 3 min,
RTT > 5× the device's 24 h median for 5 min, configuration changed (info),
service check down (high), certificate about to expire (low), service check
cannot run (medium, after 10 min — long enough that saving a credential does
not wake anybody; not for a check that waits for a locked vault, which is one
alert of its own, below).

A `check_state` rule is keyed on (rule, device, **check name**), so two
services failing on one device are two alerts, and a rule can name one check
(`check: "web"`) or one kind. It is judged from the checks' stored state, so
the same code answers after a poll, after a single check has run, and for
`alerts.rules.test`. A check that goes `cannot_run` yields *no verdict* for
a `down` or `warning` rule — neither firing nor resolving — which is what
stops a blind spot from reading as a recovery. For the same reason a `down`
run yields no verdict for a `warning` rule: a timeout while the web server
restarts has learned nothing about the certificate. The exception is
`tls_expired`, a run that did see the certificate: it is no longer *about*
to expire, so the warning clears and the down rule takes over.

Evaluation: after each poll for the polled device, and after each service
check for that device's check rules. An alert is keyed by (rule, device,
instance): it fires once, counts repeats, resolves itself when the condition
clears (with `clear_value` hysteresis), and re-fires as a new alert after a
resolve. A metric may be a pattern (`if.*_err_ps`), and then several series
belong to one instance, errors in and errors out of one port. They are judged
together before anything fires or clears: the condition holds while it holds
for one of them, and the alert names the one furthest over; it is over when
every one is clear; one without a reading decides nothing, so it neither
raises the alert nor ends it. When the instance itself is gone (a port that
is no longer reported), its alert and its wait end. When a device is down, its interface/threshold alerts are not raised
(one cause, one alert). Lab devices alert only when a rule opts in — and
whoever raises it, an alert about a lab device is announced only when
`notify_for_lab` says so (see Notifications).

**The rules stand down where they no longer look** (`rules::stand_down`). An
alert is a claim that something is wrong now, kept true by the next poll or
run. There is no next one when `monitor.enabled` is switched off for the
device, and none when the rule is switched off, deleted, or no longer covers
the device — its scope was edited, or the device moved to another site, role
or tag — or no longer looks at that part of it: a threshold made to watch
fewer instances (`Gi*` instead of every port), or a rule made into one about
configuration changes. Whatever the rule has open there is then resolved, with a note that
says which of these it was, and its resolved notice goes out if its firing
notice did: whoever switches a rule off to have quiet has quiet, on every
screen, and no incident stays open in a chat or a pager. The monitor's event
task does it, on `devices.changed` and on `monitor.status_changed {what:
"rules"}`, not the call that saves the rule, which answers at once however
many alerts there are to end. It is done again at the end of every
evaluation, on the device and the rules as they are by then, so an alert
raised by an evaluation that was under way does not outlive its rule; and
`monitor.poll_now` and `checks.save`, which still evaluate a device whose
monitoring is off, raise nothing on it.

Alerts raised by other features through `alerts.raise` are left alone. So are
configuration-change alerts, a record of something that happened, until their
rule is deleted. A rule that is deleted leaves the channels it named on the
alerts it has open (`Alert.notify`): the end of each goes to whom the rule
told, and not to everybody, whoever ends it and whenever. Switched on again,
a rule or a device starts from the next poll and the next run, and a
condition waits out its `for_s` from nothing.

**A deleted device's alerts end before they go** (`alerts::forget_device`).
Its alerts are dropped with it, and the open ones are resolved first, whoever
raised them, with a note that says why: `alerts.changed` for each, and the
resolved notice of those whose firing notice went out. Dropped without a
word, an alert would leave every screen it rang on ringing about a row that
is no longer there to acknowledge, and an incident in a chat or a pager that
never closes. None comes after them: raising asks, inside the transaction
that writes the alert, whether the inventory still has the device
(`not_found` otherwise), so an evaluation that was under way when it was
deleted adds nothing.

**What was not heard is looked for.** All of this, a device deleted or taken
off monitoring and a rule that stopped looking, is heard of from the event
bus, and an event can be missed: the application closes a moment after the
click, or the bus has dropped it by the time this feature gets to it (it
keeps so many, and one busy terminal fills it). So what the open alerts are
about is compared with the inventory and the rules at every start and
whenever this feature has fallen behind the bus, and what those events would
have ended is ended then.
An inventory that cannot be read is not a device that is gone: its alerts
stay.

**One key, one open alert** holds under concurrency: looking for the open
alert and writing the new one (or the counted one, the acknowledged one, the
resolved one) is a single store transaction. Polls and checks finish on
different threads; `alerts.raise` can be called from anywhere.

**A sighting is a measurement.** `count` goes up once per observation, and
`last_seen_at` is when the condition was last observed. A check rule judges
a stored verdict, so its findings carry the run's time (`observed_at`):
evaluating the same run again — the next poll, another check on the device
finishing — counts nothing and publishes nothing (it can still send a firing
notice that was being held back, below), an all-clear older than the alert's
last sighting does not resolve it, and a sighting older than the last resolve
does not raise it again. So an alert resolved by hand stays resolved until
the problem is *measured* again, not until the next poll. An alert resolves
as of the observation that cleared it when that is later than the
evaluation's own time (a poll's evaluation is dated when the poll set out,
and a check may have run since): `resolved_at` is never earlier than the run
that cleared it. `alerts.raise` has no `observed_at`: every call is a
sighting.

**Muting is decided when a notification is due, not when the alert is
raised.** Maintenance windows and snoozes hold back the *firing* notice and
never the record:

* the firing notice goes out the first time the alert is looked at (the
  raise, any later evaluation that still finds the condition, whether or
  not it counts as a new sighting, or the scheduler's pass below) while it
  is still `firing`, no window covers its device and it is not snoozed;
  `notified_at` records when: the moment the notice went out, not the one at
  which the poll behind it set out, which for a slow device is minutes
  earlier (and where `started_at` is). An outage that starts inside a window
  and outlasts it is therefore announced at the first look after the window
  closes — once. For a check rule that is the device's next poll or the
  next run of any of its checks, not the check's own next run, which can be
  an hour or a day away. Deleting a window or cancelling a snooze has the
  same effect at the next look. An alert somebody acknowledged while it was
  muted is not announced afterwards: a person has it.
* **a look is about the alert's own device.** `alerts.raise` takes any key
  with any `device_id`, so a call can land on an open alert while naming
  another device, or none. That call is a sighting — counted, with its
  detail and severity — and decides no notice: the windows and the lab
  setting it asked about are not the alert's. `muted_by_maintenance` stays
  as it was, and the scheduler's pass, which asks about the device the
  alert is about, pays what is owed. Without this a second raise that left
  the device out announced an alert a window over that device was holding
  back — or one about a lab device.
* **an alert nothing looks at again still gets its notice.** A
  configuration change is its own alert per version; a log rule or a
  detection raises once; a threshold alert sitting between its two
  thresholds is evaluated without being sighted. So every 15 s the
  scheduler passes over the alerts that are open, `firing` and never
  announced, and sends the notice of each one that nothing holds back any
  more — at most 15 s after the window closes or the snooze runs out,
  whether or not anything else ever looks. It asks the same question a
  sighting asks, in the same place (`alerts::announce_if_due`), sets
  `notified_at` and publishes `alerts.changed` with `notification:
  "firing"` like any other announcement, and goes to the channels the
  alert would have gone to: the ones `alerts.raise` named, else its rule's
  as the rule stands now. The cadence is a difference of two readings of
  the clock that cannot be set back, like the rest of the scheduler, and
  it runs with `monitoring.enabled` off too (other features still raise
  alerts then). Its cost is bounded: it reads from an index that holds
  only the alerts still owing a notice, and at most 200 of them a pass,
  carrying on from where the last pass stopped — so a thousand lab alerts
  held back for as long as `notify_for_lab` is off cost a pass 200 rows
  and delay another alert's notice by a few passes at most. The pass names
  that index, so it can never quietly become a scan; for the same reason
  the index is made again at start when the one in the database was
  created with another condition (a pass that cannot use its index fails,
  and would leave every held-back notice unsent).
* one alert waits for more than that: a rule's alert last seen **before the
  application started**, about a device the scheduler polls and has not
  polled yet since. What the rules knew when the application was closed can
  be hours old; the device's first poll either sights the problem again
  (which announces it) or finds it gone and resolves it silently, and the
  pass does not announce it a few seconds earlier on yesterday's knowledge.
  An alert raised since the start, an alert no rule owns and an alert about
  a device nothing polls do not wait.
* the resolved notice goes out exactly when the firing notice did
  (`notified_at` is set), whatever window or snooze covers the alert by then:
  it closes an incident people already have open in a chat or a pager. An
  alert that was never announced resolves silently.
* `muted_by_maintenance` is a record of the last sighting, announcement or
  resolve, not a live answer; in between it can be out of date.

**A notice for a channel behind a locked vault waits** (`held.rs`,
collection `monitor_held`, one for each alert and channel, across restarts).
Where a channel's URL or password cannot be read there is nothing to try
three times and give up on: a firing notice goes out once, and an outage that
began while the vault was locked would never have been announced to it. The
alert counts as announced (`notified_at`, the `notification` of
`alerts.changed`), since the channels without a secret and the desktop have
it. Within a second of the vault's opening each channel is sent its own,
the oldest first and one after another, and each is looked at again before
it goes: a firing notice whose alert is over is dropped, and one that
somebody has acknowledged since is not sent; one a window or a snooze has come
over waits for that as well; `min_severity` and `enabled` are asked as they
stand then. When an alert ends of which the channel was never told, because
its notice still waited or was not sent for one of these reasons, its end is
not sent either: that it is over would be the first the channel hears of it.
So such a notice is kept, and not counted in `held`, for as long as the alert
is open. The end of an alert the channel was told of waits like any other.

**A vault that stays locked is one alert** (`monitor:vault_locked`, rule name
"Vault", medium): "The vault is locked", with how many monitored devices are
not read and how many channels send nothing. It is raised ten minutes after
the locking was first seen, when something does wait for the vault, reaches
the channels that need no secret, and ends when the vault is opened. Closed
by hand it stays closed until the vault is locked anew. A device counts when
something is read from it with a secret: a poll over SNMP, a login, or an SNMP
check on a device that is only pinged. With monitoring switched off none does.

**An alert about a lab device reaches no channel unless `notify_for_lab` is
on** (default off). A lab is where things are broken on purpose. The alert
is raised, counted, listed and shown like any other (`lab: true`); only its
notice is held back, by the same function that holds one back for a window
or a snooze — the one place this is decided, for every source: the
monitor's own rules, `alerts.raise` from the log rules, the detections and
the insights. A lab device is an inventory device with `lab` set or with
`transport: sim`. A `notify` list on `alerts.raise` does not get round it,
nor does a rule's own channel list, a window closing, a snooze running out,
a restart, or a later raise under the same key that names another device or
none (above); and an alert that was never announced resolves without a
notice, so its end is no way round either.
Like a window, the setting is asked when a notice is due, not when the alert
is raised: switching it on announces, at the next look or the next pass, the
lab alerts that are still firing and were never announced, and switching it
off leaves an alert that *was* announced with its resolved notice. While it
is off, `alerts.changed` carries `notification: null` for a lab alert at
every change, so the desktop shell — which shows a system notification for
the one event whose `notification` is `"firing"` — shows none; with it on,
a lab alert's events are those of any other alert.

**Who is told** (`alerts.raise {notify}`). Absent or `null`: the usual
routing, every enabled channel whose `min_severity` admits the alert. A
list: those channels and no others (still subject to `enabled` and
`min_severity`); an id that is not a channel is refused, because an alert
that quietly reached fewer people than its caller meant is found out during
the outage it was for. `[]`: nobody — the alert is recorded and shown,
`notified_at` stays null for good, `alerts.changed` never carries a
`notification` for it (so the desktop shell stays quiet too), and it
resolves without a notice. The choice is kept on the alert (`notify`),
because its notice can be due long after the call that named the channels:
when a window closes, and again when `alerts.clear` — which names none —
resolves it. Until the alert has been announced the latest raise decides;
after that the audience stays, so the resolved notice reaches the people
who got the firing one. A channel deleted since is simply no longer sent
to; the alert does not fall back to everybody. A raise under a key whose
open alert belongs to an alert rule counts a sighting of it, as it always
has, and cannot change who that alert is announced to: when that raise is the
look that pays a notice held back, the notice goes to the rule's channels and
no others. Nor the other way round: a rule that finds an alert raised by hand
open under its key sights it and closes it like its own, and the notices of
that alert — its end included — go to everybody, or to whom the raise named,
not to the channels the rule names. (Nothing in the application raises under
a rule's key; a script can.)

**Taking an alert back** (`alerts.clear`). A feature that raised an alert
because of something that has an opposite — a neighbour lost and found, a
link down and up — clears it under the same `dedup_key`. That resolves the
open alert, firing or acknowledged, with the note as its detail and its
resolved notice if its firing notice went out; the audit entry
(`alert.clear {alert_id, severity}`) says a condition ended, not that a
person resolved it, and holds neither the title, the key nor the note,
which can all carry text a device wrote. It answers `{cleared: false}`
when nothing is open under the key — a clear that arrives twice, or for
an alert a person already resolved, is not an error. **It cannot close an
alert an alert rule owns** (`rule_id` set): a rule's alert resolves when
the rule's own condition clears, and a feature that could close it by
naming its key (`rule:<rule>:<device>:<instance>`) would hide an outage the
rule still sees. That is refused with `forbidden`, checked again inside the
transaction that resolves. A raise and a clear of one key that arrive
together are each one store transaction: every raise is a sighting of
exactly one alert, every `cleared: true` closed exactly one.

Notifications: channel kinds `webhook` (generic JSON POST), `slack`,
`teams`, `discord` (their incoming-webhook formats), `email` (SMTP with
STARTTLS — only if it can be done with rustls + ring and no C dependency;
otherwise leave it out and say so), and `screen`, which sends nothing over
the network: open Nocturne windows listen to it (*Screen channels*, below),
plus the event `alerts.changed` that the desktop shell turns into a system
notification. URLs and SMTP passwords live in the vault
(`monitor:channel:<id>:secret`), never in documents. A notification failure
is retried with back-off (3×) and recorded, never blocks polling. What a
delivery writes on its channel is `last_sent_at` and `last_error` and nothing
else, in one statement (`db::record_delivery`): somebody who switches a
channel off in the middle of a storm is not undone by the notice that was on
its way, and a channel deleted then does not come back.
`notify.channels.test` sends a clearly marked test message. A save is audited
(`notify.channel.save`) with the kind, whether the channel is on, its
`min_severity`, the own-network mark and a screen channel's settings — "why
did nothing ring last night" is answered there — and never with the secret.

```rust
struct Channel { id, name, kind: webhook|slack|teams|discord|email|screen, enabled, min_severity,
    email?: {host, port, starttls: auto|required|never, username, from, to: [String]},
    own_network: bool,      // the webhook's receiver is on the person's own network; false by default, always false for e-mail and screen
    has_secret: bool, last_sent_at?, last_error?, created_at, updated_at,
    builtin: bool,          // shipped with Nocturne (`builtin.screens`): edited and switched off, never deleted
    screen?: ScreenSettings }   // a screen channel's; null for every other kind
struct ScreenSettings {     // every field may be left out of a save and takes its default
    sounds: {critical, high, medium, low, info: siren|alarm|double|chime|none},  // siren, alarm, double, chime, none
    resolved: Sound,        // chime
    repeat_every_s: u32,    // 60; 0 = never, otherwise 30..=3600
    repeat_max: u32,        // 10; 1..=100, the first included
    repeat_min_severity,    // critical
    speak, include_device, include_title: bool,   // all false
    system_notification: away|always|never,       // away
    quiet?: {from: "HH:MM", to: "HH:MM", days: [mon..sun], keep: none|critical} }  // null
```

**Screen channels.** What a screen — an open Nocturne window, a browser
tab or the desktop application — does when an alert fires is specified in
`docs/dev/spec-local-alerts.md`; this feature's part is the channel and
which alerts reach it. A screen channel is listed, saved, tested and
deleted like any other, a rule names it in its `notify` list like any
other, and its `min_severity` keeps alerts below it away; a new one starts
at `high`. It has no URL, password, mail server or receiver, and nothing of
it is in the vault: a save that gives it `url` or `password` (even empty),
`email`, or `own_network: true` is refused naming that parameter, and
`screen` on any other kind is refused (`screen`), as are repeats outside
their range (`repeat_every_s`, `repeat_max`) and quiet hours that are not
`HH:MM`, start when they end or have no day (`quiet`). Quiet days are stored
in order, once each. A kind changes only within its family: the URL kinds,
e-mail, screen.

* *The built-in channel*, `builtin.screens` (*Nocturne screens*: `high` and
  worse, a siren for critical and an alarm for high, critical repeating
  every minute ten times in all, speech off, a system notification while
  the window is away), is there from a fresh installation's first start.
  It can be edited, renamed and switched off; `notify.channels.delete` on it
  is `forbidden`. At every start, after the built-in rules and before the
  scheduler, it is looked for; when it is not there — a fresh installation,
  or the first start of a version with screen channels — every alert rule
  whose `notify` list names channels, and not this one, gets it added, so
  that the desktop keeps showing what it showed for those rules' alerts:
  one audit entry, `alert.rule.screens_added`, with the rule ids, and
  `monitor.status_changed {what: "rules"}`. Then the channel is written
  (`monitor.status_changed {what: "channel"}`). The entry goes before the
  rules it names and the channel last, so a start interrupted in between
  does it again and finds only what is left to add: at worst there is an
  entry too many, never a changed rule that no entry names. Finding the
  channel is the record that this ran: a person can take it off a rule
  afterwards, and it is never added again.
* *Where they are kept.* In a collection of their own (`monitor_screens`),
  the others in `monitor_channels` as before; no method shows the
  difference. A stored document a build cannot read is the whole list it
  cannot read, and both editions open one data folder and are updated apart:
  among the others, the first start of an updated edition would have stopped
  every webhook and e-mail of the other, which does not know the kind. The
  same goes for what a later build stores in turn: screen channels this one
  cannot read cost the screens and nothing else — said in the log, with the
  alert recorded, everybody else told and the open alerts counted — and a
  kind of the others it does not know leaves the screens ringing.
* *Which screens an alert reaches* (`Alert.screens`) is decided once, in
  the transaction that sets `notified_at` (`alerts::announce_if_due`, at
  the raise, a later sighting or evaluation, or the scheduler's pass): the
  screen channels of the alert's audience — the list `alerts.raise` named,
  else its rule's channels as the rule stands then, else every channel —
  that are switched on and whose `min_severity` admits the alert's severity
  then, the highest `min_severity` first, then by name ignoring case, then
  by id (`notify::screens_for`). The channels are read before that
  transaction, beside the windows. It never changes afterwards — not when
  the rule or a channel is edited, not when a later sighting changes the
  severity — so the screens that heard the firing notice hear the resolved
  one. An alert never announced (a window, a snooze, a lab alert while
  `notify_for_lab` is off, `notify: []`) has `[]`, and so does every alert
  announced before screen channels existed: an upgrade rings nothing that is
  already open. A channel deleted since stays in the lists it is in.
* *Delivery.* Nothing is sent to a screen channel: the screens hear the
  notice from `alerts.changed`. Each channel in `alert.screens` is marked as
  sent — `last_sent_at`, and `monitor.status_changed {what: "channel",
  channel_id, ok: true}` — for the firing notice and the resolved one alike,
  in place: no task, no network, no retry, `last_error` stays empty. A
  channel deleted since is skipped.
* *A test* (`notify.channels.test`) publishes one event,
  `notify.screen_tested {channel_id, name}`, which every screen listening
  to the channel plays as a test whether or not the channel is switched on;
  records the channel as sent; is audited (`notify.channel.test`, "Sent a
  test to every screen listening to `<name>`"); and answers
  `{sent: true, attempts: 1}`.

**Where a notification may go.** A webhook URL is usually the receiver's
token, and an e-mail channel holds a mail account's password: both are
secrets, and these rules keep them, and the alerts, from anybody nobody sent
them to. They are the log forwarder's rules (`docs/dev/features/logs.md`),
written again because a feature does not link to another.

* *No proxy.* A webhook is posted straight to its receiver, whatever proxy
  the environment (`HTTP_PROXY`, `HTTPS_PROXY`, `ALL_PROXY`) or the system
  names: a proxy is told where each request goes, the whole of an `http://`
  URL. A channel has no proxy setting.
* *No redirect.* A 3xx is the channel's failure, worded with its status and
  the host it pointed to — `the channel answered HTTP 307, a redirect to
  hooks.example.net, which is not followed` — never the address it gave,
  which can carry a token, nor the answer's text, which usually repeats it.
  An alert goes only to the URL that was given.
* *`http://` only on your own network.* A URL kind's URL is `https://`, or
  `http://` with `own_network: true` — the person's statement that the
  receiver is on their own network, where the URL and the alert crossing it
  as text is their call. An `http://` URL with a user name or password in it
  is refused always. The URL has to be complete (a host, no spaces); it is
  trimmed when saved. These are checked against the URL the channel will
  have once saved — the one given or the one stored, read trimmed as
  delivery reads it, since saves before this one kept a pasted newline — so
  taking the mark away from a stored `http://` URL is refused like giving
  one without it, and ticking it is enough to bring such a channel back
  without typing the URL again. `own_network: true` on an e-mail channel is
  refused.
* *No stand-in client.* A webhook client that cannot be built is a failed
  delivery (`the HTTP client could not be set up`), never the library's
  default client, which would use the proxy and follow the redirects.
* *No log-in in clear.* An e-mail channel logs in (AUTH PLAIN or LOGIN,
  whose base64 is no disguise) only on a session STARTTLS has encrypted.
  `starttls: auto` against a server that offers no STARTTLS sends nothing:
  the channel did not log in, and its test says so in words. `never` with a
  user name or a password (given or stored) is refused when the channel is
  saved; `never` without either is a relay that takes mail without a log-in,
  and is fine. Implicit TLS (SMTPS, port 465) is not supported.
* *No kind change between e-mail and a webhook.* The vault holds a password
  for one and a URL for the other, and either would be handed to a server
  nobody gave it to. Among the URL kinds the kind can change.
* *Errors say what happened, never the secret.* A refusal from the far end
  is quoted (its first 200 characters: `invalid_payload`, `Unknown
  Webhook`), unless it repeats a part of the URL that could be its token —
  `Cannot POST /hooks/T0/B1/<token>` — and then it is not. A refused log-in
  step is named (`the password`), never quoted.

A channel stored before a rule existed and breaking it — an `http://`
webhook nobody marked, an e-mail channel set to `never` with a user name —
is not sent to rather than silently used. Its test answers `unavailable`
with `nothing was sent: <why>`; each delivery records the same in
`last_error` and writes `Nothing was sent to the notification channel
`<name>`: <why>` to the event log. Such a refusal is not retried: it depends
on the channel as stored, and only an edit changes it. The audit entry of
the test says `A test message to `<name>` was not sent`. So that nobody
learns of it from the first alert that was lost, `notify.channels.list`
gives each channel `refused`: the same `<why>`, worked out for each answer
from the channel as stored, or `null` — and the channel screen shows it. The
same place says that a channel's secret cannot be read, in the vault's own
words. Behind a locked vault that is no fault of the channel, and `locked`
says it instead, with how many notices wait (`held`). The list itself answers
all the same, because the screens take their sounds from it, and an alarm
that needs no secret must not fall silent over a webhook that does.
A save that succeeds drops a `last_error` that was such a refusal: it has
just passed the rules the refusal named, and the stale words would tell the
person to do what they have just done.

Events (contract): `devices.state` (from the core), `monitor.polled
{device_id, at, ok}` (`ok: null` for a poll that says nothing about the
device), `monitor.interfaces {device_id}` (interface table
changed), `monitor.qos.updated {device_id}` (what `monitor.qos` answers for
the device changed: a read replaced its rows, a read that failed took their
rates away — once for a device that stays unreachable — or its rows were
dropped because it can no longer be asked), `alerts.changed {alert, notification}`, `monitor.status_changed`
(`what` is `rules`, `maintenance`, `channel` or `checks`; with `channel_id`
when a notice for that channel starts to wait for the vault or no longer
does), `checks.ran
{check_id, device_id, name, kind, at, status, previous, changed, code,
rtt_ms}` after every service-check run, and `notify.screen_tested
{channel_id, name}` when a screen channel is tested — every screen listening
to it plays a test.

`alerts.changed` is published for every change to an alert (raised, counted,
announced late, acknowledged, snoozed, resolved). `notification` is
`"firing"` on the one event at which the firing notice became due and was
handed to the channels
(whether or not any channel is configured), `"resolved"` on the one at which
the resolved notice was, and `null` otherwise — so a consumer that shows its
own notification (the desktop shell) honours maintenance windows, snoozes,
late announcements, the lab setting and `notify: []` by looking at this
field alone, rather than at `count == 1`, at `muted_by_maintenance` or at
`lab`. Which screens the notice went to is `alert.screens`: a screen, and
the desktop shell, sounds or shows a notification only for an alert whose
`screens` names a screen channel it listens to. So an alert raised with its
own list of channels reaches the screens only through a screen channel on
that list — naming channels means those and no others, for screens as for
e-mail — although the event still says that a notice went out.

Alerts stored before `notified_at` existed are given one at the first start
with this version: the time they were raised, unless their last sighting was
inside a maintenance window. That is what the earlier code did, and it keeps
an upgrade from announcing every open alert a second time.

## Tests

With an injected clock and fake probes (make the ping and SNMP layers
traits so tests drive them): damping and transitions; jitter and the
concurrency cap; counter-delta maths incl. wrap (32 and 64 bit) and reboot;
gap handling; each condition incl. hysteresis, `for_s`, `NoData`, device-down
suppression of child alerts, maintenance, snooze, re-fire after resolve;
`alerts.raise` dedup, also under concurrent callers on a multi-threaded
runtime, with rule evaluations of one device overlapping and with
acknowledgements landing among sightings (several rounds each: one round
lets a non-atomic raise through too often on a busy machine); a stale
all-clear and a stale sighting arriving after the alert has moved on;
`alerts.resolve` by id with two alerts under one key; a notice held back by
a window or a snooze and sent at the first evaluation after it (also when a
slow check has not run again), a resolved notice paired with its firing
notice, and the `notification` field of `alerts.changed`; an alert raised
once inside a window (through `alerts.raise`, and a configuration change)
announced by the scheduler's pass after it with nothing else looking, to
the channels its rule names, once, and its end announced too; a snooze
running out the same way; nothing announced for an alert acknowledged,
resolved or cleared while it was held back; a rule's alert from before the
application started waiting for its device's first poll, which announces
it if the problem is still there and resolves it silently if not, while a
log rule's alert of the same night does not wait; the scheduler making the
pass with polling switched off and the time of day set back an hour; one
pass reading 200 of 451 owing alerts and the next carrying on; the query
plan of the pass (the index of owing alerts, not a scan) and what that
index holds, and an index of that name left with another condition made
again at the next start; `alerts.raise {notify}` reaching the named channels and no
others at raise and at resolve, `[]` reaching nobody ever, an unknown
channel refused with nothing raised, the audience following the latest
raise until somebody has been told, and a raise "for nobody" under a rule's
key leaving the rule's alert to be announced; `alerts.clear` resolving by key with
its note, answering `false` when nothing is open, closing an acknowledged
alert, refusing a rule's alert, audited without the title, the key or the
note, and holding under concurrent raises and clears of one key (every
raise one sighting, every `cleared: true` one alert closed); an alert
about a lab device — raised through `alerts.raise`, with and without a
`notify` list, for a device in a lab and one with `transport: sim`, and
raised by the monitor's own rule (which names the channel itself) —
reaching a recording channel only with
`notify_for_lab` on, with the event's `notification` null until then; a lab
alert raised in a window, snoozed, seen again, raised again under its key
with no device, another device and a channel named, then cleared and
resolved, reaching no channel and no `notification` at any of it; a second
raise that names no device or another one leaving an alert held back by a
window over its own device unannounced until the pass after the window; a
snooze made longer moving the notice and one taken off letting it through;
a notice owed when the application is closed paid once by the next one, and
not again by the one after, with what was announced before staying
announced and a lab alert staying quiet across both; an alert cleared and
raised again being a new alert, announced again, whatever was done to the
first (snoozed, acknowledged); a clear landing among an acknowledgement and
a snooze of the same alert leaving it closed; what resolves for
`alerts.clear` refusing a rule's alert by itself; with the vault locked, a
device only SNMP can prove not called down, one that stops answering echoes
called down all the same, one that was down staying down, one that had missed
an answer not missing another, a check behind the
lock raising nothing of its own, and all of them asked again within seconds of
the opening although their interval is a day; a notice for a channel behind the
lock sent once after it, not one that was over or taken on by then, and one a
maintenance window has come over only after that; a test of such a channel
saying so at once; a
vault left locked being one alert that its opening ends, and none where nothing
waits; a switch with a real console on a real port that is only ever logged in
to staying up between its logins, also with an SNMP agent that never answers,
being called down as soon after it falls silent as a pinged one, and being asked at once by somebody who presses "Poll
now"; the index map asked for only after `monitor.polled`;
`monitor.ifindex` against a fake agent (the agent's names as the interface
table spells them, a nameless row and a row the poll did not read left
out, no map for a device never read
over SNMP against an empty map for an agent with no interfaces, read again
on a restart, on a new port and after five minutes, kept when the read
fails, and still there after the application is restarted on the same data
directory); a counter cleared
on the device
(CLI text and 64-bit SNMP) as a gap; the CLI fallback keeping its counters
while SNMP is on and failing; notification payloads per channel kind against a local
HTTP listener, retries, secrets not in documents/events; a webhook reaching its
receiver and not a proxy the environment names (this test binary started again
with `HTTP_PROXY`, `HTTPS_PROXY` and `ALL_PROXY` pointing at a listener that
notes who comes), a 307 not followed and the test naming the host and not the
address, an `http://` URL refused at save without `own_network` and with a
user name or password always, a channel stored before that rule not sent to
with its test, each delivery, the event log and the audit entry saying why and
no retry, an answer that repeats the URL not quoted, no kind change between
e-mail and a webhook, a refused save leaving the vault as it was; SMTP logging
in only after STARTTLS (against a relay whose certificate the test makes and
trusts), `auto` against a server without STARTTLS and `never` sending nothing
and no AUTH, `never` with a user name or password refused at save, a refused
password named and not quoted; a channel stored before the rule listed with
`refused`, then brought back by ticking `own_network` alone (its URL stored
with a pasted newline included) with the stale refusal gone from
`last_error`; a failure keeping when the channel last worked, the next
notice that goes out ending the error, and a failure logged by the name the
channel has by then, or not at all once it is deleted; an e-mail channel
stored set to `never` with a user name not
even greeting its server; a webhook client that cannot be built not replaced
by the library's default; a read of a series nobody records creating no
row and answering `recorded: false`, apart from a recorded series quiet in
the window and one held only as roll-ups; the RTT baseline rule judging a
poll whose measurements were never stored and creating no series. Screen
channels (`src/tests/screens.rs`, through `App::rpc`): the built-in channel
on a fresh installation, renamed and switched off but never deleted; a
screen channel saved with nothing but a name, and a URL, a password, a mail
server, the own-network mark, `screen` on another kind and a kind change
into or out of the screen family each refused naming its field, with
nothing written; repeats and quiet hours outside their range refused, quiet
days stored in order, and a `screen` that is given replacing what is
stored whole, while an edit keeps everything it does not mention; the
screens an announced alert names, most specific first,
without a channel switched off or one whose floor is above the alert; none
for a rule that names only a webhook, an alert raised for nobody, or a lab
alert until `notify_for_lab` is on; only the screen channels on an alert's
own list; screens given when a window's end lets the notice out, at a
sighting and at the scheduler's pass, from the channels as they are then;
a notice dated when it goes out, minutes after a slow poll set out;
`screens` unchanged by later edits of the rule and the channels and by a
later severity, and the resolved notice marking the same channels; none for
an alert announced before screen channels existed; the alerts about a
deleted device ending for everybody who was told, and only for them, before
they go with it, also when one of them cannot be read, when the deletion was
pushed off the bus, and when the application closed before it was heard of,
and none raised about it afterwards; the alerts of a rule that is switched
off or deleted ending for whom the rule told, and for nobody else, also when
that is not before the next start; a screen channel marked
sent for both notices in place, with nothing delivered or logged; a test
publishing one `notify.screen_tested` and audited, also while the channel is
switched off; `alerts.summary` counting firing alerts on screen channels
that exist and are on, snoozed or not; the first start joining the built-in
channel to the rules that name channels once and auditing it once, and a
start that finds the channel changing nothing; a deleted screen channel
staying in the alerts that rang on it and skipped by their resolved notice;
a raise that announces a rule's alert telling the rule's channels and no
others, webhooks included, and an alert raised by hand under a rule's key
ending for everybody who heard it begin; a key that changes hands between a
rule and a raise, many times over on two threads, never lending one alert the
other's audience; a notice paid by an evaluation that sighted nothing new
going to the rule's channels too; an acknowledgement silencing every screen
with the end still reaching those that rang, and an alert taken on while it
was held back never ringing; nothing sent for a screen channel, by any of its
methods, even with a URL in the vault under its id; a build from before
screen channels reading every channel it knows after everything that writes
one has run, and channels a later build wrote, of either sort, costing their
own notices and never an alert, a raise for another channel or the count of
what is open; the screens ringing, listed, saved and tested while the vault
is locked, with every other channel saying whether it waits for the vault; a
storm of alerts marking the channel while it is switched off,
renamed and deleted, a hundred times over, undoing none of it; the summary
right for 2,600 open alerts of which the oldest is the one critical; real
restarts on one data directory never adding the built-in channel twice or
joining a rule to it again, and keeping it as a person left it (renamed,
switched off); a first start cut short among the rules finished by the next,
with no changed rule that no audit entry names; and every way a notice goes
out or an alert ends finishing on a thread of its own within a minute — a
read of the store inside an alert's transaction waits for itself, and the
test says so instead of hanging. Service checks:
every state against servers the test starts on loopback on an
OS-chosen port — a TCP listener, an HTTP server, a hand-built DNS responder,
an SNTP responder whose clock is deliberately wrong, and TLS servers whose
certificates are generated when the test runs (expiring in nine days,
expired three days ago) — plus, through the existing fakes, a probe that
cannot be attempted and an SNMP check with no credential; that `cannot_run`
writes no sample and does not resolve an outage alert; the history,
`held_s` and an availability figure that excludes what it could not measure;
that time in which nothing ran (a night with the application closed, a
check switched off for days) is `unknown` and never the last status, while
one late run breaks nothing; that a watch resuming on what it last heard
is a row in the history and no line on the timeline; that tightening a
check's interval is not a hole, an edit after a night of silence does not
hide the night, and edits to a switched-off check do not keep its watch
alive; that a window in the past says the same whatever became of the
check afterwards; that pruning keeps the row a window opens on (also when newer
changes follow it inside the retention),
drops the rest and the rows of deleted checks, and that a history already
pruned bare still reads from the oldest row and from the check's `since`;
that the summary is the same whatever `limit` is and a cut list keeps the
newest changes and says it was cut; `loss_pct_down: 0` on a host that
answers every echo, and values outside 0–100 refused; a host refused on an
SNMP check, ignored on a stored one (also on a simulated device) and
cleared without resetting the state; a run that outlives a repoint or a
delete leaving nothing behind; a check moved to another device starting
from `unknown` there, closing its alert on the old device and taking its
history with it; monitoring switched off for a device closing its alerts
(but not one raised through `alerts.raise`, nor a configuration-change
alert) and taking its checks out of the counts, which the screens are told
once and not at every edit of a device; `checks.run_now` leaving such checks
(and switched-off ones) alone and saying so, and a poll by hand raising
nothing about such a device; a rule that is made to cover fewer devices, or
whose device moves to another site, closing what it leaves behind and
keeping the rest; a threshold narrowed to other ports, or made into a rule
about configuration changes, doing the same on a switch where nothing else
is left for it to look at; and an evaluation closing what its rules no longer look at
without having been told; a configuration-change alert staying open when its
rule is switched off or narrowed and closing when it is deleted; a condition
waiting out its `for_s` from nothing when its rule, or its device's
monitoring, is switched on again, and no other wait with it;
switching a check off closing its alert at
once; the scheduler, the CLI cadence and a `for_s` wait all carrying on
when the time of day is set back an hour;
per-check alerts through the rules engine with `for_s` damping, maintenance
muting and device-down suppression; no alert from a verdict that predates
the device's recovery (including one recorded while the poll that found the
device back was still out), and one sighting per run however often it is
evaluated; a certificate warning that survives a run which never saw the
certificate; the scheduler running each check on its
own interval. QoS, against the simulator's reference
campus (its edge router's `show policy-map interface`, copied before every
poll to the device the poll reads and parsed by the real `cisco_ios`
profile: rates that match the simulator's own counters over thirty seconds
although its uptime is printed to the minute, the policy as a tree, the
policer not counted as congestion, and the built-in rule raised after five
minutes), and against hand-written listings in the simulator's layout
(synthetic, and said so) for what needs one counter set exactly: no rate at
the first read but the queue depth, rates over the device's uptime, a
restart, a counter cleared for one class, a failed read as a gap that takes
the rates off the table, the three kinds of absence, a profile change that
removes the read, the cap in the stable order, a slash in a class and a
pipe in an interface, a platform with one drop counter and a row left out,
cursor paging and the interface filter, the cadence and the one session,
the rule's five minutes and its silence about a policer and at polls
without a QoS read, a device that stops answering, and a deleted device;
5,000 classes paged a thousand at a time with a read between the pages in
which classes came and went on both sides of the reader's place (none
twice, none skipped); a counter cleared under a firing alert leaving it open
and the same alert seen again, with no notice for a lab device at any step;
a policy taken off the interface and a profile that loses the read each
resolving the alerts of the classes that went; a device polled over SNMP
asked for its classes alone, with no health commands beside them, and its
rates measured on `sysUpTime` against a poller's clock that disagrees; a
device whose one automated session is held by somebody else not holding
its SNMP poll up for more than the five seconds; names with every
separator in all three places, an empty class, a 10,000-character policy
and a 100,000-character queue, each listed, charted, paged and alerted on
under its own instance; and the stored order agreeing with the order of
the names, NUL bytes and prefixes included. Health over SNMP: the `snmp:`
block of every built-in profile read by its id against rows written by
hand in the layout published recordings of real devices show (RouterOS's
main-memory row and celsius gauges, the tenths scalars only where the
gauge table gave no temperature, and -5 °C whether a release sends the
table as Gauge32 or Integer32; Linux's busy and available figures; the
busiest member of a stack and node of a router; test points that are not
present; fans that are not thermometers, and thermometers read in their
own scale and precision; the Junos Routing Engine row, the master's even
where the standby is busier, a Routing Engine that reads zero, and the
zeros of components without a sensor); every OID a built-in block names
being an object the name table knows, named by the comment on its line;
each entry key, a row chosen by an object-identifier cell written with or
without its leading dot, the first entry that answers in `cpu` and in each
memory list, a ready-made
memory percentage only where the amounts give none, the values that cannot
be what an entry says, a table cut at the walk's limit, two sensors of one
name, a large table read in the wrong unit or twice as one problem each,
and a timeout; SNMPv1
against the in-process agent, where an object it lacks costs only its own
figure; a block of plain OID lists, one entry a list, reading case by case
what it read before entries could be mappings; and an alert open on
RouterOS's old tenfold series resolved as no longer reported at the first
poll of the new block.
Live: SNMP polling
against the in-crate `nocturne_snmp::Agent` (and a private `snmpd` if
installed, read with the built-in `linux` profile over SNMPv2c and SNMPv1:
its memory within 3 points and its CPU within 12 of what /proc said over
the same moments), ICMP to 127.0.0.1 where permitted, CLI fallback against a fake
device with canned `show interfaces` output; a 2,000-device simulated cycle
stays within the concurrency cap and finishes.
