# Completing Nocturne: what is still missing, and how each piece is built

Nocturne's engine can do more than a person can reach. Of its 482 methods 81
are called by no screen (ten of them Discovery's, whose screen is being
built); some screens end in front of a wall; and a few things every network
operator has had for twenty years — one alert for an outage instead of one per
device behind it, a map with a floor plan under it, a screen for the wall —
are not there at all. This document closes that distance. It specifies every
piece that is still missing, outside a few subjects with specifications of
their own, precisely enough to build without guessing, and cuts them into
deliveries that can be built side by side.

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

**What this is not.** Radio links (`spec-radio.md`), local alerts
(`spec-local-alerts.md`), Discovery's screen, reading tables over SNMP, the
dead-man switch after a failed rollback, the way back in
(`spec-way-back-in.md`), racks, ports and places (`spec-physical.md`), cameras
(`spec-cameras.md`), what a device is (`spec-identify.md`), and people with
roles (`spec-people.md`) are specified or being built elsewhere. Where a part
touches one of them it says so, in the names their specifications had on 25
December, and part 13 says who comes first where two plans change one file.
Five testers got through a working day each on 25 December. What they found is
here where it needed a design; a plain fault is repaired from their own list,
and part 13 says by whom. It adds no second way to a device, to an alert or to
a person: every write to a device goes through the change pipeline, every
notice through the monitor.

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
  a row went unanswered. One that answers and lets nobody read it is **not
  readable**, and not silent (part 2, *Down says why*).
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
* **Windows first.** For now Nocturne is built, tested and released for
  Windows. What a person sees and does is specified for Windows: paths, keys,
  notifications, services, file dialogs. The code stays portable; nothing
  here waits for Linux or macOS, and what is said about them is marked
  *later*. The server is a Windows program too, and a browser on any computer
  may open it.
* **A list that was cut says so, and goes on.** One line under it, always the
  same piece (`design/CutLine`, written by `pieces`): "500 of 1,204" [More]
  where the method pages (`cursor`, `before_id`), "The first 500 are shown.
  Narrow the filters" where it does not. A number in a heading, a chip or a
  badge comes from the engine; one that was counted in the browser says of
  what ("4 of the 200 shown"). A click on the head of a column asks the engine
  where its method can sort; where it cannot, the line under the list says
  what was sorted: "sorted among the 200 shown". **Today** (read) Compliance
  asks for 500 rows, Changes for 200 and its badge for the same 200, a
  change's history for the newest 300 entries of the whole audit trail, of
  which it keeps its own, and none of them says so.
* **What the engine reads, a screen can say.** A parameter a method takes is
  sent by some screen or stands in the list of those that need none, with the
  reason (part 11.13); a test compares the two (part 11.13, *What no screen
  sends*).
* **A name is a link.** Wherever a screen writes a device, a port or an
  address, it writes it with `app/Named` (part 11.3): a click opens the
  thing, the right button and the menu key show what can be done with it. No
  message shows the name of a method.
* **Ask before what can be lost, not before what only reads.** Something that
  can change a device, or lose something a person made, asks. Something that
  only reads asks from 20 devices on, naming the number; below that it starts
  at once and its message has [Stop] (part 11.14).
* **Screens** follow `docs/dev/spec-ui-pages.md`: a skeleton shaped like the
  content, an empty state with the one action that fills it, an error with
  its message and Retry; everything by keyboard; both themes; 1280 × 720, and
  900 pixels of content with the assistant's dock open; words, icons and
  position beside every colour. What a person can filter or open is in the
  address (part 11.7).
* **What a page offers while it is closed** — commands of the palette, entries
  in the menus of a device and of a port, what the box in the header can find,
  the list of keys — stands in an `offers.ts` in that page's own folder and is
  picked up by itself (part 13, *What `pieces` writes*), so that no shared list
  is edited. A folder inside a page's may have one of its own
  (`pages/monitoring/parents/offers.ts`), so two deliveries on one page do not
  meet in it. A delivery that owns the folder of a page moves the page's
  commands there (11.4).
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

### What the engine gains (contract)

* **`checks.list`** (read: `checks/store.rs`) orders by device and name only,
  looks for `filter` in the check's name although its comment promises the
  device's too, and cannot say which checks nobody is running. It gains
  * `sort: "device" (as today) | "state"`: down, warning, cannot run, not run
    yet, up, and last what nobody is watching; then by name;
  * `filter` over the check's name, its `host` and the device's name;
  * in every row `watched: bool`, the answer of `checks::watched`, which
    already decides the counts: false when the check is off, its device is
    not monitored, or monitoring or checks as a whole are off; and as a
    parameter, `watched?: bool`, only those.

  Names and watching are the inventory's, not the table's: the ids that match
  go into the query as one JSON list (`json_each`), so paging stays in SQL.
* **`checks.save {address, …}`** in place of `device_id`: for what is not in
  the list of devices, a web page at a provider or a name server on the
  Internet. A device that has this address already is used. Otherwise one is
  made: named after the address, `transport: "none"`, monitoring on, SNMP
  off. The check is looked at first, so a refusal leaves no device behind.
  The answer's `made_device: {id, name} | null` says which it was; both are
  audited.
* **A rule about one check** holds the check's id
  (`Condition::CheckState { check_id?, check, kinds, state }`; `base` writes
  the field), so that a new name does not leave the rule watching nothing.
  With `check_id` the other two stay empty.

### Monitoring → Services

A tab after Health (icon `ListChecks`), offered when the build answers
`checks.list`. Its badge is the number of checks that are down
(`monitor.status.checks.down`), never including those that cannot run.

Address: `/monitoring/services?status=&kind=&dev=&q=&check=`. (`device=` is
taken: Monitoring opens a device's page with it.)

**The list** reads `checks.list` with the filters and `sort: "state"`, 200
rows at a time (`cursor` is the number of rows already there; a shorter page
is the last), the cut line below; and again on `checks.ran` and on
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

Filters above it: state chips with counts (All · Down · Warning · Cannot run
· Up · Off, from `monitor.status.checks`), kind, and a search box (`filter`).
`/` focuses it. A chip sends `status` with `watched: true`, *Off* sends
`watched: false`, so a chip's number is the number of its rows.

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
2. **Where** — *a device* (the picker, one or many), or *an address of its
   own*. With one device, "Ask another host instead" opens a field (`host`):
   for a service behind the device. A lab device needs it, and the form says
   so before the engine refuses. An address of its own takes a name or an IP
   address (from `https://portal.example.net/login` it takes the host, the
   port, the path and *HTTPS* as what to ask) and says what the save will do:
   "Adds *portal.example.net* to Devices, monitored only, and watches it
   there", or "*WEB-1* has this address: the check goes there".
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
| 22, 23, 25, 110, 143, 389, 445, 465, 587, 636, 993, 995, 1433, 3306, 3389, 5432, 5060, 6379, 8291, 8728 | `tcp`, named for the usual service (`SSH 22`, `LDAP 389`, …); once part 4 is in, 25, 110, 143, 465, 587, 993 and 995 become `mail`, 445 `share`, and 1433, 3306, 5432 and 6379 `database` |

Below the list: "Ping" (`icmp`) for a device that has none, unticked: the
device's own polling already asks that. "Nothing answered on the 25 usual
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

`DeviceServices` (on the *Monitoring* tab of a device's page, part 11.3): the
checks of that device in the same rows without the device column, [Add a
check] with the device filled in, [Find services…]. Empty: "Nothing but the
device itself is watched here."

### Rules about checks

`RuleDrawer` gains the condition "A service check": *which* — any, any of
these kinds, or one check — and *finds it* down / with a warning / cannot
run. `conditionText` says it back: "An HTTPS check finds the service down",
"*portal* on WEB-1 cannot run", with the name the check has now; of a deleted
check it says "a check that was deleted", and the rule's row offers [Delete
the rule]. "Test this rule" already works in the engine. *Tell me when…* on a
check opens the editor with that check, its device as the scope and, for a
lab device, *Include simulated lab devices* on: a scope leaves labs out
otherwise, and the rule would never fire (read: `Scope.include_lab`).

### Tests

Engine: `the_worst_check_comes_first_on_every_page`,
`a_check_is_found_by_its_device`,
`a_check_nobody_runs_is_listed_as_not_watched`,
`a_check_on_an_address_of_its_own_makes_the_device_or_uses_the_one_there_is`,
`a_refused_check_leaves_no_device_behind`,
`a_rule_about_one_check_survives_a_new_name`.
Unit: `an_empty_field_is_left_out_of_the_call`,
`a_name_is_suggested_until_one_is_typed`,
`every_open_port_becomes_the_check_of_the_table`,
`a_port_that_is_watched_already_is_not_offered_twice`,
`time_that_was_not_measured_is_neither_up_nor_down`,
`a_check_that_cannot_run_is_never_drawn_as_an_outage`,
`more_than_fifty_checks_run_in_several_calls`.
End to end (`ui/tests/services.spec.ts`, against a listener the test starts on
loopback): `a_check_is_added_run_and_seen_to_go_down`,
`a_web_site_is_watched_in_one_form`,
`a_check_that_goes_down_raises_the_built_in_alert`,
`services_are_found_on_a_device_and_added_together`,
`a_rule_about_one_check_is_made_from_the_check`,
`the_filters_are_in_the_address_and_survive_a_reload`.

Built in: `services`; `check_id` with its evaluation `base`.

---

## 2. Parents: one alert for an outage

**Today** (read): every silent device raises its own critical alert. A core
switch that fails takes thirty others with it, and thirty-one messages go out
within a minute, the one that matters somewhere among them. Within one device
the monitor already has the right idea — a device that is down holds back its
interface and threshold alerts — but nothing knows that one device is reached
through another.

The monitor gains a list of what each device hangs on, fills it in from the
map, and tells people about the cause. The devices behind it are still
recorded, still shown, and still announced if they do not come back with it.

### What a device hangs on (contract)

A record per device in the collection `monitor_parents`, its id the device's:

```rust
struct Hangs {
    device_id: String,
    parents: Vec<Parent>,        // at most 8; empty = hangs on nothing
    source: ParentSource,        // who says so, for the record as a whole
    since: i64,                  // since when this has been the answer
    seen_at: Option<i64>,        // source map: when the map last said it
    updated_at: i64,
}
struct Parent {
    device_id: String,
    interface: Option<String>,   // the parent's port towards this device, spelled as the parent spells it
    via: Option<String>,         // what stands between them and cannot be asked: "switch in the gatehouse", at most 64
}
enum ParentSource { Typed, Feature, Map }   // snake_case, the stronger first; `feature`: another feature wrote it by method name
```

Seen from where Nocturne runs: the parent is the *nearer* one. A device with
two uplinks has two parents and is cut off only when both are out.

Three answers, and they are not the same: **no record** is *not known*; a
record **without parents** is *hangs on nothing*, which somebody decided; a
record with parents names them. A stronger source replaces a weaker one and
never the other way round.

| Method | Params → Result |
|---|---|
| `monitor.parents.list` | `{device_ids?, filter?, limit?: 500, cursor?}` → `{rows: [ParentRow], next_cursor?, root: {device_id?, device?, how: "chosen"\|"own_port"\|"gateway"\|"unknown"}, without: n}` |
| `monitor.parents.save` | `{device_ids: [..], parents?: [{device_id, interface?, via?}], mode?: "replace"\|"add"\|"remove"\|"forget", source?: "typed"\|"feature"}` → `{rows: [ParentRow], skipped: [{device_id, device, why}]}`; 1 to 500 devices. `replace` with an empty list says "hangs on nothing", and the map does not fill that again. `forget` deletes the record, and where the map may fill in, its answer is there at once: the rows say it. Taking the last parent away with `remove` is a `forget`, not a "hangs on nothing". With `source: "feature"` a device about which a person said something is left as it is and named in `skipped`; its `forget` deletes only what a feature wrote |
| `monitor.parents.suggest` | `{device_ids?}` → `{suggestions: [Suggestion], not_on_the_map: [device_id], root, warnings: [..]}`; nothing is written |
| `monitor.parents.below` | `{device_id, interface?}` → `{devices: [{device_id, name}], total, also_unasked: n}`: the asked devices that would be cut off if this alone were out |
| `monitor.outages` | `{}` → `{outages: [Outage], generated_at}` |

```rust
struct ParentRow { device_id, device, lab: bool, asked: bool,
    status: Option<Status>,                 // up | silent | cut_off | not_polled; None when not asked
    said_by: Option<ParentSource>,          // None: not known. With parents: [] it means "hangs on nothing"
    since: Option<i64>, seen_at: Option<i64>,
    parents: Vec<ParentView>,               // Parent + { device, asked, port_up: Option<bool>, port_read_at,
                                            //   doubted_at: when this device answered although that parent was out }
    below: u32 }                            // asked devices that hang on it, at any depth
struct Suggestion { device_id, device, parents: Vec<Parent>, why: String,
    confidence: Confidence,                 // of the weakest link it rests on, as in the topology
    replaces: Option<Hangs> }               // what a person or a feature said and this would change
struct Outage { alert_id, what: "device"|"port"|"not_asked",
    device_id, device, interface: Option<String>, via: Option<String>,
    since, devices: Vec<{device_id, name, since}>, /* at most 200 */ total: u32 }
```

What `monitor.parents.save` refuses (`invalid`, `details.field`):

| Field | When | Words |
|---|---|---|
| `parents` | the device itself | "`SW-A` cannot hang on itself" |
| `parents` | a loop | "`SW-A` already hangs on `SW-B` (SW-A → SW-C → SW-B), so `SW-B` cannot hang on `SW-A`" |
| `parents` | more than 8, or the same device and port twice | "at most 8 parents, each named once" |
| `device_ids` | none, or more than 500 | "name 1 to 500 devices" |
| — | an unknown device | `not_found`, naming it |

`interface` is matched against the parent's last interface table
(`ifname::long` on both sides) and stored in the table's spelling; a name the
table does not have is stored as typed. Audit: `monitor.parents.save`, one
entry a call, with how many devices and the first ten names.

### Filling it in from the map

`monitor.parents.suggest` asks, by name, `topology.get {layer: "physical",
filter: {}, include_endpoints: true}` (the empty filter, so that a filter
saved with the default map leaves nothing out) and walks it outwards from the
root:

1. **The root** is the setting `root_device_id`. Without one it is worked out
   from the machine Nocturne runs on (`nocturne_netprobe::local`): the switch
   whose port learnt this machine's own MAC address (`locate.host`), else its
   default gateway, matched to a device's address, to an address on any
   device's interface, or through the last ARP tables to a device's MAC. When
   nothing matches, `how` is `unknown`, nothing is suggested, and the answer
   says: "Nocturne does not know which device this computer is plugged into.
   Choose it, and the map can say what hangs on what."
2. Every device one step further from the root than a neighbour has that
   neighbour as a parent, at the port the link names. Equal steps give several
   parents: that is redundancy.
3. A link of confidence `confirmed` or `one_sided` counts, whatever protocol,
   lab wiring or person reported it. An inferred link counts when it rests on
   a MAC table; one that rests on a shared subnet never does.
4. An asked device without any link: `locate.hosts` with its address where the
   build has that method, else `locate.host`, 200 at most per call. The answer
   counts when its best port is on a device that is on the map. This is how a
   server, a printer or a camera behind a switch nobody manages is placed: at
   the port of the last switch that can be asked.
5. Lab devices form islands of their own: the root of a lab is its node with
   the role `nms`, else its first router by name.

`parents_from_map: fill` (the default) applies the suggestions by itself: at
start, and at most every five minutes after `topology.changed`. It writes only
where there is no record or one of its own, replaces its own earlier answer
when the map says something else, and leaves one audit entry a run ("Filled in
what 14 devices hang on, from the map"). `off` waits for a person.

**An answer the map no longer gives is kept.** A link that is missing from the
last tables may be the very outage somebody is about to be told of. So the
record stays as it is and `seen_at` says how old it is ("from the map, last
seen on 3 December"); only another answer, or a person, replaces it.

**Its cables, too.** The same run keeps every link of the map that is
`confirmed` or `one_sided` and has a port at both ends, in the collection
`monitor_links`: `{id, a: {device_id, interface}, b: {device_id, interface},
seen_at}`. Here as well a link the map no longer gives is kept, and another
one at either port takes its place. *The same event, seen from two ends* rests
on it.

**A wrong guess corrects itself.** A device that answered after its parent was
judged down can be reached without it, whatever the map or a person says. Its
later failure is then its own and is announced as such, and the tree marks the
parent: "answered at 14:20 although SW-CORE was down". So a switch that was
taken out of service and never removed can hold back nothing.

### The rule: `outages.rs`

One function says what stands between a silent device and the people who would
be told. `announce_if_due` asks it, through a new field of `Look`, for an
alert whose rule's condition is `device_down`; for one about a port, or one
that another feature raised, it asks the questions of the next section; and
for no other.

```rust
enum Standing {
    /// Nothing nearer is out. This is the device's own failure.
    Own,
    /// Something nearer, or something beside it, has not been asked since this
    /// device fell silent.
    Asking { until: i64 },
    /// It cannot be reached because of this.
    Behind(Cause),
    /// What it was behind has come back; the device may still be starting.
    Settling { until: i64 },
}
struct Cause { device_id, device, interface: Option<String>, via: Option<String>, alert_id: String, since: i64 }
```

* **A parent is out** when it is asked and silent. A parent that is not asked
  is looked through: it is out when all of *its* parents are, or when the
  devices on it are a silent group.
* **A silent group**: asked devices whose only parent is the same device at the
  same port (or the same device that is not asked), when either every one of
  them is silent, two at least, or three or more of them, half at least, fell
  silent within two minutes of each other. The parent answers; what sits on
  that port does not. The first is an unmanaged switch that lost its power, the
  second one that stopped powering what hangs on it. Where the port of a
  parent is not known there is no group: "somewhere on SW-CORE" is no place
  two devices share.
* **A device is behind** a cause when every one of its parents is out, and its
  own last answer is older than the moment each of them was judged down
  (`DeviceRecord` gains `down_since`). Among several causes the one that began
  first is named.
* **The cause is the furthest one up**: from an out parent the walk goes on
  while that parent is itself behind something. At most 32 steps, no device
  twice.

Thirty devices do not fall silent in the order of the cables. So, when a
device is judged down, before anybody is told:

* its *witnesses* are its asked parents (looking through those that are not)
  and up to 50 devices that share its port. Each one that has not been polled
  since this device's first unanswered poll — `first_failed_at` in the
  `DeviceRecord`, new beside `last_ok_at`; `spec-physical.md` wants it as well
  (its D2) — is asked at the next tick
  whether it answers (the first part of a poll, without counters), and again
  every two seconds until it has answered or is judged down, through the same
  gate as every other poll;
* the notice waits, `Asking`, until every witness is decided, or for
  `outage_wait_s` (60 s) after the device was judged down. With the shipped
  settings that is two or three seconds: an unanswered ping takes one;
* nothing waits longer than that for a clock. A witness that is decided looks
  at the alerts waiting for it at once, and the pass that pays held-back
  notices (`announce_owed`, every 15 s today) also comes at the earliest
  `waits_until`. That pass leaves out alerts with `behind`: they owe nobody
  anything, and a thousand of them would fill the page it reads (200) and keep
  others waiting;
* the two lines the event log keeps of it, `device_down` and `device_up`, take
  `first_failed_at` and `last_ok_at` into their `body`. Their own time is two
  polls late, and whoever asks afterwards, a camera's page for one, wants the
  first answer that was missed.

**Somebody is always told.** `Behind` names an open alert, never just a
device. If the cause has none:

* a silent device outside every `device_down` rule's scope gets its alert
  under the rule of the device behind it, with the key that rule would use for
  it, so a later evaluation finds the same alert. This module also resolves
  it when the device answers: an evaluation passes over a device its rule does
  not cover (read: `rules.rs`), so nothing else ever would;
* a silent group uses the open `interface_down` alert of that port, if that
  one tells at least the same people at least as loudly: its severity is not
  lower than the group's, and its rule's channels hold those of the group's
  rule (no channels named: everybody). Else one is raised under the rule of
  the devices in it, key `dedup_key(rule, parent, "behind:<port>")`, about the
  parent, instance the port: "10 devices behind SW-CORE Gi1/0/5 do not
  answer", or, with a `via`, "10 devices behind the switch in the gatehouse
  (SW-CORE Gi1/0/5) do not answer"; for a part of them "9 of 11 devices behind
  … fell silent within 40 s". The detail names the first ten and says what is
  known of the port: "The port is down." / "The port is up, so whatever is on
  it has lost its power or failed." / "The port was last read 40 min ago." It
  resolves when one of them answers, or, for a part, when half of that part
  does. (The sweep in `rules.rs` that resolves an alert whose instance no
  finding names leaves keys with `behind:` to this module.)

**When the cause ends** every device that was behind it is due at once and
every 15 s, and its notice waits for `outage_settle_s` (180 s): a switch powers
its cameras, and a camera takes a minute to start. One that answers resolves
without a word. One that does not is announced: "CAM-14 is down", with
"SW-CORE came back at 14:22; this one did not" in its detail.

**A single device on its port** is never a group. Its alert says what it can:
"Its port, SW-CORE Gi1/0/5, is down as well", and an alert about that port
stands behind it (next section).

The title of a silent device's own alert says how much hangs on it: "SW-CORE is
down; 31 devices hang on it" (`monitor.parents.below`, counted when the alert
is raised). When it is the root: "Nothing answers. SW-1, which this computer is
plugged into, is silent, or this computer has lost its network."

*Consequences that need no code*: a maintenance window over a switch keeps
everything behind it quiet, because the devices are behind an outage whose
notice is muted; acknowledging the cause does not wake anybody about the
others; a device with monitoring switched off for the work is looked through.

### The same event, seen from two ends

**Today** (seen): one loose cable made eleven alerts — *Uplink down* at both
ends, "is up but has no link" at both ends, "is flapping" from the log,
"changed state 4 times" for the port and for every VLAN interface over it —,
and one dead switch made three, with a fourth when it came back. All of them
were true, and that is how people stop reading.

So an alert about a port, and one that another feature raised, can stand
behind another as well. It does when an open alert is about the same thing or
about the other end of the same cable. In this order:

1. **The device is silent.** What another feature raises about it, or about a
   port of it, goes behind its *Device down*. (The monitor's own rules hold
   theirs back already.)
2. **The other end is silent.** An alert about a port goes behind the *Device
   down* of the device its cable leads to. That device is a witness as above:
   the notice waits, `Asking`, until it has been asked since the port went
   down.
3. **The other end says the same.** Of two alerts about the two ports of one
   cable the first leads; of two found in one pass, that of the nearer device.
4. **The same port, another voice.** A finding, a detection or a line of a log
   goes behind the monitor's own alert about that port, which knows when it is
   over; where there is none, behind the first of them.
5. **What rests on it.** A sub-interface goes behind its port (`parent` in the
   interface table), a bond or a port-channel behind the last of its `members`
   once all of them are down; while one carries, its members stand for
   themselves. A VLAN interface has no cable: one that is down in the same
   reading as a port of that switch goes behind that port's alert.

Nothing is joined along an inferred link, and nothing because it came at the
same moment. And **nothing gets quieter by it**: an alert goes behind another
only when that one tells at least the same people at least as loudly, as for a
silent group; otherwise both are told. While it is behind it tells nobody.
When the leading one ends and this one is still open, it is due after
`outage_settle_s`.

The list shows the leading alert with "+3 behind it", and its drawer has *Also
seen by*: "the other end: B-SW07 Gi0/1 is down", "a line in its log", "a
finding: …", each a link.

**A restart belongs to the outage it ended.** `alerts.raise` takes
`with_outage`, a sentence. Where the device has a *Device down* that is open,
or that ended less than ten minutes ago, the sentence is written on that alert
("It had restarted at 14:05, after a loss of power"), nothing is raised, and
the answer says `{alert_id, joined: true}`. The detection of a restart nobody
planned passes one; and where a window that was open at that moment covers the
device it is no detection at all (`reload.rs` asks `maintenance.list` by name,
as `protected.rs` beside it does).

**What flaps is a port.** The findings' check `interface_flapping` leaves out
what has no cable of its own: VLAN interfaces, loopbacks, sub-interfaces.

### Down says why (contract)

**Today** (seen): a cut cable, a switch without power, a refused login and a
changed host key are one sentence, "The device has not answered for several
polls in a row", in the alert, on the page and in the message; for two of the
four it is not even true. Which of its ways failed, and how, is known at every
poll (`sources` of the `DeviceRecord`). The device's own pages show it for a
minute, until a poll that asked nobody wipes it (that much is being repaired,
`vault`); the alert, its drawer, the message and the overview never say it.

What every screen gets with a device says it (`nocturne-app/src/model.rs`,
written by the monitor):

```rust
struct DeviceState { /* … */
    why: Option<Why>,          // what does not work, for as long as it does not
    quiet: Option<Quiet>,      // the window that covers it now
}
struct Why { kind: WhyKind, text: String, since: i64,
    answers: Vec<String> }     // what does answer: "icmp", "tcp/22", "snmp"
enum WhyKind { NoAnswer, NoSuchName, NoRoute, PortClosed, LoginRefused, HostKey, SshTooOldOrNew, Session, SnmpSilent }
struct Quiet { window_id: String, window: String, until: i64 }
```

| What happened | It is | and says |
|---|---|---|
| nothing answers | **Down** | "No answer to a ping or on port 22 since 04:34" |
| nobody knows its name, or there is no way to it | **Down** | "The name service does not know `sw-block-c`" · "This computer has no route to 10.9.0.4" |
| the connection is refused | **Not readable** | "It is there, and nothing listens on port 22" |
| the login is refused | **Not readable** | "It answers, and refuses the login *Switch login* since 04:34" [Correct it…] |
| the host key is another one | **Not readable** | "Its host key has changed, so Nocturne does not log in" [Look…], the dialog of 11.1 |
| the two have no way to encrypt in common | **Not readable** | "It answers, and offers only `diffie-hellman-group1-sha1`; old algorithms are switched off here" [Settings → Connections] |
| the login works and nothing after it does: no prompt, a command that never ends | **Not readable** | "The login works, and its prompt was not recognised. Is it a Cisco IOS?" [Its device type…] |
| it answers a ping and no SNMP, and nothing else reads it | **Not readable** | "It answers a ping and nothing over SNMP: the community may be wrong, or SNMP is off there" [Its SNMP login…] |
| one way fails, and another reads it | **Up** | under *Monitoring* on its page, as today |

**There, and not readable, is not down.** A refusal is an answer. Today a
device that is only logged in to is called down for one (read: `poll.rs`
counts it as a failed poll). Such a poll now counts as answered. Of a device
nobody logs in to, a printer or a camera, a refusal is as good as an echo: it
is *Up*. It is asked on the port in its form, which reads *Also ask on port*
there, and on 22 when none is named. *Not readable* is amber wherever a state
is drawn, and people hear of it from a rule of its own: the condition
`not_readable`, built in as "A device answers and cannot be read", medium,
after 30 minutes. The strip of Monitoring has one problem for a reason, not
one for a device: "3 devices refuse the login *Switch login*" [Show them]
[Correct it…].

The kinds come from the typed errors the connection test tells apart (11.3,
`dev-try`), never from words in a message. `text` is one sentence: today that
of the ping and that of the port are joined with a semicolon, also when both
say the same (read, `poll.rs`). `since` is the first poll that
failed for this reason. The alert of a silent device takes the sentence for
its own (`said`, part 5), and so does the message; when the reason changes
while the device is silent, the next sighting rewrites it. The sentence "this
is the one alert you get for it" (`monitoring/Device.tsx`) stood beside a
device that had three (seen). It is drawn when it is so, which this part makes
the rule; else "Its own ports and limits are not judged while it is silent",
and under it the other open alerts about it and about the port it hangs on.

**Planned work looks planned.** During announced work every page showed the
alarm of a real outage, and the one real failure was one more red row (seen).
A device that an open window covers keeps its state and gets `quiet`, written
when a window opens, closes or is moved: "Down", and muted beside it "in the
window CampusFibre until 05:09", in the list, on the map, on its page and in
Health. Nocturne knows that a window covers it, not why it is silent, and says
no more than that. Counts keep the two apart ("0 down, 11 in a window": the
strip, the status bar, `overview.get`), and the overview has one row for the
window in place of eleven: "CampusFibre until 05:09: 11 of 11 do not answer".

**What is old says so.** What is not measured is "—", also when it was
measured once: a device whose ping was switched off goes on saying "Loss 0 %"
(seen). A value older than 2.5 times its `every_s` (part 6) is grey and has
its age beside it; today the load of a switch that died half an hour ago
stands there as if it were now, and only its tooltip knows better.

**No loss where nobody lets echoes through.** Three echoes lost, and the
device answers on its port: echoes are dropped on the way, packets are not.
Today 100 % is written at every such poll (read: `poll.rs` notes the loss
before it asks on the port), so a firewall, and every Windows computer that
drops echoes, has the alert *Packet loss above 20 %* for as long as it is
watched. No loss is written then, and *Monitoring* on its page says "answers
on port 443; echoes are dropped".

### Alerts (contract)

```rust
struct Alert { /* … */
    behind: Option<Behind>,       // the alert that stands for it, while that lasts: Cause as above
    waits_until: Option<i64>,     // Asking or Settling: when people are told unless something changes
    added: Vec<Added>,            // what became known later, 20 at most: {at: i64, text: String}
}
```

Answers add `carries: u32`, how many open alerts name this one in `behind`
(counted by the store, with an index on `json_extract(body,
'$.behind.alert_id')` over open alerts).

* `alerts.list` gains `behind: "with"|"without"|"only"` and `cause: <alert
  id>`. Left out, `behind` is `with` when `device_id` or `cause` is given and
  `without` otherwise: a list of the network counts an outage once, and the
  page of a device is never silent about that device.
* `alerts.summary`: `open`, `by_severity` and `newest` count alerts that stand
  for themselves; `behind: n` says how many do not. So the overview, the badge,
  the wall and the desktop's tray count one.
* `monitor.status` gains `outages: n` and `cut_off: n`; `devices_down` counts
  silent devices that are not behind another.
* `monitor.device` gains `behind` and `parents`.

Event: `monitor.outages.changed {alert_id, device_id, total}` when one begins,
grows or ends, at most once a second.

Settings, section `monitoring`: `one_notice_per_outage: true`,
`root_device_id: null`, `parents_from_map: "fill"|"off"` (`fill`),
`outage_wait_s: 60` (0–600), `outage_settle_s: 180` (0–3600). With
`one_notice_per_outage` off every silent device is announced for itself, as
today; the records and the tree stay.

### Switches nobody can ask, and places

Nothing above needs a record of the switch in between: "behind SW-CORE
Gi1/0/5" is enough to group its devices, and `via` gives it the name people
use. Where a feature keeps such switches as devices of the inventory (without
an address, `transport: none`), they are parents like any other, not asked and
looked through, and the group is on the device itself. A feature that knows
places or cables writes what it knows with `monitor.parents.save {source:
"feature"}`; that ranks above the map and below a person, and `skipped` tells
it where a person knows better. Rules and maintenance windows by place belong
to the feature that owns places.

There is one question about what an outage would take along, *What if this
fails…*, in the menu of a device and of a port. This part answers it with the
devices that would be cut off; where places are built, the same entry adds
what has no address (`trace.dark` of `spec-physical.md`: a door, a camera's
feed, a clock) instead of a second one beside it.

### Screens

**Monitoring → Health** gets a switch, *List* | *What hangs on what*
(`?view=tree`). The tree (`parents/Tree.tsx`, on `design/Tree`, virtualised):

* first row "Nocturne runs here", and under it the root: "EDGE — from this
  computer's gateway" [Change…], or, when unknown, the sentence above with
  [Choose the device];
* a device's row: state, name, `LAB`, the port it hangs on (`Gi1/0/5`), how
  many hang on it ("31 below"), its open alerts. Devices that share a port sit
  under a row for the port: "Gi1/0/5 — 10 devices · the switch in the
  gatehouse" [Name it…], which writes `via` for all of them;
* a device with two parents appears under both; the second time dimmed, "also
  under DS2", and not opened again;
* a device behind an outage reads **Cut off**, in the idle tone with its own
  icon, never red: "Cut off: SW-CORE is down since 14:02";
* at the bottom two folded rows: "Not placed (14)", of which nothing is known,
  and "On nothing (2)", of which somebody said so.

Keys: the tree's own (arrows, Enter opens the device), `H` *Hangs on…* for the
selected rows, `F2` names the port's row. The row menu: Open · Hangs on… · What
if this fails… · It hangs on nothing · Go by the map again (`forget`; where a
person or a feature said something). *Hangs on…* is a dialog: a device, its
port (from its interface table, or typed), "What is between them, if anything"
and "Also hangs on…" for a second one. Dragging a row onto another opens it
filled in. *What if this fails…* marks the rows of `monitor.parents.below` and
says "31 devices would be cut off".

**From the map…** (toolbar of the tree) opens `SuggestDrawer`: each suggestion
with its reason ("one step nearer: LLDP between SW-A Gi1/0/48 and SW-CORE
Gi1/0/2"), its confidence in words, and a tick, set except where it would
change what a person typed. [Take 187]. With nothing to suggest: "The map and
this list agree."

**Alerts**: a cause's row carries a button "+31 behind it". It opens the rows
underneath, indented (→ and ← on the row do the same), read with `alerts.list
{cause}`: the first 50, "and 12 more" opens the drawer. A chip "Devices behind
an outage" puts all of them in the list. `AlertDrawer` of a cause has a panel
"Cannot be reached because of this", with names and times. That of a device
behind one begins: "Part of an outage: SW-CORE has been down since 14:02.
Nobody was told of this one separately." [Open the outage]. While
`waits_until` is in the future: "Nobody has been told yet. DS1 is being asked
first; people are told by 14:03:10 at the latest", or "SW-CORE is back and
this one may still be starting. People are told at 14:25 if it stays silent."

**A device's page** (`parents/HangsOn.tsx`, on the *Monitoring* tab of a
device's page, part 11.3): "Hangs on SW-CORE, port Gi1/0/5 (from the map)"
[Change…]; "31 devices hang on it" [Show]; "Hangs on nothing (you said so on 3
December)" [Change…]; with nothing known: "What this hangs on is not known, so
if something nearer fails, this device is announced for itself" [Choose…].

**Whose line it is.** Where the provider's edition is there, the drawer of an
alert, the page of a device and an outage have the row *Customers behind
this*: "14 customers" [Who, and their numbers]. The piece that draws it is
that edition's own (being built, `isp-line-now`; `isp.customers {device_id}`,
by name), and it is asked at that moment, as the person who looks. An alert, a
message and a timeline carry the number at most and never a name: they leave
the building, and an assistant reads them.

**Status strip**: "Devices answering 5 of 36", and under it "30 cut off by one
outage" where there is one.

### Tests

Engine (`crates/nocturne-monitor/src/tests/outages.rs`, with the fake
transports): `thirty_devices_behind_one_switch_are_one_notice`,
`the_children_are_recorded_and_say_what_they_are_behind`,
`a_child_that_falls_silent_first_waits_for_its_parent_to_be_asked`,
`a_parent_that_answers_makes_it_the_childs_own_failure`,
`two_parents_must_both_be_out`,
`a_device_that_answered_while_its_parent_was_down_is_announced_for_itself`,
`nine_of_eleven_that_fall_silent_together_are_one_alert`,
`when_the_root_is_silent_the_alert_says_it_may_be_this_computer`,
`a_device_that_cannot_be_asked_is_looked_through`,
`ten_devices_on_one_port_are_one_alert_about_the_port`,
`one_device_on_a_port_is_its_own_alert`,
`the_open_alert_of_the_port_is_used_instead_of_a_second_one`,
`an_alert_of_the_port_that_would_tell_fewer_people_is_not_used` (a channel for
critical alerts only, a port's rule of severity high),
`a_parent_without_a_port_never_makes_a_group`,
`a_group_alert_is_not_swept_away_by_the_parents_own_evaluation`,
`a_device_that_does_not_come_back_with_its_switch_is_announced_after_the_settling`,
`one_that_comes_back_in_time_is_never_mentioned`,
`somebody_is_told_even_when_no_rule_covers_the_parent`,
`a_device_no_rule_covers_is_resolved_when_it_answers`,
`the_wait_ends_when_a_parent_cannot_be_asked_in_time`,
`people_are_told_the_second_the_last_witness_is_decided` (decided after 3 s:
told after 3, not after 15 or 60),
`a_thousand_devices_behind_an_outage_do_not_hold_up_another_alert`,
`a_window_over_the_parent_keeps_the_children_quiet`,
`a_restart_in_the_middle_of_an_outage_announces_nothing_twice`,
`a_loop_is_refused_and_named`, `the_map_never_overwrites_what_a_person_typed`,
`hanging_on_nothing_is_not_the_same_as_not_known`,
`going_by_the_map_again_brings_the_maps_answer_at_once`,
`a_link_that_left_the_map_keeps_its_parent_and_says_how_old_it_is`,
`a_feature_is_told_where_a_person_knows_better`,
`a_shared_subnet_is_not_a_parent`,
`a_host_is_placed_at_the_port_its_mac_was_learnt_on`,
`the_summary_counts_an_outage_once`,
`the_list_of_a_device_shows_its_alert_whatever_it_is_behind`,
`two_thousand_devices_are_judged_in_under_a_second`. Interface: unit tests of
the tree's order and of a device with two parents; end to end
(`ui/tests/outages.spec.ts`): the demo campus with DS1, AS1 and AS2 powered
off in one go shows one alert, with two devices and the ports of their
neighbours behind it, and none after they are powered on.

One event, two ends: `a_loose_cable_is_one_alert_with_both_ends_in_it`,
`a_port_waits_until_the_device_at_its_other_end_was_asked`,
`a_finding_about_a_port_stands_behind_that_ports_own_alert`,
`a_channel_with_one_member_left_is_not_down`,
`a_vlan_interface_goes_with_the_port_that_went_down_beside_it`,
`two_alerts_along_an_inferred_link_stay_two`,
`an_alert_that_would_tell_fewer_people_does_not_lead`,
`a_restart_is_written_on_the_outage_it_ended`,
`a_restart_while_a_window_is_open_is_no_detection`,
`only_a_port_with_a_cable_flaps`.

Why: `a_refused_login_is_not_down`, `a_changed_host_key_is_not_down`,
`down_says_which_ways_failed_and_since_when`,
`three_devices_with_one_wrong_login_are_one_problem`,
`a_reason_that_changes_rewrites_the_alert`,
`a_device_in_a_window_is_down_and_says_so_beside_it`,
`the_overview_has_one_row_for_a_window`, `a_loss_nobody_measured_is_not_zero`,
`a_device_that_drops_echoes_and_answers_on_its_port_has_no_loss`,
`a_printer_that_refuses_a_connection_is_up`,
`the_load_of_a_dead_switch_has_an_age`,
`no_alert_holds_the_name_of_a_customer`.

Built in: *Down says why* `monitor-says`, *Planned work looks planned*
`planned-work`, both before everything else here; *Whose line it is*
`who-has-it` in the drawer of an alert, `devices` on the page of a device; the
rest `parents`, whose new fields are in `base` (`added` comes with
`who-has-it`); the restart and its window `follow-ups-1`, the check of what
flaps `follow-ups-2`.

---

## 3. Maps: pictures, things that are not devices, maps in maps, live values

**Today** (read, and seen): the map draws what devices report and does it
well — how each link is known, its load both ways, a path hop by hop. It
cannot hold a floor plan, a word written on it, a box for something that is
not a device unless a link leads to it, or a way from one map to another. A
view can be limited to one site or role; picking its devices by hand exists in
the engine (`filter.device_ids`) and nowhere on the screen. Nothing on a card
is live but its state, and hovering says only what is already printed. The
address of the page holds nothing.

### Pictures and other files: the store (delivery `files`, core)

There is no place for a file today, and maps are not the only ones who need
one. The core gains `nocturne-app/src/files.rs`; whoever keeps a picture uses
it by method name.

A row in the new table `files` (a step of `SCHEMA`), the bytes beside the
database under `<data_dir>/files/<first two hex digits>/<sha256>-<size>`,
written to a temporary name and renamed. Without a data folder (tests, a
read-only run) they are kept in memory, 64 MiB at most.

```rust
struct FileInfo { id, owner: String,        // the feature that keeps it: "topology"
    name: String, mime: String, bytes: u64, width: u32, height: u32,
    sha256: String, created_at: i64, sizes: Vec<{ size: "small"|"medium"|"full", width, height, bytes }> }
```

| Method | Params → Result |
|---|---|
| `files.begin` | `{owner, name, bytes}` → `{upload_id, piece_bytes: 1048576}` |
| `files.piece` | `{upload_id, index, data}` (base64, in order) → `{received}` |
| `files.finish` | `{upload_id}` → `FileInfo` |
| `files.abort` | `{upload_id}` → `{aborted}` |
| `files.get` | `{id, size?: "medium", offset?: 0}` → `{info, size, offset, data, next_offset?}`, at most `piece_bytes` at a time |

* **Pictures only**: PNG, JPEG and WebP, told from the bytes, never from the
  name. Anything else is refused at `finish`: "this is not a PNG, JPEG or WebP
  picture; a PDF or a drawing has to be saved as one of those first".
* **Nothing of the original is kept.** The picture is decoded, turned the way
  its camera held it, and written again — PNG stays PNG, the others become
  JPEG at quality 88 — in three sizes: longest side 320, 1,600, and as it was.
  So a place, a time or a name inside the file is gone, for certain and
  wherever the file came from. (`image` 0.25 with `png`, `jpeg`, `webp` only:
  pure Rust, MIT or Apache-2.0, already in `Cargo.lock` through the desktop
  shell. In `spawn_blocking`, with its limits set.)
* **Limits**: 32 MiB a file, 64 million pixels, 16,384 a side, four uploads at
  once, an upload forgotten after ten minutes without a piece; the whole store
  `files.max_total_mb` (4,096). Refusals name the limit and the number.
* **Whoever keeps a file says so.** `files::claims(builder, owner, fn)`
  registers a function that answers which files the feature still uses. Once a
  day a file its owner has not claimed for 48 hours is deleted. When an
  owner's function fails, none of its files is touched; and the files of an
  owner that registered none are never touched, because the feature may only
  be missing from this build or this edition.
* Uploads and deletions are audited with owner, name and size. The assistant
  never reads a file. A file is not evidence: `spec-capture.md` keeps pictures
  out of evidence, and that stays.

Interface: `ui/src/lib/files.ts` (`uploadPicture(file, owner, onProgress)`,
`useFileUrl(id, size)`: pieces to a `Blob` to an object URL, revoked when
unused — both content policies allow `blob:` images) and `design/FileDrop`,
the drop zone of the Devices import, taken out as it is (its file input covers
the zone while something is dragged, which the web view of Linux needs and
the one of Windows does not mind).

Tests: `a_file_comes_back_as_it_was_written_in_every_size`,
`the_place_in_a_photo_is_gone_from_every_size` (a JPEG with GPS written by the
test), `a_picture_held_sideways_stands_upright`,
`a_file_that_is_not_a_picture_is_refused_whatever_its_name`,
`a_picture_too_large_to_decode_is_refused_before_it_is_decoded`,
`an_unclaimed_file_goes_after_two_days_and_a_claimed_one_stays`,
`a_claim_that_fails_deletes_nothing`,
`the_files_of_a_feature_that_is_not_here_stay`,
`pieces_out_of_order_are_refused`,
`an_upload_left_alone_is_forgotten`, `files_work_without_a_data_folder`.

### The scene of a map (contract)

What a person puts on a map is kept apart from the view, in the collection
`topology.scenes`, its id the view's. `topology.view_save` builds a whole view
from its parameters, and an older screen that saves one must not empty it.

```rust
struct Scene {
    view: String,
    version: u64,                  // 0 = never saved; +1 at every save
    pictures: Vec<Picture>,        // at most 4, drawn first, in this order
    areas: Vec<Area>,              // at most 200
    notes: Vec<Note>,              // at most 200
    gates: Vec<Gate>,              // at most 100
    values: Vec<Value>,            // at most 200
    things: Vec<String>,           // things shown here though no link leads to them; at most 500
    hidden: Vec<String>,           // node ids left out of this map; at most 2,000
    under_names: Vec<UnderName>,   // what stands under a device's name; at most 2
    updated_at: i64,
}
struct Picture { id, file_id, name, x, y, width, height,
    opacity: f64,                  // 0.1 to 1
    locked: bool,                  // cannot be grabbed by accident; true once placed
    at_night: AtNight }            // as_it_is | dimmed | inverted, in the dark theme
struct Area  { id, shape: "rect"|"ellipse", x, y, width, height, title, tone: Tone, filled: bool }
struct Note  { id, x, y, width, text, size: "small"|"normal"|"large", tone: Tone }      // text at most 500
struct Gate  { id, view: String, x, y, label: Option<String> }                          // None: the map's name
struct Value { id, x, y, beside: Option<String>,        // a node or link it moves with; x, y are then offsets
    label: String, source: ValueSource }
enum ValueSource {
    Metric { device_id, metric, instance: String },     // the newest sample
    Check  { check_id },
}
enum UnderName { Address, Model, Site, Role, Metric { metric: String, instance: Option<String> } }
enum Tone { Neutral, Blue, Green, Amber, Red, Violet }
```

Places are in the map's own units and shared by both layers, like the devices'.

| Method | Params → Result |
|---|---|
| `topology.scene.get` | `{view}` → `Scene` (`version: 0` when there is none), with `dangling: [{kind, id, why}]`: a gate to a deleted map, a value of a deleted device |
| `topology.scene.save` | `{scene}` → `Scene`; `conflict` with the stored scene in `details.scene` when `version` is not the stored one |
| `topology.gates` | `{view}` → `{gates: [GateState], links: [GateLink], generated_at}` |
| `topology.things.list` | `{}` → `[Thing]` with `maps: [view]` and `links: n` |
| `topology.things.save` | `{id?, name, kind, note?, address?}` → `Thing` |
| `topology.things.delete` | `{id}` → `{deleted}`; `conflict` while a drawn link ends at it, naming the links |

`topology.scene.save` refuses (`invalid`, `details.field` as
`notes[3].text`): a list over its cap, a text over its length, a picture that
is not in the store or belongs to another feature, a gate to the map itself, a
size of zero or less, a place beyond ±1,000,000. Audit: one entry for each
save that adds, removes or replaces something, with the counts ("Site north: 2
notes added, 1 picture replaced"); a save that only moves or resizes writes
none. Event: `topology.changed {reason: "scene", view}`.

**Things.** `Thing { id, name, kind: NodeKind, note, address, created_at,
updated_at }` in the collection `topology.things`, drawn as the node
`t:<id>`. `NodeKind` gains `building`, `tower`, `printer`, `phone`, `camera`,
`ups` and `box` (something nobody manages). `ManualEnd` gains `thing:
Option<String>`; a hand-drawn link saved with a `name` finds the thing of that
name (ignoring case) or makes it. At the first start after this change every
name in a stored link becomes a thing, its places move from `m:<slug>` to
`t:<id>`, and the link points to it. That also ends a defect (read,
`manual.rs`, `node_id`): the slug kept ASCII letters only, so every name in
another script became `m:` and all of them were one node.

A thing is on a map when a link leads from it to something there, or when the
scene lists it. It has no state: nothing is asked of it. Its name is 1 to 64
characters and unique, ignoring case.

**A map in a map.** A gate stands for the devices of its map:

```rust
struct GateState { gate_id, view, name, devices: u32, up: u32, silent: u32, cut_off: u32, unknown: u32,
    worst: Option<Severity>, alerts: u32 }     // of the map's devices; gates inside it are followed, each device once
struct GateLink { a: String, b: String,        // a gate id or a node id
    links: u32, up: u32, down: u32, unknown: u32 }
```

Two gates are joined by one line when at least one physical link joins a
device of one with a device of the other, and a gate to a device drawn on the
same map in the same way. State comes from the monitor by name and is
`unknown` without it: up, silent and cut off from `status` in
`monitor.parents.list {device_ids}` for exactly the devices of the maps (500 a
call), the alerts from `alerts.list`, and `monitor.outages` only for the name
of a cause: its `devices` stop at 200, so counting them would draw the rest of
a large outage as up. The screen asks again on `topology.changed`,
`devices.state` and `alerts.changed`, at most every five seconds.

### The screen

**The address**: `/topology?view=&layer=&node=&link=&find=&from=&to=&edit=1`.
Everything the panels show can be sent to a colleague, and Back closes a panel
before it leaves the map (part 11.7).

**Editing.** The pencil in the toolbar becomes *Edit this map* (`E`), and
hand-drawn links move into it. A strip of tools appears at the left: Select ·
Picture · Area · Note · Another map · Something that is not a device · Live
value · Link by hand. The strip ends in Undo, Redo and **Done**. Nothing else
of the page goes away: a double click still opens a device.

* *Selecting*: a click; Shift with a click adds; a drag that begins on nothing
  with Shift held draws a frame around many. Devices, things and scene items
  are selected alike and move together (`topology.layout.save` for nodes, the
  scene for the rest). Arrows move the selection by 8, with Shift by 1; Ctrl
  with `A` everything, `D` duplicates items, `Z` undoes, `Y` or Shift `Z`
  redoes; Delete removes items (a device or a thing is *hidden on this map*
  instead); Escape clears the selection, then leaves editing.
* *Snapping* to a grid of 8 and to the edges and centres of what is near, with
  thin guide lines; Alt switches it off while held. *Line up* (left, centre,
  right, top, middle, bottom) and *Spread evenly* in the selection's menu.
* *Saving* is by itself, 800 ms after the last change, with "Saved" in the
  strip. Undo keeps fifty steps of this visit. When somebody else saved in the
  meantime: "This map was changed on another screen" [Show theirs] [Keep mine]
  — nothing is thrown away without a choice.
* *Picture*: pick or drop one; it fills the current view at 60 %, behind
  everything, and is locked when Done is pressed. Its panel: opacity, at night,
  lock, replace, take away.
* *Another map*: choose one, or *Make a new one* from the selected devices:
  the new map gets them with their places, this one hides them and shows the
  gate where they were.
* *One map for each site…* (Views menu) makes a map per site, and *All sites*,
  a map of gates laid out by the same algorithm as devices. Maps that exist
  under those names are left alone and used.
* *Live value*: a device's reading or a check. Shown as label and value in the
  metric's own unit; `—` when the newest sample is older than 2.5 times
  `every_s`, which `metrics.latest` says for each series (part 6), with the
  age on hover. A check shows its state's word.
* *Choose the devices by hand…* (Views menu): the device picker over the
  view's filter, stored as `filter.device_ids`. *Rename…*, *Copy this map…*
  (places and scene with it) and *Start with this map* are in the same menu.

**Under a name.** The second line of a card is today the address or the model.
*Under each name* (Arrange menu) picks one or two of: address, model, site,
role, round-trip time, CPU, memory, temperature, uptime, and any reading of
part 6. Values are read with `metrics.latest` (part 6) for the devices on the
map. A value not read is "—"; a warning colour appears only where an alert is
open for it.

**Hovering** a device for 400 ms, or `I` on a focused one, shows a card beside
it: name, state and since when; what it hangs on; the last hour of round-trip
time, and of CPU where there is one, as sparklines with their newest value; the
three worst open alerts; "read 40 s ago". Over a link: both ports, their
state, both directions of the last hour with the rate now. It is read once
(`metrics.query_many`, 60 points a line) and kept for 30 s; it never covers
what it describes, closes on leaving or Escape, is not shown while dragging or
editing, and says "nothing was recorded" rather than drawing a flat line. The
same card is what a screen reader gets with `I`.

**What changed** (a fourth tab of the side panel): `topology.changes {since}`,
which exists and no screen uses. *Since* yesterday, a week, a month: devices
and links that appeared and disappeared, in words ("AS3 Gi0/24 — a new
neighbour, PRN-2, since 09:14"), with the snapshots it rests on and the
engine's notes. A click shows it on the map; what is gone is drawn as a ghost
line until the panel closes.

**Devices behind an outage** (part 2) are drawn hollow, "cut off", not red,
from their own `status` in `monitor.parents.list`; the cause is marked. A gate
shows its counts: "36 devices · 1 down, 30 cut off".

**Names.** When every device on a map begins with the same text up to a `/`,
`-`, `.`, `_` or a space (three characters or more), the cards leave it out and
the corner says "Every name begins with `Demo campus/`". Seen: the lab's
devices all read `Demo ca…us/DS1` today. The outline of a lab is named after
the lab, not its id (`Lab q7xdfcme53k74c65`, seen): `labs.list` by name, its
id only when that method is absent.

**Arranging.** Devices without a link are set in rows under the rest by every
algorithm, on both layers. (Read: the force layout throws them as far as 58,994
× 33,420 units, so fitting the window shows dots.)

**Export**: SVG, PNG and draw.io carry the scene, a picture embedded at its
medium size; Mermaid, DOT and JSON say in their first comment (JSON: `notes`)
that pictures, areas and notes are not in them. A drawing for the binder needs
more than what is on the screen (seen: a blank title, and names of ports only
on the links that were wide enough). `topology.export` takes `title` (filled
in: the map's name, the site, the date), `ports: true` for the names at both
ends of every link, turned along the line where they do not fit, and `list:
true` for a table of the links under the drawing: both ends, speed, VLANs,
how each is known. The same table alone is a CSV.

### Tests

Engine: `a_scene_is_kept_when_an_older_screen_saves_the_view`,
`a_second_save_from_the_same_version_is_a_conflict_with_the_stored_scene`,
`names_in_any_script_are_different_things`,
`stored_links_get_their_things_once_and_keep_their_places`,
`a_thing_with_a_link_is_not_deleted_from_under_it`,
`a_gate_counts_a_device_once_however_many_maps_hold_it`,
`a_gate_that_leads_back_to_its_own_map_ends`,
`a_gate_without_monitoring_says_unknown`,
`an_outage_of_three_hundred_devices_is_counted_whole_at_a_gate`,
`moving_a_note_writes_no_audit_entry_and_deleting_one_does`,
`two_gates_are_joined_when_a_cable_joins_their_devices`,
`a_picture_of_another_feature_is_refused`,
`a_map_claims_its_pictures`,
`devices_without_a_link_stay_near_the_drawing`,
`the_svg_carries_the_picture_and_the_notes`,
`an_export_has_its_title_and_the_ports_of_every_link`,
`the_list_of_links_says_how_each_is_known`.
Interface: `undo_brings_back_what_was_deleted`,
`moving_many_moves_each_by_the_same_amount`,
`a_shared_beginning_is_left_out_of_every_name_or_of_none`,
`an_old_value_is_a_dash_with_its_age`. End to end (`ui/tests/maps.spec.ts`): a
picture is put on a map, survives a reload and is in the exported SVG; a map
per site is made and a gate opens one and Back returns; an address with `node=`
selects it.

Built in: the store `files`, all the rest `maps`.

---

## 4. More kinds of check

**Today** (read): `icmp`, `tcp`, `dns`, `http`, `https`, `tls`, `ntp`, `snmp`.
`http` has `expect_text`, but it only ever sees the first 2 KiB of a page
(`PREVIEW_BYTES`), so a word further down is reported missing.

Four kinds join them, three of the old ones learn something, and a check can be
told to watch an answer for change. A fifth new kind, `dhcp` ("who hands out
addresses here"), is described in 11.14 and built with these.

```rust
enum CheckSpec { /* … the eight … */
    /// Something sent to a UDP port, and an answer.
    Udp { port: u16, send: Payload, expect: Option<Payload> },
    /// A mail server's own first words.
    Mail { protocol: MailProtocol, port: Option<u16>,
           starttls: Option<bool>,             // upgrade and look at the certificate too; off
           verify_tls: Option<bool>, warn_days: Option<i64> },
    /// The question any client asks a database before it signs in.
    Database { engine: Engine, port: Option<u16> },
    /// A file server's greeting.
    Share { protocol: ShareProtocol, port: Option<u16> },
}
enum Payload { Text(String), Hex(String) }     // at most 1,024 bytes decoded
enum MailProtocol { Smtp, Smtps, Imap, Imaps, Pop3, Pop3s }        // 25 465 143 993 110 995
enum Engine { Mysql, Postgresql, Sqlserver, Redis, Mongodb }       // 3306 5432 1433 6379 27017
enum ShareProtocol { Smb, Nfs }                                    // 445 2049
```

| Kind | Up | Warning | Down |
|---|---|---|---|
| `udp` | an answer, holding `expect` when that is given | an answer without it: "answered, but not with what was expected" | no answer in time; or the host said the port is closed (ICMP port unreachable) — the words tell the two apart |
| `mail` | `220`, `* OK` or `+OK`; for SMTP then `EHLO` and `QUIT` | a certificate inside its margin (the secure protocols and `starttls`); `starttls` asked for and not offered | any other first line, quoted; no greeting in time |
| `database` | the engine answered as itself, whether or not it would let this machine in | it says that it is starting (`57P03`, `-LOADING`) | nothing, something else, "too many connections" (MySQL 1040) |
| `share` | SMB: a negotiate answer, with the dialect; NFS: an answer to the empty call | SMB: it speaks SMB 1 only | nothing, or a refusal |

**No kind ever signs in, and none tries a name or a password.**

* *PostgreSQL* is asked what `pg_isready` asks: a start-up message naming the
  user `nocturne` and no more; the connection is closed at the request for a
  password. `28xxx` and `3D000` are answers from a working server.
* *MySQL and MariaDB* count a visitor who hangs up after the greeting as a
  handshake error, and after `max_connect_errors` of them (100) refuse that
  machine altogether, until an administrator flushes the list (MySQL's
  reference, `host_cache`). So the handshake is finished: an answer without a
  user, which the server turns away (1045) — an authentication error, which is
  not on that count. Error 1129, "host is blocked", is `cannot_run` with the
  remedy: "this server refuses this machine after too many broken connections;
  `mysqladmin flush-hosts` on it clears that".
* *SQL Server*: a `PRELOGIN` and its answer. *Redis*: `PING`; `+PONG`,
  `-NOAUTH` and `-DENIED` are all answers. *MongoDB*: `hello`.
* The version or dialect a server names, and the first 200 characters of a
  greeting, are facts of the run (`facts.server`, `facts.said`), shown through
  the one rule for text (part 10a).

These four kinds run every five minutes unless told otherwise (`checks.kinds`
gains `default_interval_s`, and a new check without an interval takes it):
some servers count visitors. The form says so, and that a mail or database
server may write a line about each visit.

**`tcp`** gains `expect: Option<String>`: the server's first words must hold it
(`SSH-2.0`). **`http` and `https`** gain `forbid_text`: the page must not hold
it ("Database connection failed"); `expect_text` and `forbid_text` are looked
for in the whole body, up to 1 MiB, while it is read
(`HttpOptions.find: Vec<String>` → `HttpReport.found: Vec<bool>`), and beyond
that the message says: "not in the first 1 MiB of the page". **Every check**
gains `warn_ms`: an answer slower than this is a warning, code `slow`:
"answered in 2.4 s, slower than the 1 s you set".

**A certificate is described in words.** A switch, a printer and a camera come
with a certificate signed by themselves, and the answer reads
`CaUsedAsEndEntity` (seen, `tls.rs`). The report says why it does not trust a
certificate in one of these sentences, the library's own word after it in
grey: "It is signed by itself, as devices come from the factory" · "It is
signed by *Example CA*, which this machine does not know" · "It ended on 3
March" · "It begins on 3 March; one of the two clocks is wrong" · "It is for
`printer.example`, not for 10.0.0.9". A check says it on its row and in its
notice.

### Watching an answer for change

`dns`, `tls`, `https` and `snmp` gain `watch: Option<bool>`. The first answer
is remembered as the accepted one; from then on a different answer is a
`warning` with the code `changed` and both values in the message, until a
person accepts the new one or the old one comes back.

| Kind | What is compared |
|---|---|
| `dns` | the set of records, sorted, without their times to live |
| `tls`, `https` | who issued the certificate, and for which names — not the certificate itself, which is renewed every few weeks |
| `snmp` | the value as text |

`CheckState` gains `accepted: Option<{ value, at }>` and `seen: Option<{ value,
at }>`. `checks.accept {id}` → `ServiceCheckView` makes what was last seen the
accepted answer (`conflict` when nothing was seen yet; audited:
`monitor.check.accept`). Editing what a check asks forgets both.

### Which warning a rule is about

**Today** (read, `rules.rs`) one built-in rule, "Certificate about to expire",
matches every warning of every check. With a slow page, a changed answer and
a server that speaks an old dialect among the warnings, its name would lie.
`CheckAlertState` therefore gains three words (`base` writes them and their
evaluation):

| `state` | Matches a run that ended in |
|---|---|
| `expiring` | a warning with the code `tls_expiring` |
| `changed` | a warning with the code `changed` |
| `other_warning` | a warning with any other code |
| `warning` | any warning, as today |

* "Certificate about to expire" becomes `expiring`; new are "A watched answer
  changed" (`changed`, `medium`) and "A service check warns" (`other_warning`,
  `low`).
* `ensure_builtins` writes only rules that are missing, so a stored one would
  keep its old condition for good. The crate therefore keeps, for each
  built-in it has changed, the condition it shipped before: a stored rule
  that still has exactly that condition gets the new one, once, at start,
  with one audit entry; its name, severity, channels and switch stay a
  person's. A rule somebody gave another condition is left alone. "A service
  check warns" starts with the scope, channels and switch the certificate
  rule has, so nobody who heard of such warnings stops hearing of them.

`checks.try {device_id, spec, host?, timeout_ms?}` runs once and answers
`{state: CheckState}`, keeping nothing: the form's **Try it** button.

Refusals (`invalid`, `details.field`):

| Field | Words |
|---|---|
| `send` | "say what to send: a UDP service that is sent nothing answers nothing" |
| `send`, `expect` | "`0x1g` is not hexadecimal" / "at most 1,024 bytes" |
| `starttls` | "`smtps` is encrypted from the first byte; use `smtp` with STARTTLS or leave it off" |
| `watch` | "a port has no answer to compare; watch a `dns`, `tls`, `https` or `snmp` check" |
| `warn_ms` | "the warning time must be shorter than the time a run may take (2,000 ms)" |
| `object` | of an `snmp` check, in `checks.save` as in `checks.try`: "this table holds the device's SNMP secrets" (`names::holds_secrets`, part 7). Without this the answer of a check would show a community that the walk hides |

**A lost datagram is no outage.** `udp` sends again at one and at two thirds
of the time allowed, on the same socket, and any answer counts. When more than
one was sent, the answer's time is not recorded: nobody knows which of them it
answers. The run says "answered at the second try".

The screen: four more cards in `CheckDrawer`, with ready-made payloads for
`udp` (SIP `OPTIONS`, a TFTP read request, a line of text); *Warn when slower
than* and *Tell me when the answer changes* under *What answers*; in
`CheckView` a changed answer shows both values one under the other with [This
is right now] (accept) and [Run now].

Where: `nocturne-netprobe` gains `udp.rs`, `mail.rs`, `database.rs`,
`share.rs` (each one exchange over a connected socket, a deadline, no secret,
errors as `ProbeError`), and `http.rs` the search;
`nocturne-monitor/src/checks/**` the kinds. Specification:
`docs/dev/spec-netprobe.md`, `docs/dev/features/monitor.md`.

### Tests

Against servers the tests start on loopback, speaking real bytes:
`a_silent_udp_port_and_a_closed_one_read_differently`,
`one_lost_datagram_is_no_outage`,
`an_unexpected_udp_answer_is_a_warning_not_an_outage`,
`a_word_past_the_first_two_kilobytes_is_found`,
`a_page_that_says_it_is_broken_is_down_though_it_answers_200`,
`a_greeting_of_554_is_down_with_the_servers_own_words`,
`starttls_is_followed_and_the_certificate_read`,
`mysql_is_never_left_in_the_middle_of_its_handshake`,
`a_blocked_host_is_cannot_run_with_the_remedy`,
`a_database_that_is_starting_is_a_warning`,
`redis_that_wants_a_password_is_up`,
`an_smb1_only_server_is_a_warning`,
`no_kind_sends_a_user_name_of_a_person_or_a_password`,
`a_changed_dns_answer_warns_until_it_is_accepted`,
`records_in_another_order_are_the_same_answer`,
`a_renewed_certificate_from_the_same_issuer_is_no_change`,
`a_slow_answer_warns`, `a_slow_page_is_not_called_an_expiring_certificate`,
`the_certificate_rule_is_exchanged_once_and_an_edited_one_stays`,
`a_check_of_a_table_that_holds_communities_is_refused`,
`trying_a_check_keeps_nothing`,
`a_certificate_signed_by_itself_is_said_in_words`.

Built in: `kinds`; the three words a rule can be about, with their
evaluation, `base`.

---

## 5. Notices: again until somebody has it, quiet hours, a rise, and taking back

**Today** (read): a webhook, Slack, Teams, Discord or e-mail channel is told
once that an alert fires and once that it resolved. If that one message is
missed, nothing follows. A channel has no quiet hours. When an open alert is
seen again with a higher severity the record changes and nobody hears of it;
its title stays the old one (`alerts.rs`, `fire`, the counted sighting). An
acknowledgement cannot be taken back. A channel that would send nothing
because it has no address is shown as a problem only after the first alert
was lost on it (`status.rs` looks at `last_error`).

Screen channels have their own repeats and quiet hours
(`spec-local-alerts.md`); nothing here changes them. Of what follows, a screen
hears the first notice, a rise and the end.

### Channels (contract)

```rust
struct Channel { /* … */
    again: Option<Again>,          // every kind but `screen`; None = once, as today
    quiet: Option<QuietHours>,     // the same struct a screen channel has
    after_min: Option<u32>,        // 5 to 1,440: told only of what nobody has by then; None = at once
}
struct Again { every_min: u32,     // 5 to 1,440
    min_severity: Severity,        // repeats are for this and worse
    at_most: u32 }                 // 1 to 100 repeats after the first message
```

The editor offers: *Say it again* — never, every 15 min, 30 min, 1 h, 4 h, or
typed — *for* critical alerts (the default) *at most* 20 times. For a **new**
channel it is ticked: every 30 minutes, critical alerts, 20 times. One message
nobody saw is how an outage is slept through, and one click takes it away.
That default is the form's: channels there are, and channels saved through
the method without `again`, are told once as today.

**Again.** While an alert is `firing`, has been announced, and is not
snoozed, muted by a window, or behind an outage, a channel with `again` is told
again every `every_min` minutes after its last successful message, up to
`at_most`. Acknowledging, snoozing or resolving stops it. The message says so:
"Still down after 1 h 15 min, and nobody has taken it (reminder 5)".

**The next one.** The colleague at home, the head of the department: somebody
who is to hear of it only when nobody else has taken it. A channel with
`after_min` is told of an alert that many minutes after people were first
told, if it is still `firing` then and nobody has it; what is snoozed, covered
by a window or behind an outage waits as reminders do. "Nobody has taken this
for 15 min: SW-CORE is down." The form asks *When*: at once, or only when
nobody has it after 15 min, 30 min, 1 h, or as typed. It hears of the end only
when it heard of the beginning, and a rise does not shorten its wait. An alert
is told by the channels of its rule, as always, so this is one more channel
there and no second list of who is on duty.

**Quiet hours** (`from`, `to`, `days`, `keep: none | critical`), on the clock
of the machine Nocturne runs on, which the editor names ("on this server's
clock: 14:32 now"). In them nothing is sent, except critical alerts with
`keep: critical`. What was held back is not lost:

* an alert that is still firing when the quiet hours end is sent then, once;
* a *resolved* for an alert this channel was told of before they began is sent
  at their end;
* alerts that came and went in between are one message at the end: "While this
  channel was quiet (22:00 to 07:00): 2 alerts are still open and follow; 4
  came and went", with the four in one line each, 20 at most, "and 11 more".

**A title is put together in one place.** Three things want a say in it: the
rule or the feature that raised the alert, the outage ("SW-CORE is down; 31
devices hang on it", part 2) and the flaps (below). The alert keeps what the
raiser said (`said`, written by `base`), and one function, `titles::of(alert)`
(`parents` writes it with the outage, `notices` adds the flaps), makes the
title of it at every sighting, whenever an outage grows and whenever a port
flaps again. So no sighting takes away what another part had added.

**A rise.** A counted sighting takes what it says with it, always. When its
severity is higher than the alert's, the channels are told `worse`: those that
heard the alert, and those whose `min_severity` it now reaches. It is sent once
for each rise, also for an acknowledged alert — whoever took it on should
know — but not while a window mutes it. A snooze ends with it: the person who
asked for four quiet hours asked for them about something milder. The state
does not change. A fall in severity is recorded and not sent. (So
`docs/dev/features/detect.md` no longer has to say that a rise reaches no
channel.)

*Screens ring for a rise as they ring for a first notice.* `alert.screens` is
worked out again (those it had, and those it now reaches), `notified_at` moves
to the rise (the first time stays in `monitor_notices`), and `alerts.changed`
carries `notification: "firing"` once more. That field keeps its two words.
A screen takes everything in it that is not `firing` for a *resolved* (read,
`LocalAlerts/decide.ts`), so a third word would play the falling chime for a
reminder: `again` and `digest` are `null` there. One line changes on the
screen: what it remembers of an alert (`Heard`, in `memory.ts` and
`schedule.ts`) also holds the `notified_at` it belongs to, or the rise would
count as played. An alert somebody has acknowledged does not ring again; its
channels are told.

**Up and down.** A link that flaps every few minutes sends two messages each
time (read: every resolve ends the alert, and the next sighting is a new one).
When the same key fires for the `flap_count`th time (4) within
`flap_window_min` (60), the alert says so — "Gi1/0/3 on AS2 keeps going down
(4 times in 37 min)" — and stays open until its condition has been clear for
`flap_quiet_min` (15): one message when it begins, one when it is over.
`Alert` gains `flaps: u32`, how often it came back while open, and
`clear_since`, since when its condition has been clear: a sighting empties it,
and the pass that comes every 15 s closes an alert whose time is up. That
pass, not an evaluation, because an alert raised by another feature through
`alerts.raise` is evaluated by nobody. `flap_count: 0` switches it off.

**Taking an acknowledgement back**: `alerts.unack {id, note?}` → `Alert`:
`firing` again, `acked_at` and `ack_note` cleared, repeats run on from now;
`conflict` when it is not acknowledged. `alerts.ack` gains `for_min:
Option<u32>` (15 to 10,080), kept as `acked_until`: "I have it, but ask me
again tomorrow" — it takes itself back when the time is up and the alert is
still open.

**Somebody has it already.** Built (`spec-local-alerts.md`, "Two people who
acknowledge one alert"): a screen sends with `alerts.ack` what it showed of the
alert (`seen: {at} | null`), and when somebody else's acknowledgement stands by
then the answer is a `conflict` with `details: {by, at, note}`. Every screen
says "Sara acknowledged this 3 seconds ago: “on my way”" and offers *Put mine
on top*, which sends that one as `seen`. Not a `take_over: true`: with `seen` a
third person who comes in between is named as well. A call that says nothing of
what it saw is a script's, and the latest word stands. `alerts.note {id, note}`
adds a note without changing who has it. The drawer lists all that was done to
an alert, notes and times, from the audit trail, which keeps them
(`audit.search {reference: {type: "alert", id}}`), and follows its record:
today it goes on saying *Firing* after somebody took it, also after one took it
oneself (seen).

*Who* is a name the browser already has: the one Operations remembers for
incidents and notes (`ops/author.ts`, moved to `lib/author.ts`, from where
`app/LocalAlerts` reads it too). It goes with `alerts.ack` as `author` already,
64 characters at most, and the alert keeps it as `acked_by`; `.note`, `.snooze`
and `.resolve` take it under the same name. It is asked for once where there is
none, and stands under the title: "Sara, 04:42: the cable is being changed".
Where people sign in (`spec-people.md`) their own name takes its place.

**Was this here before?** The question of every night, and nothing answers it
(seen). `alerts.list` gains `dedup_key`. The drawer has *Before*: "3 times in
the last 90 days, last today at 04:12 for 3 min: “breaker on floor 2”", and
each of them opens. What is over is kept for 90 days, so it never says "for
the first time". The note typed when one closes an alert gets a field of its
own, `closed_note`; today it takes the place of the `detail` (read). The list
of what is over gains the columns *Ended* and *Lasted*.

**Not for this one…** A switch in a warm cabinet reports 74 degrees, and there
that is normal. A rule can be switched off for everybody or told whom it
covers, and it cannot leave one out: a scope holds only what is in it
(`Scope`), a port cannot be named, and *Not now* ends after a day at the
longest. In the drawer and in the menu of a row: this device, or this port of
it; why; until when, or for good. It is written into the rule:

```rust
struct AlertRule { /* … */ exceptions: Vec<Exception> }        // 200 at most
struct Exception { device_id: String, instance: Option<String>,  // None: whatever this rule finds on the device
    why: String, until: Option<i64>, by: Option<String>, at: i64 }
```

`alerts.rules.except {rule_id, device_id, instance?, why, until?}` and
`alerts.rules.unexcept {rule_id, device_id, instance?}` → `AlertRule`,
audited. The evaluation passes over what an exception names; an open alert of
it ends with "left out since 04:42: warm cabinet, normal there". `why` is
asked for ("say why: the next one will wonder"). The table of rules says
"Every device, 2 exceptions", the form of the rule lists them with [Take it
back], and saving a rule without `exceptions` keeps them. An alert that no
rule raised leads to its own place: a finding to *Dismiss…*, a line of a log
to its rule.

**One hand on the telephone.** While a row of the list has the focus, `A`
takes it and then opens the line for a note, so that typing delays nothing;
`S` opens *Not now*; `N` goes to the next one nobody has. They are keys of
that table and work nowhere else, and `?` lists them. The list holds still
while the focus or the pointer is in it: "2 new" stands above it, and they come
in when one leaves. A press within half a second after a row has moved does
nothing, as on the strip that rings. (Seen: Enter pressed on one alert took
another, which had moved under it.)

### What was sent to whom

A new table, `monitor_notices (alert_id, channel_id, first_at, last_at, stage,
severity, repeats, held)`, one row for each alert and channel. It is how the
pass of the scheduler that pays what is owed (`announce_owed`, every 15 s)
finds the repeats that are due, what quiet hours hold back, and which channels
a *resolved* goes to — the ones that heard the alert, even if the rule names
others by now. Rows go with their alert. A restart repeats nothing early.

Two things can hold a message back, and they are asked in this order: the
quiet hours, then the locked vault, whose own list (`held.rs`) stays as it is.
What quiet hours held is given to it when they end and the vault is locked.
Neither keeps a reminder: the next one says the same. A rise is kept as a
first notice is, with the title it has when it goes out.

`Stage` gains `Worse`, `Again` and `Digest`. The generic webhook's body gains
`stage` with these words, `reminder: n`, `previous_severity`, and for a digest
`alerts: [...]` in place of `alert`; Slack, Teams, Discord and e-mail get the
sentences. A receiver that matches `stage: "firing"` keeps working: the first
message is still that.

**Teams.** The help text sends people to "a Teams connector", and Microsoft
switched those off in May 2026 (its page on creating webhooks in Teams, as of
14 December). A webhook now comes from the *Workflows* app, and the form says
how: "In Teams: Workflows → *Send webhook alerts to a channel* → copy the
address here". What is sent becomes an Adaptive Card in a message:

```json
{"type": "message", "attachments": [{"contentType": "application/vnd.microsoft.card.adaptive",
  "content": {"$schema": "http://adaptivecards.io/schemas/adaptive-card.json", "type": "AdaptiveCard", "version": "1.2",
    "body": [{"type": "TextBlock", "weight": "Bolder", "wrap": true, "text": "…"}, {"type": "FactSet", "facts": [{"title": "…", "value": "…"}]}],
    "actions": [{"type": "Action.OpenUrl", "title": "Open the alert", "url": "…"}]}}]}
```

That page says a workflow still shows the card sent today (`MessageCard`) but
not its buttons that post; the new one is documented for both, and its button
opens the alert (11.15). `docs/dev/features/monitor.md` says that a workflow
belongs to the person who made it and stops when they leave, unless somebody
is made its second owner. It counts as done when one real workflow has shown
an alert, a reminder and an end.

**Mail.** The form asks for a server, a port and STARTTLS and knows nothing
about any (seen). *Microsoft 365*, *Gmail* and *Another* fill in server and
port, and each has its sentence. For Gmail: "Use an app password; your own is
refused". For Microsoft 365: "Your administrator has to allow signing in with
a password for this mailbox". (Microsoft switches that off for everybody at
the end of December 2026 and lets an administrator switch it on again, for
now: its Exchange team, 27 January and 16 December 2026. Signing in over the
web, which stays, is not here.) Port 465, which many providers hand out, is
TLS from the first byte: `smtp.rs` speaks STARTTLS only (read), and one waits
a minute and a half for an error (seen). It learns that way too. Until it has,
such a channel is refused at its field when it is saved: "Port 465 needs
encryption from the first byte, which Nocturne does not speak yet. Try 587". A
message names times on the clock of the machine with its zone, UTC behind it,
and the device once: "[ALERT] Block B switch is down (critical)".

**Telegram and ntfy.** In many places the message people read is the one in a
messenger, and there is no kind of channel for one. Two more, each one POST
over HTTPS, and like the others with `again`, `quiet` and the same sentences:

| Kind | Stored | Sent |
|---|---|---|
| `telegram` | the bot's token in the vault, `chat_id` in the channel | `https://api.telegram.org/bot<token>/sendMessage` with `{chat_id, text}`: plain text of 4,096 characters at most, without `parse_mode`, so nothing in a title is read as markup; the link to the alert is its last line (11.15) |
| `ntfy` | the server's address and the topic in the vault, as one webhook's address is (whoever knows a topic reads it), and a token if there is one | the server's address itself, with `{topic, title, message, priority, tags, click}`; priority 5, 4, 3 and 2 for critical, high, medium and what is below; a *resolved* 2; the token as `Authorization: Bearer` |

The form of a bot says how: "1. Write `/newbot` to @BotFather in Telegram and
paste the token it answers. 2. Write anything to your new bot, or put it into
your group. 3. [Find the chat]": `notify.telegram.chats {id | token}` →
`{chats: [{id, title}]}`, from `getUpdates`. A refusal is told in the words of
its `description`; `retry_after` is waited for, once; a group that became a
larger one says its new number (`migrate_to_chat_id`), and the channel takes
it. The token is in the address, so an error never holds one. (The fields were
read in both makers' documents on 25 December.)

### Seeing it before it matters

* **`monitor.status.problems`** gains one entry of kind `channel` for each
  enabled channel that would send nothing, in the words its test gives
  (`notify::refusal`): "`Night phone` sends nothing: it has no address
  stored". It is there from the moment it is true, not from the first loss.
  (A locked vault is one problem and one alert of its own, and what was due
  while it was locked is kept and sent afterwards: `spec-way-back-in.md`,
  being built, `held.rs`.)
* **Nobody is told.** Once a device that is no lab's is monitored and no
  enabled channel sends anything anywhere, the problems gain (kind
  `nobody_told`): "Nobody is told of an alert unless Nocturne is open on a
  screen: there is no channel for messages" [Add a channel], or, where no
  screen rings either, "Nobody is told of any alert". *That is how we want
  it* in its menu sets `messages_not_wanted` (section `monitoring`) and ends
  it.
* **`notify.audience {rule_id?, severity, device_id?, at?}`** → `{channels:
  [{id, name, kind, hears: bool, why, repeats: Option<String>}]}`: who would
  be told, and why not. "`E-mail` — not now: quiet until 07:00, then in one
  message." "`Slack` — only from high upwards." "`Ops lead` — in 15 min, if
  nobody has it by then." "Nobody: AS3 belongs to a lab, and messages about
  labs are off" [Switch them on] (seen: the alert came, the mail did not, and
  nothing said why). Used by the rule editor ("Who hears it" under *Notify*)
  and by the alert drawer ("Who was told": from `monitor_notices`, with times
  and failures).
* A channel's row in Rules → Channels shows *Say it again* and *Quiet* in
  words, and a crescent while it is quiet.

Refusals: `every_min` "say it again every 5 minutes to a day"; `at_most` "1 to
100 times"; `after_min` "5 minutes to a day, or at once", and on a screen
channel "a screen is told at once"; `quiet` as for screens; `again` on a
screen channel "a screen's repeats are set with its sounds".

*Interface*: `ChannelDrawer` gains *When* and the two groups, and a new
channel is saved and tried in one step: [Save and send a test], with what the
receiver said.

**One button for an alert.** Today there are three that sound alike —
*Acknowledge*, *Snooze*, *Resolve*, the last one the most prominent (read,
`AlertDrawer.tsx`) — and none says what becomes of the messages. There is one,
**I have it**, in the same words in the drawer, in a row, for several rows, on
the strip of a ringing screen, in the header's list and on a phone, with a
menu under it. Each entry says what it does:

| Entry | Does | Says |
|---|---|---|
| **I have it** (the button) | `alerts.ack` | "No more messages. The list shows that somebody has it" |
| …for 4 hours · until tomorrow 08:00 · until… | `alerts.ack {for_min}` | "People are told again at 18:32 if it is still there" |
| **Not now**: 1 hour · 4 hours · until tomorrow 08:00 · until… | `alerts.snooze` | "Nobody has it. People are told again at 15:32" |
| *It is over* | `alerts.resolve` | "Closes it by hand. If it is still there, the next look opens it again" |
| *Give it back* (when somebody has it) | `alerts.unack` | "Nobody has it any more, and the reminders go on" |

A note can be typed in the same menu, and is asked for nowhere. The filter of
the list calls the states *Nobody has it*, *Somebody has it*, *Not now*,
*Over*; the names on the wire stay. Where people sign in (`spec-people.md`),
the list says who has it.

### Tests

`the_drawer_says_that_a_colleague_took_it`,
`a_name_is_asked_for_once_and_stands_with_the_note`,
`an_alert_says_how_often_it_was_here_and_never_that_it_is_new`,
`the_note_on_closing_does_not_replace_what_was_wrong`,
`one_device_is_left_out_of_a_rule_and_the_others_are_not`,
`an_exception_with_an_end_ends`,
`saving_a_rule_keeps_its_exceptions`,
`a_key_takes_the_row_that_has_the_focus_and_no_other`,
`a_row_that_has_just_moved_is_not_taken`,
`a_mail_leaves_over_port_465` (against a listener of the test's own),
`a_message_names_the_device_once`,
`a_reminder_goes_out_until_somebody_has_it`,
`acknowledging_stops_the_reminders_and_giving_it_back_starts_them`,
`a_snoozed_alert_reminds_nobody`, `reminders_end_at_their_number`,
`nothing_leaves_in_quiet_hours_but_what_was_asked_to`,
`what_is_still_open_when_the_quiet_hours_end_is_sent_once`,
`what_came_and_went_is_one_message`,
`quiet_hours_over_midnight_belong_to_the_day_they_began`,
`a_rise_is_told_once_with_the_new_title`,
`the_next_sighting_keeps_what_an_outage_and_a_flap_added_to_the_title`,
`a_rise_reaches_a_channel_the_first_severity_did_not`,
`a_rise_rings_on_a_screen_that_had_played_the_alert_already`,
`a_reminder_is_never_heard_as_a_resolved_on_a_screen`,
`a_rise_ends_a_snooze_but_not_a_window`, `a_fall_is_recorded_and_not_told`,
`an_acknowledgement_with_a_time_takes_itself_back`,
`a_link_that_flaps_is_one_alert_until_it_has_been_quiet`,
`a_flapping_alert_of_another_feature_ends_by_itself`,
`a_resolved_goes_to_who_heard_the_alert_though_the_rule_changed`,
`the_next_one_hears_only_of_what_nobody_has_by_then`,
`who_was_not_told_of_the_beginning_hears_of_no_end`,
`a_channel_without_an_address_is_a_problem_before_any_alert`,
`what_waits_for_the_morning_and_for_the_vault_is_sent_once`,
`a_reminder_is_not_sent_late`,
`an_installation_without_a_channel_says_so`,
`the_teams_card_is_the_documented_one` (field by field against the example of
Microsoft's page),
`taking_an_alert_from_a_colleague_is_said_first`,
`a_second_note_does_not_replace_the_first`,
`a_bot_that_was_put_into_a_group_finds_it`,
`an_address_with_a_token_is_in_no_error`,
`a_title_full_of_signs_arrives_as_it_is`,
`a_restart_does_not_repeat_early`,
`who_would_be_told_agrees_with_who_is_told` (the same function answers both).

Built in: `notices`; the new fields `base`; the settings `flap_*` and
`messages_not_wanted`, the titles of an alert (`titles.rs`) and saving
`what_to_do` with a rule `parents`, which has those files open one wave
before. *Somebody has it already*, *Was this here before?*, *Not for this
one…* and *One hand on the telephone* `who-has-it`, at once and before the
others; *Mail* `routines`, which has `smtp.rs`, and that port 465 is refused
until then `monitor-says`.

---

## 6. A chart of any SNMP object

**Today** (read): the monitor records a fixed set of series — reachability,
CPU, memory, temperature, interfaces, QoS classes, checks. The state of a UPS
battery, the power a switch gives its cameras, the free space of a server, the
number of connections through a firewall: the device answers, `nocturne-snmp`
can read and name it, and there is no way to say "record this".

### Readings (contract)

Collection `monitor_readings`:

```rust
struct Reading {
    id: String,
    name: String,                   // "Battery charge"; 1 to 64, unique ignoring case
    key: String,                    // the metric is `own.<key>`: a-z, 0-9, `_`, 1 to 32; made by the engine, fixed for good
    scope: Scope,                   // which devices, as an alert rule's
    object: String,                 // as typed: `upsEstimatedChargeRemaining.0` or a number
    oid: String,                    // what that is; worked out when saved
    shape: Shape,                   // single | rows
    label_oid: Option<String>,      // rows: the column that names each row
    only: Option<String>,           // rows: a glob on that name
    kind: ReadingKind,              // gauge | counter (recorded as a rate per second)
    of: Option<String>,             // recorded as a share of this object at the same index, in per cent
    unit: String,                   // "%", "W", "V", "°C", "dBm", "b/s", "B", "s", "/s" or typed, at most 8
    scale: f64,                     // the value times this; 1
    names: BTreeMap<i64, String>,   // for a state: 2 → "on battery"; at most 32
    every_s: u32,                   // 0 = with every SNMP poll, else no more often than this
    enabled: bool, created_at, updated_at,
}
```

* The **key** is the name in small letters, everything else an `_`, cut at 32.
  What gives no letter ("Аккумулятор", "电池") becomes `reading`, and what is
  taken gets a number: `battery_charge_2`. `monitor.readings.save` answers
  it. A key of a deleted reading whose history was kept counts as taken.
* Read in the device's own SNMP session after the interface tables, for asked
  devices with an SNMP source; in a poll at most 32 single objects and four
  tables of 256 rows. What a cap leaves out is said, never dropped.
* A **row's instance** is the text of `label_oid` at the same index; without
  one, and where the table is indexed by `ifIndex`, the interface's name
  (`ifindex.rs`); else the index. Two rows with the same label get the index
  after it (`Drive (3)`).
* A **counter** is a rate from the difference over the device's own uptime,
  through `rates::rate`: a restart, a counter that went backwards or a missed
  poll leaves a gap.
* A **value** may be an integer, a gauge, a counter, time ticks (as seconds)
  or text that is a number (`23.5`, `-61 dBm`: the number at its start). Other
  text is no sample; the reading's status says "it answered `normal`, which is
  not a number".
* With **`of`** both objects are read in one request and the value is their
  quotient in per cent: storage used of its size, power drawn of what the
  supply can give. No sample when the second is missing or 0.
* A device without the object is `no_such_object`: not a failure of the device
  and not a zero. It is asked again once an hour, not every minute.
* Lab devices have no agent: "a simulated device answers no SNMP".

| Method | Params → Result |
|---|---|
| `monitor.readings.list` | `{}` → `[Reading + {devices: n, answering: n, no_such_object: n, failing: n}]` |
| `monitor.readings.get` | `{id}` → the same with `per_device: [{device_id, device, state: ok\|no_such_object\|failed\|not_yet\|no_snmp, why?, at?, rows, newest: [{instance, value}]}]`, 500 at most |
| `monitor.readings.save` | `Reading` without `id`, `key`, `oid`, or with `id` → `Reading` |
| `monitor.readings.delete` | `{id, history?: "keep"\|"delete"}` → `{deleted, rules: [name]}`; `conflict` naming the rules that use it, unless `force: true` |
| `monitor.readings.try` | `{device_id, object, shape?, label_oid?, only?, kind?, of?, scale?}` → `{oid, name?, type, rows: [{instance, raw, value?}] (20), total, note?}`; a counter is read twice, five seconds apart |
| `metrics.latest` | `{metrics: [..8], device_ids?: [..1000], instance?, within_s?}` → `{rows: [{device_id, metric, instance, value, at, every_s}], truncated}`, 20,000 at most |

`metrics.latest` is the newest sample of each series, by the store's own index,
however old it is: `at` says when. `every_s` is how often the monitor means to
record that series (the device's interval, the command line's for what is read
there, the reading's, the check's), `null` where nobody records it any more:
so one rule for "too old", 2.5 times `every_s`, fits a ping and a temperature
that is read once an hour. `within_s` leaves older ones out. Health reads its
columns with it: today it uses `metrics.top`, which stops at 500 rows, so on a
larger network the columns of the other devices are blank (read,
`Health.tsx`).

Refusals: `object` "`upsCharge` is not an object Nocturne knows; type its
number, or pick one from the list"; `object` for a shape that does not fit
"this is a table: choose *every row*"; `scale` "a number other than 0";
`names` "only for whole numbers"; `name` taken; the 51st reading "at most 50
readings". A subtree that holds secrets (part 7) is refused: "this table holds
the device's SNMP secrets".

**Disks need no setting up.** "The file server is slow", and its page shows
memory and uptime and not the disk that is full (seen, and measured with a
real agent). A kind of collected data, `storage`: `Storage {name, size_bytes,
used_bytes, kind?: "disk"|"memory"|"swap"|"other"}`, read with `df -P -k` by
the device type `linux` and from `hrStorageTable` for every device that
answers SNMP. It is a table on the device's page, and `storage.used_pct` is
recorded for each row by its name, as a port is. A built-in rule, *A disk is
nearly full*: 90 % for ten minutes, high, over below 85. What is full by its
nature is left out of the recording and named so in the table: `squashfs`,
`iso9660`, `tmpfs`, `devtmpfs`, `overlay`, and over SNMP the types *memory
buffers*, *cached memory* and *virtual memory*. The load of a server is not
among this: a number that says nothing without its count of processors.

**A printer says what it wants.** Ready ones for toner and drum (level of
maximum, by the name of the supply) and for paper (level of maximum, by tray),
from the Printer-MIB, with a rule below 10 %. It answers −1, −2 or −3 for
"no limit", "unknown" and "some left": **a negative level is no sample**, for
these and for every reading with `of`; the status says "it answered *some
left*". The numbers come from RFC 3805 and are `unverified` until a printer
has answered them.

**Rules.** `threshold` takes `own.<key>` as it is. `Op` gains `Eq` and `Ne`
(`eq`, `ne`) for states: "Battery status is *on battery*"; with them
`clear_value` is refused and the alert clears when the comparison stops
holding. An alert of a rule on such a series records `metric` beside
`instance` — for every threshold rule, so that an alert of a rule with a glob
(`if.*_err_ps`) can be charted too, which it cannot today (read,
`AlertDrawer.tsx`: "there is no one series to draw"). What a rule with a glob
does wrong today is mended first (10m).

### Screens

**Monitoring → Charts** gains *Own readings…* (a drawer): the list with its
counts, and an editor:

1. *Start from* — a short list of ready ones, data in the crate
   (`readings.yaml`), names and units filled in: battery charge, battery
   status, time on battery, output load (UPS-MIB); PoE drawn by a switch, in
   watts and of what it has (`pethMainPseConsumptionPower`,
   `pethMainPsePower`); storage used (`hrStorageUsed` of `hrStorageSize`,
   named by `hrStorageDescr`); BGP and OSPF neighbour state; spanning-tree
   topology changes; connections of a host (`tcpCurrEstab`); toner and paper
   of a printer. Or *an object of my own*.
2. *The object*: a box that suggests names as one types (`tools.oid.search`,
   part 7) and accepts a number.
3. *Try it on* a device: what comes back, raw and as it would be recorded.
   Rows show in a small table; a click on a column makes it the label.
4. *Gauge or counter*, unit, scale, names of states, which devices (the form
   for a scope, 11.14: "covers 4 devices").

Under *Save*: "Recorded as `own.battery_charge` on 4 devices from their next
poll." In the chart explorer, the rule editor, the map's values and the wall
the reading appears under its own name and unit (`readings/names.ts`, a small
store fed by `monitor.readings.list`; a metric whose reading is gone keeps its
key as its name). A state's axis and values are words.

**Every chart gets its numbers and its peaks**: 11.14, built with this part.

**Charts are kept.** The explorer's devices, series, range and overlay go into
the address (`/monitoring/charts?s=<device>~<metric>~<instance>&…&range=`), so
a chart can be sent and reopened, and *Put on a board…* (part 8) makes one
stay.

**A range is not only "the last…".** **Today** (read) a chart shows the last 5
minutes to 30 days, dragging over it does nothing, and last Tuesday's outage
cannot be looked at. *From … to …* stands beside the ranges (two fields; it
opens with what is on the screen). Dragging across a chart zooms into that
stretch, a double click or Backspace goes back one step, and on the keyboard
`+`, `-` and the arrows do the same around the cursor. `range=` takes a word
(`24h`) or two moments (`<from>~<to>`, milliseconds), so a zoom can be sent.
All charts of one page show one range and zoom together. While a fixed range
is open nothing moves under the reader, and the page says "Not live" [Back to
now].

### Tests

`an_object_is_recorded_under_its_own_name`,
`a_table_is_recorded_row_by_row_under_its_labels`,
`an_interface_table_uses_the_interfaces_names`,
`a_counter_is_a_rate_and_a_restart_is_a_gap`,
`storage_is_a_share_of_its_size_and_nothing_without_it`,
`text_that_is_not_a_number_is_said_and_not_recorded`,
`a_device_without_the_object_is_not_failing_and_is_asked_less`,
`a_state_fires_when_it_is_that_state_and_clears_when_it_is_not`,
`the_key_outlives_a_new_name`, `two_names_never_share_a_series`,
`a_name_without_latin_letters_gets_a_key_of_its_own`,
`the_newest_sample_is_answered_whatever_its_age_and_says_when_the_next_is_due`,
`a_range_in_the_past_survives_a_reload` (end to end),
`a_reading_in_use_by_a_rule_is_not_deleted_by_accident`,
`a_table_that_holds_communities_is_refused`,
`an_alert_of_a_glob_names_its_series`,
`the_newest_values_of_two_thousand_devices_come_in_one_answer`. Against
net-snmp where it is installed: `a_real_agents_storage_table_is_recorded`. And
`a_full_disk_is_an_alert_nobody_had_to_set_up`,
`a_read_only_image_is_not_a_full_disk`,
`some_toner_left_is_no_number`.

Built in: `readings`; `metrics.latest`, and the series an alert names,
`parents`; `eq` and `ne` with their evaluation, and the kind `storage` in the
common model, `base`.

---

## 7. Looking into a device over SNMP

**Today** (read): `tools.oid` translates one name. Nothing walks a tree, so a
person who wonders what a UPS answers opens another program.

### The method (`nocturne-toolbox`, contract)

`probe.snmp {device? , host?, credential_id?, port?, object?: "", how: "get" |
"next" | "walk", max_rows?: 2000, timeout_ms?: 2000}` → `{job_id, run_id}`, a
job like the other probes, stopped with `jobs.cancel`.

* `device` uses the device's own SNMP credential and session
  (`nocturne_app::snmp::session`), so it takes its turn with the poller. `host`
  needs a `credential_id`. An address that is a name is resolved
  (`tokio::net::lookup_host`, kept five minutes). That is done in
  `session::target`, for polling as well: a device whose address is a name is
  never polled over SNMP today (read: "which is not an IP address SNMP can be
  sent to").
* `object`: a name, a number, or empty for everything under `1.3.6.1.2.1`.
  `max_rows` 1 to 20,000.
* While it runs: `probe.snmp.rows {job_id, run_id, rows: [SnmpRow], total}`, at
  most five times a second.
* The job's result: `{run_id, total, hidden, ended: "end" | "limit" |
  "stopped" | "silent" | "looping", took_ms}`. The rows of the last five runs
  are kept in memory: `probe.snmp.result {run_id, after?: 0, limit?: 500,
  redact?: true}` → `{rows, total, hidden}`, so leaving the screen loses
  nothing; a restart does. The history keeps the question and the summary.

```rust
struct SnmpRow { oid: String, name: Option<String>,   // "ifDescr.3"
    module: Option<String>, kind: String,              // "OCTET STRING", "Counter64" …
    value: String,                                     // printable; bytes as hex; enumerations as the number
    hidden: bool }
```

`tools.oid.search {text, limit?: 20}` → `[{name, module, oid, kind: "object" |
"notification"}]`: names that begin with the text, then names that contain it
(`names::search`, new in `nocturne-snmp`).

**Looking never writes**: this method sends no SNMP SET. The change engine may
send one, to switch the power of one port or the port itself off and on, and
nothing else, where a switch has no command for it: `Intent::Port` of
`spec-physical.md`, whose two objects stand in `spec-cameras.md` ("A port's
power, on any switch"). It is planned and approved like every change, and
`unverified` until it was seen on a device.

**Secrets.** An agent can hand out communities and key material, and not only
as values: in several tables the community is part of the *number* of a row,
spelled as `6.112.117.98.108.105.99`. `names::holds_secrets(oid)` knows them,
index included:

| Table | Number | What it gives away |
|---|---|---|
| `snmpCommunityTable` | 1.3.6.1.6.3.18.1.1 | communities |
| `usmUserTable` | 1.3.6.1.6.3.15.1.2.2 | users, and their keys' places |
| `vacmSecurityToGroupTable`, `vacmAccessTable` | 1.3.6.1.6.3.16 | on many devices the security name is the community, and it is in the index |
| `snmpTargetParamsTable` | 1.3.6.1.6.3.12.1.3 | the name a trap is sent with |

Any value equal to the community or passphrase the session uses, and any
number that holds it in its index form, is a secret wherever it stands. Those
rows arrive as `hidden`, "holds an SNMP secret", and so do they in the events
and in the job's result: an event goes to every open screen. Only
`probe.snmp.result {redact: false}` shows them, to the one who asked; that is
audited (`probe.view_unredacted`) and never the assistant's.
Under a walk that entered a maker's own tree (1.3.6.1.4.1) the screen says:
"This maker's own objects may hold secrets nobody has listed. Look before you
share it."

### The screen

Tools → Probes → *SNMP*: a device or an address with a credential; the object,
with suggestions; Get · Next · Walk; how many rows. The answer fills in as it
arrives, under a line "1,204 objects, still walking" [Stop]. Two shapes:

* *As a list*: name, number (hidden until asked for), type, value; a filter box
  over all of it;
* *As a table*, offered when the walked object is a table whose columns are
  known: columns by name, a row for each index — how a person reads `ifTable`.

A row's menu: Copy the value · Copy the number · Walk from here · What is this
(`tools.oid`) · **Chart this…** (part 6, filled in with device, object, type
and, in a table, the row's label). Copy all as text or CSV. The page of a
device has *Look into it over SNMP…* in its menu. When nothing answers: which
of the usual reasons can be told apart — no route, a closed port, silence,
which with SNMP also means a wrong community: "SNMP does not say when a
community is wrong; it does not answer."

### Tests

`a_walk_ends_where_the_table_ends`, `a_walk_stops_at_its_limit_and_says_so`,
`a_stopped_walk_keeps_what_it_had`, `an_agent_that_goes_in_circles_is_left`,
`a_community_is_hidden_in_a_walk_and_shown_only_on_request`,
`a_value_equal_to_the_sessions_own_community_is_hidden_anywhere`,
`a_community_in_an_index_is_hidden`,
`an_event_never_carries_a_secret_though_the_result_was_shown`,
`names_are_found_by_any_part_of_them`,
`the_rows_are_there_after_leaving_the_page`,
`a_device_named_by_a_name_is_reached`, `no_set_is_ever_sent` (the fake agent
records every PDU).

Built in: `snmp-tool`. *Chart this…* is offered when `monitor.readings.save`
is there.

---

## 8. The wall

**Today** (read): nothing. The overview is a page for the morning; a screen on
the wall of a control room needs large type, no menus, no hands and no
surprises after three weeks.

### Boards (contract, `nocturne-ops`)

Collection `ops_boards`:

```rust
struct Board { id, name, version: u64, pages: Vec<BoardPage>,       // 1 to 12
    turn_s: u32,                       // 0 = the page stays; else 10 to 3,600 a page
    jump: Option<Jump>,                // go to a page when something new is this bad
    night: Option<Night>,              // { from: "19:00", to: "06:30", dim: 0.2..=1.0 }
    theme: "night" | "day" | "as_the_screen",
    updated_at }
struct Jump { min_severity: Severity, page: u8, for_s: u32 }
struct BoardPage { title: String, columns: u8, rows: u8,             // 2..=24, 2..=16
    tiles: Vec<Tile> }                 // at most 24, never overlapping
struct Tile { id, x, y, w, h, kind: String, title: Option<String>, options: Value }   // options at most 8 KiB
```

`boards.list` → `[{id, name, pages, updated_at}]`; `boards.get {id}`;
`boards.save {board}` (`conflict` with the stored board when `version` is
older); `boards.delete {id}`. Audited. Event `boards.changed {id}`. The engine
checks sizes and places. What a tile *is* belongs to the interface, which holds
the registry `ui/src/pages/wall/tiles/index.ts`:

```ts
registerTile({ kind, label, icon, requires: ['alerts.list'], Component, Form, defaults, minSize })
```

so that cameras, radio links or a floor plan add a tile without touching this
feature: the wall reads every `ui/src/pages/**/tiles.ts` when it opens
(`import.meta.glob`, lazily: no tile is in the first load of the application).
A tile whose kind this build does not know says so in its place.

*Wall* and *board* are the words of this part everywhere in the application: a
board is made under Operations, and the wall shows it. A page that shows many
live pictures at once is the cameras' *Live view*, and a tile here.

| Kind | Shows |
|---|---|
| `map` | a map (part 3) with its scene, live, without controls; *follow trouble*: moves to the devices of a new alert and back |
| `alerts` | open alerts in large type, worst first, outages folded; how many, from which severity, which sites |
| `outages` | "Nothing is out" in green words, or each outage with its cause, since when, and how many devices |
| `numbers` | up to eight figures: devices silent, cut off, open alerts, services down, changes waiting, devices never backed up, incidents open |
| `devices` | one square for each device of a scope, coloured and shaped by state, name on hover: four hundred devices at a glance |
| `services` | checks that are not up, or all |
| `chart` | up to eight series over 15 min to 7 days |
| `top` | the busiest interfaces |
| `incidents`, `changes` | what is being worked on; what is planned for tonight |
| `upcoming` | the next seven days: changes, quiet windows, schedules, certificates (11.17) |
| `log` | the last lines of a log query |
| `text`, `clock` | a note in Markdown; the time here or in another zone |

A tile's figure that could not be read is "—" with why, as everywhere.

### The screen

`/wall/:id?page=2` is a route of its own beside the shell (`WallShell`): no
rail, no header, no status bar. It mounts the same connection, theme and local
alerts as the shell (`app/LocalAlerts`), so a wall sounds and speaks like any
screen.

* *Turning*: pages change by themselves; dots at the bottom show which. Moving
  the pointer shows a thin bar for five seconds: name, ← →, Pause, Full screen,
  Edit, Leave.
* *Keys*: ← → pages, Space pauses, `F` full screen, `M` mutes this screen, `E`
  edits, `0` fits the maps, Escape shows the bar.
* *A new alert as bad as `jump` says* brings its page for `for_s`, then turning
  goes on; a second one does not flip back and forth: the time starts again.
* *Night*: dimmed between the hours given, on the clock of the machine the wall
  runs on. *The screen itself* is kept from burning in by moving everything two
  pixels every five minutes.
* *Not live*: when the connection has been gone for five seconds, a band
  across the top: "Not live. This is what it showed at 14:02:10", and every
  tile loses its colour. A wall that looks fine while its engine is dead is
  the worst thing it could be.
* *Awake*: `navigator.wakeLock` while in full screen, where the browser allows
  it (HTTPS or this machine); else the bar says that the computer's own setting
  has to keep the screen on.
* *A new version*: when `app.info` names another version than the page was
  built as, it reloads by itself at the next minute in which nothing rings.
* *Type*: sized by the tile (`cqmin`), never under 18 px on a 1080-line screen.

**Operations → Boards** lists them: Open · Open on another screen · Edit… ·
Copy · Delete…. Empty: "A board is a page for a screen on the wall." [Outages]
[The whole network] [Services] [An empty one] — the first three are made of
what is there and open at once. *Edit* shows the grid: drag and pull tiles; by
keyboard the arrows move the chosen tile, with Shift they size it, Delete
removes it; overlapping is shown and not saved. *Put on a board…* is in the
menu of every chart, map, saved filter of alerts and services list, and makes
a board when there is none.

**The desktop** (`apps/desktop/src-tauri/src/wall.rs`): *Open on another
screen* opens a second window with `#/wall/<id>?sound=off` in full screen on a
monitor the person picks (`available_monitors`), one wall at a time,
remembered by the monitor's name; Escape twice closes it. The main window
makes the sound. A wall that was open when the program ended, by an update of
Windows in the night for one, is opened again when it starts, on the same
monitor; when that monitor is not there it stays closed, and the page of its
board says so. The page of a window can die while the window stays: it reports
every 15 s, and after a minute without a word the shell loads it again and
notes it (*What Nocturne itself says*, 11.14). The window gets the same
command and event channel as the main one and no further permission:
`capabilities/default.json` names both windows, and the test that pins it is
changed on purpose.

*Signing in*: a wall in a browser signs in like any browser. A key that opens
one board and can only read is asked of the specification for people; until it
exists, the board's page says: "Whoever can touch this screen can use all of
Nocturne: the wall is signed in with the full key."

### Tests

Engine: `a_board_with_overlapping_tiles_is_refused`,
`a_second_save_from_the_same_version_is_a_conflict`. Interface:
`a_tile_of_an_unknown_kind_says_so_and_the_rest_work`,
`pages_turn_and_a_new_alert_brings_its_page`,
`two_alerts_do_not_make_it_flicker`,
`a_wall_without_its_engine_says_when_it_stopped`,
`a_new_version_reloads_only_while_nothing_rings`; in the shell
`a_wall_that_was_open_comes_back_on_its_monitor`,
`a_page_that_says_nothing_is_loaded_again`. End to end
(`ui/tests/wall.spec.ts`): the *Outages* board of the demo campus shows a
powered-off switch within ten seconds, full screen at 1920 × 1080 and 3840 ×
2160, with a screenshot of each.

Built in: `wall`.

---

## 9. Saving, restarting, and applying at a time

**Today** (read): the change engine configures and "does not operate"
(`plan.rs`): `reload` and its kind are refused wherever they come from. That
rule is right, and it leaves three things without a way to do them properly.
Saving the running configuration on six switches that have unsaved lines (the
Config screen counts them, and offers nothing: seen) means six terminals.
Restarting a device means a terminal, a guess at what is unsaved, and watching
a ping. A change approved at four in the afternoon for the window at two in
the morning needs somebody awake at two.

### Two operations as planned changes (contract, `nocturne-changes`)

```rust
enum Intent { Lines { lines }, Intended { config, exact },
    /// Make the running configuration the saved one.
    Save,
    /// Restart the device.
    Restart { save_first: bool, expect_version: Option<String> } }
// on the wire: {"type": "save"}, {"type": "restart", "save_first": false}
```

(`expect_version` and a third operation, a new login, are in 11.14; a fourth,
sending a file, is in 11.23.)

They go through everything a change goes through: plan, risk, a person who
approves that plan, backup, apply, verification, the audit trail. A change
holds operations of one kind only; `changes.create` refuses a mixture with
`Lines` or `Intended` ("restart in a change of its own, after this one").

**How a platform does it is data.** A profile gains a block:

```yaml
operations:
  restart:
    commands: ['reload']
    answers:                       # looked at before the profile's own, for these commands only
      - {prompt: 'Save\? \[yes/no\]:\s*$', answer: 'no'}
      - {prompt: '\[confirm\]\s*$', answer: ''}
    comes_back_with: saved         # saved | running: whether unsaved lines are lost
    back_within_s: 900             # when it has not come back, it has failed
    unverified: true               # from the documentation; not yet seen on a real device
```

`Save` uses `config.save`, which every profile with a saved configuration has.
A platform without the block, or with an empty `config.save`, is refused at
planning: "Nocturne does not know how `Cisco IOS-XR` is restarted" /
"`MikroTik RouterOS` keeps every change at once; there is nothing to save".
Commands named here are the only `Dangerous` ones the engine ever sends, only
for this intent and only as the profile spells them; `Lines` holding `reload`
is refused as before.

| Profile | `restart` | |
|---|---|---|
| `cisco_ios` | `reload` | tried on the simulator; `unverified` until recorded from a device |
| `arista_eos`, `cisco_nxos`, `hp_procurve`, `juniper_junos`, `mikrotik_routeros` | from each maker's documentation, with its question and answer | `unverified` |
| `cisco_xr`, `generic`, `linux` | — | XR's command differs between releases; the other two have no one way |

### The plan

| | `Save` | `Restart` |
|---|---|---|
| Commands | `config.save` | the profile's (with `config.save` first when `save_first`) |
| Diff | saved → running: what becomes permanent | running → saved: what is lost; empty with `save_first`, and where nothing is lost |
| Risk | `low`; `medium` when the unsaved lines touch a protected resource, which are named | `high`; `critical` when devices hang on it, or the role is a core role |
| Reasons | "12 lines written since the last save" | "31 devices cannot be reached while it restarts" (`monitor.parents.below`), "12 unsaved lines are lost" |
| Protected hits | none | always one, `restart`, so its name is typed to approve it; `unsaved_lost` as well when lines are lost, `boot` when what it starts with changed (defect 3) |
| Guard | none | none: nothing can take a restart back, and the plan says so |
| Rollback | none; the saved configuration from before is kept as a version | none |

`Save` is refused while a dead-man switch armed by another change is waiting on
the device: saving would make permanent what the switch is there to undo. The
plan of a `Restart` there says that the restart is the same as the switch going
off. When running and saved are equal: "Nothing to save on AS1".

The assistant may draft both and apply neither, whatever its autonomy
(`autonomy::decide`): an operation is a person's.

### Applying

*Save*: connect → drift check → backup of both configurations → save →
**verify**: the saved configuration, read again, equals the running one.

*Restart*: connect → drift check → backup of both → save if asked → a
maintenance window for the device through `maintenance.save` by name, from now
to `back_within_s` + 5 min (its absence is said, not an error) → restart →
**wait** → verify → end the window.

* The restart command ends the session; that is success. A session that goes on
  answering, or a refusal, is failure: "it did not restart: `…`".
* **Wait**: a connection every ten seconds until `back_within_s`; the step says
  "gone for 1 min 40 s".
* **Verify**: `uptime` — younger than the time since the command, plus 60 s;
  from the profile's facts, else `sysUpTime` over SNMP, else *not run*, and
  then a refused connection in between counts and is what the check says.
  `configuration` — the running one equals what the plan predicted.
  `interfaces` and `neighbours` — those that were there are back, looked at
  every 15 s for up to five minutes. `version` — said when it changed: "it
  came back with 15.2(7)E8, it had 15.2(7)E" (a failure only where a version
  was expected: 11.14).
* A restart that came back without a port is `failed`: "It restarted, and
  Gi1/0/3 has not come back." Nothing is rolled back, and the result says so.
* Never back: `failed`, "not reachable 15 min after it was told to restart",
  and an alert through `alerts.raise` (`critical`, key `change:<id>:<device>`)
  by name.

Several devices: one at a time unless a person chooses otherwise, those that
others hang on last (`monitor.parents.list` by name; else the order given), and
the first failure stops the rest.

### At a time

`changes.apply {id, at?: i64, until?: i64}`. With `at` nothing starts now: the
change stays `approved` and carries `apply_at` and `apply_until` (default two
hours later).

* `at` is a minute from now to 31 days ahead; `until` 5 min to 24 h after it.
  Refused otherwise at its field: "a time between a minute from now and 31 days
  ahead", "5 minutes to a day after the start".
* What a person approved is still what is sent: the approval is bound to the
  plans, and each device's drift check runs at that time as always. A device
  whose configuration moved in between is not touched and says so.
* `changes.unschedule {id}` takes the time away. Withdrawing the approval,
  planning again, editing and cancelling do too.
* The clock is the machine's, looked at every ten seconds. If Nocturne was not
  running at `at` and is before `until`, it starts then. After `until` nothing
  is sent: the change goes back to approved without a time, marked `missed`:
  "Nocturne was not running between 02:00 and 04:00; nothing was sent."
* `until` also holds for a change under way: a device that has begun is
  finished, verified or undone; no further one is begun. The change ends
  `partially_applied`, and the devices that were left are named, with
  [A change for the rest].
* What would stop *Apply now* stops *at a time…* when it is chosen, in the
  same words (writes switched off, a protected device, a missing ticket, a
  plan that is out of date), and is asked once more when the time comes.
* Nobody is watching at two in the morning. The end of a change applied at a
  time is announced through `alerts.raise`, by name: `high` when anything
  failed, was missed, or could not start (the vault locked, say, which is
  looked at an hour before as well: "The change planned for 02:00 will not be
  able to log in: the vault is locked"); nothing when it went well, which the
  Changes list and the shift handover show.
* This is not a schedule: `schedules` goes on refusing `changes.apply`. It is
  one approval, for one plan, of which the time is a part.

Audit: `changes.apply_at`, `changes.unschedule`. Event: `changes.changed`.

### Until when (contract)

A port is opened for a guest, a technician, an exam, or mirrored for twenty
minutes, and has to be closed again. Nothing ends anything today: a tester
wrote "GUEST until 26 Dec" into the port's description.

* **Remind me at….** `changes.apply {remind_at?: i64}`, and `changes.remind
  {id, at: i64 | null}` on a change that was applied: a minute to 400 days
  ahead. Then an alert through `alerts.raise`, by name (`medium`, key
  `change:<id>:remind`): "Still there: *Guest on Fa0/5*, applied on 25 Dec by
  …" with [Put it back…], which is *Roll back…* as it is today, and [It
  stays]. It ends with either.
* **Take it back at….** `changes.apply {back_at?: i64}`. A plan already holds
  its way back, `rollback`, and its hash covers it; whoever sets `back_at` has
  approved those lines for that hour as well, and the dialog shows them:
  "Tomorrow at 18:00 this is sent". (`changes.create` takes one as well, as a
  proposal the dialog is filled in with: 11.14, *A template with an end*.) It
  lies five minutes at least after the change goes out (with `at`: after
  `until`) and 31 days at most, else it is refused at its field: "5 minutes to
  31 days after the change". Refused too where the way back could not be
  worked out: "Nocturne cannot say how this is undone. Let it remind you
  instead".
* At that time Nocturne makes the change that goes back, as *Roll back…* does,
  with two differences. Its lines are the plan's `rollback` and not the whole
  configuration from before, because by then others have worked on the switch.
  And it goes out without a second approval only if every section the first
  change wrote is still as it left it, and what is planned now is what was
  approved then; what stands elsewhere on the device does not matter. Backup,
  dead-man switch, verification and undo are those of every change.
* If a section is different, nothing is sent and the alert above comes, saying
  what differs. If Nocturne was not running, it starts up to two hours late;
  after that nothing is sent, and the alert says so. A missed end is reported
  and never made up for in silence.
* Until then the change reads "until tomorrow 18:00" in the list, on its page
  [Take it back now] [Another time…] [It stays], and *Coming up* (11.17) has
  it. The drawer of a port says it where the change named the port.
* A person sets it. The assistant applies nothing with an end, because the end
  is an approval too.

Audit: `changes.remind`, `changes.back_at`.

### Editing a draft

`changes.update` exists and no screen calls it: a mistake in a line means
writing the change again (read, `pages/changes`). A draft, planned or approved
change gets **Edit…**: the same three steps as *New change*, filled in. The
lines are read with `redact: false`, which the page says and the engine audits,
because a line cannot be edited through a placeholder. Saving discards plans
and approval, as the engine already does, and the page says it before: "The
approval by … is for the plans as they are. Saving takes it away." A change
that undoes another has no *Edit…*: its lines are worked out from what the
device holds, and a line put in by hand would no longer be the way back.

### The rest of a change

**Today** (read, `rpc.rs`): a change that stopped after 4 of 10 devices
"cannot be planned again; create a new change". That is right — the approval
was for ten — and it means writing the change once more.

* `changes.copy {id, device_ids?, title?}` → `Change`: a new draft with the
  same intent for these devices (left out: the same ones), made inside the
  engine, so no secret line is read out for it. `rest_of` on the copy and
  `continued_by` on the first name each other. Planned, approved and applied
  like any other; audited `changes.copy`. Refused for a change that undoes
  another.
* The page of a change that did not reach every device: **A change for the 6
  that did not get it**, with those devices, and under each why it was left.
  On every finished change: *Copy…*, which asks for devices.
* **Who feels it.** A plan that writes to a port names what hangs on it, asked
  by name and left out where nobody answers: the devices behind it
  (`monitor.parents.below`), cameras (`cameras.list {on}`), customers (the ISP
  edition's `isp.customers`). "Gi1/0/5: 8 cameras hang on it". It is a
  sentence for whoever approves, and no part of the hash.
* *Roll back* gets a tick before each device, all set. `changes.rollback`
  takes `device_ids` today, and the screen never sends them (read): so one
  switch that went wrong takes nine good ones back with it.

### What the engine gets wrong today

Found by reading and confirmed in the code. Each gets its failing test first.
Defects 1 to 5 and the seventh are being repaired now, as they are settled
here, together with the names of ports as a device writes them, `interface
range`, and lines a device keeps in its own words;
`docs/dev/features/changes.md` will say how. The sixth comes later, for the
reason it gives. Delivery `changes` starts from that work.

1. **A trunk that becomes an access port is `low` risk with nothing flagged.**
   `switchport mode access` and `switchport access vlan` are on the low list
   (`risk.rs`, `is_low_risk_line`), and `protect.rs` looks at `switchport`
   lines only on the management interface. One port off, "put this port in
   VLAN 20" takes an uplink away without a typed name or a dead-man switch,
   and with autonomy `low_risk` the assistant may do it alone. New hits:
   `trunk_to_access` when the port is a trunk today, or `uplink` when it has a
   network neighbour, for `switchport mode access`, `switchport access vlan`,
   `no switchport`, `no switchport mode` and `default interface`. A hit is
   never `low`.
2. **Any neighbour makes a port an uplink**, also a phone or an access point
   (`protect.rs`, the monitor's `uplink_names`, topology's `network_ports`). So
   "Uplink down" fires, high, for a telephone. `Neighbor::carries_others() ->
   Option<bool>` in `nocturne-drivers/src/model.rs` decides it once for all
   three, from what the neighbour announces. The two protocols use the same
   letters for different things, so `protocol` is looked at first:

   | Letter | CDP | LLDP |
   |---|---|---|
   | `R` | router | router |
   | `B` | source-route bridge | bridge |
   | `S` | switch | station |
   | `T` | transparent bridge | telephone |
   | `P` | phone | repeater |
   | `W` | — | access point |
   | `H`, `I`, `r`, `C`, `D`, `M`, `O` | host, IGMP, repeater, CVTA, remotely managed, two-port relay | `C` cable device, `O` other |

   Words ("Router Switch IGMP", "Host Phone Two-port Mac Relay") are read as
   words; the words of LLDP-MED (`NP`, `LI`, `PS`, `PD`, …) say nothing about
   this. Then, the first that fits: a **telephone** carries nobody, although
   it announces *bridge* for the PC plugged into it; an **access point**
   carries nobody unless it also routes; a **router, switch, bridge,
   repeater** or cable device carries others; nothing but **host, station,
   other**: nobody; anything else, or letters whose protocol is not known:
   `None`, which counts as yes. The callers know more than the letters: a
   neighbour that is a device of the inventory with a network role, or on
   which something hangs (part 2), carries others whatever it announces: a
   radio that bridges a whole site says no more than `B, W`.
3. **`power inline` can never be sent, and `do reload` can.** Configuration
   lines are judged with the policy for commands, whose dangerous list has
   `power` and `boot system` for the exec mode (`_cli_ios_like.yaml`). The
   same patterns begin at the start of the line, so behind `do` nothing is
   dangerous: `do reload` typed as a line is an unknown word, class *change*,
   and would be sent once approved. Both ends of this:
   * the dangerous list **stays in force** for configuration lines, and a
     profile says what is let through: `policy.config_lines`, patterns of
     lines that are configuration although a dangerous pattern matches them.
     `_cli_ios_like.yaml`: `^(no )?power inline\b`; `cisco_ios.yaml`:
     `^(no )?boot system\b`, which the wanted version needs (11.14). Not the
     other way round, a second list of what is dangerous among lines: RouterOS
     has no configuration mode and its lines *are* commands
     (`/system reset-configuration`), a device type somebody wrote has only
     the one list, and NX-OS and EOS take `delete`, `copy` and `install` in
     configuration mode as well;
   * `policy.prefix: do` (`_cli_ios_like.yaml`, `cisco_nxos.yaml`) names the
     word behind which a command follows. The policy judges what follows it,
     everywhere (so `do show run` in a terminal is a read), and the planner
     refuses a line that begins with it: "`do wr` is a command, not a line of
     configuration. Nocturne saves by itself once a change has been verified";
   * a line that `config_lines` lets through and that says what a device
     starts with is a protected hit, `boot`: typed name, never `low`.
4. **Shutting a port that has a neighbour undoes itself.** The interface check
   excuses the ports a change shuts; the neighbour check does not, so the
   neighbour that went with the port "is gone" and the change is rolled back.
   The neighbour check excuses the same ports, and both excuse a port whose
   PoE the change switches off.
5. **A port nobody touched undoes a harmless change.** Every port that was up
   and is down fails the interface check: somebody switching a PC off during a
   change of a description rolls it back. **Excused is only** a physical
   layer-2 access port without a network neighbour that neither the change nor
   a VLAN it touches names; it is said in the check's detail and does not fail
   it. Everything else fails as today, above all what has no plug: a VLAN
   interface that went down because the change took its VLAN away is a
   gateway that is gone. What cannot be told (no interface kind, no port mode
   read) is not excused.
6. **A change by lines on RouterOS cannot succeed.** Nothing predicts the
   result there, so the configuration check answers "could not be predicted"
   as a failure, and a comment on a port is rolled back, or cannot be. That
   check becomes *not run* when there is nothing to compare with, and in its
   place the engine compares before and after (`check: "difference"`). Not
   line by line: an export writes `set [ find default-name=ether3 ]
   comment="Hall" disabled=yes`, and the line that was sent was
   `/interface ethernet disable ether3`. Both sides are read into *item →
   property → value*: an item by its name or by the `default-name` it has,
   `disable` and `enable` as `disabled=yes` and `no`, values without their
   quotes, a property at its default as absent. Then the difference must hold
   every property that was sent, with its value, and no other item. The
   reader of a RouterOS line is the one `spec-radio.md` builds (its B2a and
   B3): this defect comes after it, the other five do not wait. A `set …
   comment=`, `disabled=yes|no`, `disable` and `enable` on one item of
   `/interface` get a computed way back, because the value before is in the
   configuration the plan was made from.

7. **A mirror takes away the port it is aimed at.** `monitor session 1
   destination interface …` on the trunk to another switch is medium, without
   a hit and without a dead-man switch (seen). A port that is the target of a
   mirror no longer carries ordinary traffic. It counts as taken down: the
   hits `uplink` or `management`, a guard, never `low`; ranges and lists too.
   Being repaired with the first five.

A check that was not made has its own look with the change view of the radio
links (`Check.not_run`, being built). What remains here is the headline, which
counts it: "5 checks passed, 1 could not be made".

### The page of a change, repaired first

Five testers made some forty changes in a day. The engine's answers were
right, and the page told them badly (all seen).

* **Choosing devices** in *New change*: the search box also looks at type and
  tags; *Choose the 13 shown* takes them at once; the chosen stand above as
  chips, each with its ×; what takes no configuration (a PC, a server, a
  device type without a configuration mode) stands at the end, cannot be
  ticked and says why. The bar of Devices gains *New change…*
  (`/changes/new?devices=`, 11.7). `app/pickers` (part 13) takes this over.
* **The answer of *Preview*** is scrolled into view and gets the focus. Today
  it appears below the edge, and nothing seems to happen.
* **Thirteen devices are one card.** Devices whose commands, risk, reasons,
  warnings and kinds of hits are equal stand on one card, "The same 3 commands
  on 13 devices", with all their names; what differs stands apart and first.
  Where a name would have to be typed for each, the count is typed once: "13
  devices". The engine takes that for a group, compares the plans itself and
  keeps how it was confirmed (being built, `eng-defects`); the approval is
  still bound to every plan's hash. A device on which a line touches
  Nocturne's own way in is never in a group: its name is typed.
* **The bar with the approval** is a third of the window at most; what has to
  be typed scrolls inside it, and its two buttons stay in view. Seen: seven
  names to type made it as high as the window, and no plan could be opened
  under it. The box *I have reviewed the plans* is there only for plans that
  were not opened yet, says how many, and the button waits for it.
* **What is announced is what happened.** A change planned well says "could
  not be planned" in red, because the page looks at the record from before the
  job ended (`useChangeJob.ts`). It reads the change once more after the job
  has ended and speaks from that answer; where the page itself shows the
  outcome it says nothing. A message names its change and leads there.
* **What was sent is all that was sent**: the lines of the plan that went out,
  up to the one that failed; then, under *Sent to undo it*, what the way back
  sent, which today stands only in the folded transcript; lines that never
  went out say "not sent". Today the page lays the plan beside what went out
  by position, so a line that was never sent reads "sent" when enough lines of
  the undo went out in its place (seen; `CommandList.tsx`). `TargetResult`
  gains `undo_from: Option<usize>`, the place in `sent` where the way back
  begins; in a record from before, which has none, the lines are paired by
  their text, in order.
* **The list**: Enter and a double click open a change, and its title looks
  like a link. The search looks in every state: "Nothing open matches. 5
  finished changes do" [Show them]. A change somebody took back on purpose
  reads "Taken back by you" and not "failed".

### Screens

* **A device's menu**: *Save its configuration…*, *Restart…*. Each opens a
  small dialog that says what the plan will show, takes a title (filled in)
  and a ticket where one is required, and lands on the change page. *Restart…*
  asks: "12 lines are not saved. [Save them first] [Let them go]".
* **Config → Backups, "Unsaved changes"**: tick boxes and **Save them…**: one
  change for all.
* **An insight about unsaved configuration** gets *Save it…*
  (`Suggestion.intent`, new and optional beside `config_lines`; `insights.fix`
  passes it on).
* **The change page** for an operation: *What is lost* or *What becomes
  permanent* over the diff; "31 devices hang on it" with the list; the stepper
  with the wait and a running clock.
* **Apply** becomes a split button: *now* · *at a time…* (date and time on this
  screen's clock, the server's beside it when they differ, "and not later
  than"; the next maintenance window of these devices is offered as a first
  choice). While it waits: "Tonight at 02:00, in 9 h 12 min" [Take the time
  away] [Apply now]; the list has a filter *Waiting for its time*.
* *Export as an Ansible playbook* on a finished or planned change
  (`ansible.export_playbook`, which exists).
* *New change* writes a title until a person does: its first line and its
  devices ("switchport access vlan 20 on AS1 and 3 more").
* **What the repaired engine says.** Its own document
  (`docs/dev/features/changes.md`) has the names once that work is merged, and
  what another builder has shown by then stays as it is. A line that was
  written out: "`int fa0/1` is sent as `interface FastEthernet0/1`". Short
  words, all refused together, each with its full form and one button that puts
  them in. Why a device could not be planned, on its card; today only the job
  knows, and the page says "1 device could not be planned". And in the result
  what the device wrote in its own words: "Applied and verified. The device
  writes two lines differently" [Show them].
* The history of a change is read by its reference (`audit.search {reference:
  {type: "change", id}, since: the day it was made}`). **Today** (read) the
  page asks for the newest 300 entries about changes and keeps its own, so the
  history of last month's change is empty.

### Tests

`saving_makes_the_running_configuration_the_saved_one`,
`nothing_is_saved_while_a_dead_mans_switch_waits`,
`a_restart_says_what_is_lost_before_anybody_approves_it`,
`a_restart_always_needs_the_name_typed`,
`a_restart_is_verified_by_a_younger_uptime`,
`a_device_that_did_not_restart_is_a_failure`,
`a_device_that_comes_back_without_a_port_is_a_failure_and_nothing_is_rolled_back`,
`a_restart_is_quiet_while_it_lasts`,
`a_platform_that_does_not_say_how_is_refused`,
`a_reload_typed_as_a_line_is_still_refused`,
`the_assistant_applies_no_operation_at_any_autonomy`,
`devices_that_others_hang_on_are_restarted_last`,
`a_change_waits_for_its_time_and_goes_out_then`,
`a_device_that_drifted_before_the_time_is_left_alone`,
`a_time_that_passed_while_nocturne_was_off_sends_nothing_late`,
`withdrawing_the_approval_takes_the_time_away`,
`a_failure_at_night_raises_an_alert`,
`no_device_is_begun_after_the_end_and_the_rest_are_named`,
`what_would_stop_a_change_now_stops_it_when_its_time_is_set`,
`a_schedule_still_cannot_apply_a_change`,
`editing_a_draft_discards_its_plan_and_approval`,
`a_way_back_cannot_be_edited`, `the_rest_of_a_change_is_one_button`,
`a_copy_carries_a_secret_line_without_showing_it`,
`one_of_ten_devices_is_taken_back`, `a_trunk_made_an_access_port_is_flagged`,
`a_phone_is_no_uplink`, `the_same_letter_means_what_its_protocol_says`
(recorded neighbours of both protocols),
`a_radio_that_bridges_a_site_is_an_uplink`, `power_inline_is_configuration`,
`the_wanted_version_may_be_set_on_ios_and_is_flagged`,
`do_reload_is_refused_as_a_line`,
`a_factory_reset_typed_as_a_line_is_still_refused` (RouterOS),
`copy_and_install_are_still_refused_as_lines` (NX-OS),
`shutting_a_port_with_a_neighbour_stays_shut`,
`a_pc_switched_off_does_not_undo_a_description`,
`a_gateway_that_went_down_with_its_vlan_still_undoes_the_change`,
`a_comment_on_a_routeros_port_is_applied_verified_and_can_be_undone`,
`a_check_that_did_not_run_is_not_drawn_as_passed`,
`short_words_are_put_in_with_one_button`,
`a_device_that_could_not_be_planned_says_why_on_its_card`,
`somebody_is_reminded_of_what_was_opened_for_a_guest`,
`a_change_takes_itself_back_at_its_hour`,
`other_work_on_the_switch_does_not_keep_it_from_going_back`,
`a_port_changed_since_is_left_alone_and_said`,
`an_end_that_was_missed_is_told_and_not_made_up_for`,
`a_mirror_aimed_at_an_uplink_is_flagged`. In the page, in a browser:
`thirteen_equal_plans_are_one_card_and_one_count`,
`the_way_in_is_never_in_a_group`,
`seven_names_to_type_leave_the_plans_readable`,
`a_planned_change_is_not_announced_as_failed` (ten times in a row),
`what_the_way_back_sent_is_listed`,
`a_line_that_never_went_out_is_not_called_sent`,
`thirteen_shown_devices_are_chosen_with_one_click`,
`a_finished_change_is_found_from_the_open_ones`, `enter_opens_the_change`. End
to end: a lab switch with unsaved lines is saved, then restarted, and the page
follows it until it is back.

Built in: `changes-page` *The page of a change, repaired first*, with
`undo_from` in the engine; `changes` everything else; defects 1 to 5 and 7 are
being repaired before it (`eng-defects`), with their tests; *Save it…* on a
finding `follow-ups-2`. That the monitor and the map ask `carries_others` as
well is one line in `parents` and one in `maps`.

---

## 10. What reviews left open

Each point was looked up in the code again; all of them are still there. (c)
is in part 9. The letters are those of the reviews' list; (m) to (p) were
found while this was written, and (l) stands last.

### a. Text that turns the text around it

A title, a note or an interface description may hold a character that makes
what follows read from right to left (U+202E and its kind). The interface has
two rules for it: `visibleText` in Operations (the engine's own rule,
`nocturne-ops`, `text::visible`), and `Shown`/`runsOf` in the assistant. Titles
of incidents, notes and reports go through neither.

One rule, in `ui/src/lib/visible.ts`: `visibleText(text)` and `runsOf(text)`,
moved there from both places, with the engine's table of characters; and
`design/Shown`, which marks such a character where it stands. It is applied
where text is drawn, not page by page: string cells of `design/Table`, values
of `KeyValue`, titles of `Panel`, `Drawer`, `Dialog` and `Toast`,
`usePageHeader` (and so `document.title` and the breadcrumbs), `Badge`, menu
labels, the map's names and notes. Each of these also isolates its text
(`unicode-bidi: isolate`), so that an honest Arabic or Hebrew name reads as it
should beside English. The places that call `visibleText` themselves stop.

Tests: `a_title_with_an_override_reads_the_same_in_every_component` (a table
over the components), `an_arabic_name_is_left_as_it_is`, and an end-to-end test
that opens an incident, a note and a report with such a title and looks at the
list, the page, the breadcrumb and the tab.

Built in: `words`; the map's names and notes `maps`.

### b. The lab editor while its lab resets

`Editor.tsx` answers any failed read of `labs.get` with a full-page error, and
while a lab resets the engine refuses with `conflict`: "the lab … is being
reset". During a reset the screen shows the old picture with a stopped clock
and no word (seen). It becomes: the last picture stays, with a band "Resetting:
every device is restarting from its saved configuration" and the time since it
began; the tools are off; a read that fails while there is a picture is a line
above it, never instead of it. The same rule goes into `useRpc`'s callers with
a helper, `design/Kept` (`data`, `error`, `since`).

**What would be lost is asked before it is lost.** *Stop* names the devices
whose running configuration was never saved and asks; *Reset* and *Power off*
lose the same and do not (read). All three ask alike: "AS1 and AS2 have
configuration that was never saved. [Save it, then reset] [Reset and lose it]
[Leave it running]". Saving is `labs.node.save {lab_id, nodes?: [name]}` →
`{saved: [name]}` (new; left out: every node with something unsaved), which
types `write memory` on the simulated device as `labs.node.config_set` types
its lines today.

Tests: `a_lab_being_reset_keeps_its_picture`,
`a_first_read_that_fails_is_a_page`, `a_reset_names_what_it_would_lose`,
`powering_a_node_off_asks_for_that_node_only`.

Being built, with the lab's other pages (11.8). `design/Kept` comes with
`pieces`; until then the page keeps its picture itself.

### d. Types that say less than the wire

`ui/src/api/types/`: `topology.ts` — `Link.util_at`, `NeighborRow.util_at`,
`Neighbors.generated_at`; `insights.ts` — `Insight.suggestion` is `null` when
there is none, `CheckCoverage.scanned_at`, `Coverage.settings_problems`,
`ScanSummary.settings_problems`; `core.ts` — `AppInfo.local_access`
(`changes.ts` gets `Check.not_run` with the radio links). And so that it does
not happen again: a test in the suite calls the read methods the interface
uses against the demo lab and compares the keys of each answer with a list
generated from the type files (`ui/scripts/type-keys.mjs`, TypeScript's own
parser): `every_key_the_engine_sends_is_in_the_types`. The suite is not a
builder's to edit: the list's generator and the test are handed over for it.

Built in: `words`; what is missing in `core.ts` `base`, in `insights.ts`
`follow-ups-2`.

### e. Quality of service on the screen

The engine reads, records and judges QoS, and no screen shows it;
`spec-qos.md`, "The interface", says what should be there and stands as
written. Precisely:

* **The drawer of a port** (the one there is, 11.3) gains *Quality of
  service*:
  `monitor.qos {device_id, interface}`, a table with direction, policy, class
  (indented under its parent), configured rate, traffic now, drops a second,
  drops in per cent, queue; under it a chart of `qos.queue_drop_ps` — or
  `qos.drop_ps` where the platform does not tell congestion from policing, and
  the title says which — for the classes that dropped in the period, eight at
  most, by `instance`. The section is absent when nothing is attached to any
  port of the device, and otherwise says one of:

  | `coverage.state` | Words |
  |---|---|
  | `ok`, no rows here | "No policy is attached to this interface" |
  | `ok`, `bps` null | "—", "the interval could not be measured" |
  | `unsupported` | "This device type has no way to read QoS" |
  | `failed` | "QoS could not be read: …" with the error and since when |
  | `never` | "QoS has not been read yet" |

  With `unverified` a line above the table: "This read has not been checked
  against a real Cisco IOS device." With `series_capped`: "Series are kept for
  the first 256 of 1,300 classes; the table has them all."
* **Monitoring → Interfaces** gains the filter *Dropping*: `monitor.qos
  {problem_only: true}` over the network, by drops, each row opening the
  drawer.
* **Devices → Data** lists every kind of data there is, not nine: it takes its
  list from `collect.status` and the device type, and shows a kind it has no
  name for under its own id with a table made of its columns (`qos`, `radio`,
  `radio_peers`, and what comes later; today `KINDS` in `core.ts` is fixed at
  nine).

And, in the same files (seen): **"Interfaces needing a look: 108, down or
erroring"** on six simulated switches, all of it unused ports. A port that is
switched on and has no link is a problem only if it is known to be used: it was
up in the last 30 days (`if.oper`, `last_up_at` new in the interface table), or
has a description, a neighbour or an address. The others are counted apart:
"96 ports have nothing on them". `monitor.interfaces` answers
`in_use: true | false | null`; `problem_only`, the status strip and the
insight "up without link" follow it.

Where it comes from: `interfaces::replace` writes the whole table of a device
at every poll. It carries `last_up_at` over from the row it replaces, and the
first time takes it from the recorded `if.oper` of the last 30 days; `in_use`
is worked out there too, with the last collected neighbours and addresses, so
the poll itself changes nothing. The column is added as `monitor_qos` got its
own (`db.rs`, `drop_unkeyed_qos_table`): a table of the old shape is dropped
and the next poll fills it. `null` means that none of it could be looked up.

**Since when.** "Since when is that uplink bad?" is asked on the telephone and
takes six steps through the charts (seen). `IfStatus` gains `since` beside
`last_up_at`: since when the port has been what it is, carried over in the
same way and taken from `if.oper` the first time. It says what was seen and no
more: "Up since 05:11", and where polls are missing in between "up at every
look since 05:11; nobody looked from 05:04 to 05:12". The table has a column
*Since*. The drawer has the line, under it the last ten changes and how long
each lasted, and beside them that port's lines of the log (`logs.query`, by
name). An alert about a port and the page of its device say the same sentence.

**Both ends.** Speed and duplex of a port stand in one of today's two drawers
and those of its other end in none (seen). The one drawer has them under
*Neighbour*: "Full, 1 Gbit/s; the other end, WEST-EDGE1 Gi0/1: half, 100
Mbit/s", amber where they differ, each with the age of its reading (the
collected `interfaces` of both). "It could do 10 Gbit/s" only where the port's
own highest speed is known.

**The filter is in the address.** The tile "needing a look" leads to
`?problems=1`, and the table looks at the address once, when it opens
(`Interfaces.tsx`, seen): the list stays as it was. The filter is read from
the address and written to it. With a word typed as well an empty list says
which of the two emptied it: "None of the 12 that need a look matches
`Staff-PC2`" [Look among all].

**A port is called what its device calls it.** A machine known only over SNMP
has `lo` and `eth0`, and they are shown as "Loopback" and "Ethernet0", the
busiest of them at 536 % (seen): without a device type its names are written
out as a Cisco's (`read.rs`, `ifindex.rs`, `snmp/interfaces.rs`). Without a
type they stay as they came. What has no cable of its own — a loopback, a
tunnel, a bridge — and what names no speed has no per cent.

Tests: `a_port_says_since_when_and_where_nobody_looked`,
`both_ends_of_a_link_stand_in_one_drawer`,
`the_tile_and_the_filter_are_one_thing`,
`an_empty_list_says_which_filter_emptied_it`,
`a_port_without_a_device_type_keeps_its_name`,
`a_loopback_is_never_full`,
`each_absence_of_qos_reads_differently`,
`a_class_under_a_class_is_indented_once`,
`a_kind_nobody_named_is_still_shown`,
`a_port_that_never_had_a_link_is_not_a_problem`,
`a_port_that_had_one_last_week_is`.

Built in: `ports-say` the ports: which are in use, since when, the filter,
their names, the other end; `qos` the one drawer and everything about quality
of service; `devices` *Devices → Data*; `follow-ups-2` the insight "up without
link".

### f. Who looked at secrets, counted right

`unredacted_config_views` and `unredacted_terminal_views` count entries of the
audit trail. Reading one raw session log page by page makes ten entries and an
alarm; reading ten labs or changes with their values showing makes none,
because their entries are looked at by nothing.

They count *subjects*: different things opened within the window.

| Entry | Subject |
|---|---|
| `config.view_unredacted` | the version, or `intended:<device>` |
| `config.export` with `redacted: false` | one for each device in it |
| `changes.view_unredacted` | the change; a preview: its device |
| `labs.view_unredacted` | the lab and node; a whole export: the lab |
| `terminal.view_unredacted` | the session, or the log's name whatever the page |
| `probe.view_unredacted` (part 7) | the run |

The first four and the last are counted together as configuration views, the
fifth as terminal views, both against `unredacted_views`. A subject counted in
a hit does not count towards the next one inside the window. The title says
what it counted: "7 configurations, changes or labs were read with their
secrets showing in 10 minutes". `watch.rs`, `catalogue.rs` and
`docs/dev/features/detect.md` name the entries.

`config.export` writes configurations *with* their secrets unless told
otherwise, against the rule that they are hidden by default. Its default
becomes `redact: true`; `redact: false` is what a caller must write.

Tests: `paging_one_log_is_one_view`,
`five_changes_read_with_their_values_are_counted`,
`an_export_of_forty_devices_is_forty_views`,
`the_same_five_do_not_ring_twice`, `an_export_hides_secrets_unless_told`.

Built in: `follow-ups-1`; the default of `config.export` `twins`.

### g. Backups of a lab twin

A twin of a RouterOS device runs in a simulator that speaks IOS, so its device
type is not the one its configuration came from, and what redacts its backups,
changes, sessions and evidence knows the wrong platform's secrets. The lab
knows the right ones (`LabRecord.source_profiles`) and nobody can ask it.

`LabRef` in the core gains `source_profiles: Vec<String>`; the lab writes it
when it makes the inventory device of a node, and at start for labs that
exist. One function answers for everybody:
`nocturne_app::profiles::secret_patterns(app, &device) -> Vec<String>`: the
device's own type and the types it came from. Both are `base`'s, with the
eight places that write a `LabRef` out in full (two of them outside tests).
It replaces the look-ups by one profile in config (`redact.rs`,
`versions.rs`, `diff.rs`, `intended.rs`, `search.rs`, `export.rs`,
`compliance.rs`, `compliance/run.rs`), terminal (`platform.rs`), ops
(`redact.rs`) and the assistant (`redact.rs`), which are delivery `twins`; and
in changes (`redact.rs` and its callers in `rpc.rs`, `apply.rs`, `plan.rs` and
`rollback.rs`), which are delivery `changes`, because that one has the files.

Tests: `a_twins_backup_hides_what_its_source_would`, one through each of the
five features; `a_lab_from_before_gets_its_sources_at_the_next_start`.

Built in: `base`, `twins` and `changes`, as said.

### h. A line of syslog costs a disk sync

The writers (`syslog.rs`, `traps/mod.rs`) take whatever is there and commit
it, so at five lines a second there are five commits a second, each with a
sync, on the one connection every feature shares. After the first line of a
batch the writer waits for more: at most 200 ms, or until 500 rows. Nothing is
weaker than today: a line is stored when it is committed, and the queue in
front holds it until then. A stop writes at once.

Tests (with the test clock):
`a_trickle_is_written_five_times_a_second_at_most`,
`a_storm_is_not_held_back`, `stopping_writes_what_is_waiting`.

Built in: `follow-ups-1`.

### i. Work limits for the expressions of a playbook

A template may use 500,000 steps a device (`render.rs`). `when`, `assert`,
`set` and the message of an assertion go through `nocturne_drivers::expr`
without any limit, and `regex_search` and its kind compile their pattern at
every use. `Expressions` gains `with_budget(Budget { fuel: 50_000,
output_bytes: 65_536 })`, used for every expression a person can write; the
workspace's `minijinja` gets the feature `fuel` that automation already uses.
Compiled patterns are kept, 256 of them, with a size limit
(`RegexBuilder::size_limit`, 1 MiB) and each use charged by the length of the
text. The refusal reads as the template's does and names the step: "step 4,
`when`: this expression did not finish within the work one step may do".

Tests: `an_expression_that_never_ends_is_stopped_and_named`,
`a_device_profile_is_not_limited`, `a_pattern_is_compiled_once`.

Built in: `follow-ups-2`.

### j. Utilisation that stopped being measured

`high_utilisation` sums up a window whatever holes it has, so a port whose
readings ended an hour ago "has been over 90 % for 40 minutes".
`qos_class_dropping` has the right rule already (`summarise_unbroken`,
`CheckReport::undecided`): only the run of samples since the last hole counts,
and when the newest sample is older than `sustained_minutes` the check says it
could not judge. `high_utilisation` and the three checks of CPU, memory and
temperature use it.

And the scan that follows new data waits until nothing has arrived for five
seconds (`scan.rs`, `watcher`): every `collect.updated` puts it off again. With
tables read around the clock that moment never comes. The first event sets the
time and later ones do not move it past a minute.

And no alert about a finding ever ends: the scan calls `alerts.raise` when one
opens and nothing when it is over (`scan.rs`, `raise_alerts`), so a port that
has been well for an hour is still "firing" (seen). The scan that closes a
finding clears its alert (`alerts.clear`). Alerts open today without an open
finding behind them are closed at the first scan.

These three are being repaired now (`apart-end`), with what else the testers
found in the findings. What comes after it, in `follow-ups-2`:

**A habit of the network is one alert.** A fresh demo raises twelve "high"
alerts, two for each of six switches (seen): a default SNMP community, unsaved
lines. These are standing weaknesses, one piece of work for one person. A
check in `catalogue.rs` says `alert: each | together`: *each* for what breaks
one place (a duplex mismatch, a flapping port), *together* for what is a habit
of the network: one alert, key `insight:<check>`, "6 devices have the default
SNMP community `public`", its detail naming ten of them, over when the last is
gone. The alert opens the findings.

Tests: `an_alert_about_a_finding_ends_with_it`,
`a_port_that_stopped_answering_is_undecided`,
`a_steady_stream_of_readings_does_not_starve_the_scan` (these three with the
repair), `the_same_weakness_on_six_devices_is_one_alert`,
`an_alert_about_six_devices_ends_with_the_last`.

### k. A token inherited by the tests

`ui/tests/support/backend.ts` starts the server with the whole environment. On
a machine where `NOCTURNE_TOKEN` or `NOCTURNE_DATA_DIR` is set the tests'
server would take that token, or that folder. Both are taken out of the
environment the child gets; a unit test sets them and looks. Built in:
`words`.

### m. A rule about two directions fires for neither

Read, and then seen in a running lab: 36 errors a second coming in at one port
for 32 minutes, and no alert. The built-in rule "Interface errors above 10/s
for 5 minutes" watches `if.*_err_ps`: errors in, and errors out. Every poll
makes two findings for one port, and both get the same key (`rules.rs`,
`dedup_key`: rule, device, instance; no metric). The clean direction answers
*clear* and takes away the wait the other has just begun, so the five minutes
begin again at every poll. A port with errors in one direction only, which is
what a bad cable looks like, never raises anything; and an alert that is open
because both were bad is closed by the first that recovers. No test has the
two directions differ. The same holds for every rule with a pattern in its
metric.

One port is one alert: its key stays. What changes is that all series of one
instance that the pattern matches are judged together. The wait begins when
the first of them is over the limit and goes on while any is; the one that is
furthest over speaks ("Gi1/0/3 on AS2 takes 36 errors a second, coming in"),
and its name is the alert's `metric` (part 6). The alert ends when every one
of them is under `clear_value`; one that nobody could read this time says
nothing either way. (An alert for each direction would be two for one cable,
which part 2 has just made one.)

And an alert that is over says "is 0.00, above 10" today (seen). It says what
it came back to: "is back to 0.00 a second; the limit is 10".

Tests: `errors_in_one_direction_fire_while_the_other_is_clean`,
`both_directions_are_one_alert_that_names_the_worse`,
`it_is_over_when_the_last_direction_is_clean`,
`what_is_over_says_what_it_came_back_to`.

Built in: `monitor-says`, first thing.

### n. What a log says, and when it is over

**Today** (read and seen). Six built-in rules raise an alert that nothing ends:
spanning tree, native VLAN, duplex, a port switched off by its own errors, a
MAC address that flaps, the environment (`rules/builtin.rs`). Two devices with
one address are said by the routers in so many words, and no rule listens. One
change by hand is three alerts, the first with the title of one event over the
explanation of another, and the next change is "seen 3 times" and nothing
more. The text that says how to point a device here names a method and glues
half sentences together.

* **Everything ends.** What a device repeats for as long as it lasts is over
  when it has not been said for a time well above its interval: duplex and
  native VLAN 15 minutes, a flapping address 30. A port switched off by its
  errors is over with the line of its recovery or of its link
  (`%PM-4-ERR_RECOVER`, `%LINK-3-UPDOWN … up`). For spanning tree and the
  environment no certain opposite line is known: the alert says "Nothing in
  the log tells when this is over. Close it when it is". What another feature
  raises as an event passes `ends_after_s` to `alerts.raise`, and the pass
  that comes every 15 s closes it unless somebody has it: a restart after a
  day.
* **An address used twice**: rules for `%IP-4-DUPADDR`,
  `%DHCPD-4-PING_CONFLICT` and `%DHCPD-4-DECLINE_CONFLICT`, with the key that
  the conflict's own alert has (being built, `ipam-true`), so that one clash
  is one alert whoever saw it first. A rule for RouterOS comes with a line
  recorded from a device.
* **One change by hand is one alert.** The line in the log says who and from
  where, the backup that follows says what: together "console changed AS2 at
  04:27: +3 −1". The alert keeps the ids of both versions, the two counts and
  the id of the terminal session where it was one of Nocturne's own (`about:
  {kind: "backup", id, previous, session?}`), and never a line of a
  configuration, because an alert leaves through channels. Its drawer reads
  the lines when it is opened, with secrets hidden (`config.diff`), and leads
  to the comparison and to the record of the session. *Configuration changed*
  for the same device goes behind it (part 2). A further edit, by another
  person or as another version, is news: `alerts.raise` takes `news`, a
  sentence that is added to the alert (`added`) and told to whoever heard of
  it, also when somebody has it already (`stage: "news"`).
* **Pointing a device here** is said in whole sentences without a method in
  them: "Put the address of this computer, as the device reaches it, in place
  of `<this-nocturne-address>`." [Make a change of these lines…] opens *New
  change* with them. For a simulated device: "Its lines arrive by themselves".

Tests: `a_duplex_mismatch_that_was_mended_ends`,
`a_port_that_recovered_from_its_errors_is_no_alert_any_more`,
`an_alert_nothing_can_end_says_so`, `an_event_ends_by_itself`,
`an_address_used_twice_is_one_alert_whoever_saw_it`,
`a_change_by_hand_is_one_alert_with_who_and_how_much`,
`a_second_edit_is_told_again`,
`no_line_of_a_configuration_is_in_an_alert`,
`the_lines_that_point_a_device_here_become_a_change`.

Built in: `follow-ups-1`; in the monitor `ends_after_s` and `news` come with
`who-has-it` and `about` with `base`. A monitor without them leaves the words
aside (read: `alerts.raise` refuses no parameter it does not know), so none
waits for another.

### o. What a switch keeps apart is in no backup

A Cisco switch that is a VTP server, as one nobody has set is, keeps its VLANs
in a file of their own and prints none of them in its running configuration.
The change engine is learning that (`config.apart` of a device type, being
built with `guard`). A backup does not: the VLANs of such a switch are in no
version, no comparison and no search, no policy judges them, and the
configuration that goes onto its replacement (11.14) brings a switch without a
single VLAN (read: `apart.rs`, "What is stored as a version stays what the
device printed").

A backup reads what the type's `config.apart` names over the same session and
keeps it as a version of a third kind, `apart`, beside `running` and
`startup`, written the way the configuration would have it, and never mixed
into their text. It has its own history, and a version that is the same as the
last is not kept twice, as for the others. The configuration of a device shows
it under the running one: "Kept apart: 14 VLANs" with [Compare] [History].
Search, comparison, *What changed*, policies and exports take the two together
(`apart::whole`); the drift check of a change stays with what the device
prints, as its plan does. A read that failed is said on the backup ("without
its VLANs: `show vlan` was refused") and never kept as "none".

Tests: `the_vlans_of_a_vtp_server_are_in_its_backup`,
`a_policy_sees_a_vlan_the_switch_does_not_print`,
`vlans_that_could_not_be_read_are_not_none`,
`a_replaced_switch_gets_its_vlans_back`.

Being built: the third kind of version, with its history (`cfg-all`). Built
in: that search, comparison, policies and exports take the two together
`twins`; the last test `swap`.

### p. Sentences a person can use

Some forty sentences of the engine name a method to somebody who has nowhere
to type one: "start one with `compliance.run`", "hand them to
`changes.create`", "`insights.checks` lists them" (read). A dozen more end in
"was not found" behind a whole sentence: "`printer-3` is neither a device in
the inventory nor an IP address was not found" (seen), because
`AppError::not_found` takes a name and is given a sentence.

* A sentence says what to do in the words of the screen: "No policy has been
  run yet. *Run now* is above the list". What only a script can meet may name
  a parameter, never a method.
* Where it is a sentence it is `AppError::new("not_found", sentence)`;
  `not_found` is for a name.
* One test goes over the sources of all crates,
  `crates/nocturne-app/tests/sentences.rs`: every sentence that names a
  method, and every sentence given to `not_found`. It holds the list of the
  places known today. A new one fails; one that was mended and still stands in
  the list does not, so nobody who mends one has to touch the list. `last`
  mends what is left and empties it.
* Whoever has a crate open mends its sentences: `follow-ups-1` (logs,
  detections), `follow-ups-2` (findings, automation), `twins` (configurations,
  evidence, the lab's twin), `transfers` (terminal), `assistant-page`
  (assistant). The map, addresses and the ledger are being mended by those who
  have them now.
* **A pattern has words.** The table of rules says "`if.*_err_ps` goes above
  10" (seen). It says "Errors in or out go above 10 a second"; a pattern a
  person typed and nobody has words for stands as it was typed, marked as one.

Tests: `no_sentence_of_the_engine_names_a_method`,
`a_sentence_is_not_given_the_words_was_not_found`, `a_pattern_reads_as_words`.

Built in: the test `words`, the pattern `monitor-says`, the sentences as said.

### l. Documents behind the code

Listed for whoever edits them (part 13, delivery `last`); a builder does not:

* `README.md`: its rows for the lab and the design say now that both screens
  are being built (11.8, 11.9); they say "yes" again when they are. It
  does not say yet that Discovery's screen is being built too, and that a
  change by lines does not work on MikroTik (part 9, defect 6).
* `docs/STATUS.md`: the counts of methods (413; the engine answers about 480),
  tests and features are old; the Discovery screen, detections, forwarding,
  evidence, snippets, QoS and radio are missing or partial in its tables; it
  says no neighbour template exists for EOS, and two are bundled
  (`arista_eos_show_lldp_neighbors.textfsm` and its detail).
* `docs/TRYING-IT.md` says nothing of making a copy of the data (part 11.11),
  of what happens when a master password is forgotten, of a list of devices,
  the first message by mail or a make nobody knows (11.21, 11.22). What the
  newcomer among the testers stumbled over is put right meanwhile; two of its
  sentences change again: that one presses *Collect* to see a device's data
  with 11.3, and where the log is found with *What Nocturne itself says*
  (11.14).
* `docs/dev/features/logs.md` describes `logs.follow` differently from what it
  does; the notes in `pages/{overview,monitoring,lab}/NOTES.md` list as missing
  what exists, and the lab's as not in the build what is.

---

## 11. What using the application showed

### 11.1 The way back in: a locked vault, and an unknown host key

**A dead end, seen.** Set a master password and restart Nocturne: the vault is
locked, and nothing in the interface unlocks it. A device whose host key
changed, and under the policy `strict` every new one, can be accepted nowhere.
This was the first thing to repair. It has a specification of its own,
`spec-way-back-in.md`, and is being built; no delivery of part 13 repeats it.
What the others rely on:

* **`app/VaultGate`** asks for the master password after a start, on any page,
  and leaves a band over every page while the vault is locked. No screen says
  it a second time; one that needs the vault says what waits for it ("3
  devices are not read").
* **`hostkeys.refused {}`** and **`app/HostKeyDialog`**: the bell (11.2) lists
  the refusals, and *Check it works* (11.3) opens the dialog.
* **`held.rs`** in the monitor: messages that were due while the vault was
  locked are sent when it is open, and ten locked minutes are one alert (part
  5).
* **`profile.operations`**, the block of a device type for what a person does
  on the device itself. It begins with `host_key`, the command that prints its
  key; `restart` (part 9) is its second entry.
* **`--vault-password-file`**: a server that restarts at night opens its vault
  from a file only its owner can read.

### 11.2 Jobs, the bell and the badges

* **Jobs** (specified in `spec-ui-pages.md`, never built): the status bar
  shows "2 running · Backup 14 of 40"; it opens a drawer with what runs and
  the last 50 (`jobs.list`, `jobs.changed`): title, who or what started it,
  progress, how long, and, opened, its last lines, its result in a sentence
  with a link to where it lives, and *Stop*. *Clear the finished ones*
  (`jobs.clear`). A job the person started ends in a toast with that link, on
  whatever page they are.
* **A job that did half says so.** A backup in which nothing was backed up
  reads "succeeded" with a green tick (seen). `Job` gains `failed:
  [device_id]`, filled in one place: a line of the level `error` about a
  device (`jobs.rs`, `device`) is how every feature says it already. One says
  it too often: a change writes such a line for each step that went wrong, the
  saving at the end for instance, also where the change held (`apply.rs`,
  `step`). There it becomes `warn`, and `fail` writes the `error`. Where
  some were done the state on the wire stays; toast, drawer and list say "34
  of 40, 6 failed" in amber with the six by name. A job in which every device
  failed ends as `failed`, "all 6 failed", because schedules and triggers go
  by that word (seen: six of six, `succeeded`). What was skipped is said with
  its reason ("7 have no configuration to read"), as `BackupResult.skipped`
  has it.
* **Who started it is true.** A schedule and a trigger hand every method the
  word `origin`. `insights.scan`, `compliance.run` and `discovery.scan` leave
  it aside, and a scan that a schedule started at three in the morning says
  "user" (read). They take it as `config.backup` does.
* **The bell** holds this session's toasts, and nothing in it can be clicked
  (read). It gets two parts: *Open now* — the ten worst firing alerts, failed
  jobs of the last day, refused host keys, a locked vault — and *This
  session*. Each row leads somewhere (`toast({… , to})`). The dot counts what
  is new since it was last opened, alerts included.
* **A message does not lie in the way.** "Nothing in this drawing is called
  214", from the map, lay over *Approve & apply* on another page minutes later;
  so did "The change did not finish", which named no change (seen by all five
  testers). The stack stands above the bar at the foot of a page and never
  covers a button of it. An error leaves with the page it came from, or after
  15 seconds, and stays in the bell; the same one twice is one with "2 times".
  Its title names the device, the change or the channel, and leads there.
* **Badges and status items** exist only while their own page is open: the rail
  shows "12" at Monitoring and forgets it on the next page (seen). Open alerts
  (`alerts.summary`) and changes waiting for approval (`changes.list {state:
  "planned"}`), with "6 monitored" and "12 open" in the status bar, move to
  `app/builtins.ts`, each only when the build has the method.

Tests: `no_message_covers_a_button` (`elementFromPoint` on the buttons at the
foot of every page that has some, at 1440 × 900, 1280 × 720 and 390 × 844),
`an_error_of_one_page_is_not_on_the_next`,
`a_job_in_which_all_failed_has_failed`,
`the_badge_is_the_same_on_every_page`,
`a_job_in_which_six_failed_does_not_read_succeeded`,
`a_change_that_held_and_was_not_saved_is_not_a_failed_device`,
`a_scan_a_schedule_started_does_not_say_user` (each method that a schedule may
start), `a_job_can_be_followed_after_leaving_its_page`,
`a_line_of_the_bell_opens_what_it_is_about`.

Built in: `shell`. What it does in `jobs.rs` needs none of the pages and can go
first. The level of a step's line is `changes-page`; `origin` is one line in
each crate: of the configurations with `twins`, of Insights with
`follow-ups-2`, of Discovery here.

### 11.3 A device: its form, its page and the list

**Seen**: from a device's page there is no way to its terminal, its
configuration, its changes or its logs, and nothing says that it has an open
alert. All of that is specified in `spec-ui-pages.md`. The list has no *Open
terminals* and no *Run command…*.

**The login a device is monitored with.** The form has a switch for SNMP and
nothing under it (read, `DeviceDrawer.tsx`). The engine keeps a login, a port
and an interval for it, and no screen sends them. So a device whose SNMP login
is not the one its command line uses, and every device that is monitored only,
which has no login at all, can be switched on and is never read. Under the
switch, for both:

| Field | At first | |
|---|---|---|
| *SNMP login* | "the same as above"; for a device that is monitored only, none, and it is asked for | the logins that hold a community or a v3 user, by name, and *New…*: version, community — or user, two passphrases and their methods —, kept in the vault as under Settings → Credentials |
| *Port* | 161 | |
| *Ask every* | 60 s | 5 s to a day, as the engine has it |

*Check it works* is there for every device and asks what is switched on:
`devices.test` gains `snmp: {ok, sys_name?, error?, elapsed_ms} | null`, read
through the core's shared session (`nocturne_app::snmp`), and for a device
that is monitored only it is the whole test: "SNMP answers: it calls itself
`AS1`, 14 ms". With nothing but a ping switched on the button is *Ping it*
(`probe.ping`, one line). Bulk edit and the importer can set the same four:
SNMP on or off, login, port, interval. The problems "SNMP cannot be read" and
"nothing is switched on" of Monitoring's strip open that device's form at this
place (`/devices/<id>?edit=monitoring`); today one leads to Settings and one
to the list of all devices (read, `StatusStrip.tsx`).

**A name is a link.** Neighbours in the collected tables, the gateway of a
route, a MAC in IPAM, an address in a flow or on the map are plain text
(read). `app/Named` (`DeviceName`, `PortName`, `AddressName`, `MacName`) draws
each of them everywhere, in a table as in a sentence:

* a click opens the one page or drawer of that thing; the right button, or the
  `…` beside it, opens its menu; the text can be marked and copied;
* an **address** offers *Where is it plugged in* — the answer in place,
  "Gi1/0/14 on AS2, VLAN 20", or why nobody knows —, *What is wrong here?*
  (11.19), *Ping it*, *What is known about it* and, for what is no network
  device, *Remote desktop* and *VNC* (the file and the link being built for
  devices with `dev-page`); a **MAC** the first of these, and says its maker;
* a **neighbour that is no device here** is a name too, with a dashed line
  under it, and opens the device form with what it announced filled in (name,
  address, device type): *Add it*.

No sentence a person reads names a method (the engine's own are in 10p): one
toast of the map prints `locate.host` (`topology/index.tsx`). A test over the
sources of the interface finds the next one.

**One page for a device.** Monitoring has a second one
(`/monitoring/health?device=`), reached from nine places: charts there and no
terminal, a terminal here and no charts. There is one, `/devices/<id>`. What
Monitoring shows is its tab *Monitoring*: `offers.ts` lets a page offer the
body of a tab (`deviceTabs`), so neither imports the other. The old address
leads there, and every link asks `links.ts` for the tab it means. The page
keeps what Monitoring's has today, the problems of its polling first.

**One drawer for a port**, for the same reason: Monitoring's, with its charts,
and in it what Devices' own shows today (description, VLANs, neighbour,
addresses, the MACs behind it); Devices' goes. `openPort(device, name)` of
`app/Named` opens it, whoever asks. It draws what one page offers as
`portView`, so the card of `spec-physical.md` can take its place in one line.

**One menu for a device, everywhere.** `app/DeviceMenu` draws the
`deviceActions` of every page's `offers.ts` (part 13): each says whether it can
be done with these devices, with a sentence where it cannot ("nothing to log in
to: it is monitored only"). It is the menu of a row in every list of devices,
of a node on the map, of the device in an alert's drawer and of its page. More
than twenty things can be done with a device, and a menu of twenty is read by
nobody, so it has four groups and seven entries, and *More…* for the rest:

| Group | In the menu | Under *More…* |
|---|---|---|
| **Open** | Terminal · Its web page | Its configuration · Its logs · Show on the map |
| **Look** | Ping it · Collect now | Trace the way · Scan its ports · Look into it over SNMP… · Run commands… · Poll now · Ask the assistant |
| **Change** | New change… · Quiet for… | Save its configuration… · Restart… · Back up now · Hangs on… |
| **The record** | Edit… | Duplicate… · Replace it… · Put aside… · Copy link · Delete… |

*More…* opens the palette on this device ("AS1: …"), which lists all of them
and finds one by its letters (until 11.4 is built it opens the whole list in
its place); the page of the device has its menu open there too, under the same
four headings. `Action.first` marks the seven, and a test of `pieces` names
them, so that an eighth is a decision. Another specification's entries come
under *More…*. An entry whose feature has not come yet is absent.

**The page.** *Terminal* is its primary button; *Collect* and the menu beside
it.

* *Summary* gains: **Open alerts** and **Findings** (`insights.list
  {device_id}`), worst first, each opening where it is dealt with; **Where** —
  "Hangs on SW-CORE Gi1/0/5" (part 2), and for a device without neighbours the
  port its address is seen on (`locate.host`); how long it was up (11.14);
  round-trip and CPU of the last day as sparklines.
* **Monitoring**: above.
* **Configuration**: when it was last backed up, unsaved lines [Save…], the
  newest text (hidden values, *Show them* as in Config), its versions with what
  changed in each [Compare] [Open in Config].
* **Changes** (`changes.list {device_id}`), **Logs** (`logs.query`, the newest
  200, live) [Open in Logs], and *Data* and *Interfaces* as they are.
* **Notes**: the device's own field, and under it the notes of Operations that
  name it (`notes.list {device_id}`, sent by no screen), with *New note about
  it*.
* A tab whose feature is not in the build is not there. The tab is in the
  address: `/devices/<id>/<tab>`.
* A table of collected data has a search box (`/`): "3 of 412". It moves into
  `design/Table` (`search`, with `finding`) and is on for every kind of data:
  the 300th MAC address of a switch is found by typing four of its digits.
* **Read without being asked.** An hour after they were added, devices had no
  model, no neighbours and no tables until somebody pressed *Collect*, so the
  map was empty and *Find host* found nothing (seen). A device that is added
  with a login, or whose login was changed, is read once, all that its type
  can read, by a job that shows itself like any other. The core does it when
  the device is saved, whichever screen saved it; devices that come in
  together, from a list or a scan, are one job. The first such device brings
  the schedule *Read the devices every night* (`collect.run {filter: {lab:
  false}}` at 03:10, made once and never again after somebody took it away),
  to be changed in Automation; today it can be made only by somebody who
  writes its settings as JSON. `filter` is new there and means what it means
  in `config.backup`, judged at the moment it runs: a list of names, which is
  all the method takes today, would leave out whatever came later. An empty
  `{}` is every device. A call with neither is refused as it is now; a device
  with nothing to log in to is skipped, and said. The night reads all that a
  type can read, MAC and ARP tables too. By day MAC and ARP tables come round
  by themselves: every hour where a switch answers SNMP (being built,
  `snmp-l2`), and from those with nothing but a command line with the plan for
  places (its D2). Until then what rests on last night's tables says so with
  their age.
* **Uptime** is the newest there is, on the page and in the list: the
  monitor's, once a minute, where the device is monitored (`monitor.device`,
  `metrics.latest`), else that of the last look with its age. Today it is that
  of the last look: "Uptime 0 ms" for a device that came back eighteen minutes
  ago (seen).

**The list**: the bulk bar gains *Open terminals* (asks from six on, 20 at
most), *Run commands…* (`/automation/run?devices=…`, which that page learns to
read) and *Quiet for…*, a window for exactly these devices: an hour, until
tomorrow 08:00, until…, with a note. (Editing such a window takes its devices
away today: 11.14, *Which devices it covers*.)

**The terminal**: `/terminal?device=<id>` shows that device's session or opens
one. `F6` leaves the terminal for the next part of the window — the list of
sessions, the tabs, the page — and `Shift+F6` goes the other way, as in other
programs for Windows: nothing does today, and a keyboard user is caught in it.
(Not `Ctrl+Shift+Escape`, which is Windows' Task Manager.) The list under `?`
names it, and the tab's menu has *Send F6* for the program on the device that
wants it.

**Where it belongs.** Site, role and tags are typed into empty boxes, in the
form of a device, in the bulk edit and in the filters, so one building ends as
"North", "north" and "Nord". All three offer the values in use as one types,
with how many devices each has, as `app/ScopeForm` does (11.14); a value
nobody has used says "new: `Nord`" before it is saved, and one that differs
from an existing one only in capitals or spaces asks "Do you mean `North` (14
devices)?". The form, the bulk edit and the preview of an import are being
built that way (`dev-import`); what is left are the filters.

**One device, entered twice** (seen): a router that was there as `core-1` came
in again from a list as *Core router*. It was read twice, stood on the map
twice, and three critical alerts told a person to renumber one of the two.
That an address and port are there already is said when a device is saved and
in the preview (being built, `dev-import`). What a second name for the same
address hides comes out with the first facts: two devices of the inventory
with one serial number are the finding `one_device_twice` (low), "*core-1* and
*Core router* are one device: both have the serial number FOC1" [Open both]
[Put one aside…] (11.14, *A device replaced*), and an address that both hold
is used once: `duplicate_ip` and IPAM's conflicts count them as one holder.
Whoever had followed today's advice would have renumbered a switch that works.
Nothing is merged: one of them goes, and the other has its history. A serial
number that is empty, that says nothing ("Default string", "To be filled by
O.E.M.") or that three devices share is none.

**Importing** (Devices, and IPAM): a table copied from a spreadsheet arrives
with tabs, and in many countries a CSV with semicolons; both importers read
commas only (`inventory.rs`, `portability.rs`) and see one column. They take
the separator — tab, semicolon, comma — that splits the header line into the
most known columns, and the preview says which it was. A header with none of
the known names is refused with the names that are. New for devices: `snmp`
(yes or no), `snmp_credential` (the name of a login), `snmp_port`, `interval`.
The preview names the columns it does not use ("not used: Rack, Owner"), and a
column `community` or `password` in particular: "a community does not belong
in a table; make a login for it under Settings → Credentials and put its name
into `snmp_credential`". What is being built goes further for devices
(`dev-import`): over a column nobody knows a person says what it is ("Building
is: Site"), and `ProxyJump` of an SSH configuration becomes the device in
front.

Tests: `a_device_is_read_after_its_first_login`,
`forty_imported_devices_are_read_by_one_job`,
`a_nightly_reading_can_be_taken_away`,
`a_devices_menu_is_the_same_in_the_list_on_the_map_and_on_its_page`,
`a_devices_menu_has_seven_entries_and_the_rest_one_step_away`,
`an_action_that_is_not_possible_says_why`,
`a_device_that_is_only_monitored_can_be_given_a_community`,
`the_check_asks_snmp_too_and_says_the_name_it_answered`,
`editing_a_device_keeps_its_snmp_login`,
`every_link_to_a_device_ends_on_one_page`,
`a_port_opens_the_same_drawer_from_everywhere`,
`an_unknown_neighbour_opens_the_form_filled_in`, `no_sentence_names_a_method`
(over the sources), `the_uptime_after_a_restart_is_the_new_one`,
`a_mac_in_row_300_is_found`, `a_note_about_a_device_is_on_its_page`,
`a_devices_page_opens_its_terminal`,
`a_link_to_a_device_in_the_terminal_reuses_its_session`,
`f6_leaves_the_terminal_and_comes_back`,
`the_values_in_use_are_offered_as_one_types`,
`a_site_that_differs_in_capitals_only_is_asked_about`,
`a_device_that_came_later_is_read_that_night_too`,
`one_switch_under_two_names_is_a_finding_and_no_clash_of_addresses`,
`a_serial_number_that_says_nothing_joins_nobody`,
`cells_copied_from_a_spreadsheet_are_imported`, `a_semicolon_file_is_read`,
`a_community_in_a_table_is_not_taken`. End to end: from an alert to the
device, its terminal, its last change and its log lines, without the
navigation rail.

Being built, each with its tests of the list above: the login a device is
monitored with (`dev-login`, `dev-try`), the import of devices, and site and
role in the form (`dev-import`), and on today's page the uptime, the notes and
the search box of its tables (`dev-page`).

Built in: the first reading of a device, the `filter` and the strip
`monitor-says`, the nightly reading `routines`; one device entered twice
`follow-ups-2`, in IPAM `leases`, unless `apart-end` and `ipam-true`, which
have those two checks open now, bring it with them; the names, the menu and
the doors for tabs and the port's drawer `pieces`; the one page with its tabs,
the list and its filters, the terminal's address and `F6` `devices`; that
Monitoring's old address leads to the page `services`; the one drawer of a
port `qos`; IPAM's importer `leases`.

### 11.4 Finding anything

The box in the header says "Search or run a command". Typing `DS1`, a device,
answers "No matching command" (seen). `search.query` exists, finds devices,
notes, incidents, changes, configuration lines, addresses and log lines, and no
screen calls it.

* **The palette finds things.** From two characters on, 150 ms after the last
  key: commands first when they match by name, then `search.query {q, limit:
  5}` in groups. An address, a MAC, or the name of a host IPAM knows gets its
  answer on top: "10.10.20.14 is on AS2 Fa0/2, VLAN 20, seen 4 min ago". What
  did not answer in time is said ("Logs did not answer in time" [Search
  there]). `>` looks among commands only.
* **Ports by what is written on them.** The number of a wall socket, a room or
  a person's name stands in the description of a port, and only one filter of
  Monitoring finds it (seen). A group *Ports*: "AS1 Fa0/2 · Staff-PC2 · shut ·
  VLAN 10", from `monitor.interfaces {filter, limit: 5}` in Monitoring's
  `offers.ts`, and for what is not monitored from the stored `interfaces`
  (`ops/src/search.rs`). Enter opens the port. The map's "nothing found" lists
  the same five (being built, `apart-again`).
* **A name nobody knows** can be asked of the name service, on a click and
  never by itself: *Ask the name service for `lib-pc-14`* (`probe.dns`), and
  the address it gives is looked up like one that was typed. The domain of the
  site is a setting, `ops.search_domain`.
* **Quiet windows, saved handovers and alerts** are found by their words, name
  and note, as notes are (`maintenance.list`, `handover.list`, being built
  with `desk-figures`; `alerts.list` gains `query`, over title and notes, with
  `who-has-it`).
* **Customers and bills**, in the provider's edition: a name, the number of a
  customer or of a bill, a telephone number however it is typed
  (`isp.customers {query}`, `isp.invoices`, being built with `isp-customers`).
  They come from the `offers.ts` of that page, asked as the person who types,
  and not from `search.query`, which other features may read.
* *Note for the shift* is a command on every page: one line, and it is in the
  shift log (`ops.log.add`).
* Enter opens; `→` with the cursor at the end of what was typed lists the
  actions of the device in place (`DS1 › Terminal`), so an arrow inside the
  text goes on moving in the text.
* For an address nobody knows: *Ping it* · *Open a terminal to it…* · *Which
  network is it in*.
* **Commands from everywhere.** A page registers its commands when it opens and
  takes them away when it is left, so "Write the shift handover" is found from
  Operations and from nowhere else (read: fifteen pages do it). They move to
  the page's `offers.ts`: a command that leads somewhere has an address, and
  one that opens a dialog goes to `<page>?do=add`, which the page opens once
  and takes out of the address again. What means something only on the open
  page (*Refresh*, *Clear the screen*) stays as it is.
* What other features know — checks, readings, maps, boards, places, cameras,
  settings by their words (11.5) — comes from the `searches` in their
  `offers.ts`.
* **Empty**, it shows what was opened last (devices, changes, incidents, maps:
  names and addresses of pages, 20, in this browser; *Forget them* in Settings
  → General) before the commands. The overview shows the same five under
  *Recently opened*.
* A link of Nocturne pasted into it opens (11.7).
* `?` opens **Shortcuts**: every command with a key, and the keys of tables,
  trees, maps and the terminal (`keys` in `offers.ts`), with a filter.

Tests: `a_port_is_found_by_the_name_on_its_socket`,
`the_name_service_is_asked_only_when_told_to`,
`a_line_for_the_shift_is_written_from_any_page`,
`a_device_is_found_by_part_of_its_name`,
`a_mac_address_says_which_port_it_is_on`,
`a_slow_source_does_not_hold_the_rest`,
`an_answer_to_an_older_question_is_dropped`,
`a_command_of_a_page_is_found_from_every_other` (goes over all pages and
collects), `a_dialog_opened_by_a_command_does_not_open_again_on_a_reload`,
`every_key_in_the_list_works` (the list is made of the offers).

Built in: `finding`; the five on the overview `wall`.

### 11.5 Settings without a screen

Settings shows six sections. Fourteen more exist in the engine, and apart from
a receiver's switch and port (Logs → Receivers) no screen changes anything in
them: not how much the assistant may do by itself, not whether a lab may send
notifications, not how long anything is kept. In the desktop application there
is no other way (read). `sections.ts` lists three of them behind methods that
do not exist (`monitor.settings`, `logs.receivers`, `ai.providers`), so they
never appear. A section is offered when `settings.all` has it. Each is a
`Group` of `Setting`s in its own file, saved one by one as today; `files` and
`backup` come with this document.

The numbers are what the engine takes today; those with a star are new, where
it takes anything.

| Section | Holds |
|---|---|
| `monitoring` | polling on or off; polls at once (1–512); polls missed before a device is down (1–100); ping timeout (50–30,000 ms); command-line interval and QoS interval (30–86,400 s) and QoS classes a device (up to 10,000); checks on or off, their history (1–3,650 days); certificate warning (1–365 days); how long samples are kept, in three kinds (1–3,650 days), with the room that takes (11.14); **tell people about lab devices**; part 2's five and part 5's four |
| `logs` | receivers for syslog, traps and flows: on, port, address, *only known communities*; days kept (1–3,650, or 0: for ever) and rows (1,000–500,000,000); lines waiting to be stored (100–1,000,000, and 1 MiB–1 GiB); lines from unknown senders: keep or drop. *Delete stored lines…* (`logs.clear`: by stream and age, with the number first). The lines to paste into a device are there already, in Logs → Receivers; this links to it |
| `config` | back up the saved configuration too; back up when a device reports a change; at once (1–32); versions kept (1–10,000*). *Back up every night* (a schedule, 11.10) |
| `changes` | default minutes of the dead-man switch (1–240*); devices at once (1–32*); tries (1–100*) and seconds to reconnect (1–600*); keep transcripts; **a ticket is required**; **apply through device types nobody has verified** |
| `assistant` | **what it may do by itself** (draft, lab, low risk) with what each means; ask before every read; steps a turn (1–200*); rows (1–1,000) and characters (200–200,000) of an answer it is given; its own instructions; time limits; Assistant → Settings links here |
| `automation` | devices at once (1–64); runs kept (1–1,000); output kept of each (4 KiB–32 MiB); schedules on or off; triggers on or off; catch up on missed runs within; Ansible: where it is, how long it may take |
| `discovery` | hosts a scan (1–65,536), packets a second (1–20,000), at once (1–512), timeout (50–30,000 ms), ports; networks never to scan; **scan public addresses**; how far a crawl goes (1–8); scans kept (1–200) |
| `topology` | when data is old (1–8,760 h*); addresses that make a port an access port (1–1,000*); fold port channels; snapshots kept (1–10,000*); how a new map is arranged |
| `ops` | minutes suggested around an incident and grace around planned work (0–1,440*); the domain that is added to a name without one when the name service is asked (`search_domain`, 11.4) |
| `detect` | on or off; each detection on or off; grace (0–1,440 min); how many views of secrets and failed unlocks (from 1) in how long (1–1,440 min) |
| `terminal` | memory a session (64–16,384 KiB); log every session; sign in by itself; close after silence (0: never, up to 10,080 min*); keepalive |
| `labs` | labs at once (1–64*); real protocol timers; packets kept (100–100,000*); **address a lab device is opened to** |
| `ipam` | days until a sighting is old (1–3,650*); follow collections by itself; largest block shown address by address (16–65,536*) |
| `toolbox` | under *Limits*, closed until it is opened: what probes and sweeps may do at most, as the engine has it (its nineteen numbers with their ranges); the TFTP and syslog servers of Tools; runs kept (1–2,000) |
| `radio` | only where the radio links are in the build, whose own plan (`spec-radio.md`) names no screen for them: looked at or not, at what time of day, days of evidence and the busy hours; how much better a channel must be to be proposed; how long it is watched after a move, and how long one that failed is left alone. Its other numbers under *Limits*, with the ranges that plan gives them |
| `files` | how much room pictures may take (part 3) |
| `backup` | 11.11 |
| *elsewhere* | `insights` (Insights → Settings), `isp` (the ledger's own) and `access` (`spec-people.md`) have their screen with their feature; here is a line that leads there |

Those in bold ask once and say what they mean.

**The engine checks what is written**: each section registers
`settings::check_writes` (only `insights` does today; every other section
stores any JSON, and one wrong value makes the section unreadable) and answers
`details.field` with the range: "`down_after` is a whole number from 1 to
100". The ranges are constants in each crate's `settings.rs`, and the clamp
that reads a stored value and the check that refuses a written one use the
same: what the engine works with today is refused by nobody. A value out of
range that is stored already is shown with that sentence and *Use the
default*. Tests that write such a value to see it clamped store it past the
check (`testing::store_setting`, new) and stay.

**Finding one.** A search box over all sections looks in labels, help and the
words people use ("retention", "how long", "keep"), and marks what it found in
its place; the palette finds the same settings (`searches`). A setting that is
not at its default has a mark; its menu says what the default is and puts it
back. *Changed settings* lists them all, for the day somebody asks what is
different here.

*Credentials* gains **Make a key pair…** (`keys.generate`, called by no
screen): the private half goes into the vault and is not shown, the public
half is there to copy, with the lines that install it on the device types that
say how.

*Device types* says "Can read 10 of 9 kinds" (seen), because the engine knows
twelve and the list in `core.ts` nine: number and kinds come from the engine,
and each has a word. It gains **Try it on…**: a type somebody wrote is saved
today before anybody knows whether it reads anything. `profiles.try {yaml,
device_id?
| text?, kind?}` → `{detected?, prompt?, reads: [{kind, command, rows, sample,
problem?}], problems}` logs in to the chosen device with the type as it stands
in the editor, runs its reads — only commands that *this* type's own policy
calls read-only, as `Cli::read` does everywhere —, and shows for each kind
what came out as a table and what did not match; with `text`, it reads pasted
output and no device is asked. Nothing is saved, not on the device's record
either; audited (`profiles.try`).

Tests: `every_section_of_the_engine_has_a_screen` (from `settings.all`: a new
section without one, or without its line under *elsewhere*, fails),
`a_value_out_of_range_is_refused_at_its_field`,
`what_the_engine_worked_with_yesterday_is_still_accepted`,
`a_stored_value_out_of_range_can_be_put_right`,
`letting_the_assistant_apply_asks_first`, `a_setting_is_found_by_its_words`,
`a_changed_setting_goes_back_to_its_default`,
`a_device_type_is_tried_before_it_is_saved`, `every_kind_of_data_has_a_word`,
`trying_a_device_type_sends_no_command_its_policy_refuses`.

Built in: `settings`.

### 11.6 Rows, tables and times

* **One click opens.** A click on a row marks it and does nothing else; a
  second one opens it, and nothing says so (seen, in every table). A click
  opens what Enter opens, except on a control, on a tick box, or when text was
  selected. On a touch screen the same. The second click of a double click
  (`event.detail > 1`) does nothing, so a habit neither opens twice nor closes
  what has just opened, and the tests that double-click today stay as they
  are.
* **Names get the room.** In Devices, names are cut short while a third of the
  table is empty (seen). A column may be `grow`; the name column is. The edge
  of a header can be dragged, takes the focus and then `←` and `→` (not with
  `Alt`, which is the browser's Back), a double click fits, and widths are
  remembered for each table in this browser. A port that does not fit
  loses its middle, never its number: "Gigab…1/0/14", or the short form. Two
  tables are mended at once, because rows cannot be told apart in them (seen):
  Interfaces, whose uplinks all read "GigabitEthern…" beside empty columns,
  and Alerts, whose second badge is cut to "M" (it wraps).
* **What is on the screen can be taken along**: `Ctrl+C` copies the selected
  rows with tabs; the table's menu has *Copy as a table* and *Download as CSV*
  (guarded against formulas, as the engine's exports are), of all rows that
  match, not only those drawn. **Logs** and the **audit trail** download
  everything that matches, page by page through `logs.query` and
  `audit.search`,
  with a count and [Stop]: hidden on paper as on the screen, and written down
  in the trail with the filter. The trail also gets *until* beside *since*.
* **A copy button copies**, on a server reached over plain http as well: a
  browser gives a page without https no clipboard, and the button does nothing
  today (read, `lib/clipboard.ts`). There it copies through a field nobody
  sees (`execCommand('copy')`), and where that fails too it shows the text,
  marked, to be copied by hand.
* **From a line of the log to a rule**: a line's menu has *Make a rule from
  this…* (the rule form with the sender, the facility and the words filled in)
  and *Hide lines like this* (a filter for this view, shown as a chip that can
  be taken off; nothing stored is touched).
* **The two settings that do nothing** (read): *Density* is given to every
  table that does not ask for another; *Clock* is what `lib/time.ts` writes,
  seconds and tooltips included. Durations and the UTC line stay 24-hour.
* **A time is measured by the engine's clock**, not the browser's: "3 min ago"
  is wrong by the difference of the two today. `lib/serverClock.ts` takes the
  offset the local alerts already estimate. A time of 0 is "—", not "56 years
  ago".
* **A filter keeps the old rows, dimmed, until the new ones are there**
  (`useRpc(…, {keepPrevious: true})`), in every list with a filter; today the
  table empties and shows a skeleton at each letter.
* **Not live.** When the connection has been gone for five seconds a band under
  the header says "Not connected since 14:02:10. What you see is from then."
  Today a small word in the corner changes (read).

Tests: `a_click_opens_and_a_selection_does_not`,
`a_double_click_opens_once_and_closes_nothing`,
`a_port_never_loses_its_number`, `a_copy_button_copies_without_https`,
`a_night_of_logs_is_downloaded_whole`, `a_rule_is_made_from_a_line`,
`a_column_that_was_dragged_stays_as_it_was_left`,
`a_name_that_begins_with_an_equals_sign_is_no_formula`,
`twelve_hour_clocks_are_twelve_hour_everywhere`,
`a_browser_an_hour_ahead_shows_the_same_ages`.

Built in: `finding`; the names of ports in Interfaces `ports-say`, the badges
of alerts `who-has-it`; the copy button and the download of the audit trail
`words`; the download of the logs and the rule from a line `follow-ups-1`.

### 11.7 Addresses, links and unsaved work

* **Everything a person can open has an address**:

  | Screen | Address |
  |---|---|
  | Devices | `/devices?q&site&role&tag&type&status&lab`, `/devices/<id>/<tab>?interface` |
  | Topology | part 3, and `?vlan=` (11.16) |
  | Monitoring | `?alert=<id>` (local alerts bring it), `/monitoring/interfaces?port=<device>~<name>`, `/monitoring/charts` (part 6), `/monitoring/insights?finding`, `/monitoring/rules?rule` |
  | Config | `/config/history?device&version&against`, `/config/compliance?policy&finding` |
  | Changes | `/changes?state&device`, `/changes/new?devices&lines&title` (filled in, never sent) |
  | Operations | `/ops/notes?note`, `/ops/reports?report`, `/ops/handover?saved` |
  | IPAM | `/ipam?block&address&tab&q` |
  | Lab, Tools, Settings | `/lab/<id>?node`, `/tools/<tool>?…` its fields but never a secret one, `/settings/<section>`, as today |

  The three of Operations are written today by the audit trail and the
  evidence of an incident (`ops.ts`, `refLink`), and those pages do not read
  them: such a link opens a list (seen).
* **Back does what a person means.** Opening a thing — a page, a drawer, a
  tab — is a step; filtering, sorting and typing are not (`replace`). Back
  therefore closes what was opened last and then leaves the page, and a list
  comes back as it was left: its filter, its place, its ticks. What fills the
  screen (a chart, a map, the wall) is closed first.
* `app/links.ts` has one function for each kind of thing; screens use it
  instead of writing addresses. **Copy link** is a button in the header of
  every page: the full address in a browser, `nocturne:/devices/…` in the
  desktop, and either opens when pasted into the palette. The token is never
  part of it. (No key of its own: `Ctrl+Shift+L` is taken by browsers and
  password managers.)
* **A drawer shows the thing, not a copy of it.** The drawer of an alert and
  of an interface keep the row they were opened with (read), so somebody
  acknowledges and it goes on saying "Firing". A drawer holds the id and
  follows the record, and says so when it is gone: "This alert is over since
  14:02". Every drawer opened from a table has *previous* and *next*, as
  buttons and as `Alt+↑` and `Alt+↓`, in the order the table has.
* **A list that was cut says so** (Rules every part keeps, `design/CutLine`).
  Cut today without a word (read): findings of a compliance run (500), changes
  (200), the history of a change (300 entries for all), interfaces, insights,
  versions, runs, handovers, reports. Each gets its line and *More*, by the
  `cursor` or `before_id` its method already has.
* **Unsaved work asks.** `app/unsaved.ts`: `useUnsaved(dirty, "the rule
  “Uplink down”")` in every drawer and dialog with fields, and on the pages
  where people write: the account of an incident, a note, a new change, a
  template or a playbook, an intended configuration. Closing it, going
  elsewhere, reloading or closing the desktop's window asks: "Leave without
  saving the rule “Uplink down”?" [Stay] [Leave]. Today all of these throw it
  away without a word (read).
* **What was typed is there until it has arrived.** A composer empties itself
  when the engine has answered, not when *Send* is pressed: a note that failed
  is lost today (read, `Composer.tsx`). What is written over hours is not
  asked about but kept: the text of the shift handover stays in this browser
  until it is saved, over a look at an alert and over a reload; and its first
  choice of a period is *Since the last handover (today 07:02)*.
* **A handover belongs to whoever wrote it.** Opening a colleague's puts his
  notes into one's own page, under one's own period, and the only button,
  *Save again*, replaces his record, still under his name (seen); the name
  typed on the page is never sent (`handover.save {author}`). A saved one
  opens to be read as it was that night: who, from when to when, its sections,
  its notes. [Write mine from there on] starts a new one at its end; *Change
  it…* in its menu is for the hand that wrote it.
* **Two people, one record.** The account of an incident sends its three
  fields together, so the second to save puts the first one's text back to
  what it was (read, `IncidentPage.tsx`). A form sends the fields that were
  changed. Where the record moved meanwhile in the *same* field, it shows both
  and asks; `incidents.update`, `notes.save` and `handover.save` take
  `seen_at`, the `updated_at` the form was opened with, and answer `conflict`
  with the record as it is.

Tests: `a_filter_survives_a_reload_and_back_leaves_the_page`,
`back_closes_the_alert_and_then_leaves_the_page`,
`a_list_comes_back_as_it_was_left`,
`a_copied_link_opens_the_same_thing_and_holds_no_token`,
`a_link_from_the_audit_trail_opens_its_note`,
`the_open_alert_says_acknowledged_when_it_is`,
`the_next_alert_is_one_key_away`, `a_list_that_was_cut_says_so` (over all
pages, with more rows than a page holds),
`half_a_rule_is_not_lost_to_a_click_beside_it`,
`a_note_that_was_not_sent_is_still_there`,
`a_handover_survives_a_look_at_an_alert`,
`reading_a_colleagues_handover_changes_nothing_in_it`,
`a_handover_says_who_wrote_it`,
`two_people_in_one_incident_lose_nothing`,
`closing_the_desktop_window_asks_when_something_is_unsaved`.

Being built: the three addresses of Operations, the handover, and what is
typed there (`desk-handover`); two people in one incident (`desk-incidents`).

Built in: `links.ts`, `design/CutLine` and `useUnsaved` `pieces`, so that
whatever is new uses them from its first day; everything else `addresses`,
which goes over every page that is there by then, but the tools, whose fields
`tools` puts into the address. The drawer of an alert follows its record with
`who-has-it`, and two people on one note are the matter of `words`.

### 11.8 The lab: everything the simulator can already do

`spec-ui-pages.md` describes the whole lab; its editor builds networks, opens
consoles, tests reachability and makes twins. Nineteen methods behind it are
called by no screen: capture, trace, packets, flows, faults, configurations of
a node, import, export, duplicate, opening a device to other programs. The
types for all of them exist (`api/types/lab.ts`).

**Simulation mode** (a switch in the toolbar, `/lab/<id>?mode=packets`): the
palette at the left becomes *Send a test packet* — from, to (a node or an
address), ICMP, TCP or UDP and a port — and the inspector at the right the
list of events.

* `labs.capture {on: true}` while the mode is on; `labs.packets` pages and the
  event `labs.packets` follow it by `next_seq` (it wraps; the comparison is the
  engine's, modulo 2³²).
* *The list*: simulated time, at which device, protocol, what happened, in one
  line. Filters: protocol, device, "only this packet" (`pdu`), "only dropped".
  20,000 are kept by the engine, and the list says when older ones have gone.
* *Play*: ⏮ ◀ ▶ ⏭ and a speed. The chosen event lights its device or cable on
  the canvas, and the packet moves along the cable (a jump with reduced
  motion). `←` `→` step, Space plays.
* *One event*: the layers as the engine gives them (`layers`, with their
  lines) and its `decision` in full: "The switch's inbound list GUEST-IN
  matches line 20: the packet is dropped". A dropped one is marked where it
  died.
* `labs.trace {from, to, pdu, port}` narrows the list to its `trace_id`;
  `labs.trace_done` writes the end: "It arrived after 6 hops" or why not.

**Traffic** (a drawer): `labs.flow.list` with what is offered, what arrives
and the reason when nothing does; add and remove: from, to, how much, steady,
in waves or in bursts, marking (DSCP by name). **Faults** (a drawer, also
*Break something…* in the menu of a device or cable): link down, packet loss,
flapping, duplex mismatch, errors on a port, a busy processor, power off —
each in force is a mark on the canvas and a line with *Repair*; *Repair
everything*.

**A node's configuration** (inspector → *Configuration…*): running and saved
side by side, hidden values as everywhere; *Edit the saved one*: the text,
*Apply and restart this device*, and then the lines it accepted and each one
it refused with its words (`labs.node.config_set`). **Counters**
(`labs.node.metrics`) in the tables drawer. **Notes** on the canvas can be
written, moved, sized and coloured (`labs.update {notes}`); a note's text
wraps inside its box (seen: it runs out of it, under the cables).

**A host** — a PC, a server, a printer — takes its address from DHCP or has a
fixed one, with a gateway, name servers, more addresses and services it
answers on. `labs.node.update {host}` sets all of it and no screen sends it,
while the reachability test says "Configure an address on a device, or add a
host" (read, `Reachability.tsx`). The inspector of a host gets the form:
*Address* — from the network, or fixed: address and mask, gateway, name
servers, further addresses — and *Answers on*, the services the engine knows,
to tick. A new node gets its name when it is placed (`labs.node.add {name}`),
with the next free one filled in.

**Three small lies of the editor** (seen): the clock shows the time of the
last full read while the engine's runs on (`labs.tick` carries it); a stopped
lab has green lights; the box for the cable's port lists VLAN interfaces and
loopbacks. The clock follows the event, the lights go out, and the list holds
what a cable can be put into. Before a reset or a power-off what was never
saved is asked for (10b).

**Files**: *Export…* (JSON or YAML; with secrets hidden unless asked, which is
audited), *Import…* (paste or drop; what is wrong is named by node and link),
*Duplicate…*. **Open to other programs…** in a device's menu: SSH or Telnet on
a port of this computer (`labs.expose`), the address to copy, a mark on the
device, *Close*; an address other than this computer's asks first.

**From the lab to the network.** Lines were tried on a copy of a real switch
and are wanted on the switch, and there is no way out of the lab: the text
that can be copied has its secrets hidden, and *New change* refuses it (seen).
A copied device gets *Make this a change for south-core…* in its menu and on
its page: `labs.node.to_change {lab_id, node_id, title?}` → `{change_id, lines,
left_out: [{line, why}]}` compares, inside the engine, the running
configuration the copy had right after it was built with the one it has now,
and hands the difference, as lines, to `changes.create` for the device it was
copied from, by name. The result is a draft like any other: planned against
what the real device holds by then, with its hits, its approval and its way
back. A port that was opened counts (`no shutdown`), what the simulator had
refused when the copy was made is named and never counts as removed, and no
secret leaves the engine on the way. When the copy was not a true one, a VLAN
without its name say, that is said first.

**Which network am I on?** Lab devices are in Devices, Monitoring and Alerts
beside real ones by design. The switch *All · Real · Lab*, which Devices and
Health have, is one control for the whole application, in the header while a
lab runs, remembered in this browser, and lists follow it. The default stays
*All*.

Tests: `an_event_lights_its_hop`, `the_list_goes_on_across_the_wrap`,
`a_dropped_packet_says_where_and_why`, `a_fault_is_seen_and_repaired`,
`refused_lines_are_shown_with_the_devices_words`,
`an_exported_lab_comes_back_the_same`,
`a_host_gets_a_fixed_address_from_its_form_and_answers_there`,
`the_clock_of_a_running_lab_moves`,
`a_console_opens_from_outside_until_it_is_closed`,
`one_switch_hides_the_lab_everywhere`,
`what_was_tried_on_a_copy_is_a_draft_for_the_original`,
`what_the_simulator_refused_is_never_taken_away_on_the_real_device`,
`a_secret_is_in_no_answer_on_the_way_out_of_the_lab`.

Being built: `lab-true`, `lab-packets`, `lab-files` (part 13). Built in: the
switch in the header `addresses`, the way out of the lab `lab-to-real`.

### 11.9 A network from requirements

`design.*` works — requirements in, a proven design out — and no screen calls
it. Lab → **Design a network…** (`/lab/design`), one page, the questions at
the left and the answer at the right, worked out again half a second after
each change (`design.generate`; it reads no clock and creates nothing).

* *Start from* one of `design.examples`, or an empty one.
* *Sites*: a row each — name, people, telephones, visitors' Wi-Fi, servers,
  printers; *Name the VLANs myself* opens a small table (name, for what, hosts,
  id).
* *How much may fail*: nothing doubled · two uplinks · everything doubled, each
  with the engine's own sentence.
* *Between the sites*: none, hub and spokes, full mesh, which is the hub,
  where the Internet comes in; *Addresses*: the base block, the management
  VLAN; *Routing*; *Room to grow* (25 %); 24 or 48 ports; services. All with
  the engine's defaults filled in.
* *The answer*: warnings first; then the decisions with their reasons, VLANs
  and addresses, devices, links, and the whole document. `problems` from
  `design.validate` stand at the question they are about where one is named,
  all of them at once.
* **Build it in the lab**: `design.create_lab`, then `labs.start`, then
  `labs.connectivity`, as three lines that fill in: "19 devices · started ·
  all 210 pairs that should reach each other do", and the lab opens. A pair
  that fails is shown with its reason. (`design.create_lab` makes the lab
  only. Its devices get a login made for this lab, kept in the vault and shown
  once, `{show_login: true}`, and are read and backed up by themselves when
  the lab first runs: `docs/dev/features/lab.md`.)
* **Take it along**: the document (Markdown), or the configurations of all
  devices (one file, or one each in a `.tar`), naming the ones that have none.

Requirements are kept in this browser until the page is left with nothing to
lose; *Save as a file* and *Open a file* keep them for good.

Tests: `every_problem_is_shown_at_once`,
`a_change_of_mind_does_not_show_an_older_answer`,
`a_design_is_built_started_and_checked`,
`devices_without_a_configuration_are_named`.

Being built: `lab-design`.

### 11.10 Configurations: rules of one's own, comparing, taking along

* **Rules of one's own.** The engine has policies with rules, `validate`,
  `test`, `duplicate`, `delete`; the screen can only switch the shipped ones
  on and off. Compliance → **Policies**: a list and an editor: name, what for,
  which devices; rules, each with a title, a severity, why it matters, *one*
  check — a line is there · a line is not there · some line matches · no line
  matches · in every section like … these must (not) be there · in sections
  like … that contain … — and, if wanted, the lines that would put it right.
  Beside it *Try it*: a device's newest configuration or pasted text, answered
  as one types (`compliance.test`), with the lines that decided marked. A
  shipped policy is opened to read, with *Make my own copy*.
* **The score over time** (`compliance.runs`): a line above the findings, each
  run a point, a run that covered fewer devices marked. The findings are
  filtered by rule and by device and sort by their columns, so that "telnet is
  off on these 20, 17 could not be judged" is one filter and one *Download*.
* **A finding without a ready-made repair says so.** Ticking one shows nothing
  today, neither a button nor a word, and three findings in four have none
  (seen). The bar is there as soon as something is ticked: "Fix 1 of 2. One has
  no ready-made repair: write its lines yourself" [New change for this
  device].
* **Two devices side by side** (`config.compare`): *Compare with another
  device…* in History and in a device's menu: "Why does SW2 behave differently
  from SW1?" Names and addresses that must differ can be folded away: *Hide
  what is only the other's name or address*.
* **A hit leads to its line.** Config → Search finds lines, and opening a hit
  opens the newest text at its beginning (read, `NetworkSearch.tsx`). It opens
  at the line, marked, with *next* and *previous*, by key too. The hits have
  tick boxes: *New change…* and *Run commands…* for these devices,
  *Download* with what could not be searched.
* **A version opens on what it changed**, against the one before it, with
  *Whole text* beside it. Its numbers are lines added and lines removed; today
  they are the difference of the two lengths, so an edit in place reads "+0"
  (seen).
* **What should be there, for all devices.** *Intended* opens on one device
  and says of no other whether it has an intended configuration (read,
  `Intended.tsx`). Its first view is a list, judged by `config.drift {}`
  without a device (new) → `{rows: [{device_id, state: "same" | "differs" |
  "not_judged", added, removed, reason?}], without: n}`: worst first, each with
  *Draft a change* and *Open*, and under it "11 devices have none".
* **Taking configurations along**: *Download…* on a selection: one text, or a
  `.tar` with one file a device, made in the browser from `config.get`, hidden
  values unless asked for, which is audited per device. This works from a
  browser too; `config.export` writes into a folder of the machine Nocturne
  runs on and stays for scripts there.
* **Old versions** can be deleted (`config.delete`), never pinned ones, with
  what goes named first. *Pin…* asks for one line, why ("before the core
  swap"); today every pinned version carries the same sentence (read,
  `History.tsx`), and a list of five says nothing about any of them.
* **Back up every night**: one switch in Backups, "02:30 each night, 24
  devices" [Change…], which makes the schedule (`schedules.save`,
  `config.backup`) and says how the last night went.

Tests: `a_rule_is_tried_before_it_is_saved`,
`a_pattern_that_does_not_compile_is_named_at_its_field`,
`a_shipped_policy_is_copied_not_changed`,
`a_run_over_fewer_devices_is_marked`,
`one_rule_over_all_devices_is_one_filter`, `a_search_hit_opens_at_its_line`,
`a_version_opens_on_what_changed`,
`an_edit_in_place_counts_as_added_and_removed`,
`every_device_with_an_intent_is_judged_or_named`,
`two_devices_are_compared_without_their_own_names`,
`a_pinned_version_says_why`,
`a_tar_opens_in_any_program` (read back with a tar the tests have),
`one_switch_makes_the_nightly_backup`.

Being built: `cfg-versions`, `cfg-changed`, `cfg-rules`, `cfg-all` (part 13).

### 11.11 A copy of everything

**Missing** (read). Nocturne holds the inventory, every configuration it ever
saw, the incidents, the maps and the logins, and has no way to make a copy of
itself. About shows the folder and leaves the rest to the person. A copy of a
running database file is not a sound one, and one without `vault.key` has lost
every login.

`nocturne-app/src/backup.rs`, settings section `backup`:

| Method | Params → Result |
|---|---|
| `app.backup.create` | `{passphrase?, history?: true, sessions?: false}` → `{job_id}`; the job's result names the file |
| `app.backup.list` | `{}` → `[{name, bytes, created_at, app_version, schema, parts, checked_at?}]` |
| `app.backup.read` | `{name, offset}` → `{data, next_offset?, bytes}` in pieces of 1 MiB, for a browser |
| `app.backup.check` | `{name, passphrase?}` → `{job_id}`; reads all of it and says what is inside |
| `app.backup.delete` | `{name}` |
| `app.backup.add` | `{name, offset, data, last}` → `{bytes, backup?}`: a copy brought from another computer, in pieces of 1 MiB. The header is judged with the first piece, so a file that is no copy is refused at once and not after a gigabyte; one that stops halfway is removed. On the desktop `{path}` from the file dialog instead, for a local caller only |
| `app.restore.prepare` | `{name, passphrase}` → `{job_id}`; ready, and nothing changed yet |
| `app.restore.cancel` | `{}` |

* **One file**, `nocturne-<date>-<time>.nocturne-backup`, in
  `<data_dir>/backups`: a plain header (format 1, version, schema, when, the
  parts, the salt), then every part in sealed pieces of 1 MiB
  (XChaCha20-Poly1305, the key from the passphrase with Argon2id: both are in
  the tree for the vault). The number of a piece and whether it is the last
  are sealed with it, so a shortened or shuffled file is found out.
* **Parts**: the database, taken with `VACUUM INTO`; the vault's key as it is
  kept (with a master password it stays wrapped, and that password is still
  needed); pictures; the person's own device types; terminal logs when asked.
  Without `history` the samples are left out of the copy: a tenth of the size.
  Never in it: the server's token, its certificate and the log of the
  application. A feature that keeps files of its own under the data says so
  when it starts (`builder.keeps_files(folder, label, ticked)`): it is a part
  with its size, ticked or not, so that a copy never leaves out in silence
  what it could not hold. Films of cameras are not ticked, photographs are.
* **Made while everything runs.** The store has one connection behind a lock
  (`store.rs`), and `VACUUM INTO` on it would stop every poll and every screen
  for as long as it takes. The copy has a second connection of its own, which
  only reads: WAL lets it stand beside the writer. Without `history` the whole
  copy is made first, the samples are deleted in the copy, and it is made
  small. How much room that needs is looked at before: "a copy needs about 1.2
  GB on this disk, and 600 MB are free".
* **With a locked vault** a copy can be made with a typed passphrase, and the
  nightly one, whose passphrase is in the vault, cannot: it waits for the
  unlocking and raises its alert after a day.
* **The passphrase** is at least 12 characters. "Nobody can open this file
  without it, us included." It is required: a backup is every login of the
  network in one file.
* **By itself**: `backup: {every: "off" | "day" | "week", at: "03:10", keep:
  7}`, off until a person turns it on and gives the passphrase, which the
  vault keeps. A run that failed raises an alert (`alerts.raise`, by name). A
  folder other than the usual one is a start option of the server
  (`--backup-dir`) and a choice in the desktop; a caller from the network
  cannot name one.
* **Restoring** never happens under a running application. `prepare` checks
  the whole file, unpacks it beside the data and writes a mark; at the next
  start the data that is there moves to `before-restore-<date>` and the
  restored one takes its place, before anything opens: in `AppBuilder::new`,
  between the lock on the folder and `Store::open` (`app.rs`). What moves is a
  list, not the folder: `nocturne.db` with its `-wal` and `-shm`, `vault.key`,
  the pictures, the terminal logs when they are in the copy. What is not on it
  stays where it is: the token, the certificate, the copies themselves. A
  backup of a later schema is refused with the version it needs.
  `nocturne-server restore <file>` and `nocturne restore <file>` do the same
  from a terminal, where nothing of the application starts at all. And
  `nocturne-server --version` names the edition as `nocturne --version` does;
  today it prints the number alone (seen).

Settings → **Your data** (new, before About): where it is and how large, by
kind; *Make a copy now…*; the copies there are, with *Download*, *Check* and
*Delete*; the nightly copy; *Restore from a copy…*, which asks where it is —
one of these, or **a file on this computer** — and says in words what is
replaced and that Nocturne restarts; what happens when the passphrase or the
master password is forgotten: nothing can be done, say so here and not later.

**A new computer** is when most people restore anything. The first screen of
an empty installation has two doors (`FirstRun.tsx`: the demo network, add a
device) and gets a third: *Bring over a Nocturne you already had*: the file,
its passphrase, what is in it ("41 devices, 9,300 versions, from 24 December"),
[Bring it over].

And so that a person knows where a download went on the desktop: the shell
builds its window without a download handler, and nothing in Nocturne says
that a *Download* or an *Export* button did anything (read; what WebView2
shows by itself is to be looked at on Windows first).
`apps/desktop/src-tauri/src/download.rs`: `on_download` saves to the Downloads
folder under the name the page gave and tells the page the path: "Saved to
Downloads\\backup-2026-12-25.nocturne-backup" [Show it]. (By reading, macOS
saves nothing at all without such a handler: for later, with that system.)

Tests: `a_backup_restored_elsewhere_has_every_login`,
`a_backup_made_while_polling_is_sound`,
`a_folder_that_is_left_out_is_named_in_the_copy`,
`polls_and_a_change_go_on_while_a_backup_is_made`,
`a_new_installation_takes_in_a_copy_from_another`,
`a_file_that_is_no_copy_is_refused_with_its_first_piece`,
`too_little_room_is_said_before_the_copy_begins`,
`the_token_stays_where_it_is_when_a_copy_is_restored`,
`a_wrong_passphrase_opens_nothing_and_says_so`,
`a_file_cut_short_is_found_out`,
`restoring_moves_the_old_data_aside`,
`a_backup_of_a_newer_version_is_refused_with_its_number`,
`the_tokens_are_not_in_it`,
`the_server_says_which_edition_it_is`,
`a_night_that_failed_raises_an_alert`,
`a_caller_from_the_network_cannot_choose_the_folder`.

Built in: `backup`.

### 11.12 The terminal, and files on devices

The file panel of the terminal lists a device's files, opens folders and moves
files to and from *the machine Nocturne runs on*. From a browser that is no
use: `sftp.download` and `.upload` need local access. Making a folder,
renaming, deleting, looking into a text file and changing it exist in the
engine and are not in the panel (read).

* `sftp.read {sftp_id, path, offset}` → `{data, next_offset?, bytes}` and
  `sftp.write {sftp_id, path, offset, data, last}`, in pieces of 256 KiB, at
  most 512 MiB a file: with them the panel downloads and uploads through the
  browser, with progress and *Stop*, wherever it runs. An upload is written
  under a temporary name and renamed at the end; one that stops halfway is
  removed. Audited with name and size.
* The panel: *Upload*, *Download*, *New folder*, *Rename* (`F2`), *Delete…*
  (names what goes; a folder only when empty), *Open as text* (up to 1 MiB:
  read, and *Edit* and *Save*, which first checks that nobody changed the file
  since). The size and SHA-256 of an uploaded file beside it, worked out by
  the engine from what it wrote, to compare with the maker's.
* **Send break** in the terminal's menu for serial sessions
  (`terminal.send_break`), which password recovery needs.

**Many sessions at once** (read, `pages/terminal`):

* A tab's menu: *A second session to it*, *Rename…*, *Close*, *Close the
  others*, *Close all*. Closing twenty sessions asks twenty times today; it is
  one question with their number, and the names of those in which something is
  running.
* Keys: `Ctrl+Shift+←/→` the tab before and after, `Alt+←/→/↑/↓` the pane
  beside, `Ctrl` with `+`, `-` and `0` the size of the letters, remembered in
  this browser (it is 13 today, for everybody). All of them are in the list
  under `?`; whatever is not a key of Nocturne goes to the device.
* A tab keeps the end of a name that does not fit ("…BldB-SW07"), because the
  beginning is what twenty tabs have in common.
* **Serial**: the speed is asked for, 9,600 filled in, with 19,200, 38,400,
  57,600 and 115,200 to choose from, and remembered for the port. Today
  *Quick connect* sends none, so a device that speaks 115,200 shows signs
  nobody can read. Data bits, parity, stop bits and flow control are under
  *More*.
* **One line into many**: the drawer for snippets has a list of the open
  sessions with ticks; it takes a typed line as well, *Send this line to these
  6* (`terminal.input_many`, any number), and beside each name the last line
  it printed. What *Broadcast* does stays with four panes.

**Repaired first** (all seen):

* The *Paste* button gives the keyboard back to the terminal once its sheet
  has closed. Today it keeps it, and the first blank or `Enter` of the next
  command pastes the whole configuration a second time
  (`terminal/index.tsx`, `design/overlay/focus.ts`).
* In the list of devices `↓` and `↑` move a mark and `Enter` opens it, or goes
  to its open session; typed letters filter, and `Enter` then takes the first.
  Today it takes Tab, Tab, Enter.
* A double click opens one session. Today it opens two, with two logins on the
  router: the second click counts, and so does a click while the device is
  still being reached.
* **A login nobody answered** says how long it waited. Today it names the
  limit, "no response for 25s" after 17 (seen; `session.rs` of the drivers).
  Why so many small switches gave no answer over Telnet at all is repaired
  meanwhile: a line went out with a bare LF, which they do not take for
  *Enter*, and goes out with CR LF now (`encode_typed` in the transport).

Tests: `a_blank_after_a_paste_goes_to_the_device`,
`a_name_and_enter_open_a_session`, `a_double_click_opens_one_session`,
`a_login_nobody_answers_says_how_long_it_waited`,
`a_line_goes_to_six_sessions_at_once`,
`a_file_goes_through_the_browser_and_arrives_whole`,
`an_upload_that_stops_leaves_nothing_behind`,
`a_text_file_changed_meanwhile_is_not_overwritten`,
`twenty_sessions_are_closed_with_one_question`,
`a_console_at_115200_can_be_read`.

Built in: `terminal` *Repaired first*; `transfers` the rest.

### 11.13 Small things, each with its place

| | Where | What, and why | Built in |
|---|---|---|---|
| 1 | Alerts | Operations' empty page says "Open one … from an alert, on the Monitoring screen"; an alert has no such button (seen). *Open an incident…* and *Add to an incident…* in its drawer (`incidents.create`, `.link`) | `parents` |
| 2 | Alerts | An alert raised by an insight, a detection or a log rule says who raised it and leads nowhere (seen). `alerts.raise` and `Alert` gain `about: {kind, id}` — `finding`, `detection`, `log_rule`, and from here on `change` and `backup`, which also names the version before and the session (10n) —; the drawer shows *Open the finding* and so on. `?alert=<id>` in every place that names one: a finding, an incident (which prints its id today) | `parents`; each raiser passes it |
| 3 | IPAM | A /30 between two routers and a loopback /32 are "100 %" in red (seen). A block of four addresses or fewer is meant to be full: neutral | being built: `ipam-true` |
| 4 | IPAM | `next_address` writes a time as thirteen digits, a disagreement about a device carries ids, two syncs at once make one block twice (read, `addresses.rs`, `sync.rs`): the time in words, names beside ids, one sync at a time | being built: `ipam-true` |
| 5 | Overview | "Needs attention" can show one alert only: `alerts.summary` answers one (`newest: Option<Alert>`, read and seen). It answers `worst: [Alert]` as well, five of those nobody has, by severity and then the oldest, and how many there are: `untaken`, `taken`, `snoozed`, `muted` (`alerts.list {state}` takes the same four words, so a number and the list behind it cannot differ). The tile of the overview, the number in the menu, the status bar and the first filter of Alerts all read `untaken`: "29 nobody has · 27 taken · 1 not now". Only an alert that says so takes the place of a dead device's own row (seen: another one about it did, and the device was in no list) | being built with what `alerts.list` answers: `desk-figures`; the answer and the filter `who-has-it`; the number in the menu `shell` |
| 6 | Overview | The map in small at the bottom, specified and missing: the wall's `map` tile | `wall` |
| 7 | Automation | A run over fifty devices shows nothing until the last one is done. `runner.device {run_id, result}` as each finishes, and `runner.get` holds what there is | `follow-ups-2` |
| 8 | Logs | An hour without lines and an hour in which the receiver was off look the same. The engine keeps when each receiver listened; `logs.histogram` says so for each bucket | `follow-ups-1` |
| 9 | Logs | *Around this line* (`logs.around`), *Who says most* (`logs.top`), *Bursts* (`logs.bursts`): three methods no screen calls | `follow-ups-1` |
| 10 | Incidents | *I'll take it*, in the list and on the page. The page can give an incident to somebody (`incidents.update {assignee}`); the list has the column "Who" and no way to fill it | being built: `desk-incidents` |
| 11 | Header | The search box never gets narrower: its rule names a container nothing declares (`Header.module.css`) | `finding` |
| 12 | Everywhere | *Ask the assistant* beside a device, an alert, a finding, a failed change and a piece of a configuration, specified and only in the terminal: `app/askAssistant.ts`, moved from there | `finding` |
| 13 | Maps, Lab | `design/Viewport` fits before there is anything to fit; both pages repair it by hand: `fitKey` | `maps` |
| 14 | Links | *Open the change* beside what led to one: a finding (`FindingDrawer`, `FindingCard`) and a run (`Tasks`) end in the words "a change was drafted", as Templates already does it; and the titles of things where an id stands | `follow-ups-2`, `routines` |
| 15 | Insights | *Save it…* beside a finding about unsaved lines (part 9) | `follow-ups-2` |
| 16 | Changes | *Cancel* and *Delete* for several at once, in the list | `changes` |
| 17 | Monitoring | Its forms think in the machine's units. "5 min" and "100 Mb/s" can be typed where seconds and bits per second are asked for; a rule, a window and a check can be duplicated; the empty page of Health has its button; *Open the device* on the strip opens that device and not the list (read, `StatusStrip.tsx`) | the form of a window `pieces`, of a rule and a check `services`; Health and the strip `monitor-says` |
| 18 | Automation | *Run…* on a playbook and *Draft a change…* on a template take the stored text while the editor shows another (read). As long as something is unsaved the buttons are *Save and run…* and *Save and draft…* | `routines` |
| 19 | Automation | *Again for the 6 that did not answer* beside *Run again*, which keeps how the answers were to be read (`parse`: dropped today, read, `RunView.tsx`) | `follow-ups-2` |
| 20 | Tools | Ping takes several names, sixteen at most, and runs until it is stopped (`count: 0`, which no screen sends): a line for each with the last answer, lowest, average, highest and lost, and a strip of the last sixty; a job for each, one [Stop] for all | `tools` |
| 21 | IPAM | The form of an address takes the device from a list; *Ping it* stands beside an address; *Reserve…* asks how many and takes them side by side; a copied row holds the device's name | being built: `ipam-true` |
| 22 | Discovery | Another *Look for new devices every night* is one tick away from a scan (`schedules.save`, `discovery.scan`) | `last`, with that screen's builder |
| 23 | Accessibility | A test that goes over every screen with axe-core's rules in both themes, and one with the keyboard only | `last` |
| 24 | Tools | *Trace the way* from a device lists bare addresses, although each belongs to a known one (seen): the name beside each, all in one call (`locate.hosts`, `ipam.names`, where the build has them) | `tools` |
| 25 | Logs | The lines of a device that was deleted stand under its id, `ncyyupblz5xr…` (seen: `LinesPane.tsx`, `DetectionsPane.tsx`, `ReceiversPane.tsx`): "a deleted device", and the address they came from | `follow-ups-1` |
| 26 | Map | Two things that say the same name are one (read: `data.rs`, `unmanaged_identity`): sixty new cameras that all call themselves `IPC`, or two small switches called `Switch`, are one box with sixty cables. The number each of them says as well (its chassis, by LLDP) is thrown away where there is a name. `Neighbor` gains `chassis`, filled from the command line and over SNMP; a thing nobody knows is told apart by it first and by its name after; where a name comes twice its last digits stand beside it. A place somebody gave it on the map under the old key goes to the one that answers to that name, if it is one | the field and its readers `base`; the map `maps` |
| 27 | Monitoring, Discovery | On Windows every echo is a program (`ping.exe`): no socket for echoes is open to a program without an administrator's rights (read: `ping/system.rs`). Three a minute for every device: 240 devices start twelve programs a second, all day, and a search looks at 32 addresses at a time, however many it was told. Windows has a call for it that asks for no rights (`IcmpSendEcho2Ex`), and `winping-rs` =0.11.0 wraps it (MIT or Apache-2.0, needs only `windows-sys`; `ping-async` was read and is not enough, `spec-netprobe.md` says why). On Windows the call comes first, a raw socket second, and the program stays as the last way; size, waiting time and "not reachable, says 10.0.0.1" mean the same in all three | `echo` |

**The 81 methods no screen calls.** Discovery's ten have a screen on its way.
Fifty-eight get one here: `checks.*` (1); `monitor.qos` (10e); `vault.unlock`,
`hostkeys.trust`, `jobs.clear` (11.1, 11.2); `search.query` (11.4);
`settings.all`, `keys.generate`, `logs.clear` (11.5); `changes.update` (9);
`topology.changes` (3); nineteen of `labs.*` (11.8); `design.*` (11.9);
`config.compare`, `.delete`, `compliance.policies.*` (11.10); `sftp.*` and
`terminal.send_break` (11.12); `logs.around`, `.bursts`, `.top` (above). The
rest needs none: `alerts.clear`, `changes.assistant_apply`, `labs.links`,
`monitor.ifindex`, `config.latest` and `devices.exec` are called by other
features, the assistant or scripts; `incidents.assign` does what
`incidents.update` does for the page; and `alerts.get`, `ipam.address.get`,
`playbooks.get`, `tasks.get`, `templates.get` and `triggers.get` answer for
one row of a list that a screen already has.

**What no screen sends.** The same comparison the other way round, by a script
over the calls of the screens and the parameters the engine reads: a method
can have a screen and still keep something from the person. The SNMP login of
a device (11.3) was the worst of them. The others that matter:

| Method | Never sent | What it would be for | Built in |
|---|---|---|---|
| `reports.generate`, `.save` | `filter`, `utc_offset_minutes` | a report about one building, one role, some devices; its times on the reader's clock | being built: `desk-figures` |
| `handover.export`, `incidents.export` | `utc_offset_minutes` | the engine's comment says that the page sends the browser's; it does not, and a document from a server in another zone carries that zone's times | being built: `desk-handover` |
| `changes.rollback` | `device_ids` | one of ten devices taken back (part 9) | `changes` |
| `changes.list` | `cursor`, `device_id`, `origin` | older ones; one device's; what the assistant drafted | `changes` |
| `runner.runs` | `kind`, `task_id` | the history of one task, found today among the newest runs only | `routines` |
| `runner.compare` | `ignore` | lines that always differ, such as an uptime | `follow-ups-2` |
| `ansible.run` | `extra_args` | tags, a start at a task | `routines` |
| a playbook | `vars` | its variables, asked for before it starts | `routines` |
| `labs.node.update`, `.add`, `labs.connectivity` | `host`; `name`; `nodes` | 11.8; the test between some nodes of a large lab | being built: `lab-files` |
| `ipam.next_address` | `skip_first` | "not among the first ten" | being built: `ipam-true` |
| `ai.providers.save` | `max_output_tokens` | a model that breaks off in the middle of an answer | `settings` |
| `probe.history.delete`, `terminal.snippets.delete` | `ids` | several at once | `snmp-tool`, `transfers` |
| `isp.invoice.run`, `.draft` | `customer_ids`; `allow_empty` | the bill of one customer | the ISP edition's own plan |
| lists of eight screens | `cursor`, `before_id` | 11.7, *A list that was cut* | each screen's |

The rest is for the assistant, for scripts and for features calling each other
(`created_by`, `origin`, `author`, `task_id`, `dedup_key`, `dry_run` and their
like). A script beside the one of 10d compares the parameters in `api/types`
with what the calls send; what needs no screen stands in its list with the
reason, and a new one that is in neither fails the test. Where a call hands on
an object the script cannot look into, it says so and counts it as not judged.

Tests: `the_five_worst_alerts_are_on_the_overview`,
`what_somebody_has_steps_back_everywhere_by_the_same_number`,
`an_incident_is_taken_from_the_list`,
`five_minutes_can_be_typed_as_five_minutes`,
`what_runs_is_what_is_on_the_screen`,
`a_run_is_repeated_for_those_that_did_not_answer`,
`ten_addresses_are_watched_in_one_window`,
`a_report_for_one_building_names_only_its_devices`,
`a_document_carries_the_readers_times` (server and browser two hours apart),
`every_parameter_is_sent_or_has_a_reason`,
`sixty_things_with_one_name_are_sixty_things`,
`a_place_on_the_map_is_kept_when_its_key_changes`; on Windows
`an_echo_starts_no_program`, `an_address_nobody_has_is_silent_after_its_time`,
`two_hundred_echoes_are_out_at_once`, and in the report the processor time of
a minute with 240 addresses, before and after.

### 11.14 The rest of a year's work

A last pass, by task and not by screen: what a person who runs a network does
in a day, a week, a quarter and a year, and where each of it is done here. All
of it was found by reading. Racks, cameras, radio links and people bring their
own; this is what is left.

#### Which devices it covers

Quiet windows, alert rules, readings (part 6), checks found in one go and
compliance policies are each for *some* devices, and each asks with empty
boxes for sites, roles and tags. Nobody is told which there are; a word that
fits nothing is saved without a word; devices cannot be picked by name. One of
these forms does harm: a window for two devices by name (*Quiet for…*, 11.3)
is saved without them, because `MaintenanceDrawer.tsx` sends sites, roles and
tags only, and a scope that names nothing covers everything. Whoever moves its
end by an hour silences the whole network.

* **One piece, `app/ScopeForm`**, for all of them: *Every device*, or *Only
  these*: sites, roles and tags, with the values in use to choose from and how
  many devices each has, and devices by name. It shows what a feature knows (a
  policy has device types, and no names). Under it, while one types, what
  comes out: "Covers 12 devices" [Show them]; the name, where it is one;
  "Covers no device: nothing has the role `acces`", in amber; and in a window
  over everything "This silences all 36 devices".
* `monitor.scope {scope, for: "rule" | "window"}` → `{count, devices: [{id,
  name}], everything}`, twenty by name. It is the same function that judges
  later (`scope.rs`): a rule leaves the devices of labs out unless it says
  otherwise, a window does not. Policies ask `compliance.policies.scope
  {scope}`, which answers the same from theirs.
* `maintenance.save` and `alerts.rules.save`, for a record that exists: a
  `scope` that was not sent stays as it is, and so does each field of it. An
  empty list says "any".
* **Labs.** The table of rules says "Every device" of rules that leave labs
  out, and whoever tries Nocturne on the demo network waits for an alert that
  cannot come (seen). It says "Every device but those in labs". Rules → *Judge
  lab devices too…* ticks it in all built-in rules at once, and while a lab
  runs the empty page of Alerts says so: "The rules leave the devices of labs
  out" [Judge them too]. Whether people get messages about them is the setting
  of 11.5, and the drawer of such an alert says it: "Nobody was told: messages
  about labs are off" [Switch them on].
* **Windows that come again**: every day, on chosen weekdays, every month on
  the same day or on the same weekday ("the second Tuesday"). `Recurrence`
  gains `daily`, `weekdays {days: [1..7]}`, `monthly` and `monthly_weekday`
  beside `weekly`. All are counted on the clock of the machine: today a week
  is 604,800 seconds, and a window at 22:00 moves by an hour when the clocks
  change (read, `maintenance.rs`). A month without that day is left out.

Tests: `a_window_for_one_device_stays_for_one_when_its_end_is_moved`,
`a_scope_that_covers_nothing_says_so`,
`a_window_over_everything_says_how_many_it_silences`,
`what_the_form_counts_is_what_the_rule_judges`,
`a_rule_that_leaves_labs_out_says_so`,
`the_second_tuesday_is_the_second_tuesday`,
`a_window_at_ten_stays_at_ten_when_the_clocks_change`.

Built in: the method and the windows `base`, the piece and the form of a
window `pieces`, the words about labs `who-has-it`; for policies the method
`twins`, which has that crate open, and the form `addresses`.

#### One port, changed

The commonest change there is, another VLAN on one port, takes a page, a
device, an empty box and the command line by heart. Ready-made changes exist
(*Access port*, *Trunk port*, *Disable an unused port* and others), and *From
a template* in a new change has never worked: it calls `templates.render` with
`{id, variables}`, the method reads `{template_id, vars}`, and the answer, one
row per device, is a shape the screen cannot read either
(`TemplatePicker.tsx`). Of the 284 calls whose parameters a script could
compare with the engine's fields it is the only one that does not fit.

* **A port has a menu, as a device has.** `portActions` in `offers.ts`, drawn
  by `app/PortMenu`: in Monitoring → Interfaces, on the page of a device, on
  the map, and in a cabinet when racks come. *Change this port…* · *Chart it* ·
  *Tell me when it goes down…* (a rule, filled in) · *What is on it* (its
  addresses from the MAC table) · *Copy link*.
* *Change this port…* lists the ready-made changes for this type of device
  that ask for exactly one port (one variable of the kind `interface`), the
  last used first. One of them opens as its own form: the port filled in,
  beside each field what the port has now where that was read (VLAN, mode,
  description), and **Plan**, which makes the change (`templates.apply`) and
  opens it.
* *From a template* in a new change is the same list without a port, and the
  same form. The form exists on the Templates page
  (`automation/Variables.tsx`); it moves to `app/TemplateForm`. An `interface`
  is chosen from the ports of the device and a `vlan` from its VLANs with
  their names; both may be typed.

* **Ready-made changes that were missing**, as data, for IOS and where it can
  be said for certain for RouterOS:

  | | What it is careful about |
  |---|---|
  | *Guest port* | asks for its end (below); the description it writes names the day |
  | *Shut a customer's port* · *Open it again* | the description, which is the customer's name, stays (*Disable an unused port* writes over it) |
  | *Set the speed of a port* | the policy that is on it goes in the same change: a port holds one |
  | *Open a disabled port* | says what had closed it, where the log knows |
  | *Always give it this address* | a reservation in the device's DHCP server for the MAC on this port |
  | *Mirror a port* | source, target, number of the session; refuses an uplink as target, ends by itself, and says that it copies other people's traffic |

* **A template with an end.** `ends: "required" | "offered"` in a template
  puts *Until when* into its form. The lines have it as `{{ until }}`, a day
  in words, and the change keeps it (`templates.apply {until?}`,
  `changes.create {back_at?}`), so that the dialog of *Apply* is filled in
  with it. It is a proposal: what counts is what is sent with `changes.apply`
  (part 9).
* The address of a new change carries a template and its values
  (`/changes/new?template=&device=&port=&v.speed=`), so another page can lead
  to it without knowing a line of anybody's syntax. The page of a customer in
  the ISP edition draws `app/PortMenu` for his port and hands over the speed
  he pays for. A template that asks for a subscriber's address is offered for
  a port as well.

Tests: `only_changes_for_this_type_of_device_are_offered_for_its_port`,
`the_end_of_a_guest_port_is_asked_for_and_filled_in_when_it_is_applied`,
`shutting_a_customers_port_keeps_his_name_on_it`,
`a_new_speed_takes_the_old_policy_off_in_one_change`,
`a_guest_port_closes_itself`,
`a_template_in_a_new_change_asks_for_its_own_values`,
`every_parameter_a_screen_sends_is_one_the_engine_reads` (over the sources of
both sides). End to end: a port in the lab becomes an access port in VLAN 20
from the table of interfaces, without a line typed.

Built in: the menu and the form `pieces`, the changes offered for a port and
the address of a new change `changes`, the ready-made ones `templates`, but
`ends` with the two that have an end `routines`, once `changes` can take a
change back at its hour; the tables that show the menu `qos` and `devices`.

#### Reports that arrive

A schedule offers `reports.generate`, and nobody keeps what it answers: the
report of every Monday exists nowhere (`schedules.rs`).

| Method | Params → Result |
|---|---|
| `reports.send` | `{kind, period: "yesterday"\|"last_7_days"\|"last_week"\|"last_month", filter?, format?: "html", title?, keep?: 12, channels?: [id]}` → `{report_id?, sent: [{channel_id, name, ok, error?}]}` |
| `notify.send` | `{channel_ids, title, text, attachment?: {name, media_type, content}}` → `{sent: [..]}` |

* A period is made of whole days on the clock of the machine Nocturne runs on,
  as schedules are; a week begins on Monday.
* `keep` is how many of this title are kept, 0 to 366; the oldest goes when
  one too many is there. Neither kept nor sent is refused (`channels`): "keep
  the report, send it, or both".
* An e-mail carries the report as a file, up to 1 MiB; a chat and a webhook
  get its title, its header facts and where it is kept. A larger one is kept
  whatever `keep` says, and the e-mail says where.
* A channel that fails is named in the answer and in the schedule's last
  result; the others still get it.
* `notify.send` is for other features: audited with title and channels, not
  with the text.
* **A report of another feature**, the cameras' page for Monday or the book of
  a building, needs no page of its own. Whatever feature answers
  `<feature>.reports` → `{kinds: [{id, title, description, period}]}` has its
  kinds in `reports.kinds`; one of them is made by `<feature>.report {id,
  since, until, filter?, utc_offset_minutes?}` → the document as data (title,
  facts, sections with their tables, what is missing), and drawn, kept and
  sent here like the seven there are.

Operations → Reports gains *Send this regularly…*: every day, a day of the
week or the first of the month, and at what time; to whom; as what; how many
to keep. It makes a schedule of `reports.send`, and the page lists them:
"Availability, Mondays 07:00 to NOC mail, sent today" [Change…] [Send now]
[Stop]. A schedule of `reports.generate` that is there already says "Its
report is kept nowhere" [Keep and send it…].

Tests: `yesterday_is_yesterday_and_nothing_else`,
`a_report_neither_kept_nor_sent_is_refused`,
`a_report_arrives_as_a_file_in_the_mail`,
`a_channel_that_fails_is_named_and_the_others_get_it`,
`the_thirteenth_report_takes_the_first_away`,
`a_report_of_another_feature_is_listed_kept_and_sent`.

Built in: `routines`.

#### Schedules and triggers in words

What a schedule does is picked as `compliance.run — check compliance`, and
everything but a saved task is set in one line of JSON; an interval is typed
in seconds; the event of a trigger is a topic's name and its condition a JSON
object of pointers. And the event a new trigger is set to, `alerts.raised`, is
sent by nothing in Nocturne: such a trigger never runs, and nothing says so.
Two screens and a specification count on that event as well.

* The monitor sends `alerts.raised`, with the alert as its payload, when a
  firing notice goes out (`publish` with `Stage::Firing`) and at no other
  moment: what is muted, snoozed or behind an outage sets off nothing.
* `match_payload` takes a list for "one of these" (`{"/severity": ["critical",
  "high"]}`). `pass_device` finds every device an event names: at
  `/device_id`, `/device/id`, `/alert/device_id`, `/hit/device_id`,
  `/host/device_id` and in `/devices/*/device_id`. Today an alert that changed
  and a change that failed hand on none.
* A trigger counts since Nocturne started: `seen`, `matched`, `last_seen_at`.
  The list says "1,204 seen, 3 matched, ran twice", or "nothing like this has
  happened since Nocturne started".
* The form asks in words. *When*: every 15 minutes · every day at · on these
  days at · a cron line; under it the next three times (`schedules.preview`).
  *When this happens*: an alert is raised (at least how severe, which rule,
  which devices) · a configuration changed · a change failed or was undone · a
  device was found · a detection · another event (topic and JSON). *Do this*:
  a form for each action — devices picked or by a filter, what to collect,
  which policies, which networks to scan, commands one to a line, a report as
  above, a playbook with a field for each of its own `vars`.
* **As JSON** shows what will be stored and takes changes to it. A value no
  field shows is kept, and said: "also set: `retries`".

Tests: `an_alert_people_were_told_of_sets_off_a_trigger`,
`an_alert_behind_an_outage_sets_off_none`,
`a_condition_may_name_several_values`,
`a_change_hands_on_all_its_devices`,
`a_trigger_that_never_saw_its_event_says_so`,
`what_the_form_stores_is_what_the_json_shows`,
`a_value_no_field_shows_is_kept`.

Built in: the event `parents`, the rest `routines`.

#### Several at once, and quiet for everything

After the power was out in one building there are forty alerts, and each is
acknowledged by itself; findings are dismissed one by one. `alerts.ack`,
`alerts.snooze`, `alerts.resolve` and `insights.dismiss` take `ids` (500 at
most) in place of `id` and answer `{done: [id], skipped: [{id, why}]}`, with
one entry in the audit trail: how many, and the first ten names. Both tables
get tick boxes and the bar Devices has (`Space`, `Shift+↓`, `Ctrl+A`). In
Changes, *Cancel* and *Delete* work on several. *Approve* never does: an
approval is for one plan that somebody read.

*Quiet…* beside the filters of Alerts quietens everything: 30 minutes, 2
hours, until 06:00, and why. It is a maintenance window over every device,
which `maintenance.save` allows (an empty scope) and no button offers. While
it runs, a band on every page of Monitoring says "Nobody is told of anything
until 14:00: core switch replaced" [End it now].

**A window while it runs.** Seen: the contractor began early and was not done
at the end. Moving either end took a double click at the bottom of *Rules* and
a typed date; nothing warned; at 04:36:00 the band vanished and eleven devices
became eleven alarms, and the next window's end sent 36 messages in two
seconds, ten of them about links that had been up for ten minutes.

* The band stands on every page of Monitoring and on the overview for every
  window that is open, with its name, how many of its devices do not answer,
  when it ends, and its note: "Building B: CampusFibre · 11 of 11 do not
  answer · until 04:36 · Call CampusFibre, 555 0199". Its buttons: [30 min
  longer] [1 h longer] [End it now]. From an hour before a window begins:
  [Start it now]. Ten minutes before the end, while a covered device does not
  answer, the band turns amber and is on every page.
* `maintenance.save {id, starts_at?, ends_at?}` changes only what it is given
  (today a save writes the window anew, which is how its devices got lost).
  The window keeps `agreed_ends_at` from its first save: "agreed until 04:36,
  open until 05:09" in the list of windows, in the incident and in the
  handover, which reads it (being built, `desk-handover`).
* **When it ends**, nothing is announced that is no longer true: before a held
  alert is sent, what it says is looked at once more, and one that does not
  hold is closed without a word. If devices of the window are still silent,
  they are one alert: "The planned work *CampusFibre* is over since 04:36, and
  11 devices do not answer", high, or critical where one of them would be;
  their own stand behind it (part 2), and it ends when the last has answered
  or a window covers them again.
* The note of an open window also stands on the page of a device it covers and
  in the drawer of its alerts.

**Whom to call.** Part 5's *Somebody has it already* answers who works on it;
this is whom to telephone. The drawer of an alert, the page of a device and
the card on the map show *Call*: the people to call that hold for the device's
place (`places.get`, by name: they hold downward, `spec-physical.md`), the
name and telephone of the provider's circuit where the way leads out, and
under them the notes of Operations that name the device (`notes.list
{device_id}`). There is one list of people, that of the plan for places; until
it is built the notes stand alone. [I called…] takes one line and writes it
into the shift log (`ops.log.add {text, called, device_id, alert_id}`, being
built with `desk-handover`).

Tests: `the_band_of_a_window_says_how_many_are_silent_and_whom_to_call`,
`half_an_hour_longer_keeps_the_agreed_end_and_the_devices`,
`the_end_of_a_window_announces_nothing_that_is_no_longer_true`,
`eleven_silent_devices_at_the_end_of_a_window_are_one_alert`,
`whom_to_call_stands_on_the_alert`,
`a_call_is_a_line_of_the_shift_log`,
`forty_alerts_are_acknowledged_with_one_entry_in_the_trail`,
`one_that_was_resolved_meanwhile_is_skipped_and_named`,
`changes_are_never_approved_by_the_dozen`,
`quiet_for_everything_ends_by_itself`.

Built in: `notices` several at once, *Quiet…*, and that a held alert is looked
at again before it is sent; the window, its band and what is one alert at its
end `planned-work`; *Call* `who-has-it`, on a device's page `devices`, on the
map `maps`; the findings `follow-ups-2`, the changes `changes`.

#### A question only where something can be lost

*Poll now*, *Back up*, a run over devices, *Run again* and a saved task each
ask "… now?" before they read anything (read: `monitoring/data.ts`,
`config/index.tsx`, `RunTab.tsx`, `RunView.tsx`, `Tasks.tsx`). People learn to
press the button of a question without reading it, and one day it is the one
that mattered. What only reads starts at once and shows itself as a job with
[Stop]; from twenty devices on it asks, with their number. What can change
something always asks, and says what.

Test: `reading_ten_devices_asks_nothing_and_changing_one_asks`.

Built in: each with its page: `parents`, `devices`, `follow-ups-2`,
`routines`; in Config, which is being built, with `addresses`.

#### What to do when this fires

Whoever gets an alert at night did not write the rule. `AlertRule` gains
`what_to_do: Option<String>`, 4,000 characters: lines, lists, `code`, and
addresses that open. It stands under the title in the alert's drawer, in the
e-mail and in the webhook's JSON; a chat gets its first 300 characters. The
built-in rules come with a few sentences each ("Is the far end down as well?
Then it is the cable, or its power. If not, look at the errors of this port in
Interfaces."). `None` is the text that came with the rule, an empty one shows
nothing. The editor's field says that a password belongs in the vault.

Tests: `an_alert_says_what_to_do_in_every_channel`,
`a_persons_text_takes_the_place_of_the_one_that_came_with_the_rule`,
`a_rule_edited_before_this_keeps_what_was_edited`.

Built in: `notices`; that a rule can be saved with it `parents`.

#### Numbers beside a chart, and its peaks

A chart is a line, and the figures a person has to write down are guessed from
it. It hides something as well: a point of a long range stands for five
minutes to hours, the store keeps the lowest, the average and the highest of
each, and `metrics.query` answers averages only. A link that was full for five
minutes every morning is a flat 8 % over a month.

* `MetricSeries` gains `highs: [f64]`, the highest of each point, as long as
  `points`; the chart draws it as a thin second line where a point covers more
  than one sample, and its tooltip names both.
* `stats: true` in `metrics.query` and `.query_many` adds `stats: {now?, avg,
  highest: {value, at}, p95?, moved_bytes?, measured_pct, from: "raw"|"5m"|
  "1h"}`, worked out by the engine from the finest samples there are, however
  few points were asked for. `p95` is of five-minute averages, as carriers
  bill, and absent where only hourly ones are kept; `moved_bytes` is for
  series in bit/s, and a gap adds nothing to it.
* Under every chart: now, average, highest and when, 95 %, and for traffic how
  much was moved; "measured 92 % of the time" when it was not all of it. *Last
  month* and *This month* join the ranges.
* **The settings tell the truth.** `retention_days_raw` says 7 and the store
  keeps two days whatever it says, five-minute averages thirty, hourly ones
  400 (`store.rs`); the settings can only ask for less. `samples_maintain`
  takes the three from the settings: raw 1 to 14 days (2), five-minute 7 to
  400 (30, a new key `retention_days_fine`), hourly 30 to 1,830 (365). The
  screen says how much room that takes here, from the series there are.

Tests: `a_peak_of_five_minutes_is_seen_in_a_chart_of_a_month`,
`a_percentile_is_not_made_of_hourly_averages`,
`a_gap_moves_no_bytes`, `what_the_settings_say_is_what_is_kept`.

Built in: `readings`.

#### How long it was up

A device's page says nothing of how reliable it was. `reports.availability
{device_id}` → `{periods: [{days: 1|7|30, up_pct?, coverage_pct, outages,
longest_ms?, down_ms}]}`, from the code of the availability report
(`reach.rs`) and by its rule: measured for less than half of the time, it gives
no figure. *Summary* shows "30 days: 99.94 %, two outages, the longest 14 min",
which opens the alerts of that time.

Test: `a_device_measured_for_a_third_of_the_month_gets_no_percentage`.

Built in: `devices`.

#### Loops and broadcasts

A loop takes a flat network down in seconds, and Nocturne does not count
broadcasts, although it knows the names of the counters (`oids.rs`). Two
metrics, `if.in_bcast_pps` and `if.out_bcast_pps` (`ifHCInBroadcastPkts`,
`ifHCOutBroadcastPkts`): two more columns in a poll over SNMP, not recorded
where a device does not count them. A built-in rule, *Broadcast storm*: more
than 2,000 a second on a port for two minutes, `high`, over below 500; its
*What to do*: "The ports that rise together are the ends of the loop. Shut one
of them first." Interfaces gets the column *Broadcasts/s*, off at first.

Tests: `a_storm_is_told_once_for_each_port`,
`a_port_that_does_not_count_broadcasts_shows_a_dash`.

Built in: `readings`.

#### Who hands out addresses

A small router plugged in the wrong way round answers every new computer
faster than the real server does. Nothing here would notice.

* **A check** (with part 4), set on the device that is meant to hand them out:
  `CheckSpec::Dhcp { interface: Option<String>, also: Vec<IpAddr> }` sends one
  `DISCOVER` from a made-up MAC address and collects every `OFFER` until its
  time is over. It never asks for an address (no `REQUEST`), so none is taken.
  Up: an offer from one of the device's addresses, or from one in `also`, and
  from nobody else. Warning, code `stranger`: "192.0.2.77 (Example Networks)
  hands out addresses too, and is not meant to". Down: no offer from those that
  are. It can only look into the network Nocturne's own machine is in, or the
  one behind the `interface` of that machine it is given, and its form says so.
  Answers come to port 68; where Nocturne may not use that, `cannot_run` with
  the words `ProbeError` has for a port below 1024.
* **A tool**: *Who hands out addresses here*, `probe.dhcp {interface?, wait_s?:
  5}` → `{offers: [{server, mac?, vendor?, address, mask, router?, dns,
  lease_s, domain?}]}`.
* **Leases**: a kind of collected data, `leases`: `Lease {address, mac, name?,
  state: active|offered|reserved|expired, expires_at?, interface?, pool?}`,
  read from IOS (`show ip dhcp binding`, which the simulator answers too) and
  RouterOS (`/ip dhcp-server lease`), whose tables Nocturne can parse already.
  IPAM shows who has an
  address until when. The name a machine gave its server names an address
  nobody wrote down (source `lease`); a name a person wrote stays. An address
  with an active lease is in use though it does not answer.

Tests: `asking_takes_no_address`,
`a_second_server_is_a_warning_with_its_address_and_maker`,
`a_lease_names_an_address_nobody_wrote_down`,
`a_written_name_is_not_replaced_by_a_lease`,
`an_expired_lease_is_not_in_use`; in the lab, the leases of a simulated router
appear in IPAM.

Built in: the check `kinds`, the tool `tools`, the leases `leases`.

#### How fast it really is

`probe.throughput {host, port?: 5201, seconds?: 10, direction?: "to"|"from",
streams?: 4, udp_mbps?}` → `{job_id}`, with a value a second and at the end
`{mbps, bytes, retransmits?, loss_pct?, jitter_ms?}`. It speaks the protocol of
iperf3, so the other end is any machine that has it, or another Nocturne:
`throughput.start {port?, minutes?: 10}`, `.stop` and `.status` listen for that
long, like the TFTP server of Tools. At most 60 seconds. It asks first, because
that is what it does: "This fills the line to 10.0.0.5 for 10 seconds."

Tests: `iperf3_and_nocturne_measure_each_other` (skipped with a reason without
iperf3), `a_server_that_is_busy_is_said_to_be_busy`,
`a_listener_ends_after_its_time`.

Built in: `tools`, as its last piece, so that nothing else waits for it: the
protocol is written down in the source of iperf3 and nowhere else.

#### The web page of a device

Radios, cameras and small switches are set up in a browser. *Its web page* in
the menu of a device opens it: `https` when the last look found port 443, else
`http`. One that is reached through another (`jump_device_id`) opens through a
tunnel: `tunnels.open {device_id, host?, port?: 443}` → `{id, url,
expires_at}`, a port on the loopback address of this machine, carried by the
SSH session of the device in front (`direct-tcpip`, as for jump hosts today).
With `host` it leads to a computer *behind* `device_id`: *Remote desktop* to a
PC that only its router reaches (port 3389), offered at an address as well
(11.3). `tunnels.list`, `tunnels.close`. Only for a person at the machine
itself (`local_access`; from elsewhere the entry says why not); it closes
after 15 minutes without use, with Nocturne, or by hand. The terminal's list
of sessions shows it.

Tests: `a_page_behind_a_jump_host_opens_through_it`,
`a_remote_desktop_behind_a_router_opens_through_it`,
`a_tunnel_listens_on_this_machine_only`, `a_tunnel_nobody_uses_closes`.

Built in: `transfers`.

#### A new login on many devices

Passwords are changed on a date, everywhere, and then Nocturne is locked out
itself. The change engine would send the lines with the password typed into
them; nothing logs in again to see whether it works, and the vault keeps the
old one. A third operation beside part 9's two:

```rust
Login { credential_id: String }            // {"type": "login", "credential_id": "…"}
```

```yaml
operations:
  login:
    lines: ['username {user} privilege 15 secret {password}']
    enable: ['enable secret {enable}']     # when the login has one
    was: '^username {user} '               # the line of today, which goes back if the new one fails
    unverified: true
```

* The vault's value is put in when the line is sent and nowhere before: the
  plan shows `secret <hidden>`, and its hash covers the login and when it was
  last changed, so a password changed after the approval voids it. A password
  the platform cannot take in one word (a blank, a quote, `?` on IOS) is
  refused at planning by the character, never by the value.
* Always protected. It is approved with the name of the login, typed once and
  not once for each device (`changes.approve {confirm_login}`).
* One device after the other; the first failure stops the rest. Backup → send
  → **log in again with the new login while the first session is still open** →
  save → the device uses the new login from now on (`devices.update`). When it
  does not work, the first session puts the old line back and nothing is saved:
  "The new login was refused by AS1. The old one is back."
* Where a device does not show the old line (RouterOS), the old password goes
  back from the vault when it is the login in use; when it is not, the plan
  says that nothing can take it back.
* No login is removed: "`admin` stays on AS1".

Settings → Credentials → a login → **Put it on devices…**: devices, those with
another login of the same name first; it makes the change and opens it.
Afterwards: "29 of 30 use *NOC 2027*. DS2 still uses *NOC 2026*." [Look]

Tests: `a_new_login_is_tried_before_the_old_session_ends`,
`a_login_that_is_refused_is_taken_back`,
`nocturne_uses_the_new_login_afterwards`,
`the_password_is_in_no_plan_no_log_and_no_audit_entry`,
`a_password_changed_after_the_approval_voids_it`,
`the_first_failure_stops_the_rest`.

Built in: `logins`.

#### The version you want

Insights says that a device differs from most of its model. The version a
person wants may be on none of them yet.

* `insights` setting `wanted_versions: [{profile, model, version}]`, where
  `model` may end in `*`. The finding `software_unwanted` ("AS1 runs 15.2(7)E;
  you want 15.2(7)E8 on this model") takes the place of
  `software_inconsistent` for these. A list in Insights → Checks, and *This is
  the version I want on this model* on the page of a device. The overview:
  "9 of 24 run the version you want" [The others].
* `Restart` gains `expect_version: Option<String>`: coming back with another is
  a failure: "it came back with 15.2(7)E; the new file was not started". With
  it an upgrade is: the file (11.12); a change that says what is started
  (`boot system …`, which the engine refuses today: part 9, defect 3); a
  restart at night (part 9).

Tests: `a_wanted_version_beats_the_majority`,
`a_restart_into_the_old_version_has_failed`.

Built in: the setting, the finding and the entry in a device's menu
`follow-ups-2`, `expect_version` `changes`, the line on the overview `wall`.

#### A device replaced, or taken out of service

*Delete* takes the configurations and the measurements of a device along
(`inventory.rs`, and the question says so). The last configuration of a switch
that broke is what the new one needs, and the new one, under the old name, is
turned away for its host key (11.1). What becomes of the cables is in the plan
for racks; this is what becomes of the device.

* **Put aside.** `devices.retire {ids, why?}` → `{retired: [id], skipped: [{id,
  why}]}` moves the records to a collection of their own. For every feature the
  device is gone: in no list, not polled, not backed up, nothing hangs on it.
  What was collected, saved and measured stays. Skipped, with the reason: a
  device others are reached through, one with a change being applied, and one
  that belongs to a lab.
* `devices.changed` says `retired`, and four features react. The monitor closes
  the device's alerts as taken out of service; today it looks a changed device
  up in the inventory, finds none, and would leave them open for good
  (`stand_down_unmonitored`). Insights and IPAM forget its findings and its
  sightings, as for a deleted one. `config.versions` and `config.get` answer
  for it as before, with its name.
* `devices.unretire {id}` brings it back; when its name has been given away it
  is a `conflict` that names to whom.
* Devices gets the view *Put aside*: since when, why, [Its last configuration]
  [Bring it back] [Delete for good…]. *Delete…* offers *Put aside* first.
* **Replace it…** on the page of a device: four steps, each with its state, to
  be left and come back to.
  1. *What the new one needs*: the newest configuration, secrets shown only
     when asked for (audited, as everywhere): [Copy] [Save as a file] [Send it
     over the console…], as below.
  2. *It answers*: Nocturne waits for the address. Another host key is what one
     expects here: both fingerprints, the old and the new [Trust the new one].
  3. *It is the new one*: the facts are read, model and serial number beside
     the old ones. "The serial number is the same: this is still the old one."
  4. *It runs what the old one ran*: a backup, and what differs from step 1.

  Name, address, place, parents, measurements, alerts and notes stay: they are
  the device's and not the box's. This is the only way in: the card of a
  device in a cabinet (`spec-physical.md`) leads here, and its place there and
  its cables stay as well. Gear that is no device — a patch panel, a tray —
  is replaced there.
* `DeviceState` gains `hardware: Vec<{serial, model, since, until?}>`, ten at
  most, written when the facts bring another serial number. *Summary*: "FOC2
  since 3 March, FOC1 before". The inventory report gets a column for it.

Tests: `a_device_put_aside_keeps_its_configurations`,
`the_alerts_of_a_device_put_aside_are_closed`,
`nobody_polls_a_device_that_was_put_aside`,
`a_jump_host_is_not_put_aside_while_others_need_it`,
`a_name_given_away_is_not_taken_back`,
`another_host_key_is_expected_while_a_device_is_replaced`,
`a_new_serial_number_is_remembered_with_its_day`,
`the_old_box_is_recognised_by_its_serial_number`.

Built in: `swap`.

#### A configuration over a console

A new switch has a serial console and no address. Text pasted into a session is
sent at once (`pasteFunnel.ts`), a console runs at 9,600 baud without flow
control, and a switch that is still working on one line loses the next. The
sheet that shows a paste gets **Line by line**, on by itself for a serial
session: `terminal.send_lines {session_id, text, wait?: "prompt"|"echo"|"none",
pause_ms?: 0, stop_on_error?: true}` → `{job_id}`. It sends the next line when
the prompt of the device type is back, or the line has come back where the type
is not known; it says "line 214 of 391" [Stop], and it stops at the first line
the device refuses, by the patterns of its type, with the rest still there to
send. The text is in no job and no audit entry, only how many lines went.

Tests: `a_long_configuration_arrives_whole_over_a_slow_console` (against a
device that drops what comes while it is busy),
`it_stops_at_the_first_line_the_device_refuses`,
`stopping_leaves_the_rest_to_send`.

Built in: `transfers`.

#### Small ones

* **Wake it up** takes a name or an address as well as a MAC (from
  `locate.host` and IPAM). Before it sends it says whether that can arrive:
  "10.10.20.14 is in another network than this machine. A router there can send
  it" [From R1] where the device type has such a command (`wake`, as data
  beside `ping`: RouterOS's `/tool wol`, which changes no configuration), else
  "and none of its routers can". Then it pings: "awake after 40 s", or "no
  answer after 2 minutes".
* ***Check this regularly…*** under the answers of TLS, HTTP, TCP port, DNS
  and ping opens the form of a new check (part 1) with all of it filled in,
  the device too where the address belongs to one.
* **Devices**: *Save and add another* (`Ctrl+Shift+Enter`) keeps site, role,
  type and login; *Duplicate…* in the menu; *Ping*, *Trace the way*, *Scan its
  ports* and *Wake it up* open the tool filled in.
* **What Nocturne itself says.** The desktop writes its log into the data
  folder, the server to its console, and no screen shows either. `app.log
  {level?, limit?: 500}` answers the last 2,000 lines, kept in memory by a
  layer both programs install (`nocturne-app/src/own_log.rs`). About shows
  them, with *Copy for a problem report*: version, platform, features and the
  lines, shown whole before they are copied. Nothing is sent anywhere.
* **About** says "copy it and you have copied Nocturne" of the data folder.
  That is true only while Nocturne is not running; it points to *Your data*
  (11.11).

Tests: `a_computer_is_woken_by_name_from_the_router_of_its_network`,
`a_certificate_that_was_looked_at_is_watched_in_two_clicks`,
`the_next_device_keeps_the_site_and_not_the_name`,
`the_log_of_a_failed_poll_is_readable_without_a_shell`.

Built in: `devices`; the log and About `backup`; *Wake it up* and *Check this
regularly…* `tools`, the router's command `leases`. *Ping*, *Trace the way*,
*Scan its ports* and *Wake it up* are offers of the Tools page, `snmp-tool`.

### 11.15 From a notice to its page, on a phone

An alert finds a person on the way, on a phone. Three things stand between the
notice and what it is about; the first two are read, the third was seen at
390 × 844 with the demo campus.

**A notice says where it leads.** None holds a link today. The setting
`access.address` is the address people open Nocturne at (`http` or `https`, a
host, a port, a path; no name or password in it; 200 characters). The plan for
people brings the same setting; whoever is built first declares it, as two
modules may (`settings.rs`). With it every notice about an alert leads to
`<address>/#/monitoring/alerts?alert=<id>`: a last line in an e-mail, the link
of the title in Slack (`title_link`) and Discord (`url`), a button in Teams
(`OpenUri`), `link` in a webhook's JSON. A report that was kept (11.14) and a
change that waits for its approval are linked in the same way. The link never
holds a token. Without an address there is none, and the form of a channel says
why: "Notices cannot lead here yet: Nocturne does not know the address you open
it at." [Use http://10.0.0.5:8080, as in this window] [Type it…]. Under the
channels stands where notices lead: "Links lead to http://10.0.0.5:8080"
[Change…]. In the desktop, which nobody opens from elsewhere, neither is
shown.

**A link opened in a new tab is signed out.** The token of a server lives in
the tab that was opened with it (`token.ts`, `sessionStorage`), so a link from
a chat, a copied link (11.7) and a second tab all end in "The access token is
missing or no longer valid. Open the link printed by the server again." Until
people sign in by name, `app/TokenGate` stands there instead:

* first it asks the other tabs of this browser (`BroadcastChannel`, which only
  the same address hears). One that is signed in hands its token over, and the
  page opens;
* otherwise: "This Nocturne asks for its access token" [field] ☐ *Stay signed
  in on this device* [Open], and where to find it: `nocturne-server token`
  prints it on its machine. A wrong one: "That is not the token of this
  server", and the field stays;
* then the page that was asked for opens, not the overview. *Sign out* is in
  Settings → Security.

(The link the server prints, pasted into a tab that was open already, showed
the whole token in large letters and left it in the address bar. That is
repaired: `8e05b08`, on `main` since 25 December.)

**A narrow screen.** Seen: the menu takes 216 of 390 pixels and leaves the page
174; collapsed by hand it leaves 334. The title of a page is cut to its first
letter, the words of the status bar lie on top of each other, the assistant's
dock is wider than the screen, names in tables end after four letters, the
sentence of an empty table is cut off, and the list of 45 tools shows nothing
until something is typed. With the menu taken away no page was wider than the
screen. So this is work on the shell and a few components, not on every page.

Below 640 pixels of width (by a container query on the shell: a narrow window
on a desk is the same):

* The menu leaves the page. A button in the header opens it as a sheet; a
  choice, a tap beside it or Escape closes it.
* The header holds that button, the page's name, the search as a button (the
  palette fills the screen) and the bell. Of the page's own buttons the first
  stays with the page, the others go behind "⋯".
* The status bar is left out. What it would say in red or amber is the band of
  11.6. The assistant is a page and not a dock.
* `Drawer` and `Dialog` fill the screen, with their buttons in view above the
  keyboard (`100dvh`); menus come up from the lower edge.
* `Table` draws a row as a block: its state, its name in full, and under it the
  next two columns; the rest is in what a tap opens. A column may say otherwise
  (`narrow: 'mark' | 'title' | 'line' | 'end' | 'none'`). Sorting is in the
  table's menu, a long press starts ticking, and the sentence of an empty table
  is as wide as the screen.
* Where the pointer is a finger (`pointer: coarse`, at any width) whatever can
  be tapped is at least 44 × 44 pixels, whatever *Density* says, and what
  hovering shows a tap shows. The type in text fields is 16 pixels; a phone
  zooms into anything smaller.
* The terminal gets a row of the keys a phone does not have: Esc, Tab, Ctrl,
  ↑, ↓, `?`, `|`, Ctrl+C.
* Maps, labs and network designs open to be looked at. Their tools are absent,
  with one line: "Drawing needs a larger screen."

What has to work with a thumb, from a link in a chat: sign in; read the alert
and what to do; *I have it*; quieten the device for two hours; open the device,
its ports, its neighbour; ping it; read the plan of a change and approve it,
name typed; write a line into the incident. From the third wave on whoever owns
a page looks at it at 390 × 844 as well; `last` goes over all of them.

Tests: `a_notice_leads_to_its_alert`, `a_link_never_holds_a_token`,
`without_an_address_a_notice_has_no_link_and_the_form_says_why`,
`a_second_tab_is_let_in_by_the_first`,
`after_the_token_the_page_that_was_asked_for_opens`. In the browser, on a
project with touch at 390 × 844, which the plan for racks needs as well:
`from_a_link_in_a_chat_to_an_acknowledged_alert`,
`nothing_is_wider_than_a_phone` (every page of the menu),
`a_name_in_a_table_is_readable_on_a_phone`,
`no_target_is_smaller_than_a_fingertip`.

Built in: the link `notices`, the gate `shell`, the list of tools `tools`, the
rest `phone`.

### 11.16 Where a VLAN goes, and the tree

"VLAN 20 does not arrive in building C" is answered today by opening one
switch after the other (read). What it takes is collected already: VLANs,
ports, links, and the lists of the trunks from the configuration
(`insights/checks/l2.rs` reads them for two findings). Nothing puts it
together.

`insights.vlan {vid, site?}` →

```ts
{ vid, names: [{name, devices}],
  devices: [{device_id, device, access: [port], root?: bool,
             gateways: [{interface, address}],
             trunks: [{port, state, to?: End}]}],
  pieces: [[device_id]],                    // what the VLAN joins
  gaps: [{a: End, b: End, missing: 'a' | 'b' | 'both', why}],
  unknown: [{device_id, device, why}], oldest_at }
// End: {device_id, device, port}
// state: 'carries' | 'not_allowed' | 'not_created' | 'blocked' | 'unknown'
```

and `insights.vlans {site?}` → one line for each: `{vid, names, devices, ports,
pieces, gaps}`.

* A link carries the VLAN when both ends let it through and both switches have
  it: a Cisco switch does not forward a VLAN it was not given, whatever its
  trunk allows (`not_created`). A port-channel is one link.
* A gap is a link between two *different* pieces of which each has ports in
  use or a gateway in this VLAN. The same number used in two places that no
  link joins is not a gap, and neither is a switch that does not need the VLAN.
* What was not read is said and never guessed: a trunk whose list cannot be
  read, a switch without management ("what passes through SW-12 is not known").
  A piece that ends at one is not called cut off.

**Where it is shown.** `/topology?vlan=20` (from the map's menu, a VLAN in
IPAM, the table of VLANs of a device, and "vlan 20" typed into the palette):
what has no part in it is dimmed, the links that carry it are drawn thick, a
gap is a cross on the line with its sentence: "DS2 does not let VLAN 20
through to AS3 on Gi1/0/4." Beside it the pieces, the gateway, how many ports,
how old. [Let it through…] opens a change with *Add a VLAN to a trunk* filled
in, a new ready-made change that writes `switchport trunk allowed vlan add`
and never a whole list. IPAM's table of VLANs gains *In one piece* ("in 2
pieces" in amber).

**The tree.** Which switch is the root, and which port is blocked, explains
half of the strange paths in a switched network, and any new switch can become
the root unasked. Two kinds of collected data, because the two reads fail
independently: `stp`, one row for each tree (`Stp {instance, vlan?, root_id?,
root_priority?, root_cost?, root_port?, is_root?}`), and `stp_ports` (`StpPort
{instance, vlan?, interface, role?, state, cost?}`). From IOS (`show
spanning-tree root`, `show spanning-tree`; both templates are bundled, and the
simulator answers both), RouterOS (`/interface bridge monitor`, `… port
monitor`, once), and over SNMP for whatever speaks BRIDGE-MIB (`dot1dStp`: one
tree, the first).

* On the map, for the VLAN shown or the only tree there is: a bar at a port
  that blocks, *root* at the switch that is. A device's *Summary*: "Root of
  VLANs 10 and 99."
* The finding `stp_root_by_chance` (medium): the root has the default priority,
  and it is an access switch or a distribution or core switch is in the same
  tree: "AS3 is the root of VLAN 20. Nobody chose it: all priorities are the
  default, and the lowest address wins." Devices without a role are not judged.
  Its suggestion is the ready-made change *Make this switch the root*. The
  engine protects a priority already (`docs/dev/features/changes.md`); the plan
  adds why: the network stands still while the tree is built again.
* How often a tree was built again (`dot1dStpTopChanges`) joins the readings of
  part 6, with a rule: more than ten in ten minutes, `medium`.

Tests: `a_vlan_missing_at_one_end_of_a_trunk_is_a_gap_with_its_port`,
`a_trunk_that_allows_all_carries_only_what_the_switch_has`,
`a_switch_nobody_can_read_is_unknown_and_no_gap`,
`the_same_number_in_two_places_is_no_gap`,
`letting_it_through_adds_and_never_replaces`,
`a_blocked_port_is_drawn_blocked`, `a_chosen_root_is_no_finding`,
`an_access_switch_that_became_root_is_a_finding`. End to end: in the demo
campus VLAN 20 is taken off one trunk; the map names the port, and the change
it offers closes the gap.

Built in: the two kinds `leases`, the reading and its rule `readings`, the
rest `vlans`.

### 11.17 Looking ahead

**Before you rely on it.** A new installation looks finished long before it
is: the devices are there, and nobody is told of anything, nothing is saved at
night, and there is no copy of it. `overview.get` gains `ready: [{id, state:
"done" | "open" | "unknown", done?, of?, detail}]`, each asked by name of the
feature it belongs to. Lab devices count in none of them.

| Line | Done when | From | Until then |
|---|---|---|---|
| `devices` | one is there | `devices.list` | [Find devices…] [Add one…] |
| `logins` | each has let Nocturne in once (`state.facts_at`), or is only to be watched | `devices.list` | "5 of 36 have not let Nocturne in" [Show them] |
| `told` | a channel is there that sends, or nobody wants one (part 5) | `monitor.status`, no problem `nobody_told` | [Add a channel] |
| `read` | each device with a login was read in the last two days (11.3) | `devices.list`, `state.facts_at` | [Read them every night] |
| `saved` | each device whose type has a configuration was read in the last two days | `config.devices`, `running.fetched_at` | [Save them every night] |
| `parents` | what each hangs on is known (part 2) | `monitor.parents.list`, `without: 0` | "Not known for 9 of 36" [Look] |
| `copy` | a copy of everything is younger than eight days (11.11) | `app.backup.list` | [Make one every night] |

A card on the overview shows what is open, each line with its button, and is
gone when all is done. *That is how we want it* in the menu of a line takes it
away for good (`general.ready_dismissed`). A line whose feature is not there
or did not answer says so and is not "open".

**Coming up.** What happens next is in four places: changes with a time (part
9), quiet windows, schedules, certificates that end. `overview.get` gains
`upcoming: {items: [{at, until?, kind: "change"|"quiet"|"schedule"|
"certificate", title, to, device_ids}], missing: [source]}`: the next seven
days, 50 at most, each source asked by name; one that is absent or fails is in
`missing`. Schedules appear when a person would notice them: playbooks, scans,
reports; not the backup of every night. A certificate appears with less than
30 days left. Two entries that overlap and share a device say so: "at the same
time as *Restart DS2*". Overview shows it by day (Tonight, Tomorrow,
Saturday), and it is a tile of the wall, `upcoming`. Empty: "Nothing is
planned for the next seven days."

**What is filling up.** Which uplink has to be faster next year is asked once
a quarter, and only the ISP edition answers something like it. A report,
`growth` (`reports.generate`, and by itself: 11.14): for each port with a
known speed the busy hour of each week (95th percentile of its hourly
averages, the greater direction, as a share of the speed), and for memory and
every reading in per cent the highest day of each week.

* A trend takes eight weeks at least. It is the middle one of all slopes
  between two weeks, so one week with a copy of everything does not bend it;
  and it is called one when seven of ten pairs of weeks rise.
* "Po1 of DS1: 61 % in the busy hour, 31 points more than half a year ago; 80 %
  in about four months." Never further ahead than there is history behind: then
  it says "not within half a year". Without a trend: "no clear direction".
* Ports without a known speed, and those with less than eight weeks, are listed
  apart with the reason, and the head says what an hourly average hides.

**Pinned.** The desktop has no bookmarks, and with 11.7 every filter has an
address: *Pin* in the header keeps the page on the screen under a name ("North
building, down"), 20 at most (`general.pinned: [{title, to}]`). They stand
under the menu's last group, first in the empty palette, and can be renamed,
moved and taken away there. One whose thing is gone says "no longer there"
[Remove].

Tests: `a_new_installation_says_what_is_missing_until_it_is_done`,
`a_line_somebody_does_not_want_stays_away`,
`the_next_seven_days_are_in_their_order`,
`a_source_that_is_absent_is_named_and_the_others_are_there`,
`two_plans_for_one_device_at_one_time_are_said`,
`one_busy_week_is_no_trend`, `a_port_that_fills_up_is_named_with_its_month`,
`a_forecast_reaches_no_further_than_its_history`,
`a_pinned_filter_opens_with_its_filter`, `a_pin_without_its_thing_says_so`.

Built in: the card and what is coming up `wall`, the report `growth`, the pins
`addresses`.

### 11.18 A change in the conversation

"Put port 5 of AS2 into VLAN 10 for the reception." After 1.3 seconds the
assistant says that the change is planned and waits for an approval, and there
is nothing to press (seen by two testers): the lines, the risk and the way to
the approval are inside a folded step. This is the sentence Nocturne is made
for, and it ends in the dark.

* **The change is a card that is never folded.** A step whose answer carries a
  change (`links.ts`) draws it from `changes.get`: the devices, the risk with
  its reasons, what is protected, the first eight lines with *All 14*, its
  state, and [Review and approve], which opens its page. It follows
  `changes.changed`: "Applied and verified at 14:02" · "Taken back" · "Not
  planned: AS2 did not answer". Secrets are hidden as everywhere. Nothing can
  be approved here: the look at the plan and the typed names stay on the
  page of the change (Decisions).
* **It sends people to places that exist.** "Settings → AI" stands in three
  sentences of the engine, and Settings has no such section: models are under
  *Assistant → Models*, and the sentence is a link. Some fifteen more, in the
  engine and in the interface, name *Discovery*, *Toolbox*, *Logs*,
  *Monitoring* or *Automation* there (counted in the sources), which come with
  11.5 and have those titles then. A test over the sources of both finds the
  next one: whatever follows "Settings →" in a sentence is the title of a
  section.
* **A local model gets the room it has.** Its list says 64,000, the engine
  assumes 16,000 for an address on this machine, and the assistant works with
  10 of its 60 tools without a word (seen). After *Save and test* the number
  the endpoint reports stands in the field, where it can be lowered, because
  some report what the model could do and not what was loaded. Without a
  report the empty field says "16,000 assumed for a local address"; emptied,
  it is empty again (today the old number stays). Beside the model: "10 of 60
  tools, because a window of 16,000 is assumed" [Set it].
* A model's name that was typed is taken as if it had been chosen, also after
  *List models*, where a list that takes only what it holds stands in place of
  the field today (seen); and a button that waits for something says what for.

Tests: `a_planned_change_stands_in_the_conversation_with_its_lines_and_risk`,
`the_card_says_when_it_was_applied`, `nothing_is_approved_in_a_conversation`,
`no_sentence_sends_people_to_a_place_that_is_not_there` (over the sources),
`the_window_an_endpoint_reports_is_used`, `a_window_can_be_emptied_again`,
`a_typed_model_name_is_taken`.

Built in: `assistant-page`, after `eng-names`: the assistant writes `interface
Fa0/5`, as its own tool tells it to, and until the engine knows that as the
port the device has, a good card only leads people sooner to a change that is
undone.

### 11.19 What is wrong here?

"I have no internet." Within a minute somebody has to say what is wrong and
who mends it. *Find host* says where the computer is plugged in. Whether its
port is on, which VLAN it had yesterday, whether it got an address, whether
its router answers and whether somebody changed something an hour ago stand in
five other places (seen). No new screen: one method, one button.

`locate.check {query} | {device_id, interface}` (`nocturne-topology`) →

```ts
{ what: { name?, address?, mac?, device_id?, device?, interface?, vlan? },
  rows: [{ step, word: 'fine' | 'not_right' | 'look' | 'not_known', says, since?, offer?: { label, to } }],
  took_ms }
```

It calls what is there, by name, in the order in which a person would look:

| `step` | Asks | `not_right` | `look` |
|---|---|---|---|
| `port` | `monitor.interfaces`, else the collected `interfaces` | switched off; no link; shut by its own errors | many errors; half duplex |
| `power` | the collected `poe` | refused, or too much was asked for | off, where something is written on the port |
| `settings` | `config.section_history` (being built, `cfg-changed`) | – | a setting that changed within a day: "VLAN 30 since 04:32, before that 10, by hand" |
| `address` | IPAM: the address, who had it before, the lease | two have it; none was given | it was somebody else's until yesterday |
| `range` | IPAM: how full it is (being built, `ipam-ranges`) | full | more than nine in ten |
| `router` | the port of its network on the router, and whether that answers | down | – |
| `answers` | two pings from that router (`probe.device.ping`) | – | no answer: many computers give none |
| `trouble` | `alerts.list` for its switch and router, `monitor.outages`, `maintenance.list` | an outage on the way | an open alert; planned work until 05:09 |
| `changes` | `changes.list` for its switch, a day back | – | one that wrote to this port [Take it back…] |

* It never says "wrong VLAN": nobody told it the right one. It says what is,
  since when, and what it was before.
* On top stands one sentence, the first `not_right`, else the first `look`:
  "The port is switched off since 04:32, by the change *Clean up unused ports*"
  [Open it again…]. When all is fine: "Everything up to its router is in
  order. What is left is the computer itself, its cable, or what lies behind
  the router" [Follow the way to…].
* A method that is absent, a table nobody read and an answer that did not come
  in time (ten seconds in all) are `not_known`, each with its reason. They are
  never `fine`.
* An `offer` is an address with everything filled in: a ready-made change for
  the port (11.14), the alert, the window. Nothing is sent.

*What is wrong here?* is a button on the card of a found host and in the
drawer of a port, and an entry behind every address (11.3). The card (being
built, `apart-again`) and the drawer show, without being asked, one line for
each setting of the port that changed in the last 30 days, from the same
`config.section_history`: "VLAN 30 since between 04:31 and 04:33, before that
10, by hand" [See] [Put it back…]. The assistant has it as one tool that only
reads (`last`).

Tests: `a_port_that_was_switched_off_is_the_first_sentence`,
`a_table_nobody_read_is_not_fine`, `it_never_says_a_vlan_is_wrong`,
`a_change_of_an_hour_ago_is_offered_to_be_taken_back`,
`it_answers_within_ten_seconds_and_says_what_did_not`,
`checking_sends_nothing_but_reads`. In the lab: a port is shut, a range is
filled, a router's port goes down, and each is the first sentence.

Built in: `here`.

### 11.20 Wi-Fi: which access point, and how good

"The Wi-Fi is bad in the library." *Find host* ends at a switch port with one
MAC address on it and does not even say that an access point hangs there
(seen). Radio links leave access points with clients out, and racks can say no
more than "on the wireless of AP-12".

* **At once, from what is there** (being built, `apart-again`): a port whose
  collected neighbour is an access point says so: "On the Wi-Fi of AP-12,
  which hangs on AS2 Fa0/10".
* **A kind of collected data, `wireless_clients`**: `WirelessClient {mac,
  radio, network?, band?, channel?, signal_dbm?, rate_bps?, since?,
  address?}`. RouterOS: the registration tables, whose reader the plan for
  radio links builds. UniFi: a device type `ubiquiti_unifi` that only reads,
  over SSH, what these access points say of themselves, their radios and their
  clients, with their counters over SNMP as for others. It is written from
  recordings of a real one or not at all, and is `unverified` until then;
  configuration stays in the controller, and the page of the device says so
  and leads there (*Its web page*, 11.14). Switches of that maker need no type
  for this: with SNMP switched on in the controller they are read as any
  switch is (`snmp-l2`), which is to be tried on one before anybody writes a
  second type.
* **On the card of a found host**: "On *Staff*, 5 GHz, of AP-12 · −74 dBm,
  weak · since 10:02 · 31 on this radio". A word stands beside the number:
  good to −67, enough to −75, weak below; a habit of the trade, not a
  measurement, and a constant in one place. How many are too many is not said,
  because it depends on the radio.
* **A tab *Wi-Fi*** on the page of an access point (`deviceTabs`): its radios
  with channel, width and how many hang on each; the clients, weakest first,
  each a name (`MacName`); found by typing, and in the search (11.4).
* A client that moves is where it was seen last, with the time. Its place
  among sightings is weaker than that of a cable: the port of the access point
  is not the client's.

Tests: `a_port_with_an_access_point_says_so`,
`a_telephone_is_found_on_its_access_point_with_its_signal`,
`a_client_on_the_wireless_is_not_plugged_into_the_switch`,
`an_access_point_nobody_recorded_is_marked_unverified`; against recorded
registration tables of RouterOS.

Built in: the kind `base`, the reader for RouterOS `leases`, the tab, the card
and the device type `wireless`.

### 11.21 Help, inside the program

F1 does nothing, and "help" finds no command (seen). Whoever was sent the
installer and not the repository never learns that there is a guide, what a
dead-man switch is, or how a switch gets its community.

* **F1**, and a `?` in the header, open the page of help for the screen one is
  on, in a sheet beside it; *In a window of its own* opens `/help/<page>`. No
  network is needed. `?` on the keyboard stays the list of keys (11.4), to
  which every page of help leads.
* One page for each entry of the menu, and one each for: the first switch, a
  switch over SNMP, a list of devices, the first message on the telephone, a
  copy of everything, a make nobody knows. Each fits on a screen: what this is
  for, the three things one does here, what can go wrong. They are written
  once, in `ui/src/help/`, and `docs/TRYING-IT.md` leads to them where it says
  the same today.
* **Words**: drift check, dead-man switch, community, uplink, trunk, twin and
  some thirty others, two sentences each, found from the palette; where a
  sentence of the program uses one that most people do not know, it is a link.
* The palette finds help by its words (`searches`), below what it finds in the
  network. About and the first page name it. A change that was undone links
  *drift check* and *dead-man switch* to their two sentences, because that is
  where a newcomer stood before them (seen).
* Five pages come first, if not all fit at once: the first switch, a switch
  over SNMP, a change that was undone, the first message by mail, a make
  nobody knows.
* The assistant does not read these pages: they are part of the interface, and
  it reaches methods only. A method that serves them can come when somebody
  misses it.
* What can be tried with the demo network is being built on its own page
  (`lab-true`); the first page of help leads there, and the overview while
  there is no device but those of a lab.

Tests: `every_page_of_the_menu_has_its_help`, `f1_opens_the_help_of_this_page`,
`help_opens_without_a_network`, `every_link_in_the_help_leads_somewhere`,
`a_word_is_found_from_the_palette`.

Built in: `help`.

### 11.22 A make nobody knows

A small PoE switch is added, the password is right, the test is green:
"Connected and logged in … nothing matched". That is the end (seen). Nothing
reads it, nothing backs it up. The way out is there, a device type in YAML,
and nothing leads to it; it takes regular expressions. Where many switches are
small ones this is the usual case.

After "nothing matched", on the page of such a device, and under "No matches"
in the box for the device type stand two ways on: *Only watch it* (ping, and
SNMP where it answers) and **Teach Nocturne this make…**
(`/settings/teach?device=<id>`). Four questions, each answered by looking at
what the device printed:

1. *Is this its prompt?* The last line after the login, marked; the part that
   is its name is marked too. Another line can be marked instead. Many small
   switches stop at `>` and show no configuration there: when the prompt ends
   in it, the page asks for the second password (*enable*), keeps it in the
   vault with the login, and goes on from the prompt behind it.
2. *Which command shows its configuration?* Five are offered (`show
   running-config`, `show configuration`, `display current-configuration`,
   `show config`, `/export`), or one is typed. It is shown before it is sent
   and goes out as every read does (`devices.exec`), judged by the policy of
   the type `generic`, which such a device has: what begins with `show`,
   `display`, `get`, `print` or `export`. Anything else is refused: "That is
   no command that only reads. Try it in the terminal". Its answer stands
   there: [This is it] [Another one]. It is read a second time a little later,
   and lines that differ, a clock say, are offered to be left out of
   comparisons.
3. *How does one know it again?* Its maker and model, filled in from what it
   said when it was asked, and the words in there by which the next one is
   recognised.
4. *Does it work?* The type is tried as 11.5 has it (`profiles.try`): log in,
   recognise, read the configuration, compare it with itself. [Save, and use
   it for 3 devices that say the same].

* `profiles.draft {device_id, prompt, name, config_command, ignore: [line],
  maker, model, says}` → `{yaml, problems}` writes the type; nothing is saved
  before the last button. What comes out is a device type like any other,
  under Settings → Device types, and can be made better there.
* It can do: terminal, backup, history, comparison, search. Its policy calls
  read-only what was confirmed here and nothing else, and it has no
  configuration mode, so *New change* says why it cannot be chosen. How a long
  answer is paged it takes over from `generic`, which knows the usual
  `--More--`.
* *Save it as a file* gives the type without a name, an address or a line of
  the device, so that it can be passed on.

Tests: `a_switch_nobody_knows_is_backed_up_after_four_questions` (against a
scripted device), `a_taught_type_sends_only_what_was_confirmed`,
`a_command_that_is_not_a_read_is_not_sent`,
`a_switch_that_needs_a_second_password_is_backed_up`,
`a_configuration_of_three_pages_is_read_whole`,
`a_taught_type_takes_no_change`, `a_clock_in_a_configuration_is_no_change`,
`nothing_of_the_device_is_in_the_file`,
`the_next_one_of_this_make_is_recognised`.

Built in: `teach`.

### 11.23 One file onto twenty devices

The new software goes onto twenty switches. 11.12 moves a file in one
session; twenty devices are twenty panels, twenty checksums compared by eye,
and nothing remembers which are done. A fourth operation of the change engine,
because it writes to a device:

```rust
SendFile { file: String, sha256: Option<String>, md5: Option<String> }   // {"type": "send_file", …}
```

```yaml
operations:
  file:
    place: 'flash:'
    room: {command: 'dir {place}', bytes_free: '\((\d+) bytes free\)'}
    fetch: 'copy tftp://{server}/{file} {place}{file}'       # the device takes it from here
    answers: [{prompt: 'Destination filename.*\?\s*$', answer: ''}]
    proof: {command: 'verify /md5 {place}{file}', value: '= ([0-9a-f]{32})'}   # worked out on the device
    unverified: true
```

* The file lies on this machine (*Choose…*, or taken in through the browser as
  in 11.12), and its checksum, typed from the maker's page, is compared before
  anything goes out.
* **The plan** says for each device: how much room it has and needs, whether
  it has the file already with the same checksum ("nothing to send"), and what
  it will be told. No room is a refusal that lists what lies there; nothing is
  ever deleted to make room. Risk `medium`; no dead-man switch, no way back,
  and the plan says that the running software is not touched.
* **Applying**: Nocturne gives out this one file, read-only, to the devices of
  this change only and only while it runs (the TFTP server of Tools, on
  another port if that one is taken; port 69 is what most devices ask).
  *One first, then the rest*: after the first the change stops and asks. Each
  device then works out the checksum itself; one that differs is `failed`, and
  its file is named as not to be used.
* **The page** is one table: device, room, how far, checksum, how long; [A
  change for the 6 that did not get it] as in part 9. After it, two buttons
  with the same devices: *Say what starts next…* (`boot system`, part 9 defect
  3) and *Restart them at night…* with `expect_version` (11.14).
* Without a TFTP server that devices can reach — a server in a container, a
  firewall between — the plan says so and names the address and the port it
  tried.

Tests (against a scripted device; the simulator has no file store):
`a_file_reaches_ten_devices_and_each_names_its_checksum`,
`a_device_without_room_is_refused_before_anything_is_sent`,
`a_wrong_checksum_is_a_failure_with_the_devices_name`,
`one_file_is_given_to_these_devices_and_to_nobody_else`,
`one_goes_first_and_the_rest_wait_for_a_person`,
`who_has_it_already_is_left_alone`.

Built in: `send-file`.

### 11.24 Another one like this

A new access switch in a building is the one next to it with another name. By
hand it was 27 lines collected from there, an address asked from IPAM, a paste
into the console, a change for two uplinks, and five pages to see that it is
backed up, watched and on the map (seen). *Another one like this…* in the menu
of a device is the second door of *Replace it…* (11.14), with the same steps:

1. *What it takes over*: the newest configuration of the first. Asked for is
   what is its own: name, address (the next free one of that network, from
   IPAM), and at which ports of which switches it hangs, with their
   descriptions. `config.like {device_id, own}` → `{text, left_out: [{line,
   why}], asks}` puts them in; keys, certificates and serial numbers are left
   out and named; secrets are shown only when asked for, which is audited.
2. *Onto the switch*: [Copy] [Save as a file] [Send it over the console…].
3. *It answers*: its record is made with site, role, type and login of the
   first, its host key is trusted by a person, and it is read.
4. *The other end*: the ports on the switches above, as an ordinary change to
   look at and approve.
5. A list that ticks itself: read · backed up · watched · its neighbour is the
   one it should be · passes the same policies · on the map.

Tests: `the_second_switch_of_a_building_has_its_own_name_and_address`,
`a_key_of_the_first_is_never_on_the_second`,
`the_list_ticks_itself_when_the_switch_is_there`. End to end: in the lab.

Built in: `another`.

### 11.25 Templates, and what a run answered

* **Saved is saved** (seen by two testers). A new template that was saved
  still counts as new: a second *Save* makes a second one, and *Apply to
  devices* is missing until it is closed and opened. *New template* does
  nothing while one is open. After saving the editor holds the record;
  *New template* opens an empty one, and asks when something is unsaved.
* **What there is.** The editor names five words, and nobody can know what
  lies under them. Beside it stands, for the device of the preview, every name
  with its value now: `device.site` "North", `neighbors[0].local_interface`
  "Gi1/0/24". A click writes it. An unknown name is answered with those that
  exist: "`interface` is not among: local_interface, device, remote_interface,
  …" (`render.rs`).
* **A value for each device.** `templates.apply` and `.render` gain
  `per_device: {device_id: {name: value}}`. *Different for each device* beside
  a variable turns it into a table with the devices as its rows, filled in by
  hand or pasted from a spreadsheet (the reader of 11.3 *Importing*). One
  change comes out.
* **A secret in a template** is a variable of the kind `secret`: an entry of
  the vault, chosen by name. What is rendered is a reference, the value goes
  in when the line is sent, and plan, job and record name the entry (the way
  of 11.14 *A new login on many devices*). It is never typed into the form,
  because a rendered line is kept.
* **All rows.** A run that was read into rows has them per device only, and
  its CSV holds raw text (seen). *All rows*: one table for each command, the
  device in front, sorted and filtered like any table; under it the devices
  that are not in it and why. `runner.export {as: "rows"}` writes the same,
  guarded against formulas.

Tests: `saving_twice_makes_one_template`,
`a_new_template_can_be_applied_after_its_first_save`,
`an_unknown_name_is_answered_with_those_that_exist`,
`ten_devices_get_ten_values_in_one_change`,
`a_secret_variable_names_its_entry_and_never_its_value`,
`the_rows_of_all_devices_are_one_table`,
`a_device_that_could_not_be_read_is_named_under_the_table`.

Built in: `templates`; the kind `secret` `logins`.

### 11.26 After the findings were sorted

The five days gave 238 findings; a second person tried to refute each, and
what was left was compared with this document. Nearly all of it stands above.
These were in no part, or in the wrong order.

**First aid.** Eleven faults people met every shift need a few lines each, and
their deliveries wait for others. One small delivery repairs them before all
of these: the keyboard after a paste; one session for a double click; a name
and Enter; a template saved once; announcements read from what happened and
not from before it; Enter in the list of changes, and a search that finds a
finished one; the filter of Interfaces in the address; a cable with errors in
one direction only, which raises no alert today (10m); "Every device but those
in labs"; a job in which all failed has failed, and one in which six of forty
did says so (11.2); *Assistant → Models*. Each with the test its part names.

**The end of a window.** When a window over eleven switches ended, 36 messages
went out in two seconds: ten that a port has no link which had its link back
for ten minutes, ten more that a device restarted and nothing explains it,
which was the announced work itself. 11.14 says how it should be. For that
`Alert.behind` with `Behind` and `Cause` is written by `monitor-says`, with
the other fields its followers fill in, because `planned-work` needs it for
the one alert and `base` comes later. And the second look before a held alert
is sent belongs to `who-has-it`: an alert waits while nobody has looked since
the later of the start of the application and the end of the last window that
covered its device (`evaluated_at` in place of `evaluated`), as it waits for
the first poll after a start today. A poll that finds the trouble gone ends it
without a word. What no rule owns, a finding, a detection or a line of the
log, is sent only when it was seen again since then. *Rule:* a device that
cannot be asked is no reason to stay silent for ever: after two rounds
without a look it is told, with "nobody could look since 04:36" in it. Tests
beside those of 11.14: `a_held_alert_waits_for_one_look_after_the_window`,
`a_device_nobody_can_look_at_is_told_after_two_rounds`,
`what_another_feature_raised_in_a_window_is_told_only_when_it_is_seen_again`.

**One word for the state of a device, wherever it is drawn.** The same dead
switch is "Down" in Devices, "Not reachable" in the terminal and "state not
known" on the map until the next poll; a device nobody has looked at has five
names. Part 2 adds *Not readable*, *Cut off* and "in the window … until", and
no delivery draws them in the list, on the map or in the terminal.

* The core says the word once: `state_word(&Device, &DeviceState)` in
  `nocturne-app` answers `up`, `not_readable`, `down`, `cut_off`,
  `not_checked` or `not_watched`. `not_watched` when monitoring is off or
  there is nothing to ask; `not_checked` while `reachable` is `None`;
  `not_readable` when it answers and no way reads it (the table of part 2:
  where one way fails and another reads the device it is `up`); `cut_off` once
  `parents` says so. `devices.list` and `.get` answer it beside `state`, and
  the filter `status` takes these words; the three old ones go on working.
* The map's nodes carry `word`, `why` and `quiet`; its exports draw *not
  readable* amber and *cut off* hollow.
* The interface draws it once: `app/deviceState.ts` and `app/DeviceStateMark`
  with label, tone, the engine's sentence and its time, and beside it "in the
  window CampusFibre until 05:09", muted, whatever the state is. *Up* ok, *Not
  readable* warn, *Down* crit, *Cut off* idle with its own icon, *Not checked
  yet* and *Not watched* idle: nothing is told by colour alone. The list and
  its filter, the page of a device, Health, the map with its inspector and
  legend, the terminal's list and the overview call it and lose their own
  words. Being in a lab is a badge and never a tone.

*Rule:* no page spells a state itself; "Not checked yet" is never "Down"; a
window changes nothing about the state, it is said beside it. Tests:
`a_device_that_cannot_be_read_is_amber_in_the_list_on_the_map_and_in_the_terminal`,
`a_device_in_a_window_says_so_in_every_list`,
`a_lab_device_that_is_down_is_down_in_the_terminals_list`,
`the_filter_of_devices_finds_those_that_cannot_be_read`,
`one_place_names_a_devices_state` (goes over the sources),
`every_mix_of_answers_has_exactly_one_word` (for every mix, in the core).

**The customer's port, from the customer's page.** "Suspended" stood in the
book beside 14.1 Mb/s of traffic, and shutting the port took eleven to
fourteen actions on the router. On the page of a customer who has a device and
a port:

* The port by its name, up or down and since when, and one sentence when book
  and network disagree: "The book says suspended. The port is open and carried
  14.1 Mb/s at 05:27."
* `app/PortMenu` with that port, and as values the speeds that were sold, the
  address and the account number. *Change this port…* opens a change from a
  template with them filled in; its title is made of the account number, never
  of the name, because the assistant reads changes. The offer that fits comes
  first: *Shut…* when the book says suspended and the port is open, *Open it
  again…* the other way round, *Set the speed…* when a sold speed changed.
* What was done to it: every change that touched the port, finished ones too,
  with *Open* and *Roll back…*. `changes.list` gains `interface` (only with
  `device_id`), compared with `ifname::same`, so that `Gi0/2` finds
  `GigabitEthernet0/2`.

*Rule:* the edition's crate still calls nothing that writes; a person reads
the plan and approves it; the book never lowers a plan's risk, because a typed
record does not prove that a port serves one customer. Tests:
`a_customers_port_opens_a_change_with_the_sold_speed_filled_in`,
`the_title_of_such_a_change_holds_no_name`,
`a_suspended_customer_with_an_open_port_is_said`,
`changes_of_one_port_are_listed_finished_ones_too`,
`a_short_port_name_finds_the_changes_of_the_long_one`.

**Power off and on, at every port that gives power.** A telephone or an access
point that hangs is cured by its port's power; the operation is specified for
cameras and in Places, and the menu of a port does not list it. An entry of
`portActions` opens the same dialog and says who hangs on the port. Where
Nocturne cannot do it the entry is greyed with its reason: no command in the
device type and no login that may write (*Add one…*), no management at all
("pull the cable for five seconds"), or this is the cable to the next switch.
The step *power* of *What is wrong here?* leads there too. It is an operation
of the change engine like every other. Tests:
`a_telephones_port_offers_power_off_and_on`,
`a_switch_that_cannot_be_told_says_why`, `the_uplink_offers_no_power_off`.

**A line that is used is no finding.** `qos_class_dropping` opens *needs
attention* for every busy customer, because a shaper that holds a line at the
speed that was sold drops packets by design. `isp.port.sold {ports}` answers
the sold speeds of ports, without a name or an account; the scan asks for it
once, by name, and copes when it is absent. A class at the sold speed (within
5 %) is no finding and is counted in the coverage; one held below it stays,
with "held at 5 Mb/s, 10 were sold"; a port with several customers is judged
as today. Tests: `a_sold_speed_that_is_used_is_no_finding`,
`a_port_held_below_what_was_sold_is_one`, `the_finding_names_no_customer`,
`without_the_ledger_nothing_is_different`,
`a_shared_port_is_judged_as_before`.

**The processor of a server that is read over SSH.** One step more in `health`
of `linux.yaml`: `vmstat 1 2`, of whose last line the 15th number is what was
idle; it stands there in every version. It is optional: without `vmstat` the
field stays empty and is never 0. No load average, which says nothing without
the number of processors. Tests:
`a_linux_servers_processor_is_read_over_ssh` (recorded from two versions),
`a_server_without_vmstat_has_no_processor_figure_and_no_error`.

Built in: `first-aid`; `monitor-says`, `planned-work` and `who-has-it` (the
end of a window); `state-words`; `isp-port`; whichever of Cameras S29 and
Places D15 comes first, and `here` (power); `isp-line-now` (the method) and
`follow-ups-2` (the check); `readings` (the processor).

---

## 12. Methods, events and settings added

Where a method exists already only what changes is listed. All go through the
one router; none is reachable only from a screen. "Assistant: never" means
that it stands on the list of what the assistant cannot reach.

*Right* and *reach* are the words of `spec-people.md` ("Which method needs
what"). Until people can sign in they change nothing. A delivery quotes its
rows of this table in its report; whoever builds the table of rights
(`access/table.rs`) copies them, and a method without a row is refused there
to everybody but the person at the machine itself. *Built in* names a
delivery of part 13, or a piece that is being built already (its first table).

| Method | Right, reach | Built in | Audited | Assistant |
|---|---|---|---|---|
| `monitor.outages` | `see`, `narrow` | `parents` | reads | a new tool, `outages` ("what is out, and what hangs on it"), in `last` |
| `monitor.parents.below` | `see`, `dev` | `parents` | reads | by the same tool |
| `monitor.parents.list`, `.suggest`; `metrics.latest` | `see`, `narrow` | `parents` | reads | never |
| `monitor.parents.save` | `arrange`, `dev` | `parents` | yes | never |
| `monitor.scope` | `see`, `narrow` | `base` | reads | never |
| `files.begin`, `.piece`, `.finish`, `.abort` | `field`, `own` | `files` | `finish` | never: a person's pictures |
| `files.get` | `see`, `thing`, and the right of what it belongs to | `files` | reads | never |
| `topology.scene.get`, `topology.gates`, `topology.things.list` | `see`, `narrow` | `maps` | reads | never |
| `topology.scene.save`, `topology.things.save`, `.delete` | `arrange`, `whole` | `maps` | yes | never |
| `locate.check` | `see`, `narrow`; what the person may not ask is `not_known` | `here` | reads | a new tool, `check_host` ("what is wrong with this computer's connection"), in `last` |
| `checks.try` | `ask`, `any` | `kinds` | no: it keeps nothing | never |
| `checks.accept` | `arrange`, `thing` | `kinds` | yes | never |
| `alerts.note` | `shift`, `thing` | `who-has-it` | yes | never: a note is a person's |
| `alerts.unack` | `shift`, `thing` | `notices` | yes | never: `alerts.ack` asks first, giving it back is the person's |
| `alerts.rules.except`, `.unexcept` | `arrange`, `dev` | `who-has-it` | yes | never |
| `notify.audience` | `arrange`, `whole` | `notices` | reads | never |
| `notify.telegram.chats` | `arrange`, `whole` | `notices` | no: it keeps nothing | never: it takes a secret |
| `monitor.readings.list`, `.get` | `see`, `narrow` | `readings` | reads | never |
| `monitor.readings.try` | `ask`, `dev` | `readings` | reads | never |
| `monitor.readings.save`, `.delete` | `arrange`, `whole` | `readings` | yes | never |
| `probe.snmp` | `read` and `ask`, `dev` | `snmp-tool` | no | never |
| `probe.snmp.result` | `read`, `own`; `redact: false` also `unhide` | `snmp-tool` | `redact: false` is | never |
| `tools.oid.search` | `see`, `any` | `snmp-tool` | reads | never |
| `boards.list`, `.get` | `see`, `any` | `wall` | reads | never |
| `boards.save`, `.delete` | `arrange`, `whole` | `wall` | yes | never |
| `changes.unschedule`, `changes.remind` | `apply`, `thing` | `changes` | yes | never |
| `changes.copy` | `propose`, `thing` | `changes` | as a change that is made | never |
| `labs.node.save` | `lab`, `whole` | `lab-files` | yes | never |
| `labs.node.to_change` | `lab` and `propose`, `dev`: the device it was copied from | `lab-to-real` | as a change that is made | never |
| `profiles.try` | `manage`, `whole` | `settings` | when it asks a device | never |
| `profiles.draft` | `manage`, `whole` | `teach` | no: it keeps nothing and asks nobody | never |
| `compliance.policies.scope` | `read`, `narrow` | `twins` | reads | never |
| `config.section_history` | `read`, `dev` | `cfg-changed` | reads | that track's |
| `config.like` | `read`, `dev`; `redact: false` also `unhide` | `another` | `redact: false` is | never |
| `app.backup.list` | `manage`, `whole` | `backup` | reads | never |
| `app.backup.create`, `.add`, `.read`, `.check`, `.delete`, `app.restore.prepare`, `.cancel` | `manage`, `whole`, *proof* | `backup` | yes | never |
| `app.log` | `manage`, `whole` | `backup` | reads | never |
| `sftp.read`, `sftp.write` | `terminal`, `own` | `transfers` | yes | never |
| `tunnels.open` | `terminal`, `dev`, and only at the machine itself | `transfers` | yes | never |
| `tunnels.list`, `.close`; `terminal.send_lines` | `terminal`, `own` | `transfers` | all but `list` | never |
| `devices.retire`, `.unretire` | `arrange`, `dev` | `swap` | yes | never |
| `reports.send`, `notify.send` | `shift`, `whole` | `routines` | yes | never: what leaves the building is a person's |
| `reports.availability` | `see`, `dev` | `devices` | reads | never |
| `probe.dhcp` | `ask`, `whole` | `tools` | like the other probes | never |
| `probe.throughput` | `ask`, `any` | `tools` | yes | never |
| `throughput.start`, `.stop`, `.status` | `automate`, `whole` | `tools` | all but `status` | never |
| `isp.port.sold` | `see`, `narrow`; speeds of a port, without a name or an account | `isp-line-now` | reads | never |
| `insights.vlan`, `insights.vlans` | `see`, `narrow` | `vlans` | reads | a new tool, `vlan` ("where does VLAN 20 go, and where does it stop"), in `last` |

| Method that changes | How | Built in |
|---|---|---|
| `checks.list` | `sort`, `watched`, `filter` over the device as well; rows carry `watched` | `services` |
| `checks.save` | `address` in place of `device_id`; answers `made_device`. The kinds of part 4 | `services`; `kinds` |
| `alerts.list` | `dedup_key`, `query`, and in `state` also `untaken`, `taken`, `snoozed`, `muted`; `behind`, `cause`; rows carry `behind`, `waits_until`, `carries`, `metric`, `about`; `acked_until`, `flaps` | `who-has-it`; `parents`; the last two `notices` |
| `alerts.summary` | `worst`, `untaken`, `taken`, `snoozed`, `muted`; an outage counts once; `behind` | `who-has-it`; the last two `parents` |
| `alerts.raise` | `about: {kind, id}`; `ends_after_s` and `news`; `with_outage` | `base`; `who-has-it`; `parents` |
| `alerts.ack`, `.snooze`, `.resolve` | `author` (`alerts.ack` has it, and `seen`, already); `ids` in place of `id`, and `alerts.ack` also `for_min` | `who-has-it`; the last two `notices` |
| `alerts.rules.save` | `exceptions` that were not sent stay; `threshold` takes `eq` and `ne`; `check_id`; the condition `not_readable`; a scope that is not sent stays; `what_to_do` | `who-has-it`; `base`; `monitor-says`; `base`; `parents` |
| `insights.dismiss` | `ids` in place of `id` | `follow-ups-2` |
| `maintenance.save` | changes only what it is given, and keeps `agreed_ends_at`; four more ways to come again | `planned-work`; `base` |
| `metrics.query`, `.query_many` | `highs`, and with `stats: true` the numbers beside a chart | `readings` |
| `monitor.status`, `monitor.device` | the reasons of devices that cannot be read; what is down inside a window and outside one; outages, `cut_off`, `nobody_told` and problems of channels; `behind` and `parents` | `monitor-says`; `planned-work`; `parents`; `nobody_told` and the channels `notices` |
| `monitor.interfaces` | `since`, `last_up_at`, `in_use` | `ports-say` |
| `notify.channels.save`, `.list` | `again`, `quiet`, `after_min`; the kinds `telegram` and `ntfy`; TLS from the first byte for mail, and port 465 refused until then | `notices`; `routines`, and until then `monitor-says` |
| `changes.create`, `.preview`, `.update` | the intents `save` and `restart`, and `back_at` as a proposal; `login`; `send_file` | `changes`; `logins`; `send-file` |
| `changes.approve` | one typed count for a group of equal plans; `confirm_login`, for a change that brings a new login | `eng-defects`; `logins` |
| `changes.apply` | `at`, `until`, `remind_at`, `back_at` | `changes` |
| `changes.get` | `undo_from` in the result of a device | `changes-page` |
| `changes.list` | `interface`, only with `device_id`: the changes that touched one port | `isp-port` |
| `config.drift` | without a device: one row for each that has an intended configuration | `cfg-all` |
| `config.versions`, `config.get` | the kind `apart` beside `running` and `startup`; also for a device that was put aside | `cfg-all`; `swap` |
| `config.search`, `.diff`, `.export`, `compliance.run` | what a switch keeps apart is taken with the rest; `config.export` hides secrets unless `redact: false` | `twins` |
| `insights.scan`, `compliance.run`, `discovery.scan` | `origin`: who asked, as `config.backup` has it | `follow-ups-2`; `twins`; `shell` |
| `devices.test` | asks SNMP too: `snmp: {ok, sys_name?, error?, elapsed_ms}` | `dev-try` |
| `devices.import` | tabs and semicolons; four more columns; which it did not use | `dev-import` |
| `devices.list`, `devices.get`, and whatever else hands out a device's state | `state.why`; `state.quiet`; `state_word`, which the filter `status` takes too | `monitor-says`; `planned-work`; `state-words` |
| `incidents.update`, `handover.save` | `seen_at`: a `conflict` instead of a colleague's text lost | `desk-incidents`, `desk-handover` |
| `notes.save` | the same | `words` |
| `jobs.list`, `jobs.get` | `failed: [device_id]` | `first-aid`; where it is drawn, `shell` |
| `logs.histogram` | each bucket says whether anything was listening | `follow-ups-1` |
| `runner.get` | results as they come | `follow-ups-2` |
| `runner.export` | `as: "rows"`: the rows of all devices as one table | `templates` |
| `templates.render`, `.apply` | `per_device`; the names that exist when one does not; `until`, for a template with an end; variables of the kind `secret` | `templates`; `routines`; `logins` |
| `triggers.save`, `.list` | a list in `match_payload` is "one of these"; `seen`, `matched`, `last_seen_at` | `routines` |
| `collect.run` | `filter`, as `config.backup` has it, judged when it runs | `monitor-says` |
| `topology.get`, `locate.host` | a thing nobody knows by its chassis number; `Neighbor.chassis` in the collected `neighbors` | `maps`; the field `base` |
| `collect.run`, `collect.get` | the kinds `leases`, `stp`, `stp_ports`, `wireless_clients`, `storage` | their types `base`; read by `leases`, `wireless` and `readings` |
| `overview.get` | the worst five alerts; one row for a window; `upcoming`, `ready` | `desk-figures`; `planned-work`; `wall` |
| `reports.kinds`, `reports.generate` | the kinds other features make (`<feature>.reports`, `<feature>.report`); the kind `growth` | `routines`; `growth` |
| `topology.export` | `title`, `ports`, `list` | `maps` |
| `ipam.address.get`, `ipam.prefix.get`, `ipam.search` | the source `lease`, and until when | `leases` |
| `probe.wol` | `host`, a name or an address, in place of the MAC; `via`, a router that sends it | `tools` |
| `search.query` | service checks, and ports by what is written on them, among what it asks | `finding` |

| Event | When | Who may hear it | Built in |
|---|---|---|---|
| `monitor.outages.changed` `{alert_id, device_id, total}` | an outage begins, grows or ends | `see`, `dev` | `parents` |
| `alerts.raised`, the alert | a firing notice went out (three places count on this event today, and nothing sends it) | `see`, `dev` | `parents` |
| `topology.changed` `{reason: "scene", view}` | a map was drawn on | `see`, `whole` | `maps` |
| `probe.snmp.rows` `{job_id, run_id, rows, total}` | a walk goes on | `see`, `job` | `snmp-tool` |
| `boards.changed` `{id}` | a board was saved or deleted | `see`, `any` | `wall` |
| `runner.device` `{run_id, result}` | one device of a run is done | `read`, `job` | `follow-ups-2` |

| Series the monitor records | For | Built in |
|---|---|---|
| `own.<key>` | a reading of one's own (part 6) | `readings` |
| `storage.used_pct` | a disk, by its name (part 6) | `readings` |
| `if.in_bcast_pps`, `if.out_bcast_pps` | broadcasts, by port (11.14) | `readings` |

| Setting | Default | Written with | Built in |
|---|---|---|---|
| `monitoring`: `one_notice_per_outage`, `root_device_id`, `parents_from_map`, `outage_wait_s`, `outage_settle_s` | on, none, `fill`, 60, 180 | `arrange` | `parents` |
| `monitoring`: `flap_count`, `flap_window_min`, `flap_quiet_min` | 4, 60, 15 | `arrange` | `parents`, used by `notices` |
| `monitoring`: `messages_not_wanted` | off | `arrange` | `parents`, asked by `notices` |
| `monitoring`: `retention_days_raw`, `retention_days_fine`, `retention_days_rollup` | 2 (says 7 today), 30 (new), 365 | `manage`: what was kept goes away | `readings` |
| `insights`: `wanted_versions` | none | `arrange` | `follow-ups-2` |
| `ops`: `search_domain` | empty | `arrange` | `finding` |
| `access`: `address` (the plan for people brings the same) | empty: notices hold no link | `manage` | `notices` |
| `general`: `pinned` | none | everybody for themselves | `addresses` |
| `general`: `ready_dismissed` | none | `manage` | `wall` |
| `files`: `max_total_mb` | 4,096 | `manage` | `files` |
| `backup`: `every`, `at`, `keep` | `off`, `03:10`, 7 | `manage` | `backup` |

`hostkeys.refused`, `vault.set_password` and the rest of the way back in are
in `spec-way-back-in.md`.

---

## 13. Build plan

Fifty-two deliveries, each a working thing with its tests, its documents and
its screenshots, and beside them what is being built from this document
already. **No two that may be built side by side own the same file** (checked
by a script over these tables): where one of a wave needs another of the same
wave it starts from what that one merged, and all the others of a wave can be
built at the same time. A file named in two waves is handed on in the same
way. "One line in" are places where a delivery registers itself — a `mod` and
a call in a crate's `lib.rs`, a route, a component in a page — and touches
nothing else there; two such lines beside each other are the merge's business.

Shared by all and edited by none: `crates/nocturne-suite/**`, the assistant's
`boundary.rs`, the workspace's `Cargo.toml`, `docs/STATUS.md`, `README.md`,
`.github/**`. A delivery's report says what it needs in them. Known already:
`image` (png, jpeg, webp) for `files`; `minijinja`'s feature `fuel` for
`follow-ups-2`; `winping-rs` =0.11.0 for `echo`; the methods of part 12 for the
suite's test and the boundary.

A test that exists and says how things were (a second click that opens, a
method that answered `newest` only) is changed by the delivery that changes
the behaviour, in the same commit, and named in its report. A test file that
several want belongs to one of them in each wave: it stands under *Owns*; the
others hand their lines over.

Sizes: **S** a few files; **M** one crate or one screen; **L** several crates,
or a new part of an engine.

### What is being built already

As of 25 December. What one of these leaves out of the parts it names is built
by the delivery in the last column, which begins by comparing the part with
what was merged. Its tests carry the names given here.

| Id | From this document | Goes on in |
|---|---|---|
| `vault` | 11.1 whole (`spec-way-back-in.md`); that a poll which asked nobody does not wipe the reason (2) | `monitor-says`; `shell` lists the refused keys in the bell |
| `alerts`, `alerts-5` | nothing; `spec-local-alerts.md`, on which part 5 rests | `who-has-it`, `notices` |
| `snmp-l2` | nothing; tables of a switch over SNMP, every hour by themselves, and the one session everybody shares | `base`, `snmp-tool` |
| `discovery` | nothing; its screen | `last` (11.13 no. 22) |
| `guard`, `eng-names`, `eng-words`, `eng-defects` | part 9: defects 1 to 5 and 7, and that a right change is not undone; one typed count for a group of equal plans; why a device could not be planned; how a way back describes itself; the target of *Mirror a port* (11.14) | `changes-page`, `changes` |
| `dev-login`, `dev-try`, `dev-import`, `dev-page` | 11.3: the login a device is monitored with; *Check it works*, with its stages, *Cancel* and a login that is corrected in place; importing devices: what a column means, the sites and roles in use, one device twice, `ProxyJump`; uptime, notes, the search box of a table; *Remote desktop* and *VNC* | `monitor-says`, `devices` |
| `desk-handover`, `desk-incidents`, `desk-figures` | 11.7: the handover, what is typed in Operations, two people in one incident, its three addresses. 11.13 nos. 5 and 10; windows, handovers and alerts in the search (11.4); reports by building and role, as a page, on the reader's clock | `who-has-it`, `planned-work`, `words`, `routines`, `wall` |
| `apart-labs`, `apart-end`, `apart-again` | 10j without its last rule; a lab and the real network kept apart on the map, in a path and in the findings; the card of a found host with its neighbour and what changed on its port; ports by what is written on them; how old the tables are that a path rests on | `follow-ups-2`, `here`, `maps` |
| `ipam-true`, `ipam-ranges` | 11.13 nos. 3, 4 and 21; who had an address, and how full a range is | `here`, `leases` |
| `cfg-versions`, `cfg-changed`, `cfg-rules`, `cfg-all` | 11.10 whole; what a switch keeps apart, as a kind of version (10o); `config.section_history` (11.19) | `here`, `twins`, `addresses` |
| `sim`, `lab-true`, `lab-packets`, `lab-files`, `lab-design` | 10b; 11.8 without the switch in the header and without what was tried coming back as a draft; 11.9 whole; what to try with the demo network (11.21) | `twins`, `lab-to-real`, `addresses` |
| `isp-right-bills` to `isp-history` | nothing; the ISP edition's own list, and *Customers behind this* (2) | `addresses` |
| `flakes` | nothing; small repairs in files that deliveries here want | |
| radio B1b to B3, K0, L1, K1a, K2 | nothing; `spec-radio.md` | `base`, `changes-page`, `services` |
| Places D1 | nothing; `spec-physical.md` | `files`, whose step of `SCHEMA` comes after its own |

Those that are built before `pieces` use what there is, a page's own row
instead of `app/Named`, a list's own sentence instead of `design/CutLine`.
`addresses` goes over every page once and puts the shared pieces in.

### At once: what the testers met

| Delivery | What | Owns | One line in | Needs | Size |
|---|---|---|---|---|---|
| **`first-aid`** Eleven small repairs | What people met every shift, a few lines each (11.26). It goes first of all and owns nothing: the deliveries below that name the same points find them done | — | `ui/src/pages/terminal/{index, SessionList}.tsx`; `ui/src/pages/automation/Templates.tsx`; `ui/src/pages/changes/{useChangeJob.ts, ChangeList.tsx}`; `ui/src/pages/monitoring/{Interfaces, RuleDrawer}.tsx`; `ui/src/pages/monitoring/vocab.ts`; `crates/nocturne-monitor/src/rules.rs`; `crates/nocturne-app/src/jobs.rs`; `crates/nocturne-ai/src/error.rs` | — | S |
| **`monitor-says`** Down says why | A fault in one direction only, first of all. Then: why a device is down; one that answers and cannot be read is not called down; no loss where echoes are dropped; what is old says so; a device is read once when it is added, and a night covers what is there that night; a pattern in words (part 2 *Down says why*, 10m, 10p, 11.3, 11.13 no. 17) | `crates/nocturne-monitor/src/{why, poll, rules, state, status, model, db, lib}.rs`; `crates/nocturne-monitor/src/tests/says.rs`; `crates/nocturne-app/src/{model, collect}.rs`; `ui/src/pages/monitoring/{Device, Health, StatusStrip}.tsx`; `ui/src/pages/monitoring/vocab.ts`; `ui/src/api/types/{monitor, core}.ts`; `docs/dev/features/monitor.md`; `ui/tests/{monitoring.spec, monitoring.shots}.ts` | `inventory.rs` of the core; the header of a device's page; `notify.rs` of the monitor: port 465 | `alerts`; `vault` (`poll.rs`); `snmp-l2`; `apart-labs` (`model.rs` of the core); `dev-import` (`inventory.rs`, `core.ts`); radio K1a (`monitor.ts`) | L |
| **`ports-say`** Ports, and since when | Which ports are in use, since when each is what it is, both ends of a cable, the names a device itself uses, a filter that is in the address (10e, 11.6) | `crates/nocturne-monitor/src/{interfaces, read, ifindex}.rs`; `crates/nocturne-monitor/src/tests/ports.rs`; `crates/nocturne-drivers/src/ifname.rs`; `crates/nocturne-app/src/snmp/interfaces.rs`; `ui/src/pages/monitoring/{Interfaces, InterfaceDrawer}.tsx` | `model.rs` of the monitor | `monitor-says`; `eng-names` (`ifname.rs`) | M |
| **`planned-work`** Planned work | A window that begins early and runs over, its band, its row on the overview and its one alert at the end; a device in a window looks like one (part 2 *Planned work looks planned*, 11.14) | `crates/nocturne-monitor/src/maintenance.rs`; `crates/nocturne-monitor/src/tests/windows.rs`; `ui/src/pages/monitoring/{MaintenanceDrawer, WindowBand, Windows}.tsx`; `crates/nocturne-ops/src/overview.rs`; `ui/src/pages/overview/**`; `ui/tests/{overview.spec, overview.shots}.ts` | monitor: `state.rs`, `status.rs`, `rules.rs`; `StatusStrip.tsx`, `Rules.tsx` and `index.tsx` of Monitoring | `monitor-says`; `desk-figures` (the overview) | M |
| **`who-has-it`** Who has it | Who has an alert, with name and notes; was it here before; not for this one; one hand on the telephone; whom to call; the customers behind it; one number for what nobody has; events that end; what the rules say of labs (part 2 *Whose line it is*, 5, 10n, 11.4, 11.6, 11.7, 11.13 no. 5, 11.14); the second look before a held alert is sent (11.26) | `crates/nocturne-monitor/src/{alerts, exceptions}.rs`; `crates/nocturne-monitor/src/tests/who.rs`; `ui/src/pages/monitoring/{Alerts, AlertDrawer, Rules}.tsx`; `ui/src/app/LocalAlerts/AckDialog.tsx`; `ui/src/lib/author.ts` | monitor: `model.rs`, `rules.rs`, `lib.rs`; the pages of Operations: where the name was | `monitor-says`; `desk-handover` (the name) | L |
| **`changes-page`** The page of a change | Choosing devices, one card for equal plans and one count typed for them, an approval that never covers what is approved, messages that say what happened, all that was sent (part 9 *The page of a change, repaired first*) | `ui/src/pages/changes/**`; `ui/tests/{changes.spec, changes.shots}.ts` | the bar of Devices: *New change…*; the engine of changes: `undo_from` (`model.rs`, `apply.rs`) with its type in `changes.ts`, and the level of a step's line (11.2) | radio K2; `eng-defects` (the count for a group; the crate) | M |
| **`terminal`** The terminal, repaired first | A paste that gives the keyboard back, a name and Enter, one session for a double click, a login that says how long it waited (11.12 *Repaired first*) | `ui/src/pages/terminal/**` but `assistant.ts`; `ui/src/design/overlay/**`; `ui/tests/{terminal.spec, terminal.shots}.ts` | `session.rs` of the drivers | radio K0, L1; `vault` | S |
| **`assistant-page`** The conversation | A planned change as a card that stays open, places that exist, the room a local model has, a name of a model that was typed (11.18, 10p) | `ui/src/pages/assistant/**`; `crates/nocturne-assistant/src/providers.rs`; `crates/nocturne-ai/src/{error, provider/openai}.rs`; `docs/dev/features/assistant.md`; `ui/tests/{assistant.spec, assistant.shots}.ts` | `turn.rs` and `tools/` of the assistant: sentences, and the two tests that repeat them (`conversation.rs`, `providers_rpc.rs`) | `flakes`; `vault`; `eng-names` (a port in a tool's own words); radio K0, L1 | M |
| **`templates`** Templates, and rows | Saved once and applied at once, every name with its value, a value for each device, all rows in one table, the ready-made changes that were missing (11.14 *One port, changed*, 11.25) | `ui/src/pages/automation/{Templates, Variables, RunDevices, RunView}.tsx`; `crates/nocturne-automation/src/{templates, render, runner, compare, builtins}.rs`; `crates/nocturne-automation/src/builtins/**`; `ui/src/api/types/automation.ts`; `ui/tests/{automation.spec, automation.shots}.ts` | — | radio K0, L1 | M |
| **`echo`** A ping that starts no program | Windows is asked for an echo directly; the program stays as the last way (11.13 no. 27) | `crates/nocturne-netprobe/src/ping/**`; `crates/nocturne-netprobe/Cargo.toml`; `docs/dev/spec-netprobe.md` | — | — | S |

`monitor-says` goes before the three that need it, and writes what they fill
in, so that these can be built side by side: `DeviceState.why` and `.quiet`
with `Why`, `WhyKind` and `Quiet` (2); `IfStatus.since`, `.in_use`,
`.last_up_at` and their columns (10e); a window's `agreed_ends_at`;
`Alert.behind` with `Behind` and `Cause` (11.26);
`Condition::NotReadable`; and all of it in `core.ts` and `monitor.ts`.
`who-has-it` writes `Alert.added`, `.closed_note`, who did what (`by`) and
`AlertRule.exceptions`. The other five share nothing with these four and go as
soon as their crate or their page is free. For every new field the rule under
`base` holds: it may be missing.

### Before the others

| Delivery | What | Owns | One line in | Needs | Size |
|---|---|---|---|---|---|
| **`base`** The contract first | The fields, kinds and types several deliveries share, and the evaluation of the three comparisons that need no screen; what a scope covers, and windows that come again (11.14); the number a neighbour says beside its name (11.13 no. 26); from parts 1, 2, 4, 5, 6, 10d, 10g, 11.16 and 11.20 what is listed below the table. Nothing a person sees changes | `crates/nocturne-monitor/src/{model, scope, maintenance}.rs`; `crates/nocturne-monitor/src/tests/scope.rs`; `crates/nocturne-app/src/{model, profiles}.rs`; `crates/nocturne-drivers/src/model.rs`; `ui/src/api/types/{monitor, core}.ts` | monitor: `alerts.rs` (`about`, `said`), `notify.rs`, `rules.rs`, `lib.rs` (`monitor.scope`); `collect.rs` of the drivers, the `neighbors` of five profiles, `snmp/neighbors.rs` of the core; `devices.rs` of the lab (`LabRef`) | `monitor-says`; `planned-work` (`maintenance.rs`); `who-has-it` (`alerts.rs`); `snmp-l2` (`snmp/neighbors.rs`); radio B3 (the collector, the profiles) | M |
| **`pieces`** The pieces every page uses | What a page offers while it is closed, an address for every kind of thing, names that are links, the menus of a device and of a port, which devices a thing covers, a form from a template, a list that was cut, unsaved work (10b, 11.3, 11.7, 11.13 no. 17, 11.14). Listed below the table | `ui/src/app/{offers, links, unsaved}.ts`; `ui/src/app/{pickers, DeviceMenu, PortMenu, TemplateForm, ScopeForm, Named}/**`; `ui/src/design/{Kept, CutLine}/**`; `ui/src/pages/monitoring/MaintenanceDrawer.tsx`; `ui/src/pages/automation/Variables.tsx` | `AppShell.tsx` reads the offers | `base`; `alerts` (`AppShell.tsx`); `templates` (`Variables.tsx`) | M |
| **`state-words`** One word for a device's state | The word is said once, in the core, and drawn once, in the interface; every list, the map, the terminal and the overview use it (11.26) | `crates/nocturne-app/src/{state_word, inventory}.rs`; `crates/nocturne-topology/src/{model, data}.rs`; `crates/nocturne-topology/src/export/**`; `ui/src/app/deviceState.ts`; `ui/src/app/DeviceStateMark/**`; `ui/src/pages/devices/{device.ts, DeviceList.tsx, DeviceDetail.tsx, Facets.tsx}`; `ui/src/pages/topology/{Inspector, Canvas, Legend}.tsx`; `ui/src/pages/terminal/{inventory.ts, SessionList.tsx}`; `ui/src/pages/monitoring/{Health, Device}.tsx`; `ui/src/pages/overview/overview.ts` | `vocab.ts` of Monitoring; `core.ts`, `topology.ts` | `monitor-says` (the fields); `planned-work` (`quiet`); `apart-again` and `dev-page` (their pages); `terminal` | S |

**What `base` writes.** Every new field may be missing: the structures carry
`serde(default)`, so what was stored yesterday is still read. New fields stand
at the end of their structure, so that a merge with work that is under way is
two additions beside each other.

| File | New |
|---|---|
| `nocturne-monitor/src/model.rs` | `Alert`: `waits_until` (part 2); `flaps`, `clear_since`, `acked_until`, `said` (5); `metric` (6); `about` (11.13 no. 2). `Channel`: `again` with `Again`, `quiet`, `after_min` (5). `Op`: `Eq`, `Ne` (6). `CheckAlertState`: `Expiring`, `Changed`, `OtherWarning` (4). `Condition::CheckState` and `CheckState`: `check_id` (1). `DeviceRecord`: `first_failed_at`, `down_since` (2). `AlertRule`: `what_to_do` (11.14). `Recurrence`: `daily`, `weekdays`, `monthly`, `monthly_weekday` (11.14) |
| `rules.rs`, three arms | what `eq` and `ne`, `check_id` and the three words of a check decide |
| `scope.rs`, `maintenance.rs` | `monitor.scope`; a `scope` that was not sent stays; windows that come again, on the clock of the machine (11.14) |
| `nocturne-app/src/{model, profiles}.rs` | `LabRef.source_profiles`; `secret_patterns` (10g) |
| `nocturne-drivers/src/model.rs` | the kinds `leases` with `Lease` (11.14), `stp` with `Stp` and `stp_ports` with `StpPort` (11.16), `storage` with `Storage` (6), `wireless_clients` with `WirelessClient` (11.20); `Neighbor.chassis`, read where the number is given (11.13 no. 26) |
| `api/types/monitor.ts` | the same, and what the methods of parts 1, 2, 4, 5, 6 and 11.14 take and answer |
| `api/types/core.ts` | `AppInfo.local_access` (10d), a kind of data as any text (10e), `LabRef.source_profiles` (10g) |

Its tests: `an_alert_stored_before_reads_with_the_new_fields_empty`, those of
part 4 about the three words, and of 11.14:
`what_the_form_counts_is_what_the_rule_judges`,
`a_window_for_one_device_stays_for_one_when_its_end_is_moved`,
`the_second_tuesday_is_the_second_tuesday`,
`a_window_at_ten_stays_at_ten_when_the_clocks_change`.

**What `pieces` writes.**

| File | New |
|---|---|
| `app/links.ts` | the address of each kind of thing: a device and its tab, an alert, a change, a configuration and the version beside it, an incident, a finding, a map, a lab, an address, a log query, and what an alert is `about`. What has no address of its own before 11.7 answers the page it is on |
| `app/unsaved.ts` | `useUnsaved(dirty, name)`: closing, going elsewhere and reloading ask (11.7) |
| `app/pickers/` | a device (one or several, with a sentence at those that cannot be chosen), a port of a device as the device spells it, a host |
| `app/DeviceMenu/`, `app/PortMenu/` | the menus of 11.3 and 11.14, with what the pages of a device and of its ports offer today |
| `app/Named/` | `DeviceName`, `PortName`, `AddressName`, `MacName` and `openPort` (11.3) |
| `app/ScopeForm/` | which devices something covers, and how many that are (11.14); `MaintenanceDrawer.tsx` uses it at once, because its form does harm today |
| `app/TemplateForm/` | a form from the variables a template declares, moved here from the Templates page; ports and VLANs of the device to choose from (11.14) |
| `design/Kept/` | the last good answer, the error, and since when (10b) |
| `design/CutLine/` | the line under a list that was cut (*Rules every part keeps*) |
| `app/offers.ts` | what a page offers while it is closed: |

```ts
// Read once at the start: import.meta.glob('/src/pages/**/offers.ts', { eager: true }).
// Such a file exports `offers` and imports nothing of its page, which stays out of the first load.
export interface Offers {
  requires?: string[];                       // methods; without one of them nothing here is offered
  commands?: Array<Omit<Command, 'run'> & { to: string }>;       // an address, `?do=…` for a dialog (11.4)
  deviceActions?: Action<Device[]>[];        // group: 'open' | 'look' | 'change' | 'record' (11.3)
  deviceTabs?: Tab[];                        // a tab on the page of a device (11.3)
  deviceColumns?: Column[];                  // a column in the list of devices, asked for all its rows at once
  portActions?: Action<Port>[];              // the menu of one port of one device (11.14)
  portView?: { order: number; view: View<{ port: Port; onClose(): void }> };  // what the one drawer of a port shows; the highest order wins
  searches?: SearchSource[];
  keys?: Array<{ scope: string; keys: Array<{ keys: string; label: string }> }>;
}
export type View<P> = () => Promise<{ default: ComponentType<P> }>;           // loaded when it is opened
export interface Tab { id: string; label: string; order: number; requires?: string[]; view: View<{ device: Device }> }
export interface Column {
  id: string; label: string; requires?: string[];
  values(ids: string[], signal: AbortSignal): Promise<Record<string, { text: string; to?: string }>>;
}
export interface Port { deviceId: string; device: string; interface: string; profile: string }
export interface Action<T> {
  id: string; label: string; icon: LucideIcon; group: string; order: number;
  requires?: string[];
  first?: boolean;                           // one of the seven in the menu itself; the others are under More… (11.3)
  /** `false` is not shown; a sentence is shown, and says why it cannot be done. */
  offered(on: T): boolean | string;
  // One of the three:
  to?(on: T): string;                        // go there
  run?(on: T): Promise<void>;                // do it; what fails becomes a toast
  dialog?: View<{ on: T; onClose(): void }>;
}
export interface SearchSource {
  id: string; group: string; icon: LucideIcon; requires?: string[];
  search(text: string, signal: AbortSignal): Promise<Hit[]>;
}
export interface Hit { title: string; detail?: string; to: string; actions?: Array<{ label: string; to: string }> }  // actions: with the right arrow (11.4)
```

Its tests: `an_offer_imports_nothing_of_its_page` (over the sources, as
`roads.test.ts` does), `an_action_without_its_method_is_not_offered`,
`an_action_that_is_not_possible_says_why`,
`a_devices_menu_has_seven_entries_and_the_rest_one_step_away`,
`a_scope_that_covers_nothing_says_so`,
`a_window_over_everything_says_how_many_it_silences`,
`a_list_that_was_cut_says_so`.

### First wave

| Delivery | What | Owns | One line in | Needs | Size |
|---|---|---|---|---|---|
| **`shell`** Jobs, the bell, and a second tab | The jobs drawer, a job that did half, the bell, messages that cover nothing, badges on every page, a tab without the token (11.2, 11.13 no. 5, 11.15) | `ui/src/app/{TokenGate, JobsDrawer, StatusBar}/**`; `ui/src/design/Toast/**`; `ui/src/api/token.ts`; `ui/src/app/Header/Notifications.tsx`; `ui/src/app/{builtins, navBadges}.ts`; `crates/nocturne-app/src/jobs.rs`; `ui/src/pages/settings/Security.tsx`; `docs/dev/spec-server.md`; `ui/tests/{shell.spec, shell.shots}.ts` | `AppShell.tsx`; `scan.rs` of Discovery: `origin` | `pieces`; `vault`; `alerts` (`design/Toast`); `discovery` (`scan.rs`) | M |
| **`services`** Services | The Services tab, finding services, the rule about checks, the filters of `checks.list`; the form of a rule thinks in minutes and megabits; the old address of a device (part 1, 11.3, 11.13 no. 17) | `ui/src/pages/monitoring/services/**`; `ui/src/pages/monitoring/{index, RuleDrawer, Device}.tsx`; `ui/src/pages/monitoring/{vocab, offers}.ts`; `crates/nocturne-monitor/src/checks/{store, rpc}.rs`; `crates/nocturne-monitor/src/tests/{check_definitions, check_watching}.rs`; `ui/tests/services.spec.ts` | — | `pieces`; radio K1a (`index.tsx`) | M |
| **`parents`** One alert for an outage | Parents, outages, the tree, the same event seen from two ends, what an alert carries and leads to, `metrics.latest`, the event `alerts.raised` (part 2, titles and settings of 5, 6, 9 no. 2, 11.13 nos. 1, 2, 11.14) | `crates/nocturne-monitor/src/{parents, outages, titles, alerts, rules, poll, scheduler, state, status, settings, db, metrics, lib}.rs`; `crates/nocturne-monitor/src/tests/{outages, rpc, lifecycle, qos}.rs`; `ui/src/pages/monitoring/parents/**`; `ui/src/pages/monitoring/{Health, Alerts, AlertDrawer, StatusStrip}.tsx`; `ui/src/pages/monitoring/data.ts`; `docs/dev/features/monitor.md`; `ui/tests/{outages.spec, monitoring.spec, monitoring.shots}.ts` | `Device.tsx` of Monitoring | `pieces`; `eng-defects` (`carries_others`); `state-words` | L |
| **`changes`** Save, restart, at a time | The two operations, applying at a time, a change with an end, editing a draft, a ready-made change for one port, what the repaired engine says, *From a template*, one of ten devices taken back (part 9, 10g, 11.13 no. 16 and *What no screen sends*, 11.14) | `crates/nocturne-changes/{src, tests}/**`; `crates/nocturne-drivers/src/{profile, session, policy}.rs`; `crates/nocturne-drivers/profiles/**`; `docs/profiles.md`; `docs/dev/features/changes.md`; `ui/src/pages/changes/**`; `ui/src/api/types/changes.ts`; `ui/src/api/parameters.test.ts`; `ui/tests/{changes.spec, changes.shots}.ts` | a button in `Backups.tsx` of Config | `pieces`; `changes-page`; `eng-defects`; `terminal` (`session.rs`); radio B3 (the profiles) | L |
| **`devices`** One page for a device | Its tabs and its menu, the bulk bar, every kind of data, the terminal by address and `F6`, how long it was up, the customers behind it (2, 10e, 11.3, 11.14) | `ui/src/pages/devices/**`; `ui/src/pages/terminal/index.tsx`; `ui/src/pages/automation/{index, RunTab}.tsx`; `crates/nocturne-ops/src/reach.rs`; `ui/tests/devices.spec.ts` | `lib.rs` of ops | `pieces`; `dev-page` (the form, the test, the import of a list); `discovery` (`DeviceList.tsx`); `desk-figures` (`reach.rs`); `terminal` (`terminal/index.tsx`); `state-words` | M |
| **`qos`** Quality of service on the screen | The one drawer of a port, quality of service in it and in the table, the menu of a port (10e, 11.3, 11.14) | `ui/src/pages/monitoring/{Interfaces, InterfaceDrawer}.tsx`; `ui/src/pages/monitoring/qos/**`; `crates/nocturne-monitor/src/interfaces.rs`; `docs/dev/spec-qos.md`; `ui/tests/qos.spec.ts` | — | `pieces`; `ports-say` | M |
| **`here`** What is wrong here? | One answer about a computer's connection, from its port to its router (11.19); *power* leads to the port's own dialog (11.26) | `crates/nocturne-topology/{src, tests}/check.rs`; `ui/src/app/WhatIsWrong/**`; `ui/src/api/types/check.ts`; `ui/tests/here.spec.ts` | `lib.rs` of the topology; the card of a found host, the drawer of a port, `app/Named`: its button | `pieces`; `apart-again` (the card of a host); `ipam-true` (who had the address); `cfg-changed` (`config.section_history`) | M |
| **`follow-ups-1`** Who looked, and what was heard | Detections count subjects; an alert of the log ends, and one change by hand is one alert; a trickle of log lines; when a receiver listened; around a line, who says most, bursts; a log as a file, a rule from a line; a restart that belongs to an outage (2, 10f, 10h, 10n, 10p, 11.6, 11.13 nos. 8, 9, 25); "was changed on its console" when user and line are one word: `a_change_on_the_console_is_said_once` | `crates/nocturne-{detect, logs}/src/**`; `ui/src/pages/logs/**`; `ui/src/api/types/{logs, detect}.ts`; `docs/dev/features/{detect, logs}.md`; `ui/tests/{logs.spec, logs.shots}.ts` | — | `guard`; `vault`; `flakes` | L |
| **`follow-ups-2`** Limits and judgements | Work limits for expressions; one alert for a habit; runs as they come; the version you want; findings several at once; again for those that did not answer; one device entered twice (2 *what flaps*, 9 *Save it…*, 10d, 10e, 10i, 10j, 10p, 11.3, 11.13 nos. 7, 14, 15, 19, 11.14); a class held at the speed that was sold is no finding (11.26) | `crates/nocturne-drivers/src/expr.rs`; `crates/nocturne-{automation, insights}/src/**`; `ui/src/pages/automation/{RunView, RunDevices, Compare}.tsx`; `ui/src/pages/automation/{useRun, comparison}.ts`; `ui/src/pages/insights/**`; `ui/src/api/types/{insights, automation}.ts`; `docs/dev/features/{insights, automation}.md`; `ui/tests/{insights.spec, insights.shots}.ts` | — | `base` (for `about`); `pieces`; `templates`; `apart-end`; radio B3 (`expr.rs`) | L |
| **`twins`** What a twin must hide | The secrets of a twin's source everywhere; what a switch keeps apart is searched, compared and judged with the rest; an export hides secrets unless told; what a policy covers (10f, 10g, 10o, 10p, 11.14); a restored version brings its VLANs along: `a_restored_version_brings_its_vlans_back` | `crates/nocturne-lab/src/{devices, redact}.rs`; `crates/nocturne-config/src/**`; `crates/nocturne-config/tests/redaction.rs`; `crates/nocturne-terminal/src/platform.rs`; `crates/nocturne-ops/src/redact.rs`; `crates/nocturne-assistant/src/redact.rs`; `docs/dev/features/config.md` | — | `base` (`source_profiles`); `cfg-all`; `lab-files`; radio K0, L1; `flakes` (the assistant) | M |
| **`words`** Text and types | One rule for text that turns text; types as the wire has them, and the scripts that watch them and the engine's sentences; copying without https; the audit trail as a file; two people on one note; what the tests inherit (10a, 10d, 10k, 10p, 11.6, 11.7) | `ui/src/lib/{visible, clipboard}.ts`; `ui/src/design/{Shown, Table, KeyValue, Panel, Drawer, Dialog, Badge, Menu}/**`; `ui/src/app/Header/pageHeader.ts`; `ui/src/pages/ops/**`; `crates/nocturne-ops/src/notes.rs`; `ui/src/pages/assistant/Shown.tsx`; `ui/src/pages/assistant/request.ts`; `ui/src/api/types/topology.ts`; `crates/nocturne-app/tests/sentences.rs`; `ui/scripts/**`; `ui/tests/support/backend.ts`; `ui/tests/{ops.spec, print.spec, ops.shots}.ts` | `design/Toast` | `pieces`; `desk-figures` (the pages of Operations); `apart-again` (`topology.ts`); `assistant-page` (`Shown.tsx`) | M |
| **`files`** A place for pictures | The store, its methods, and picking a picture (part 3) | `crates/nocturne-app/src/{files, store, app}.rs`; `crates/nocturne-app/Cargo.toml`; `ui/src/lib/files.ts`; `ui/src/design/FileDrop/**`; `ui/src/api/types/files.ts`; `docs/dev/features/files.md`; `THIRD-PARTY-NOTICES.md` | `lib.rs` of the core; its step of `SCHEMA` comes after that of Places D1 | — | M |
| **`snmp-tool`** Looking into a device | The walk, names as one types them, devices named by a name; the tools offered in a device's menu (part 7, 11.13 *What no screen sends*, 11.14) | `crates/nocturne-toolbox/src/**`; `crates/nocturne-snmp/src/names.rs`; `crates/nocturne-app/src/snmp/session.rs`; `ui/src/pages/tools/**`; `ui/src/api/types/toolbox.ts`; `docs/dev/features/toolbox.md`; `ui/tests/{tools.spec, tools.shots}.ts` | — | `snmp-l2`; `flakes` | M |

### Second wave

| Delivery | What | Owns | One line in | Needs | Size |
|---|---|---|---|---|---|
| **`notices`** Until somebody has it | Again, the next one, quiet hours, a rise, up and down, taking back, who hears it; *I have it*, several at once, what to do; Telegram, ntfy and Teams as it is now; a link to the alert (part 5, 11.14, 11.15) | `crates/nocturne-monitor/src/{notices, titles, messengers, what_to_do, alerts, notify, status, scheduler, db}.rs`; `crates/nocturne-monitor/src/tests/{notices, notifications}.rs`; `ui/src/pages/monitoring/{ChannelDrawer, Rules, Alerts, AlertDrawer, WhoHears, WhatToDo, StatusStrip}.tsx`; `ui/src/pages/monitoring/channelForm.ts`; `ui/src/design/Prose/**`; `ui/src/pages/assistant/markup.ts`; `ui/src/app/LocalAlerts/{memory, schedule}.ts`; `ui/src/app/LocalAlerts/{Strip, AckDialog}.tsx`; `docs/dev/features/monitor.md`; `ui/tests/{monitoring.spec, monitoring.shots}.ts` | monitor: `model.rs` (two kinds of channel), `lib.rs`; `RuleDrawer.tsx` | `parents`; `assistant-page` (`markup.ts`) | L |
| **`kinds`** More to check | UDP, mail, databases, file servers, who hands out addresses, words in a page, slow answers, answers that changed, a certificate in words (part 4, 11.14) | `crates/nocturne-netprobe/src/**`; `crates/nocturne-monitor/src/checks/**`; `ui/src/pages/monitoring/services/**`; `docs/dev/spec-netprobe.md`; `ui/tests/services.spec.ts` | two built-in rules in `rules.rs` | `services`; `echo` (`ping/`); `flakes` (`tls.rs`); `snmp-tool` (an object as a check) | L |
| **`readings`** Any object, charted | Named readings, rules on states, disks and printers, charts with an address, their numbers and peaks, broadcasts, how often the tree changed, how long samples are kept (part 6, 11.14, 11.16); the processor of a server read over SSH (11.26) | `crates/nocturne-monitor/src/{readings, poll, read, rules, metrics, settings}.rs`; `crates/nocturne-monitor/src/readings.yaml`; `crates/nocturne-monitor/src/tests/readings.rs`; `crates/nocturne-app/src/store.rs`; `crates/nocturne-app/src/snmp/storage.rs`; `crates/nocturne-snmp/src/oids.rs`; `crates/nocturne-drivers/profiles/linux.yaml`; `ui/src/pages/monitoring/readings/**`; `ui/src/pages/monitoring/{Charts, MetricChart, RangePicker, RuleDrawer}.tsx`; `ui/src/pages/monitoring/{vocab, series}.ts`; `ui/src/design/TimeSeriesChart/**`; `docs/dev/spec-readings.md`; `ui/tests/readings.spec.ts` | monitor: `lib.rs`, the call in `scheduler.rs`; `snmp/mod.rs` of the core; what `df` printed, among the recordings of the drivers | `services`; `parents`; `ports-say` (`read.rs`); `files` (`store.rs`); `changes` (the profiles); `snmp-tool` (the names of objects) | L |
| **`maps`** Maps people draw on | Scenes, things, maps in maps, live values, hovering, what changed, a drawing for the binder, whom to call; sixty things with one name (part 3, 9 no. 2, 10a, 11.13 nos. 13, 26, 11.14) | `crates/nocturne-topology/src/**` but `settings_check.rs`; `ui/src/pages/topology/**`; `ui/src/api/types/topology.ts`; `ui/src/design/Viewport/**`; `docs/dev/features/topology.md`; `ui/tests/{maps.spec, maps.shots, topology.spec, topology.shots}.ts` | — | `files`; `parents`; `here` (the crate); `words` (`topology.ts`); `state-words` | L |
| **`settings`** Every setting has a screen | The sections, checked where they are written; key pairs; a device type tried before it is saved (11.5, 11.13 *What no screen sends*) | `ui/src/pages/settings/{index, parts, Credentials, General, DeviceTypes}.tsx`; `ui/src/pages/settings/sections.ts`; `ui/src/pages/settings/sections/**`; `crates/nocturne-{assistant, automation, changes, config, detect, discovery, ipam, lab, logs, monitor, ops, terminal, toolbox, topology}/src/settings_check.rs`; `crates/nocturne-app/src/{profiles, testing, settings}.rs`; `ui/tests/settings.spec.ts` | `lib.rs` of each feature crate: the module and its call; tests that store a value out of its range | `shell` (`Security.tsx`) | M |
| **`finding`** Finding and going | The palette finds things, ports and customers, shortcuts, what was opened last, rows, columns, times, copying, a list as a file (11.3, 11.4, 11.6, 11.13 nos. 11, 12) | `ui/src/app/{CommandPalette, Shortcuts, NotLive}/**`; `ui/src/app/{recents, askAssistant}.ts`; `ui/src/app/Header/Header.{tsx, module.css}`; `ui/src/design/{Table, TimeAgo}/**`; `ui/src/lib/{time, serverClock, tsv}.ts`; `ui/src/api/hooks.ts`; `ui/src/pages/terminal/assistant.ts`; `crates/nocturne-ops/src/search.rs`; `docs/dev/spec-ui.md`; `ui/tests/{finding.spec, smoke.spec}.ts` | `AppShell.tsx`; `pages/{assistant, isp}/index.tsx`: their commands move to `offers.ts`; `settings.rs` of ops: `search_domain` | `shell`; `words` (`design/Table`) | L |
| **`help`** Help, inside the program | F1, a page for each screen, the words explained, found from the palette (11.21) | `ui/src/app/Help/**`; `ui/src/help/**`; `ui/tests/help.spec.ts` | `Header.tsx`, `AppShell.tsx`, `routes.tsx` | `shell` | M |
| **`backup`** A copy of everything | Making, checking, keeping and restoring it; downloads that arrive on the desktop; what Nocturne itself says (11.11, 11.14) | `crates/nocturne-app/src/{backup, own_log, vault}.rs`; `crates/nocturne-server/src/cli/**`; `crates/nocturne-server/src/logging.rs`; `apps/desktop/src-tauri/src/{download, logging, main}.rs`; `ui/src/pages/settings/{YourData, About}.tsx`; `ui/src/pages/overview/FirstRun.tsx`; `ui/src/lib/download.ts`; `ui/src/api/types/backup.ts`; `docs/dev/{spec-backup, spec-desktop}.md`; `ui/tests/{backup.spec, desktop.spec}.ts` | `lib.rs` and `app.rs` of the core, `lib.rs` of the desktop shell; `sections.ts` | `files` (`app.rs`); `shell`; `alerts-5` (the desktop shell) | L |
| **`transfers`** Files on devices | Through the browser, folders, names, text; the break signal; many sessions at once; the web page of a device behind another; a configuration over a console (10p, 11.12, 11.13 *What no screen sends*, 11.14) | `crates/nocturne-terminal/src/{sftp, tunnel, send_lines}.rs`; `crates/nocturne-transport/src/ssh/client.rs`; `ui/src/pages/terminal/**` but `assistant.ts`; `ui/src/api/types/terminal.ts`; `docs/dev/features/terminal.md`; `ui/tests/{terminal.spec, terminal.shots}.ts` | `lib.rs` of the terminal; `connect.rs` of the core | `devices` (`terminal/index.tsx`) | M |
| **`routines`** Work that happens by itself | Reports that arrive; devices read every night; schedules, triggers and variables in words; what runs is what is on the screen; ready-made changes with an end; mail (5 *Mail*, 11.3, 11.13 nos. 14, 18, 11.14) | `crates/nocturne-automation/src/**` but `settings_check.rs`; `crates/nocturne-ops/src/reports.rs`; `crates/nocturne-monitor/src/{send, smtp}.rs`; `ui/src/pages/automation/**`; `ui/src/pages/ops/{Reports, SendReport}.tsx`; `ui/src/pages/ops/data.ts`; `ui/src/api/types/{automation, ops}.ts`; `docs/dev/features/{automation, ops}.md`; `ui/tests/{automation.spec, automation.shots}.ts` | `lib.rs` of the monitor | `parents` (for `alerts.raised`); `follow-ups-2`; `devices` (two files of Automation); `words` | L |
| **`leases`** Tables devices have and nobody read | Leases collected from routers, names and use in IPAM, cells from a spreadsheet, one device entered twice; the two tables of the tree; who is on the wireless of a router; waking from a router (11.3, 11.14, 11.16, 11.20) | `crates/nocturne-drivers/profiles/{cisco_ios, mikrotik_routeros}.yaml`; `crates/nocturne-drivers/tests/profiles/**`; `crates/nocturne-ipam/src/**` but `settings_check.rs`; `ui/src/pages/ipam/**`; `ui/src/api/types/ipam.ts`; `docs/dev/features/ipam.md`; `ui/tests/{ipam.spec, ipam.shots}.ts` | — | `base`; `changes` (the profiles); `ipam-ranges` | M |
| **`swap`** A device replaced, or taken out of service | Putting aside and bringing back, the four steps of a replacement, serial numbers with their days (10o, 11.14) | `crates/nocturne-app/src/{inventory, collect, model}.rs`; `crates/nocturne-config/src/versions.rs`; `ui/src/pages/devices/**`; `ui/tests/devices.spec.ts` | `scheduler.rs` of the monitor, `scan.rs` of the insights, `api.rs` of IPAM, a column in `reports.rs` of ops | `devices`; `vault` (the host key); `twins` (`versions.rs`) | M |
| **`lab-to-real`** From the lab to the network | What was tried on a copy becomes a draft for the device it was copied from (11.8) | `crates/nocturne-lab/{src, tests}/back.rs`; `ui/src/pages/lab/Back/**`; `ui/tests/lab-back.spec.ts` | `lib.rs` of the lab; `Inspector.tsx` of the lab | `twins` (`devices.rs`); `lab-files`; `changes` (the draft) | S |
| **`isp-port`** The customer's port | The port, what the book and the network say of it, its menu with the sold speeds, and every change that touched it, on the customer's page (11.26) | `ui/src/pages/isp/{CustomerRoute, CustomerPort}.tsx`; `crates/nocturne-changes/src/{db, rpc}.rs`; `ui/src/api/types/changes.ts`; `docs/dev/features/isp.md` | `ui/tests/isp.spec.ts` | `isp-history` (the page); `pieces` (the menu); `changes` (the crate, the address); `templates` | S |

### Third wave

| Delivery | What | Owns | One line in | Needs | Size |
|---|---|---|---|---|---|
| **`wall`** The wall | Boards, the wall, its window on another screen; on the overview the small map, what was opened last, what is missing before one relies on it, and what is coming up (part 8, 11.4, 11.13 no. 6, 11.14, 11.17) | `crates/nocturne-ops/src/{boards, upcoming, ready, overview}.rs`; `ui/src/pages/wall/**`; `ui/src/app/WallShell/**`; `ui/src/pages/ops/{Boards, index}.tsx`; `ui/src/pages/overview/**`; `apps/desktop/src-tauri/src/{wall, capabilities}.rs`; `apps/desktop/src-tauri/capabilities/**`; `ui/src/api/types/boards.ts`; `docs/dev/features/ops.md`; `ui/tests/{wall.spec, wall.shots, overview.spec, overview.shots}.ts` | `routes.tsx`; `lib.rs` of ops and of the desktop shell; *Put on a board…* in the menus of the charts, the alerts, the services and the map | `maps`; `readings`; `notices`; `finding`; `routines` (`ops.md`); `backup` (the desktop shell) | L |
| **`addresses`** Everything has an address | What can be opened is in the address, Back, copy a link, pinned pages, unsaved work asks, one switch for lab devices; and the pieces on every page that was built before them: names that are links, lists that were cut, which devices a policy covers (11.3, 11.7, 11.8, 11.14, 11.17) | `ui/src/app/{labScope, pinned}.ts`; `ui/src/app/Header/{CopyLink, Pin, LabSwitch}.tsx`; `ui/src/pages/{assistant, automation, config, insights, ipam, isp, lab, logs, monitoring, terminal}/**`; `ui/src/pages/devices/**` but `like/**`; `ui/src/pages/settings/**` but `teach/**`; `ui/src/pages/topology/**` but `vlan/**`; `ui/src/pages/changes/**` but `login/**`, `file/**`; `ui/src/pages/ops/**` but `Boards.tsx`, `index.tsx`; `docs/dev/spec-ui-pages.md`; `ui/tests/{addresses.spec, isp.spec, locale.spec}.ts` | `links.ts`, `Header.tsx`, `Nav.tsx` and the empty palette; `general.pinned` in the core's `system.rs` | `notices`; `kinds`; `readings`; `qos`; `maps`; `settings`; `backup`; `finding`; `lab-to-real`; `lab-design`; `cfg-all`; `isp-history`, `isp-port`; `transfers`; `routines`; `leases`; `swap`; `follow-ups-1` | L |
| **`tools`** Trying a network out | Ten names watched at once, names beside the hops, who hands out addresses here, waking by name, a check from an answer, how fast it really is; a tool's fields in the address, its list on a phone (11.7, 11.13 nos. 20, 24, 11.14, 11.15) | `crates/nocturne-netprobe/src/throughput.rs`; `crates/nocturne-toolbox/src/**`; `ui/src/pages/tools/**`; `ui/src/api/types/toolbox.ts`; `docs/dev/spec-netprobe.md`; `docs/dev/features/toolbox.md`; `ui/tests/{tools.spec, tools.shots}.ts` | `lib.rs` of the probes | `kinds` (the DHCP exchange); `snmp-tool`; `leases` (the router's command) | M |
| **`logins`** A new login on many devices | The third operation, the vault's value put in when it is sent, the second login as its proof; a secret in a template (11.14, 11.25) | `crates/nocturne-changes/src/{login, model, operations, plan, protect, risk, apply, verify, rollback, rpc}.rs`; `crates/nocturne-changes/tests/logins.rs`; `crates/nocturne-drivers/src/profile.rs`; `crates/nocturne-drivers/profiles/**` but `ubiquiti_unifi.yaml`; `ui/src/pages/changes/login/**`; `ui/src/api/types/changes.ts`; `docs/profiles.md`; `docs/dev/features/changes.md`; `ui/tests/logins.spec.ts` | `Credentials.tsx`; `templates.rs` and `app/TemplateForm`: the kind `secret` | `changes`; `isp-port` (`rpc.rs`); `leases` (the profiles); `readings` (`linux.yaml`); `settings` (`Credentials.tsx`); `routines` (`templates.rs`) | L |
| **`wireless`** Which access point, and how good | Who hangs on which access point with which signal, on the card of a found host and on a page of its own; a device type that reads UniFi (11.20) | `ui/src/pages/wifi/**`; `crates/nocturne-drivers/profiles/ubiquiti_unifi.yaml`; `crates/nocturne-drivers/tests/profiles/ubiquiti_unifi/**`; `ui/tests/wifi.spec.ts` | the card of a found host; `locate.rs` of the topology | `leases` (the reader for RouterOS); `devices` (the tab); `maps` (`locate.rs`) | M |
| **`teach`** A make nobody knows | Four questions from "nothing matched" to a device type that backs it up (11.22) | `crates/nocturne-app/src/teach.rs`; `crates/nocturne-app/tests/teach.rs`; `ui/src/pages/settings/teach/**`; `ui/tests/teach.spec.ts` | `lib.rs` of the core; `routes.tsx`; the box for the device type, the page of a device | `settings` (`profiles.try`); `swap` (the page of a device) | M |
| **`another`** Another one like this | The next switch of a building from the one beside it, to a list that ticks itself (11.24) | `crates/nocturne-config/{src, tests}/like.rs`; `ui/src/pages/devices/like/**`; `ui/tests/like.spec.ts` | `lib.rs` of the configurations | `swap` (the steps); `transfers` (the console); `changes` (the other end) | M |
| **`phone`** A narrow screen, and a finger | The shell, drawers, dialogs, menus and tables below 640 pixels; what is tapped; the keys a phone lacks (11.15) | `ui/src/app/{AppShell, Page}.{tsx, module.css}`; `ui/src/app/Header/Header.{tsx, module.css}`; `ui/src/app/Header/Notifications.tsx`; `ui/src/app/{Nav, StatusBar, AssistantDock, CommandPalette, PhoneKeys}/**`; `ui/src/design/**`; `ui/playwright.config.ts`; `docs/dev/spec-ui.md`; `ui/tests/phone.spec.ts` | the row of keys in the terminal | `finding`; `shell`; `help` (the header); `notices` (*I have it*); `maps` (`design/Viewport`); `readings` (`design/TimeSeriesChart`) | L |
| **`vlans`** Where a VLAN goes | One VLAN across all switches, its gaps, the tree and its root (11.16) | `crates/nocturne-insights/src/**`; `crates/nocturne-app/src/snmp/stp.rs`; `crates/nocturne-automation/src/builtins.rs`; `ui/src/pages/topology/vlan/**`; `ui/src/api/types/insights.ts`; `docs/dev/features/insights.md`; `ui/tests/{vlans.spec, insights.spec}.ts` | `index.tsx` and `Canvas.tsx` of the map; `Vlans.tsx` of IPAM; `snmp/mod.rs` of the core | `leases` (the two tables); `maps`; `follow-ups-2`; `routines` (`builtins.rs`) | L |
| **`growth`** What is filling up | The report about busy hours and where they lead (11.17) | `crates/nocturne-ops/src/{growth, reports}.rs` | `lib.rs` of ops | `readings` (the numbers); `routines` | S |

### After it

| Delivery | What | Owns | One line in | Needs | Size |
|---|---|---|---|---|---|
| **`send-file`** One file onto twenty devices | The fourth operation: one file given out to these devices only, one first, a checksum from each (11.23) | `crates/nocturne-changes/src/{file, model, operations, plan, risk, apply, verify, rpc}.rs`; `crates/nocturne-changes/tests/files.rs`; `crates/nocturne-drivers/src/profile.rs`; `crates/nocturne-drivers/profiles/**`; `ui/src/pages/changes/file/**`; `ui/src/api/types/changes.ts`; `docs/profiles.md`; `docs/dev/features/changes.md`; `ui/tests/send-file.spec.ts` | — | `logins` (the operations); `transfers` (taking a file in); `wireless` (the profiles) | L |

### Last

| Delivery | What | Owns | One line in | Needs | Size |
|---|---|---|---|---|---|
| **`last`** The last mile | Journeys end to end, every screen with a keyboard, on a phone and through an accessibility check, screenshots, the assistant's tools `outages`, `vlan` and `check_host`, the last sentences that name a method, notes and documents as they are (10l, 10p, 11.13 nos. 22, 23, 11.15, 11.19) | `ui/tests/{journeys.spec, a11y.spec, screens.shots}.ts`; `crates/nocturne-assistant/src/tools/**`; `crates/nocturne-app/tests/sentences.rs`; `ui/src/pages/*/NOTES.md`; `ui/src/pages/discovery/**` (one switch) | — | `wall`; `addresses`; `tools`; `send-file`; `phone`; `vlans`; `growth`; `here`; `teach`; `another`; `backup`; `discovery` | M |

### Who works where, and after whom

Four more plans want the same crates: radio links (`spec-radio.md`, letters
and numbers), places, racks and cables (`spec-physical.md`, "Places" and a
number), cameras (`spec-cameras.md`, "Cameras" and S with a number), and
people (`spec-people.md`, P and a number). Nobody edits a file somebody else
has open. An arrow is an order that has to be kept; between commas whoever is
ready goes first. Beside each other in a crate go only those that own
different files of it, as the tables above say.

| Crate or folder | Under way | Then, from this plan | From the others, one at a time |
|---|---|---|---|
| `nocturne-changes`, `pages/changes` | `guard` → `eng-names` → `eng-words` → `eng-defects`; radio K2 | `changes-page` → `changes` → `isp-port` in `db.rs` and `rpc.rs` → `logins` → `send-file` | radio F0 to F7; after `changes`: Places D15 and Cameras S29, whoever comes first makes the folder `port/`; Cameras S29 → S14 → S15 → S19, S30 → S24, S31 (which gets a review of its own); P6 before `logins`; P8d |
| `nocturne-drivers`, `profiles/` | `guard`, `eng-names`, `snmp-l2`; radio B1b to B3 | `ports-say` in `ifname.rs`, `terminal` in one line of `session.rs` → `base` → `changes`, beside it `follow-ups-2` in `expr.rs` → `leases`, `readings` in `linux.yaml` → `logins`, beside it `wireless` in a profile of its own → `send-file` | Cameras S5 after `base`, in files of its own; radio E1, E2 (the RouterOS profile) and any new device type for a switch, not beside `leases`; Places D2, D15, D17 |
| `nocturne-monitor` | `alerts`, `snmp-l2`, `vault` | `monitor-says` → `ports-say`, `planned-work`, `who-has-it` → `base` → `parents`, beside it `services` in `checks/` and `qos` in `interfaces.rs` → `notices`, `readings`, beside them `kinds` in `checks/` and `routines` in `send.rs` and `smtp.rs` | after `parents`: radio G1, G2; Places D2, D3, D4, D11, D16; Cameras S11 in one line of `poll.rs`, S13; P7f, P8b |
| `pages/monitoring` | `alerts`, radio K1a | the same four → `pieces` (one drawer) → `services`, `parents`, `qos` → `notices`, `kinds`, `readings` → `addresses` | radio K1b in its own folder; P7f last |
| `nocturne-app` | `snmp-l2`, `vault`, `apart-labs`, `dev-login` to `dev-import`; Places D1 in `store.rs` | `monitor-says` in `model.rs` and `collect.rs`, `ports-say` in `snmp/interfaces.rs` → `base` → `files`, `shell` in `jobs.rs`, `snmp-tool` in `snmp/session.rs`, `words` in `tests/` → `backup`, `swap`, `readings` in `store.rs` and `snmp/storage.rs`, `settings` → `vlans` in `snmp/stp.rs`, `teach` in `teach.rs` | after `files`: Places D2, D3, D7. After `base`: radio D2 to D3b (`testing.rs`, before `settings`); Cameras S6a → S6b → S10 → S8b → S29, each in its folder; P1a, P1b, P2, P8a and what follows them |
| `nocturne-ops`, `pages/ops`, `pages/overview` | `vault`, `desk-*`, `discovery` | `planned-work` (the overview) → `devices` in `reach.rs`, `twins` in `redact.rs`, `words` on the pages → `finding` in `search.rs`, `routines` in `reports.rs`, `backup` in `FirstRun.tsx` → `wall`, `growth` | Places D10, D11; P1a, P7a, P8d, P5 |
| `nocturne-automation`, `pages/automation` | radio K0, L1, `vault` | `templates` → `pieces` (one file) → `follow-ups-2`, beside it `devices` in two files → `routines` → `vlans` in `builtins.rs` | P7b, P8d |
| `nocturne-insights`, `pages/insights` | `apart-*` | `follow-ups-2` → `vlans` | P7g, P8c, P4d |
| `nocturne-topology`, `pages/topology` | `apart-*` | `here` in `check.rs` → `maps` → `vlans` in its folder, `wireless` in `locate.rs` | Places D2, D5, after `maps` on the page; P8b, P4c |
| `nocturne-config`, `pages/config` | radio K0, L1, `cfg-*` | `twins` → `swap` in `versions.rs` → `another` in `like.rs`; the page `addresses` | Cameras S8b, a kind of version; P7g, P8c, P4d |
| `nocturne-lab`, `pages/lab` | `lab-*` | `twins` in two files → `lab-to-real` in files of its own; the page `addresses` | radio H, K3; Places D2, D4; Cameras S11; P8b, P4f |
| `nocturne-netsim` | radio C2, C3 → `sim` | nothing | Places D2 or Cameras S11, whoever comes first (a switch nobody can ask) |
| `nocturne-ipam`, `pages/ipam` | `ipam-*`; Places D1 in `names.rs`, new | `leases` | P4e |
| `nocturne-logs`, `-detect`, `pages/logs` | `guard`, `vault`, `flakes` | `follow-ups-1` | P7e, P8c, P4d |
| `nocturne-terminal`, `pages/terminal` | radio K0, L1, `vault` | `terminal` → `twins` in `platform.rs`, `devices` in `index.tsx` → `transfers` | P7d |
| `nocturne-toolbox`, `-netprobe`, `pages/tools` | `flakes` | `echo` in `ping/`, `snmp-tool` → `kinds` in the probes → `tools` | Cameras S2, not beside `kinds`; P7g, P4f |
| `nocturne-discovery`, its page | `discovery` | `shell`, one line of `scan.rs` → `last`, one switch | Cameras S7 → S12, before `last` |
| `nocturne-assistant`, `pages/assistant` | `flakes`, `vault`, radio K0, L1 | `assistant-page` → `twins` in `redact.rs`, `words` in two files → `last` in `tools/` | radio J, Places D3 and D18, Cameras S8a, S13, S15, P7c |
| `nocturne-server`, the desktop shell | `vault`, `alerts-5` | `backup` → `wall` (the shell) | Places D9; the server: Cameras S10 → S23 → S18; the shell: Cameras S10, S23, S16b, S18, S22, S26; P3, P9, P11 to P13 |
| `ui/src/app`, `ui/src/design`, `ui/src/api` | `alerts`, `discovery`, `vault`; Places D1 in `routes.tsx` and `destinations.ts` | `terminal` in `design/overlay`, `who-has-it` in one dialog → `pieces` → `shell`, `words` in eight components, `here` in its folder → `finding`, `help` in its folder, and in one component each `readings`, `maps`, `notices` → `addresses`, `phone` | P4a, P4b before `phone` |
| every other page | | this plan first | then the rights on its buttons, P4c to P4f |

### What this asks of the other specifications

* **Places** (`spec-physical.md`): `failing_since` of its D2 is called
  `first_failed_at` (part 2). `deviceColumns` and the actions of a hit, which
  it asked for, are in `offers.ts`, and come with `pieces`, not `base`. The
  import of devices is `dev-import`, not `devices`. What it adds to a scope
  (`places`, `ports`) goes into `scope::matches` and gets its field in
  `app/ScopeForm`, not a form of its own. Pages write a port with `PortName`
  of `app/Named`, which draws `design/PortLink` where Places is in the build,
  so no page is changed twice. `trace.dark` is asked by *What if this fails…*,
  `portView` draws its card, `gear.replace` is for gear that is no device: a
  device goes through *Replace it…* (11.14). *Call* asks `places.get` for the
  people to call that hold there (11.14). And one thing more: a closet has a
  door code, an alarm code and the PIN of a UPS, and `places.secret.set` keeps
  one text for a place. Several, each with a name, for a thing and a device
  too (asked for by a tester).
* **Cameras** (`spec-cameras.md`): restarting a camera by switching its port
  off and on changes the *switch*: it is an operation of the change engine as
  *Restart…* is (part 9), over SNMP too. Its typed changes come after
  `changes`, whose `Intent` they widen. What is a MAC address is asked of
  `identity.of` by name where that is in the build: `MacName` (11.3) shows its
  answer in place of the maker alone.
* **People**: the methods of part 12 come with their right and their reach;
  who has an alert, who wrote a handover and who acknowledged are free text
  until `access.me` answers. The address in a notice (11.15) and
  `access.address` are one setting.
* **Local alerts**: a rise rings again (part 5), and *Acknowledge…* on the
  strip becomes *I have it* (11.14).

### What the others ask of this

Places and people have their answers where they asked. The plan for cameras
came last, and asks for these:

| It asks for | Here |
|---|---|
| when a device first missed an answer and when it last gave one; what hangs above what; watching by a port, hundreds at once, no program for each | part 2 (`parents`); the port in a device's form is asked when it gives no echo (2, `monitor-says`); 11.13 no. 27 (`echo`) |
| neighbours nobody knows told apart by their number | 11.13 no. 26 (`base`, `maps`) |
| lists with commas, semicolons or tabs | 11.3 (`dev-import`) |
| *Live view* in the menu of a device; tiles of its own on a board; a section of Settings | `deviceActions` (`pieces`); `tiles.ts` (8, `wall`); a file in `settings/sections/` (11.5, `settings`) |
| its folders in the copy of everything, ticked or not | `keeps_files` (11.11, `backup`) |
| the next person after ten minutes | a channel with `after_min` (5, `notices`) |
| a picture beside a message, only for whoever may see it | No message carries a picture. Its link opens the alert (11.15), and there whoever may see one sees it |
| reports at their time, and kinds of its own | `reports.send`, `<feature>.reports` (11.14, `routines`) |
| applying at a time and within a window; a login as a typed change; "8 cameras hang behind this port" | `at` and `until`, *Who feels it* (9, `changes`); `Login` (11.14, `logins`) |
| one approval for several uses until a day | No (decision 52). The function under *Take it back at…* is there to build on |
| several free addresses at once | *Reserve…* takes them side by side (11.13 no. 21, `ipam-true`) |
| windows put back, a screen kept awake, a page that died loaded again | 8 (`wall`) |

**In which order, when not all of a wave fits at once.** `files`, `snmp-tool`,
`follow-ups-1` and `echo` need nothing of this plan and fill whatever is free.
At once: `first-aid`, then `monitor-says`, then `who-has-it`, `ports-say`,
`planned-work`; beside them `terminal`, `templates`, `assistant-page` and
`changes-page`, each as soon as its page is free. Then `base`, then `pieces`
and `state-words`. First wave: `parents` and `services`, `changes`, `devices`;
then `here`, `shell`, `words`, `qos`, `follow-ups-2`, `twins`. Second wave:
`notices`, `maps` and `finding`; then `readings`, `routines`, `help`, `kinds`
and `settings`; then `backup`, `leases`, `transfers`, `swap`, `lab-to-real`,
`isp-port`. Third wave: `phone`, `wall` and `logins`; then `teach`, `vlans`,
`addresses`, `wireless`, `another`, `tools` and `growth`. `send-file` comes
after them, because it needs `logins` and `transfers`.

**What a person has after each wave.** After what is under way: no way to be
locked out; a right change that stays; devices that come in from a list and
are read over SNMP; a map that does not mix the lab with the network; a night
handed over on one page; configurations that say what changed; the whole lab.
*At once*: a device that says why it is silent, and is not called down because
it refused a login; a port with "down since 04:32"; planned work that looks
planned; an alert that says who has it; a change whose page says what
happened; a terminal that gives the keyboard back; a change one can press in
the conversation; templates that can be applied. After the first wave: one
message for an outage; services watched from a screen; a device whose page
leads everywhere; what is wrong with one computer's connection, in one answer;
another VLAN on a port without a line typed; saving, restarting and changes at
night, and an end for each; a bell and jobs one can follow. After the second:
maps of their own; reminders, quiet hours and the next one to be told; any
object charted, with its peaks; reports that arrive; names from the leases;
every setting; help behind `F1`; everything found from one box; a switch
replaced in four steps; a copy of everything. After the third: the wall; an
alert read and answered on a phone; a VLAN followed from end to end; new
passwords everywhere on one afternoon; a make nobody knows, taught in four
questions; which access point a telephone is on; the next switch made from the
one beside it; an address for whatever is on the screen. After it: one file on
twenty switches, with proof from each. The last goes over all of it once more,
as the people who use it do.

**When a delivery is done**: its tests by the names above, and that they fail
without it; `cargo fmt`, `clippy -D warnings`, the crate's tests; the
interface's unit tests, build and its own end-to-end file; a run of its tests
on Windows (`try.yml`); screenshots of each new screen in both themes at 1440
× 900 and 1280 × 720 with the dock open, and from the third wave on at 390 ×
844; its lines in the specifications named; its rows of part 12 for the
boundary; and a report that says what was not checked.

---

## 14. Not building, and why

* **Signing in to what is checked.** A check of a database, a mail server or a
  file share that signs in needs a login of its own on every one of them, kept
  here and used every five minutes. The first words of a server say whether it
  is there. For the same reason: no named folder of a file share, no RADIUS,
  no LDAP bind; `tcp` watches their ports.
* **SNMP SET as a tool.** Nocturne changes devices through the change
  pipeline, and SNMP has no way to show, approve and undo what a SET does.
  Where a switch can be told a thing in no other way — one port off and on,
  for a camera that hangs — it is an operation of the change engine, with its
  own question and its own proof; the plan for cameras specifies it there,
  down to the two objects it may write.
* **A compiler for MIB files.** About 3,800 names are built in and any number
  can be typed. A compiler would be a program for one file format, written for
  the few objects a person needs once.
* **Restarting Linux servers and IOS-XR.** The first has no one way that works
  for a login without root; the second changed its command between releases.
  Both can be added as data when somebody has recorded them.
* **Escalation chains, who is on call, telephone calls and text messages.**
  Services that do only this do it well and take a webhook. A reminder that
  goes on until somebody has the alert, and quiet hours, are what a channel
  needs itself.
* **Drawings as SVG or PDF under a map.** An SVG can hold programs, a PDF is a
  program to read. Both are a "save as PNG" away.
* **Street maps from the internet.** Nocturne asks nobody anything by itself. A
  picture of a map under a map works, offline.
* **Two people drawing one map at the same moment, letter by letter.** A
  second save is noticed and nothing is lost; more is not worth what it costs.
* **Changing anything from the wall**, but the pages it shows. Whoever stands
  in front of it is not signed in as somebody.
* **The master password in the operating system's keychain.** It would need a
  system library on each platform and put every login of the network behind
  the login of one computer. A server has the password file (11.1).
* **WhatsApp.** Only a business account with texts approved beforehand may
  send. Telegram and ntfy are there (part 5), and a webhook reaches services
  that bring messages to it.
* **A program run on an alert**, a sound file, an online voice: as in
  `spec-local-alerts.md`.
* **An upgrade with one button.** What it takes differs between makers,
  between models of one maker and between two versions of one model (a file
  and one line; packages that are installed and committed; two halves of a
  stack). The pieces are there, each with its own proof, and lead from one to
  the next: the file on twenty devices with a checksum from each (11.23), the
  line that says what is started (a change), a restart that fails when the
  wrong version comes back (11.14).
* **Communities and SNMPv3 users changed everywhere**, as logins are. It is the
  same road, and it is built when the login has shown that it holds.
* **Capturing packets on a device.** Few platforms can, each in its own way,
  and what is captured is other people's traffic. A switch can copy a port to
  another one, where somebody listens with a program made for it: *Mirror a
  port*, which ends by itself (11.14). The lab shows every packet (11.8).
* **Setting up access points that have a controller.** The controller writes
  its own configuration over whatever anybody else put there. Nocturne reads
  what they say of themselves and leads to the controller (11.20).
* **Accounts for guests of the network**: vouchers, a page to sign in on. That
  is an access system, one maker's differs from the next one's, and a slip of
  paper with a password on it is a secret in a document. A cable for a day is
  *Guest port* (11.14).
* **Signing in to a mail server over the web.** It takes an application
  registered with the maker of the mailbox, whose secret would lie in a public
  program. A password made for programs, a relay of one's own, Telegram and
  ntfy remain (part 5).
* **Trying a change on a copy with one button.** The three steps are there: a
  copy of the devices, the lines written there, and what held becomes a draft
  for the real one (11.8). One button would promise that the simulator takes
  whatever the switch takes, and it says itself which lines it does not know.
* **Merging two records of one device.** One of them is put aside (11.3); two
  histories poured together could not be read by anybody.
* **A second Nocturne that polls for the first**, in a branch behind a slow
  line. It needs an identity and a road of its own between the two. Until
  then, a server in each place and its page in the other's browser.
* **Undo for whatever was deleted.** What goes is named and asked for first, a
  device can be put aside instead (11.14), and there is a copy of everything
  (11.11).

---

## 15. Decisions

1. **An outage is worked out from devices, not from cables.** What matters is
   whether everything nearer is out. A device may have several parents; a cable
   that failed shows as the port it was on.
2. **The alerts of an outage are raised and held back, not left out.** The
   history of every device stays true, and what does not come back is
   announced by the same record.
3. **Parents are filled in from the map without being asked.** Nobody types
   five hundred of them, and a wrong one is found out by the devices
   themselves: what answered while its parent was down does not hang on it.
4. **People wait up to a minute for the right message.** The nearer devices
   are asked at once, so it is seconds in practice. Thirty-one messages in the
   first ten are worth less than one after five.
5. **What is drawn on a map is a record of its own.** Views stay filters, and
   an older screen cannot empty a drawing it does not know.
6. **Pictures are written again, never kept as they came.** It is the only way
   to promise that a photo's place is gone, wherever the photo came from.
7. **No check signs in** (part 14), and none leaves a server with a complaint
   about Nocturne: MySQL's handshake is finished for that reason alone.
8. **Reminders, quiet hours and what was sent are per channel** and live in
   the engine. A screen's own repeats stay on the screen. Going up and down
   belongs to the alert: everybody hears of it once.
9. **A rise breaks a snooze but not a window, and does not take an alert away
   from who has it.**
10. **A person's readings live under `own.`**, so that a series the monitor
    adds later can never have the same name.
11. **A tile of the wall is a piece of the interface, not of the engine.** The
    engine keeps where it stands; a feature brings its own.
12. **Four operations, not a way to run anything.** Saving, restarting, a new
    login and one file have a beginning, an end and a proof. The profile
    spells them; nobody types them.
13. **The time of a change belongs to its approval.** Schedules go on refusing
    to apply changes.
14. **One click opens a row**, and the second click of a double click does
    nothing. Marking without opening helps nobody who has not read the
    manual, and nobody has to give up a habit.
15. **A backup is always sealed.** An open one would be the shortest way to
    every login of the network.
16. **An export hides secrets unless told**, like everything else.
17. **The assistant gains three tools, and all of them only read**: what is
    out, where a VLAN goes, and what is wrong with one computer's connection.
    Restarting, saving, parents, boards, backups and files stay with people.
18. **The contract comes first**: the shared fields are written once (`base`),
    and so are the pieces every page uses (`pieces`), so that the others need
    not wait for each other; and what a page offers elsewhere lies in its own
    folder, so that no list is shared.
19. **A password enters a line when the line is sent, and not before.** A plan
    is shown, hashed, kept and read by an assistant, and none of that needs it.
20. **A trigger runs on the notice people get**, not on every alert. What is
    muted, snoozed or behind an outage sets off nothing.
21. **Quiet for everything is a window that ends**, not a switch somebody
    forgets.
22. **A device is put aside before it is deleted.** Its last configuration is
    worth most on the day it broke.
23. **A phone reads and answers; it does not draw.** Every page opens on it,
    and whatever an alert at night asks for can be done with a thumb.
24. **What was not read is not a gap.** A VLAN that ends at a switch nobody
    manages is "not known", never "cut off".
25. **Nothing is foretold further than there is history behind.**
26. **A rise is heard again**, on the channels and on the screens it now
    reaches. An alert that got worse is news to who had slept through it.
27. **One warning, one name.** A rule about certificates speaks of
    certificates; every other warning of a check has a rule of its own.
28. **A new channel starts with reminders for critical alerts ticked.** It is
    what the form proposes, not what the engine assumes: a channel stored
    before, or saved without the field, repeats nothing.
29. **An alert has one button, *I have it*.** *Not now* stands under it. Two
    buttons that both offered four hours were one too many.
30. **The list of dangerous commands stays in force for lines of a
    configuration**, and a device type names the few it lets through. The
    other way round, everything nobody thought of would go out.
31. **A device has one page and a port one drawer.** A feature brings a tab or
    a part of them, never a second one.
32. **A menu shows seven entries and *More…*.** That is what fits a screen
    720 pixels high with its headings; the twenty-four that exist did not.
33. **What only reads does not ask, what can lose something does.** Whoever is
    asked forty times a day presses Enter without reading.
34. **`F6` leaves the terminal.** It is the key for the next part of a window,
    and `Ctrl+Shift+Escape` belongs to Windows.
35. **Telegram and ntfy are channels, other messengers a webhook.** These two
    take a message with one request and no approval by anybody.
36. **How fast it really is speaks the protocol of iperf3**, though a review
    would drop it or measure only between two Nocturnes: the other end of a
    line has the program itself, never a Nocturne. It comes last, and does not
    count as done before it has spoken with that program.
37. **A refusal is an answer.** A device that is there and cannot be read is
    *not readable*, amber, with the reason. *Down* means that nobody answers.
38. **Alerts are joined by a cause that is known**: a parent, two ends of one
    cable, one port. Never because they came at the same moment, and never
    when somebody would hear less of it.
39. **Both directions of a port are one alert**, which names the worse one. Two
    would be two alerts for one cable.
40. **An exception says yes or no.** Another limit for one device is a second
    rule with that device in it: a limit hidden in an exception is found by
    nobody.
41. **An alert that nobody can end says so.** What repeats itself is over when
    it stops; for the rest a person closes it.
42. **No alert carries a customer's name or a line of a configuration.** It
    leaves the building through channels, and an assistant reads it.
43. **Who has an alert is a name typed once in this browser**, until people
    sign in. An honest "Sara" today is worth more than an account next year.
44. **A change that goes back by itself sends its own few lines**, not the
    configuration from before: others have worked on the switch since. When a
    section it wrote looks different, it sends nothing and calls a person.
45. **Equal plans are approved as one, by their number.** Nobody types thirteen
    names with care. A plan that touches Nocturne's own way in stands alone.
46. **The conversation shows a change and never approves it.** The look at the
    plan and the typed name belong to one page.
47. **Nocturne does not say that a VLAN is wrong.** Nobody told it the right
    one; it says what is, since when, and what was before.
48. **Teaching a make is no way around a rule.** What is typed there is judged
    as a read like any other, and a taught type takes no change.
49. **Nothing is deleted to make room** on a device for a file.
50. **What is read by itself is read by one schedule a person can see**, change
    and take away, and it judges its filter on the night it runs.
51. **An end of its own is asked for where it is usually forgotten**: a port
    for a guest, a mirror. Elsewhere it is offered.
52. **An approval is used once.** The plan for cameras asks for one that holds
    for thirty days: "if it hangs, switch its port once". What it needs is
    here, in *Take it back at…* (part 9): lines somebody approved, sent later
    only if what they stand on is as it was. How often and until when is that
    plan's to add, with a review of its own, because it touches the rule the
    engine stands on.
53. **Somebody who is told later is a channel that waits**, not a timetable of
    who is on duty. Who has the week changes a channel's address, or an ntfy
    topic is shared; a timetable is for places with twenty people.

---

## 16. Not verified, and open

**What this rests on.** The code was read at `a5ee94e`, and for the monitor,
the change engine and SNMP in the branches being finished at the time; whoever
builds looks again at the names. What was repaired since, up to the morning of
25 December, is taken out. The application was used twice, on Linux, as
a server, in Chromium: gone through screen by screen with the demo campus, and
on 25 December by five automated testers, each with the working day of one
person to get through (a night shift, an engineer, a help desk, a small
provider, somebody new). What was seen there says *seen*. No person was
watched. **Nothing was seen on Windows or in the desktop window**, although
that is what this is built for first; every delivery looks there. The Dude was
compared by its manual, not by running it. Nothing in this document was built,
run as a test or measured by whoever wrote it.

* The defects of part 9 were found by reading and confirmed in the code, the
  seventh was seen; 1 to 5 and 7 are being repaired. Most of part 11 was found
  by reading. Each needs a failing test before it is repaired; one that cannot
  be made to fail is reported, not repaired. What the five testers found was
  tried again by a second person each, who gave the causes in the code that
  are named here; what he could not bring about is not here.
* What is being built already was compared by its orders, not by its result.
  The delivery that goes on there compares its part with what was merged.
* The plan for cameras (`spec-cameras.md`) was finished on 25 December and is
  being reviewed. What it asks of this one was compared by its text ("What
  the others ask of this", part 13), not by building anything.
* That a device which drops echoes keeps the alert about packet loss, that a
  neighbour is known by its name alone, and what an echo costs on Windows were
  found by reading. The first two get a failing test before they are repaired,
  the third is measured.
* The way into Teams, Telegram's and ntfy's messages, and what Microsoft 365
  and Gmail ask of a program that sends mail, are from their own documentation
  and announcements, read on 25 December. Each is tried once against the real
  service before it counts as done.
* The lines with which IOS says that a port has recovered, the levels a printer
  answers (RFC 3805) and the letters of CDP and LLDP are from documentation;
  recordings from devices decide.
* What an access point of UniFi prints is not known here. Its device type is
  written from a recording of a real one, or not at all.
* How each platform asks before it restarts is from what is written about it;
  only the simulator can be tried here. Every `restart` block starts
  `unverified`, and the plan says so.
* What database servers do with a visitor that does not sign in is from their
  documentation (MySQL's `host_cache`, PostgreSQL's protocol, MS-TDS). The
  tests speak the same bytes; a real server of each kind should be asked once
  by hand.
* Whether a *Download* button leaves a file on the desktop, and where, has to
  be looked at on Windows first. (*Later*: by reading, macOS saves nothing.)
* The comparison of parameter names (11.14) covers the 284 calls a script could
  read. A call whose parameters are put together elsewhere was not compared;
  the test it asks for has to say which ones it leaves out.
* Every `login` block starts `unverified`: the line that sets a password, and
  the one that shows today's, are from what is written about each platform. The
  first device of each type is done alone.
* What a DHCP server answers can only be heard on port 68, and on Windows the
  system's own client may hold it. Whether both can listen at once has to be
  tried there; if not, the check says `cannot_run` and the leases (11.14)
  remain. (*Later*: Linux asks for rights for that port.)
* The protocol of iperf3 is written down in its source and in no standard.
  Without the test against the real program the tool is not finished.
* What a phone shows was seen in Chromium at the size of one, with touch. No
  real phone was held in a hand; Safari's keyboard and its bars differ.
* Both `stp` tables start `unverified` but for IOS as the simulator speaks it.
  A switch with one tree for each VLAN shows only the first over SNMP.
* `navigator.wakeLock`, a second window in full screen, and Web Locks between
  two windows of the desktop differ by platform; the wall must work without
  them.
* The numbers — two thousand devices judged in a second, ten seconds from a
  dead switch to a red tile — are goals for tests, not measurements.

**Open, for the person who runs the network.**

1. Should Nocturne fill in what hangs on what from the map by itself
   (proposed), or only suggest it?
2. A lab's devices and alerts stand beside the real ones in every list and
   count in the badge. One switch in the header can hide them (11.8). Should
   they be hidden until asked for?
3. The nightly copy needs a passphrase that nobody can recover. Should
   Nocturne ask for one at the first start, or wait until somebody opens *Your
   data*?
4. What will show the wall: a computer with the desktop application, or a
   browser on a television? The second is signed in with the full key until
   people and roles are there.
5. Which devices may be restarted at all from here? Today: every one whose
   platform says how and that has writing switched on, always with its name
   typed.
