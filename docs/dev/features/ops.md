# Feature: operations record (`nocturne-ops`)

The paperwork of a NOC, generated from what actually happened: the overview
a shift starts with, incidents with a timeline, the log somebody writes while
it happens, the handover at the end of a shift, reports for the people who ask
for reports, runbook notes, evidence — what a device printed, kept with its
source — and a global search over all of it.

Everything here is a view over real records (alerts, changes, jobs, audit,
backups, samples). Where another feature is not present in the build or has
no data, a section says "not available" / "no data yet" — it never invents
a number.

Engines: `nocturne-ai`, for the redactor every piece of evidence passes
before it is stored (see Evidence). Other features are reached by RPC and
must be optional: call `app.methods()` once and treat missing methods as
"feature not installed".

## Overview (contract)

`overview.get {}` → one document for the home screen, each part
independently `null` when its source is unavailable:

```rust
{ devices: { total, up, down, unknown, lab, by_site: [{site, total, down}] },
  alerts: { open, by_severity: {critical, high, medium, low, info}, newest: [..5] }?,       // alerts.list
  changes: { awaiting_approval, applying, applied_24h, failed_24h, recent: [..5] }?,        // changes.list
  backups: { devices_with_backup, devices_without, nothing_to_back_up,                       // the core's stored snapshots
             changed_24h, oldest_backup_at }?,
  compliance: { score_pct, failing_devices, run_at }?,                                      // compliance.results
  jobs: { running: [..], failed_24h, partly_failed_24h },                                   // failed for every device; for some of them
  activity: [ {ts, kind, text, device_id?, ref?} ..20 ],                                    // merged audit + alerts + changes, newest first; never the ISP ledger's audit entries (see Incidents)
  insights: { open, top: [..5] }?,                                                           // insights.list
  handover: { waiting: HandoverHead? },                                                      // see "Shift handover"
  generated_at }
```

`handover.waiting` is the latest saved handover as long as nobody has said
that they took it over: only the latest one, until somebody has or the next
one is saved. The interface puts it before everything else that wants a
person ("Handover from Hasan, today 04:10: nobody has taken over yet"): it is
one row, it says what the rest is about, and on the night on which it matters
most the others would push it off the list.

`backups.nothing_to_back_up` counts the devices nobody logs in to and those
whose type names no command that prints a configuration (a simulated PC).
They are in neither `devices_with_backup` nor `devices_without`: the same rule
as the finding `no_recent_backup`, so that both say the same number. A device
of an unknown type is not one of them.

Cheap enough to call every 30 s; cache internally for 5 s.

## Incidents (contract)

```rust
struct Incident { id, title, severity: sev1|sev2|sev3|sev4, state: open|mitigated|resolved,
    started_at, mitigated_at?, resolved_at?, times: {started?, mitigated?, resolved?: TimeSet},
    acked_at?, acked_by, assignee, device_ids, alert_ids, change_ids,
    summary, impact, root_cause, follow_ups: [{text, done}],
    timeline: [Entry { id, ts, kind: note|alert|change|command|status|log|gap|evidence, text, ref?: {type, id}, author,
                       source: {from, evidence, gathered_at} }],
    written: {<field>: {at, by}},                 // who last changed a field, and when
    opened_by, created_at, updated_at }
struct TimeSet { from: clock|typed|record, set_at, by, ref?, what? }
    // clock: the moment it was written down; typed: somebody said so; record: what `ref` holds, in the words of `what`
```

`incidents.get` and every method that answers with an incident add `devices:
[DeviceRef]`, `alerts: [{id, title}]`, `changes: [{id, title}]` (the titles as
they were when the record was last read, so that a page never has to print an
id) and `gaps`.

**A severity says what it is for, never what happened.** Sev 1: many people
cannot work. Sev 2: one site or one service does not work. Sev 3: a few people
or one device. Sev 4: nobody is waiting for it. What is proposed fits what is
known (`propose.rs`): an alert about one device is Sev 3 and a low one Sev 4,
however loud its rule is; Sev 2 when other devices went down with it; Sev 1 is
only ever chosen by a person.

**Times are when it happened, not when somebody clicked** (`times.rs`).
Beginning, mitigation and end can be given as the state changes and corrected
afterwards, in the order beginning, mitigation, end, now; anything else is
`invalid` with `details: {limit: "order"|"future", …}`. A time without seconds
that falls into the same minute as the one before it is that one. Without a
time it is now. A mitigation that was only the moment of a click moves with an
end that lies before it; one that somebody gave does not. The line on the
timeline stands at the time it happened and keeps in `gathered_at` when it was
written; a correction moves it and is a line of its own. The review names where
each time came from: "typed by Hasan", "when “Device down: B-AGG” ended",
"when it was marked so".

**The open page knows when it is over.** `incidents.times` says what the
records suggest and how the things the incident names are now.

**Two people, one record.** `update`, `resolve`, `reopen` and `assign` take
`seen_at`, the `updated_at` of what the person was looking at. When a field
that is being changed was changed by somebody else since, to something else,
the answer is `conflict`, nothing is stored, and `details` is `{incident,
fields: [..]}`: the record as it is, with `written` saying who. Fields nobody
touched, a note, a link or a re-read of the sources are no conflict. Without
`seen_at` (a script) the last one stands. One follow-up is added or ticked by
its words (`follow_up`), so two lists never overwrite each other.

