# Spec: collectors, platform detection and the built-in device profiles

Nocturne supports a device type through a **profile**: a YAML document that
says how to talk to it and how to map what it prints onto the common model.
The profile format, its validation, the CLI session driver, the parsers and
the expression language already exist in `crates/nocturne-drivers` (read
`src/profile.rs`, `src/session.rs`, `src/parse.rs`, `src/expr.rs`,
`src/model.rs`, `src/policy.rs`, `src/hier.rs` first — they are the ground
truth for everything below).

What is missing, and what this spec covers:

1. `src/collect.rs` — run a profile's `collect:` steps and produce model data.
2. `src/detect.rs` — work out which profile an unknown device needs.
3. The built-in profile pack under `crates/nocturne-drivers/profiles/`, with
   tests grounded in real device output.
4. A user-facing guide, `docs/profiles.md`: how to add a device type.

Project rule that shapes all of it: **no fabricated data**. A read that fails
or a kind a platform does not define is reported as such — never filled with
placeholders, never silently empty.

## 1. `collect.rs`

```rust
/// Anything that can run one read-only command and return its cleaned output.
#[async_trait::async_trait]
pub trait Runner: Send {
    async fn run(&mut self, command: &str) -> Result<String, DriverError>;
}
impl Runner for CliSession { /* exec(); a device-side rejection becomes DriverError::Rejected */ }

/// A `Runner` over recorded output, for tests and for "paste the output" tools.
pub struct Recorded { /* command → output; unknown command → DriverError::Rejected */ }
impl Recorded {
    pub fn new() -> Recorded;
    pub fn with(self, command: &str, output: &str) -> Recorded;
    /// The device refuses `command`, with this line and what it says after it.
    pub fn refusing(self, command: &str, error: &str) -> Recorded;
    pub fn commands_run(&self) -> &[String];
}

/// The file name (without `.txt`) a command's output is recorded under (80
/// characters at most: a longer one is its first 71, `~` and the FNV-1a sum of
/// the command in eight hexadecimal digits), the one for a command run for one
/// radio (`<slug>@<interface>`), and the command a name stands for.
pub fn command_slug(command: &str) -> String;
pub fn row_slug(command: &str, interface: &str) -> String;
pub fn recorded_command(platform: &Platform, name: &str) -> Result<String, String>;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct StepReport {
    pub kind: Kind,
    pub command: String,
    pub ok: bool,
    /// Rows this step contributed after `when` filtering.
    pub rows: usize,
    pub error: Option<String>,
    pub elapsed_ms: u64,
    pub skipped: bool,          // optional step that failed, or one not run: nothing to add, or a radio stack could not be listed
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Snapshot {
    // `None` = not collected (not requested, not defined for the platform, or failed — see `problems`).
    pub facts: Option<Facts>,
    pub interfaces: Option<Vec<Interface>>,
    pub neighbors: Option<Vec<Neighbor>>,
    pub vlans: Option<Vec<Vlan>>,
    pub mac_table: Option<Vec<MacEntry>>,
    pub arp: Option<Vec<ArpEntry>>,
    pub routes: Option<Vec<Route>>,
    pub health: Option<Health>,
    pub inventory: Option<Vec<InventoryItem>>,
    pub qos: Option<Vec<QosClass>>,         // `Some(vec![])` = no policy attached; `None` = not read
    pub radio: Option<Vec<Radio>>,          // `Some(vec![])` = no radio; rows in spec-radio.md
    pub radio_peers: Option<Vec<RadioPeer>>, // `Some(vec![])` = no peer registered
    pub problems: Vec<Problem>,
    pub steps: Vec<StepReport>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Problem { pub kind: Kind, pub code: ProblemCode, pub message: String }
#[serde(rename_all = "snake_case")]
pub enum ProblemCode { Unsupported /* the profile defines no steps for this kind */, Failed /* no step that creates rows succeeded, or a radio stack could not be listed */, Partial /* some rows or fields could not be mapped */ }

impl Snapshot {
    pub fn has(&self, kind: Kind) -> bool;
    /// The collected rows of one kind as JSON (single-row kinds give a one-element array).
    pub fn rows(&self, kind: Kind) -> Option<Vec<serde_json::Value>>;
}

pub struct Collector { /* expressions: Arc<Expressions> */ }
impl Collector {
    pub fn new(expressions: Arc<Expressions>) -> Collector;      // Registry::expressions()
    /// Collect several kinds over one session. A command that appears in the
    /// steps of several kinds is run once.
    pub async fn collect(&self, runner: &mut dyn Runner, platform: &Platform, kinds: &[Kind]) -> Snapshot;
    /// Offline: parse and map one command's output with one step. Used by the
    /// profile editor's live preview and by the tests.
    pub fn map_output(&self, platform: &Platform, step: &CollectStep, output: &str) -> Result<Vec<Row>, String>;
}
```

