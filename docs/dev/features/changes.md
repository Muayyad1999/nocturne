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
               exact: bool },
}

struct Plan {
    commands: Vec<String>,               // exactly what will be sent in configuration mode, in order
    rollback: Vec<String>,               // what undoes it, computed from the same diff (empty = cannot be computed; see `warnings`)
    diff: TextDiff,                      // predicted running-config before → after
    risk: Risk,                          // `reasons` hold no secret value (`<hidden>`)
    protected_hits: Vec<ProtectedHit>,   // why this needs a typed confirmation; `command` is a line, `subject` and `why` hold no secret value
    warnings: Vec<String>,               // hold no secret value (`<hidden>`)
    base_version_id: i64,                // the running-config backup the plan was computed against
    base_sha256: String,
    guard: Option<GuardPlan>,            // the dead-man switch that will be armed, if any
    no_way_back: String,                 // why nothing is sent to undo this change, whatever goes wrong (the device type's reason; "" = a way back is worked out)
    plan_hash: String,                   // sha256 over device, commands, rollback, base_sha256, options
    planned_at,
    predicted_sha256: String,            // sha256 of the predicted configuration ("" = it could not be predicted)
    profile: String, maturity: String,   // the device type the plan was computed for, and how far it has been checked
}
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
                                                      // left_as_is: it went wrong, and nothing was sent to undo it, because nothing is worked out for this device type
    started_at, finished_at,
    steps: Vec<Step { name, ok, detail, at }>,       // connect, drift check, backup, arm guard, apply, verify, rollback (or `way back`, ok: false: why none was sent), disarm guard, save, final backup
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
| `changes.create` | `{title, description?, origin?, ticket?, targets: [{device_id, intent}], options?, plan?: bool}` → `ChangeView` (state `draft`; `plan: true` also starts planning and returns `{change: ChangeView, job_id}`). An intent that carries a redaction placeholder is `invalid`. |
| `changes.update` | `{id, title?, description?, ticket?, targets?, options?}` → `ChangeView`. Only in `draft`/`planned`; any change to targets or options discards the plans and the approval. An intent that carries a redaction placeholder is `invalid`. |
| `changes.plan` | `{id}` → `{job_id}`; fills `target.plan` for every target, state → `planned`. A finished change (`failed`, `rolled_back`) planned again starts over: its results and its `undone_by` are cleared and it is a `draft` until its plan is in. `conflict` (`details.change_id`) while an undo of it waits, or, for an undo, while another undo of the same change waits — see [On-demand undo](#on-demand-undo) |
| `changes.approve` | `{id, plan_hashes: [..], confirm?: {device_name: typed_text}, note?}` → `ChangeView` (state `approved`) |
| `changes.unapprove` | `{id}` → `ChangeView` (state `planned`) |
| `changes.apply` | `{id}` → `{job_id}` — requires `approved` with hashes still matching |
| `changes.rollback` | `{id, device_ids?}` → `{change: ChangeView, job_id}` — sends nothing: creates the change that undoes this one (state `draft`, `undoes` set) and starts planning it (`job_id`); that change is approved and applied like any other. `invalid` when `id` is itself an undo (an undo is not undone in turn). See [On-demand undo](#on-demand-undo) |
| `changes.cancel` | `{id}` — draft/planned/approved → cancelled; applying → cancels the job (the device in flight completes or rolls back; none is left half-configured) |
| `changes.delete` | `{id}` — not while applying; the audit trail keeps the record that it existed |
| `changes.preview` | `{device_id, intent, options?, redact?: true}` → `PlanView` = `Plan` + `{redacted: bool, hidden: N}`, without creating anything (the "what would this do" behind the quick-configure box). `redact: false` is audited. |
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
2. Build the command list:
   * `Lines`: the lines as given, validated against the tree: each must be
     parseable into the platform's hierarchy (a sub-command with no section
     header before it is an error, not a guess).
   * `Intended`: `ConfigSpec::remediate(running, intended)`; for
     `exact: false` drop the removals.
   On platforms where it reports `supported: false`, and on device types that
   refuse computed commands, `Intended` is refused with the reason; `Lines`
   still works.
3. Predict the result by applying the commands to the tree (`ConfigTree`
   — add what you need to `nocturne-drivers::hier` if it lacks "apply these
   commands to this tree"; that crate is yours to extend in `hier.rs` only,
   with tests) and diff. The predicted config is what `Verify.config`
   compares against after the apply.
4. Compute `rollback` = `remediate(predicted, running)`. If it cannot be
   computed, say so in `warnings` and raise the risk one level: a change that
   cannot be undone automatically is not low risk.
5. Classify every command with the platform policy. A `Dangerous` command
   (`reload`, `erase`, …) is refused outright at planning: the pipeline
   configures, it does not operate. On IOS syntax, commands a device would
   refuse for a QoS reason are refused here too (`invalid`, with the line and
   the way past it) — see [Quality of service](#quality-of-service).
6. Risk and protected resources — rules below.
7. `plan_hash`.

A plan is only valid for the configuration it was computed against: applying
re-reads the running-config and refuses with `conflict` ("the configuration
of X changed since this was planned — plan again") if its sha256 differs from
`base_sha256`.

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
  chain;
* **trunk allowed-VLAN lists**: any `switchport trunk allowed vlan <list>`
  without `add`/`remove` on an interface that currently allows more — it
  replaces the list and can black-hole every other VLAN on the trunk. The
  planner must emit `add`/`remove` forms when the intent is a delta
  (`remediate` does), and flag the replacing form as a hit when a user typed
  it;
* `shutdown` on an interface that has an LLDP/CDP neighbour in the latest
  collected data, or that is a trunk / port-channel / routed uplink;
* removing a VLAN that has ports or an SVI; changing spanning-tree mode or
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
whole sections (→ medium); cannot compute rollback (+1); platform profile
maturity not `verified` (+1); the device has no dead-man switch (+1 when
level ≥ high). Low is reserved for additive changes confined to access ports
/ descriptions / VLAN names / NTP / logging / SNMP location-type lines; no
QoS line is ever low, not even one that only marks traffic (a marking decides
the queue it takes on every link after this one). Every level comes with
`reasons` a person can read.

## Applying

Per device (in `options.parallel` lanes, in target order):

1. Connect; **drift check** (above).
2. Snapshot what verification needs (`collect::run_on` for neighbors /
   interfaces / routes as requested) — best effort: a kind the platform
   cannot collect disables that check with a note, it does not fail the change.
   After these reads the device has to come back to its prompt before
   anything else is typed; where it does not, the target ends `failed` and
   nothing was sent (a line typed at a pager is half taken for keys).
3. Store the pre-change running-config (`before_version_id`), pin it.
4. **Guard**: when the profile has a `config.guard` and
   (`options.guard_minutes` is set, or risk ≥ high), arm it (default 10
   minutes) — e.g. `reload in 10` on IOS: if the change cuts the session, the
   device reloads into its saved configuration by itself. Never save while a
   guard is armed. If the platform has no guard and the plan has a
   management-path hit, say so as a warning at planning time.
   Where somebody asked for one (`options.guard_minutes` > 0) and the
   platform has none, the change is not planned (`unsupported`): whoever asks
   for a dead-man switch counts on it.
5. Send the commands (`CliSession::configure`). A rejected line stops the
   device immediately → rollback.
6. Wait `settle_s`, then verify: re-read the running-config and compare with
   the prediction (ignoring lines the profile ignores) — differences are
   listed. Lines are compared as a set, because a device prints things in an
   order of its own (a class map typed again is printed after the others,
   and is the same configuration); the classes of each policy map are the
   exception and are compared in order, because a packet takes the first
   class that matches it (``missing from the device: `policy-map WAN /
   classes in the order VOICE, VIDEO` ``). The same comparison decides
   whether a rollback put the device back. Then run the neighbour / interface
   / route comparisons and the pings (`cli.ping` of the device type: a
   command that ends by itself).
   Any failed check → rollback. Where the result could not be predicted (a
   grammar the engine cannot apply commands to: RouterOS, Junos `set`), the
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
   on fails the check either way.
7. **Rollback** = send the plan's `rollback` commands, re-read, and require
   the running-config to equal the pre-change version; if the stored rollback
   is not enough, compute `remediate(now, before)` and apply that. Report
   `rolled_back` or — if the device still differs — `rollback_failed` with
   the exact remaining diff. If the session was lost during apply or verify:
   reconnect (3 attempts over ~60 s); if reachable, roll back; if not, the
   result is `guard_fired` when a guard was armed (with what the device will
   do and when) or `failed` with "the device is unreachable and no dead-man
   switch was armed".
8. Disarm the guard; save if `options.save` (a device type with
   `config.saves_itself` has nothing to save, and the step says that the
   device keeps what it accepted by itself); store the post-change version
   (`after_version_id`); done.

Change state afterwards: all applied → `applied`; all rolled back →
`rolled_back`; a mix, or any device `left_as_is` → `partially_applied`;
nothing changed and something failed → `failed`. `stop_on_failure` marks the remaining targets `skipped`.

### Device types nothing is worked out for

Commands worked out from two configurations are only as good as the engine's
grasp of the platform's grammar. Where that was never proven, a wrong one does
more harm than none, so the **device type** says whether any are sent
(`config.computed` and `config.computed_why`, [profiles](../../profiles.md)).
RouterOS says no. `ConfigSpec::remediate` is the one place that decides, and
there is no other way to have commands worked out. What follows from a no:

* **Refused, with the device type's own sentence** and nothing left behind:
  planning an `Intended` change (and with it a template, a compliance fix or
  an assistant's draft that carries one), `changes.preview`,
  `changes.rollback` (`invalid`; an undo over several makes leaves these
  devices out and its description names them), and in `nocturne-config`
  `config.restore` and `config.drift.fix` (`unsupported`). `config.drift`
  still shows the difference, with no commands and the sentence as a warning.
  A plan worked out before the device type said no is refused when it is
  applied, before anything is sent.
* **Typed lines go through.** The plan carries `no_way_back`, no `rollback`,
  the warning about the missing dead-man switch and the typed confirmation.
* **No way back is sent**, after no failure: not after a refused line, a
  failed check or a lost session. The step `way back` (`ok: false`) says why.
  The target ends `left_as_is` and its `error` says which lines the device
  accepted, which one it refused and which were not sent; `difference` shows
  what is different, read from the device; `after_version_id` is the
  configuration it was left with. Only when no line was accepted and the
  configuration reads the same as before does the target end `failed`. After a
  lost session the device is reached again and only read; one that is not
  reached again is `left_as_is` too, with "may be half-changed" and no
  `difference`: what it holds is not known.
* A `left_as_is` device counts as changed: it is not planned again over the
  lines that are in, and it is offered for an undo like an `applied` one (and
  refused, while the device type says no).

Nothing is ever applied "blind": no bulk paste, no partial plan, no retry
that re-sends lines without re-reading the device.

Cancelling an apply: finish or roll back the device in flight, skip the
rest. An app shutdown mid-apply is the same; on the next start, changes found
in `applying` are marked `failed` with "Nocturne was closed during the apply
— check these devices" and the devices listed.

## On-demand undo

The rollback inside an apply (step 7) is part of the plan that was approved
and is unchanged. Undoing an applied change *later*, on demand, is a change
like any other: weeks after it the device has moved on (other changes,
somebody at the console), and the way back is new configuration in everything
but name. So `changes.rollback` sends nothing. It creates a change that:

* has, for each chosen device, the intent `Intended { config: <the version
  backed up before the original change>, exact: true }`: the planner works the
  commands out from what the device holds *now*, so a line somebody added
  after the original change is taken out as well;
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
changed since the original change left it (the lines added and removed since,
named without their values), or that Nocturne kept no copy of the device as
the change left it and cannot tell; and, where the result can be predicted,
that the commands do not put the device back exactly as it was. What it puts
on a device is the engine's: `changes.update` refuses new `targets` for an
undo (`invalid`); its title, description, ticket and options can be edited
like any change's.

Decisions:

* **Which devices.** A device the original change left changed — `applied`,
  `rollback_failed`, `left_as_is` or `guard_fired` — and whose configuration from before was
  backed up. `device_ids` narrows it to those named (by id, name or address).
  A device named that cannot be undone is refused with the reason (`invalid`):
  not one of the change's devices; not left changed (it was skipped, rolled
  back, failed, or never reached); no backup of what it had before was kept;
  that backup can no longer be read; its device type refuses computed
  commands. When nobody named it, a device of the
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
with the warning ``"`SW1` has changed since `test change` left it (added since: `ntp server 192.0.2.99`). Undoing the change takes that back as well: what this puts back is the configuration from before that change."``.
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
word only where a marking is meant (after `match`, `set`, `trust` or `qos`),
and elsewhere still the abbreviation of `cost` it always was (`ip ospf cos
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
  between classes), a new class goes in before `class-default`, which stays
  last;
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
map that is not defined at that point, and a second `service-policy` in one
direction on an interface. The refusal names the line (`details: {index,
line}`) and the line that gets past it (`take it off there first (`no
service-policy output SHAPE`)`). Not every one of those refusals is worded so
that the driver's error patterns see it, so sent, such a change would be half
taken and caught only by its verification.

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
   a policy that stays (`no class C`).
3. Policy maps that go are removed, a parent before the policies inside it.
4. Class maps that go are removed.
5. Then the additions, top level first: class maps, then policy maps (a
   policy applied inside another before it), then everything else — which
   puts attachments back after what they name exists.

A policy map *goes* when it is removed, when its classes change order (it is
then removed and typed again in full, with a warning that for a moment it
applies nowhere), or when a class map it uses is rebuilt. A class map goes
when it is removed, typed with another match type, or changed other than by
statements added at the end (taking one value out takes it out of every
statement that lists it, so statements are not edited one by one; a warning
says the policies that use it are rebuilt with it). A policy whose classes
keep their order is edited where it is: new classes at the end, and inside a
class what goes is taken away before what comes is added, because the
actions exclude each other (a priority class takes no bandwidth or shaper).
An additive intended configuration (`exact: false`) drops every `no` line,
so it cannot rebuild a policy; where what is left would be refused (a second
policy in one direction), the plan is refused.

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

**Rollback.** A policy is taken off before it is removed (the order above),
in the plan's own `rollback`, in the second pass of an automatic rollback and
in an undo. The fake device of `nocturne_app::testing` holds one level of
configuration, so it cannot hold a policy map's classes: QoS changes are
tested against the lab simulator (`nocturne-netsim`, a dev-dependency of this
crate), driven with the real `cisco_ios` device type, which refuses what IOS
refuses and shapes traffic for real — a rehearsal on a lab device is the
intended use.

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
refused; unsupported syntax refused for `Intended`. Apply: happy path
(backup before and after, saved, transcript redacted, audit); drift between
plan and apply → `conflict`; a rejected line (`reject`) → rolled back and
the device's running-config equals the before version byte for byte;
verification failure (make the fake lose a neighbour via canned outputs, or a
ping fail via `unreachable`) → rolled back; session cut mid-apply
(`drop_on`) with a guard armed → `guard_fired`, guard not disarmed, not
saved; without a guard → `failed` + reconnect + rollback when the device is
reachable again; guard armed and disarmed around a clean apply and never
saved while armed; `stop_on_failure` over three devices; parallel lanes;
cancel mid-apply; restart recovery of `applying`; an exact intended
configuration on a grammar nothing predicts (a Junos-styled fake) checked
against itself, reached and not reached. Device types nothing is worked out
for (`tests/by_hand.rs`, a fake with the shipped RouterOS type's own
settings): `Intended` refused by plan and preview; the warning, the hit and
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
order, and classes without `exit` between them, verify; names in lower case,
in capitals and shaped like keywords plan; the lines of all five built-in QoS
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
dependency rules above, each checked against what the commands reach.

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
