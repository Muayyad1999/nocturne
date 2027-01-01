# Feature: configuration management (`nocturne-config`)

Every device's configuration, versioned; what changed and when; search across
the whole network; compliance against written-down rules; drift against what
was intended. Read-only towards devices: anything that would change one is
handed to the change pipeline (`changes.create`).

Engines: `nocturne-drivers` (`session::CliSession::fetch_config`,
`hier::{ConfigTree, remediate, text_diff, Syntax}`), `nocturne-ai`
(`Redactor`), core `connect`, `jobs`, `store.config_*`.

## Backups

* `config.backup {device_ids?: [..], filter?: DeviceFilter, kinds?: ["running","startup"], origin?}`
  → `{job_id}`. `origin` is who asked: `user` (default), `schedule`,
  `assistant`, `system` (Nocturne itself, after a device reported a change),
  `automation` (a step of a playbook) or `trigger`; the versions stored say
  `manual`, `scheduled`, `assistant`, `event`, `playbook` or `trigger`. Per
  device: open a CLI session, fetch each kind (the profile
  cleans volatile lines), `store.config_insert` (identical content is not
  stored twice — the version's `last_seen` moves instead). Devices without
  CLI access or whose profile defines no config command are reported as
  skipped with the reason, not failed. Job result:
  `{backed_up, unchanged, changed, skipped: [{device_id, reason}], failed: [{device_id, error}]}`.
* The command a device type reads its configuration with is held to that type's
  own policy before it is sent. One the policy does not know is refused with
  the advice to add it to `policy.read_only`. One on its `disruptive` or
  `dangerous` list is refused with the policy's reason and the key
  (`config.running`, `config.startup`) that needs another command: both lists
  are tested before the read-only one, so adding it there would change nothing.
* A changed configuration publishes `config.changed {device_id, kind,
  version_id, previous_id, added, removed}` and audits it. First-ever backup
  publishes `config.first_backup`. `added` and `removed` are `null` when the
  version before it cannot be read any more: that something changed is news all
  the same. A history deleted while a backup writes to it does not fail the
  backup: what was read is stored anew. Neither does a stored text that has been
  damaged: when the device still has that very configuration, the damaged copy is
  written anew, and "unchanged" is only said of a copy that can be read.
* A change of ours that saves leaves a startup-config which nobody has read
  yet. The next backup stores it, recognises it — it means the same as the
  running-config that change left — and publishes `config.saved {device_id,
  name, version_id, change_id}` instead of `config.changed`: no audit entry, no
  "configuration changed" an hour later for lines that were planned, approved
  and recorded with the change. The backup's own outcome is `unchanged`, and
  its log says that a new startup version was stored. A
  startup-config that holds what an *older* change had left, after something
  else was saved in between, is somebody going back, and that is news.
* A backup that stores nothing new publishes none of these, and still it moves
  `last_seen` and what `config.devices` says of the last attempt. Its job ends
  like every job, with `jobs.changed`; a screen that shows those dates listens
  to that.
* `config.unsaved {device_ids?, filter?}` → `{devices: [{device_id, name, lab,
  running_version_id, startup_version_id, added, removed, fetched_at}], saved,
  saves_itself, not_comparable: [{device_id, name, lab, reason}]}`: devices whose running and
  startup configuration differ in what they mean (comments and what the profile
  ignores aside), as the last backup read the two in one session. A device of
  which only one could be read is in `not_comparable` with the reason, never
  counted as saved. A device whose type defines a command for its configuration,
  none for a startup-config and nothing to save with (RouterOS, and platforms
  that commit) keeps what is entered by itself: for those the question does not
  arise, `saves_itself` counts them, `config.devices` marks them, and no screen
  speaks of unsaved lines or of a startup-config there. The lines themselves:
  `config.diff {device_id, unsaved: true}`.
* Setting `config`: `{keep_versions: 200, backup_startup: true,
  backup_on_change_event: true, concurrency: 6}`. Retention prunes the oldest
  versions per device and kind beyond `keep_versions` but never the newest, and never
  one referenced by a change record (`changes` marks those through
  `config.pin {version_id, reason}` / `config.unpin`).
* When `backup_on_change_event` is on, a `logs.config_changed {device_id}`
  event (the log feature raises it from syslog like `%SYS-5-CONFIG_I`) queues
  a backup of that device, debounced 60 s. A device whose login is in a locked
  vault is remembered instead of failed, and backed up when the vault is
  opened (in memory: a restart in between forgets it, as it does a debounce
  that was running).

## Versions

Running and startup are two histories, each with its own versions, never one
count: a change that saves is one new version in each.

* **Number.** A person says "version 3 of SW1", and so does everything a person
  reads: `number` counts from 1 per device and kind, is never given to another
  version, and stays when older versions go. The `id` counts over all devices
  together; methods, events and links use it, and no screen shows it. Versions
  stored by the change engine are numbered in the order they came, the first
  time anybody asks for them and before any of them is removed.
* **From when, until when.** `first_seen` is when the content was first read:
  that is the date of a version, and it is known to within two looks at the
  device. `last_seen` is when a backup last returned the same content.
  `replaced_at` is when another version took its place, absent while it is the
  newest; it stays true after that other version has been deleted.
* **Numbers decide, not dates.** Which version is the newest, which came before
  which and which ones retention keeps goes by the order they were stored in. A
  computer's clock can have been a year ahead for an hour: the version taken
  then is not the newest for a year, and the text after it is not stored again
  at every backup. `replaced_before` goes along that order as well: a version
  counts as replaced no earlier than it was last seen and no earlier than the
  ones before it, and one whose dates are yet to come is not old.
* **What it changed.** `added` and `removed` are lines, counted as the
  comparison with `previous_id` shows them — an edit in place is +1 −1, not
  "+0 lines". `previous_id`/`previous_number` name the version before it that is
  *still kept*: when the ones in between have been deleted, the counts are made
  again against the one that is left, and whoever shows them says which versions
  are missing in between. The oldest version kept has no counts; it is not +0.
  Counts are kept once made. A history nobody has looked at since before there
  were counts may be hundreds long, so the list does not wait for it: twenty are
  counted with the answer, the rest after it, and `config.counted {device_ids}`
  says when they are there. A version with a `previous_id` and without counts
  has not been counted, or one of the two texts cannot be read. A version
  without `bytes` is one whose own text cannot be read any more: it stays in the
  list, and so does its device in `config.devices`; opening it says what is wrong.
* **Whose doing.** `changes: [{id, role, title?, state?, gone?}]` are the changes
  of ours the version belongs to. `before`: what the change was sent to and
  needs for its way back. `after`: what it left. `saved`: the startup-config it
  wrote itself, which only the change's own record can prove; without that proof
  the role stays `after`. `title` and `state` come from `changes.get`, asked by
  name; without the change feature the id is all there is, and a change whose
  record has been deleted is `gone`.
* **Pinning.** `config.pin {version_id, reason}` keeps a version, and the reason
  is not optional: it is shown beside the version and stands in the audit trail.
  A person writes it in their own words ("before the core swap"); the change
  engine writes "needed to roll back change <id>", which the screen shows as the
  change's name. Each reason is a pin of its own: `config.unpin {version_id,
  reason?}` takes one off, or all of them, and the version stays as long as one is left.
  Pinning a version that has just been deleted is `not_found`.
* **Deleting.** `config.delete` never takes a pinned version, not even one that
  was pinned while the deletion was under way, and takes the newest one only
  when a whole history is deleted: the next backup is compared with it. Where a
  pinned version stays of a history, the newest stays as well: left alone, the
  old one would be searched, judged and compared as what the device has now. With
  `dry_run: true` it answers the same and deletes nothing, so that what goes is
  named before it goes. A deletion is audited by numbers ("Deleted versions 1,
  3, 4 of the running-config of `SW1`") and publishes `config.deleted
  {device_ids, version_ids}`. A later backup counts on from the last number,
  also after everything was deleted.

## Reading (contract)

| Method | Params → Result |
|---|---|
| `config.devices` | `{device_ids?, filter?}` → `[{device_id, name, profile, lab, running: {version_id, number, versions, fetched_at, lines, sha256}?, startup: {..}?, versions, saves_itself, absent?: {running?: {deleted, last_number?, note?}, startup?: {..}}, last_change_at?, last_error?, last_attempt_at?, skipped?}]` — the backup coverage table. `running.versions` and `startup.versions` count one history each; the outer `versions` is their sum. `absent` says what is known about a kind of which nothing is stored: that its versions have been deleted (`last_number` is the last one's number), or why the last backup that worked did not bring one (`note`). A kind that is neither stored nor in `absent` has never been looked for: "deleted", "could not be read" and "never captured" are three answers. |
| `config.versions` | `{device_id, kind?: "running", limit?: 50, before_id?}` → `[ConfigVersion{id, number, device_id, kind, sha256, lines, bytes?, first_seen, last_seen, replaced_at?, origin, pinned, pin_reasons?, note?, previous_id?, previous_number?, added?, removed?, changes?}]`, newest first, at most 500. Or `{version_ids: [..]}` (at most 500): those versions, in the order asked, without the ones that are no longer kept — for whoever holds ids and shows numbers, as a change does. |
| `config.get` | `{version_id, redact?: true}` → `{version, text, redacted: bool}` |
| `config.latest` | `{device_id, kind?, redact?}` → same, or `not_found` with "no backup yet" |
| `config.diff` | `{a: version_id, b: version_id, context?: 3, redact?: true}` or `{device_id, kind?}` (latest vs previous) or `{device_id, unsaved: true}` (`a` is what is saved, `b` what runs, from the last backup; `invalid` with the reason when that cannot be known, or when the device saves by itself) → `{a, b, diff: TextDiff, sections: [{path: [..], added, removed}], redacted}` — `sections` groups the change by the configuration section it is in (interface, router, line…) using the profile's syntax |
| `config.compare` | `{a: {device_id}|{version_id}, b: …, kind?, hide_own?: false, context?: 3, redact?: true}` → diff between two devices (for "why does SW2 behave differently from SW1"). With `hide_own` also `own: {lines: [{old_line, new_line, old, new}], a: {names, addresses}, b: {..}}`, see below. |
| `config.search` | `{query, regex?: false, case?: false, filter?, kind?: "running", context?: 1, limit?: 500}` → `{matches: [{device_id, name, version_id, version_number, line_no, section: [..], line, before: [..], after: [..]}], devices_searched, devices_matched, truncated}` — over the latest version of every device. Invalid regex → `invalid` with the regex error. Always redacted. |
| `config.missing` | `{query, regex?, filter?}` → devices whose latest config does **not** contain the line/pattern |
| `config.export` | `{dir, filter?, redact?: false}` → writes `<dir>/<device name>.<kind>.cfg`; local access only; refuses a non-empty directory that is not a previous export (marker file) |
| `config.delete` | `{version_ids, dry_run?}` or `{device_id, kind?, replaced_before?, dry_run?}` → `{deleted, kept_pinned: [id], kept_newest: [id], versions: [{id, number, kind, lines, first_seen}], dry_run}`. `replaced_before` takes the versions another one had replaced by that time: what was in force on that day can still be looked up. A parameter it does not know is refused: a misspelt limit would otherwise delete everything. |

**Two devices** differ in lines that only say they are two devices. `hide_own`
sets those aside, and is strict, because a comparison that hides a real
difference is worse than none: a line counts as the devices' own only when
nothing else in it differs; a name stands for a name in the same role ("to SW2"
on SW1, "to SW1" on SW2); an address counts only where the two *cannot* be equal,
that is in one and the same network, or as the single address of a loopback. The
same VLAN with an address of another network stays a difference: it is what
somebody compares two switches to find. Lines set aside are in neither count,
stay among the lines of the diff as unchanged ones, and are returned in `own`
with the names and addresses that were taken for each device's own.

Redaction: `Redactor` with the profile's `config.secrets` patterns added.
`redact: false` returns the stored text and audits "viewed unredacted
configuration of X". The interface therefore asks for secrets only when a
person does, and not again because a backup ended or a window came back to the
front; and what is searched for while they are in view stays out of the address.

## Addresses other screens link to

| Address | Shows |
|---|---|
| `/config?device=<id>` or `/config/history?device=<id>` | its history, the newest version on what it changed |
| `…&kind=startup` | the history of its startup-config |
| `…&version=<version id>` | one version, on what it changed; `&view=text` its whole text |
| `…&version=<id>&against=<id>` | two versions of it, the older one in `against` |
| `…&version=<id>&view=text&line=<n>&q=<words>` | that line, marked, with a search in hand (`&regex=1`, `&case=1`) |
| `…&view=unsaved` | the lines a restart would lose |
| `…&view=device` | its comparison with another device; `&with=<device id>` says which, `&own=hide` leaves out names and addresses |

## Compliance

A **policy** is a named list of rules with a scope; a **run** evaluates
policies against the latest stored running-config of each device in scope
(no device access — it is instant and works offline; a device with no backup
is `not_evaluated`, never `pass`).

```rust
struct Policy { id, name, description, enabled, builtin: bool,
    scope: Scope { profiles: [..], roles: [..], sites: [..], tags: [..] },   // empty lists = any
    rules: Vec<Rule> }