Semantics (write them into the module docs and `docs/profiles.md`):

* Steps of a kind run in order. Each step: run the command → parse with
  `step.parser` → evaluate `when` per row → build the model row from `map`
  (model field → expression; the parsed row's fields are the variables, plus
  `row` holding the whole parsed row, and `facts` when facts were collected
  earlier in the same call). A field whose expression evaluates to
  undefined/none/empty is left out of the row rather than set to `""`.
  An empty `map` passes the parsed row through unchanged (fields that the
  model does not know are dropped at deserialisation).
* `parser: {ntc: auto}` resolves the template from `profile.ntc_platform` +
  the command through `nocturne_textfsm::ntc` (`find`/`parse`; read
  `docs/dev/spec-textfsm.md` — the bundle has ~980 templates). `{ntc: name}`
  names one explicitly. ntc value names are upper-case (`HARDWARE`,
  `SERIAL`); expose them to expressions lower-cased **and** as written. A
  template that cannot be found is a step error.
* Multi-row kinds: rows of later steps are **merged** into existing rows when
  `merge_on` is set (rows are matched on that model field; for interface
  names compare with `ifname::same`); fields already present and non-empty
  are kept, missing ones are filled. Rows with no match are appended only if
  `merge_on` is unset. Single-row kinds (`facts`, `health`) merge every step
  into the one row the same way.
* A step that runs and yields no rows has still created the table: the kind
  is `Some(vec![])`, collected and empty, with no problem. That is how "no
  policy attached" (`qos`) stays apart from a read that failed (`None` and a
  `Failed` problem) and from a platform without the read (`None` and
  `Unsupported`).
* A failing step: `optional: true` → recorded in `steps`, collection goes on.
  Otherwise the kind fails only if **no** step produced rows; if an earlier
  step succeeded the kind is kept and a `Partial` problem recorded.
* **Radio stacks** (`src/radio.rs`). A platform keeps its radios in menus of
  its own, its *stacks*; the profile declares them in `radio.stacks`, each by
  the word its menu has. Every step of `radio` and `radio_peers` has a
  `stack`, which must be a declared one, and no step of another kind has it.
  The collector writes it into each row the step lists, of both kinds
  (`map.stack` is a load error). A step that adds to
  rows adds to those listed by a step of its own stack, and to no others. Where
  that stack gave none it is not run, and is reported `ok` and `skipped`; that
  no step lists its stack is a load error.
  * *A step that lists a stack* is one with neither `merge_on` nor `per`. These
    run before the other steps of the kind, in their order, and a kind that has
    a `per: row` step is collected after the kinds that have none: a radio that
    does not answer costs the session, and must not cost a table.
  * *Absent is empty.* `absent` on a listing step holds patterns for the answers
    that mean the device has no such stack: zero rows, read, no problem. The
    answer is the line the device refused the command with (`cli.errors`) when
    nothing comes after it, or a whole output of one line in which the parser
    and `map` find nothing; log lines echoed into either do not count. A listing
    that goes on after such a line has it in a comment, and has failed: nobody
    read it. Each pattern must hold the stack's word, as a word of its own, and
    so must the command; what the pattern matched must hold it again when the
    answer comes, because a device gives the same answer to any wrong word and a
    mistyped sub-command is a failure.
  * *Anything else is a failure, and fails the kind.* When a listing fails (a
    timeout, "not enough permissions"), nothing is stored whatever the other
    stacks gave, and `optional` changes nothing: a table without that stack
    would say it is empty. The `Failed` problem names every stack that could
    not be listed. The other stacks are still listed, for that; no other step
    is run, so a listing with `proplist=` that is refused never falls back to
    an unrestricted one of the same stack. A stack that was listed and none of
    whose rows deserialises fails the kind too, and names itself. A row of a
    listing that `map` finds nothing in is one of those: it is not passed over
    as in the other kinds.
  * A listing read with the `kv` parser that gives no rows and yet prints
    something other than its legend and echoed log lines has failed. The other
    parsers cannot tell a header from a refusal; there `cli.errors` must know
    the refusals.
