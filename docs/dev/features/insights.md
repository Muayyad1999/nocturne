# Feature: insights (`nocturne-insights`)

Issue identification: Nocturne reads what it has already collected —
interface state and counters, neighbours, VLANs, routes, configurations,
logs, metrics — and points at the things an experienced engineer would spot
walking the network: a duplex mismatch, a port that flaps, a trunk whose two
ends disagree, a switch that was never saved, two devices with one IP.

Every insight is a finding with evidence, not a vibe. If the data to decide
is missing, the check does not run for that device and says so.

Engines: core `collect` (`latest`, `latest_all`, `typed`), `store`
(samples, logs, config versions), `inventory`; `nocturne-drivers`
(`hier::ConfigTree`, `model::*`, `ifname`); `nocturne-tools` (subnet maths).
Reads other features through RPC when present (`topology.get` for links,
`changes.list` for the applied changes, `config.devices` and `config.unsaved`
for what the last backup of each device read, `monitor.qos` for the classes a
device has) and tells one of them (`alerts.raise`, `alerts.clear`,
`alerts.list`). Each is asked by name and may be missing: what it would have
said is then not known, never "no". No device access.

## A lab is another world

A lab, and above all a twin of the real network, has the names, the
addresses, the MAC addresses and the VLANs of the real devices on purpose.
None of that is a finding about the original. Whatever is compared is
therefore compared among the devices of one **network** — the real one, or
one lab (`Device::network()` in the core, as in
[topology](topology.md#a-lab-is-another-world); a simulated device of no lab
is a network of its own):

* `duplicate_ip` — the holders of a configured address, the ARP tables that
  disagree, and the MAC addresses that belong to a managed device. Which
  devices cannot be judged follows from the holders in their own network.
* `vlan_name_inconsistent` — the names a VLAN has, and whether any device
  names a VLAN at all.
* `software_inconsistent` — the devices of one model, how many there are and
  what most of them run.
* Every check on a link's two ends (`duplex_mismatch`, `speed_mismatch`,
  `mtu_mismatch`, `native_vlan_mismatch`, `trunk_vlan_mismatch`,
  `subnet_mask_mismatch`, …) gets links inside one network only: from
  `topology.get`, asked with an empty filter so that a default view somebody
  narrowed does not narrow a scan, and from the crate's own matcher without
  it. A link that leads from one network into another is not taken, whoever
  reports it.

All other checks judge one device by itself. Adding, running or deleting a lab
changes no finding about a real device: none appears, none goes, none reads
differently. A finding that only a twin caused is closed like any other, after
two readings that judged the device. `lab` on an insight is true for every
simulated device, and `include_lab: false` leaves the same ones out.

## Model and RPC (contract)

```rust
struct Insight { id,                               // stable: hash of (check, device, subject) — the same problem keeps its id across scans
    check: String,                                 // "duplex_mismatch"
    category: physical|l2|l3|config|security|capacity|hygiene,
    severity: info|low|medium|high|critical,
    device_id, device, subject,                    // "Gi0/3", "VLAN 20", "10.0.0.5"
    title,                                         // one sentence a person can act on
    detail,                                        // why it matters, in two or three sentences
    evidence: Vec<{label, value}>,                 // the actual lines / counters / timestamps it was decided from
    suggestion: Option<{text, config_lines?: Vec<String>, commands?: Vec<String>}>,   // optional fix as config lines (for changes.create) or read-only commands to confirm
    related: Vec<{device_id, subject}>,            // the other end of the link, the other holder of the IP
    state: open|dismissed|resolved,
    first_seen, last_seen, resolved_at?, dismissed_until?, lab: bool,
    ended: Option<String>,                         // with `resolved`: how it ended, as the end of a sentence ("the class is not on WAN1 any more"); absent on findings that ended before it was recorded
    not_found_at: Option<i64>,                     // while it waits for the second reading without it: as of when the first one was
    not_found_in: Vec<Source> }                    // with it: the documents that one went by (facts|interfaces|neighbors|vlans|mac_table|arp|routes|config)
```