struct Rule { id, title, severity: info|low|medium|high|critical, rationale,
    check: Check, remediation: Option<Vec<String>> /* config lines, may use {{ }} over the device */ }
enum Check {                                   // #[serde(tag = "type", rename_all = "snake_case")]
    Present { line },                          // exact global line (after whitespace normalisation)
    Absent { line },
    Matches { pattern },                       // regex must match some line
    NotMatches { pattern },
    Section { parent: pattern, each: bool, must: [line|pattern..], must_not: [..] },   // e.g. every `interface .*` that is an access port has `spanning-tree portfast`
    SectionWhen { parent, when: pattern, must: [..], must_not: [..] },                 // only sections containing `when`
    Snippet { config: text },                  // a golden block: hier-diff it, pass when nothing is missing
}
struct Finding { policy_id, rule_id, device_id, status: pass|fail|not_applicable|not_evaluated, evidence: [{line_no, line}], missing: [..], detail }
```

| Method | Params → Result |
|---|---|
| `compliance.policies.list` / `.get` / `.save` / `.delete` / `.duplicate` | CRUD; built-ins are read-only (duplicate to edit), can be disabled |
| `compliance.policies.validate` | `{policy}` → `{ok, problems}` (regex errors, empty checks…) |
| `compliance.run` | `{policy_ids?, device_ids?, filter?}` → `{run_id, summary}` and stores the run |
| `compliance.results` | `{run_id?: latest, status?, severity?, device_id?, policy_id?, limit, cursor}` → `{findings, summary: {devices, rules, pass, fail, not_applicable, not_evaluated, score_pct, by_severity}}` |
| `compliance.runs` | history of runs (id, at, summary), so the score can be charted over time |
| `compliance.remediate` | `{run_id, findings: [{device_id, rule_id}]}` → `{change_id}` — renders the rules' remediation lines per device and calls `changes.create` (origin `compliance`). Never applies anything itself. |
| `compliance.test` | `{rule, text | device_id}` → the finding for one rule against pasted config (rule editor preview) |

Ship built-in policy packs as data (YAML/JSON embedded): a hardening
baseline for IOS/IOS-XE (password encryption, no HTTP server, SSH v2 only,
VTY transport input ssh + exec-timeout, logging host, NTP, banner, no
source-route, AAA new-model, no SNMP `public`/`private`, enable secret not
enable password, console timeout, unused ports shut — whatever can be judged
from the config text alone) and one for RouterOS `/export` (telnet/ftp/www
services disabled, strong SSH crypto, no default `admin` without password is
*not* decidable from an export — do not pretend it is; neighbour discovery
restricted, DNS allow-remote-requests off on edge…). Every built-in rule
needs a test with a passing and a failing config. Rules must be right about
the platform — a wrong hardening rule is worse than none.

Events: `compliance.finished {run_id, summary}`.

## Intended configuration and drift

* `config.intended.get/set/clear {device_id, text}` — the configuration (or
  the part of it) the device should have. Stored as a document; full files or
  fragments are both fine.
* `config.drift {device_id}` → `{supported, commands: [..], warnings, diff,
  version_id, version_number, fetched_at, ..}`:
  `hier::remediate(latest running, intended, syntax)` — what would have to be
  sent to make the device match. `config.drift.fix {device_id}` →
  `{change_id}` via `changes.create` (intent `intended`).
* `config.restore {version_id}` → `{change_id}`: a change whose intent is
  "make the running-config equal to this stored version" — computed by diff,
  reviewed and applied by the change pipeline; never a blind overwrite.

## Tests

Backups against fake devices (first backup, unchanged second, changed third →
event + audit + diff; startup vs running → `config.unsaved`; a device that
fails; a monitor-only device skipped; a device type whose own read is not a
read, a radio survey among them; cancellation mid-job; concurrency bound); the
history (numbers, dates, lines added and removed, the copy a change saved,
unsaved lines and the devices that have none, pins and their reasons, deletion,
what stays and what is said of what is gone);
retention incl. pinned versions; search (plain, regex, section path, context
lines, redaction of secrets in results, invalid regex); diff sections; compare,
with and without the devices' own names; export/refusal; every `Check` variant
with pass/fail/not-applicable
cases incl. `each` semantics and whitespace normalisation; every built-in
rule; `compliance.remediate`/`config.restore`/`config.drift.fix` produce the
right `changes.create` call (register a stub `changes.create` in the test
app and assert on what it received); redaction on by default and audited
when turned off.