* **A command per radio.** A step of `radio` with `per: row` runs its command
  once for each row whose `stack` is the step's and for which `for` (an
  expression over the row so far, plus `row` and `facts`; optional) is truthy,
  with that row's `interface` in place of `{interface}`. What it reads fills
  that row's empty fields; `merge_on: interface` is required and says so. Each
  command sent has a `StepReport` of its own; a step with no radio to run for
  is reported once, `ok` and `skipped`.
  * A radio that is there has something to say. When its answer gives none of
    the step's fields (without a `map`, no field of the model), the `Partial`
    problem of steps that added nothing names the command: nothing else would
    tell the gap from a figure the platform does not have. Not so when the step
    is `optional`, or when `when` left the row out.
  * A step is run for the first 1 000 radios it is for. How many commands a
    device is sent must not be for the device to say. A `Partial` problem says
    how many there were.
  * The whole name must match `radio.stacks.<stack>.values.interface`; a name
    with a control character or a letter beyond ASCII in it, or a blank one,
    never does: RouterOS 7 drops such letters as they are typed, and what is
    left can be the name of another radio. The command
    with the name in it is then classified, and is sent only when it is
    read-only.
  * A radio that fails either test, or whose `for` cannot be evaluated, is not
    asked. It stays in the table, its step is reported as not run with the
    reason, and one `Partial` problem names all such radios.
  * At load the command is judged with a few common names in it, those the
    pattern admits, and refused when it is read-only with none of them. When
    the pattern admits none of them, only the check before sending is left.
  * At load the pattern is also asked which characters it admits. One that lets
    a name bring more than itself into the command (a space or a `;` outside
    double quotes, a `"` between them, a `,` anywhere) is refused.
* **What a stack's tables make of a radio** (`src/radio/rows.rs`), for every
  stack that has the table; a field it fills must not be mapped as well.
  * When a radio is listed: `role` from `mode` by `roles` (a mode in neither
    list is `other`; a mode not read leaves no role, and the row is refused),
    and for a master `single_peer` by its mode and by the cap among the parsed
    properties. `false` needs both to be read; while the operation
    `single_peer` is unverified the field is absent.
  * When all steps have run: `scan_numbers` and `scan_opaque` from `scan_list`,
    `radar_wait` from `state`.
  * For a master, `width_mhz` and `offset_mhz` from `configured_width` by
    `layout`. A mapped width or offset is the live one: it is compared and never
    kept. Where it differs, or the width is not in the table and the radio does
    not choose its channel, a `Partial` problem names the radio, and a mapped
    `auto_channel: false` is taken out. Whether it keeps to a channel is not
    known then, and a field that was not read is what stops a plan.
  * For a slave, `auto_channel: false` always; a mapped width and offset are
    kept unless the slave's reads are unverified; `layout` is not used.
* Rows become model structs through serde (`model.rs` has lenient
  deserialisers). A row that does not deserialise is dropped and counted in
  one `Partial` problem per kind that quotes the first offending row's error,
  with the row's fields of the model only (a row an empty `map` passed
  through carries every key the device printed, a passphrase among them on
  a radio's listing). When rows were read and none deserialises, the kind is
  `None` and the problem `Failed`: an empty table would say the device has
  none.
* Numbers are exact or absent. The `num` filter keeps whole numbers exact up
  to `u64::MAX` (a counter in the upper half of 64 bits is not rounded
  through a float), a sum that leaves that range is a field error (the field
  is left out and counted in a `Partial` problem), and the lenient `u64`
  deserialiser reads a number beyond 64 bits as absent, never as `u64::MAX`.
* The `kv` parser fails the step when a listing gives no rows and yet has
  lines that begin like items (an index, then text that is not `key=value`):
  a RouterOS listing printed as a table is not an empty listing.