**One line for one act.** An alert that was taken is one line, with who and
what they wrote, and every time it was taken is there, also one that was
overwritten since (read from the trail of `alert.ack`). What the audit trail
says about an alert or a change that is linked is left out where the record
says it itself (taken, resolved, cleared; created, approved, applied, taken
back), and so is the trail of the shift log and of attached evidence. An
incident stored by an earlier version is read the same way. No sentence holds
an id: the record is in `ref`, and its id in `source.evidence`.

`gap` is a source that could not be read, at the time of the attempt.

A `log` entry from the audit trail is an entry filed under one of the
incident's devices in its window — never one of the ISP ledger's (`isp.*`):
a customer's account and its invoices are not part of a network incident's
history, and what the ledger wrote before it named customers by id carries
their names and the reasons somebody typed. Such an entry gathered by an
earlier version is left out of every incident as it is read, and taken off
the stored incidents (their search text included, so `incidents.list
{query}` and `search.query` cannot find an incident by a customer's name)
when the feature starts, recorded once as `incidents.forget_ledger` with the
incident ids and a count. The trail itself (`audit.search`) still holds the
ledger's entries for a person to read.
`evidence` is an attached evidence item, at the time it was captured: `id`
is `evidence:<evidence id>`, `text` is the item's title, `ref` is `{type:
"evidence", id}` — a reference, never the item's text. An `evidence` entry
without a `ref` is a tombstone: the item was deleted, and `text` says when
(see Evidence).

| Method | Params → Result |
|---|---|
| `incidents.list` | `{state?, severity?, device_id?, query?, limit?: 50, cursor?}` |
| `incidents.get` / `.delete` | `{id}` |
| `incidents.propose` | `{alert_id}` → `{title, started_at, severity, why, device?, together: [DeviceRef], unavailable}`: what an incident opened from this alert would be, before it is opened. `together` are the devices that stopped answering in the same minutes at the same site or behind the same device; they are offered, never added silently |
| `incidents.create` | `{title?, severity?, started_at?, from_alert?, device_ids?, alert_ids?, change_ids?, summary?, impact?, assignee?, author?}`. From an alert it takes what `propose` says, unless the caller says otherwise, and links the alert and its device |
| `incidents.update` | `{id, seen_at?, author?, title?, severity?, state?, note?, summary?, impact?, root_cause?, follow_up?: {text, done}, follow_ups?, assignee?, device_ids?, started_at?, mitigated_at?, resolved_at?}`; only what is sent changes. A state change adds a `status` entry. `mitigated_at` and `resolved_at` belong to a state: they are `invalid` for one the incident has not reached |
| `incidents.acknowledge` | `{id, author?, note?}`; `conflict` once somebody has, and on an incident that is resolved |
| `incidents.assign` | `{id, to, author?, seen_at?}`. Giving it to oneself is *I'll take it*: it is acknowledged with it, in one entry |
| `incidents.resolve` | `{id, root_cause, at?, mitigated_at?, follow_ups?, author?, seen_at?}`. `at` is when it was over |
| `incidents.reopen` | `{id, why, author?, seen_at?}`; neither end holds any more |
| `incidents.times` | `{id}` → `{moments: [{at, means: began\|ended, text, ref?, device?}], over?: {since, devices, alerts}, going_on: {devices: [DeviceRef + {at}], alerts: [{id, title}]}, not_known: [DeviceRef], unwatched: [DeviceRef], unavailable}`. `moments` are what the linked alerts and changes and the samples of its devices say, oldest first. `over` is there when something had stopped, every device that is watched answers and every linked alert has ended: `since` is the last of those moments. A device nobody has asked lately is `not_known`, and then nothing is over; one nobody ever asks is `unwatched` and is named beside it |
| `incidents.note` | `{id, text, ts?}` → adds a timeline note. At most 64 KiB (see "Free text is capped") |
| `incidents.link` | `{id, alert_ids?, change_ids?, device_ids?}` → links and pulls the linked items' own events into the timeline (alert fired/taken/resolved, change applied/rolled back) at their real timestamps |
| `incidents.sync` | `{id}` → reads every source again |
| `incidents.suggest_links` | `{id}` → alerts, changes and config changes on the incident's devices inside its time window that are not linked yet — "this switch's config changed 4 minutes before the outage" is the single most useful thing an incident tool can say. A config change carries whose doing it was, decided as the handover decides it (`made_by?`, `why?`, `who?`, and `explained_by_change`, which is `made_by` being there). `devices` are those that stopped answering together with one of its own and are not on it |
| `incidents.export` | `{id, format: markdown\|csv\|html\|json, utc_offset_minutes?}` → a post-incident review document, its times on the reader's clock as in a handover (summary, impact, timeline table, root cause, follow-ups) ending in **Appendix: evidence**: every attached item with its id, kind, capture time, source, session, device, lab label, line count, size and SHA-256, and its content — text preformatted and escaped for the format, a drawing as an `<img>` with a `data:` address in HTML (described, not embedded, elsewhere), a chart as one row per series under the period it was asked for, whose longest gap counts an empty start or end of the period (the end no later than the capture: what came after it could not have been recorded yet). In CSV a title, a fact or a paragraph that a spreadsheet would take for a formula is quoted out, like a line of output. At most 4 MiB of evidence goes into one document; an item past that is listed with its facts and a statement that its content was left out |

Event: `incidents.changed`.

Every change to a stored incident (`note`, `update` and the verbs built on
it, `link`, `sync`, `acknowledge`, and `evidence.attach` / `.detach` /
`.rename` / `.delete`) reads the incident and writes it back inside one
transaction. `update`, `link` and `sync` ask other features what happened
*before* that, on a copy, and then apply their change to the incident as it
is by then: a note added while a link is gathering its events is not
overwritten by a stale copy.

## Shift handover (contract)

A handover belongs to whoever wrote it. It is read by somebody who has just
come in, on one sheet of paper or on the page, in two minutes; and it is
there until that person has said *I have taken over*.

| Method | Params → Result |
|---|---|
| `handover.generate` | `{since, until?: now}` → `Handover`: the summary of a period, not stored |
| `handover.save` | a new one: `{since, until?: now, notes?, author, utc_offset_minutes?}` (or `{handover, notes?, author}`, of which only `period` is read) → `SavedHandover`. A name is required. A change to one: `{id, seen_at, notes?, author?, since?, until?}`; see "Two hands" |
| `handover.list` | `{query?, limit?: 50, cursor?}` → `{handovers: [HandoverHead], next_cursor?}`, the latest period first, at most 500 a page. `query` is matched against the names and the notes |
| `handover.get` | `{id}` → `SavedHandover` as it was that night |
| `handover.take_over` | `{id, author}` → `SavedHandover` with `taken_over: {by, at}`. A name is required. The same name again changes nothing; another name is a `conflict` that says who has it, with the record in `details.handover` |
| `handover.give_back` | `{id}` → `SavedHandover` without `taken_over`: pressed by mistake |
| `handover.delete` | `{id}` → `{deleted}` |
| `handover.export` | `{id, …}` or `{since, until?, notes?, author?, …}`, with `format: markdown\|csv\|html\|json` and `utc_offset_minutes?` → `{title, format, filename, content, rows, generated_at}` |

**A shift ends when it is told, and not later.** An `until` that is still to
come is cut to now: one that was saved at a quarter to eight "until eight"
would tell nothing of that quarter, and neither would the next, which begins
where it ends. A period is half-open, so two in a row neither overlap nor
leave a minute out. One that begins before 1970 is `invalid`, as such an `at`
of a line of the shift log is.

```rust
// `?` after a part of it: `null` when it could not be read, and `unavailable` says why.
struct Handover {
  period: {since, until},
  alerts: { fired, resolved,
            still_open: [AlertRef + {ack_note?, snoozed_until?, worse_than?, known?}],   // worse_than: its severity in the last handover; open as the handover is made, and raised before the period ended
            taken: [{alert_id, title, device?, at, note, open, known?}],    // every acknowledgement of the period, one that was overwritten since included
            truncated }?,
  incidents: { opened: [..], resolved: [..], open: [..] },                  // IncidentHead + {cause?, known?}
  changes: { applied: [..], failed_or_rolled_back: [..], awaiting_approval: [..], truncated }?,
  config_changes: [ {device, lab?, device_id, version_id, previous_version_id?, at, lines_added?, lines_removed?, lines,
                     source, note, first, made_by?: {id, title, undone?, guard_armed?, put_back?}, unplanned, checked, why?, who?} ]?,
  config_changes_cut?,                                     // there were more versions than one read holds
  devices: { added, removed, went_down: [..], unreachable_now, measured?,   // observed at all in the period; then those of which it is not known whether they went down:
             without_reachability_samples, not_recorded, not_measured }?,   // never watched; watched, and no sample in the period; past `availability_max_devices`
  happened: [Event]?,                                      // `went_down`, one entry for one event
  planned: [PlannedWork]?,                                 // maintenance windows
  log: [LogLine]?,                                         // the shift log, oldest first
  backups: { failed: [..] }?,
  jobs_failed: [JobRef + {known?}]?,                       // those that worked for no device, and those with devices in `failed`
  jobs_kept_from?,                                         // when the oldest job that is kept ended, if that was after the period began
  evidence: { captured: [Evidence without body ..] }?,     // what was captured in the period, oldest first: real records with ids and hashes, never their content
  last: {id, author, period, saved_at}?,                   // the handover saved before this one
  notes: "", unavailable: [..], generated_at,
  sheet: Sheet }                                           // all of the above as the page and the paper say it

