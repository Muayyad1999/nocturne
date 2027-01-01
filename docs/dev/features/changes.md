# Feature: changes (`nocturne-changes`)

The one path by which Nocturne changes a device. A person, a template, a
compliance fix, a restore or the AI assistant all end up here with the same
thing — "these devices should get this configuration" — and from then on the
pipeline is the same: **plan** (exact commands, predicted diff, risk),
**approve** (bound to that exact plan), **apply** (backup, dead-man switch,
send, verify), and **roll back** when verification fails.

This is why Nocturne is allowed to touch production: nothing reaches a
device that a human has not seen in its final form, a change can be undone,
and one that cuts off its own management access undoes itself. Where a device
type cannot give the last two, the plan says so before it is approved and the
record afterwards — see [Device types nothing is worked out
for](#device-types-nothing-is-worked-out-for).
Correctness here matters more than anywhere else in the product.

Engines: `nocturne-drivers` (`ConfigSpec::remediate` — the only way to have
commands worked out, `hier::{ConfigTree, text_diff}`,
`policy`, `session::CliSession::{configure, save, fetch_config, exec}`,
profile `config.guard` and `config.secrets`), `nocturne-ai` (`Redactor`),
core `connect::cli` (+ `Cli::session()` — this is the only crate allowed to
use it), `collect`, `jobs`. Config versions are stored through
`store.config_insert`; pin them with RPC `config.pin` when that method
exists (tolerate its absence).

## Model (contract)

This is the record as it is **kept**. What a method answers is a view of it
— see [Secrets](#secrets-contract) for which fields a view changes.

```rust
struct Change {
    id, title, description,
    origin: user|assistant|template|compliance|restore|drift|playbook,
    state: ChangeState,
    targets: Vec<Target>,
    options: Options,
    approval: Option<Approval>,
    created_at, updated_at, created_by: String,       // "user" | "assistant" | …
    ticket: Option<String>,                           // free-text reference (change-request number)
    job_id: Option<String>,                           // the job planning or applying it, or that last did
    undoes: Option<String>,                           // set by `changes.rollback` on the undo it creates: the change it undoes
    undone_by: Option<String>,                        // on that change: its latest undo (see On-demand undo)
}
enum ChangeState { Draft, Planned, Approved, Applying, Applied, Failed, RolledBack, PartiallyApplied, Cancelled }

struct Target {
    device_id,
    intent: Intent,
    plan: Option<Plan>,
    result: Option<TargetResult>,
}
enum Intent {                                        // #[serde(tag = "type", rename_all = "snake_case")]
    /// Configuration-mode lines exactly as they would be typed (section headers included).
    Lines { lines: Vec<String> },
    /// Desired configuration (whole file or fragment): the commands are computed by hier diff against the running-config.
    Intended { config: String, /// true: the device must equal `config` (remove what is not in it); false: `config` must be present (additive)
               exact: bool,
               /// what the device kept apart from `config` when it printed it (Planning); set by an undo
               apart: Option<String> },
}

struct Plan {
    commands: Vec<String>,               // exactly what will be sent in configuration mode, in order
    written: Vec<Written>,               // the lines that are sent in other words than they were given in (Names the way the device writes them); [] where there are none
    rollback: Vec<String>,               // what undoes it, computed from the same diff (empty = cannot be computed; see `warnings`)
    diff: TextDiff,                      // predicted running-config before → after
    risk: Risk,                          // `reasons` hold no secret value (`<hidden>`)
    protected_hits: Vec<ProtectedHit>,   // why this needs a typed confirmation; `command` is a line, `subject` and `why` hold no secret value
    warnings: Vec<String>,               // hold no secret value (`<hidden>`)
    base_version_id: i64,                // the running-config backup the plan was computed against
    base_sha256: String,
    apart: Option<String>,               // what the device keeps apart from the configuration it prints, where the change is about it (Planning)
    guard: Option<GuardPlan>,            // the dead-man switch that will be armed, if any
    no_way_back: String,                 // why nothing is sent to undo this change, whatever goes wrong (the device type's reason; "" = a way back is worked out)
    by_items: bool,                      // RouterOS: the commands were worked out item by item; absent in the plan of an earlier version
    plan_hash: String,                   // sha256 over device, commands, rollback, base_sha256, apart, options
    planned_at,
    predicted_sha256: String,            // sha256 of the predicted configuration ("" = it could not be predicted)
    profile: String, maturity: String,   // the device type the plan was computed for, and how far it has been checked
}
struct Written { given: String, sent: Vec<String> } // one line given, and the one or several sent for it; configuration lines, hidden in a view like `commands`
struct Risk { level: low|medium|high|critical, reasons: Vec<String> }
struct ProtectedHit { kind: String, subject: String, command: String, why: String }
                                     // kind `no_dead_man_switch` is not a protected resource but asks for the same typed name (below)
struct GuardPlan { name, minutes, arm: Vec<String>, disarm: Vec<String>, effect }

struct Options {                                     // #[serde(default)]
    save: bool,                    // persist to startup after a verified apply (default true)
    guard_minutes: Option<u32>,    // arm the platform's dead-man switch; None = decide from risk (see below)
    parallel: u32,                 // devices at a time (default 1 — one at a time, in order)
    stop_on_failure: bool,         // default true: a failed device stops the remaining ones
    verify: Verify,
    rehearse: bool,                // reserved for the lab twin (ignore for now)
}
struct Verify {                                      // #[serde(default)]
    config: bool,                  // default true: re-read the running-config and check it is what the plan predicted
    neighbors: bool,               // default true: no LLDP/CDP neighbour that existed before may be gone afterwards
    interfaces: bool,              // default true: no interface that was up before may be down afterwards (except ones the change shuts down)
    routes: bool,                  // default false
    pings: Vec<String>,            // addresses the device itself must still be able to ping afterwards
    settle_s: u32,                 // wait before verifying (default 5; 0 for lab devices)
}

struct Approval { by, at, plan_hashes: Vec<String>, note, confirmed_devices: Vec<String> }

struct TargetResult {                                 // nothing in here holds a secret value: `<hidden>` stands where one was
    state: pending|applying|applied|failed|rolled_back|rollback_failed|skipped|guard_fired|left_as_is,
                                                      // guard_fired: the dead-man switch will fire and take the change away
                                                      // left_as_is: it went wrong, and nothing was sent to undo it, because nothing is worked out for this device type
    started_at, finished_at,
    steps: Vec<Step { name, ok, detail, at }>,       // connect, drift check, snapshot, backup, arm guard, apply, verify, rollback (or `way back`, ok: false: why none was sent), reconnect, guard, disarm guard, save, final backup; `record` where it could not be written down that the device is being changed
    sent: Vec<CommandOutput>,                         // every configuration line that was sent with the device's answer, values hidden (the planned lines are whole in the plan)
    failed_line: Option<usize>, error: Option<String>,
    before_version_id: Option<i64>, after_version_id: Option<i64>,
    difference: Option<TextDiff>,                     // the configuration read before the change and after it, compared (values hidden); None where nothing could be read afterwards, or where the plan predicted it and it came out so
    verification: Vec<Check { name, ok, detail, not_run }>, // not_run: the check could not be made (ok is then true and means only "did not stop the change")
    transcript: String,                               // session transcript, values hidden
    redacted: bool,                                   // written down with its values hidden: `true` for every result recorded since the engine hides them, and always `true` in an answer
}
```

## RPC (contract)

| Method | Params → Result |
|---|---|
| `changes.list` | `{state?, device_id?, origin?, limit?, cursor?}` → `[ChangeSummary]` (no plans/results/transcripts, so no configuration lines) newest first |
| `changes.get` | `{id, redact?: true}` → `ChangeView` = `Change` + `{redacted: bool, hidden: N}`. `redact: false` answers the lines exactly as they will be sent and is audited — see [Secrets](#secrets-contract) |
| `changes.create` | `{title, description?, origin?, ticket?, targets: [{device_id, intent}], options?, plan?: bool}` → `ChangeView` (state `draft`; `plan: true` also starts planning and returns `{change: ChangeView, job_id}`). An intent that carries a redaction placeholder, or [a line that cannot be typed](#what-can-be-typed-contract), is `invalid`. |
| `changes.update` | `{id, title?, description?, ticket?, targets?, options?}` → `ChangeView`. Only in `draft`/`planned`; any change to targets or options discards the plans and the approval. An intent that carries a redaction placeholder, or a line that cannot be typed, is `invalid`. |
| `changes.plan` | `{id}` → `{job_id}`; fills `target.plan` for every target, state → `planned`. A finished change (`failed`, `rolled_back`) planned again starts over: its results and its `undone_by` are cleared and it is a `draft` until its plan is in. `conflict` (`details.change_id`) while an undo of it waits, or, for an undo, while another undo of the same change waits — see [On-demand undo](#on-demand-undo) |
| `changes.approve` | `{id, plan_hashes: [..], confirm?: {device_name: typed_text}, note?}` → `ChangeView` (state `approved`) |
| `changes.unapprove` | `{id}` → `ChangeView` (state `planned`) |
| `changes.apply` | `{id}` → `{job_id}` — requires `approved` with hashes still matching |
| `changes.rollback` | `{id, device_ids?}` → `{change: ChangeView, job_id}` — sends nothing: creates the change that undoes this one (state `draft`, `undoes` set) and starts planning it (`job_id`); that change is approved and applied like any other. `invalid` when `id` is itself an undo (an undo is not undone in turn). See [On-demand undo](#on-demand-undo) |
| `changes.cancel` | `{id}` — draft/planned/approved → cancelled; applying → cancels the job (the device in flight completes or rolls back; none is left half-configured) |
| `changes.delete` | `{id}` — not while applying; the audit trail keeps the record that it existed |
| `changes.preview` | `{device_id, intent, options?, redact?: true}` → `PlanView` = `Plan` + `{redacted: bool, hidden: N}`, without creating anything (the "what would this do" behind the quick-configure box). `redact: false` is audited. A line that cannot be typed is `invalid`, without logging in. |
| `changes.assistant_apply` | `{id}` → `{job_id}` or `forbidden` (`details.needs: "human_approval"`) — a planned or an approved change, the same decision for both; see Autonomy |

Every `ChangeView` answered by a method other than `changes.get {redact:
false}` is the redacted one.

Events (contract): `changes.changed {ChangeSummary}` on every state change;
`changes.progress {change_id, device_id, step, ok, detail}` while applying
(an undo included: it is applied by `changes.apply` like any change). `detail`
is the step's detail as it is recorded: it holds no secret value.

## Secrets (contract)

A configuration is full of secrets that are no vault credential — enable
secrets, communities, routing, RADIUS and TACACS keys, pre-shared keys — and a
change is made of configuration lines. A change that only renames a port
still carries, in three lines of diff context and in the detail of a failed
check, whatever stands next to the line it touches. `src/redact.rs` is the
one place that decides what text of a change leaves the engine, and it leaves
in one of two forms.

**The lines themselves** — `intent.lines` / `intent.config`,
`plan.commands`, `plan.rollback`, `plan.diff.lines[].text` and
`plan.protected_hits[].command` — are kept exactly as they will be sent:
they are what is hashed, approved and sent, and what a re-plan starts from.
They are never answered as they are kept. Every method answers a **view**:

* by default each secret value in those fields is replaced by a placeholder,
  `<secret:3>` (`<secret:3:weak>` for a notorious default such as `public`).
  There is one table per answer: the same number is the same value on every
  line and on every device of that answer, and means nothing in another
  answer. The view says `redacted: true` and `hidden: N`, the number of
  different values hidden in it; `hidden: 0` means the lines shown are
  exactly the lines that will be sent;
* `changes.get {id, redact: false}` and `changes.preview {…, redact: false}`
  answer those fields whole (`redacted: false`, `hidden: 0`). This is how a
  person sees the exact plan they approve, and it is on record: an audit
  entry `changes.view_unredacted` for each device whose lines hold a value
  (in that device's own trail, detail `{change_id, values}`), or one entry
  without a device when nothing in the change was hidden. A preview writes
  one entry for its device (detail `{values}`). No other method answers the
  lines whole;
* `plan_hash` is computed over the kept lines and is the same in both views.
  An approval names that hash whichever view the person read, and what is
  sent is always the kept lines. Reading a change never writes to it.

**Everything said about the lines** holds no secret value at all, in any
view and at rest: `<hidden>` stands where one was. That is
`plan.warnings`, `plan.risk.reasons`, a hit's `subject` and `why`; the whole
of `TargetResult` (`steps[].detail`, `verification[].detail`, `error`,
`sent[]`, `transcript`); every error message and its details; the
`changes.progress` event; job log lines, job results and job errors; audit
details. It is written with the value already hidden — a detail names the
line and its section and says what differed (``missing from the device:
`line vty 0 4 / password <hidden>` ``), never the value — so an unredacted
read does not bring it back: `redact: false` is for the plan, not for the
record of what happened. It is `<hidden>` and not a numbered placeholder
because this text is read long after the table that numbered it is gone,
and a number from one table beside a number from another reads as "the same
value" when it is not. A result says `redacted: true` when it was written
this way; one that does not is a record from before this rule existed, and
is hidden each time it is read (it is not rewritten).

The rules for what is a secret are the engine's (`nocturne_ai::Redactor`)
plus the device type's own `config.secrets` patterns (the type the plan was
computed for; the device's own while there is no plan). Each line is read as
a line (several rules know a secret only by the word its line begins with):
a device type's patterns are applied in multi-line mode (`^` and `$` at every
line, `\r\n` a line end), so a whole configuration is read in one pass. A line
quoted in a sentence and a path such as `line vty 0 4 / password …` are read
whole and then part by part — whole first, because in a flat configuration
(RouterOS, Junos `set`, a file of `key=value`) a ` / ` stands inside a quoted
value (`password="a / b"`) and separates no sections. A command echoed after
a prompt in a transcript is read as if it began a line.
A value the rules recognised in the device's configuration or in the
change's own lines is also hidden where nothing around it says what it is —
in a device's answer, in an error — when it is distinctive enough not to be
an ordinary word. Over-redaction is the safe way to be wrong.

A placeholder is never sent. Hand-written lines that carry one
(`<secret:N>`, `<secret:N:weak>` or `<hidden>`), and an intended
configuration that carries a numbered one, are refused with `invalid` by
`changes.create`, `changes.update` and `changes.preview`: they were copied
out of a view, and planning them would configure the placeholder itself as
the community or the key. Planning refuses, with `invalid`, any computed
command that carries a placeholder of either form — so an intended
configuration read from a device that masks its own secrets may say
`<hidden>` on lines that are not going to change, and may not on one that
would be sent. To edit the lines of an existing change, start from
`changes.get {redact: false}`.

Audit details never quote a device and never hold a value: an apply's entry
carries the plan's hash, the planned commands with their values hidden and
the names of the steps that failed (`failed_steps`), not the error text; a
planning failure carries the device and the error code; a rollback carries
each device's state; a delete carries each plan's hash and its commands with
their values hidden.

What this asks of a caller:

* **A screen** shows the default view, rendering `<secret:N>` as it does for
  a stored configuration. When `redacted && hidden > 0` it offers, beside
  the plan and the approval, to show the hidden values: one
  `changes.get {id, redact: false}` made when the person asks, kept only for
  as long as that plan is on screen and never refetched by itself on a
  `changes.changed` / `changes.progress` event (each such read is an audit
  entry). `plan_hash` for `changes.approve` comes from either view. Steps,
  checks, errors, sent lines and transcripts are shown as they are;
  `<hidden>` in them is all there is.
* **Another feature that needs the real lines** (exporting a change as a
  playbook) must ask for `redact: false`, and must not use the lines of an
  answer that says `redacted: true` with `hidden > 0`: they are not the lines
  that would be sent.
* **The assistant** is given the default view. Its placeholders are numbered
  in this engine's table for that answer, not in the chat's: the assistant's
  gate has to treat `changes.get`, `changes.create`, `changes.update` and
  `changes.preview` as answers redacted elsewhere, so that a number copied
  out of one is never restored to a secret of the chat.

## Planning

For each target, over one CLI session:

1. Fetch the running-config; store it as a version (`base_version_id`).
   Where the change is about something the device keeps apart from it, read
   that too ([What a device keeps apart](#what-a-device-keeps-apart)).
2. Build the command list:
   * `Lines`: the lines as given, validated against the tree: each must be
     parseable into the platform's hierarchy (a sub-command with no section
     header before it is an error, not a guess), and written the way the
     device writes them ([below](#names-the-way-the-device-writes-them)).
     Every line is looked at before one is refused
     ([Lines that are refused](#lines-that-are-refused)). They are sent in the
     order given, with one exception, which a warning names: QoS lines whose
     order is all that is wrong with them ([Quality of
     service](#quality-of-service)).
   * `Intended`: `ConfigSpec::remediate(running, intended)`, the intended
     configuration written the way the device writes it first; for
     `exact: false` drop the removals, and the entries of an access list the
     device has already: what is missing in it is added at its end, and where
     the configuration given has it in front of one that is there, a warning
     says so. On RouterOS both are worked out item by item
     ([RouterOS](#routeros-a-configuration-is-items)).
   On platforms where it reports `supported: false`, and on device types that
   refuse computed commands, `Intended` is refused with the reason; `Lines`
   still works.
   * The commands are held to what the device's console takes as text
     ([What can be typed](#what-can-be-typed-contract)).
3. Predict the result by applying the commands to the tree (`ConfigTree`
   — add what you need to `nocturne-drivers::hier` if it lacks "apply these
   commands to this tree"; that crate is yours to extend in `hier.rs` only,
   with tests) and diff. The predicted config is what `Verify.config`
   compares against after the apply.
4. Compute `rollback` = `remediate(predicted, running)`. A port that only the
   prediction says something about is emptied line by line: a way back takes
   no section away that was there ([Applying](#the-way-back), step 7). If it cannot be
   computed, say so in `warnings` and raise the risk one level: a change that
   cannot be undone automatically is not low risk. The same when it can be,
   but on IOS syntax the device would refuse a line of it for a QoS reason
   (the refusals of step 5, followed from the prediction): the warning names
   the line, because a rollback refused half way leaves the device half way
   back. A rollback line that cannot be typed is left out of it, with its
   section if it opens one: a warning names it, somebody would have to put it
   back by hand, and the risk is never `low`.
5. Classify every command with the platform policy. A `Dangerous` command
   (`reload`, `erase`, …) is refused outright at planning: the pipeline
   configures, it does not operate. On IOS syntax, commands a device would
   refuse for a QoS reason are refused here too (`invalid`, with the line and
   the way past it) — see [Quality of service](#quality-of-service).
6. Risk and protected resources — rules below.
7. The dead-man switch, if one is to be armed (Applying, step 4). Where it
   reloads the device, what it brings back is the *saved* configuration, so
   the plan reads that too, while there is still time to act on it:
   * nothing is saved (the device type's `config.no_startup`, or a saved
     configuration without a statement in it): the reload would bring the
     device back empty, which is worse than any change that went wrong. No
     switch is armed, not for the risk and not because `guard_minutes` asked
     for one; the plan says so and how to have one (save, plan again), and a
     change of high risk or more is a level riskier for it;
   * the saved one differs from the running one: the plan names the lines,
     because somebody's unsaved work would go with this change;
   * it does not begin with the statement the running one begins with (the
     software's version, which the device writes first): it was typed, copied
     there or written by another release, and differs in lines nobody changed.
     The plan says that it cannot tell whether anything is unsaved;
   * it could not be read: the switch stays, and the plan says that the
     device may come back empty.

   And a switch an earlier change left armed on this device goes off whatever
   this one does: the plan names that change and the time, and arms a switch
   of its own whatever its risk. Armed, that takes the place of the one that
   is running (`reload in` again), and it is cancelled once this change has
   passed its checks. Where the plan arms none (`guard_minutes: 0`, or
   nothing saved), it says that the other has to be cancelled by hand.
   Where the device still holds something of the earlier change (it is not
   what it was before it), its switch is the way back: the risk is then high
   at least, with that as the first reason, because this change takes that
   away and saves what the other left — a person decides that, never the
   assistant.
8. `plan_hash`.

A plan is only valid for the configuration it was computed against: applying
re-reads the running-config and refuses with `conflict` ("the configuration
of X changed since this was planned — plan again") if its sha256 differs from
`base_sha256`.

### What a device keeps apart

The pipeline knows a device by its running configuration, and not every
device prints all of its configuration there. A Cisco switch has its VLANs in
a file of their own and says nothing of them in `show running-config` unless
it is in VTP transparent mode; a switch nobody has set is a VTP server. Taken
for all there is, that configuration made every change that named a VLAN fail
its check; it made the rollback remove a VLAN that had been there all along,
with the ports in it, and call the switch as it was; and it did not show that
a VLAN the change had removed was still missing.

What a device keeps apart is data of its type (`config.apart` in
[profiles](../../profiles.md)): the lines it is about, the collector that
reads it, and how its configuration would have it. Where a change has such a
line (typed, or at the top level of an intended configuration; for VLANs also
`vtp mode`, which decides whether they are printed) and the running
configuration has none, it is read by that collector over the same session
and kept in `plan.apart`, written as configuration. The two together are then
what the change is predicted from and goes back to:

* the plan's warnings say that these are read on their own, and that only
  what that shows of them (of a VLAN: that it is there, its name, whether it
  is suspended or shut down) is checked and can be put back;
* it is read again at the drift check ("the VLANs of X changed since this was
  planned — plan again"), at the configuration check, and after a rollback;
* the version stored and `base_sha256` are, as for any plan, of what the
  device printed; what it keeps apart is in `plan.apart`, and in the plan's
  hash;
* a read that fails, or is only partly good, refuses the plan ("they could
  not be read on their own … without them this can be neither checked nor
  undone"): that a device shows none is not that it has none. An answer
  without the rows every such device has (`config.apart.always`: VLAN 1 and
  VLAN 1005) is such a read, whatever it says instead. A line that what is
  read says nothing about (`remote-span` in a VLAN) refuses the plan as well:
  it would be missing whatever the device made of it, and be taken away by the
  undo where it had been there before;
* the reload of a dead-man switch does not undo it, because it is saved apart
  too: the switch's `effect` says that it may stay as it is then;
* a section every such device has and no configuration of it shows
  (`config.apart.fixed`: VLAN 1 and 1002 to 1005) is in no change, by itself
  or in a line for several: the plan is refused, on a device that prints the
  others too, because what the change did to it would be seen by nobody;
* an undo on demand has what the device kept apart before the original change
  in its intent (`apart`), and goes back to that as well;
* an exact configuration that says nothing of it, where the device prints it
  now and the lines that decide that (`vtp mode`) are not the same in both,
  does not say that there was none. What the device has of it stays as it is,
  and the plan says so. The undo of a change to a time server would else
  remove every VLAN of a switch that somebody has since set to VTP
  transparent mode;
* a plan made before plans had this is refused at the drift check, and an
  undo of a change applied before then says that it leaves the VLANs as they
  are.

A change that is not about it reads nothing more and says nothing of it. One
thing is not seen: a switch that makes the VLAN of a port itself (`switchport
access vlan 30` where there is no VLAN 30) has one more afterwards, and keeps
it when the change is undone.

A line is about a VLAN as the switch reads it: `no vlan  30`, with a blank too
many, is planned and sent as `no vlan 30`. What a VLAN or a switch is anyway is
printed by none, so it is not missing afterwards: `state active`, `name
VLAN0040` in VLAN 40 (`VLAN40` is a name like any other), `vtp mode server`. In
an additive configuration such a line still makes a suspended VLAN active, and
a configuration without it does not. Nor does one ask for `aaa new-model` by not
repeating the `no aaa new-model` that the device prints. `vlan 40` with nothing
in it does ask for VLAN 40.

No two VLANs of a switch have one name. Where a computed change, a rollback
among them, gives a name to one VLAN that another still has, the other gives it
up first (`no name`).

Switches of one VTP domain give each other their VLANs. A change that makes
VLAN 40 on several servers of one domain finds it on the second already, and
stops there ("the VLANs of X changed since this was planned"): one server of
each domain is enough. A VTP client refuses the line, and is left as it was.

Lines for several VLANs (`vlan 10,20-22`, `no vlan 10,20`) are a section for
each VLAN wherever configurations are compared, typed or undone: to undo
`vlan 10,20` where VLAN 10 was there is `no vlan 20`.

### Names the way the device writes them

A device takes `interface fa0/1` and `interface vlan 99`, and writes
`interface FastEthernet0/1` and `interface Vlan99`. Everything in a plan goes
by the text of a line: what the change is predicted from, the protected
resources, the hash, the way back, the check afterwards. So what somebody
typed, and an intended configuration, is written the way **this device** writes
it before any of them sees it. A change that only spells differently has the
same `commands`, `rollback`, `risk`, `protected_hits`, `guard` and `plan_hash`
as the one in the device's own words (`tests/property.rs` holds that over
generated configurations). Taken as typed, `interface fa0/1` was a section
beside the real one: missing after the change, and undone with `default
interface fa0/1`, which empties the port, or `no interface vlan 99`, which
deletes the interface the switch is managed through.

It is done for the grammars of IOS and VRP; lines of the others are sent as
they are given. What is written otherwise is in the plan, as
`written: [{given, sent}]`, each line once: no warning, because nothing is
wrong. It is not part of `plan_hash` (`commands` is), and its lines are hidden
like the plan's other lines.

**A port** (`names.rs`, `nocturne_drivers::ifname`):

* in a header — `interface X`, `no interface X`, `default interface X`,
  VLAN interfaces, port channels, sub-interfaces — and where a line names one
  as an argument: `passive-interface`, `ip route … X`, `ip nat … interface X
  overload`, `source-interface X`, `track 1 interface X line-protocol`,
  `standby 1 track X`, `monitor session 1 source interface X - 3`. Which words
  stand in front of a name is a list (`ifname::mentions`): a word is never
  taken for a port for how it looks.
* Upper and lower case, a kind cut short, a blank in front of the number and
  leading noughts are all the same name. First choice is the name the running
  configuration has; then the way the device writes others of that kind; then
  the device type's (`config.interface_kinds`: `port-channel1` on NX-OS,
  `Port-Channel1` on EOS); then the long form, or the name as it was given
  (`interface_names`). Where the configuration has the very line in other
  words, those: IOS keeps the ports of a mirror session by their short names.
* A name that can be two interfaces is refused with both.
* What somebody wrote as text is not touched: what follows `description`,
  `remark`, `name`, `location`, `contact`, `banner`, `password`, `secret`,
  `key`, `community`, `username`, or a quotation mark.
* A port the configuration does not have: a warning (``` `SW1` has no
  `GigabitEthernet0/99` in its configuration; the device may refuse it ```),
  never low risk, and a dead-man switch. A VLAN interface, loopback, tunnel,
  port channel or sub-interface this change makes is new, not missing; the
  port a new sub-interface is on has to be there like any other. On a
  device type that leaves ports without a setting out of its configuration
  (`config.lists_every_port: false`: IOS XR, ProVision) nothing is said.
* The header of a sub-interface can say more than its name (`interface
  Serial0/0/0.1 point-to-point`): it is entered by its name alone, and one
  that says something else than the device has is refused, because it would be
  a second section, whose way back removes the first.
* A word that looks like one of the device's ports in another spelling, where
  Nocturne does not know a port to be named, is sent as it is: with a warning,
  never low, with a dead-man switch.
* A device that prints a blank in front of the number (`interface ethernet
  1/1/2`) has its names written with it, new ones of that kind too.

**Several at once.** `interface range fa0/1 - 4 , gi0/1`, `fa0/1-4`,
`interface Ethernet1/1-4,Ethernet1/6` are a section for each port with all
that was typed for them, under each; the plan's `written` has the line with
the headers sent for it, so a screen can say "written out for 5 ports". Every
port has to be there, as on the device: one that is not is refused, with the
last one there is. So is a list that cannot be read for certain, one of more
than 4096 interfaces (all its ranges together), a list kept
on the device (`interface range macro X`), and a VLAN interface in an
`interface range` that the configuration does not have ("The interface range
command only works with VLAN interfaces that have been configured with the
interface vlan command": Cisco, Catalyst 2960 Configuration Guide, 15.2(1)E,
[Configuring Interface Characteristics](https://www.cisco.com/c/en/us/td/docs/switches/lan/catalyst2960/software/release/15-2_1_e/configuration/guide/2960_scg/swint.html)).
`vlan 10,20` is a section for each VLAN where configurations are compared
(above), and is sent as it was given.

**Another section's header** (`sections.rs`) enters the section the device
has: `vlan 0010`, `router ospf 01`, `line console 0`, `class-map VOICE` for
`class-map match-any VOICE`, `ip access-list WEB` for `ip access-list extended
WEB`, `route-map OUT` for its one entry, `address-family ipv4 unicast` for
`address-family ipv4`. `line vty 0 15` is `line vty 0 4` and `line vty 5 15`
where those are the groups there are; a part of a group is refused, because
how the device prints the lines once they are set apart cannot be told. One
name that the device has as something else is refused with what it has: `ip vrf
RED` where there is a `vrf definition RED`, `router bgp 65009` beside `router
bgp 65001`, `ip access-list standard WEB` beside the extended one, `route-map
TWO` with two entries. Names that differ in capitals alone are two: sent, with
a warning, never low, with a dead-man switch.

An access list with a number is printed as lines, and edited in its section:
`no access-list 101 permit ip any any` is refused with the section to write it
in ("You cannot delete an entry from a numbered access list; trying to do so
will delete the entire access list": Cisco,
[IP Access List Overview](https://www.cisco.com/c/en/us/td/docs/ios-xml/ios/sec_data_acl/configuration/15-mt/sec-data-acl-15-mt-book/sec-access-list-ov.html)),
and the way back of a change to one takes the entry out in `ip access-list
extended 101`
([numbers as names](https://www.cisco.com/c/en/us/td/docs/ios-xml/ios/sec_data_acl/configuration/15-e/sec-data-acl-15-e-book/sec-acl-seq-num.html)).

The check after a change compares lines the same way: a port is the same port
however it is spelled, and a port with nothing on it is no difference.

What the devices print is from the makers' documentation and the recorded
configurations in this repository. Nobody here has seen a real device answer
these lines.

### RouterOS: a configuration is items

What an export prints as lines are items in menus. An item has properties, some
menus go by the order of their items, some items are always there and only ever
set, and properties name other items. Nothing is worked out on the text: it is
read into items (`nocturne_drivers::routeros`), and everything here, the plan,
the prediction, the check, the way back, the undo, and drift and restore in
[config](config.md), goes by those.

**Reading.** `/export`, terse or not, of version 7 and 6: wrapped lines and
values broken in the middle, comments (the `# inactive time` the router puts
between a menu and its item), scripts of several lines, every escape, `set` of
fixed items (`[ find default=yes ]`, `telnet`, a number), items in braces. A
number is a place among all items at that moment, so a built-in queue type is
known by its name. What cannot be read is kept as it stands and named, and its
menu is left alone.

**What is known of a menu is data**, `routeros/menus.yaml`, 245 menus, read off
real routers (CHR 7.16.2 and 6.49.17): what makes an item itself, whether order
counts, which values may not be there twice, which properties name other items,
what is always there, what each property is when an export does not mention it,
which are secrets and which of those version 7 leaves out, and what `find` does
not find. A menu that is not in it is not guessed at: its items are compared by
everything they hold and in their order, and the plan says so.

**The difference** is what is new, gone, other (property by property), in
another place, or there twice. Two ways to write a value, and a default that is
spelled out, are no difference. Where versions 6 and 7 have different defaults
(`differs`, 17 properties), a configuration that does not mention one may mean either, and
that is not counted as a difference.

**The commands:**

* an item that is there is `set`, only what is other; one that is missing is
  added, where order counts in front of the one it belongs before
  (`place-before`); one that stands elsewhere is moved;
* whatever is changed, moved or removed is found by its values, in quotes, and
  **counted in the same line on the router before anything happens to it**:
  `remove [:if ([:len [find where …]]!=1) do={:error "failure: this is not the
  one item it was when the change was planned"}; find where …]`. Another number
  than the plan saw refuses the line, and the change is taken back. Of several
  items that are the same in everything, one is taken by its place among them;
* a thing is made before what names it and goes after it; a value two items may
  not share is free before it is given away;
* an item that is the same in all but its name, or holds what only one may hold
  (the VLAN number on a port), is renamed and stays itself: whatever names it
  goes on naming it, and nothing goes down;
* what belongs to the action of a rule (`new-mss`, `reject-with`, a list to add
  to) goes with the action and is not taken off by itself, which the router
  refuses; one that comes with a new action and is not mentioned is said with
  its default, because the router keeps the value of an earlier time unseen;
* text is written so that both versions keep it: `?` as `\3F`, `$` as `\$`,
  what is not ASCII byte by byte.

An item that cannot be told from others that differ (the router's `find` does
not find everything) is left alone and named. So is a change back to a default
that is not known.

**`exact: false`** adds and sets, and never removes, moves, or resets anything.
**`exact: true`** removes, and the plan's warnings count and name what goes.

**Secrets.** Version 7 leaves passwords, pre-shared keys and private keys out of
what it exports. One that was left out is no difference, and is never written as
an empty value: an item that is there keeps the one it has, and one that would
have to be made anew is not made, with a warning that names it and the property.
It is made without one, and the plan says so, only where that lets nobody in
(a WireGuard peer without its second key does not work), where the router makes a key
of its own, and where its other properties say that there is none (a VRRP
without authentication). Which is which stands in `menus.yaml`.
`password=""`, written out, is an empty password. A secret that is given for an
item that is there is set again, since nobody can see whether it is another one,
and the plan says so. Where neither configuration shows any, that the passwords
are the same is not known, and a plan and a drift without any command say that
too.

**Not covered:** what an export does not show, `/user` and files among it. Typed
lines are predicted where they are of a form above (`add`, `set`, `remove`,
`move` with values, a `find` of plain comparisons); others leave the change
without a prediction.

### Lines that are refused

Keywords that are cut short or in capitals (`int fa0/3`, `desc`, `sw acc vl
10`, `no shut`) are never written out silently: a change is read by people,
and what an abbreviation meant is for them to say. Every line is looked at
before the answer, which is one `invalid` with

```jsonc
"details": {
  "index": 0, "line": "int gi0/2", "section": null,   // the first of them
  "lines": [
    {"index": 0, "given": "int gi0/2", "full": "interface gi0/2",
     "why": "`int` is an abbreviation of `interface`",
     "words": [{"at": 0, "given": "int", "full": "interface"}]},
    {"index": 6, "given": "username ann sec <hidden>",
     "full": "username ann secret <hidden>",
     "why": "`sec` is an abbreviation of `secret`",
     "words": [{"at": 2, "given": "sec", "full": "secret"}]}
  ]
}
```

Which words there are goes by the section a line stands in (`phrases.rs`:
`acc` is `access` behind `switchport`), then by a list of keywords
(`abbrev.rs`). A word neither knows is kept and never low risk, and so is one
in capitals behind words that are not all known: `NAT` in `ip nat inside source
list NAT` is as likely a list's name. `tests/fixtures/ios-lines.txt` holds
lines of every kind written out, none of which may be refused.

`full` is there when there is exactly one reading, else `null`. Other reasons
(a sub-command outside its section, a port that is not there, a marking that
cannot be checked) are in the same list. `given` and `full` never hold a
secret value, so a screen that offers to put the full words in replaces
`words[].at` (counted between blanks, from 0) in the line the person typed,
and never sends `full`. `changes.preview` answers the details; the job of
`changes.plan` has the message only.

In an intended configuration a header that is cut short is refused (a word of
its own, it would be a section no device prints); a line under one is sent as
it is, with a warning, never low, with a dead-man switch.

A secret value is known by the keyword in front of it, and a keyword cut short
is none the rules know (`username ops privilege 15 sec …`, `snmp-server host
10.1.1.1 ver 2c …`). So the words that stand in front of passwords, keys and
communities are in `phrases.rs` in full, such a line is refused, and its value
is hidden in the refusal; in an intended configuration it is refused as well.
What is left is a command Nocturne does not know at all (`server-private
10.1.1.1 ke …` in a group of servers): nothing behind its first word is looked
at, and a value behind a keyword cut short there is shown.

What belongs to the session and not to the configuration, which people copy
along with it, is refused with what it does and no `full`: how the
configuration is entered, put into force, thrown away and saved
(`config.enter`, `.commit`, `.abort`, `.exit` and `.save` of the device type,
on every grammar, however short and whatever follows: `conf t`, `wr`,
`commit confirmed 5`), and on IOS syntax `copy …`, `write …`, `do …`, what
only shows something (`policy.read_only`), and an `end` with more lines behind
it. So it is among the commands worked out from
an intended configuration that is not `exact`. Saved in the middle of a change, the
configuration its dead-man switch goes back to would be the changed one;
committed in the middle, half of a change would be in force unchecked.

### What can be typed (contract)

What a person approves is what the console takes, letter for letter. To a
console `^U`, a tab, `?` and, on one that reads seven bits, most letters that
are not Latin are keys. The session driver refuses them at the device
(`nocturne_drivers::typed`, [spec-profiles](../spec-profiles.md)); here they
are refused while somebody can still do something about it (`src/typed.rs`):

* `changes.create`, `changes.update` and `changes.preview` refuse a
  hand-written line that cannot be typed on its device, without logging in
  and without storing anything. For a device whose type is not known yet, and
  for an intended configuration (most of which is never typed), only control
  characters are refused here; the plan asks about the rest.
* Planning asks again, with the platform it is logged in to (and once every
  line has its meaning there: [Lines that are
  refused](#lines-that-are-refused)), about
  hand-written lines and about the commands worked out from an intended
  configuration. Of an undo, which nobody can edit, a command that cannot be
  typed is left out and named in a warning, and the risk is at least
  `medium`; if nothing would be left, the undo is refused.
* A rollback that is worked out from what the device holds, after a change that
  stopped half way, leaves such a command out as well: the others are sent, a
  failed `rollback` step names it, and the device does not count as rolled back.
* `changes.approve`, `changes.apply` and `changes.assistant_apply` refuse a
  stored plan with a line (rollback included) that cannot be typed:
  `conflict`, "Plan … again". Plans are kept, and one may be older than this
  rule or than the device type as it is now.

The refusal is `invalid` and says it to a person ("`ي` (letter 13) cannot be
typed on `SW1`: it reads only plain Latin letters, digits and signs, and may
take it for the Enter key. Write the description in Latin letters. The line:
`…`."). `details`:

| Field | Meaning |
|---|---|
| `reason` | `key`, `tab`, `break`, `letter`, `hidden`, `help`, `command` (a sign that makes a command of what follows it: `;` on NX-OS, `$` between quotation marks on RouterOS, `!` in a shell), `long`, `banner` |
| `index` | The line, from 0, in the lines (or the configuration) as given. Absent when the line was worked out. |
| `letter` | Where in the line, from 1, blanks in front not counted. For `long`, the first letter that would be lost. |
| `character`, `code` | `^U` and `U+0015`; the letter itself and its number. Empty for `long`. |
| `effect` | What the console does with it. |
| `instead` | The ordinary character to write, where there is one (`'` for `’`, a blank for a no-break space, `3` for `٣`), or the way to write this one (`\$`, `\D9\85`). For `help`, and for a `banner` of a kind the device type does not name, a sentence. |
| `length` | `[is, may be]` for `long`. |
| `instead_line` | The whole line as it can be typed, every such letter replaced (`description Ali's cafe`; on RouterOS a letter between quotation marks becomes its bytes, `\D9\85`). Absent when there is none, and when a secret stands in the line. The message says it too when there is more than one letter. |
| `line` | The line with its secrets hidden and its keys shown (`description x^Udo erase startup-config`). |

A letter inside a secret value is not told: then only `reason`, `index` and
`line` are there, and the message says that the secret value holds one. A key
press is always named.

Tabs are not refused here, they are made blanks in the change itself before
anything is stored, planned or hashed: each at the start of a line one blank,
a run with one in it between words one blank. So is the `\r` of a line that
was written on Windows.

The lines of a `banner …` over several hand-written lines are one command, as
they are in a plan computed from a configuration: `banner login ^C`,
`Keep out`, `^C` is planned, approved and sent as one.

### Risk and protected resources

Protected hits (each forces a typed confirmation — the device name — at
approval, whatever the autonomy setting):

* the device is marked `protected`;
* the management path: the interface/SVI that carries the address Nocturne
  reaches the device on (match `device.address` against interface IPs in the
  running-config), its IP address, VLAN, `shutdown`; the default route /
  default gateway; the VRF of that interface;
* how Nocturne gets in: `line vty`, `transport input`, `login`, AAA,
  `username`, `enable secret`, `ip ssh`, `crypto key`, ACLs applied to VTY or
  to the management interface (`access-class`, `ip access-group` there), and
  the entries of those ACLs; RouterOS `/ip service`, `/user`, firewall input
  chain, whatever a line finds its item by: a `set` or a `remove` is judged by
  the item in the running configuration, as it was and as it becomes;
* **trunk allowed-VLAN lists**: any `switchport trunk allowed vlan <list>`
  without `add`/`remove` on an interface that currently allows more — it
  replaces the list and can black-hole every other VLAN on the trunk. The
  planner must emit `add`/`remove` forms when the intent is a delta
  (`remediate` does), and flag the replacing form as a hit when a user typed
  it;
* `shutdown` on an interface that has an LLDP/CDP neighbour in the latest
  collected data, or that is a trunk / port-channel / routed uplink;
* removing a VLAN that has ports or an SVI, or suspending it or shutting it
  down, which takes the same ports off the network; changing spanning-tree mode or
  priority; `no router …` / removing a routing process or its networks;
  `no ip routing`; changing the hostname (breaks prompt matching mid-session
  — allowed, but the driver must follow it);
* QoS that holds back the traffic of the way in (`qos_on_management`, a
  management-path kind: critical) or of an uplink (`qos_on_uplink`: high) —
  see [Quality of service](#quality-of-service).

A device type without a dead-man switch (`config.guard`) asks for the same
typed confirmation for **every** change made of typed lines, as a hit of kind
`no_dead_man_switch`: a line that cuts Nocturne off there cannot be taken back
from here, and the rules above do not know every line that does. The hit is
added after the risk was worked out and does not raise it; a summary's
`protected_hits` does not count it, and the refusal of an approval without the
name gives its own reason, not "protected resources". The plan's first warning
says the same before anybody approves.

Risk level = the worst of: protected hits (→ high; management path or
access → critical); number of sections touched (> 20 → medium); removal of
whole sections (→ medium); something the device may take otherwise than it is
written, or not at all (a port it does not have: → medium, and a dead-man
switch whatever the level); cannot compute rollback (+1); platform profile
maturity not `verified` (+1); the device has no dead-man switch (+1 when
level ≥ high). Low is reserved for additive changes confined to access ports
/ descriptions / VLAN names / NTP / logging / SNMP location-type lines; no
QoS line is ever low, not even one that only marks traffic (a marking decides
the queue it takes on every link after this one). Every level comes with
`reasons` a person can read.

## Applying

Per device (in `options.parallel` lanes, in target order):

1. Connect; **drift check** (above), of what the device keeps apart as well
   where the change is about it. A guard that an earlier change left armed on
   the device *after* this one was planned is drift too, where the plan has no
   guard of its own: the device will reload whatever this change does, and
   nobody who approved it was told. The target is `failed`, nothing sent, and
   the words say to plan again. (A plan with a guard puts its own in that
   one's place; one that was planned with the earlier guard known and arms
   none says at its end that the earlier one still fires, and when.)
2. Snapshot what verification needs (`collect::run_on` for neighbors /
   interfaces / routes as requested) — best effort: a kind the platform
   cannot collect disables that check with a note, it does not fail the change.
   After these reads the device has to come back to its prompt before
   anything else is typed; where it does not, the target ends `failed` and
   nothing was sent (a line typed at a pager is half taken for keys).
3. Store the pre-change running-config (`before_version_id`), pin it. Then
   write into the change itself that this device is being worked on (target
   `applying`, with the steps so far and the version to get back to): from
   here on the device may be changed, and this is what is left to go by if
   Nocturne does not live to write more. If that cannot be written the device
   is `failed` and nothing is sent.
4. **Guard**: when the profile has a `config.guard`, the device has
   something saved for it to go back to (Planning, step 7), and
   `options.guard_minutes` is set or the risk is high at least, arm it
   (default 10 minutes) — e.g. `reload in 10` on IOS: if the change cuts the
   session, the device reloads into its saved configuration by itself. Never
   save while a guard is armed. A guard whose device type gives no command to
   arm it, or none to cancel it (it would fire after every change, and be
   saved over), fails the device before anything is sent. If no guard will be
   armed and the plan has a management-path hit, say so as a warning at
   planning time. When it was armed, by Nocturne's clock, and what the device
   answered (on IOS `Reload scheduled for …`, by its own clock; its questions
   and the answers typed to them left out) are kept for step 8, and the
   answer is quoted in the step's detail. That it is armed is also kept apart
   from the change (store collection `changes.guards`, one per device, removed
   when Nocturne cancels it): the change itself is written down only when a
   device is done with, and starts over when it is planned again, and the
   switch fires all the same. It is kept *before* the command that arms it is
   sent, and taken back (or the earlier one put back) when the device refuses
   it: a crash in between must not leave a timer running that is written down
   nowhere.
   Where somebody asked for one (`options.guard_minutes` > 0) and the
   platform has none, the change is not planned (`unsupported`): whoever asks
   for a dead-man switch counts on it.

   Where a guard could not be armed nothing is sent, but the device may have
   taken the command all the same: the session died before its answer was
   heard, or it refused a later command of the guard. It would then reload
   over nothing. So the guard is cancelled there, reaching the device again
   first when the session is gone, and the target is `failed`, saying so. If
   that fails too it is `guard_fired`: `error` says that it may fire, when,
   and to cancel it by hand. A device an earlier change left to its guard
   keeps whichever of the two is running.
5. Send the commands (`CliSession::configure`). A rejected line stops the
   device immediately → rollback.
6. Wait `settle_s`, then verify: re-read the running-config and compare with
   the prediction (ignoring lines the profile ignores) — differences are
   listed. Lines are compared as a set, because a device prints things in an
   order of its own (a class map typed again is printed after the others,
   and is the same configuration); the classes of each policy map are the
   exception and are compared in order, because a packet takes the first
   class that matches it (``missing from the device: `policy-map WAN /
   classes in the order VOICE, VIDEO` ``). On RouterOS items are compared,
   with their order where the router goes by it. The same comparison decides
   whether a rollback put the device back. Then run the neighbour / interface
   / route comparisons and the pings (`cli.ping` of the device type: a
   command that ends by itself).
   Any failed check → rollback. Where the result could not be predicted (a
   grammar the engine cannot apply commands to, Junos `set` for one, or a line
   whose effect it does not know), the
   configuration check depends on what was asked for. An exact intended
   configuration (a restore, an undo) says what the device must be
   afterwards, so the device is compared with that, the order of the lists the
   device type names in `config.ordered` included. Typed lines and additive
   ones say no such thing: the device took them line by line, and nobody
   knows more, so the check is `not_run` with "not checked against a
   prediction" — no pass, and no reason to undo anything — and `difference`
   shows what the configuration was before and is now.
   When the plan attaches, takes off or changes a QoS policy, the `qos`
   check asks the device where its policies sit ([Quality of
   service](#quality-of-service)). A check that cannot be made says
   `not_run: true` (and `ok: true`: it did not stop the change); the verify
   step counts only the checks made as passed and names the others: `3 checks
   passed; not run: qos`.
   An interface that was up and is now **switched off** (admin down) was
   switched off by the change where the change could not be predicted, and the
   check names it instead of failing; where the plan could be predicted, the
   plan says which interfaces that may be. One that is down and still switched
   on fails the check either way. A neighbour that was heard on an interface
   switched off like this is named too, and is not one that was lost.
7. **Rollback**: read the device first. Where it holds what the plan
   predicted, or cannot be read, send the plan's `rollback`; where it holds
   anything else (it refused a line, or keeps one in other words), the plan's
   way back is for a state that never was, and `remediate(now, before)` is
   sent instead. Re-read, and require the running-config to equal the
   pre-change version; if it does not yet, work out what is left from what the
   device holds and send that, once. A line of it that cannot be typed is left
   out and named ([What can be typed](#what-can-be-typed-contract)): the
   session types a whole list or nothing, and one letter must not keep the
   rest from going back. Report `rolled_back` or — if the device
   still differs — `rollback_failed` with the exact remaining diff (in a
   `rollback` step and in `error`).

   <a id="the-way-back"></a>**The way back** never takes away what was there:
   no `default interface X`, `no interface X`, `no vlan N`, `no router …` for a
   section that existed before the change, whatever the device holds now. A
   port that came to have a setting loses that setting. There are two
   exceptions, both removed and typed again at once, and a warning in the plan
   names each: the maps of a QoS policy ([Quality of
   service](#quality-of-service)), because a device takes a value out of every
   statement of a class map that lists it; and an access list in which an
   entry has to go back in front of another, because a device adds entries at
   the end and prints none of their numbers. A dead-man switch that was armed
   for the change is cancelled only when the way back is done and checked, so
   a session that dies between the two leaves it armed.

   If the session is lost — during apply or verify, while the change is being
   undone, or before the guard of a verified change is cancelled (until then
   the change has not proved that it leaves the way in open) — reconnect (3
   attempts over ~60 s). If reachable, roll back; what a rollback already
   under way left to do is worked out from what the device holds, the plan's
   own is not sent twice. Lost a second time, that is where it ends. Without
   a guard nothing proves the way in open after the checks, and a check that
   only reads says `not_run` when the session has died under it: so where a
   check was not run and no guard is armed, the prompt is asked for once more,
   and no answer is a session lost during verify. If not
   reachable, the result is `guard_fired` when a guard was armed (with when it
   fires and what it does; and, where the session died over the command that
   cancels it, that the device keeps the change unsaved if it did take that)
   or `failed` with "the device is unreachable and no dead-man switch was
   armed"; that one may hold the change, and can be undone on demand (below)
   once it answers.
8. Disarm the guard — after a verified change, or a rollback that put the
   device back; save if `options.save` (a verified change only; a device type
   with `config.saves_itself` has nothing to save, and the step says that the
   device keeps what it accepted by itself); store the post-change version
   (`after_version_id`); done. A verified change that could not be saved is
   `applied`, and `error` says that the device loses it when it restarts, why
   it was not saved, and how to save it by hand (or that the session was lost
   over the save, and whether it is saved is not known).

   **A rollback that leaves the device different keeps the guard armed.**
   The guard exists for the device the pipeline cannot put back, and its
   reload into the saved configuration is then the one way back that is
   left: it is not cancelled, and nothing is saved over it. This holds after
   a rejected line, a failed check, and a session lost and then reached
   again. The target is `rollback_failed`, as without a guard; no new field
   records it — a step `guard` (`ok: true`) does, and `error` says, in words
   a person can act on: why the change was rolled back; that the rollback
   failed and what is left (the remaining difference, or why it is not
   known); when the guard fires — by Nocturne's clock, in UTC, the time it
   was armed plus its minutes, and the device's own answer when it was armed,
   by the device's clock (Nocturne cannot tell whether the two clocks agree,
   so it gives both whenever the device said anything); what it does
   (`config.guard.effect`); that nothing has been saved; and that it is to
   be cancelled (`config.guard.disarm`, `reload cancel` on IOS) only once the
   configuration has been put right by hand. A guard that fires later is
   recorded as it is today, when the pipeline learns of it. Without a guard,
   `error` says the rollback failed, what is left, and that nothing will put
   the device back by itself.

   **A guard that cannot be cancelled is said the same way**, because the
   device is going to reload whatever became of the change. After a rollback
   that put it back, the target is `rolled_back` and `error` adds that the
   guard is still armed, why, when it fires, and to cancel it by hand before
   then (a session lost at that point is first reached again). After a
   verified change that the device will not let go of, the reload takes the
   change away, so the target is not `applied` but `guard_fired`; nothing is
   saved, and `error` says how to keep the change: cancel the guard by hand,
   then save.

   **A guard whose time has come** while Nocturne was still at work (the
   device out of reach for longer than its minutes, a rollback that took long)
   is not said to be about to fire, but to have been due. On a device that
   answers more than a minute after that there is none any more, whatever it
   says to the command that cancels it: a rollback that put the device back is
   then plainly `rolled_back`, and one that did not says that the reload has
   been and that nothing will put the device back by itself. The minutes are
   counted by a clock nobody can set; if the PC's own clock was put to another
   time while the change ran, the time given, and the one kept in
   `changes.guards`, are by the clock as it is now.

   **A guard this change took over from an earlier one** (Planning, step 7)
   stays armed when this change is rolled back: "as it was" is then as the
   earlier one left the device, whose way back the reload still is. `error`
   says so, and names that change.

   **An apply that Nocturne did not live to finish** (below) says it too: the
   guard of the device it was working on is still armed, so the target is
   `guard_fired`, and its `error` gives the time it fires, or fired.

   The `error` of a lab router left like that, copied from a test run (a
   change that creates vty lines 5 to 15, which the engine never takes away,
   and fails its ping):

   ```text
   configuration: the running configuration is not what the plan predicted — on the device but not predicted: `line vty 5 15 / login` | ping 192.0.2.250: 0% of the packets came back. The rollback failed: `R1` is not what it was before the change and no command could be worked out to put it back — on the device but not predicted: `line vty 5 15`, `line vty 5 15 / exec-timeout 30 0`, `line vty 5 15 / login`. Its reload timer is left armed and fires at about 2026-12-04 03:58:04 UTC by Nocturne's clock, 5 minutes after it was armed (by its own clock, `R1` answered: `Reload scheduled for 00:05:12 UTC Mon Mar 1 1993 (in 5 minutes) by console`, `Reload reason: Reload Command`): the device reloads and comes back with its saved (startup) configuration, undoing every change that was not saved. Nothing has been saved. Cancel it (`reload cancel`) only once the configuration has been put right by hand: until then it is the way back.
   ```

   Its `guard` step says the same from "it fires at about …", after `left
   armed:`.

Change state afterwards: all applied → `applied`; all rolled back →
`rolled_back`; a mix, or any device `left_as_is` → `partially_applied`;
nothing changed and something failed → `failed`. `stop_on_failure` marks the
remaining targets `skipped`.
`failed` alone does not say that nothing was left on a device: one that is
`rollback_failed` or `guard_fired`, or `failed` with a step `apply`, may hold
the change. The screen says "nothing was left changed" only where there is none
of these, and "what was sent" only over lines the device answered.

### Device types nothing is worked out for

Commands worked out from two configurations are only as good as the engine's
grasp of the platform's grammar. Where that was never proven, a wrong one does
more harm than none, so the **device type** says whether any are sent
(`config.computed` and `config.computed_why`, [profiles](../../profiles.md)).
No built-in type says no today: RouterOS did until its configurations were
read as items ([RouterOS](#routeros-a-configuration-is-items)).
`ConfigSpec::remediate` is the one place that decides, and there is no other
way to have commands worked out. What follows from a no:

* **Refused, with the device type's own sentence** and nothing left behind:
  planning an `Intended` change (and with it a template, a compliance fix or
  an assistant's draft that carries one), `changes.preview`,
  `changes.rollback` (`invalid`; an undo over several makes leaves these
  devices out and its description names them), and in `nocturne-config`
  `config.restore` and `config.drift.fix` (`unsupported`), the fix of a finding
  (`insights.fix`, `unsupported`), and the export of a computed change as an
  Ansible playbook (`invalid`). `config.drift` still shows the difference, with
  no commands and the sentence as a warning.
  A plan worked out before the device type said no is refused when it is
  applied, before anything is sent. One of typed lines from that time goes
  through like any other, without the name being asked for again; the way back
  it had worked out is not sent. Refused too is, on RouterOS, a plan whose
  commands are not the ones that are worked out for it now: an approval from
  the time when its configurations were compared as lines of text is for
  commands that find other entries than they show.
* **Typed lines go through.** The plan carries `no_way_back`, no `rollback`,
  the warning about the missing dead-man switch and the typed confirmation.
* **No way back is sent**, after no failure: not after a refused line, a
  failed check or a lost session. The step `way back` (`ok: false`) says why.
  The target ends `left_as_is` and its `error` says which lines the device
  accepted, which one it refused and which were not sent; `difference` shows
  what is different, read from the device; `after_version_id` is the
  configuration it was left with. On a type with a `commit`, lines that were
  never committed are said to have had no effect, and not to be on the
  device. Only when no line was accepted and the configuration reads the same
  as before does the target end `failed`. After a
  lost session the device is reached again and only read; one that is not
  reached again is `left_as_is` too, with "may be half-changed" and no
  `difference`: what it holds is not known.
* A `left_as_is` device counts as changed: it is not planned again over the
  lines that are in, and it is offered for an undo like an `applied` one (and
  refused, while the device type says no).
* A dead-man switch such a device type has all the same stays armed when the
  target is `left_as_is`, as it does after a rollback that failed: it is then
  the one way back there is, and `error` says when it fires.
* An apply that Nocturne did not live to finish is `left_as_is` there, not
  `failed`, and its `error` names the backup to compare with instead of
  offering to work out the way back.

Nothing is ever applied "blind": no bulk paste, no partial plan, no retry
that re-sends lines without re-reading the device.

Cancelling an apply: finish or roll back the device in flight, skip the
rest. An app shutdown mid-apply cancels the job the same way, but the process
does not wait for the device in flight to be finished.

**An apply nobody finished.** On the next start, every change found in
`applying` is closed, each by itself (a record that cannot be read does not
keep the others from it):

* a device nothing had been sent to is `skipped`, and `error` says that this
  change did not touch it: nobody has to go and look;
* a device that was being worked on is `failed`, or `guard_fired` when this
  apply had armed its guard (with when it fires, and how to cancel it; or, when
  its time has passed, that the device has probably been through it). `error`
  says to check it, that it may be half-changed, and which version it had
  before; a step `apply` (`ok: false`) says that nothing was written down after
  the change began. It can be undone on demand;
* a device that was done with keeps its result.

The change's state follows from its devices as after any apply, except that one
in which no device was touched is `failed` and not `cancelled`: nobody
cancelled it, and it can be planned again. The audit entry
`changes.interrupted` names the devices to check.

Two faults inside Nocturne end the same way without a restart. An internal
error while it works on one device closes that device like this, and the others
are finished as usual. A store that refuses a write (a full disk, a file held
by another program) never ends an apply: a result is written with the next one,
and the outcome is tried for some seconds; a change whose outcome could not be
written at all is closed like an interrupted one as soon as the store takes it.

## On-demand undo

The rollback inside an apply (step 7) is part of the plan that was approved
and is unchanged. Undoing an applied change *later*, on demand, is a change
like any other: weeks after it the device has moved on (other changes,
somebody at the console), and the way back is new configuration in everything
but name. So `changes.rollback` sends nothing. It creates a change that:

* has, for each chosen device, the intent `Intended { config: <the version
  backed up before the original change>, exact: true }` (and `apart`, what the
  device kept apart from it then): the planner works the commands out from
  what the device holds *now*, so a line somebody added after the original
  change is taken out as well;
* is titled `Undo: <title>`, `origin: restore`, `created_by: user`, with the
  original's options (so it has to pass the same checks) and ticket (a
  back-out runs under the change request it backs out), `undoes:` the
  original's id; its description names each device and the version it goes
  back to;
* is planned at once by the normal planner (`job_id` in the answer), and then
  read, approved — bound to its hash, with the typed confirmation when it
  touches a protected resource — and applied through `changes.apply` like any
  change: drift check, backup, dead-man switch, send, verify, and a rollback
  of the undo itself if it does not verify.

Its plan says two things no other plan does, as warnings: that the device has
changed since the original change left it (first of all warnings, because it
is somebody else's work that goes: the lines added and removed since, named
without their values, and where they are more than four only the sections, so
that six new VLANs are all named), or that Nocturne kept no copy of the device as
the change left it and cannot tell; and, where the result can be predicted,
that the commands do not put the device back exactly as it was. What it puts
on a device is the engine's: `changes.update` refuses new `targets` for an
undo (`invalid`); its title, description, ticket and options can be edited
like any change's.

Decisions:

* **Which devices.** A device the original change left changed or may have —
  `applied`, `rollback_failed`, `left_as_is`, `guard_fired`, or `failed` once
  sending had begun (its steps have `apply`: the session was lost for good with
  no guard armed, or Nocturne was closed) — and whose configuration from before
  was backed up. `device_ids` narrows it to those named (by id, name or
  address). A device named that cannot be undone is refused with the reason
  (`invalid`): not one of the change's devices; not left changed (it was
  skipped, rolled back, failed before anything was sent, or never reached); no
  backup of what it had before was kept; that backup can no longer be read; its
  device type refuses computed commands. When nobody named it, a device of the
  last three kinds is left out and the undo's description says why; one never
  changed is simply not offered. Nothing to undo at all is `invalid`. A change
  applied to some devices and not others (`partially_applied`, or rolled
  back on some) is undone on the devices it left changed only.
* **A backup that is gone.** The apply pins its backup (`config.pin`, when the
  build has it, "needed to roll back change …"), so retention keeps it. One
  that is gone all the same — unpinned and then pruned by retention, deleted
  by hand, or deleted with the device's history — is the "can no longer be
  read" case above, and nothing is guessed in its place.
* **A device whose configuration moved on** since the original change is the
  reason an undo is a change at all: its commands are worked out from what the
  device holds when the undo is planned, and its plan names what moved. If the
  device moves on again between the undo's planning and its apply, the apply's
  drift check refuses it like any change's; plan the undo again.
* **A device that cannot be reached** when the undo is planned leaves the undo
  in `draft` with the planning error, like any change; plan it again when the
  device answers.
* **What it put back.** Once the undo is applied, each device it put back reads
  `rolled_back` in the original, with a step `undone`. What the original's
  `error` told a person to do about that device (save it by hand, wait for its
  guard, go and look) is over and goes; the steps still say what happened. An
  undo that Nocturne did not live to finish counts for the devices it had done.
* **One at a time.** While an undo of a change is not finished (`draft`,
  `planned`, `approved`, `applying`), asking for another is refused
  (`conflict`, naming it, `details.change_id`). Once it is cancelled, rolled
  back, failed or applied, another may be asked for. The same holds for
  planning again: an undo that failed or was rolled back may be planned again
  (it then becomes its original's `undone_by`), but not while another undo of
  the same change waits; and the original is not planned again while an undo
  of it waits, because its results are what that undo goes back from. Both
  are `conflict` with `details.change_id` naming the undo that waits. An undo
  planned again is a `draft` from that moment, so it waits from then on.
* **An undo of an undo** is refused (`invalid`): an undo is not undone in turn.
  It would make the original change again under an undo's exemption from
  `allow_unverified_writes` (below), and leave the original's record reading
  rolled back while its lines are back on the device. To have the original
  back, plan it again — a rolled-back change may be, and planned again it
  starts over, its `undone_by` cleared with its results — or create a change
  for what the devices should hold. Either is planned from what the devices
  hold now and approved like any change. The screen offers no "Roll back…" on
  an undo.
* **The original's state.** It stays as it is until its undo is applied. Then
  each device the undo applied reads, in the original, `rolled_back`, with a
  step `undone` naming the undo; the original's state becomes `rolled_back`
  when nothing of it is left on any device, `partially_applied` while a device
  still has it, `failed` otherwise (the rule an apply uses). A device the undo
  did not put back (its own rollback, a failure) stays as the original
  recorded it; the undo's record says what happened there.
* **The links.** The undo's `undoes` names the original; the original's
  `undone_by` names its latest undo (set when the undo is created or planned
  again, cleared when the original is planned again). Deleting an undo removes
  it from the original's `undone_by`. Deleting the original leaves the undo
  standing: it still takes the devices back.
* **The device type.** An undo is not held to `allow_unverified_writes`: a
  gate that can stop a person putting a device back as it was is worse than
  the risk it guards, and the undo's lines cannot be edited, so the exemption
  covers nothing else. The assistant is held to the device type all the same
  (Autonomy below).
* **The assistant** cannot call `changes.rollback` (it is on the never list of
  `nocturne-assistant/src/tools/boundary.rs`), and can start an undo only as
  it can any change: through `changes.assistant_apply`, past the autonomy
  gate.

The answer of `changes.rollback {"id":"6h5vpkt5gfgzwgpd"}`, copied from a
test run (one fake switch, SW1, whose desk port the original change had
renamed; no secrets in it, so `hidden` is 0):

```json
{"change":{"id":"43hw5s4mbp4w2h7o","title":"Undo: test change","description":"Takes `SW1` (version 1) back to the configuration each had before `test change`, by commands worked out from what it holds now. Nothing has been sent: read the plan, then approve and apply it like any other change.","origin":"restore","state":"draft","targets":[{"device_id":"gozte5oil4ehawr2","intent":{"type":"intended","config":"!\nhostname SW1\nip domain-name lab.example\nvlan 10\n name users\n!\nvlan 20\n name voice\n!\ninterface GigabitEthernet0/1\n description uplink\n switchport mode trunk\n!\ninterface GigabitEthernet0/2\n description desk 12\n switchport mode access\n switchport access vlan 10\n!\ninterface Vlan1\n ip address 10.0.0.2 255.255.255.0\n!\nip default-gateway 10.0.0.1\nline vty 0 4\n transport input ssh\n!\nend\n","exact":true},"plan":null,"result":null}],"options":{"save":true,"guard_minutes":null,"parallel":1,"stop_on_failure":true,"verify":{"config":true,"neighbors":true,"interfaces":true,"routes":false,"pings":[],"settle_s":5},"rehearse":false},"approval":null,"created_at":1795424396136,"updated_at":1795424396136,"created_by":"user","ticket":null,"job_id":"png3mlrvmoq4dhnb","undoes":"6h5vpkt5gfgzwgpd","undone_by":null,"redacted":true,"hidden":0},"job_id":"png3mlrvmoq4dhnb"}
```

Once planned (somebody had added `ntp server 192.0.2.99` since), its plan's
commands were `["interface GigabitEthernet0/2","description desk 12","exit","no ntp server 192.0.2.99"]`
with, as the first of its warnings, ``"`SW1` has changed since `test change` left it (added since: `ntp server 192.0.2.99`). Undoing the change takes that back as well: what this puts back is the configuration from before that change."``.
The original then read `"undone_by":"43hw5s4mbp4w2h7o"` and stayed
`applied`; after the undo was applied it read `rolled_back`, its device
`rolled_back` with the last step
`{"name":"undone","ok":true,"detail":"undone by change `Undo: test change` (43hw5s4mbp4w2h7o), which put the device back to the configuration it had before this change","at":1795424396564}`.

The refusals, copied from a test run:

```json
{"code":"invalid","message":"`Undo: test change` is itself an undo, and an undo is not undone in turn. To have `test change` back, plan it again (or create a change for what the devices should hold): it is planned from what they hold now and approved like any other change."}
{"code":"conflict","message":"`Undo: test change` is waiting to undo `test change`: apply it, or cancel it, before planning `test change` again","details":{"change_id":"dafb767da2qqw6im"}}
{"code":"conflict","message":"`Undo: test change` already undoes `test change` and is planned: apply it, or cancel it, before planning this undo again","details":{"change_id":"aq7uaqhlejrpqhr3"}}
```

The first is `changes.rollback` of an applied undo; the second `changes.plan` of a
failed change (its own rollback failed) while its undo waits; the third
`changes.plan` of an undo that was rolled back while a later undo of the same
change waits. A rolled-back original planned again read, right after
`changes.plan` answered, `"state":"draft","undone_by":null` and no result,
and `"state":"planned"` once its plan was in.

## Quality of service

There is no QoS write path of its own (`docs/dev/spec-qos.md`, "Changing
QoS"): a QoS change is configuration lines through `changes.create`, planned,
classified, approved, applied, verified and rolled back like any other. What
the engine knows about QoS is in four places, in the order a new kind of
change touches them.

**Plan.** The `Lines` vocabulary (`abbrev.rs`) reads a class or policy name
as a name, in any case and whatever keyword it looks like: the word after
`class`, `class-map`, `policy-map` and `service-policy` is a name, after the
qualifiers `match-any`/`match-all` and `input`/`output` where they stand
(`class-map match-any int`, `service-policy input VOICE`). `cos`, `dscp`,
`police`, `percent`, `remaining`, `average`, `random-detect`, `fair-queue`,
`queue-limit`, `conform-action`, `exceed-action`, `violate-action`,
`precedence`, `class-default`, `mls`, `priority-queue`, `rate-limit` are
keywords, and the rest of a line after `dscp`, `cos` or `precedence` is
markings. None of that lets through what was refused before: `cos` is the
word only where a marking is meant (after `match`, `set`, `trust`, `qos` or
`extend`), and elsewhere still the abbreviation of `cost` it always was (`ip ospf cos
10` is refused); a qualifier cut short in front of the name is an
abbreviation, not the name (`service-policy inp WAN`, `service-policy out
WAN` — the device completes both to `input`/`output` — and `class-map
match-an VOICE` are refused), while a last word is a name (`service-policy
in` applies a child policy called `in`). The word after `extended`,
`standard` and `access-group` (after `name`) is a name too, so an access list
called `DROP` or `POLICE` plans. The prediction (`nocturne_drivers::hier`, where the IOS grammar's
other facts already are) is made the way the device prints the lines back,
so hand-typed lines that differ only in spelling verify:

* a marking is a code point, printed by name where IOS has one (the 21 names
  of RFC 2474, 2597 and 3246), the values of one `match [ip] dscp` statement
  in ascending order (`match dscp ef 44` → `match dscp 44 ef`, `set dscp 46`
  → `set dscp ef`), and two statements that say the same are one;
* `class-map NAME` without a match type is `class-map match-all NAME` when it
  is new, and enters the existing one as it is; typed with the other type, it
  changes the type and keeps its statements;
* `class OTHER` typed inside a class moves to that class (no `exit` needed
  between classes), `no class OTHER` typed there takes it out of the policy,
  and a new class goes in before `class-default`, which stays last;
* a class holds one `priority` (with or without a rate), `bandwidth`,
  `police`, `shape`, `set dscp` and child `service-policy` each: typing
  another replaces it;
* `no match dscp V` takes `V` out of every statement of the same form (`ip`
  or not) that lists it, and a statement left empty goes.

A marking that cannot be predicted that way — neither a number from 0 to 63
nor one of those names (an abbreviation such as `e`, which the device would
complete), or more than eight in one statement — is refused at planning
(`invalid`), as is a line the device would refuse for a QoS reason, followed
through the lines before it: `no policy-map P` while `P` is attached or
applied inside another policy, `no class-map C` while a policy has `class
C`, a `class`, `service-policy` or child policy naming a class map or policy
map that is not defined at that point, a second `service-policy` in one
direction on an interface, a `priority percent N` or `bandwidth percent
N` after which the classes of its policy reserve more than 99 percent
together (each class counts its priority rate, else its bandwidth
guarantee; they "cannot exceed 99 percent of the total bandwidth available
on the interface", Cisco, [Low Latency Queueing with Priority Percentage
Support](https://www.cisco.com/c/en/us/td/docs/ios-xml/ios/qos_conmgt/configuration/xe-16/qos-conmgt-xe-16-book/qos-conmgt-llq-pps.html)),
and a `bandwidth` in another unit, percent or kbit/s, than the other classes
of the policy give theirs in ("The bandwidth units within the same policy map
must be identical", the same page; the rate of a priority class may be in
either). The simulator refuses the same lines. The refusal names the line
(`details: {index, line}`) and what gets past it (`take it off there first
(`no service-policy output SHAPE`)`).

Not all of those refusals are worded so that the driver's error patterns see
them (they have no `%`, which a refusal is known by; the one for more than 99
percent is known only from Cisco's community forum), so sent, such a change
could be half taken and caught only by its verification; one that is seen still leaves the lines before it on the
device, for the rollback to take away. A plan's own `rollback` is held to the
same refusals (Planning, step 4). None of this applies to a device type whose
lines are only a candidate until a `commit` takes them together: nothing on
the way is in force there, and the device judges the whole.

A share is refused at planning only when no order of the lines helps:

* the change *ends* over 99 percent. The refusal gives the shares at that
  line and where the change ends, and asks for shares that add up to 99 at
  most, naming those the change leaves as they are (``OTHER keeps 20``);
* it gives a policy's classes bandwidth in the other unit: whichever goes
  first is refused beside those that still have the old one. The refusal
  names the change to make first (``first `policy-map P / class B / no
  bandwidth`, then this one``), or, when it leaves a class in the old unit,
  that class.

The limit is what the device shows it takes: where a policy of the running
configuration already reserves more than 99 percent (some releases take 100),
or gives bandwidth in both units, that is not refused there.

Where the order is all that is wrong, the plan changes it. Somebody who types
the shares of a policy class by class, or runs a template again, does not know
what the device has; a share that goes up then comes before the one that makes
room for it. The lines that make room are sent first — a share that comes down
or is taken off, a class that goes, a port's or a shaper's rate that has to be
the larger one — and the others follow as they were given: the same lines,
leading to the same configuration (`hier::qos_room_first`). None is added, and
none is missing but what was typed in a class that a later line takes out: it
comes to nothing, and sent after the class is gone it would make it again. A
warning says that the order is not the one given, what that one would have come
to, which lines went first and which are left out. When no such order is found
(a class is set twice, up and then down), the refusal says to run the change as
two, and which lines to run first.

*Shares in kbit/s* are put in order the same way, but one that does not fit at
the end is not refused. What it has to fit in is the rate of the place it
applies in. The configuration does not always give it (a port's own rate is
nowhere in it), and what counts where it does is the device's own: how much of
a rate may be reserved, and whether a port's `bandwidth` is what it shares
out, differ between releases and platforms. A refusal at planning cannot be
got past, so one that is wrong would close the only way in; and the device's
own (`I/f … requested bandwidth … Available only …`) is worded as Cisco's
documentation quotes it, so the driver knows it, stops at that line, and the
change is undone. So the plan *says* it: where the rates the configuration
gives (a port's `bandwidth` or `speed`, a shaper) have no room for a share, a
warning names the share, what it needs, what is left and of what — unless the
running configuration does not fit by those figures either, which means that
the device goes by others. A share that fits at the end but not on the way,
where no order was found that avoids it (a class given one twice, up and then
down), is a warning too, with the line.

**Order.** IOS refuses to remove a class map or policy map in use, to name
one it has not seen yet, and to attach a second policy in one direction, so
`hier::remediate` — the commands of an `Intended` change, every plan's
`rollback`, the second pass of an automatic rollback and an undo — puts the
QoS lines in an order the device takes:

1. An attachment (`service-policy input|output P` on an interface or the
   control plane) whose policy goes, or that the intended configuration does
   not have, is taken off first. When another policy replaces it in that
   direction, a warning says that for a moment none applies there.
2. A policy that goes is taken out of the classes of a parent that stays
   (`no service-policy CHILD`), and the class of a class map that goes out of
   a policy that stays (`no class C`). So is a policy that stays, is edited,
   and leaves the class it is in for another: edited where it was, it would
   have to fit in both places.
3. Policy maps that go are removed, a parent before the policies inside it.
4. Class maps that go are removed.
5. Then the additions, top level first: class maps, then policy maps (a
   policy applied inside another before it), then everything else — which
   puts attachments back after what they name exists.

Between the teardown and the additions, what the policies that are edited where
they are share out is moved, so that no line leaves more reserved than there
is. Every line on the way has to be one the device takes, not only the two
ends: a way back refused half way is how a rollback failed.

* **Shares that change unit** come off first, and are given back with the ones
  that go up. When a policy's bandwidth changes unit, that is every class that
  has one, because the device takes one unit for all of them. Of shares that
  cross between percent and kbit/s, one may change where it is, once the
  others hold the least they will: a priority class if there is one, so that
  voice does not wait with the rest. (Which of two goes first cannot be told:
  it depends on the rate they are carved from.) A warning says which classes
  are without their share for a moment.
* **Rates that have to be the larger one** go next, from the outside in: a
  port's `bandwidth` (or its `speed`, which is what it shares out without
  one), then a class's `shape average`. One that goes up is moved. One that is
  taken away leaves a rate the configuration may not give (a serial port's
  own is 1544 kbit/s; a class's policy gets the rate above it): it goes first
  when what will be carved from it does not fit in the figure taken away —
  what it leaves is then the larger. One that comes in goes first when what is
  carved from it now has room in it; a class that is given a shaper in place of
  its priority gives that up just before, because it takes no shaper beside it.
  Every other change of a rate stays where it falls, after the shares, which is
  safe whichever is the larger. A port that loses both has its `speed` changed
  before its `bandwidth` goes, or the old `speed` would show through.
* **The classes of a policy** then: those that go (`no class C`), those whose
  share comes down, those whose share stays, the one that changes unit where
  it is, those whose share goes up, and the new ones last, in their order. In
  class order, a way back that returned share from video to voice raised voice
  while video still held its share — 110 percent with a class somebody had
  added by hand — and the device refused the rollback and its second pass
  alike.

A share is a class's priority rate, else its bandwidth guarantee. In that order
each class holds, after any line, no more than at the start, until all of them
hold no more than at the end; so what is reserved fits wherever both ends do,
and the rate need not be known. That is tested as a property
(`tests/qos_order.rs`).

Inside a class what goes is taken away before what comes is added, because the
actions exclude each other (a priority class takes no bandwidth or shaper); a
policy applied inside it that goes, or is swapped for another, does so before
the class's own lines, while the rate is still the larger one, and one that
comes in, after them. On a port, `bandwidth` is typed before anything else and
the policy last, after what the port loses. A shaper is taken away by its
whole line (`no shape average 10000000`): the command reference gives that form
beside `no shape average`, and the simulator takes only the whole line.

A policy map *goes* when it is removed, when its classes change order (it is
then removed and typed again in full, with a warning that for a moment it
applies nowhere), or when a class map it uses is rebuilt. A class map goes
when it is removed, typed with another match type, or changed other than by
statements added at the end (taking one value out takes it out of every
statement that lists it, so statements are not edited one by one; a warning
says the policies that use it are rebuilt with it). A policy whose classes
keep their order is edited where it is, new classes at the end. An additive
intended configuration (`exact: false`) drops every `no` line, so it can
neither rebuild a policy nor take old shares off; where what is left would be
refused (a second policy in one direction, bandwidth in two units), the plan
is refused.

**Risk and protection.** Two protected kinds, each a typed confirmation:

* `qos_on_management` (a management-path kind: critical) — a line that holds
  traffic back (`service-policy`, `police`, `shape`, `rate-limit`,
  `traffic-shape`, `srr-queue bandwidth limit|shape`, `auto qos`) landing on
  the interface Nocturne reaches the device through, and also on the port
  under that sub-interface, a sub-interface of that port, a member of that
  port-channel, a switch port that carries the management VLAN (a trunk that
  allows it, an access or voice port in it); control-plane policing; `mls
  qos` and `auto qos` at the top level (they change every port); a RouterOS
  `/queue simple` whose `target` covers the management address or names that
  interface, a `/queue tree` whose root (followed through its `parent=`
  queues, those of the change included) is that interface or `global`;
* `qos_on_uplink` (high) — the same landing on an uplink: a port with an
  LLDP/CDP neighbour, a trunk, a port-channel or a member of one, a routed
  interface; every interface for the whole-switch lines.

A line lands where its traffic is: on the interface (or every port of an
`interface range`); through an interface template or port profile on every
port that takes it (`source template`, `inherit port-profile`, a template
this change gives a policy included); and a line inside a policy map —
a class added or taken out, an action, a child policy — wherever that policy
applies in the running configuration, directly or inside another policy; a
line inside a class map wherever a policy that uses it applies. A policy,
class map or template used nowhere lands nowhere: attaching it is the line
that lands. The facts are those the other management-path kinds use (the
device's address on an interface in the configuration, else in the collected
interface data; the collected neighbours; trunks, channels, routed
interfaces — an interface with an address of any kind: written, from DHCP or
PPP, borrowed with `ip unnumbered`, or IPv6). A fact Nocturne does not have
is taken the cautious way and the hit says so: an address on no interface
makes any landing interface a possible way in, and so does an address on a
loopback or a tunnel, which is on no port of its own (the session comes in
through whichever port routing sends it to); neighbours never collected make
any port a possible uplink, a queue line that names no target or parent lands
on the way in. A lab device
is reached over the simulator's console, which nothing configured on the
device carries: no QoS line is `qos_on_management` there (`qos_on_uplink`
still applies). Both kinds always need a person (Autonomy below): neither is
ever something the assistant applies by itself.

**Verify.** When the plan attaches a policy, takes one off, or changes one
that applies somewhere (a class map it uses counts), on IOS syntax with a
prediction, the check `qos` reads the `qos` kind after the apply over the
same session (`collect::run_on`, as monitoring reads it) and requires, for
every interface and direction the plan decides, the policy the prediction
attaches there as the only top-level policy the device reports, with every
class of it and of the policies inside it counted — or nothing, where the
plan takes the policy off. A difference fails the check and the change is
rolled back. A policy on the control plane is not read back (the `qos` kind
lists interfaces); a plan that touches nothing else has no `qos` check. Where the device type does not read `qos`, or the read fails, or
leaves out the interfaces in question, the check is `not_run: true` with the
reason: never passed. A read made with a parser that has not met output
recorded from a real device says so in the detail (`unverified: [qos]`).

**Rollback.** The order above is that of the plan's own `rollback`, of the
second pass of an automatic rollback and of an undo. A change stopped half way
— a line refused, a session lost — leaves the device between two
configurations; the plan's rollback was worked out for the whole change and
may be refused there, and the second pass, worked out from what the device
holds, is not (the property test stops changes anywhere and requires it). A
rollback that still cannot put the device back leaves the dead-man switch
armed (Applying, step 8). The fake device of `nocturne_app::testing` holds
one level of configuration, so it cannot hold a policy map's classes: QoS
changes are tested against the lab simulator (`nocturne-netsim`, a
dev-dependency of this crate), driven with the real `cisco_ios` device type,
which refuses what IOS refuses and shapes traffic for real — a rehearsal on
a lab device is the intended use.

**What is not known.** The prediction follows the simulator, which prints a
policer, a shaper and a share as they were typed. Real IOS may add a
policer's default burst and actions, or turn `set ip dscp` into `set dscp`,
and the engine has no recording of a real device to model that on: such a
change would fail its configuration check and be rolled back, never pass
wrongly. The simulator's wording of three refusals (`%Policy map NAME is
being used`, `%Class-map NAME is being used`, `Policy map NAME is already
attached`) was written from memory, and the `cisco_ios` profile's error
patterns match none of them, which is why planning refuses those lines
itself. Of the three, only the class map's is printed in Cisco's
documentation, and without the `%`: `Class-map hipri-conform is being used`
after `no class-map hipri-conform` ("QoS: Policing and Shaping Configuration
Guide, Cisco IOS XE Release 3S", Hierarchical Color-Aware Policing,
<https://www.cisco.com/c/en/us/td/docs/ios-xml/ios/qos_plcshp/configuration/xe-3s/qos-plcshp-xe-3s-book/qos-plcshp-hier-clr-plc.html>).
The others were not found; and the Metro Ethernet 3600X/3800X guide says
that `no policy-map` of an attached policy there detaches and deletes it with
a warning instead of refusing — refusing it at planning is the cautious
reading.

## Approval and autonomy

`changes.approve` is the human's signature on specific plans: it must name
the `plan_hash` of every target (so the UI cannot approve something the user
did not see), and for each target with protected hits `confirm` must contain
the device's name typed out. A re-plan invalidates the approval.

`changes.assistant_apply` is the only apply the AI assistant's tool set can
call. It applies without human approval **only** when the `assistant`
settings section (declared by this crate if absent:
`{autonomy: "draft"|"lab"|"low_risk"}`, default `draft`) allows it:

* `draft`: never — returns `forbidden` telling the model to ask the user to
  review the change in the Changes screen;
* `lab`: only when every target is a lab device;
* `low_risk`: lab devices, or real devices when every plan is `low` risk with
  no protected hits and the device is not `protected`. A typed change on a
  device type without a dead-man switch is refused to it by the same hit.

Whatever the mode, protected hits, protected devices, high/critical risk and
profiles that are not `verified` always need the human. An auto-applied
change records `approval.by = "policy:<mode>"`.

The decision is the same for a change a person has already **approved**: an
approval is consent to that plan, not leave for the assistant to start it,
and grants no more than the setting does (approving and applying are two acts
in the Changes screen; a person approves in the afternoon what they mean to
apply in the evening's window, and the assistant's context holds text
strangers wrote). Refused, the assistant gets the same `forbidden` with
`needs: "human_approval"`, saying that a person has approved it and must
press Apply themselves. Allowed (say `lab` mode and a lab-only, low-risk
change), the approval stays as the person gave it — `approval.by` is not
overwritten — and the audit entry of the start says the assistant started it
and who approved it (`The assistant started applying change `…` (approved by
user)`, detail `{change_id, job_id, origin: "assistant", approved_by}`).

## Audit

Create, plan, approve (with the hashes), apply start (who started it and who
approved it) and finish per device, cancel, delete, and a read that asked for
the lines whole (`changes.view_unredacted`) — each an `app.audit` entry
carrying the change id; the applied commands are part of the change record
itself and are never deleted while the change exists. An on-demand undo
writes `changes.create` for the undo (`{change_id, origin, ticket,
undoes}`), `changes.rollback` for the original when it is asked for
(`{change_id, undo_id, devices: [{device_id, before_version_id}]}`, "…from
which nothing has been sent") and again when the undo's apply has put devices
back (`{change_id, undo_id, devices: [{device_id, state}]}`); a delete names
`undoes`. What an entry's detail may hold is under
[Secrets](#secrets-contract): no secret value and nothing a device said.

## Tests (against `nocturne_app::testing` fake devices unless noted)

Planning: `Lines` and `Intended` (exact and additive) produce the expected
commands, rollback and predicted diff; trunk allowed-VLAN delta uses
`add`/`remove`; a user-typed replacing list is a protected hit; management
SVI / default gateway / VTY hits; `Dangerous` refused; orphan sub-command
refused; unsupported syntax refused for `Intended`. Names
(`tests/names.rs`): every spelling of a port and of a section's header is the
one the device has, with its protected hits and dead-man switch; a range is a
section per port, applied and undone on the lab switch; all short words in one
refusal, and the lines planned once the words are put in; a port that is not
there is never low, nor one whose sub-interface is made; what belongs to the
session is named, a `commit` in the middle too; a switch that prints a blank in
its names keeps it; no secret is told from behind a keyword cut short; a way back
takes no section away, for every kind of section, and starts from what the
device holds where that is not what was predicted. `tests/qos.rs`: a session
that dies between a class map removed and typed again leaves the dead-man
switch armed. `tests/property.rs`: generated configurations of three makers'
spelling, and the same change in other words is the same plan. Apply: happy path
(backup before and after, saved, transcript redacted, audit); drift between
plan and apply → `conflict`; a rejected line (`reject`) → rolled back and
the device's running-config equals the before version byte for byte;
verification failure (make the fake lose a neighbour via canned outputs, or a
ping fail via `unreachable`) → rolled back; session cut mid-apply
(`drop_on`) with a guard armed → `guard_fired`, guard not disarmed, not
saved; without a guard → `failed` + reconnect + rollback when the device is
reachable again; guard armed and disarmed around a clean apply and never
saved while armed; a guard with no command to cancel it never armed and
nothing sent; `stop_on_failure` over three devices; parallel lanes;
cancel mid-apply; restart recovery of `applying`; an exact intended
configuration on a grammar nothing predicts (a Junos-styled fake) checked
against itself, reached and not reached. RouterOS (`tests/routeros.rs`, on a
router that plays commands on items): present and exact, one rule among those
that share its properties, order, a changed property, a password nobody knows,
a line the router refuses. `tests/real_router.rs` takes the same road on real
routers over SSH when `NOCTURNE_ROUTEROS` names some; so does
`nocturne-drivers/tests/routeros_real.rs`, with configurations made up by the
hundred, from one to the other and back, compared with what the router exports
afterwards. What its generator does not cover stands at its head.
Device types nothing is worked out
for (`tests/by_hand.rs`, a fake in the RouterOS grammar whose type
says so): `Intended` refused by plan and preview; the warning, the hit and
the typed name for any line; accepted lines kept, the configuration check not
run, the difference shown, nothing to save; a line refused first, in the
middle, and a first one on a device that is different all the same; a failed
ping, a port switched off by a line and one that lost its link; a session
lost for a moment and for good — each time exactly the typed lines sent and
no other; the undo refused, and over two makes made for the one it can be; a
computed plan approved earlier not sent; the assistant refused. Approval: wrong or missing hash,
missing typed confirmation, re-plan invalidation. Autonomy: each mode ×
lab/real × risk/protected matrix; an approved change refused to the
assistant under `draft` and still applied by the person; under the most
permissive mode an approved change on a protected device, with protected
hits, of high risk and on an unverified device type each refused; an
approved lab-only low-risk change started in `lab` mode with the person's
approval kept and the start audited as the assistant's; an approved change
whose approval does not name the stored plan (taken away while it is planned
again, or a stale hash) is started by neither. On-demand undo
(`tests/undo.rs`): asking sends nothing (no configuration session on the
device) and answers a planned change; its plan is the way from now back,
including a line added after the change, and says so; approving and applying
it restores the device byte for byte and makes the original read rolled back
with the links both ways; an undo that fails its checks is itself rolled back
and the original stays applied; an undo that touches a protected resource
needs the device named; the assistant cannot start it past the gate, planned
or approved; one open undo at a time, `device_ids` narrowing, and an undo's
lines not editable; a device the change did not leave changed (a change
applied to some devices and not others), or whose backup retention removed
(the version row deleted), refused by name and otherwise left out with the
reason; from the request until a person applies the undo the device is sent
nothing its device type does not class as a read (every command captured),
and then exactly the approved plan, byte for byte (the session's bytes
captured); an undo is not undone in turn, and the change it undid is made
again by planning it, which clears its `undone_by`; while an undo waits
neither the change nor another undo of it is planned again, and an undo
planned again is the change's undo and waits from that moment; a person
undoes a change on an unverified device type with `allow_unverified_writes`
off, and the assistant may not. Property
test: for random pairs of small IOS configs A and B, planning
`Intended{B, exact}` on a device with A and applying it yields B, and undoing
it on demand (planned, approved and applied) yields A.

What can be typed (`tests/typed.rs`): a key press, a letter the switch would
take for a key and one in a secret are refused at `changes.create`,
`changes.update` and `changes.preview` with nothing stored and nothing sent,
the secret not told; a stored change that holds one is not planned, and a
stored plan that holds one (its rollback included) neither approved nor
applied; a tab is a blank in the change, the plan and on the device; a `?` is
planned, sent and verified as written; a banner over several lines is one
command; a rollback that cannot be typed is a warning and never `low`, and the
undo of that change is still planned.

QoS (`tests/qos.rs`; the router is the lab simulator served as a lab device
and driven with the real `cisco_ios` device type, the rest the fake): the WAN
template applied, then applied again with a new voice share and circuit rate,
is applied (not rolled back), the router asked where the policy sits, and
each change undone on demand takes the router back exactly; undoing it takes
the policy off first and removes what uses before what is used, leaving no
class map or policy map behind; the same through the rollback inside an apply
whose checks fail; a policy whose classes change order is rebuilt (taken out
of its parent, removed, typed again, put back) and, its checks failing,
rebuilt as it was, classes in their old order; one marking taken out of a
statement verifies and is undone; markings typed by number or in another
order, and classes without `exit` between them, verify; a class taken out from
inside another one goes, there and back, and a plan that puts such lines in
another order names what it leaves out; names in lower case, in capitals and
shaped like keywords plan; the lines of all five built-in QoS
templates plan (the RouterOS ones on a RouterOS-styled fake); lines the
device would refuse for a QoS reason, and markings that cannot be predicted,
are refused at planning with the way past; a policy the device reports
somewhere other than where the plan put it rolls the change back, and one
reported where it was put stays; a device type that does not read `qos`, and
a read that fails, give a check that is not run and not counted as passed;
the assistant is refused a QoS change that lands on an uplink of a lab device
in `lab` mode (where it may apply other medium-risk changes) and a policer on
the way in of a real device in `low_risk` mode, which a person approves only
by typing the device's name — and is refused both again once that person has
approved them, the devices untouched. Each ordering case on the router — a
policy replaced by another on a port, a class map that goes while a policy
that stays uses it, a class map typed again with the policy that uses it
taken out of its parent and put back — is applied with no line refused,
and, its checks made to fail, rolled back by its own plan to the
configuration it started from (byte for byte, or, where the router prints a
class map typed again after the others, line for line with every policy's
classes in their order); the first two are also undone on demand byte for
byte. A policer and a marking typed again replace the old ones and are
undone exactly; the shaped-uplink template on a lab router and the
access-port marking on a lab switch (mode `set`, without `mls qos`, which the
simulator does not model) are applied as predicted and undone exactly; a
device that reads `qos` and answers with an empty table fails a policy put on
a port and confirms one taken off. In `abbrev.rs`: what the new words would
otherwise let through (`service-policy inp`, `ip ospf cos`) is refused. In
`protect.rs`: every way onto the way in listed above, a router reached on
its loopback, and DHCP and unnumbered links as uplinks. In `compare.rs` and
`verify.rs`: a policy whose classes come back in another order is a
difference. In `hier.rs`: the replace, removal and
dependency rules above, each checked against what the commands reach — and
against what the device refuses, line by line, the 99 percent and the unit
included; every rule of the order on its own (a share lowered before another
is raised, with what the policy reserves after every line worked out apart
from the engine's own check; a class that goes, before a new one; shares that
change unit, one kept where it is; rates that are raised, come in, are taken
away or stay after the shares; a `speed` under a `bandwidth` that goes; a
policy that leaves a class, or is swapped in it); each refusal with its way
past; a device that holds more than 99 percent; typed lines put in order, and
left alone when there is nothing wrong with theirs.

The order as a property (`tests/qos_order.rs`; a fixed seed, no clock): pairs
of configurations generated near the most a policy may reserve — shares of
`priority` and `bandwidth` in percent and in kbit/s, a class added by hand,
classes that come, go and change places, policies and class maps that come and
go, policies inside classes of another (one served first, one shaped), swapped,
moved and turned over, a port's `bandwidth` and `speed`, two ports, three
levels, a policy on what arrives — each typed on a lab router fresh from its
box, which decides whether it fits. Between any two it takes, the router
refuses no line of `hier::remediate`'s commands, there or back; stopped
anywhere on the way, the plan's rollback and then the pass worked out from the
router put it back, and of that pass it refuses no line; and lines typed in any
order over what a router has are planned, and all of them taken, whenever what
they lead to fits. Three pairs the generator hardly ever makes, each the reason
for a rule, are given by hand.

Going back, and a rollback that cannot finish (`tests/failed_rollback.rs`; the
router is the lab simulator, armed with its own reload timer): the
reproduction's way back, a change that moved share from voice to video over a
class added by hand and then failed its ping, lowers video before it raises
voice and puts the router back exactly, the reload timer cancelled; one that
cut a kbit/s share and the port's `bandwidth` raises the port's first and is
put back exactly too (the router refused it twice before), and so are one that
set a port's `bandwidth` where it had none and one that put a shaper on a
parent class, each cutting the kbit/s share carved from it (the way back
takes the rate away first), one that put a shaper on a class that stays
(taken away by its whole line), and one that moved voice from percent to
kbit/s and video the other way (video's share is off while voice changes, and
the plan says so); a policy moved from percent to kbit/s as an intended
configuration, applied on one router and rolled back on another, not a line
refused; the same typed class by class is refused with the change to make
first, and those two are then applied; a kbit/s share that does not fit in the
port's `bandwidth` is a warning in the plan, refused by the router, and undone,
and so is one given twice that does not fit in between;
the WAN template run again with shares that end at 110 percent over the class
added by hand is refused at planning (preview and plan alike, the change left a
draft, nothing sent), naming the line, the shares and the class it leaves; a
re-run whose order alone goes over (130 percent on the way, 90 at the end) is
planned with the line that makes room first, the same lines otherwise, a
warning that says so, and every line taken — applied in
`tests/qos_template_reruns.rs`, and here, its ping failing, undone exactly. A
change that creates vty lines 5 to 15 on a router (which the engine never takes
away) and fails its ping ends `rollback_failed` with the reload timer still
armed (no `disarm guard`, no save, `show reload` still scheduled), a `guard`
step, and `error` and the step giving the reload time by Nocturne's clock
within the minutes it was armed for and the router's own `Reload scheduled for
…` (1993, by its clock); the reload then brings the router back as it was
saved. On the fake switch, refusing the line the rollback puts back, the
same after a failed check and after a lost session reached again: the guard
still armed and never cancelled, nothing saved, the words with the switch's
own answer.

An apply nobody finishes (`tests/interrupted.rs`): Nocturne is killed after
every single line it types to the first of two fake switches, with a guard and
without, and started again on the same data folder: no change reads as being
applied, a switch that holds some of it is named with its way back, which is
then planned, one whose reload timer runs is `guard_fired` with the time, and
the second is said not to have been touched; a fault on one device does not
drop the session of another; a store that refuses to write for two seconds
costs neither the other device nor the record, and where it refuses until the
apply has given up, the change is closed, with its way back, once it writes
again; nothing is sent to a device while it cannot be written down that it is; and a record that cannot be read
does not keep the others from being closed.

The guard when something goes wrong with it, or with the session that has to
arm or cancel it (`tests/guard.rs`, the fake switch; the session is cut at one
exact line, which the switch never receives, or receives and is not heard to
answer): a `reload in` whose answer never comes (the switch reached again and
the timer cancelled, nothing sent; not reached, `guard_fired` and known to the
next plan; not cancelled where an earlier change needs it), and a guard of two
commands refused at the second; a `reload cancel` the switch refuses,
after a rollback that put it back (`rolled_back`, and `error` says it reloads
all the same) and after a verified change (`guard_fired`, not `applied`,
nothing saved, how to keep it); a session lost before the guard of a verified
change is cancelled, reached again (undone, the timer cancelled) and not
reached (`guard_fired`, the time by both clocks); a session lost while a change
is being undone, reached again and finished from what the switch holds without
a guard to help, and lost twice (`rollback_failed`, the guard left armed); the
next change on a device whose timer was left armed is high risk whatever its
lines are, arms its own in its place, cancels it and saves, says so, and with
`guard_minutes: 0` says it has to be cancelled by hand; one that is rolled back
leaves the timer armed for what the first one left; a device put right by hand
in the meantime is an ordinary one, whose timer goes with the next change; the
assistant, which may change any other lab device, may not change one that is
waiting for its reload; a guard whose time has passed is not one that is
armed; a guard whose time comes while the switch is out of reach is not said to be
armed, or about to fire, whatever the switch answers to its cancelling (put
back, not put back, never reached again; tokio's clock stands in for the
minutes), and its time is by the PC's clock as it is set now; a change planned
before an earlier one left its guard is sent back to planning, one that arms
none on purpose says at its end that the earlier one fires, and a guard the
switch refuses leaves the earlier one on record, or none where there was none;
a guard whose configuration from before is gone is still the way back; a session that dies while the
checks are read, with no guard, is not a change that passed them, and the way
back is there once the switch answers; a change that could not be saved says
so; a plan that arms a guard names the unsaved lines a reload would take
away, no secret among them, and one that arms none does not; a certificate
printed two ways is no such line, and a saved configuration the device did not
write is not compared line by line; a device that will not show what it has
saved keeps its guard, and is said to; a lab router with nothing saved gets
none, whatever its risk and whatever was asked for, and one once it is saved
(`tests/failed_rollback.rs`, and through the screen in
`ui/tests/changes.spec.ts`). An apply
interrupted by a restart says when the guard it had armed fires
(`tests/orchestration.rs`). On a device type that commits, lines whose order
IOS would refuse are planned (`tests/planning.rs`).

What a device keeps apart (`tests/kept_apart.rs`; the lab switch, in the VTP
mode it starts in, which prints no VLANs): a VLAN made with a port in it is
applied, and a change that is not about VLANs reads and says nothing of them; a
change that names a VLAN which was there, or gives it another name (on the
campus lab, where a PC in it still reaches its server), or removes two, or has
one line for three, is undone after a failed ping with the VLANs that were
there, their names and their ports, and without the one it made; an undo asked
for later does the same, and names a VLAN somebody has made since, which it
takes away; `vtp mode transparent`, after which the switch prints them all, is
applied and undone, and a change made in between needs no second read; a VLAN
made by hand after the plan stops the change before anything is sent, and so
does a plan from before VLANs were read, whose undo says that it leaves them;
VLANs that cannot be read refuse the plan, and so does a line `show vlan` says
nothing about; a VLAN is suspended and made active again; and a VLAN is said to
outlive the reload of the guard, and does. In `profile.rs`: the lines IOS would
have for what `show vlan` says, and what can be wrong with `config.apart`. In
`hier.rs`: a line of several VLANs is a section for each, compared, typed and
undone.

Of the same, what a switch says or is told that is easily misread: an answer to
`show vlan` that is no list of VLANs (nothing, a sentence, a table that broke
off) refuses the plan, and in the middle of a change leaves it
`rollback_failed` rather than "back as it was"; a session that dies over `show
vlan`, after the change or after its undo, is opened again; VLAN 1 and its like are refused
alone, in a list, and on a switch that prints the others; a VLAN named `VLAN40`
is made and put back with that name, and the default name typed is applied; a
line with a blank too many is about its VLAN; `vtp mode server` is applied; the
undo of a change to a time server leaves the VLANs of a switch since set to
print them; an additive configuration does not wake a suspended VLAN and does
when it says so; to suspend a VLAN in use is a protected hit; and a name that
moved from one VLAN to another is back where it was.

Secrets (`tests/secrets.rs`, synthetic configurations): a device whose
configuration holds an enable secret, a type 7 password, a community, a
routing key and a line password beside the lines a change touches; plan,
approve, apply, with somebody else changing the enable secret and adding a
community in the middle so that verification fails on lines that are
secrets, then the rollback — and none of those values in any `changes.*`
answer made with default parameters, any error, any published event
(`changes.*`, `jobs.*`, `audit.appended`), any job record or the audit trail.
The same for a change whose own lines are secrets, applied, then undone on
demand on a device that refuses a line, then deleted; for a line refused at
planning and one rejected by the device; for what a plan says about its
lines as it is kept. The unredacted read returns the lines exactly and is
audited per device; the hash is the same in both views and is the hash of
the kept lines, which are what the device receives; a placeholder in an
intent is refused; one value has one number across the devices of an
answer; a record written before values were hidden is read without them.
The same sweep for a RouterOS export, a Junos `set` listing and a file of
`key=value`, each hidden with the patterns of the device type that ships for
it and holding values with a ` / ` in them, through the rollback the engine
derives from the device when a check fails after a change to an unmodelled
grammar, or through the difference where no rollback is sent. What the device is typed in configuration mode is the planned lines
byte for byte (captured from the session); a plan is hashed as it was before
values were hidden (a pinned hash), and an approval stored before then still
applies.