* The message of every `Problem`, and a step's `error`, is cut at 2 000
  characters with a note of how many were left out: both quote device
  output, and a device can print a line of any length.
* Before that, and before the row a problem quotes is cut, every value
  `config.secrets` finds in what the device printed during the collection is
  replaced by `********`, however the message spells it: as printed, with its
  escapes read, inside JSON. The patterns are asked about the output and not
  about the message, whose own words they would hide ("the `key=value` form").
  They are asked about a whole output at once, in multi-line mode: `^` and `$`
  are the ends of any of its lines. Where two patterns find more and less of one
  secret, each is hidden, and so is a value without the `"`, `;` or `,` that
  `\S+` took along: the message may quote any of them. A value under four
  characters, a number under six digits and a value that is part of one of the
  profile's own commands is hidden only where it stands behind its key, as the
  device printed it. `map_output` does the same for the error it returns.
* Interface names are canonicalised (`ifname::long`) in every model field
  that holds one (`Interface.name`, `Interface.parent`, `Interface.members`,
  `Neighbor.local_interface`, `MacEntry.interface`, `MacEntry.bridge`,
  `ArpEntry.interface`, `Route.interface`, `Radio.virtual_of`, …) so the
  topology builder can join them. A radio's `default_name` is kept as
  printed: the device's own export addresses the radio by it.
* The collector never runs a command the platform's policy does not classify
  as read-only (`Platform::policy().is_read_only(cmd)`); such a step is a
  profile bug: fail it with a message that says so. Profile validation
  (`Registry::add`) should reject it up front — add that check there too.
  A command on `policy.disruptive` or `policy.dangerous` is never read-only,
  so for one of those the message does not suggest widening `read_only`.
* `Registry::add` must also check every `map`/`when` expression compiles and
  every explicitly named ntc template exists, and report all problems at once.

## 2. `detect.rs`

A user adds "10.0.0.1" and nothing else. Nocturne has three chances to
identify it, cheapest first:

```rust
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Detection {
    pub profile_id: String,
    pub method: DetectMethod,        // Snmp | Banner | Probe
    pub evidence: String,            // the text that matched, trimmed to ~200 chars
}
/// From SNMP sysDescr / sysObjectID (the app asks SNMP; this crate only matches).
pub fn from_snmp(registry: &Registry, sysdescr: &str, sysobjectid: &str) -> Option<Detection>;
/// From the SSH identification string, pre-auth banner and login screen.
pub fn from_banner(registry: &Registry, text: &str) -> Option<Detection>;
/// Log in with the permissive `generic` profile, run the registry's probe
/// commands (each distinct command once, in priority order, stopping at the
/// first profile whose probe matches), then re-bind the session to the
/// detected platform: its prompt patterns, enable, and init commands.
pub async fn probe_session(
    channel: Box<dyn Channel>, registry: &Registry, credentials: &Credentials,
    options: &SessionOptions, banner_hint: Option<&str>,
) -> Result<(CliSession, Detection), DriverError>;
```

`probe_session` needs `CliSession` to support re-binding to another platform
(`pub async fn rebind(&mut self, platform: Arc<Platform>, credentials, options)`
or similar) — add it to `session.rs` with tests. A probe command the device
rejects must not poison the session (resynchronise on the prompt). When
nothing matches, return the session bound to `generic` and a `Detection` for
`generic` with evidence saying nothing matched — the user can still use the
terminal and run read-only commands.

`generic` ends its lines with a line feed, which RouterOS leaves unsent. So
when `banner_hint`, or after the login the login screen, names a platform, the
probing session uses that platform's `cli.newline`; nothing else of `generic`
changes, and the probes still decide the type. Named by nothing, a device is
approached with the line feed.

## 3. Profiles