| Method | Params → Result |
|---|---|
| `insights.scan` | `{device_ids?, checks?}` → `{job_id}` (also runs automatically, after `collect.updated`, `config.changed` and `logs.signal`, for the affected device and for those whose findings it shares; see [When a scan runs by itself](#when-a-scan-runs-by-itself)). `checks` runs those checks, switched off or not; the job's result is `{devices, opened, resolved, open, findings, checks_run, took_ms, settings_problems}`, and the job's log has a warning for each setting that could not be used |
| `insights.list` | `{state?: open, severity?, category?, check?, device_id?, query?, limit?, cursor?}` → `{insights, counts: {by_severity, by_category}}` |
| `insights.get` | `{id}` |
| `insights.dismiss` | `{id, days?: null /* forever */, note?}` / `insights.reopen {id}` |
| `insights.checks` | → `[{id, title, category, default_severity, needs: [kinds], judges: [documents], enabled, description, not_evaluated, thresholds: [names], problems?: [{key, value, message}]}]` — the catalogue, with what data each needs, which documents have to be read twice before a finding of it ends, the thresholds it compares against, and the settings it reads that cannot be used (absent when there are none; while there is one the check does not run) |
| `insights.settings` | via settings section `insights`: `{enabled_checks: {id: bool}, thresholds: {.., qos_drop_ps: 10.0}, include_lab: true, raise_alerts_from: "high", auto_scan: true, auto_scan_delay_ms: 5000}` — see "Settings" below |
| `insights.fix` | `{id}` → `{change_id}` — `changes.create` with the suggestion's config lines (origin `user`, titled from the insight); `invalid` when the insight has no config fix |
| `insights.coverage` | → `null` before the first scan, then `{scanned_at, devices, scanned, full_at, oldest_at, link_source, links, checks: [{check, title, category, enabled, evaluated, skipped, findings, reasons: [{reason, devices}], scanned_at}], missing_sources, took_ms, settings_problems: [{key, value, message}]}` — what is known about the whole network, so "no findings" is never mistaken for "checked"; see [Coverage](#coverage) |

### How a finding ends

A scan says one of five things about a finding that is open: it is there, it
is not there, it cannot be judged, what it was about is gone, or — of a check
or a device that was not part of the scan — nothing.

* **Not there, in two readings in a row.** One clean reading can be a bad one,
  and scanning it again is not another look at the network: every collection
  starts a scan, and so does everybody who presses the button. A scan therefore
  counts only when **every document the check goes by** (`judges` in the
  catalogue: the interfaces, the neighbours, the configuration, …) was read
  later than what the last one that counted went by, on the finding's device and
  on every device it names. `ended`: "two readings in a row did not show it any
  more". In between, `not_found_at` says as of when the first of the two was
  (its oldest document), and the card and the drawer say "Not found in the last
  reading (2026-12-25 04:10:00); ends with the next one that does not find it".
  Somebody who has just repaired it reads the device and scans, twice, or
  dismisses the finding: the finding's page has *Read now*, which reads every
  device it names and scans them. What to know about it:
  * a configuration counts as read when a backup last read it, changed or not
    (`config.devices`), so a finding that goes by one waits for two backups.
    It says so ("Not found in the last backup (…); ends with the next backup
    that does not find it"; where it goes by both, "the next reading and the
    next backup"), from `not_found_in`, and its page offers *Back up now* —
    beside *Read now* where that counts as well, and alone where nothing but
    the configuration does;
  * the documents are counted from the first scan without the finding on. A
    setting that makes a finding pointless (a threshold, labs that are left out
    of a comparison) ends it with the next reading;
  * what samples of monitoring or a line in the log prove, and a backup that was
    taken, are about now and not about a reading: two scans, as it always was
    (`ended`: "two scans in a row looked and did not find it any more"). Those
    are `interface_flapping`, `high_utilisation`, `high_cpu`, `high_memory`,
    `high_temperature`, `qos_class_dropping`, `no_recent_backup`, and an
    `err_disabled` port the log says was usable since;
  * a clean scan counted by a version before this one is not the first of two.

  *Looked for* means judged: a check that decided for a device and could not judge one
  thing on it (a QoS class measured too briefly since a gap in its samples, a
  port whose samples stopped, one link of several whose far end was not
  collected) holds that one thing. Its finding is neither seen again
  (`last_seen` stays) nor counted clean, so it is not resolved on no
  measurement and opened again as a second occurrence.
* **Gone.** A finding about something that is not there any more is over at the
  first scan that knows it, and says so: a port that two readings of its
  device's interfaces in a row do not have (one can be cut short, and however
  often that one is scanned, the finding is held until the next), a class
  monitoring did not list on its port at two reads in a row (`monitor.qos`, where
  the read of the device worked and placed every class), a change made outside Nocturne
  that is older than it is reported for. A list that came back empty is no
  news: a device that answered with no interfaces at all has not lost them.
* **Nothing to judge.** A check that has nothing to look at on a device — no
  port in err-disabled, no VTY line, a device type that prints no configuration
  — has not reached a verdict, and its findings there end like any other that
  is not there, after two readings. In the coverage it counts as not evaluated,
  with that reason. Two absences are not that, and hold the finding: what a
  configuration lacks that does not close with `end` (one that was cut short has
  lost its VTY lines first), and a link that is left out because two entries
  answer to the name of the far device, while the port still has that neighbour.
* **Still the same with less to show for it.** `down_uplink` and
  `err_disabled` are found by something that ages: the neighbour of an earlier
  collection, a line in the log. A port that is still enabled and still down
  keeps its finding when that is gone. Not one the log says was usable since
  the switch disabled it (its link came up, or the switch let it try again):
  that port is down because nothing is plugged into it. A dismissal that runs
  out is noticed here as well, though no scan finds the problem anew.
* **Not judged for a week.** A hold is for a gap and not for ever. A finding
  nothing could judge for seven days, or that the last reading did not show and
  whose device nobody has read again for seven days, is over. Of the time between
  two scans no more than a day counts: nobody tried while Nocturne was closed.
  `ended` says since when and why ("no scan since 2026-12-25 04:10 UTC could
  say whether it is still so (no interface data collected), so it is not kept
  open any longer; it comes back if it is found again"). One that somebody dismissed stays dismissed, and one
  that somebody reopened has a week again.

And three things that are no scan:

* **A check is switched off.** Its open findings end when the setting is
  written: nobody is going to look again. A check run by name while it is off
  (`insights.scan {checks}`) is a question somebody asked: what it finds is
  there to read, raises no alert, and ends a day after it was last seen.
* **A device is deleted.** Its findings go with it. A finding of another device
  that named it (the other end of a link, the other holder of an address) ends
  when none of those it named is left: "SW2 is not in the inventory any more".
* **A setting leaves simulated devices out** (`include_lab: false`). Their
  findings stay and are not listed, as before; their alerts end.

`occurrences` counts how often a finding has come back after any of these.

### Alerts

An alert about a finding ends with the finding. The monitor cannot know that a
duplex mismatch was repaired, so this feature keeps its alerts as a *state*: a
list of the findings an alert was raised for (`insight_alerts`), compared after
every scan and every decision with the findings that should have one — open, at
least `raise_alerts_from`, of a check that is switched on, about a device in
the inventory that the scans cover. What is missing is raised (`alerts.raise`,
dedup key = insight id, rule `insight: <check>`), what is too much is cleared
(`alerts.clear`) with the reason in words. What was decided for each case:

| What happens | The alert |
|---|---|
| The finding is resolved, in any of the ways above | ends: "The finding is over: …" |
| It is dismissed | ends at once, with the end date and the note: somebody has looked and decided. Reopened, or its dismissal run out while the problem is still there, it raises a new one |
| Its check is switched off | ends at once |
| `raise_alerts_from` is raised above it | ends at once; lowered, it raises alerts for the findings already open |
| Its severity falls below `raise_alerts_from` | ends with the second reading in a row that says so, counted as for the end of a finding (two scans where samples or the log decide): one that sits at a boundary would ring at every other reading |
| Its device, or the lab it is in, is deleted, or labs are left out of the scans | ends at once |
| A person resolved the alert by hand | is not raised again by the same unbroken finding. A finding that ended and comes back is news, and raises a new one |
| A raise or a clear fails | is tried again at the next scan |
| The monitor has no `alerts.clear`, or no `alerts.list` | is raised as before; nothing waits for what is missing |

Versions before this kept no list and ended nothing. At the first start of this
one, findings already open count as having had their alert, so an update rings
for nothing, whether a scan comes first or somebody's decision. And once per start, the first scan reads the open alerts to the
end of their pages (`alerts.list`) and ends those under a name `insight: …`
that no finding stands behind; alerts of an alert rule are never touched,
whatever their name.

### Coverage

What a check last said about a device stands until a scan asks it about that
device again. `evaluated + skipped` of every check that is on is therefore
`devices`, every device the scans cover, whatever the last scan was of: after
most collections it is of one device, and that must not read as a network of
one. `scanned` is how many devices the last scan looked at, `full_at` when a
scan last asked every enabled check about every device, `oldest_at` the time of
the oldest answer in the rows, a row's `scanned_at` that of its newest.

A device no scan has looked at yet counts as skipped, with that reason. A scan
limited by `checks` writes the rows of those checks; a check none has run yet,
or whose row since said it was switched off or could not run (which is about
settings that may have changed), says `not part of this scan, which was limited
to other checks` (on, nothing evaluated). Only a check that is switched off
says `the check is switched off`, whichever scan ran. What was said of a device
that is not in the inventory any more is not counted. Between scans the
rows follow what people decide: `findings` is always the number there is now,
and a check that is switched off says so at once, not as "clear" until the next
scan. A coverage stored by an
earlier version has `scanned: 0` and no `full_at`; its rows without a time get
the coverage's.

### When a scan runs by itself

`auto_scan_delay_ms` after the last event, and no later than twelve such delays
after the first one, or a minute, whichever is shorter (never shorter than one
delay): a network that is polled has an event every second, and a scan that
waits for a pause never runs. Events are collected per device and the scan is
of those; an event without a device, or events that were missed, make it one of
everything, and so is the first automatic scan as long as none has been. A scan
that failed leaves its devices to the next.

**What counts as measured.** A metric is recorded for a device only while
one of its series holds a sample. The core creates a series row the first
time anybody names the series — a `metrics.query` of one nobody records
leaves a row with nothing in it, for as long as the device exists — and
such a row is not a measurement. A read of samples or log entries that
fails is never an empty one: the check says the data could not be read and
does not evaluate the device, and a figure beside a finding that could not
be read says `could not be read`, never `not recorded for this class`.

## Settings

Every threshold a check compares against is in the section, and a value of
the wrong kind is caught twice:

* **On write.** `settings.set` refuses a write that sets a value its key
  cannot hold — a fraction for a whole number (`backup_age_days: 7.5`), a
  negative or too large one, a word for a number, `null`, a severity that is
  not one, an `enabled_checks` entry that is not true or false, `thresholds`
  or `enabled_checks` that is not an object: `invalid`, a `message` that
  names each setting and what it has to be ("`thresholds.backup_age_days`
  must be a whole number of days (0 or more), not 7.5"), and `details:
  {section: "insights", problems: [{key, value, message}]}` sorted by key,
  for the screen to put beside each setting. Nothing of a refused write is
  stored. Only what the write sets is judged, so a value already stored
  wrong never blocks a write that corrects something else. A key this
  version does not know is accepted and does nothing, as before.
* **On read.** A value stored before writes were checked, or by hand, never
  stops the feature: the section is read key by key, the value takes its
  default and becomes a problem `{key, value, message}`. A check that reads
  it — its own `enabled_checks` entry, or a threshold in its `thresholds` —
  does not run: its coverage row is on, evaluated nothing, and gives `it
  could not run, because a setting it reads cannot be used: <message>`; its
  findings stay as they are. Problems are listed against those checks in
  `insights.checks`, all of them in `insights.coverage.settings_problems`
  and in the scan job's result and log. A bad `include_lab`,
  `raise_alerts_from`, `auto_scan` or `auto_scan_delay_ms` takes its default
  and is reported the same way; no check reads it.

Event (contract): `insights.changed {device_id?, opened, resolved}`.

## Checks to ship

Each check is a small function over typed data with a table-driven test of
positive, negative and not-enough-data cases. Only ship a check whose logic
you can defend against a real network; say in `description` what it cannot
see.

Physical / interface
* `duplex_mismatch` — a link (topology) whose ends report different duplex,
  or one end half-duplex at ≥ 100 Mb/s; also late collisions > 0.
* `speed_mismatch`, `mtu_mismatch` — the two ends of a link disagree.
* `interface_errors` — input errors/CRC growing between the last two
  collections (not merely non-zero since boot); rate over the threshold. A rate
  per million packets is made of a thousand packets or more. Below that the
  title says what was counted ("22 errors and only 3 good packets in 5
  minutes"), and where packets are not counted, errors a minute; neither is
  ever **high**, which is a statement about the rate.
* `interface_flapping` — ≥ N up/down transitions in an hour (from
  `if.oper` samples or `logs.signal` link events), default 4. Samples count
  only where monitoring took some in that hour; otherwise the device's link
  log lines are counted. A device that logged a link change within
  `history_hours` is known to log them, so an hour without one is a verdict:
  not flapping. With neither — or neither readable — the device is not
  evaluated, never called stable.
* `err_disabled` — ports in err-disabled state (with the cause when the
  platform prints it): disabled by the switch according to its log, not usable
  since (`%PM-4-ERR_RECOVER`, a link that came up), and down now. Where the
  interface data does not say whether the port is down, nothing is judged.
* `high_utilisation` — sustained > 80 % (samples), with the hours it peaks;
  "sustained" as in [Sustained](#sustained).
* `half_duplex_uplink`, `down_uplink` — an interface with a known neighbour
  (seen in an earlier collection) that is now down. It stays open for as long
  as the port is enabled and down, however many collections ago the neighbour
  was.

Layer 2
* `native_vlan_mismatch` — trunk ends with different native VLANs.
* `trunk_vlan_mismatch` — a VLAN allowed on one end of a trunk and not the
  other (list the VLANs).
* `vlan_without_ports` / `vlan_not_on_trunk` — a VLAN with access ports on
  a switch whose uplink trunks do not carry it (hosts black-holed).
* `unused_vlan` (info), `vlan_name_inconsistent` — the same VLAN id named
  differently across switches.
* `mac_flapping` — the same MAC learned on different ports between
  collections on the same switch (possible loop).
* `stp_root_unexpected` — root bridge for a VLAN is an access-role device.

Layer 3
* `duplicate_ip` — one IP on interfaces of two devices, or one IP with two
  MACs across ARP tables.
  * *On purpose*, and never reported: an address on an interface of a
    redundancy protocol (by its type, as RouterOS gives `vrrp`, or its name:
    `vrrp1`, `carp0`, `hsrp…`), on one whose MAC address is that of a virtual
    router (`00:00:5e:00:01:xx`, `00:00:0c:07:ac:xx`, …), a /32 on a loopback,
    the near end of a tunnel session, an address the stored configuration names
    as virtual (HSRP, VRRP, GLBP, EOS `ip address virtual` and `ip
    virtual-router address`, NX-OS anycast gateway), one MAC address on two
    devices with different serial numbers (an anycast gateway: a MAC address
    that two machines have was given to them), and the same address in two
    VRFs.
  * *A clash* (**critical**) is said only where every holder could have shown
    that it shares the address and did not (an IOS-style configuration is
    stored, or the platform shows such a group as an interface), **and**
    something says that two of them are on one network. How many there are says
    nothing: every router a provider hands out has one and the same address on
    the customer's side, and two of those are as little a clash as three
    hundred. What says so, and is named in the evidence ("On one network"):
    * they have the same site;
    * the ARP table of one device has the MAC addresses of both on one
      interface;
    * one device has learned the MAC addresses of both in one VLAN, or on one
      bridge;
    * the neighbour table of one device has both on one port, each heard from
      the very interface that has the address;
    * they are cabled together by ports without an address of their own, and both
      have it in the same VLAN.

    Each of these is asked of the **interface that has the address**. A
    provider's router hears the uplinks of all its customers on one access
    network, and that says nothing about the networks behind them. A switch that
    has one MAC address for all its VLANs is heard in the VLAN it was heard in,
    and tables older than `stale_data_hours` say where things were then.
    Without any of it, it is one **medium** finding that says it could not tell,
    for two holders as for more; giving the devices their site settles it. So is one address with one MAC address on
    devices whose serial numbers are not all known: one device entered twice
    looks like that, and nobody is told to renumber it.
  * *Not known* (**medium**) is everything else: "10.0.0.1/24 is on both SW1
    and SW2, and Nocturne could not read whether SW2 shares it on purpose", and
    why it could not. Neither silence nor an accusation.
  * *One device entered twice.* Entries of one network that share an address
    **and** a serial number are one holder, and get one **low** finding of
    their own (subject `serial <number>`): "Two entries are one device: AS-1
    and AS-1 twice, serial NV03194105", with both to open. Neither half is
    enough alone: a cloned virtual machine has the serial number of its
    original, and a number shorter than four characters, one character
    repeated, or a placeholder firmware ships with is nobody's. A device that
    reports no serial number, as a virtual RouterOS does, is known by its host
    name and its lowest hardware address together (subject `MAC address …`):
    the name alone may be the factory's, and the leaves of a fabric share a MAC
    address and have names of their own. Nothing is merged; deleting one entry
    does it.
  * A holder whose data is older than `stale_data_hours` is neither a clash nor
    the end of one. An entry of a device entered three times that nobody has
    read for so long does not make a clash of the other two.
  * *In ARP tables* (**high**), two routers are compared only where they can be
    on one network: not where both have one and the same address of their own
    in the subnet the host is in. A host behind each customer's router may have
    the address of a host behind another's.
* `subnet_mask_mismatch` — interfaces in the same L2 segment (link) with
  overlapping but different prefixes.
* `no_default_route` — a routed device with no default route (info on core).
* `overlapping_subnets` on one device.

Configuration (from the latest stored running-config)
* `unsaved_config` — running differs from startup, as **one backup** read them.
  The store keeps a text once, with the time it was new, so the times of two
  versions do not say which were read together; `config.unsaved` does. Without
  that method, two versions captured within `saved_pair_window_minutes` of each
  other. A running configuration stored again since (after a change, say) is
  compared with nothing, and the device is not evaluated.
* `no_recent_backup` — newest backup older than N days (default 7) or none. The
  age is that of the last backup that read the configuration
  (`config.devices`), not of the last one that found it changed. A device whose
  type has no command that prints a configuration, a simulated PC, is not
  evaluated, with that reason.
* `config_changed_outside_nocturne` — a `config.changed` event with no
  applied change covering that device and time (when the changes feature is
  present). Its list of applied changes is read to the end: what was applied in
  a lab pushes none of a real device's out of it. Where it cannot be read to
  the end, nothing is judged, as when the feature is absent.
* `ntp_not_configured`, `no_syslog_host`, `telnet_enabled`,
  `http_server_enabled`, `snmp_default_community`, `weak_enable_password`
  (enable password / type 7 present), `no_vty_acl` — plain reads of the
  config tree for the platform's syntax; skip platforms whose syntax the
  check does not understand.
* `legacy_ssh_crypto` — the device only negotiated legacy SSH algorithms
  (from `DeviceState`/connection info if recorded).

Fleet
* `software_inconsistent` — devices of one model running different OS
  versions (lists the outliers against the majority).
* `uptime_reset` — uptime went backwards since the last collection
  (unexpected reboot), with the reboot reason when collected.
* `high_cpu`, `high_memory`, `high_temperature` sustained (samples).

### Sustained

`high_utilisation`, `high_cpu`, `high_memory`, `high_temperature` and
`qos_class_dropping` judge the samples of the last 4 × `sustained_minutes` (at
least an hour) by the same rules: at least five samples that span
`sustained_minutes`, 75 % of them over the threshold. Only the run since the
last *hole* counts — two samples further apart than `sustained_minutes` (at
least 15) have failed reads between them, and the minutes a title quotes must
have been measured — and a series whose *newest* sample is older than that is
not judged: a device that stopped answering is neither hot nor cool. A title
says "for 44 minutes" only where every sample of them was over the threshold,
else "for most of the last 44 minutes".

Quality of service (contract: `docs/dev/spec-qos.md`, "Insights")
* `qos_policy_missing` (config, medium) — an interface or a class
  references a policy-map the same stored running-config does not define.
  One finding per policy, quoting every line that names it (the first
  eight, then a count). Judged only where the grammar is known:
  `service-policy input|output NAME` under an `interface` (at any depth, and
  inside `ip nhrp map group … service-policy output NAME`) and
  `service-policy NAME` in a class of an untyped `policy-map`. A reference
  from `control-plane`, a template or a wireless profile is not judged, a
  generated name (`AutoQos…`, `AutoConf-…`, `system-cpp-policy`,
  `port_child_policy`) is never missing, and neither is a name defined as
  `policy-map type … NAME`. A device normally refuses such a line, so on
  hardware a finding usually means the stored configuration is not the
  whole of what the device runs; the description says so.
* `qos_policy_unattached` (hygiene, info) — a `policy-map` that nothing
  references. Anything that follows `service-policy` on any line of the
  configuration counts as use: an attachment, a child policy named from a
  class (also the class of a policy that is itself unattached), the control
  plane, a template, a map-class, an NHRP group. Generated policies are not
  reported. It cannot see a policy RADIUS or a controller applies by name,
  so a device whose sessions RADIUS authorises — an `interface
  Virtual-Template…`, an IOS-XR `dynamic-template`, `ip subscriber` on an
  interface, `aaa authorization network` — is not evaluated.
* Names are compared exactly, as IOS compares them: `Wan-Edge` beside
  `WAN-EDGE` is a second policy. Where a missing or unattached policy
  differs only in case from one that is defined or named, the finding
  carries that as evidence ("Defined under a similar name" / "Named under a
  similar name"). A suggested `show policy-map NAME` is offered only for a
  name made of letters, digits and `-_.:/+@`: a name is device text, and one
  with a pipe or a quote in it is not pasted into a command.
* Both read **IOS-style MQC only** and say so in coverage. Not evaluated,
  each with its own reason: no stored configuration; a grammar other than
  `ios`; typed QoS policies (`policy-map type qos|queuing|network-qos|…`,
  `service-policy type qos …`, `service-policy input type qos …` — NX-OS,
  EOS, OS10); an IOS XR configuration, recognised by the lines only XR
  closes a section with (`end-policy-map`, `end-class-map`, `end-policy`,
  `end-set`); an interface `service-policy` line in a form not read
  (`service-policy "name" in`) or a map defined under any keyword but
  `policy-map NAME` (`policy-map-input NAME`); nesting deeper than 32
  levels; and a
  configuration that is **not whole**, which is one of two things. A
  *partial* one has no `hostname` line, which is what `show running-config
  interface` and `| section` captures are. A *cut-off* one does not close
  with `end`: IOS prints its policy-maps before its interfaces, so a
  listing that stops early has the definitions without the attachments.
  The same rule keeps NX-OS and ProCurve listings out, which print no `end`
  at all — an NX-OS device is therefore never evaluated, with or without
  QoS in its configuration. Which grammar a listing is in is read from the
  listing, never from the device's vendor or profile name. (An EOS
  configuration with no QoS statement in it, and an IOS XR one with neither
  a map nor a route policy nor a set, is evaluated and trivially clean:
  there is nothing in it to misread.)
* `qos_class_dropping` (capacity) — a class whose drops stayed at or above
  `thresholds.qos_drop_ps` (default 10/s, the figure of monitoring's
  built-in rule) for at least 75 % of the samples in the last
  4 × `sustained_minutes` (never less than an hour), with at least five
  samples spanning `sustained_minutes`: see [Sustained](#sustained). Two rules keep it to what was
  measured, both with one length — `sustained_minutes`, at least 15:
  *holes* — two samples further apart than that have a failed read between
  them, and only the run of samples since the last hole is judged, so the
  minutes a finding quotes were measured; *freshness* — a class whose
  newest sample is older than that is not reported, and a device whose
  newest QoS sample is older than that is not evaluated ("the read is
  failing"), neither clean nor dropping. A class that cannot be judged now
  is **undecided** and held (see the resolve rule): its own newest sample
  is older than that while the device's is not (gone, or its counters
  could not be compared), or its run since the last hole is under five
  samples or `sustained_minutes` with a sample at or over the threshold in
  it. A run that short entirely under the threshold is judged: not
  dropping now. A device none of whose classes could be judged is not
  evaluated ("no class could be judged yet …"). It is held for as long as
  that lasts, also once its last sample is out of the window, and ends in one
  of two ways. Where `monitor.qos` says that the last QoS read of the device
  worked and placed every class, a class it does not list is not on its port
  any more: the finding is over, and says so. Otherwise it ends with every
  other finding that nothing could judge for a week. Read from the core's series tables,
  not from `nocturne-monitor`; instance
  `<interface>|<in|out>|<policy>/<class>`, the policy split from the class
  at the last `/`. The finding's subject is that name with spaces for the
  bars (`GigabitEthernet0/0 out WAN-EDGE/VOICE`); the two configuration
  checks' subject is `policy-map NAME`.
  * Decided per device. A device with any `qos.queue_drop_ps` series that
    holds a sample separates congestion from policing: only that series is judged
    (**medium**), and a class with `qos.drop_ps` and no congestion series is
    a class without a queue — a policer doing its job — and is not reported.
  * A device with `qos.drop_ps` only has no congestion counter — its
    platform keeps one drop counter for both, or none of its classes has a
    queue: `qos.drop_ps` is judged, the finding is **low** and says the
    counters cannot tell congestion from a rate limit.
  * Evidence is the figures: drop rate (average, peak, threshold), the
    window (samples, minutes, share over the threshold), the share of
    offered packets dropped (`qos.drop_pct`) and the traffic in the class
    (`qos.bps`), both over the same run of samples as the drops — each
    "not recorded for this class" where the series is absent, and "could
    not be read" where reading it failed — and the peak hour of the day
    over `history_hours` ("could not be read" likewise). The suggestion carries
    `show policy-map interface <name> <input|output>` only for a device
    whose configuration grammar is `ios` and an interface name that is one.
  * Not evaluated: no `qos.*` drop series for the device; none inside the
    window; samples that stop before now (above); no class that could be
    judged (above); samples that could not be read; or a
    `thresholds.qos_drop_ps` that is not above zero, which would call every
    measured class a dropping one. Never "not dropping". (A device that
    separates the two and whose classes are measured now but have no
    congestion series is evaluated and clean: no class has a queue to
    overflow.)
  * Not seen: on a hierarchical policy the parent class counts its
    children's drops and the series name carries no parent, so a congested
    child can be reported together with its parent.

## Words

A finding is read at 3 am by somebody who did not ask for it. A title names the
device, and the port where there is one; a count agrees with its noun; a time
is a time (`2026-12-25 04:10 UTC`), never a number of milliseconds; a rate over
a handful of packets is not a rate. The commands offered to confirm it run on
the device the finding is about: none for its far end, and none in IOS syntax
for a device that does not speak it (`words.rs`, and the last step of every
scan).

## Tests

Table-driven per check with hand-built collected rows and configs; the
"not enough data" path of each; stable ids across scans; resolve after two
clean readings, never after two scans of one, never while a document of either
end is still the old one, never on scans that could not judge the subject, and
after two scans where a line in the log proves it; a port or a class that one
reading lacks held and one that two lack over; over after a week that could not
judge it, not counting the time Nocturne was closed; what each finding waits
for, and what its page offers for it (a reading, a backup, a scan after
either); what puts two holders of an address on one network, each kind of
evidence and the case next to it that is none;
every row of the table under [Alerts](#alerts), with a stand-in for the monitor
(`tests/alerts.rs`) and once with the real one, from the cable to the change
that repairs it (`nocturne-suite/tests/findings.rs`); dismiss
with expiry; debounced auto-scan on events, also under a steady stream of
them; coverage report, also after a scan of one device, also after a
scan limited to some checks, after a check is switched back on or a setting
it reads is put right, and as an earlier version stored it (rows with no
time of their own); a QoS class back from a hole with nothing over the
threshold judged, not held; a series row with no sample, and a read the
store cannot answer (an unreadable stored value stands in for it — and, for
the busiest hour alone, a sample time that is not a whole number), neither
of them a measurement; a value of the wrong kind refused on write, and one
already stored stopping only the checks that read it;
`insights.fix` → `changes.create` payload; alert raising threshold;
a scan over 500 devices × 48 interfaces finishes in well under a second
(these run after every collection). A twin beside its original, and a
property test: for random real networks, any lab added beside them leaves
every finding about a real device as it was.

QoS: the real interface-only capture
(`nocturne-drivers/tests/profiles/cisco_ios/config/asr-subinterfaces.txt`)
is the negative case of both configuration checks, and the same real
sections inside a hand-written whole configuration are the positive one —
and, stopped at four different points, the cut-off one. The repository has
no real configuration with policy-map definitions and no recorded `qos.*`
series; everything else in those tests is written by hand and labelled so,
including the NX-OS, IOS XR, OS10 and ProCurve listings that must not be
judged.
