# Completing Nocturne: what is still missing, and how each piece is built

Nocturne's engine can do more than a person can reach. Eighty-three of its
methods are named by no screen; some screens end in front of a wall; and a few
things every network operator has had for twenty years — one alert for an
outage instead of one per device behind it, a map with a floor plan under it,
a screen for the wall — are not there at all. This document closes that
distance. It specifies every piece that is still missing outside five
subjects with specifications of their own, precisely enough to build without
guessing, and cuts them into deliveries that can be built side by side.

What is missing was found in three ways, and each piece says which:

* a comparison, feature by feature, with The Dude (MikroTik's Dude 4 manual):
  of 57 things it does, 19 were there, 25 in part and 13 not at all (parts 1
  to 9);
* what earlier reviews of the code left open (part 10);
* using the application as the person who runs the network would, screen by
  screen: a method without a screen, a dead end, a missing empty state, a
  task that takes too many steps, a detail everybody expects (part 11). Where
  a finding was seen in the running application it says *seen*; where it
  comes from reading the code it says *read*.

**What this is not.** Radio links (`spec-radio-links.md`), local alerts
(`spec-local-alerts.md`), Discovery's screen, reading tables over SNMP, the
dead-man switch after a failed rollback, racks and places, cameras, and people
with roles are specified or being built elsewhere. This document says where
it touches them and assumes no name of theirs that is not in the tree. It
adds no second way to a device, to an alert or to a person: every write to a
device goes through the change pipeline, every notice through the monitor.

It is long because it is a set. A builder reads "Rules every part keeps", the
part their delivery names, and that delivery's row in the build plan. Nothing
else is needed.

## Contents

1. A screen for service checks
2. Parents: one alert for an outage
3. Maps: pictures, things that are not devices, maps in maps, live values
4. More kinds of check
5. Notices: again until somebody has it, quiet hours, a rise, and taking back
6. A chart of any SNMP object
7. Looking into a device over SNMP
8. The wall
9. Saving, restarting, and applying at a time
10. What reviews left open
11. What using the application showed
12. Methods, events and settings added
13. Build plan
14. Not building, and why
15. Decisions
16. Not verified, and open

## Words

* **Asked**: a device is asked when monitoring is on for it and the monitor
  has a way to poll it (`poll::plan(device).any()`). A device nobody can ask —
  a switch without management, monitoring off — is *not asked*. Nothing is
  known of its health, and nothing here ever calls it down.
* **Silent**: an asked device whose record says `down`: `down_after` polls in
  a row went unanswered.
* **Parent**: a device that another one hangs on, seen from where Nocturne
  runs: if every parent is out, the device cannot be reached whatever its own
  health.
* **The way**: the parents of a device, and their parents, up to the device
  Nocturne itself is plugged into (the *root*).
* **Outage**: one cause and every device that cannot be reached because of
  it.
* **Notice**: a message to people: *firing*, *worse*, *again*, *resolved*. An
  alert is a record; whether anybody is told of it is decided by one function
  (`announce_if_due`), and still is after this document.
* **Map**: a saved view of the topology (`topology.views`). **Scene**: what a
  person put on a map: pictures, notes, areas, gates and values.
* **Thing**: something on a map that is not a device of the inventory: a
  provider's cloud, a building, a tower, a box nobody manages.
* **Reading**: a named SNMP object that the monitor records like any other
  series.
* **Board**: a page of tiles for a screen on the wall.

## Rules every part keeps

They are the repository's own (`CLAUDE.md`), said here with what they mean for
this work.

* **One RPC surface.** A new method has its handler, a test through
  `App::rpc`, a row in part 12, a line in its feature's specification, a
  TypeScript type in `ui/src/api/types/` when a screen uses it, an entry in
  the assistant's boundary (`crates/nocturne-assistant/src/tools/boundary.rs`)
  with the reach part 12 gives it, and an entry in the suite's method test.
  The last two files are shared by every delivery, so a builder does not edit
  them: the delivery's report quotes its rows of part 12 and they are added
  when it is merged.
* **Features do not link to each other.** Where a part needs another feature
  it calls the method by name and says here what it does when the answer is
  `unknown_method`.
* **A refusal names its field.** A save that refuses answers `invalid` with
  `details.field`, the parameter it is about, in words a person can act on.
  The tables below give the words.
* **Unknown is not empty and not zero.** A value nobody read is `null` in the
  answer and "—" or a sentence on the screen, never 0.
* **Every change a person makes is audited**, with the name of what changed
  and never a secret, a pattern typed by a person, or a value read from a
  device.
* **Lists have a cap and say when they reach it.**
* **Screens** follow `docs/dev/spec-ui-pages.md`: a skeleton shaped like the
  content, an empty state with the one action that fills it, an error with
  its message and Retry; everything by keyboard; both themes; 1280 × 720, and
  900 pixels of content with the assistant's dock open; words, icons and
  position beside every colour. What a person can filter or open is in the
  address (part 11.7).
* **A build may meet data of a later one.** The first delivery merged after a
  release that stores something the release cannot read (a new kind of check,
  a new intent of a change) appends a step to `SCHEMA` in
  `nocturne-app/src/store.rs`, empty but for a comment if it needs no table.
  The older build then refuses to open the data and says why, as
  `docs/TRYING-IT.md` promises, instead of failing on one list in the middle
  of a screen. (Delivery `files` appends one anyway.)
* **Tests are named for the behaviour** and fail if the behaviour is taken
  away. The names below are the tests to write; a builder adds others.

---

## 1. A screen for service checks

**Today** (read): the engine is complete — eight kinds, `checks.list`, `.get`,
`.save`, `.delete`, `.run_now`, `.history`, `.kinds`, five states, availability
from an exact history, alerts — and no screen uses any of it. A person cannot
add a check. The rule editor shows three built-in rules about checks and
cannot make a fourth: `vocab.ts` leaves `check_state` out of its list.

Nothing changes in the engine for this part.

### Monitoring → Services

A tab after Health (icon `ListChecks`), offered when the build answers
`checks.list`. Its badge is the number of checks that are down
(`monitor.status.checks.down`), never including those that cannot run.

Address: `/monitoring/services?status=&kind=&dev=&q=&check=`. (`device=` is
taken: Monitoring opens a device's page with it.)

**The list** reads `checks.list` with the filters, 200 a page, "Show more"
below when there is a `next_cursor`; again on `checks.ran` and on
`monitor.status_changed {what: "checks"}`.

| Column | Shows |
|---|---|
| State | a pill, in the words below |
| Service | the check's name and its kind (`HTTPS`), and, in the row's tooltip, what it asks |
| Device | the name, a link to the device's page, `LAB` where it is one |
| Asks | the target as a person would say it: `10.0.0.5:443/health`, `example.net A`, `sysUpTime.0` |
| Answer | the response time; "—" when nothing answered; for `cannot_run` the reason, cut with an ellipsis |
| Since | how long it has been in this state |
| Certificate | days left, only where the kind sees one; amber inside the warning margin. Hidden by default |
| Every | the interval. Hidden by default |

| `status` | Word | Tone | Says |
|---|---|---|---|
| `up` | Up | ok | |
| `warning` | Warning | warn | available now, not for much longer |
| `down` | Down | crit | |
| `cannot_run` | Cannot run | idle, with a warning icon | "Nothing is known about the service": it is not an outage and never red |
| `unknown` | Not run yet | idle | |
| any, check off | Off | idle | |
| any, device not monitored | Not watched | idle | "Monitoring is off for this device" |

Order: down, warning, cannot run, not run, up, off; then by name. Filters
above it: state chips with counts (All · Down · Warning · Cannot run · Up ·
Off, from `monitor.status.checks`), kind, and a search box (`filter`: name,
device or host). `/` focuses it.

*Row*: one click selects and opens the check at the side (part 11.6); Enter
does the same. Its menu: Run now · Edit… · Switch off (or on) · Copy to other
devices… · Open the device · Delete….
*Several rows* (checkboxes): Run now, Switch on, Switch off, Change how
often…, Delete…. `checks.run_now` takes 50 at a time: more go in calls of 50,
one after another, with one progress line; what it skipped is said with its
reason ("3 were not run: monitoring is off for their device").

*Primary button*: **Add a check**. Beside it: **Find services…**.
*Palette*: "Add a service check", "Find services on a device", "Run every
check that is down", "Show services that are down".

*Empty*: "No service is being watched yet" / "Monitoring knows whether a
device answers. A check asks for what people use: a web page, a name server, a
certificate, a port." [Add a check] [Find services…]
*Nothing matches*: "No check matches these filters" [Clear the filters].
*Checks switched off for the installation* (`checks_enabled: false`): a line
above the list: "Service checks are switched off, so nothing here is being
asked. What you see is what was last found." [Settings → Monitoring].

### Adding and editing: `CheckDrawer`

One form, top to bottom; nothing is hidden behind steps.

1. **What to ask** — eight choices, each with its line from `checks.kinds`.
   On an edit the kind is fixed ("Make a new check to ask something else").
2. **Where** — the device picker, one or many. With one device, "Ask another
   host instead" opens a field (`host`): for a service behind the device. A
   lab device needs it, and the form says so before the engine refuses.
3. **What answers** — the fields of the kind, below.
4. **Name** — filled in from the kind and the port ("HTTPS 443", "DNS
   example.net") until a person types one.
5. **How often** (15 s, 30 s, 1 min, 5 min, 15 min, 1 h, 1 day, or typed) and
   **Give up after** (the kind's default as the placeholder).

| Kind | Fields, with the default as the placeholder |
|---|---|
| `icmp` | echoes per run (3); "Down when this share is lost" (100 %) |
| `tcp` | port |
| `dns` | name; record type (A); the answer must contain; port (53) |
| `http`, `https` | path (/); port (80, 443); method (GET); accepted statuses (any 2xx or 3xx); the page must contain; follow redirects (3); https: check the certificate (on), warn this many days before it expires (the setting) |
| `tls` | port (443); server name; must be trusted (on); must be for that name (on); warn this many days before |
| `ntp` | port (123); down when the clock is off by more than (any answer is up) |
| `snmp` | object, by name or number (`sysUpTime`) |

An empty field is left out of the call, so the engine's default stays the
engine's. **Save and run** saves, runs the check once and shows what it found
in the same drawer: "Up — 200 in 84 ms", or "Down — connection refused" with
[Change it] and [Keep it as it is]. For several devices it makes one check on
each, 50 at a time, and ends in a list of what was made and what was refused
("AS3 has a check called `HTTPS 443` already"), with [Try the refused ones
again]. A refusal is shown at the field `details.field` names. Closing a
changed form asks (part 11.7).

*Copy to other devices…* is the same drawer with everything filled in and the
devices empty.

### Finding services: `FindServicesDrawer`

A person adds a server and wants what runs on it watched, without knowing the
port numbers. They pick one to twenty devices and press **Look**. The screen
starts `probe.ports {device, ports}` for each (a job of the toolbox; a build
without it does not offer the button) with exactly the ports of this table,
and lists what is open with a tick box each, already ticked, except where a
check with that port exists ("watched already"):

| Port | Becomes |
|---|---|
| 80, 8080 | `http` |
| 443, 8443 | `https` |
| 53 | `dns`, asking for a name the person types once for all of them |
| 22, 23, 25, 110, 143, 389, 445, 465, 587, 636, 993, 995, 1433, 3306, 3389, 5432, 5060, 6379, 8291, 8728 | `tcp`, named for the usual service (`SSH 22`, `LDAP 389`, …); once part 4 is in, 25, 110, 143, 465, 587, 993 and 995 become `mail`, 445 `files`, and 1433, 3306, 5432 and 6379 `database` |

Below the list: "Ping" (`icmp`) for a device that has none, unticked: the
device's own polling already asks that. "Nothing answered on the 24 usual
ports" is an answer, with the ports listed. **Add 7 checks** makes them.

### One check: `CheckView` (a drawer; `?check=<id>`)

* the state in one sentence: "Down for 12 min: connection refused by
  10.0.0.5:443", with the code's own words underneath;
* **Availability** over 24 h, 7 days, 30 days or 90 days (`checks.history`):
  "99.92 % of the time it was measured", then a bar of the period in
  segments, up, warning, down and *not measured* — four patterns, not four
  colours — and the same as rows of text for a reader who cannot see it;
  "6 d 23 h 19 min measured, 41 min not". `availability_pct: null` reads
  "Nothing was measured in this period", never 0 % or 100 %;
* **Response time**: `check.rtt_ms` for the same period, with gaps as gaps;
  for a kind that sees certificates, the days left (`check.cert_days`) as a
  second chart from 30 days up;
* **What changed**: `events`, newest first: when, from what to what, how long
  the state before had lasted, why. When `truncated`: "The newest 500 of
  1,240 changes" and [Older], which pages with `until`;
* **Facts** of the last run: status, final address, certificate subject,
  issuer and end, protocol, offset — only those that were measured;
* buttons: Run now · Edit… · Switch off · Tell me when… (the rule editor,
  filled with this check, below) · Open the device · Keep as evidence.

### On a device's page

`DeviceServices` (used by Monitoring's page of a device): the checks of that
device in the same rows without the device column, [Add a check] with the
device filled in, [Find services…]. Empty: "Nothing but the device itself is
watched here."

### Rules about checks

`RuleDrawer` gains the condition "A service check": *which* — any, any of
these kinds, or one check — and *finds it* down / with a warning / cannot run
(`Condition::CheckState { check, kinds, state }`). `conditionText` says it back:
"An HTTPS check finds the service down". "Test this rule" already works in the
engine.

### Tests

Unit: `an_empty_field_is_left_out_of_the_call`,
`a_name_is_suggested_until_one_is_typed`,
`every_open_port_becomes_the_check_of_the_table`,
`a_port_that_is_watched_already_is_not_offered_twice`,
`time_that_was_not_measured_is_neither_up_nor_down`,
`a_check_that_cannot_run_is_never_drawn_as_an_outage`,
`more_than_fifty_checks_run_in_several_calls`.
End to end (`ui/tests/services.spec.ts`, against a listener the test starts on
loopback): `a_check_is_added_run_and_seen_to_go_down`,
`a_check_that_goes_down_raises_the_built_in_alert`,
`services_are_found_on_a_device_and_added_together`,
`a_rule_about_one_check_is_made_from_the_check`,
`the_filters_are_in_the_address_and_survive_a_reload`.

---