Add a field to `Profile`: `maturity` — `verified` (commands, prompts and
parsers checked against recorded output of the real platform in this
repository's tests), `community` (written from vendor documentation and
other tools' definitions; not yet checked against a device) or `experimental`.
The UI shows it; `community`/`experimental` profiles never get write access by
default. Be honest when assigning it.

The first wave (this task): **`generic`**, **`cisco_ios`** (IOS and IOS-XE),
**`mikrotik_routeros`** (v6 and v7), **`linux`** (iproute2 with `-j` JSON,
`/proc`, `uname`, `hostnamectl`; shell prompt handling incl. `sudo -n` for
privileged reads is out of scope — read-only as the login user). An abstract
base (`_cli_ios_like`) that IOS-style platforms extend is encouraged where it
removes repetition.

A second field, `unverified: [<kind>, …]`, is the same honesty about one
read: the kinds a profile collects with a parser that has not met output
recorded from a real device. It exists so that a `verified` profile can gain
a read for which no recording can be had without either lying about it or
giving up `verified` (and with it write access) for everything else.
`Profile::is_unverified(kind)` answers it; `ProfileSummary.unverified` lists
the kinds. It is inherited like any list (a child that inherits the steps
inherits the caveat), and a kind listed without `collect` steps, or twice, is
a load error. The QoS specification (`spec-qos.md`, "A read that has not met a
real device") says what the rest of Nocturne does with it.

`radio` and `radio_peers` are refused in that list: what is read of a radio is
checked per stack and per role, so it is labelled there
(`radio.stacks.<stack>.unverified.reads`) and `Profile::radio_unverified(stack,
role)` answers it. The rest of the `radio:` section is the types of
`src/radio/schema.rs`; `src/radio/check.rs` is what it must satisfy to load,
given the profile's compiled policy and its origin. `docs/profiles.md` describes
it for the person who writes one, `spec-radio.md` for what is built on it.
`radio.simulated` is accepted from a built-in profile only and, like
`maturity`, is never inherited.

Every non-abstract profile fills, as far as the platform allows:

* `detect`: SSH banner patterns, `sysDescr` patterns, `sysObjectID` prefixes
  (enterprise numbers), at least one probe command + pattern, a priority.
* `cli`: prompt / user-mode / config-mode patterns that match **real**
  prompts including awkward hostnames (dots, dashes, VRF/context decorations,
  `(config-if-range)#`, RouterOS `[admin@MikroTik] /interface>`, Junos
  `user@host>` / `#`, HA suffixes) and do not match ordinary output lines;
  login prompts; `init` commands that disable paging and widen the terminal;
  a pager pattern as a fallback; exec error patterns; `enable` where it
  exists; interactive `answers` for known questions (e.g. `[confirm]`).
  `login.username_suffix` holds the session options a platform takes behind
  the user name. `Login::login_name` is the one rule for it: a name that
  already holds the suffix's first character is left alone. The driver
  (Telnet, console) and the terminal's automatic login type that name, and
  `connect::cli` in the app hands it to the SSH server; `connect::open`, SFTP
  and jump hosts use the plain name. So does the session that asks a device of
  unknown type what it is; over SSH and Telnet `connect::cli` then ends that
  session, waits until the device has ended it too (3 s at most; some let in
  one at a time), and hands out a second one, signed in with the suffix, because what
  the first would list is wrapped at 80 columns (seen on RouterOS 6.49.17 and
  7.16.2). On a serial line the first session stays: the port may still be held
  by it. The type that was found is remembered (`state.detected_profile`) until the
  device is given another address, where something else may stand; a type a person
  set stays. A device whose type does not exist is not connected to at all, and the
  test of its connection says so. A refused login is not tried again with the plain name (it
  could lock the account); its error says which name was sent and why.
* `config`: syntax, enter/exit, commit/abort where the platform has a
  candidate config, save, running/startup commands, `ignore` patterns so two
  fetches of an unchanged device compare equal (timestamps, "Last configuration
  change", uptime lines, RouterOS `# jan/02/1970 …` header), config error
  patterns, the platform's dead-man switch as `guard` (`reload in` on IOS,
  `commit confirmed` on Junos, Safe Mode is interactive-only on RouterOS — say
  so instead of faking one), extra `secrets` patterns.
* `policy`: `read_only`, `disruptive` and `dangerous` patterns for this CLI
  (default-deny: anything not recognised as read-only is a change).
  `dangerous` covers what can take a device or its config away (`reload`,
  `erase`, `format`, `delete` of system files, `write erase`,
  `/system reset-configuration`, `debug all`, factory reset, …).
  `disruptive` covers what changes no configuration but interrupts service
  while it runs: a radio survey (`spec-radio.md`, "A command that interrupts
  service"). The classes are ordered `ReadOnly < Change < Disruptive <
  Dangerous`, a line is as bad as its worst command, and both lists are
  tested before `read_only`, dangerous first: a command on the disruptive and
  the read-only list is disruptive. Its `reason` is the command followed by
  `policy::DISRUPTIVE_REFUSAL` ("takes the radio off the air; it can only be
  run as a survey, from Monitoring → Radio links"), which is what a refusal
  of one says in place of "go through a change".
* `collect`: as many kinds as the platform exposes — `facts`, `interfaces`
  (state, description, MAC, MTU, speed/duplex, IPs, VLAN/mode where
  applicable, counters), `neighbors` (LLDP and the vendor protocol — CDP,
  MNDP…), `vlans`, `mac_table`, `arp`, `routes`, `health` (CPU, memory,
  temperature, uptime), `inventory` (modules, transceivers, PSUs, fans with
  serials), `qos` (per-class statistics of the policies in force: the row is
  `model::QosClass`, specified in `spec-qos.md`), `radio` and `radio_peers`
  (one row per radio interface and per registered peer: `model::Radio` and
  `model::RadioPeer`, specified in `spec-radio.md`, "The reads"; a row
  without its `interface`, `stack` and `role`, or a peer without its
  `peer_mac`, is dropped and counted as `Partial`). Four optional fields of
  the common kinds serve the reach walk of `spec-radio.md`:
  `Interface.parent` (the interface a VLAN rides on), `Interface.members` (a
  bond's), `MacEntry.bridge` and `Route.active`; absent means not read, and
  no profile has to fill them. Prefer one robust command per kind; add
  optional steps for enrichment.
* `snmp`: OIDs for CPU / memory / temperature of that vendor.

The driver takes the echo of a command off its output however the device drew
it: on one line, broken over several rows, or cut off around the cursor behind
a redrawn prompt. A log message in the middle of an echo (`unsolicited`) is
passed over.

An answer ends at the device's prompt, and the driver tells that prompt from
whatever else reads like one. It is **certain** when all three hold:

* the echo of the command is complete, or the output began with something else;
* the name in it is one this device has shown in a prompt before: the one it
  showed at login, and later the shortened form some consoles use in
  configuration mode;
* it was drawn like an earlier prompt: RouterOS moves the cursor
  (`\r\r\r\x1b[9999B`) before its prompt and not before a row of output, so a
  note or a log that holds the router's own prompt stays output. A console
  that sends nothing before its prompt (IOS) gives no such sign: there a row
  that begins with exactly the device's own prompt, and arrives cut in two
  right behind it, still ends the answer.

A certain prompt ends the answer at once. Any other that the pattern and the
name allow (redrawn in front of the command, a similar name, the new name after
a command that holds it) gets a moment to go on, 150 ms. If the device stays
quiet, **it is asked**, with an empty line: a real prompt comes once more, the
same and with nothing before it, and after anything else the rest of the answer
comes, however long the line had stopped. So a pause never cuts an answer
short, and never leaves the next command with the answer to the last one. A
device that shows nothing of what is typed pays the 150 ms and the empty line
for each command that prints nothing; no other pays anything. A line that
breaks while a device that shows commands has not shown this one is an error,
not an empty answer.

The empty line is typed only where something that reads like the device's
prompt stands. Should the device have been about to ask a question, it takes
the line for the answer: for RouterOS that is no, on IOS what the profile
answers to `[confirm]`.

A name can be anything a device lets itself be called. On RouterOS that is 64
characters with brackets, `>`, quotation marks and blanks among them, so a
name can hold a whole prompt (`a] > b`) or read like a question (`x [y/N]:`,
`password:`). Until a bracketed prompt is closed nothing in it is answered as
a question, a pager or a login prompt: neither a key nor the password is typed
into a name. A profile whose prompt names the user as well gives it the group
`user`; who signed in then tells where the user ends and the device begins
(`[noc@corp@core] >`). After a rename the new name is recognised as it was
typed or as the escapes in it read (`q\3Fx` is shown as `q?x`); one that the
command computes (`name=("a" . "b")`) is not, and that session ends in a
timeout.

Sources to consult for facts (commands, prompts, behaviours — not code to
copy): the vendor's command references as you know them; Netmiko's
per-platform session classes (`pip download netmiko --no-deps`, unzip, read
`netmiko/<vendor>/`; MIT) for paging/enable/config-mode/save behaviour;
NAPALM's getters (Apache-2.0) for which commands produce which facts; and
the ntc-templates index and raw captures at
`/home/user/.cache/vendor/ntc-templates` (Apache-2.0; ~1900 real device
outputs under `tests/<platform>/<command>/*.raw` with the expected parse in
the `.yml` beside each).

### What may be typed (`src/typed.rs`, `cli.typing`)

A console gets exactly the text somebody read, or nothing. `CliSession` types
every command through one function (`send_line`), and that function asks
`Platform::keys_for(command, config)` first:

* the answer is what to type: the command itself, or the command with its help
  key typed the way the platform takes it for a letter (`cli.typing.help_as`);
* or an `Untypable`: `{reason: key | tab | break | letter | hidden | help |
  command | long | banner, letter, row?, character, code, effect, instead?, length?}`,
  the letter counted from 1, a key shown as `^U`. `sentence(on)` says it to a
  person: what it is and where, what the console would make of it, and the way
  out. It never quotes the line, which may hold a secret.

`cli.typing.byte_escapes` is for a console whose quoted strings take a byte as
`\D9`: a letter it does not take is refused all the same, and offered as its
bytes (`instead`), which somebody then approves as they are typed and as the
device will show them. `Typing::written(line)` is the whole line with every
such letter written the way its refusal says, where that makes a line that can
be typed.

A sign that makes a command of a part of the line is `command`: in a change
the `cli.typing.separator` (NX-OS runs what follows a `;`, in a description
too), and everywhere the `cli.typing.evaluates` between double quotation marks
without a backslash before it (RouterOS runs `"$[/system reboot]"`) and the
`cli.typing.recalls` (a shell runs what `!?reboot?` finds in its history, in a
line that looks like a read). Of a banner the first line is a command line, so
there a separator counts; the lines after it are text. Whoever
approves a text does not expect it to run. Outside quotation marks a RouterOS
line is a command to whoever reads it, and stays one.

`configure` asks about **every** line before it enters configuration mode, so
a refusal (`DriverError::Untypable {index, problem}`; `AppError` code
`invalid`, the fields above as `details`) means that nothing was sent. A line
break is taken only inside a `banner`, in configuration mode, on `syntax:
ios`, of a kind `cli.typing.banners` names, and only when the banner's text ends where the command ends: earlier,
and the rest of it would run as commands; never, and the commands after it
would become its text. One that begins with the two characters `^C`, as a
device prints its own sign, has to end with both: some read them as one sign
and some read the `^` alone. What the word after `banner` is matters as much:
IOS takes `banner #Hi#` without a kind, and a console that does not know a kind
answers its first line with an error and runs the lines of the text. So a
banner whose kind the device type does not name is typed only when it is one
line whose text ends on it, whichever way it is read. `banner` cut short
(`bann motd #`), which a console completes, is not typed at all.

Not held to this: a password typed at the question for one (a line break
inside it is refused, its letters are not looked at, and the error does not
tell them), the keys a profile answers a pager with, and the terminal, which
is a person's own hands.

`Platform::compile` holds a profile's own commands to its own `cli.typing`.

The echo is recognised whichever way the console shows a help key typed as
text (`who?`, `who^V?`, `who\3F`), also behind a prompt it draws again. A line
that is still the beginning of the echo is not taken for the prompt (echoed a
letter at a time, `Desk#7` is `Desk#` for a moment), nor for a question or a
pager: a description that says `[confirm]` is not answered, because the answer
would be a key nobody approved.

On Junos a blank is a key as well, which completes the word before it. That is
turned off at login, by the first of the profile's `init` commands.

Not covered: what a shell or RouterOS makes of a line that is not finished (an
open quotation mark or a `\` at the end joins the next line), and
`exec-character-bits 8` in an IOS configuration, which is not followed: a
device told to take eight bits is still typed plain letters only, until its
owner says `characters: utf8` in a profile.

## 4. Tests: grounded in real output

A data-driven harness so that adding a profile's tests needs no Rust:

```
crates/nocturne-drivers/tests/profiles/<profile_id>/
  prompts.yml            # lines that MUST be recognised as exec / user / config prompts, and lines that MUST NOT
  errors.yml             # sample rejected-command outputs (exec and config) that MUST be detected, and clean outputs that MUST NOT
  policy.yml             # commands with the class they must get: read_only / change / disruptive / dangerous;
                         #   a profile with disruptive or dangerous patterns lists at least one command under each
  detect.yml             # banners / sysDescr / sysObjectID / probe outputs that must (or must not) select this profile
  captures/<case>/       # one directory per recorded device
    <command slug>.txt   #   raw output of each command the collectors run (real captures; note the source in SOURCE.md)
    <command slug>@<interface>.txt   #   the same of a command run for one radio (`per: row`)
    expect.yml           #   expected model data per kind (exact row count; listed fields must match exactly),
                         #   and `origin: recorded | documented | synthetic` (recorded unless stated)
  config/<case>.txt      # a real running-config: must survive clean_config idempotently, parse with the profile's syntax,
                         #   and `remediate(cfg, cfg)` must produce no commands
  session/<case>.yml     # optional scripted transcript for a full login → init → exec → config → save run through CliSession
```

One test function walks every directory and reports all failures with the
profile, file and field. Captures come from the ntc-templates corpus wherever
it has the command (copy the `.raw` verbatim and say which file it was in
`SOURCE.md`); where it has none, a capture may be written by hand **only**
from documented output formats, and must be marked `origin: synthetic` in
`expect.yml` (`synthetic: true` is the older spelling) — a profile whose
collectors are only covered by synthetic captures cannot be `maturity:
verified`. Expected values are derived by reading the raw output, not by
running the collector and pasting what it printed.

A capture says what it is, in `expect.yml`:

| `origin` | The files are | Counts as real device output |
|---|---|---|
| `recorded` (default) | printed by a device of the platform and recorded | yes |
| `documented` | a sample printed in the vendor's documentation, copied as it stands; `SOURCE.md` must give the page's address (`https://…`) | no |
| `synthetic` | written by hand, or printed by something that is not the platform (the simulator) | no |

Stating both `origin` and `synthetic` is refused. `count: 0` with no `rows`
is a complete expectation: the read must work and find nothing. A case that
expects the read to fail (`problems`) does not count as covering the kind.

Rules the harness enforces on top of the expectations
(`tests/harness_rules.rs` breaks each on purpose):

* `maturity: verified` needs, for every kind the profile collects and does
  **not** list under `unverified`, a `recorded` capture that passes.
* A kind listed under `unverified` needs at least one passing capture that
  collects it, of any origin.
* **A `recorded` capture that lists a kind still under `unverified` fails the
  profile** — whether or not its expectations pass — until the kind is taken
  off the list. A documented sample does not: it is what a listed kind is
  expected to be tested against. Neither does a recorded case that holds no
  output for the kind's commands (a device that refused the command): it has
  shown the parser nothing.

Also required: unit tests for the collector semantics (merge, optional steps,
partial failure, policy refusal, command de-duplication, undefined fields),
for detection (priority, probe ordering, rejected probes, re-binding), and
that `Registry::builtin()` loads the whole pack with zero errors.

## 5. `docs/profiles.md` (user-facing)

How to support a new device type without rebuilding Nocturne: the file
format field by field with a worked example built up in steps (generic →
prompts → paging → facts → interfaces), every parser with an example, the
expression language (filters and tests in `expr.rs`), how `extends` merges,
how to test a profile against pasted output, the maturity levels, where user
profiles live, and a checklist for contributing a profile. Write it for a
network engineer, not for a Rust developer. Every example in it must be a
real, loadable profile fragment — add a test that extracts the fenced `yaml`
blocks marked `# profile` and loads them.

## Constraints

* Work only in `crates/nocturne-drivers/` and `docs/profiles.md`. Add
  `nocturne-textfsm.workspace = true` to the crate's dependencies (the crate
  is finished: 1897/1897 upstream conformance).
* Existing public API stays source-compatible (the app crate uses `Registry`,
  `Platform`, `CliSession`, `Channel`, `Credentials`, `SessionOptions`,
  `hier::*`, `policy::*`, `model::*`); additions are fine.
* All 61 existing tests keep passing; `cargo clippy -p nocturne-drivers
  --all-targets -- -D warnings` clean; `cargo fmt -p nocturne-drivers`.