struct SavedHandover { id, period, data: Handover, notes, author, taken_over?: {by, at},
                       changed_by?, created_at, updated_at }      // updated_at: when its content last changed; taking it over is no change
struct HandoverHead  { id, period, author, waiting, taken_over?, changed_by?, has_notes, incidents_opened?, incidents_open?,
                       alerts_fired?, changes_applied?, unavailable, created_at, updated_at }

struct Event { from, to?, ongoing?, times, longest_ms, devices: [DeviceRef + {at, to?, down_ms, ongoing?}],
               head?: DeviceRef, behind?: DeviceRef, site?, lab, incident?: {id, name},
               planned?: {id, name, from}, partly_planned?,
               beside?: {id, name, from}, from_before?, goes_on?,   // planned work that has the other part of this outage, and at which end
               notes: [{at, text, alert_id}], known? }
               // longest_ms: how long something of it was down, without the minutes in between; of several times, the longest
struct PlannedWork { id, name, note, agreed_from, agreed_until, until, extended_at?, deleted_at?,
                     devices, unwatched?, not_measured?, down?: {from, to?, goes_on?}, also_down?, known? }   // unwatched and not_measured are devices of which nobody knows

struct Sheet { sections: [{ id, heading, lines: [Line], missing?: {reason, message} }] }
struct Line  { when?: {from: Moment, to?: Moment, since?}, parts: [Part], tone?: bad|warn|good, lab?, more?: [Line] }
struct Moment { at, day? }                                 // `day`: say its date as well, the time alone would not tell which
// Part: words, words that open a record, or a moment on the reader's clock
type Part = {text, ref?: {type, id, device_id?}} | Moment
```

The sections of a sheet, in this order, each only when there is something in
it: `log`, `happened`, `planned`, `incidents`, `open`, `taken`, `changes`,
`devices`, `failed`, `evidence`, `known`, `nothing`. One that could be read in
part stands there twice, once with its lines and once with what is missing.

**One composition.** `sheet` is made by the engine from the stored `data` and
is what the page shows *and* what `handover.export` prints: a line cannot be
on one and missing on the other. It is not stored, so a handover saved by an
earlier version gets its sheet as it is read. Times are moments, shown on the
reader's clock — the browser's on the page, `utc_offset_minutes` on paper,
named in the header — and inside a period of a day or less without their date.
No sentence holds an id, a method's name or milliseconds; the document in
`json` holds the records themselves as `record`, with ids and hashes, for a
machine or a dispute.

* **One line for one event** (`happened.rs`, on its own because the report of
  a night groups the same way). What stopped answering in the same minutes at
  the same site, or behind the same device on the physical map
  (`topology.get`; without it, by site alone), is one event: from, to, how
  many, the device the others hang behind, who is still down, its incident
  and what was written when its alerts were taken. That they went down
  together is counted, not called one cause: two troubles at one site in the
  same three minutes look like one, so a line that joined several devices
  says by what ("together by time and place", or "and wiring" where they
  share no site). The same devices going down
  three times or more are one line with a count. An outage is as long as the
  time between the observations says, however often somebody pressed *Poll
  now* in it. (Causes from the monitor will replace this rule when it has
  them.)
  The handover reads how often a device is asked as the availability report
  does: one that is only logged in to is told by its logins, and a cut is
  noticed as late as the slowest of its devices is asked.
* **Planned work** has its agreed end and its real end. The agreed end is the
  one that was in force when the work began, from the trail of
  `maintenance.save` (the first save of a window is only what was agreed when
  nobody moved it before it began). The real end is when the last device it
  covered answered again; overrun is counted between the minutes as they are
  written. What went down inside a window that covers it is told there and
  not among the events, also when it began up to a quarter of an hour early
  or ended up to a quarter of an hour late. An outage that reaches further out
  is cut where the window begins and ends: the part inside is told with the
  work ("was still down when it ended"), what lies outside as an outage that
  names the work, and no minute of it twice. What lies between two windows
  names the one that follows. An outage that took more devices
  along than the
  window covers stays an event, and the work says how many of its own were
  down while it ran (`also_down`), never that none was. How many of its
  devices nobody watches is said. A window that was deleted since, in the
  shift or the morning after, is told with the times it had, unless it was
  called off before it began; a weekly one for the weeks it was open in the
  shift.
  Windows of the next shift are not on the sheet.
* **Alerts**: those nobody has, one line per kind; those somebody took, one
  line per note, with the note; those that are quiet beyond the end of the
  shift, with the time they come back, one line for those of one kind that
  were made quiet until the same minute with the same words. One that got
  worse while it was quiet rang nowhere, so it is told again and says how bad
  it was in the last handover.
* **What the last handover already told**, unchanged since, is folded into
  one line that names it and leads to it. An open incident, an outage that
  goes on, a change that waits for approval and an alert whose quiet ends
  within a day are always told in full. When
  the last handover is deleted, nothing is folded: the line would lead
  nowhere. The last handover is the latest that began before this one did: one
  of the same shift (begun within a quarter of an hour of it, or later) is a
  colleague's beside it, and both tell the whole night, because only the newest
  calls for whoever comes in. What it told is recognised by its content, give or take a minute
  for the moments of an outage, never by when it was saved.
* **The first capture of a configuration is no change**: "18 devices were
  backed up for the first time" is one line. Such a version has `unplanned:
  false` and `checked: false`: nobody asks whose doing it was.
* **Whose doing a configuration was** (`coverage.rs`) is decided by the ids
  of the versions a change wrote down before and after it (`changes.get`,
  `targets[].result`), for that device: a version later than `before` and not
  later than `after` was made by that change, and `made_by` names it. When
  the device has back what it had before (`rolled_back`), `made_by.undone` says
  so; a change that failed, or whose way back failed, may still be in force and
  is not called taken back. One that is in but whose dead-man switch could not
  be cancelled (`guard_fired`) has `made_by.guard_armed`: the switch takes it
  away when it fires, and nothing was read since that shows it. Once the first
  version after it is what the device had before, the change is `undone` and
  that version has `made_by.put_back`. Where the first version after it is
  something else, it may be what the reload brought back (what was last saved
  on the device), so whose doing it was is not known, and no hand is blamed. One
  that was left as it was (`left_as_is`) is not taken back. A version no change
  wrote is `unplanned`: it was changed by hand after the capture before it.
  "By hand" and not "outside Nocturne": the terminal in here is a hand too.
  Every page of `changes.list` is read, up to 5,000 changes: one applied last
  night may have been drafted long ago, and the list is by when they were
  made. Past that the sheet says that there are more. A
  change that did not write down what it left, or a list of changes that
  could not be read or was cut, leaves it open: `checked: false`, with `why`.
  Time decides nothing.
* **The configuration page and the handover tell one story.** Where
  `config.changes` is in the build it is asked first, by name:
  `{since, until, device_ids}` → `{changes: [{version_id, device_id, at,
  added?, removed?, first?, change?: {id, title?, state?}, by_hand?: true,
  why?, who?}]}` (or the array alone). Its rows are laid over the reading
  above by `version_id` (counts, `first`, whose doing, `who`). Each has to say
  one of `first`, `change`, `by_hand` or `why`, or the answer counts as one
  that could not be read. A version it does not mention, and every version
  when it is absent, slow or broken, is judged as above: nothing is missing
  from the handover because of it.
* **What failed**: the jobs that worked for no device, with their error, then
  those that failed for some of theirs, in the job's own words ("6 of 40
  failed"). The core keeps the last 300 jobs. When older ones of this shift
  are gone, the section says since when it knows, and "failed jobs" is not
  among what was looked at and empty.
* **Empty is a fact, missing is another.** What was looked at and empty is
  one closing line ("Also looked at, and nothing there: …"); what could not
  be read has its section, with the reason. "Nothing went down" is only said
  by somebody who has looked: not when no device was observed in the period,
  because nobody watches any or because the application was closed. How many
  were not observed stands under the devices.

**Two hands.** Saving without `id` always makes a new record: two people who
hand over the same night write two. With `id`, `seen_at` is the `updated_at`
the form was opened with. Without it the call is `invalid`; when the record
has moved since, it is a `conflict` with the record as it is in
`details.handover`, and nothing is stored. A change to the notes leaves `data`
as it was that night; only other hours make it again. `author` stays who
wrote it; somebody else who changes it is `changed_by`, there and in the
document, and a change without a name is `invalid` like a handover without
one. Reading one changes nothing in it.

**Taking over** is a field of its own, written once, and no edit: `seen_at`
stays good over it. `waiting` is true until somebody has. A handover saved by
an earlier version never waits: nobody could have said so then. Only the
newest one calls for somebody, on the Overview, on its own page and in the
list; of an older one it is said quietly that nobody said so.

The data sections are generated here and never taken from the caller: a
client or a model asked to polish the prose writes `notes` and nothing else.
`notes` is at most 64 KiB, in `handover.save` and in `handover.export`; a
name at most 200 characters.

Event: `handover.changed` — a `HandoverHead`, or `{id, deleted: true}`; also
when one is taken over or given back. Audit: `handover.save`, `.take_over`,
`.give_back`, `.delete`, each with `handover_id`, in a sentence that names
the writer and the hours on a clock that is named.

**On the page** (`ui/src/pages/ops/Handover.tsx`) writing and reading are two
addresses. `/ops/handover` writes: the period begins as *Since the last
handover (today 07:02)* and goes on until it is saved, the shift log stands
above the notes, and what is written stays in this browser (`kept.ts`), over
a look at an alert, another page, another window and a reload, until the
engine has answered that it has it. When somebody saves a handover while this
one is being written, the page says that its period begins later now and
offers the beginning it had. `/ops/handover?saved=<id>` reads one as
it was that night: [I have taken over], [Write mine from there on] starts a
new one at its end, *Change it…* is in its menu and opens a form of its own
(`&change=1`), where a `conflict` shows both texts and nothing is lost.
`/ops/notes?note=<id>` and `/ops/reports?report=<id of a kept report, or a
kind>` open what they name, as the audit trail and the evidence write them;
an id that is gone says so.

## Shift log (contract)

One line, written the moment something happens. It is in the handover of the
shift, in the incident it belongs to and in the search.

| Method | Params → Result |
|---|---|
| `ops.log.add` | `{text, at?: now, called?, author?, device_id?, alert_id?, incident_id?}` → `LogLine`. `called` is whom somebody rang, and `text` what they said; one of the two is required. At most 2,000 characters together, on one line, and 200 for the `author`; `at` not in the future. A line about an alert is about its device too. An unknown device, alert or incident is `not_found`; an alert that cannot be read does not hold the line up, it is stored without its title |
| `ops.log.list` | `{since?, until?, device_id?, alert_id?, query?, limit?: 100, cursor?}` → `{lines: [LogLine], next_cursor?}`, newest first, at most 1,000 a page |
| `ops.log.delete` | `{id}` → `{deleted}`: the way back from a slip. The line leaves the incidents it went into as well |

```rust
struct LogLine { id, at, text, called?, author, device?: DeviceRef, alert?: {id, title}, incident_ids, created_at }
```

A line about an alert or a device goes into every incident that has that
alert or that device and was open at `at` — as a `note` entry `log:<id>` at
its own time — and into the one it names. An incident that gains the alert
or the device later takes the line up when it gathers its events
(`incidents.link`, `incidents.sync`).

Event: `ops.log.changed` — the `LogLine`, or `{id, deleted: true}`. Audit:
`ops.log.add`, `ops.log.delete`, with `log_id` and never the words: a line can
be taken back, and the trail cannot.

In the interface the lines are written on the Handover page and, with
`Ctrl+Shift+H` or the palette's *Note for the shift*, on every page
(`ui/src/pages/ops/ShiftLogKey.tsx`): it reads from the address of the page
which device, alert or incident the line is about.

## Reports (contract)

`reports.kinds` → what is available in this build; `reports.generate
{kind, since?, until?, filter?, format: markdown|csv|html|json}` → `{title,
content, generated_at, rows}`; `reports.save` / `.list` / `.get` /
`.delete` for keeping a generated report. Kinds:

* `inventory` — devices with site, role, type, model, serial, OS version,
  uptime (from collected facts; blank where never collected, with a count of
  such devices in the header).
* `software` — OS versions per model, and devices that differ from the most
  common version of their model.
* `availability` — per device over the period from `icmp` reachability
  samples: % up, outages (count, longest), with the sampling coverage stated;
  devices with < 50 % coverage are listed separately, not given a percentage.
  A device that is only ever logged in to (no echoes, no SNMP) is expected to
  be seen every `monitoring.cli_interval_s`, not at every poll: between two
  logins nothing is written and nothing was missed. So is a device without
  echoes whose SNMP is switched on and silent, which the distance between its
  observations tells. A login comes with the first poll that finds it due, so
  what is expected is a whole number of polls. A failure that was looked at
  again well before its turn stands for the time until that look, not for a
  whole interval, in the percentage as in the outage. Hours in which a locked
  vault kept anybody from asking are not covered: neither up nor down.
* `changes` — applied / failed / rolled back, by origin, with tickets.
* `backups` — coverage, age of newest backup, devices never backed up.
* `compliance` — latest run by policy and by device.
* `alerts` — counts by rule/device/severity, mean time to acknowledge and
  resolve.

HTML output is self-contained (inline CSS, no scripts), prints well, and
carries the generation time and the filter in its header.

The interface holds it to that. An HTML document is previewed in a frame
with scripting off and an origin of its own, and printed
(`ui/src/pages/ops/PrintFrame.tsx`) from a second frame that also has an
origin of its own and may load nothing at all: a stylesheet, image or font
that is not inline or a `data:` address would be missing on paper, and a
pragma (`<meta http-equiv>`) is dropped. Neither frame is ever given
`allow-same-origin`: the document is made from device data.

## Notes / runbooks (contract)

Markdown notes attachable to devices, sites or tags: `notes.list
{device_id?, site?, tag?, query?}`, `notes.get/save/delete`, with
`[[device name]]` links resolved to device ids on save. These are what the
assistant searches when asked "how do we fail over the WAN link?". A note's
body is at most 64 KiB.

## Free text is capped (contract)

`incidents.note`, a note's body and a handover's notes — and an incident's
`summary`, `impact`, `root_cause` and the `note` of a state change, which
are the same kind of field — hold at most 64 KiB (65,536 bytes). They are
stored whole inside their record, copied into its search text and never
redacted; the only thing that makes one that long is pasted device output.
Past the limit the call is refused with `invalid`, a message that points at
`evidence.capture_terminal` and `evidence.add_text`, and `details: {limit:
"prose_bytes", max: 65536, actual, instead: [..]}`. Nothing is truncated.

## Evidence (contract)

The contract is `docs/dev/spec-capture.md`, section "Evidence": the
`Evidence` type, the methods, the rules (redacted always, provenance
recorded by the engine, stated limits, absent features). This section is
what that one leaves to the implementation, and it is contract too.

| Method | Params → Result |
|---|---|
| `evidence.capture_terminal` | `{session_id, lines?: 200, title?}` → `Evidence` with `body`. `lines` is 1 to 10,000 |
| `evidence.capture_log` | `{name, offset?: 0, limit?: 262144, title?}` → `Evidence` with `body`. `limit` is at most 262,144 bytes; `source.note` says which bytes of the log were read, as the read reported them: it starts at the beginning of the line `offset` falls in, which can be earlier than `offset` |
| `evidence.capture_topology` | `{view?, layer?, filter?, include_endpoints?, title?}` → `Evidence` with `body` |
| `evidence.capture_chart` | `{series: [{device_id, metric, instance?}], since, until, step_s?, title?}` → `Evidence` with `body`. Every device must be in the inventory. A series that comes back without a point is asked after with `metrics.series` (once per device), which lists what the device holds raw samples of — the last two days — and one it does not list is looked for over all the monitor keeps (`metrics.query_many`, 400 days back, a point a day): one with no point at all is refused `not_found`, in words, with `details: {device_id, metric, instance}` — a name nobody records is not a period in which nothing was recorded, and a series that went quiet days ago is not a name nobody records |
| `evidence.add_text` | `{text, title, session_id?, device_id?, note?}` → `Evidence` with `body`; `source.from` is `operator`. `session_id` is recorded whether or not the session can still be found, so it has to be shaped like an id (at most 64 letters, digits, `-`, `_`, `.`, `:`) or the call is `invalid` |
| `evidence.list` | `{kind?, device_id?, incident_id?, query?, limit?: 50, cursor?}` → `{items: [Evidence without body], next_cursor?}`, newest first, at most 200 a page. `query` is matched against the title, the device, the session and the note, not the content |
| `evidence.get` | `{id}` → `Evidence` with `body` |
| `evidence.rename` | `{id, title}` → `Evidence` without body. The timeline entries that point at the item follow |
| `evidence.attach` / `evidence.detach` | `{id, incident_id, author?}` → `Evidence` without body, with its `incident_ids` as they now are. Attaching twice is the same state, not a second entry |
| `evidence.delete` | `{id, author?}` → `{deleted: true, tombstones: [incident_id ..]}` |

Event: `evidence.changed` — the `Evidence` without body, or `{id, deleted:
true}`. Attach, detach, rename and delete also publish `incidents.changed`
for each incident whose timeline moved.

```rust
// On the wire, `body` is one of:
{ type: "text", text }                                   // kind terminal | log | text
{ type: "svg", svg }                                     // kind topology
{ type: "chart",                                         // kind chart
  series: [..],                                          // exactly what `metrics.query_many` returned, holes included
  coverage: { since, until, points,
              series: [{ device_id, device, lab, metric, instance, points,
                         first_at?, last_at?, longest_gap_ms?, step_s?, rollup? }] } }
```

* `lines` is present for the three text kinds only; `bytes` and `sha256` are
  of the body as stored (for a chart, of its JSON).
* A series' `longest_gap_ms` is the longest stretch between two of its
  points. The empty start or end of the period is in `first_at` and
  `last_at` against `since` and `until` — for a device that went silent, it
  is the outage itself — and whoever shows a chart counts it as a gap, up to
  `captured_at` at the latest: a period that runs on past the capture has no
  hole after it.
* **Redaction.** `nocturne_ai::Redactor`'s rules, the `config.secrets`
  patterns of every loaded device type, the secrets of every stored
  credential wherever they appear, and every value the rules recognised
  wherever else it occurs in the same item. The title, the note, the name
  and the far end of the session, the names and strings of a chart and the
  recorded parameters pass it too — a session log's name after the session's
  title, because the terminal makes the one from the other. The terminal's
  file name holds a secret of the title in a form that need not be the value
  found there (`Cisco123!` as `Cisco123`, `$1$mERr$…` as `1_mERr_…`, or cut
  short at eighty characters), so when the title's redaction hid anything,
  the part of the name made from the title is made again from the title as
  kept, placeholders whole: `2026-11/R1_enable_secret_<secret:1>-20261123-052400.log`.
  A name not of the terminal's shape (`<YYYY-MM>/<title>-<started>.log`)
  then keeps nothing but that (`R1_enable_secret_<secret:1>.log`). The vault's
  layer is all or nothing: while the vault is locked, or when a stored
  credential's secret cannot be decrypted, every capture, `add_text` and
  `rename` is refused `unavailable` with what to do (unlock it; repair or
  delete that credential) and nothing is stored. An item is never redacted
  again, so one kept without that layer would keep a stored password that
  no rule recognises where it stands, under the word "redacted". A device type's pattern is applied one
  line at a time (it is written for a line of configuration; across a line
  break a pattern for `password: value` takes the word after a `Password:`
  prompt), and a placeholder already in the text is never cut in two by a
  later rule. An unknown parameter such as `redact: false` changes nothing.
  * **A private key** is replaced whole when both its markers are there, in
    a transcript, in a string of a chart and in the text of a drawing. One
    that the edge of a capture cut off — the last lines of a session, a
    piece of a log, a selection — has no second marker for a rule to find:
    every line of key material from the marker that is there towards that
    edge reads `<hidden>`, with or without a session log's timestamp in
    front of it, and past the odd line that is something else (a pager's
    `--More--`).
  * **A placeholder a device printed** is text. One with a number no
    redactor could have made (`<secret:4294967295>`) is not counted on from.
  * **In a drawing** the text between tags, the values of attributes,
    comments and CDATA sections are read as the text they stand for
    (`&quot;` is a quote), searched, and written back escaped: a placeholder
    there reads `&lt;secret:N&gt;` (in a comment or a CDATA section, as it
    is), and the SVG stays well formed. The names of elements and attributes
    are never touched. The drawing is gone through twice, so a value
    recognised in its last label is hidden in its first.
* **A drawing is stored as `topology.export` returned it and is hostile
  input**: it may hold a `<script>`, an `onload`, a `<foreignObject>`, an
  address to fetch. It is a string in `body.svg` and nothing in this
  feature ever makes markup of it; the interface must not either. Show it
  as an image and only as an image — an `<img>` whose `src` is a `data:` or
  `blob:` address made from the string — where a browser runs no script and
  fetches nothing. Never `innerHTML`, never `<object>`, `<embed>` or
  `<iframe>`, never a window or tab opened on the address.
* **Text is stored as it was printed**, control characters included: a
  body can hold an escape sequence. Show it as text (preformatted), never
  write it into a terminal emulator. The documents this feature makes show
  every control character and every direction override as a picture of
  itself.
* **Lab.** `source.lab` is the session's own `lab` for a terminal capture;
  for a log, the log's transport (`sim`) or its device; for a chart, whether
  any of its devices is simulated; for a drawing, whether the filter that
  was sent could show a simulated device (a saved view's own filter is not
  known here, so a drawing made from a view alone is labelled lab whenever
  the inventory has a lab device).
* **Refusals.** Past a limit: `invalid` with `details: {limit: "text_bytes"
  | "svg_bytes" | "points" | "items" | "params_bytes", max, actual}`. Text is
  measured as it would be stored: a placeholder can be longer than what it
  replaces, and text that only fits before redaction is refused, not cut.
  `params_bytes` is what was asked for (a chart's series, a drawing's
  filter): it is recorded with the item and copied into every list, event
  and handover that shows it, so it is at most 64 KiB, and the other
  feature is not asked. A feature that is not in the build, does not answer
  in 20 s, or answers with something that is not what was asked for:
  `unavailable`, naming the method. A refusal of the other feature's own
  (no such session, no such log) is passed on with its code. In every case
  nothing is stored.
* **Tombstone.** Deleting an item leaves, on each incident it was attached
  to, the same entry at the same time with no `ref`, `text: "<title> —
  evidence deleted on <YYYY-MM-DD> (UTC)"` and `source.from:
  "evidence.delete"`; the SHA-256 stays in `source.evidence`. Deleting an
  incident removes it from the `incident_ids` of the items attached to it
  (each announced with `evidence.changed`).
* **Audit.** `evidence.capture_terminal` / `.capture_log` /
  `.capture_topology` / `.capture_chart` / `.add_text` / `.rename` /
  `.attach` / `.detach` / `.delete`, each with `evidence_id` and `sha256`,
  the counts that apply (`lines`, `points`, `bytes`) and never the text.
* Bodies are in the table `ops_evidence_bodies`; what an item is, in
  `ops_records` like every other record of this feature.

## Global search (contract)

`search.query {q, limit?: 8 per kind}` → `{query, devices, notes, incidents,
handovers, log, alerts?, windows?, changes?, config?, addresses?, logs?,
location?, alerts_truncated?, changes_truncated?, partial, generated_at}`.

This feature's own records are always searched: devices of the inventory,
notes, incidents, saved handovers (their names and notes; `HandoverHead` +
`excerpt`) and the lines of the shift log. The other sources are asked by
name when present, each with a 300 ms budget: `alerts.list` (title, rule,
device and the note of whoever took it; the open ones first),
`maintenance.list` (name, note and sites; `{id, name, sites, starts_at,
ends_at, recurring?, excerpt}`, the one nearest to now first, and a weekly one
with the hours of its nearest week), `changes.list`, `config.search`,
`ipam.search`, `logs.query`. A source that is
absent, slow or failing is `null` and named in `partial`, not waited for and
not left out quietly. `alerts.list` and `changes.list` take no text: the
newest 1,000 alerts and 200 changes are read and searched here, and
`*_truncated` says when there were more. A query that looks like an IP or MAC
address goes to `locate.host` when present and comes back as `location`.

## Tests

Each view against an app with stub RPC methods registered in the test
(returning fixed, realistic payloads) **and** with those methods absent
(→ `null` sections, never zeros); incident lifecycle and timeline ordering
with linked items; `suggest_links` window logic; every report kind in every
format (CSV escaping, HTML escaping of hostile device names/descriptions —
`<script>` in an interface description must come out inert), availability
maths on hand-made sample series incl. gaps; notes links; search fan-out with
a slow and a failing source, and over notes, windows, handovers and alerts
at once.

Handover (`tests/handover.rs`), through `App::rpc`: period boundaries; whose
doing a configuration was, by the changes' own ids and not by the clock, with
and without `config.changes`; an outage that began before the shift; a second
save, a stale one and one without `seen_at` leave a colleague's words alone;
taking over by a second name; what the last handover told, folded until it
moves; every line of the page on the paper in every format, on the reader's
clock. `tests/night.rs` is one real night: what the shift tester of 25
December 2026 had on six printed sheets (five outages, a window whose end was
moved twice, 56 open alerts, 18 first backups), with the whole sheet written
out line by line, so a line that is lost, doubled or badly worded is seen. It
also holds the printed document to `tests/fixtures/night.html`, and
`ui/tests/ops-handover.spec.ts` prints that very document on A4 and on Letter
and counts the sheets: one.
`tests/shift_log.rs` holds the log, its incidents and its place in the
handover. The interface: `ui/tests/ops-handover.spec.ts` hands a real shift
over in a browser whose clock is not the engine's.

Evidence (`tests/evidence.rs`), through `App::rpc`: the tests' stand-in for
the terminal feature holds a real connection to the fake device and hides
nothing itself, so a secret that is absent from an item was hidden here.
What `docs/dev/spec-capture.md` lists under Tests, plus: a device type's
pattern and a vault value hidden in a real session; every capture method
`unavailable` in a build without the feature it reads from; a note and an
attachment made while `link`, `sync` or `update` is waiting for another
feature are still there afterwards; the free-text caps. And the checks a
second reader asked for: an enable secret, an SNMP community, a type-7
password and a private key (whole, and cut off by the edge of a capture)
through every way an item is made, then looked for in every result, every
event, the audit trail, the review and the handover in every format, and
every row of every table; one incident changed by notes, attachments,
links, syncs, updates and renames at once with nothing lost; escape
sequences, a line of 100,000 characters, fences, formulas, a direction
override and a drawing with a script in it, inert in every format; each
limit at exactly its edge; a feature that never answers; an item after a
restart, and the database file searched byte for byte.
