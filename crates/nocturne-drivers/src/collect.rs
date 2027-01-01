//! Collecting structured data: run a profile's `collect:` steps and map what
//! the device prints onto the common [`model`](crate::model).
//!
//! A profile lists, per kind of data (`facts`, `interfaces`, `routes`, …), the
//! steps that produce it. [`Collector::collect`] runs them over anything that
//! can run a command — a live [`CliSession`], or [`Recorded`] output for
//! tests and "paste the output here" tools — and returns a [`Snapshot`].
//!
//! # What a step does
//!
//! 1. **Run** `command`. A command that several steps (of the same kind or of
//!    different kinds) use is run once per call.
//! 2. **Parse** the output with the step's `parser` into rows.
//!    A line a listing of items cannot place is quoted in a
//!    [`ProblemCode::Partial`] problem; the items around it are kept.
//! 3. **Filter**: keep a row only when `when` is truthy. With `each`, a list
//!    taken from the row, this and the next are done once for each `item` of
//!    it (`at` is its place): one line can be several VLANs, or a route with
//!    several next hops. A row `unread_if` is true of cannot mean what it
//!    seems to say: it is left out, and quoted like a line that could not be
//!    placed.
//! 4. **Map**: build a model row from `map` (model field → expression). The
//!    parsed row's fields are the variables, plus `row` (the whole parsed
//!    row) and `facts` (when facts were collected earlier in the same call —
//!    facts are always collected first) and the listings of `with`, by the
//!    value of one of their columns: `servers[server].interface`. TextFSM
//!    value names are available as written (`HARDWARE`) and lower-cased
//!    (`hardware`). A dotted field name fills a nested field
//!    (`counters.in_errors`, `extra.image`). A
//!    field whose expression gives nothing — undefined, none, an empty
//!    string or an empty list — is left out, never set to `""`. An empty
//!    `map` passes the parsed row through; fields the model does not have are
//!    dropped.
//!
//! # How steps combine
//!
//! Steps of a kind run in order; those that list a radio stack come first
//! ([below](self#radio-stacks)).
//!
//! * A step **without** `merge_on` creates rows: its rows are appended.
//! * A step **with** `merge_on: <field>` enriches rows: each of its rows is
//!   merged into the existing rows that have the same value in that field
//!   (interface names are compared the way [`ifname::same`] does), or in each
//!   of several (`id, parent`). It never creates rows, so a row that matches
//!   nothing is dropped, unless the step says `or_add`; of a row it must match
//!   (`must_match`) that is a problem, and named.
//! * Merging keeps what is already there: a field that is present and not
//!   empty is kept, a missing one is filled. Fields that are lists in the
//!   model (`ipv4`, `ipv6`, a VLAN's `interfaces`) collect the items of every
//!   step instead.
//! * `facts` and `health` are a single row: every row of every step is merged
//!   into it, first value wins. A step that could not add anything — every
//!   field it maps is already filled — is not run and reported as skipped.
//!
//! # Radio stacks
//!
//! Every step of `radio` and `radio_peers` reads one of the menus the platform
//! keeps radios in, its `stack` ([`radio`]).
//!
//! * A step that lists a stack may name the answers that say the device has no
//!   such menu (`absent`). The stack was read, then, and it is empty.
//! * A stack that could not be listed fails the kind, also when the step is
//!   `optional`: a table without it would say that the device has none of its
//!   radios. The other stacks are still listed, to say which of them can be.
//!   Nothing else is run: it would add to a table that is not stored, or list
//!   the same stack in another way, and be shown what the first one had asked
//!   to be left out.
//! * So does a stack that was listed and none of whose rows can be read into
//!   the model. Every item of a listing is such a row, also one `map` finds
//!   nothing in.
//! * A step that adds to rows adds to those of its own stack, and is not run
//!   where that stack gave none: the device may not know the menu.
//! * A `per: row` step runs its command once for each radio of its stack, with
//!   the radio's name in it, and for a thousand of them at most. A name that
//!   may not be put into the command is not sent; the radio stays in the table.
//!   A [`ProblemCode::Partial`] problem says which radios were not asked, and
//!   which gave nothing that the step reads (unless it is `optional`).
//! * Every stack is listed before anything else is asked, and a kind with such a
//!   step is collected after the others, because a radio that does not answer
//!   ends the session.
//!
//! # When things go wrong
//!
//! Nothing is invented and nothing fails silently:
//!
//! * A kind the profile has no steps for is [`ProblemCode::Unsupported`]. So
//!   is one none of whose listings this device has (`none_if`).
//! * A failing step with `optional: true` is recorded in
//!   [`Snapshot::steps`] and collection goes on.
//! * If a required step fails but the rows could still be created, the kind
//!   is kept and a [`ProblemCode::Partial`] problem says what is missing.
//! * If no row-creating step succeeded, the kind is `None` and
//!   [`ProblemCode::Failed`] quotes every step's error.
//! * A row that cannot be read into the model is dropped, and a field whose
//!   expression fails is left out; each is counted in a `Partial` problem
//!   that quotes the first error. A table none of whose rows could be read
//!   into the model is not a table with no rows: the kind is `None` and the
//!   problem is `Failed`.
//! * The collector only runs commands the platform's policy classifies as
//!   read-only. Anything else is a bug in the profile and fails the step
//!   without touching the device.
//! * Once the session is lost (timeout, disconnect), the remaining steps are
//!   not attempted.
//! * Problems and the errors of steps quote what the device printed. Whatever
//!   `config.secrets` finds in it is written `********` there.
//!
//! Interface names are canonicalised with [`ifname::long`] in every model
//! field that holds one of the device's own interfaces, so that `Gi1/0/1`
//! from a MAC table joins `GigabitEthernet1/0/1` from `show interfaces` —
//! unless the profile says `interface_names: verbatim`. A neighbour's
//! `remote_interface` belongs to another device, possibly of another
//! platform, and is kept as it was advertised; compare it with
//! [`ifname::same`].

use std::collections::{HashMap, VecDeque};
use std::ops::Range;
use std::sync::Arc;
use std::time::Instant;

use async_trait::async_trait;
use indexmap::IndexMap;
use regex::Regex;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::expr::{Context, Expressions, Shared};
use crate::ifname;
use crate::model::{
    AddressPool, ArpEntry, Facts, Health, Interface, InventoryItem, Kind, Lease, MacEntry,
    Neighbor, QosClass, Radio, RadioPeer, Route, Vlan,
};
use crate::parse::{self, Row};
use crate::policy::CommandClass;
use crate::profile::{CollectStep, FoundSecret, InterfaceNames, Parser, Platform, says_none};
use crate::radio;
use crate::session::{CliSession, DriverError};

/// Anything that can run one read-only command and return its cleaned output.
#[async_trait]
pub trait Runner: Send {
    async fn run(&mut self, command: &str) -> Result<String, DriverError>;
}

#[async_trait]
impl Runner for CliSession {
    /// Runs the command with [`CliSession::exec_verbatim`]. Output that matches one of
    /// the platform's error patterns becomes [`DriverError::Rejected`], whose
    /// error is the output from that line on: a listing that holds such a line
    /// in a comment goes on after it, and a refusal does not.
    async fn run(&mut self, command: &str) -> Result<String, DriverError> {
        let output = self.exec_verbatim(command).await?;
        match output.error {
            Some(error) => {
                let from = output
                    .output
                    .split_inclusive('\n')
                    .skip_while(|line| line.trim() != error);
                Err(DriverError::Rejected {
                    command: command.to_string(),
                    error: from.collect::<String>().trim().to_string(),
                })
            }
            None => Ok(output.output),
        }
    }
}

/// A [`Runner`] over recorded output, for tests and for "paste the output" tools.
///
/// A command without recorded output is rejected, the way a device rejects a
/// command it does not know.
#[derive(Clone, Debug, Default)]
pub struct Recorded {
    /// What each command prints, or the words it is refused with.
    outputs: IndexMap<String, Result<String, String>>,
    run: Vec<String>,
}

impl Recorded {
    pub fn new() -> Recorded {
        Recorded::default()
    }

    /// Record what `command` prints.
    pub fn with(mut self, command: &str, output: &str) -> Recorded {
        self.outputs
            .insert(command.trim().to_string(), Ok(output.to_string()));
        self
    }

    /// Record that the device refuses `command`, and what it says: the line
    /// [`Platform::find_error`] finds in an output, and what comes after it.
    pub fn refusing(mut self, command: &str, error: &str) -> Recorded {
        self.outputs
            .insert(command.trim().to_string(), Err(error.trim().to_string()));
        self
    }

    /// Every command asked for so far, in order, whether or not it had output.
    pub fn commands_run(&self) -> &[String] {
        &self.run
    }
}

#[async_trait]
impl Runner for Recorded {
    async fn run(&mut self, command: &str) -> Result<String, DriverError> {
        let command = command.trim();
        self.run.push(command.to_string());
        self.outputs
            .get(command)
            .cloned()
            .unwrap_or_else(|| Err("no output was recorded for this command".into()))
            .map_err(|error| DriverError::Rejected {
                command: command.to_string(),
                error,
            })
    }
}

/// The most characters of [`command_slug`]. A listing that names each property
/// it wants makes a name of three hundred, where no file may have more than
/// 255 and a whole path on Windows, unless it is told otherwise, 260.
const SLUG_LIMIT: usize = 80;

/// A command as a file name, the way recorded output is stored for
/// [`Recorded`] sessions and the profile tests: `show mac address-table` →
/// `show_mac_address-table`, `/ip route print terse without-paging` →
/// `ip_route_print_terse_without-paging`, `cat /proc/meminfo` →
/// `cat_proc_meminfo`. A long one is cut, and ends in `~` and a checksum of
/// the whole command: two listings may only differ in their last property.
pub fn command_slug(command: &str) -> String {
    let command = command.trim();
    let mut slug = String::with_capacity(command.len());
    for ch in command.chars() {
        if ch.is_ascii_alphanumeric() || matches!(ch, '.' | '+' | '-') {
            slug.push(ch);
        } else if !slug.ends_with('_') {
            slug.push('_');
        }
    }
    let slug = slug.trim_matches('_');
    if slug.len() <= SLUG_LIMIT {
        return slug.to_string();
    }
    // FNV-1a, by hand: files are called by it, so it must not change with the
    // release of a library.
    let sum = command.bytes().fold(0x811c_9dc5_u32, |sum, byte| {
        (sum ^ u32::from(byte)).wrapping_mul(0x0100_0193)
    });
    format!("{}~{sum:08x}", &slug[..SLUG_LIMIT - 9])
}

/// The name the output of a `per: row` step is recorded under for one
/// interface: the [`command_slug`] of the command as the profile writes it,
/// then `@` and the interface. `/interface wireless monitor {interface} once`
/// for `wlan1` → `interface_wireless_monitor_interface_once@wlan1`.
///
/// What cannot stand in a file name everywhere is written as its bytes
/// (`0/1` → `0%2F1`), so that the name still says which interface it was.
pub fn row_slug(command: &str, interface: &str) -> String {
    let mut name = command_slug(command);
    name.push('@');
    for byte in interface.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'+' | b'-' | b'_') {
            name.push(char::from(byte));
        } else {
            name.push_str(&format!("%{byte:02X}"));
        }
    }
    name
}

/// The command whose output is recorded under a name: [`command_slug`] and
/// [`row_slug`] read backwards, over the commands the platform's collectors
/// run. The error says why they never run one that is recorded like that.
pub fn recorded_command(platform: &Platform, name: &str) -> Result<String, String> {
    let (slug, interface) = match name.split_once('@') {
        Some((slug, interface)) => (slug, Some(interface)),
        None => (name, None),
    };
    let step = platform
        .profile
        .collect
        .values()
        .flatten()
        .find(|step| {
            step.per.is_some() == interface.is_some() && command_slug(&step.command) == slug
        })
        .ok_or("no collector of this profile runs a command with this file name");
    let step = match step {
        Ok(step) => step,
        Err(nobody) => {
            let mut lookups = platform.profile.collect.values().flatten();
            return lookups
                .find_map(|step| {
                    let mut commands = step.with.values().map(|lookup| lookup.command.trim());
                    commands.find(|command| interface.is_none() && command_slug(command) == slug)
                })
                .map(str::to_string)
                .ok_or(nobody.into());
        }
    };
    let Some(interface) = interface else {
        return Ok(step.command.trim().to_string());
    };
    let mut parts = interface.split('%');
    let mut bytes = parts.next().unwrap_or_default().as_bytes().to_vec();
    for part in parts {
        let byte = part
            .get(..2)
            .and_then(|code| u8::from_str_radix(code, 16).ok())
            .ok_or("`%` in a file name stands for a byte, in two hexadecimal digits")?;
        bytes.push(byte);
        bytes.extend_from_slice(&part.as_bytes()[2..]);
    }
    radio::row_command(platform, step, &String::from_utf8_lossy(&bytes))
        .map_err(|reason| format!("the collector never asks for this radio: {reason}"))
}

/// What happened to one step of a collection. A `per: row` step has one of
/// these for each row it was run for.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StepReport {
    pub kind: Kind,
    pub command: String,
    pub ok: bool,
    /// Rows this step contributed after `when` filtering.
    pub rows: usize,
    pub error: Option<String>,
    pub elapsed_ms: u64,
    /// An optional step that failed, or a step that was not run because it had
    /// nothing to add or because a radio stack could not be listed.
    pub skipped: bool,
}

/// What a collection produced.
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
    /// `Some(vec![])` is a device with no policy attached; `None` is a read
    /// that was not made or did not work.
    // Snapshots are stored (job results, the change pipeline's evidence), and
    // one written before this field existed must still be readable.
    #[serde(default)]
    pub qos: Option<Vec<QosClass>>,
    /// `Some(vec![])` is a device with no radio; `None` is a read that was
    /// not made or did not work.
    #[serde(default)]
    pub radio: Option<Vec<Radio>>,
    /// `Some(vec![])` is no peer registered on any radio.
    #[serde(default)]
    pub radio_peers: Option<Vec<RadioPeer>>,
    /// `Some(vec![])` is a DHCP server nobody has an address from, or none.
    #[serde(default)]
    pub leases: Option<Vec<Lease>>,
    #[serde(default)]
    pub address_pools: Option<Vec<AddressPool>>,
    pub problems: Vec<Problem>,
    pub steps: Vec<StepReport>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Problem {
    pub kind: Kind,
    pub code: ProblemCode,
    pub message: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProblemCode {
    /// The profile defines no steps for this kind, or the device says that it
    /// has no such list (`none_if`): nothing went wrong, and there is nothing
    /// to read.
    Unsupported,
    /// No step that creates rows succeeded, or one that lists a radio stack
    /// did not: nothing is stored.
    Failed,
    /// Some steps, rows or fields could not be collected or mapped.
    Partial,
}

impl Snapshot {
    /// Whether the kind was collected.
    pub fn has(&self, kind: Kind) -> bool {
        match kind {
            Kind::Facts => self.facts.is_some(),
            Kind::Interfaces => self.interfaces.is_some(),
            Kind::Neighbors => self.neighbors.is_some(),
            Kind::Vlans => self.vlans.is_some(),
            Kind::MacTable => self.mac_table.is_some(),
            Kind::Arp => self.arp.is_some(),
            Kind::Routes => self.routes.is_some(),
            Kind::Health => self.health.is_some(),
            Kind::Inventory => self.inventory.is_some(),
            Kind::Qos => self.qos.is_some(),
            Kind::Radio => self.radio.is_some(),
            Kind::RadioPeers => self.radio_peers.is_some(),
            Kind::Leases => self.leases.is_some(),
            Kind::AddressPools => self.address_pools.is_some(),
        }
    }

    /// The collected rows of one kind as JSON (single-row kinds give a one-element array).
    pub fn rows(&self, kind: Kind) -> Option<Vec<Value>> {
        fn one<T: Serialize>(row: &Option<T>) -> Option<Vec<Value>> {
            row.as_ref()
                .map(|row| vec![serde_json::to_value(row).unwrap_or(Value::Null)])
        }
        fn many<T: Serialize>(rows: &Option<Vec<T>>) -> Option<Vec<Value>> {
            rows.as_ref().map(|rows| {
                rows.iter()
                    .map(|row| serde_json::to_value(row).unwrap_or(Value::Null))
                    .collect()
            })
        }
        match kind {
            Kind::Facts => one(&self.facts),
            Kind::Interfaces => many(&self.interfaces),
            Kind::Neighbors => many(&self.neighbors),
            Kind::Vlans => many(&self.vlans),
            Kind::MacTable => many(&self.mac_table),
            Kind::Arp => many(&self.arp),
            Kind::Routes => many(&self.routes),
            Kind::Health => one(&self.health),
            Kind::Inventory => many(&self.inventory),
            Kind::Qos => many(&self.qos),
            Kind::Radio => many(&self.radio),
            Kind::RadioPeers => many(&self.radio_peers),
            Kind::Leases => many(&self.leases),
            Kind::AddressPools => many(&self.address_pools),
        }
    }

    /// The problems recorded for one kind.
    pub fn problems_for(&self, kind: Kind) -> impl Iterator<Item = &Problem> {
        self.problems
            .iter()
            .filter(move |problem| problem.kind == kind)
    }
}

/// Runs collection steps and maps their output. See the [module docs](self).
pub struct Collector {
    expressions: Arc<Expressions>,
}

/// One step's rows after parsing, filtering and mapping.
#[derive(Default)]
struct Mapped {
    rows: Vec<Row>,
    /// The item behind each of `rows` that an earlier list must have
    /// (`must_match`), as the device printed it, and `None` for any other.
    must_match: Vec<Option<String>>,
    /// How many field expressions failed, and the first failure.
    field_errors: usize,
    first_field_error: Option<String>,
    /// `when` was not true of a row.
    left_out: bool,
    /// Lines of the output that are part of no row: how many, and the first.
    unread: usize,
    first_unread: Option<String>,
    /// The device said that it has no such list (`none_if`), in these words.
    none: Option<String>,
}

/// The most radios a `per: row` step is run for in one collection. Each is a
/// command for the device, and how many there are is what the device says: a
/// controller lists hundreds, and one that lists a hundred thousand is wrong.
const RADIO_LIMIT: usize = 1_000;

/// One command to run for a kind.
struct Run<'a> {
    /// Which of the kind's steps it belongs to.
    index: usize,
    step: &'a CollectStep,
    command: String,
    /// The row it is run for, once a `per: row` step has been given its rows.
    row: Option<usize>,
}

impl Collector {
    /// `expressions` is normally [`Registry::expressions`](crate::profile::Registry::expressions).
    pub fn new(expressions: Arc<Expressions>) -> Collector {
        Collector { expressions }
    }

    /// Collect several kinds over one session. A command that appears in the
    /// steps of several kinds is run once. Facts are collected first, whatever
    /// their place in `kinds`, so that other kinds can refer to them, and a
    /// kind that asks one radio after another last.
    pub async fn collect(
        &self,
        runner: &mut dyn Runner,
        platform: &Platform,
        kinds: &[Kind],
    ) -> Snapshot {
        let mut order: Vec<Kind> = Vec::with_capacity(kinds.len());
        for kind in kinds {
            if !order.contains(kind) {
                order.push(*kind);
            }
        }
        // A radio that does not answer ends the session. That may cost what was
        // still to be asked about radios, and no table that one command reads.
        let asks_each = |kind: &Kind| {
            let mut steps = platform.profile.collect.get(kind).into_iter().flatten();
            steps.any(|step| step.per.is_some())
        };
        order.sort_by_key(|kind| (*kind != Kind::Facts, asks_each(kind)));

        let mut snapshot = Snapshot::default();
        let mut outputs = Outputs {
            runner,
            cache: HashMap::new(),
            lost: None,
        };
        let mut facts: Option<Value> = None;
        for kind in order {
            let Some((rows, stacks)) = self
                .collect_kind(&mut outputs, platform, kind, facts.as_ref(), &mut snapshot)
                .await
            else {
                continue;
            };
            store(&mut snapshot, kind, rows, &stacks, &|text| {
                outputs.secrets(platform).hide(text)
            });
            if kind == Kind::Facts {
                facts = snapshot
                    .facts
                    .as_ref()
                    .and_then(|facts| serde_json::to_value(facts).ok());
            }
        }
        // These messages quote what the device printed — the line no rule
        // could place, the value that did not fit — and they travel on into
        // job results and events. A device can print a line of any length, and
        // a passphrase in it.
        let mut secrets = None;
        let problems = snapshot.problems.iter_mut();
        for message in problems.map(|problem| &mut problem.message).chain(
            snapshot
                .steps
                .iter_mut()
                .filter_map(|step| step.error.as_mut()),
        ) {
            let secrets = secrets.get_or_insert_with(|| outputs.secrets(platform));
            *message = secrets.hide(message);
        }
        snapshot
    }

    /// Offline: parse and map one command's output with one step. Used by the
    /// profile editor's live preview and by the tests.
    ///
    /// The rows are what the step contributes before it is merged with other
    /// steps: model field → value, without interface-name canonicalisation
    /// (that depends on the kind the step belongs to). Unlike a collection,
    /// which leaves out a field whose expression fails, this reports the
    /// first such failure as an error, so that a preview shows it.
    pub fn map_output(
        &self,
        platform: &Platform,
        step: &CollectStep,
        output: &str,
    ) -> Result<Vec<Row>, String> {
        if let Some(lookup) = step.with.values().next() {
            return Err(format!(
                "this step also looks things up in `{}`, which the output of one command does not have",
                lookup.command.trim()
            ));
        }
        let result = self
            .read(platform, step, Ok(output.to_string()), None, &Row::new())
            .and_then(|mapped| match mapped.first_field_error {
                Some(error) => Err(error),
                None => Ok(mapped.rows),
            });
        result.map_err(|error| Secrets::of(platform, [output]).hide(&error))
    }

    /// What a step reads in the device's answer to its command.
    fn read(
        &self,
        platform: &Platform,
        step: &CollectStep,
        answer: Result<String, Failure>,
        facts: Option<&Value>,
        lookups: &Row,
    ) -> Result<Mapped, String> {
        let (said, outcome) = match answer {
            Ok(output) => {
                let outcome = self.map_rows(platform, step, &output, facts, lookups);
                (Some(output), outcome)
            }
            Err(failure) => (failure.refusal, Err(failure.message)),
        };
        // No row, or rows with nothing in them: some parsers make a row of any
        // text. Where the device says that it has no such stack, that was
        // read, and there is none.
        let nothing = outcome
            .as_ref()
            .map_or(true, |mapped| mapped.rows.iter().all(Row::is_empty));
        match said {
            Some(said) if nothing && radio::says_absent(step, &said) => Ok(Mapped::default()),
            Some(said) if nothing && says_none(&step.none_if, &step.command, &said) => Ok(Mapped {
                none: Some(said.trim().to_string()),
                ..Mapped::default()
            }),
            _ => outcome,
        }
    }

    fn map_rows(
        &self,
        platform: &Platform,
        step: &CollectStep,
        output: &str,
        facts: Option<&Value>,
        lookups: &Row,
    ) -> Result<Mapped, String> {
        let Parsed {
            rows: parsed,
            items,
            unread,
        } = parse_output(
            platform,
            &step.command,
            &step.parser,
            step.lists_stack().is_some(),
            output,
        )?;
        // TextFSM names its values in capitals; let expressions use either spelling.
        let lower_case_aliases = matches!(step.parser, Parser::Ntc(_) | Parser::Textfsm(_));
        let when = step
            .when
            .as_deref()
            .map(|condition| self.expressions.compile(condition))
            .transpose()
            .map_err(|err| format!("when: {err}"))?;
        let each = step
            .each
            .as_deref()
            .map(|list| self.expressions.compile(list))
            .transpose()
            .map_err(|err| format!("each: {err}"))?;
        let must_match = step
            .must_match
            .as_deref()
            .map(|condition| self.expressions.compile(condition))
            .transpose()
            .map_err(|err| format!("must_match: {err}"))?;
        let unread_if = step
            .unread_if
            .as_deref()
            .map(|condition| self.expressions.compile(condition))
            .transpose()
            .map_err(|err| format!("unread_if: {err}"))?;
        let lookups: Vec<(String, Shared)> = lookups
            .iter()
            .map(|(name, listing)| (name.clone(), Shared::new(listing)))
            .collect();
        let fields = step
            .map
            .iter()
            .map(|(field, expression)| {
                self.expressions
                    .compile(expression)
                    .map(|compiled| (field.as_str(), compiled))
                    .map_err(|err| format!("map.{field}: {err}"))
            })
            .collect::<Result<Vec<_>, String>>()?;

        let mut mapped = Mapped {
            rows: Vec::with_capacity(parsed.len()),
            unread: unread.len(),
            first_unread: unread.into_iter().next(),
            ..Mapped::default()
        };
        let mut said = items.into_iter();
        for (number, parsed_row) in parsed.into_iter().enumerate() {
            let at_row = |what: &str, err| format!("{what}: {err} (row {})", number + 1);
            let said = said.next().unwrap_or_default();
            let variables = variables(parsed_row, lower_case_aliases, facts);
            // Converted once: a line can stand for four thousand VLANs, and
            // a listing it looks things up in can be long.
            let whole = Context::new(&variables).with(lookups.iter().cloned());
            // Of a row that `when` keeps, and once: nothing in it is about one
            // item of `each`.
            let mut makes_no_sense = None;
            let list = match &each {
                Some(each) => each
                    .eval(&whole)
                    .map(meaningful)
                    .map_err(|err| at_row("each", err))?,
                None => None,
            };
            let contexts: Box<dyn Iterator<Item = Context>> = match list {
                None => Box::new(std::iter::once(whole)),
                Some(Value::Array(list)) => {
                    Box::new(list.into_iter().enumerate().map(move |(at, item)| {
                        whole.with([
                            ("item".to_string(), Shared::new(&item)),
                            ("at".to_string(), Shared::new(&at.into())),
                        ])
                    }))
                }
                Some(other) => return Err(at_row("each", format!("this is no list: {other}"))),
            };
            for context in contexts {
                if let Some(when) = &when
                    && !when.truthy(&context).map_err(|err| at_row("when", err))?
                {
                    mapped.left_out = true;
                    continue;
                }
                if let Some(condition) = &unread_if {
                    let first = makes_no_sense.is_none();
                    let truth = match makes_no_sense {
                        Some(truth) => truth,
                        None => condition
                            .truthy(&context)
                            .map_err(|err| at_row("unread_if", err))?,
                    };
                    makes_no_sense = Some(truth);
                    if truth {
                        mapped.left_out = true;
                        if first {
                            mapped.unread += 1;
                            mapped.first_unread.get_or_insert_with(|| said.clone());
                        }
                        continue;
                    }
                }
                let must = match &must_match {
                    Some(condition) => condition
                        .truthy(&context)
                        .map_err(|err| at_row("must_match", err))?,
                    None => false,
                };
                let mut row = Row::new();
                if fields.is_empty()
                    && let Value::Object(variables) = &variables
                {
                    let own = variables.iter().filter(|(name, value)| {
                        !matches!(name.as_str(), "row" | "facts") && !is_blank(value)
                    });
                    row.extend(own.map(|(name, value)| (name.clone(), value.clone())));
                }
                for (field, expression) in &fields {
                    match expression.eval(&context) {
                        Ok(value) => {
                            if let Some(value) = meaningful(value) {
                                set_path(&mut row, field, value);
                            }
                        }
                        Err(err) => {
                            mapped.field_errors += 1;
                            mapped.first_field_error.get_or_insert_with(|| {
                                format!("map.{field}: {err} (row {})", number + 1)
                            });
                        }
                    }
                }
                // What is listed is there, whether or not anything of it was
                // found: the model refuses such a row, and it is counted.
                if !row.is_empty() || step.lists_stack().is_some() {
                    mapped.rows.push(row);
                    mapped.must_match.push(must.then(|| said.clone()));
                }
            }
        }
        Ok(mapped)
    }

    /// Run the steps of one kind: its rows, and the radio stack each was
    /// listed in. `None` when the kind could not be collected (the reason is
    /// added to `snapshot.problems`).
    async fn collect_kind<'p>(
        &self,
        outputs: &mut Outputs<'_>,
        platform: &'p Platform,
        kind: Kind,
        facts: Option<&Value>,
        snapshot: &mut Snapshot,
    ) -> Option<(Vec<Row>, Vec<Option<&'p str>>)> {
        let steps = match platform.profile.collect.get(&kind) {
            Some(steps) if !steps.is_empty() => steps,
            _ => {
                snapshot.problems.push(Problem {
                    kind,
                    code: ProblemCode::Unsupported,
                    message: format!(
                        "the `{}` profile does not define how to collect {kind}",
                        platform.id()
                    ),
                });
                return None;
            }
        };
        let model = kind.empty_row();
        let names = Names::for_kind(kind, platform.profile.interface_names);
        let single = kind.is_single_row();

        let mut rows: Vec<Row> = Vec::new();
        // The radio stack each of them was listed in (`None` in other kinds):
        // what a step adds, it adds to the rows of its own.
        let mut stacks: Vec<Option<&str>> = Vec::new();
        // Whether a step that creates rows has succeeded.
        let mut created = false;
        let mut failures: Vec<String> = Vec::new();
        let mut required_failures: Vec<String> = Vec::new();
        let mut field_errors = 0;
        let mut first_field_error: Option<String> = None;
        // Steps that read rows and placed none of them.
        let mut unmerged: Vec<String> = Vec::new();
        // Rows that no earlier list has, and that one must have.
        let mut homeless: Vec<String> = Vec::new();
        // Steps that left lines of their output out of every row.
        let mut skipped_lines: Vec<String> = Vec::new();
        // What the device said to steps whose list it does not have, and
        // whether a step that creates rows got another answer.
        let mut none: Vec<String> = Vec::new();
        let mut lists = false;
        // Radio stacks that could not be listed.
        let mut unread: Vec<&str> = Vec::new();
        // Radios a `per: row` step is for and was not run for: name → why.
        let mut unasked: IndexMap<String, String> = IndexMap::new();

        let mut runs: Vec<Run> = steps
            .iter()
            .enumerate()
            .map(|(index, step)| Run {
                index,
                step,
                command: step.command.trim().to_string(),
                row: None,
            })
            .collect();
        // Every radio stack is listed before any radio is asked for more. A
        // radio that does not answer ends the session, and with it would go
        // the listings that were still to come, and so the whole table.
        runs.sort_by_key(|run| run.step.lists_stack().is_none());
        let mut runs = VecDeque::from(runs);
        while let Some(run) = runs.pop_front() {
            let Run { index, step, .. } = run;
            let command = run.command.as_str();
            let mut report = StepReport {
                kind,
                command: command.to_string(),
                ok: false,
                rows: 0,
                error: None,
                elapsed_ms: 0,
                skipped: false,
            };
            if single
                && !step.map.is_empty()
                && rows
                    .first()
                    .is_some_and(|row| step.map.keys().all(|field| has_path(row, field)))
            {
                report.ok = true;
                report.skipped = true;
                snapshot.steps.push(report);
                continue;
            }
            // Nothing will be stored once a stack could not be listed. What is
            // left to learn is whether the other stacks can be. The same one is
            // not asked in another way: a listing that asked for some
            // properties only, so as not to be sent the passphrase, would be
            // followed by one that asks for everything.
            if let Some(failed) = unread.first()
                && step
                    .lists_stack()
                    .is_none_or(|stack| unread.contains(&stack))
            {
                report.skipped = true;
                report.error = Some(format!("not run: the `{failed}` stack could not be read"));
                snapshot.steps.push(report);
                continue;
            }
            // Where its stack gave no rows a step has nothing to add to, and
            // the device may not know the menu it would ask.
            if step.stack.is_some()
                && step.lists_stack().is_none()
                && !stacks.contains(&step.stack.as_deref())
            {
                report.ok = true;
                report.skipped = true;
                snapshot.steps.push(report);
                continue;
            }
            if step.per.is_some() && run.row.is_none() {
                let (radios, count) = self.per_row(platform, step, &rows, &stacks, facts);
                if count > radios.len() {
                    snapshot.problems.push(Problem {
                        kind,
                        code: ProblemCode::Partial,
                        message: format!(
                            "`{command}` is run for no more than {RADIO_LIMIT} radios in one collection, and there are {count}: what it gives of the others is missing"
                        ),
                    });
                }
                if radios.is_empty() {
                    // Its `for` picks none of them.
                    report.ok = true;
                    report.skipped = true;
                    snapshot.steps.push(report);
                    continue;
                }
                let mut asked = Vec::with_capacity(radios.len());
                for (row, name, command) in radios {
                    match command {
                        Ok(command) => asked.push(Run {
                            index,
                            step,
                            command,
                            row: Some(row),
                        }),
                        Err(reason) => {
                            let mut report = report.clone();
                            report.error = Some(format!("not run for {name:?}: {reason}"));
                            snapshot.steps.push(report);
                            unasked.entry(name).or_insert(reason);
                        }
                    }
                }
                // Before the steps after this one, which may build on them.
                for run in asked.into_iter().rev() {
                    runs.push_front(run);
                }
                continue;
            }

            let started = Instant::now();
            let answer = outputs.get(platform, command).await;
            let outcome = match outputs.lookups(platform, step, &answer).await {
                Ok(lookups) => {
                    for (command, unread, first) in lookups.unread {
                        let first = outputs.quote(platform, &first);
                        let lines = plural(unread, "line");
                        let said = format!("`{command}`: {lines}, the first `{first}`");
                        // The listing of several steps is said once.
                        if !skipped_lines.contains(&said) {
                            skipped_lines.push(said);
                        }
                    }
                    self.read(platform, step, answer, facts, &lookups.listings)
                }
                Err(error) => Err(error),
            };
            report.elapsed_ms = started.elapsed().as_millis() as u64;
            match outcome {
                Ok(mut mapped) => {
                    if let Some(said) = mapped.none.take() {
                        none.push(format!("`{command}`: {said}"));
                    } else if step.merge_on.is_none() || step.or_add {
                        lists = true;
                    }
                    if let Some(first) = mapped.first_unread.take() {
                        skipped_lines.push(format!(
                            "`{command}`: {}, the first `{}`",
                            plural(mapped.unread, "line"),
                            outputs.quote(platform, &first)
                        ));
                    }
                    for row in &mut mapped.rows {
                        names.canonicalise(row);
                        if let Some(stack) = step.lists_stack()
                            && model.contains_key("stack")
                        {
                            row.insert("stack".into(), stack.into());
                        }
                    }
                    report.ok = true;
                    report.rows = if single {
                        let count = mapped.rows.len();
                        if rows.is_empty() && count > 0 {
                            rows.push(Row::new());
                        }
                        for row in mapped.rows {
                            fill(&mut rows[0], row, &model);
                        }
                        created = true;
                        count
                    } else if let Some(at) = run.row {
                        // Asked about this radio, so said of this radio. A
                        // step without a `map` passes on whatever was parsed,
                        // the words of a refusal among it.
                        let says = |row: &&Row| {
                            row.keys().any(|field| {
                                step.merge_on.as_ref() != Some(field) && model.contains_key(field)
                            })
                        };
                        let count = mapped.rows.iter().filter(says).count();
                        // It is there, so there was something to say of it.
                        if count == 0
                            && !step.optional
                            && !mapped.left_out
                            && mapped.field_errors == 0
                        {
                            // Often a refusal `cli.errors` does not know.
                            unmerged.push(match outputs.first_line(command) {
                                Some(line) => format!(
                                    "`{command}` printed nothing the step reads; it begins `{line}`"
                                ),
                                None => format!("`{command}` printed nothing"),
                            });
                        }
                        for row in mapped.rows {
                            fill(&mut rows[at], row, &model);
                        }
                        count
                    } else if let Some(key) = step.merge_on.as_deref() {
                        let keys = step.merge_keys();
                        let mut own: Vec<&mut Row> = rows
                            .iter_mut()
                            .zip(&stacks)
                            .filter(|(_, stack)| **stack == step.stack.as_deref())
                            .map(|(row, _)| row)
                            .collect();
                        let of = |row: &Row| -> String {
                            let keys: Vec<_> = keys.iter().map(|key| row.get(*key)).collect();
                            format!("{keys:?}")
                        };
                        // By their keys, because the rows of one key that match
                        // nothing are made one.
                        let must: HashMap<String, String> = mapped
                            .rows
                            .iter()
                            .zip(&mut mapped.must_match)
                            .rev()
                            .filter_map(|(row, said)| Some((of(row), said.take()?)))
                            .collect();
                        let Merged {
                            merged,
                            offered,
                            unmatched,
                        } = merge(&mut own, mapped.rows, &keys, &names, &model);
                        if step.or_add {
                            rows.extend(unmatched);
                            stacks.resize(rows.len(), step.stack.as_deref());
                            created = true;
                        } else if step.must_match.is_some() {
                            let strays: Vec<&Row> = unmatched
                                .iter()
                                .filter(|left| must.contains_key(&of(left)))
                                .collect();
                            if let Some(first) = strays.first() {
                                // Only a listing has items; of anything else,
                                // what was read of it.
                                let said = match must.get(&of(first)) {
                                    Some(said) if !said.is_empty() => said.clone(),
                                    _ => spoken(first),
                                };
                                homeless.push(format!(
                                    "`{command}`: {} under no `{key}` that was listed, the first `{}`",
                                    plural(strays.len(), "item"),
                                    outputs.quote(platform, &said)
                                ));
                            }
                        } else if merged == 0 && offered > 0 {
                            unmerged.push(format!(
                                "`{command}` read {} but none of them matched an existing row on `{key}`",
                                plural(offered, "row")
                            ));
                        }
                        if step.or_add { offered } else { merged }
                    } else {
                        let count = mapped.rows.len();
                        rows.extend(mapped.rows);
                        stacks.resize(rows.len(), step.lists_stack());
                        created = true;
                        count
                    };
                    if mapped.field_errors > 0 {
                        field_errors += mapped.field_errors;
                        first_field_error = first_field_error.or(mapped
                            .first_field_error
                            .map(|error| format!("collect.{kind}[{index}].{error}")));
                    }
                }
                Err(error) => {
                    let described = format!("`{command}`: {error}");
                    failures.push(described.clone());
                    if step.merge_on.is_none() || step.or_add {
                        lists = true;
                    }
                    if let Some(stack) = step.lists_stack() {
                        unread.push(stack);
                    } else if step.optional {
                        report.skipped = true;
                    } else {
                        required_failures.push(described);
                    }
                    report.error = Some(error);
                }
            }
            snapshot.steps.push(report);
        }

        // A table that lacks a stack nobody could read says that the device has
        // none of its radios, to whoever decides by it. `optional` or not, and
        // whatever the other stacks gave: the table stored before stays.
        if !unread.is_empty() {
            let (stacks, them, are) = if unread.len() == 1 {
                ("stack", "it", "it is")
            } else {
                ("stacks", "them", "they are")
            };
            snapshot.problems.push(Problem {
                kind,
                code: ProblemCode::Failed,
                message: format!(
                    "the radio {stacks} `{}` could not be read, so nothing was stored (a table without {them} would say that {are} empty): {}",
                    unread.join("`, `"),
                    failures.join("; ")
                ),
            });
            return None;
        }
        if !created {
            let message = if failures.is_empty() {
                // Only possible when every step has `merge_on`; profile validation rejects that.
                "none of the profile's steps creates rows (every step has `merge_on`)".to_string()
            } else {
                failures.join("; ")
            };
            snapshot.problems.push(Problem {
                kind,
                code: ProblemCode::Failed,
                message,
            });
            return None;
        }
        // Every list it might have been in is one the device does not know.
        // That is no table without rows: it is said, once and in its words.
        if !single && !lists && !none.is_empty() {
            snapshot.problems.push(Problem {
                kind,
                code: ProblemCode::Unsupported,
                message: format!("the device has no such list: {}", none.join("; ")),
            });
            return None;
        }
        if single && rows.first().is_none_or(Row::is_empty) {
            snapshot.problems.push(Problem {
                kind,
                code: ProblemCode::Failed,
                message: "the commands ran, but none of the fields the profile maps had a value in their output"
                    .into(),
            });
            return None;
        }
        // A step that enriches rows and matched none of them, or read nothing
        // of the radio it was run for, added nothing at all. The collection is
        // still good — this is `Partial`, not `Failed` — but it must not pass
        // for complete, because every field that step was there to fill is
        // missing and nothing else says so.
        if !unmerged.is_empty() {
            snapshot.problems.push(Problem {
                kind,
                code: ProblemCode::Partial,
                message: format!(
                    "{} added nothing: {}",
                    plural(unmerged.len(), "step"),
                    unmerged.join("; ")
                ),
            });
        }
        if !homeless.is_empty() {
            snapshot.problems.push(Problem {
                kind,
                code: ProblemCode::Partial,
                message: format!(
                    "what was read belongs to nothing that was listed, so it is missing: {}",
                    homeless.join("; ")
                ),
            });
        }
        if !skipped_lines.is_empty() {
            snapshot.problems.push(Problem {
                kind,
                code: ProblemCode::Partial,
                message: format!(
                    "not everything the device printed could be read, and what these lines say is missing: {}",
                    skipped_lines.join("; ")
                ),
            });
        }
        if !unasked.is_empty() {
            let reasons: Vec<String> = unasked
                .iter()
                .map(|(name, reason)| format!("{name:?}: {reason}"))
                .collect();
            snapshot.problems.push(Problem {
                kind,
                code: ProblemCode::Partial,
                message: format!(
                    "{} listed and not asked for more, so what only the radio's own command gives is missing: {}",
                    if unasked.len() == 1 {
                        "1 radio was".to_string()
                    } else {
                        format!("{} radios were", unasked.len())
                    },
                    reasons.join("; ")
                ),
            });
        }
        if !required_failures.is_empty() {
            snapshot.problems.push(Problem {
                kind,
                code: ProblemCode::Partial,
                message: format!(
                    "{} failed, so what {} would have added is missing: {}",
                    plural(required_failures.len(), "step"),
                    if required_failures.len() == 1 {
                        "it"
                    } else {
                        "they"
                    },
                    required_failures.join("; ")
                ),
            });
        }
        if let Some(first) = first_field_error {
            snapshot.problems.push(Problem {
                kind,
                code: ProblemCode::Partial,
                message: format!(
                    "{} could not be computed and {} left out; first: {first}",
                    plural(field_errors, "field value"),
                    if field_errors == 1 { "was" } else { "were" },
                ),
            });
        }
        Some((rows, stacks))
    }

    /// The radios a `per: row` step is for, by their place in `rows` and their
    /// name, each with the command to run for it or why none may be sent: the
    /// first [`RADIO_LIMIT`] of them, and how many there are.
    fn per_row(
        &self,
        platform: &Platform,
        step: &CollectStep,
        rows: &[Row],
        stacks: &[Option<&str>],
        facts: Option<&Value>,
    ) -> (Vec<(usize, String, Result<String, String>)>, usize) {
        let mut radios = Vec::new();
        let mut count = 0;
        for (at, (row, stack)) in rows.iter().zip(stacks).enumerate() {
            if *stack != step.stack.as_deref() {
                continue;
            }
            // Without a name there is nothing to ask for, and the row itself is
            // dropped, and counted, for the lack of it.
            let name = match row.get("interface") {
                Some(Value::String(name)) => name.clone(),
                Some(name) => name.to_string(),
                None => continue,
            };
            let chosen = step.only_for.as_deref().map_or(Ok(true), |condition| {
                let row = variables(row.clone(), false, facts);
                self.expressions.truthy(condition, &row)
            });
            if chosen == Ok(false) {
                continue;
            }
            count += 1;
            if count > RADIO_LIMIT {
                continue;
            }
            let command = match chosen {
                Ok(_) => radio::row_command(platform, step, &name),
                Err(err) => Err(format!("for: {err}")),
            };
            radios.push((at, name, command));
        }
        (radios, count)
    }
}

/// The most characters of a problem's message, or of a step's error, that
/// are kept.
const MESSAGE_LIMIT: usize = 2_000;

/// The most characters of a line that is quoted because nothing could read it.
const LINE_LIMIT: usize = 200;

/// The first `limit` characters of a text, or all of it.
fn beginning(text: &str, limit: usize) -> &str {
    text.char_indices()
        .nth(limit)
        .map_or(text, |(at, _)| &text[..at])
}

fn plural(count: usize, noun: &str) -> String {
    if count == 1 {
        format!("1 {noun}")
    } else {
        format!("{count} {noun}s")
    }
}

/// What stands in a message where a secret stood. Whatever hides secrets
/// further on takes it for one that is hidden already.
const MASK: &str = "********";

/// What a message must not repeat of a device's output.
///
/// `config.secrets` says how the device prints a secret, and a message quotes
/// the device in other ways too: a row that did not fit is quoted as JSON,
/// without the line it came from. So the patterns are asked about the output
/// itself, and what they find is taken out of the message wherever it stands.
/// Asked about the message they would find our own words: "the `key=value`
/// form" holds a RouterOS key.
struct Secrets {
    /// In the order of their text, each once.
    spelled: Vec<Spelled>,
}

/// One text to look for.
struct Spelled {
    said: String,
    /// How many bytes of it stay: the key a value stands behind.
    stays: usize,
    /// The place of the longest other one that this one begins with.
    begins_with: Option<usize>,
    /// The place of a shorter one it begins with, further off: a device can
    /// print `a`, `aa`, `aaa` and so on, and not every one is looked at.
    skips_to: Option<usize>,
}

impl Secrets {
    fn of<'t>(platform: &Platform, outputs: impl IntoIterator<Item = &'t str>) -> Secrets {
        let commands: Vec<&str> = platform
            .profile
            .collect
            .values()
            .flatten()
            .flat_map(|step| {
                let others = step.with.values().map(|lookup| lookup.command.as_str());
                std::iter::once(step.command.as_str()).chain(others)
            })
            .collect();
        let mut spelled: Vec<(String, usize)> = Vec::new();
        let found = outputs
            .into_iter()
            .flat_map(|output| platform.secrets_in(output))
            // `\S+` takes along what the device writes after a value
            // (`"…";`, `…,`), and a message may quote the value alone.
            .flat_map(|found| {
                let value = found.value.trim_end_matches(['"', ';', ',']);
                let more = found.value.len() - value.len();
                let alone = FoundSecret {
                    said: &found.said[..found.said.len() - more],
                    value,
                };
                let differs = more > 0 && !value.is_empty();
                [Some(found), differs.then_some(alone)]
            })
            .flatten();
        for found in found {
            let key = &found.said[..found.said.len() - found.value.len()];
            // A pattern may find a value that has no key in front.
            if !key.trim().is_empty() {
                let keys = spellings(key).into_iter();
                spelled.extend(
                    spellings(found.said)
                        .into_iter()
                        .zip(keys)
                        .map(|(said, key)| {
                            let stays = if said.starts_with(&key) { key.len() } else { 0 };
                            (said, stays)
                        }),
                );
            }
            // A device wraps a long line and a parser joins it again, so a
            // value that runs over two lines is looked for as its two parts.
            for part in found.value.lines().map(str::trim) {
                // Away from its key, a very short value or number may be any
                // word of a message; and in place of a word of the command
                // (`/interface wireless print`), the mask would tell what is
                // hidden.
                let tells = |value: &String| {
                    let number = value.bytes().all(|byte| byte.is_ascii_digit());
                    value.chars().count() >= if number { 6 } else { 4 }
                        && !commands
                            .iter()
                            .any(|command| command.contains(value.as_str()))
                };
                let values = spellings(part).into_iter().filter(tells);
                spelled.extend(values.map(|value| (value, 0)));
            }
        }
        for (said, _) in &mut spelled {
            // No message shows more of it.
            said.truncate(beginning(said, MESSAGE_LIMIT).len());
        }
        spelled.sort();
        // The first of two has less that stays.
        spelled.dedup_by(|next, last| next.0 == last.0);
        let mut places = Vec::with_capacity(spelled.len());
        let mut open: Vec<usize> = Vec::new();
        for (at, (said, _)) in spelled.iter().enumerate() {
            while open
                .last()
                .is_some_and(|last| !said.starts_with(&spelled[*last].0))
            {
                open.pop();
            }
            // As many of them as their number without its lowest bit: with these
            // two ways to go back, a few dozen steps cross the longest row.
            let far = open.len() & open.len().wrapping_sub(1);
            places.push((open.last().copied(), open.get(far).copied()));
            open.push(at);
        }
        let spelled = spelled
            .into_iter()
            .zip(places)
            .map(|((said, stays), (begins_with, skips_to))| Spelled {
                said,
                stays,
                begins_with,
                skips_to,
            })
            .collect();
        Secrets { spelled }
    }

    /// The message as it is passed on: [`MASK`] where a secret stood, and the
    /// first [`MESSAGE_LIMIT`] characters, with a note of how many are left
    /// out.
    ///
    /// The secrets are looked for before the cut: with half of it gone, one
    /// would not be known for what it is. But no further than one that begins
    /// before the cut can reach, and not one after the other: a device can print
    /// a hundred thousand of them, a line of many megabytes, and a refusal for
    /// each of a thousand radios.
    fn hide(&self, message: &str) -> String {
        let cut = beginning(message, MESSAGE_LIMIT).len();
        let reach = beginning(message, 2 * MESSAGE_LIMIT);
        let mut secret: Vec<Range<usize>> = Vec::new();
        for (at, _) in reach.char_indices().take_while(|(at, _)| *at < cut) {
            let rest = &reach[at..];
            // Whatever the rest of the message begins with sorts before it, and
            // the last one that does so begins with all the others: the longest
            // is that one, or what it begins with.
            let before = self.spelled.partition_point(|one| *one.said <= *rest);
            let mut next = before.checked_sub(1);
            // How far that one and the message are alike, once for all it begins
            // with.
            let alike = next.map_or(0, |place| {
                let said = self.spelled[place].said.bytes();
                said.zip(rest.bytes()).take_while(|(a, b)| a == b).count()
            });
            while let Some(one) = next.map(|place| &self.spelled[place]) {
                if one.said.len() > alike {
                    next = one
                        .skips_to
                        .filter(|far| self.spelled[*far].said.len() > alike)
                        .or(one.begins_with);
                    continue;
                }
                next = one.begins_with;
                let range = at + one.stays..at + one.said.len();
                if range.start < range.end.min(cut)
                    && secret
                        .last()
                        .is_none_or(|last| range.start < last.start || last.end < range.end)
                {
                    secret.push(range);
                }
                // Each further one is shorter: it only matters where it leaves
                // less of the key.
                if one.stays == 0 {
                    break;
                }
            }
        }
        secret.sort_by_key(|at| at.start);
        let mut shown = String::with_capacity(cut);
        let mut from = 0;
        for at in secret {
            if from <= at.start {
                shown.push_str(&message[from..at.start]);
                shown.push_str(MASK);
            }
            from = from.max(at.end);
        }
        if from < cut {
            shown.push_str(&message[from..cut]);
        }
        // A mask can be longer than what stood there.
        let kept = beginning(&shown, MESSAGE_LIMIT).len();
        let left_out = message[cut..].chars().count() + shown[kept..].chars().count();
        shown.truncate(kept);
        if left_out > 0 {
            shown.push_str(&format!("… ({left_out} more characters)"));
        }
        shown
    }
}

/// How a message may spell a piece of a device's text: as it was printed, or
/// with its escapes read (`\"` is `"` in a field), and either inside JSON.
fn spellings(text: &str) -> [String; 4] {
    let mut read = String::with_capacity(text.len());
    let mut escaped = false;
    for ch in text.chars() {
        escaped = ch == '\\' && !escaped;
        if !escaped {
            read.push(ch);
        }
    }
    let quoted = |text: &str| {
        let json = Value::from(text).to_string();
        json[1..json.len() - 1].to_string()
    };
    [text.to_string(), quoted(text), quoted(&read), read]
}

/// Why a command gave nothing to read.
#[derive(Clone)]
struct Failure {
    message: String,
    /// The line the device refused the command with and all it said after it,
    /// where it did.
    refusal: Option<String>,
}

impl From<String> for Failure {
    fn from(message: String) -> Failure {
        Failure {
            message,
            refusal: None,
        }
    }
}

/// What a step looks things up in.
#[derive(Default)]
struct Lookups {
    /// By the name the step knows it by, its rows by the value they are found by.
    listings: Row,
    /// A command of which not every line could be read, how many, and the first.
    unread: Vec<(String, usize, String)>,
}

/// Runs each command once and remembers what it printed.
struct Outputs<'a> {
    runner: &'a mut dyn Runner,
    cache: HashMap<String, Result<String, Failure>>,
    /// The command during which the session was lost, once that has happened.
    lost: Option<String>,
}

impl Outputs<'_> {
    /// What must not be repeated of everything the device has printed so far.
    fn secrets(&self, platform: &Platform) -> Secrets {
        let printed = self.cache.values().filter_map(|seen| match seen {
            Ok(output) => Some(output.as_str()),
            Err(failure) => failure.refusal.as_deref(),
        });
        Secrets::of(platform, printed)
    }

    /// A line of the device for a message: without its secrets, which would no
    /// longer be known for what they are once the line is cut.
    fn quote(&self, platform: &Platform, line: &str) -> String {
        let line = self.secrets(platform).hide(line);
        beginning(&line, LINE_LIMIT).to_string()
    }

    /// The first line with something on it that a command printed.
    fn first_line(&self, command: &str) -> Option<&str> {
        let output = self.cache.get(command)?.as_ref().ok()?;
        output.lines().map(str::trim).find(|line| !line.is_empty())
    }

    /// The listings a step looks things up in, by the name it knows them by:
    /// each a map of rows by their `by` field, the first of two that have the
    /// same. Not asked for where there is nothing to look up for.
    async fn lookups(
        &mut self,
        platform: &Platform,
        step: &CollectStep,
        answer: &Result<String, Failure>,
    ) -> Result<Lookups, String> {
        let mut lookups = Lookups::default();
        if answer
            .as_ref()
            .map_or(true, |output| output.trim().is_empty())
        {
            return Ok(lookups);
        }
        for (name, lookup) in &step.with {
            let command = lookup.command.trim();
            let described = |error: String| format!("`{command}`, which it needs: {error}");
            let mut listing = Row::new();
            let answer = self.get(platform, command).await;
            let said = match &answer {
                Ok(output) => Some(output.as_str()),
                Err(failure) => failure.refusal.as_deref(),
            };
            if said.is_some_and(|said| says_none(&lookup.none_if, command, said)) {
                lookups
                    .listings
                    .insert(name.clone(), Value::Object(listing));
                continue;
            }
            let output = answer.map_err(|failure| described(failure.message))?;
            let parsed = parse_output(platform, command, &lookup.parser, false, &output)
                .map_err(described)?;
            // What is looked up in it would not be there, and whoever asks
            // cannot tell that from a device that does not have it.
            if let Some(first) = parsed.unread.first() {
                if parsed.rows.is_empty() {
                    let first = self.quote(platform, first);
                    return Err(described(format!("this is no listing: `{first}`")));
                }
                let unread = (command.to_string(), parsed.unread.len(), first.clone());
                lookups.unread.push(unread);
            }
            for row in parsed.rows {
                if let Some(key) = row.get(&lookup.by).map(key_text) {
                    listing.entry(key).or_insert(Value::Object(row));
                }
            }
            lookups
                .listings
                .insert(name.clone(), Value::Object(listing));
        }
        Ok(lookups)
    }

    async fn get(&mut self, platform: &Platform, command: &str) -> Result<String, Failure> {
        let verdict = platform.policy.classify(command);
        if verdict.class != CommandClass::ReadOnly {
            // The disruptive and dangerous lists are tested before the
            // read-only one, so widening `policy.read_only` cannot help there.
            let fix = match verdict.class {
                CommandClass::Disruptive => {
                    "a command on its `policy.disruptive` list is never collected, so use another command"
                }
                CommandClass::Dangerous => {
                    "a command on its `policy.dangerous` list is never collected, so use another command"
                }
                CommandClass::ReadOnly | CommandClass::Change => {
                    "fix the command or the profile's `policy.read_only` list"
                }
            };
            return Err(format!(
                "not run: collectors only run read-only commands, and {}. This is a mistake in the `{}` profile: {fix}",
                verdict.reason,
                platform.id()
            )
            .into());
        }
        if let Some(cached) = self.cache.get(command) {
            return cached.clone();
        }
        if let Some(lost) = &self.lost {
            return Err(format!("not run: the session was lost while running `{lost}`").into());
        }
        let result = match self.runner.run(command).await {
            Ok(output) => Ok(output),
            Err(err) => {
                if matches!(
                    err,
                    DriverError::Timeout { .. }
                        | DriverError::Closed { .. }
                        | DriverError::Channel(_)
                ) {
                    self.lost = Some(command.to_string());
                }
                Err(match err {
                    DriverError::Rejected { error, .. } => Failure {
                        message: format!(
                            "the device rejected the command: {}",
                            error.lines().next().unwrap_or_default()
                        ),
                        refusal: Some(error),
                    },
                    other => other.to_string().into(),
                })
            }
        };
        self.cache.insert(command.to_string(), result.clone());
        result
    }
}

/// What a parser makes of the output of a command.
#[derive(Default)]
struct Parsed {
    rows: Vec<Row>,
    /// Each of the rows as the device printed it, from a parser that can say.
    items: Vec<String>,
    /// The lines it could place in none of them.
    unread: Vec<String>,
}

/// Read what a command printed. `lists_radios`: no rows mean that there is no
/// radio.
fn parse_output(
    platform: &Platform,
    command: &str,
    parser: &Parser,
    lists_radios: bool,
    output: &str,
) -> Result<Parsed, String> {
    let rows = match parser {
        Parser::Ntc(name) => parse::parse_ntc(
            platform.profile.ntc_platform.as_deref(),
            command.trim(),
            name,
            output,
        ),
        Parser::Textfsm(template) => parse::parse_textfsm(template, output),
        Parser::Regex(pattern) => Regex::new(pattern)
            .map(|pattern| parse::parse_regex(&pattern, output))
            .map_err(|err| format!("invalid regular expression: {err}")),
        Parser::Kv => {
            let listing = parse::read_kv(output);
            if !listing.rows.is_empty() {
                return Ok(Parsed {
                    rows: listing.rows,
                    items: listing.items,
                    unread: listing.unread,
                });
            }
            // No rows from a listing that does list something: it is printed
            // in a form this parser does not read (a table). That is a read
            // that failed, and it must not pass for "the device has none".
            if let Some(line) = parse::kv_unread_item(output) {
                return Err(format!(
                    "the listing has items, but not in the `key=value` form this parser reads (is it printed as a table?); first: {line}"
                ));
            }
            // Nor may an answer nobody has declared, where an empty listing
            // means that the device has no radio.
            match parse::kv_other_text(output) {
                Some(line) if lists_radios => Err(format!(
                    "the device answered something that is neither a listing nor one of the step's `absent` answers: {line}"
                )),
                _ => {
                    return Ok(Parsed {
                        unread: listing.unread,
                        ..Parsed::default()
                    });
                }
            }
        }
        Parser::Colon => Ok(parse::parse_colon(output)),
        Parser::Json(path) => parse::parse_json(output, path),
        Parser::Raw => Ok(parse::parse_raw(output)),
    };
    rows.map(|rows| Parsed {
        rows,
        ..Parsed::default()
    })
}

/// The variables a step's expressions see for one parsed row.
fn variables(parsed: Row, lower_case_aliases: bool, facts: Option<&Value>) -> Value {
    let mut variables = Row::with_capacity(parsed.len() + 2);
    for (name, value) in &parsed {
        if lower_case_aliases {
            let lower = name.to_ascii_lowercase();
            if lower != *name && !parsed.contains_key(&lower) {
                variables.insert(lower, value.clone());
            }
        }
        variables.insert(name.clone(), value.clone());
    }
    if let Some(facts) = facts {
        variables.insert("facts".into(), facts.clone());
    }
    variables.insert("row".into(), Value::Object(parsed));
    Value::Object(variables)
}

/// Nothing worth storing: null, an empty or blank string, an empty list or map.
fn is_blank(value: &Value) -> bool {
    match value {
        Value::Null => true,
        Value::String(text) => text.trim().is_empty(),
        Value::Array(items) => items.iter().all(is_blank),
        Value::Object(map) => map.is_empty(),
        Value::Bool(_) | Value::Number(_) => false,
    }
}

/// The value without its blank parts, or `None` when nothing is left.
fn meaningful(value: Value) -> Option<Value> {
    match value {
        Value::Array(items) => {
            let items: Vec<Value> = items.into_iter().filter(|item| !is_blank(item)).collect();
            (!items.is_empty()).then_some(Value::Array(items))
        }
        Value::Object(map) => {
            let map: Row = map
                .into_iter()
                .filter_map(|(key, value)| meaningful(value).map(|value| (key, value)))
                .collect();
            (!map.is_empty()).then_some(Value::Object(map))
        }
        other => (!is_blank(&other)).then_some(other),
    }
}

/// Set `counters.in_errors`-style paths, creating the objects on the way.
fn set_path(row: &mut Row, path: &str, value: Value) {
    match path.split_once('.') {
        None => {
            row.insert(path.to_string(), value);
        }
        Some((head, rest)) => {
            let slot = row
                .entry(head.to_string())
                .or_insert_with(|| Value::Object(Row::new()));
            if !slot.is_object() {
                *slot = Value::Object(Row::new());
            }
            if let Value::Object(inner) = slot {
                set_path(inner, rest, value);
            }
        }
    }
}

/// Whether the row already has a non-blank value at the (possibly dotted) path.
fn has_path(row: &Row, path: &str) -> bool {
    let (head, rest) = match path.split_once('.') {
        Some((head, rest)) => (head, Some(rest)),
        None => (path, None),
    };
    match (row.get(head), rest) {
        (Some(Value::Object(inner)), Some(rest)) => has_path(inner, rest),
        (Some(value), None) => !is_blank(value),
        _ => false,
    }
}

/// A value as the text two rows are matched on.
fn key_text(value: &Value) -> String {
    match value {
        Value::String(text) => text.trim().to_string(),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

/// Merge `new` into `existing`: what is there stays, what is missing is
/// filled, lists (per the model) collect the items of both.
fn fill(existing: &mut Row, new: Row, model: &Row) {
    for (field, value) in new {
        let is_list = matches!(model.get(&field), Some(Value::Array(_)));
        match existing.get_mut(&field) {
            // A list that may be unread is null in the model's empty row; that
            // it is one is seen by what is in it.
            Some(current) if is_list || (current.is_array() && value.is_array()) => {
                extend_list(current, value);
            }
            Some(Value::Object(current)) => {
                if let Value::Object(incoming) = value {
                    let nested = match model.get(&field) {
                        Some(Value::Object(nested)) => nested.clone(),
                        _ => Row::new(),
                    };
                    fill(current, incoming, &nested);
                }
            }
            Some(current) if !is_blank(current) => {}
            _ => {
                existing.insert(field, value);
            }
        }
    }
}

fn extend_list(current: &mut Value, incoming: Value) {
    if !current.is_array() {
        let single = std::mem::take(current);
        *current = Value::Array(if is_blank(&single) {
            Vec::new()
        } else {
            vec![single]
        });
    }
    let Value::Array(items) = current else { return };
    let incoming = match incoming {
        Value::Array(incoming) => incoming,
        other => vec![other],
    };
    for item in incoming {
        if !is_blank(&item) && !items.iter().any(|known| key_text(known) == key_text(&item)) {
            items.push(item);
        }
    }
}

/// What a row says, in the order its step says it: `v,lan=5, 10.50.0.1/24`.
fn spoken(row: &Row) -> String {
    let words: Vec<String> = row
        .values()
        .flat_map(|value| match value {
            Value::Array(items) => items.clone(),
            other => vec![other.clone()],
        })
        .filter(|value| !is_blank(value))
        .map(|value| match value {
            Value::String(text) => text,
            other => other.to_string(),
        })
        .collect();
    words.join(", ")
}

/// What [`merge`] did with the rows it was given.
struct Merged {
    /// How many found a row to go into.
    merged: usize,
    /// How many there were. The number that matters when the first is zero: a
    /// step whose rows match nothing would otherwise look fine for months
    /// while it contributes nothing.
    offered: usize,
    /// Those that found none, with the rows of the same key made one.
    unmatched: Vec<Row>,
}

/// Merge each of `new` into the rows that have the same values in `keys`.
///
/// Usually one row carries a key, and every new row with that key goes into
/// it (several addresses for one interface). When the key occurs several
/// times on both sides and equally often — the same listing parsed twice —
/// the rows are paired in order instead, so that each keeps its own values.
fn merge(
    rows: &mut [&mut Row],
    new: Vec<Row>,
    keys: &[&str],
    names: &Names,
    model: &Row,
) -> Merged {
    // `None` for a row that lacks one of them: it is like no other.
    let key_of = |row: &Row| -> Option<Vec<String>> {
        keys.iter()
            .map(|key| {
                row.get(*key)
                    .filter(|value| !is_blank(value))
                    .map(|value| names.match_key(key, value))
            })
            .collect()
    };
    let mut targets: HashMap<Vec<String>, Vec<usize>> = HashMap::new();
    for (position, row) in rows.iter().enumerate() {
        if let Some(key) = key_of(row) {
            targets.entry(key).or_default().push(position);
        }
    }
    let offered = new.len();
    let mut incoming: IndexMap<Vec<String>, Vec<Row>> = IndexMap::new();
    let mut unmatched = Vec::new();
    for row in new {
        match key_of(&row) {
            Some(key) => incoming.entry(key).or_default().push(row),
            None => unmatched.push(row),
        }
    }
    let mut merged = 0;
    for (key, group) in incoming {
        let Some(positions) = targets.get(&key) else {
            let mut group = group.into_iter();
            if let Some(mut first) = group.next() {
                for row in group {
                    fill(&mut first, row, model);
                }
                unmatched.push(first);
            }
            continue;
        };
        merged += group.len();
        if group.len() == positions.len() {
            for (position, row) in positions.iter().zip(group) {
                fill(rows[*position], row, model);
            }
        } else {
            for row in group {
                for position in positions {
                    fill(rows[*position], row.clone(), model);
                }
            }
        }
    }
    Merged {
        merged,
        offered,
        unmatched,
    }
}

/// How interface names are treated for one kind of row.
struct Names {
    fields: &'static [&'static str],
    canonical: bool,
}

impl Names {
    fn for_kind(kind: Kind, style: InterfaceNames) -> Names {
        Names {
            fields: kind.interface_fields(),
            canonical: style == InterfaceNames::Cisco,
        }
    }

    /// Rewrite every interface name in the row to its long form.
    fn canonicalise(&self, row: &mut Row) {
        if !self.canonical {
            return;
        }
        for field in self.fields {
            match row.get_mut(*field) {
                Some(Value::String(name)) => *name = ifname::long(name),
                Some(Value::Array(items)) => {
                    for item in items {
                        if let Value::String(name) = item {
                            *name = ifname::long(name);
                        }
                    }
                }
                _ => {}
            }
        }
    }

    /// The text rows are matched on: equal exactly when [`ifname::same`]
    /// holds for interface names, plain equality for everything else.
    fn match_key(&self, field: &str, value: &Value) -> String {
        let text = key_text(value);
        if self.canonical && self.fields.contains(&field) {
            ifname::long(&text).to_ascii_lowercase()
        } else {
            text
        }
    }
}

/// Read rows into the model and put them in the snapshot. Rows that do not
/// fit are dropped and counted in one `Partial` problem; when none of them
/// fits, or none of those of one radio stack (`stacks` has each row's), the
/// kind is `None` and the problem is `Failed`. `hide` takes the secrets out of
/// the row the problem quotes.
fn store(
    snapshot: &mut Snapshot,
    kind: Kind,
    rows: Vec<Row>,
    stacks: &[Option<&str>],
    hide: &dyn Fn(&str) -> String,
) {
    /// What became of the rows of one radio stack, or of all of them where
    /// there are no stacks.
    #[derive(Default)]
    struct Judged {
        rows: usize,
        dropped: usize,
        /// Why the first of those was.
        first: String,
    }
    fn typed<'s, T: DeserializeOwned>(
        rows: Vec<Row>,
        stacks: &[Option<&'s str>],
        model: &Row,
        hide: &dyn Fn(&str) -> String,
    ) -> (Vec<T>, IndexMap<Option<&'s str>, Judged>) {
        let mut out = Vec::with_capacity(rows.len());
        let mut judged: IndexMap<Option<&str>, Judged> = IndexMap::new();
        for (at, mut row) in rows.into_iter().enumerate() {
            let judged = judged.entry(stacks.get(at).copied().flatten()).or_default();
            judged.rows += 1;
            stringify_free_form(&mut row, model);
            // Only the model's own fields can be why a row does not fit, so
            // only they are quoted. A row passed through whole (an empty
            // `map`) carries every key the device printed, and a radio's
            // listing prints its passphrase.
            let shown = Value::Object(
                row.iter()
                    .filter(|(field, _)| model.contains_key(*field))
                    .map(|(field, value)| (field.clone(), value.clone()))
                    .collect(),
            )
            .to_string();
            match serde_json::from_value::<T>(Value::Object(row)) {
                Ok(item) => out.push(item),
                Err(err) => {
                    judged.dropped += 1;
                    if judged.dropped == 1 {
                        // Before the cut: half a secret is not found any more.
                        let shown: String = hide(&shown).chars().take(300).collect();
                        judged.first = format!("{err} in {shown}");
                    }
                }
            }
        }
        (out, judged)
    }

    let model = kind.empty_row();
    // Rows were read and not one of them could be understood: that is not a
    // device with none, and storing an empty table would say it is (a radio
    // whose every row lacks its role would vanish from the reach walk). Nor is
    // it when the rows of another stack could be.
    macro_rules! many {
        ($field:ident) => {{
            let (items, judged) = typed(rows, stacks, &model, hide);
            snapshot.$field = judged
                .values()
                .all(|judged| judged.dropped < judged.rows)
                .then_some(items);
            judged
        }};
    }
    macro_rules! one {
        ($field:ident) => {{
            let (mut items, judged) = typed(rows, stacks, &model, hide);
            snapshot.$field = items.pop();
            judged
        }};
    }
    let judged = match kind {
        Kind::Facts => one!(facts),
        Kind::Health => one!(health),
        Kind::Interfaces => many!(interfaces),
        Kind::Neighbors => many!(neighbors),
        Kind::Vlans => many!(vlans),
        Kind::MacTable => many!(mac_table),
        Kind::Arp => many!(arp),
        Kind::Routes => many!(routes),
        Kind::Inventory => many!(inventory),
        Kind::Qos => many!(qos),
        Kind::Radio => many!(radio),
        Kind::RadioPeers => many!(radio_peers),
        Kind::Leases => many!(leases),
        Kind::AddressPools => many!(address_pools),
    };
    let lost = judged
        .iter()
        .find(|(_, judged)| judged.dropped == judged.rows);
    let Some((stack, Judged { rows, first, .. })) =
        lost.or_else(|| judged.iter().find(|(_, judged)| judged.dropped > 0))
    else {
        return;
    };
    let total = judged.values().map(|judged| judged.rows).sum();
    let dropped: usize = judged.values().map(|judged| judged.dropped).sum();
    let (code, message) = if kind.is_single_row() {
        (
            ProblemCode::Failed,
            format!("the collected values do not fit the model: {first}"),
        )
    } else if dropped == total {
        (
            ProblemCode::Failed,
            format!(
                "no row fits the model ({} read), so nothing was stored; first: {first}",
                plural(total, "row"),
            ),
        )
    } else if let (Some(_), Some(stack)) = (lost, stack) {
        (
            ProblemCode::Failed,
            format!(
                "no row of the radio stack `{stack}` fits the model ({} read), so nothing was stored (a table without it would say that it is empty); first: {first}",
                plural(*rows, "row"),
            ),
        )
    } else {
        (
            ProblemCode::Partial,
            format!(
                "{dropped} of {} did not fit the model and {} dropped; first: {first}",
                plural(total, "row"),
                if dropped == 1 { "was" } else { "were" },
            ),
        )
    };
    snapshot.problems.push(Problem {
        kind,
        code,
        message,
    });
}

/// Free-form string maps (`extra`) take whatever the expressions produced, as text.
fn stringify_free_form(row: &mut Row, model: &Row) {
    for (field, default) in model {
        if !matches!(default, Value::Object(inner) if inner.is_empty()) {
            continue;
        }
        if let Some(Value::Object(values)) = row.get_mut(field) {
            for value in values.values_mut() {
                *value = Value::String(match &*value {
                    Value::String(text) => text.trim().to_string(),
                    Value::Array(items) => {
                        items.iter().map(key_text).collect::<Vec<_>>().join(", ")
                    }
                    other => key_text(other),
                });
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;
    use serde_json::json;

    use super::*;
    use crate::profile::{Origin, Registry};

    /// A small IOS-flavoured profile that exercises every combination rule.
    const PROFILE: &str = r#"
id: acme
name: Acme
ntc_platform: cisco_ios
policy:
  read_only: ['^show\b']
  dangerous: ['^reload\b']
collect:
  facts:
    - command: show version
      parser: {regex: 'Acme (?P<model>\S+) running (?P<version>\S+)(?: serial (?P<serial>\S+))?'}
      map:
        vendor: "'Acme'"
        model: model
        os_version: version
        serial: serial
        extra.image: "row.model ~ '.bin' if row.model else none"
    - command: show inventory
      parser: {regex: 'SN: (?P<serial>\S+)'}
      map: {serial: serial, model: "'never used'"}
      optional: true
    - command: show version
      parser: {regex: 'uptime is (?P<uptime>.+)'}
      map: {uptime_s: "uptime | duration"}
  interfaces:
    - command: show interfaces
      parser:
        regex: '(?m)^(?P<name>\S+) is (?P<state>up|down|administratively down), mtu (?P<mtu>\d+)(?:, address (?P<ip>[\d./]+))?(?:, (?P<errors>\S+) input errors)?'
      map:
        name: name
        admin_up: "state != 'administratively down'"
        oper_up: "state == 'up'"
        mtu: mtu
        ipv4: "[ip] if ip else []"
        description: "missing_field"
        counters.in_errors: "errors | num"
    - command: show interfaces description
      parser: {regex: '(?m)^(?P<port>\S+)\s+(?P<descr>.+)$'}
      map: {name: port, description: descr, mtu: "'9999'"}
      merge_on: name
    - command: show ip addresses
      parser: {regex: '(?m)^(?P<port>\S+) (?P<address>\S+)$'}
      map: {name: port, ipv4: address}
      merge_on: name
      optional: true
  neighbors:
    - command: show cdp neighbors
      parser: {regex: '(?m)^(?P<device>\S+) (?P<local>\S+) (?P<remote>\S+)$'}
      map: {device: device, local_interface: local, remote_interface: remote, protocol: "'cdp'"}
      optional: true
    - command: show lldp neighbors
      parser: {regex: '(?m)^(?P<device>\S+) (?P<local>\S+) (?P<remote>\S+)$'}
      map: {device: device, local_interface: local, remote_interface: remote, protocol: "'lldp'"}
      optional: true
  vlans:
    - command: show vlan
      parser: {regex: '(?m)^(?P<id>\d+)\s+(?P<name>\S+)\s+(?P<status>\S+)'}
  mac_table:
    - command: show mac address-table
      parser: {regex: '(?m)^(?P<vlan>\d+) (?P<mac>\S+) (?P<port>\S+)$'}
      map: {vlan: vlan, mac: "mac | mac", interface: port}
      when: "port != 'CPU'"
  health:
    - command: show version
      parser: {regex: 'uptime is (?P<uptime>.+)'}
      map: {uptime_s: "uptime | duration"}
    - command: show cpu
      parser: {regex: 'cpu (?P<cpu>\d+)%'}
      map: {cpu_pct: cpu}
  routes:
    - command: show ip route
      parser: {regex: '(?m)^(?P<code>\S) (?P<prefix>\S+) via (?P<hop>\S+) on (?P<port>\S+) hosts (?P<hosts>\S+)$'}
      map:
        prefix: prefix
        next_hop: hop
        interface: port
        metric: "(hosts | num) * 2"
        protocol: "'on ' ~ facts.model if facts else 'no facts'"
"#;

    const VERSION: &str =
        "Acme X-1000 running 7.1 serial ABC123\nSW1 uptime is 1 hour, 5 minutes\n";
    const INTERFACES: &str = "\
Gi0/1 is up, mtu 1500, address 10.0.0.1/24, 1,204 input errors
Gi0/2 is administratively down, mtu 1500
Vlan10 is down, mtu 9000, address 10.0.10.1/24
";

    fn platform() -> (Collector, Arc<Platform>) {
        let mut registry = Registry::empty();
        let platform = registry.add(PROFILE, Origin::Builtin).unwrap();
        (Collector::new(registry.expressions()), platform)
    }

    fn codes(snapshot: &Snapshot, kind: Kind) -> Vec<ProblemCode> {
        snapshot
            .problems_for(kind)
            .map(|problem| problem.code)
            .collect()
    }

    #[tokio::test]
    async fn steps_merge_into_rows_and_never_overwrite() {
        let (collector, platform) = platform();
        let mut device = Recorded::new()
            .with("show interfaces", INTERFACES)
            .with(
                "show interfaces description",
                "Gi0/1   uplink to core\ngigabitethernet0/2   spare\nGi0/9   not in the list\n",
            )
            .with(
                "show ip addresses",
                "Gi0/1 10.0.0.1/24\nGi0/1 10.0.1.1/24\nVl10 10.0.20.1/24\n",
            );
        let snapshot = collector
            .collect(&mut device, &platform, &[Kind::Interfaces])
            .await;
        assert_eq!(snapshot.problems, vec![]);
        let interfaces = snapshot.interfaces.as_ref().unwrap();
        assert_eq!(interfaces.len(), 3, "an enrichment row never adds a row");

        // Names are canonicalised; rows are matched across spellings.
        let first = &interfaces[0];
        assert_eq!(first.name, "GigabitEthernet0/1");
        assert_eq!(first.description, "uplink to core");
        assert_eq!((first.admin_up, first.oper_up), (Some(true), Some(true)));
        assert_eq!(first.mtu, Some(1500), "a value that is present is kept");
        assert_eq!(
            first.ipv4,
            vec!["10.0.0.1/24", "10.0.1.1/24"],
            "lists collect"
        );
        assert_eq!(first.counters.in_errors, Some(1204));

        let second = &interfaces[1];
        assert_eq!(second.name, "GigabitEthernet0/2");
        assert_eq!(second.description, "spare");
        assert_eq!(
            (second.admin_up, second.oper_up),
            (Some(false), Some(false))
        );
        assert_eq!(second.ipv4, Vec::<String>::new());
        assert_eq!(second.counters.in_errors, None);

        let third = &interfaces[2];
        assert_eq!(third.name, "Vlan10");
        assert_eq!(third.description, "", "undefined is left out, not set");
        assert_eq!(third.ipv4, vec!["10.0.10.1/24", "10.0.20.1/24"]);

        let reports: Vec<(&str, bool, usize, bool)> = snapshot
            .steps
            .iter()
            .map(|step| (step.command.as_str(), step.ok, step.rows, step.skipped))
            .collect();
        assert_eq!(
            reports,
            vec![
                ("show interfaces", true, 3, false),
                ("show interfaces description", true, 2, false),
                ("show ip addresses", true, 3, false),
            ]
        );
        assert_eq!(
            snapshot.rows(Kind::Interfaces).unwrap()[0]["name"],
            "GigabitEthernet0/1"
        );
        assert!(snapshot.has(Kind::Interfaces) && !snapshot.has(Kind::Facts));
        assert_eq!(snapshot.rows(Kind::Facts), None);
    }

    /// A profile whose device prints listings of `key=value` items, for what a
    /// step can do beyond one command, one parser and one row to a row.
    const LISTS: &str = r#"
id: lister
name: Lister
policy:
  read_only: ['^show\b']
collect:
  vlans:
    - command: show tags
      parser: kv
      map: {id: id, name: name, parent: bridge}
    - command: show vlan table
      parser: kv
      none_if: ['^no such table: (?:routes|vlan)$']
      with:
        bridges: {command: show bridges, parser: kv, by: name}
      when: "bridges[bridge].filtering == 'yes'"
      each: ids | numbers
      map:
        id: item
        parent: bridge
        status: "'entry ' ~ at"
        tagged: ports | parts
        interfaces: ports | parts
      merge_on: id, parent
      or_add: true
  routes:
    - command: show routes
      parser: kv
      none_if: ['^no such table: (?:routes|vlan)$']
      map: {prefix: to, next_hop: gateway}
    - command: show routes six
      parser: kv
      none_if: ['^no such table: (?:routes|vlan)$']
      map: {prefix: to, next_hop: gateway}
"#;

    async fn listed(kind: Kind, answers: &[(&str, &str)]) -> (Snapshot, Vec<String>) {
        let mut registry = Registry::empty();
        let platform = registry.add(LISTS, Origin::Builtin).unwrap();
        let mut device = Recorded::new();
        for (command, answer) in answers {
            device = device.with(command, answer);
        }
        let collector = Collector::new(registry.expressions());
        let snapshot = collector.collect(&mut device, &platform, &[kind]).await;
        let sent = device.commands_run().to_vec();
        (snapshot, sent)
    }

    #[tokio::test]
    async fn an_entry_that_belongs_to_nothing_listed_is_named_when_it_must_belong() {
        const ADDRESSES: &str = r#"
id: lister
name: Lister
policy:
  read_only: ['^show\b']
collect:
  interfaces:
    - command: show ports
      parser: kv
      map: {name: name}
    - command: show addresses
      parser: kv
      map: {name: port, ipv4: "[address]"}
      merge_on: name
      must_match: "'D' not in flags"
"#;
        let mut registry = Registry::empty();
        let platform = registry.add(ADDRESSES, Origin::Builtin).unwrap();
        let collector = Collector::new(registry.expressions());
        let read = async |addresses: &str| {
            let mut device = Recorded::new()
                .with("show ports", " 0   name=\"e1\" \n")
                .with("show addresses", addresses);
            collector
                .collect(&mut device, &platform, &[Kind::Interfaces])
                .await
        };
        // A session that came between the two listings is gone by the next.
        let busy = " 0   address=10.0.0.1/24 port=e1 \n 1 D address=10.9.0.1/32 port=call-7 \n";
        let snapshot = read(busy).await;
        assert_eq!(snapshot.problems, vec![]);
        assert_eq!(snapshot.interfaces.unwrap()[0].ipv4, ["10.0.0.1/24"]);

        let odd = format!("{busy} 2   address=10.50.0.1/24 port=v,lan \n");
        let snapshot = read(&odd).await;
        assert_eq!(snapshot.interfaces.unwrap().len(), 1);
        assert_eq!(snapshot.problems.len(), 1, "{:?}", snapshot.problems);
        assert_eq!(snapshot.problems[0].code, ProblemCode::Partial);
        assert_eq!(
            snapshot.problems[0].message,
            "what was read belongs to nothing that was listed, so it is missing: `show addresses`: 1 item under no `name` that was listed, the first `2 address=10.50.0.1/24 port=v,lan`"
        );
    }

    /// Names that the listing cannot be asked about one by one: `known` is the
    /// list of them, and a second one that not every device has.
    const NAMES: &str = r#"
id: lister
name: Lister
policy:
  read_only: ['^show\b']
config:
  secrets: ['\bkey="(?P<secret>[^"]*)"']
collect:
  vlans:
    - command: show entries
      parser: kv
      with:
        known: {command: show ports, parser: kv, by: name}
        groups: {command: show groups, parser: kv, by: name, none_if: ['^bad command name groups\b']}
      when: "'X' not in flags"
      unread_if: "ports | parts | reject('in', known) | reject('in', groups) | list"
      each: ids | numbers
      map: {id: item, tagged: ports | parts}
"#;

    async fn entries(groups: &str, entries: &str) -> Snapshot {
        let mut registry = Registry::empty();
        let platform = registry.add(NAMES, Origin::Builtin).unwrap();
        let mut device = Recorded::new()
            .with("show ports", " 0   name=\"e1\" \n 1   name=\"e2\" \n")
            .with("show groups", groups)
            .with("show entries", entries);
        Collector::new(registry.expressions())
            .collect(&mut device, &platform, &[Kind::Vlans])
            .await
    }

    #[tokio::test]
    async fn an_item_that_makes_no_sense_is_left_out_and_quoted_once() {
        let groups = " 0   name=\"office\" \n";
        let snapshot = entries(
            groups,
            " 0   ids=5-9 ports=e1,office \n 1   ids=10-4000 ports=e1,v lan=5 x \n 2 X ids=7 ports=nobody \n",
        )
        .await;
        let ids: Vec<_> = snapshot.vlans.unwrap().iter().map(|vlan| vlan.id).collect();
        assert_eq!(ids, [5, 6, 7, 8, 9].map(Some));
        assert_eq!(snapshot.problems.len(), 1, "{:?}", snapshot.problems);
        assert_eq!(snapshot.problems[0].code, ProblemCode::Partial);
        // One line, although it stands for four thousand VLANs, and none for
        // what is switched off.
        let said = "`show entries`: 1 line, the first `1 ids=10-4000 ports=e1,v lan=5 x`";
        let message = &snapshot.problems[0].message;
        assert!(message.contains(said), "{message}");
    }

    #[tokio::test]
    async fn a_listing_the_device_does_not_have_is_empty_and_any_other_refusal_is_a_failure() {
        let listed = " 0   ids=5 ports=e1 \n 1   ids=6 ports=office \n";
        let snapshot = entries("bad command name groups (line 1 column 6)", listed).await;
        assert_eq!(snapshot.vlans.unwrap().len(), 1);
        let message = &snapshot.problems[0].message;
        assert!(message.contains("`1 ids=6 ports=office`"), "{message}");

        let snapshot = entries("not enough permissions (9)", listed).await;
        assert_eq!(snapshot.vlans, None);
        assert_eq!(snapshot.problems[0].code, ProblemCode::Failed);
        let message = &snapshot.problems[0].message;
        let said =
            "`show groups`, which it needs: this is no listing: `not enough permissions (9)`";
        assert!(message.contains(said), "{message}");
    }

    #[tokio::test]
    async fn a_line_that_could_not_be_read_where_names_are_looked_up_is_named() {
        let groups = "something else \n 0   name=\"office\" \n";
        let snapshot = entries(groups, " 0   ids=5 ports=e1,office \n").await;
        assert_eq!(snapshot.vlans.unwrap().len(), 1);
        assert_eq!(snapshot.problems.len(), 1, "{:?}", snapshot.problems);
        assert_eq!(snapshot.problems[0].code, ProblemCode::Partial);
        let message = &snapshot.problems[0].message;
        let said = "`show groups`: 1 line, the first `something else`";
        assert!(message.contains(said), "{message}");
    }

    #[tokio::test]
    async fn a_secret_at_the_place_where_a_quoted_line_is_cut_is_hidden_whole() {
        for before in 150..=200 {
            let note = "n".repeat(before - " 0   ids=5 ports=nobody note= key=\"".len());
            let line =
                format!(" 0   ids=5 ports=nobody note={note} key=\"correct-horse-battery\" \n");
            let snapshot = entries("", &line).await;
            let message = &snapshot.problems[0].message;
            assert!(message.contains("`0 ids=5"), "{message}");
            for piece in ["corr", "orse", "batt"] {
                assert!(!message.contains(piece), "{before}: {message}");
            }
        }
    }

    #[tokio::test]
    async fn an_entry_for_many_vlans_is_a_row_for_each_and_finds_its_bridge() {
        let (snapshot, sent) = listed(
            Kind::Vlans,
            &[
                ("show tags", " 0   id=10 name=\"office\" bridge=\"b1\" \n 1   id=10 name=\"other\" bridge=\"b2\" \n"),
                ("show bridges", " 0   name=\"b1\" filtering=yes \n 1   name=\"b2\" filtering=no \n"),
                (
                    "show vlan table",
                    " 0   bridge=\"b1\" ids=10,20-21 ports=e1,e2 \n 1   bridge=\"b2\" ids=10 ports=e9 \n 2   bridge=\"b1\" ids=21 ports=e3 \n",
                ),
            ],
        )
        .await;
        assert_eq!(snapshot.problems, vec![]);
        let vlans = snapshot.vlans.unwrap();
        let rows: Vec<_> = vlans
            .iter()
            .map(|vlan| {
                (
                    vlan.id.unwrap(),
                    vlan.parent.as_deref().unwrap(),
                    vlan.name.as_str(),
                    vlan.status.as_str(),
                    vlan.tagged.clone().unwrap_or_default().join(","),
                )
            })
            .collect();
        assert_eq!(
            rows,
            [
                // The same number on another bridge is another VLAN, and the
                // table of a bridge that does not filter says nothing.
                (10, "b1", "office", "entry 0", "e1,e2".to_string()),
                (10, "b2", "other", "", String::new()),
                (20, "b1", "", "entry 1", "e1,e2".to_string()),
                (21, "b1", "", "entry 2", "e1,e2,e3".to_string()),
            ]
        );
        assert_eq!(
            sent.iter().filter(|sent| *sent == "show bridges").count(),
            1
        );
    }

    #[tokio::test]
    async fn a_list_the_device_does_not_have_is_an_answer_of_its_own() {
        // One of two lists is missing: the other is the whole answer.
        let (snapshot, _) = listed(
            Kind::Routes,
            &[
                ("show routes", " 0   to=10.0.0.0/8 gateway=10.9.9.1 \n"),
                ("show routes six", "no such table: routes\n"),
            ],
        )
        .await;
        assert_eq!(snapshot.problems, vec![]);
        assert_eq!(snapshot.routes.as_ref().unwrap().len(), 1);

        // Both are: there is no table to call empty.
        let (snapshot, _) = listed(
            Kind::Routes,
            &[
                ("show routes", "no such table: routes\n"),
                ("show routes six", "no such table: routes\n"),
            ],
        )
        .await;
        assert!(snapshot.routes.is_none());
        assert_eq!(codes(&snapshot, Kind::Routes), [ProblemCode::Unsupported]);
        assert!(
            snapshot.problems[0]
                .message
                .contains("the device has no such list"),
            "{}",
            snapshot.problems[0].message
        );

        // An empty list is one.
        let (snapshot, _) = listed(
            Kind::Routes,
            &[
                ("show routes", "\n"),
                ("show routes six", "no such table: routes\n"),
            ],
        )
        .await;
        assert_eq!(snapshot.routes.as_deref(), Some(&[][..]));
        assert_eq!(snapshot.problems, vec![]);
    }

    #[tokio::test]
    async fn an_item_that_could_not_be_read_is_named_beside_the_ones_that_were() {
        let (snapshot, _) = listed(
            Kind::Routes,
            &[
                (
                    "show routes",
                    " 0   to=10.0.0.0/8 gateway=10.9.9.1 \n\n 1 A a form nobody knows\n",
                ),
                ("show routes six", "\n"),
            ],
        )
        .await;
        assert_eq!(snapshot.routes.as_ref().unwrap().len(), 1);
        assert_eq!(codes(&snapshot, Kind::Routes), [ProblemCode::Partial]);
        assert!(
            snapshot.problems[0]
                .message
                .contains("1 A a form nobody knows"),
            "{}",
            snapshot.problems[0].message
        );
    }

    #[tokio::test]
    async fn single_row_kinds_fill_gaps_and_skip_steps_with_nothing_to_add() {
        let (collector, platform) = platform();
        let mut device = Recorded::new()
            .with("show version", VERSION)
            .with("show inventory", "SN: FROM-INVENTORY\n");
        let snapshot = collector
            .collect(&mut device, &platform, &[Kind::Facts])
            .await;
        assert_eq!(snapshot.problems, vec![]);
        let facts = snapshot.facts.as_ref().unwrap();
        assert_eq!(
            (
                facts.vendor.as_str(),
                facts.model.as_str(),
                facts.os_version.as_str()
            ),
            ("Acme", "X-1000", "7.1")
        );
        assert_eq!(facts.serial, "ABC123", "the first value wins");
        assert_eq!(facts.uptime_s, Some(3900));
        assert_eq!(facts.extra["image"], "X-1000.bin");
        assert_eq!(facts.hostname, "", "nothing maps it, so it stays empty");
        // The inventory step maps only fields that were already filled: not run.
        assert_eq!(device.commands_run(), ["show version"]);
        let inventory_step = &snapshot.steps[1];
        assert!(inventory_step.ok && inventory_step.skipped && inventory_step.error.is_none());

        // Without a serial in `show version` the second step is needed and fills the gap.
        let mut device = Recorded::new()
            .with("show version", "Acme X-1000 running 7.1\n")
            .with("show inventory", "SN: FROM-INVENTORY\n");
        let snapshot = collector
            .collect(&mut device, &platform, &[Kind::Facts])
            .await;
        let facts = snapshot.facts.as_ref().unwrap();
        assert_eq!(
            (facts.serial.as_str(), facts.model.as_str()),
            ("FROM-INVENTORY", "X-1000")
        );
        assert_eq!(facts.uptime_s, None);
        assert_eq!(device.commands_run(), ["show version", "show inventory"]);
        assert_eq!(snapshot.problems, vec![]);
        assert_eq!(
            snapshot.rows(Kind::Facts).unwrap()[0]["serial"],
            "FROM-INVENTORY"
        );
    }

    #[tokio::test]
    async fn a_command_shared_by_several_kinds_runs_once_and_facts_come_first() {
        let (collector, platform) = platform();
        let mut device = Recorded::new()
            .with("show version", VERSION)
            .with("show cpu", "cpu 17%\n")
            .with(
                "show ip route",
                "S 0.0.0.0/0 via 10.0.0.254 on Gi0/1 hosts 3\n",
            );
        let snapshot = collector
            .collect(
                &mut device,
                &platform,
                &[Kind::Routes, Kind::Health, Kind::Facts, Kind::Health],
            )
            .await;
        assert_eq!(snapshot.problems, vec![]);
        assert_eq!(
            device.commands_run(),
            ["show version", "show ip route", "show cpu"],
            "facts first; `show version` once for facts (twice) and health"
        );
        let health = snapshot.health.as_ref().unwrap();
        assert_eq!((health.uptime_s, health.cpu_pct), (Some(3900), Some(17.0)));
        let route = &snapshot.routes.as_ref().unwrap()[0];
        assert_eq!(
            route.protocol, "on X-1000",
            "`facts` is visible to later kinds"
        );
        assert_eq!(route.interface, "GigabitEthernet0/1");
        assert_eq!(route.metric, Some(6));

        // Without facts in the same call the variable is simply absent.
        let mut device = Recorded::new().with(
            "show ip route",
            "S 0.0.0.0/0 via 10.0.0.254 on Gi0/1 hosts 3\n",
        );
        let snapshot = collector
            .collect(&mut device, &platform, &[Kind::Routes])
            .await;
        assert_eq!(snapshot.routes.as_ref().unwrap()[0].protocol, "no facts");
    }

    #[tokio::test]
    async fn optional_and_required_failures() {
        let (collector, platform) = platform();

        // An optional step that fails is recorded and nothing else happens.
        let mut device = Recorded::new()
            .with("show interfaces", INTERFACES)
            .with("show interfaces description", "Gi0/1   uplink to core\n");
        let snapshot = collector
            .collect(&mut device, &platform, &[Kind::Interfaces])
            .await;
        assert_eq!(snapshot.problems, vec![]);
        let last = snapshot.steps.last().unwrap();
        assert!(!last.ok && last.skipped);
        assert!(
            last.error.as_deref().unwrap().contains("rejected"),
            "{:?}",
            last.error
        );

        // A required enrichment step that fails: the rows are kept, the gap is reported.
        let mut device = Recorded::new().with("show interfaces", INTERFACES);
        let snapshot = collector
            .collect(&mut device, &platform, &[Kind::Interfaces])
            .await;
        assert_eq!(snapshot.interfaces.as_ref().unwrap().len(), 3);
        assert_eq!(
            codes(&snapshot, Kind::Interfaces),
            vec![ProblemCode::Partial]
        );
        let message = &snapshot.problems[0].message;
        assert!(
            message.contains("1 step failed") && message.contains("`show interfaces description`"),
            "{message}"
        );

        // The step that creates the rows fails: nothing to enrich, the kind failed.
        let mut device = Recorded::new().with("show interfaces description", "Gi0/1   uplink\n");
        let snapshot = collector
            .collect(&mut device, &platform, &[Kind::Interfaces])
            .await;
        assert!(snapshot.interfaces.is_none());
        assert_eq!(
            codes(&snapshot, Kind::Interfaces),
            vec![ProblemCode::Failed]
        );
        assert!(
            snapshot.problems[0].message.contains("`show interfaces`:"),
            "{}",
            snapshot.problems[0].message
        );

        // Every step optional and every step failing is still a failure, not an empty table.
        let mut device = Recorded::new();
        let snapshot = collector
            .collect(&mut device, &platform, &[Kind::Neighbors])
            .await;
        assert!(snapshot.neighbors.is_none());
        assert_eq!(codes(&snapshot, Kind::Neighbors), vec![ProblemCode::Failed]);
        let message = &snapshot.problems[0].message;
        assert!(
            message.contains("`show cdp neighbors`") && message.contains("`show lldp neighbors`"),
            "{message}"
        );

        // One of two alternative sources is enough, and a table that is really empty is empty.
        let mut device = Recorded::new().with("show lldp neighbors", "core1 Gi0/1 Te1/1/1\n");
        let snapshot = collector
            .collect(&mut device, &platform, &[Kind::Neighbors])
            .await;
        assert_eq!(snapshot.problems, vec![]);
        let neighbor = &snapshot.neighbors.as_ref().unwrap()[0];
        assert_eq!(
            (
                neighbor.protocol.as_str(),
                neighbor.local_interface.as_str(),
                neighbor.remote_interface.as_str()
            ),
            ("lldp", "GigabitEthernet0/1", "Te1/1/1"),
            "the neighbour's own port keeps the spelling it was advertised with"
        );
        let mut device = Recorded::new().with("show cdp neighbors", "");
        let snapshot = collector
            .collect(&mut device, &platform, &[Kind::Neighbors])
            .await;
        assert_eq!(snapshot.neighbors, Some(vec![]));
        assert_eq!(snapshot.problems, vec![]);
    }

    #[tokio::test]
    async fn unsupported_kinds_and_single_rows_without_values() {
        let (collector, platform) = platform();
        let mut device = Recorded::new()
            .with("show version", "nothing recognisable\n")
            .with("show cpu", "\n");
        let snapshot = collector
            .collect(&mut device, &platform, &[Kind::Arp, Kind::Health])
            .await;
        assert!(snapshot.arp.is_none() && snapshot.health.is_none());
        assert_eq!(codes(&snapshot, Kind::Arp), vec![ProblemCode::Unsupported]);
        assert!(
            snapshot.problems[0]
                .message
                .contains("`acme` profile does not define how to collect arp"),
            "{}",
            snapshot.problems[0].message
        );
        assert_eq!(codes(&snapshot, Kind::Health), vec![ProblemCode::Failed]);
        assert!(
            snapshot.problems[1].message.contains("none of the fields"),
            "{}",
            snapshot.problems[1].message
        );
        assert!(
            device
                .commands_run()
                .iter()
                .all(|command| command != "show arp")
        );
    }

    #[tokio::test]
    async fn rows_are_filtered_passed_through_and_field_errors_reported() {
        let (collector, platform) = platform();
        let mut device = Recorded::new()
            .with(
                "show mac address-table",
                "10 aabb.cc00.0100 Gi0/1\n10 0100.0ccc.cccc CPU\n20 AABB.CC00.0200 Po1\n",
            )
            .with("show vlan", "1    default  active\n30   Voice    active\n")
            .with(
                "show ip route",
                "S 0.0.0.0/0 via 10.0.0.254 on Gi0/1 hosts 3\nC 10.0.0.0/24 via 0.0.0.0 on Vl10 hosts many\n",
            );
        let snapshot = collector
            .collect(
                &mut device,
                &platform,
                &[Kind::MacTable, Kind::Vlans, Kind::Routes],
            )
            .await;

        let macs = snapshot.mac_table.as_ref().unwrap();
        assert_eq!(macs.len(), 2, "`when` dropped the CPU entry");
        assert_eq!(
            (
                macs[1].vlan,
                macs[1].mac.as_str(),
                macs[1].interface.as_str()
            ),
            (Some(20), "aa:bb:cc:00:02:00", "Port-channel1")
        );
        assert_eq!(snapshot.steps[0].rows, 2);

        // An empty `map` passes the parsed row through: the groups are named like the model's fields.
        let vlans = snapshot.vlans.as_ref().unwrap();
        assert_eq!(
            (
                vlans[1].id,
                vlans[1].name.as_str(),
                vlans[1].status.as_str()
            ),
            (Some(30), "Voice", "active")
        );

        // `"many" | num` is none, and none * 2 cannot be computed: the field is left out and counted.
        let routes = snapshot.routes.as_ref().unwrap();
        assert_eq!(routes.len(), 2);
        assert_eq!((routes[0].metric, routes[1].metric), (Some(6), None));
        assert_eq!(routes[1].interface, "Vlan10");
        assert_eq!(codes(&snapshot, Kind::Routes), vec![ProblemCode::Partial]);
        let message = &snapshot.problems[0].message;
        assert!(
            message.contains("1 field value could not be computed")
                && message.contains("collect.routes[0].map.metric")
                && message.contains("(row 2)"),
            "{message}"
        );
        assert_eq!(snapshot.problems.len(), 1);
    }

    #[tokio::test]
    async fn commands_that_are_not_read_only_are_never_sent() {
        // Validation rejects such a profile, so build the situation by hand:
        // the platform's policy is tightened after the profile was loaded.
        let mut registry = Registry::empty();
        let strict = PROFILE.replace(
            r"read_only: ['^show\b']",
            r"read_only: ['^show (version|cpu)\b']",
        );
        let error = registry.add(&strict, Origin::Builtin).unwrap_err();
        let text = error.to_string();
        assert!(
            text.contains(
                "collect.interfaces[0].command: collectors may only run read-only commands"
            ) && text.contains("`show interfaces` is not on this platform's read-only list"),
            "{text}"
        );

        let loaded = registry.add(PROFILE, Origin::Builtin).unwrap();
        registry.remove("acme");
        let platform = Platform {
            policy: crate::policy::Policy::new(&[r"^show (version|cpu)\b"], &["^show ip route"])
                .unwrap(),
            ..Arc::try_unwrap(loaded).ok().unwrap()
        };
        let collector = Collector::new(registry.expressions());
        let mut device = Recorded::new()
            .with("show version", VERSION)
            .with("show interfaces", INTERFACES)
            .with(
                "show ip route",
                "S 0.0.0.0/0 via 10.0.0.254 on Gi0/1 hosts 3\n",
            );
        let snapshot = collector
            .collect(
                &mut device,
                &platform,
                &[Kind::Facts, Kind::Interfaces, Kind::Routes],
            )
            .await;
        assert_eq!(device.commands_run(), ["show version"]);
        assert!(
            snapshot.facts.is_some() && snapshot.interfaces.is_none() && snapshot.routes.is_none()
        );
        assert_eq!(
            codes(&snapshot, Kind::Interfaces),
            vec![ProblemCode::Failed]
        );
        let message = &snapshot.problems[0].message;
        assert!(
            message.contains("not run: collectors only run read-only commands")
                && message.contains("mistake in the `acme` profile"),
            "{message}"
        );
        assert!(
            snapshot.problems[1]
                .message
                .contains("can take the device, its configuration or its software away")
                && snapshot.problems[1]
                    .message
                    .contains("never collected, so use another command"),
            "{}",
            snapshot.problems[1].message
        );
    }

    #[tokio::test]
    async fn a_collector_refuses_a_disruptive_command() {
        // A survey that a broad read-only pattern also covers. The loader
        // refuses a collect step that runs one…
        const SURVEYING: &str = r#"
id: surveying
name: Surveying
policy:
  read_only: ['^show\b']
  disruptive: ['^show radio scan\b']
collect:
  interfaces:
    - command: show radio scan wlan1
      parser: {regex: '(?m)^(?P<name>\S+)$'}
      map: {name: name}
"#;
        let mut registry = Registry::empty();
        let refused = registry
            .add(SURVEYING, Origin::Builtin)
            .unwrap_err()
            .to_string();
        assert!(
            refused.contains("collect.interfaces[0].command: collectors may only run read-only commands, and `show radio scan wlan1` takes the radio off the air")
                && refused.contains("never collected, whatever `policy.read_only` says"),
            "{refused}"
        );

        // …and the collector does not send one that reaches it some other
        // way: here the policy is tightened after the profile was loaded.
        let loaded = registry.add(PROFILE, Origin::Builtin).unwrap();
        registry.remove("acme");
        let platform = Platform {
            policy: crate::policy::Policy::new(&[r"^show\b"], &[r"^reload\b"])
                .unwrap()
                .disruptive(&[r"^show interfaces$"])
                .unwrap(),
            ..Arc::try_unwrap(loaded).ok().unwrap()
        };
        let collector = Collector::new(registry.expressions());
        // The device would answer it: only the policy stands in the way.
        let mut device = Recorded::new()
            .with("show version", VERSION)
            .with("show interfaces", INTERFACES);
        let snapshot = collector
            .collect(&mut device, &platform, &[Kind::Facts, Kind::Interfaces])
            .await;
        let sent = device.commands_run();
        assert!(
            sent.iter().any(|command| command == "show version")
                && !sent.iter().any(|command| command == "show interfaces"),
            "{sent:?}"
        );
        assert!(snapshot.facts.is_some() && snapshot.interfaces.is_none());
        assert_eq!(
            codes(&snapshot, Kind::Interfaces),
            vec![ProblemCode::Failed]
        );
        let message = &snapshot
            .problems_for(Kind::Interfaces)
            .next()
            .unwrap()
            .message;
        assert!(
            message.contains(&format!(
                "`show interfaces` {}",
                crate::policy::DISRUPTIVE_REFUSAL
            )) && message.contains("its `policy.disruptive` list is never collected"),
            "{message}"
        );
        let report = snapshot
            .steps
            .iter()
            .find(|step| step.command == "show interfaces")
            .unwrap();
        assert!(!report.ok && report.error.is_some(), "{report:?}");
    }

    #[test]
    fn every_kind_is_listed_spelled_alike_and_kept_in_its_own_field() {
        // The core stores, lists and forgets collected data by `Kind::ALL`:
        // a kind a snapshot can hold and the list lacks would be read and
        // never kept. A profile's `collect:` key and an RPC's `kind` are the
        // serde name, a stored collection's is `as_str`.
        let empty = serde_json::to_value(Snapshot::default()).unwrap();
        let mut held: Vec<&str> = empty
            .as_object()
            .unwrap()
            .keys()
            .map(String::as_str)
            .filter(|field| !matches!(*field, "problems" | "steps"))
            .collect();
        let mut listed: Vec<&str> = Kind::ALL.iter().map(|kind| kind.as_str()).collect();
        held.sort_unstable();
        listed.sort_unstable();
        assert_eq!(held, listed);
        for kind in Kind::ALL {
            assert_eq!(serde_json::to_value(kind).unwrap(), kind.as_str());
            assert_eq!(
                serde_json::from_value::<Kind>(json!(kind.as_str())).unwrap(),
                kind
            );
            let mut fields = serde_json::Map::new();
            let none = if kind.is_single_row() {
                json!({})
            } else {
                json!([])
            };
            fields.insert(kind.as_str().to_string(), none);
            fields.insert("problems".to_string(), json!([]));
            fields.insert("steps".to_string(), json!([]));
            let read: Snapshot = serde_json::from_value(Value::Object(fields)).unwrap();
            for other in Kind::ALL {
                assert_eq!(read.has(other), other == kind, "{kind} read, {other} asked");
                assert_eq!(read.rows(other).is_some(), other == kind, "{kind}, {other}");
            }
        }
    }

    /// A radio read end to end, on synthetic text written for this test.
    #[tokio::test]
    async fn a_radio_read_keeps_the_rows_that_say_what_they_are_and_counts_the_rest() {
        // The role table knows two modes; the third is not guessed into one.
        const RADIO_OS: &str = r#"
id: radio_os
name: Radio OS
interface_names: verbatim
policy:
  read_only: ['^radio (?:print|peers)$']
radio:
  stacks: {wireless: {}}
collect:
  radio:
    - command: radio print
      stack: wireless
      parser: {regex: '(?m)^(?P<name>\S+) mode=(?P<mode>\S+)(?: freq=(?P<freq>\d+))?$'}
      map:
        interface: name
        role: "'master' if mode == 'ap-bridge' else 'slave' if mode == 'station' else none"
        mode: mode
        frequency_mhz: freq
        managed_by: "'none'"
  radio_peers:
    - command: radio peers
      stack: wireless
      parser: {regex: '(?m)^(?P<radio>\S+)(?: mac=(?P<mac>\S+))? signal=(?P<signal>-?\d+)$'}
      map: {interface: radio, peer_mac: mac, signal_dbm: signal}
"#;
        let mut registry = Registry::empty();
        let platform = registry.add(RADIO_OS, Origin::Builtin).unwrap();
        let collector = Collector::new(registry.expressions());
        let mut device = Recorded::new()
            .with(
                "radio print",
                "wlan1 mode=ap-bridge freq=5180\nwlan2 mode=station\nwlan3 mode=sniffer\n",
            )
            .with(
                "radio peers",
                "wlan1 mac=4C:5E:0C:11:22:33 signal=-61\nwlan1 signal=-70\n",
            );
        let snapshot = collector
            .collect(&mut device, &platform, &[Kind::Radio, Kind::RadioPeers])
            .await;

        let radios = snapshot.radio.as_ref().expect("the radio read worked");
        assert_eq!(
            radios
                .iter()
                .map(|radio| (radio.interface.as_str(), radio.role, radio.frequency_mhz))
                .collect::<Vec<_>>(),
            vec![
                ("wlan1", crate::model::RadioRole::Master, Some(5180)),
                ("wlan2", crate::model::RadioRole::Slave, None),
            ],
            "a frequency the station did not print is absent"
        );
        let stored = snapshot.rows(Kind::Radio).unwrap();
        assert_eq!(
            (
                &stored[1]["stack"],
                &stored[1]["role"],
                &stored[1]["frequency_mhz"],
                &stored[1]["managed_by"]
            ),
            (
                &json!("wireless"),
                &json!("slave"),
                &json!(null),
                &json!("none")
            ),
            "the stack is the one the step says it reads"
        );
        let peers = snapshot.radio_peers.as_ref().expect("the peer read worked");
        assert_eq!(
            peers
                .iter()
                .map(|peer| (peer.peer_mac.as_str(), peer.signal_dbm))
                .collect::<Vec<_>>(),
            vec![("4C:5E:0C:11:22:33", Some(-61))]
        );

        let problems: Vec<(Kind, ProblemCode, &str)> = snapshot
            .problems
            .iter()
            .map(|problem| (problem.kind, problem.code, problem.message.as_str()))
            .collect();
        assert_eq!(problems.len(), 2, "{problems:#?}");
        assert!(
            problems[0].0 == Kind::Radio
                && problems[0].1 == ProblemCode::Partial
                && problems[0].2.starts_with(
                    "1 of 3 rows did not fit the model and was dropped; first: missing field `role`"
                )
                && problems[0].2.contains("wlan3"),
            "{problems:#?}"
        );
        assert!(
            problems[1].0 == Kind::RadioPeers
                && problems[1].1 == ProblemCode::Partial
                && problems[1].2.starts_with(
                    "1 of 2 rows did not fit the model and was dropped; first: missing field `peer_mac`"
                ),
            "{problems:#?}"
        );
    }

    /// Rows that were read and of which not one could be understood are not
    /// a device with none of them.
    #[test]
    fn a_table_none_of_whose_rows_fit_is_a_failed_read_not_an_empty_one() {
        let rows = |rows: Vec<Value>| -> Vec<Row> {
            rows.into_iter()
                .filter_map(|row| row.as_object().cloned())
                .collect()
        };
        let mut snapshot = Snapshot::default();
        store(
            &mut snapshot,
            Kind::Radio,
            rows(vec![
                json!({"interface": "wlan1", "stack": "wireless", "mode": "ap-bridge"}),
                json!({"interface": "wlan2", "stack": "wireless", "mode": "station"}),
            ]),
            &[],
            &str::to_string,
        );
        assert!(!snapshot.has(Kind::Radio), "{:?}", snapshot.radio);
        assert_eq!(codes(&snapshot, Kind::Radio), vec![ProblemCode::Failed]);
        assert!(
            snapshot.problems[0]
                .message
                .starts_with("no row fits the model (2 rows read), so nothing was stored; first: missing field `role`"),
            "{}",
            snapshot.problems[0].message
        );

        // No row at all is an answer: no peer is registered.
        let mut snapshot = Snapshot::default();
        store(
            &mut snapshot,
            Kind::RadioPeers,
            Vec::new(),
            &[],
            &str::to_string,
        );
        assert_eq!(snapshot.radio_peers, Some(vec![]));
        assert_eq!(snapshot.problems, vec![]);
    }

    #[test]
    fn a_dropped_row_is_quoted_by_the_fields_of_the_model_only() {
        // A step with an empty `map` passes the parsed row through whole,
        // passphrase and all. The row cannot say its role and is dropped, and
        // the problem that says so travels on into job logs and events.
        let mut snapshot = Snapshot::default();
        let row = json!({
            "interface": "wlan1",
            "stack": "wifi",
            "mode": "ap",
            "security.passphrase": "correct-horse-battery",
        });
        store(
            &mut snapshot,
            Kind::Radio,
            vec![row.as_object().cloned().unwrap()],
            &[],
            &str::to_string,
        );
        let message = &snapshot.problems[0].message;
        assert!(
            message.contains("missing field `role`")
                && message.contains("\"interface\":\"wlan1\"")
                && message.contains("\"mode\":\"ap\""),
            "{message}"
        );
        assert!(!message.contains("correct-horse"), "{message}");
    }

    /// The fields the reach walk joins on interface names are spelled the way
    /// `Interface.name` is, and a radio's factory name is kept as printed.
    #[tokio::test]
    async fn the_reach_fields_are_spelled_like_the_interfaces_they_name() {
        // Names the Cisco rules know, so that a spelling changes.
        const NAMES: &str = r#"
id: names_os
name: Names OS
policy:
  read_only: ['^show\b']
radio:
  stacks: {test: {}}
collect:
  interfaces:
    - command: show interfaces
      parser: {regex: '(?m)^(?P<name>\S+)(?: on (?P<parent>\S+))?(?: of (?P<members>\S+))?$'}
      map:
        name: name
        parent: parent
        members: "members | split(',') if members else none"
  mac_table:
    - command: show mac
      parser: {regex: '(?m)^(?P<mac>\S+) (?P<port>\S+) (?P<bridge>\S+)$'}
      map: {mac: mac, interface: port, bridge: bridge}
  radio:
    - command: show radio
      stack: test
      parser: {regex: '(?m)^(?P<name>\S+) (?P<factory>\S+) (?P<on>\S+)$'}
      map: {interface: name, default_name: factory, virtual_of: on, role: "'master'"}
"#;
        let mut registry = Registry::empty();
        let platform = registry.add(NAMES, Origin::Builtin).unwrap();
        let collector = Collector::new(registry.expressions());
        let mut device = Recorded::new()
            .with(
                "show interfaces",
                "Vl10 on Gi0/1\nPo1 of Gi0/2,Gi0/3\nGi0/1\n",
            )
            .with("show mac", "aaaa.bbbb.cccc Gi0/2 Vl10\n")
            .with("show radio", "Gi0/5 Gi0/5 none\nGi0/6 Gi0/6 Gi0/5\n");
        let snapshot = collector
            .collect(
                &mut device,
                &platform,
                &[Kind::Interfaces, Kind::MacTable, Kind::Radio],
            )
            .await;
        assert_eq!(snapshot.problems, vec![]);

        let interfaces = snapshot.interfaces.as_ref().unwrap();
        assert_eq!(
            interfaces
                .iter()
                .map(|row| (
                    row.name.as_str(),
                    row.parent.as_deref(),
                    row.members.clone()
                ))
                .collect::<Vec<_>>(),
            vec![
                ("Vlan10", Some("GigabitEthernet0/1"), None),
                (
                    "Port-channel1",
                    None,
                    Some(vec![
                        "GigabitEthernet0/2".to_string(),
                        "GigabitEthernet0/3".to_string()
                    ])
                ),
                ("GigabitEthernet0/1", None, None),
            ]
        );
        let entry = &snapshot.mac_table.as_ref().unwrap()[0];
        assert_eq!(
            (entry.interface.as_str(), entry.bridge.as_deref()),
            ("GigabitEthernet0/2", Some("Vlan10"))
        );
        let radios = snapshot.radio.as_ref().unwrap();
        assert_eq!(
            radios
                .iter()
                .map(|radio| (
                    radio.interface.as_str(),
                    radio.default_name.as_deref(),
                    radio.virtual_of.as_deref()
                ))
                .collect::<Vec<_>>(),
            vec![
                ("GigabitEthernet0/5", Some("Gi0/5"), Some("none")),
                (
                    "GigabitEthernet0/6",
                    Some("Gi0/6"),
                    Some("GigabitEthernet0/5")
                ),
            ]
        );
    }

    /// A runner whose session dies on a chosen command.
    struct Dying {
        inner: Recorded,
        dies_on: &'static str,
    }

    #[async_trait]
    impl Runner for Dying {
        async fn run(&mut self, command: &str) -> Result<String, DriverError> {
            if command == self.dies_on {
                self.inner.run.push(command.to_string());
                return Err(DriverError::Timeout {
                    waiting_for: format!("running `{command}`"),
                    seconds: 30,
                    last_output: String::new(),
                });
            }
            self.inner.run(command).await
        }
    }

    #[tokio::test]
    async fn nothing_more_is_sent_once_the_session_is_lost() {
        let (collector, platform) = platform();
        let mut device = Dying {
            inner: Recorded::new()
                .with("show version", VERSION)
                .with("show cpu", "cpu 17%\n")
                .with("show vlan", "1 default active\n"),
            dies_on: "show interfaces",
        };
        let snapshot = collector
            .collect(
                &mut device,
                &platform,
                &[Kind::Facts, Kind::Interfaces, Kind::Vlans, Kind::Health],
            )
            .await;
        assert_eq!(
            device.inner.commands_run(),
            ["show version", "show interfaces"]
        );
        assert!(
            snapshot.facts.is_some(),
            "what was collected before is kept"
        );
        assert_eq!(
            codes(&snapshot, Kind::Interfaces),
            vec![ProblemCode::Failed]
        );
        assert!(
            snapshot.problems[0].message.contains("no response for 30s"),
            "{}",
            snapshot.problems[0].message
        );
        assert_eq!(codes(&snapshot, Kind::Vlans), vec![ProblemCode::Failed]);
        assert!(
            snapshot.problems[1]
                .message
                .contains("not run: the session was lost while running `show interfaces`"),
            "{}",
            snapshot.problems[1].message
        );
        // `show version` was answered before the loss, so health still has its uptime;
        // `show cpu` could not be asked for.
        let health = snapshot.health.as_ref().unwrap();
        assert_eq!((health.uptime_s, health.cpu_pct), (Some(3900), None));
        assert_eq!(codes(&snapshot, Kind::Health), vec![ProblemCode::Partial]);
    }

    #[test]
    fn map_output_previews_one_step() {
        let (collector, platform) = platform();
        let step = &platform.profile.collect[&Kind::Interfaces][0];
        let rows = collector.map_output(&platform, step, INTERFACES).unwrap();
        assert_eq!(rows.len(), 3);
        assert_eq!(
            Value::Object(rows[0].clone()),
            json!({
                "name": "Gi0/1",
                "admin_up": true,
                "oper_up": true,
                "mtu": "1500",
                "ipv4": ["10.0.0.1/24"],
                "counters": {"in_errors": 1204},
            }),
            "mapped but not yet canonicalised or merged"
        );
        assert_eq!(
            Value::Object(rows[1].clone()),
            json!({"name": "Gi0/2", "admin_up": false, "oper_up": false, "mtu": "1500"})
        );

        // A field that cannot be computed is an error here, so a preview shows it.
        let routes = &platform.profile.collect[&Kind::Routes][0];
        let error = collector
            .map_output(
                &platform,
                routes,
                "C 10.0.0.0/24 via 0.0.0.0 on Vl10 hosts many\n",
            )
            .unwrap_err();
        assert!(
            error.starts_with("map.metric:") && error.ends_with("(row 1)"),
            "{error}"
        );

        // ntc-templates through the profile's `ntc_platform`, upper- and lower-case names.
        let ntc: CollectStep = serde_yaml_ng::from_str(
            "command: show ip interface brief\nparser: {ntc: auto}\nmap: {name: INTERFACE, ipv4: ip_address, oper_up: \"row.PROTO == 'up'\"}\nwhen: \"STATUS != 'deleted'\"\n",
        )
        .unwrap();
        let rows = collector
            .map_output(
                &platform,
                &ntc,
                "Interface              IP-Address      OK? Method Status                Protocol\nVlan1                  10.0.0.2        YES NVRAM  up                    up\nVlan2                  unassigned      YES unset  deleted               down\n",
            )
            .unwrap();
        assert_eq!(
            rows.into_iter().map(Value::Object).collect::<Vec<_>>(),
            vec![json!({"name": "Vlan1", "ipv4": "10.0.0.2", "oper_up": true})]
        );
        let missing: CollectStep =
            serde_yaml_ng::from_str("command: show nonsense\nparser: {ntc: auto}\n").unwrap();
        let error = collector.map_output(&platform, &missing, "").unwrap_err();
        assert!(error.contains("no template for `show nonsense`"), "{error}");
        let bad_json: CollectStep =
            serde_yaml_ng::from_str("command: show x\nparser: {json: 'a.*'}\n").unwrap();
        assert!(
            collector
                .map_output(&platform, &bad_json, "not json")
                .unwrap_err()
                .contains("no JSON")
        );
    }

    #[test]
    fn rows_that_do_not_fit_the_model_are_dropped_and_counted() {
        let mut snapshot = Snapshot::default();
        let rows: Vec<Row> = [
            json!({"name": "Gi0/1", "counters": {"in_errors": "7"}}),
            json!({"name": "Gi0/2", "counters": "not an object"}),
            json!({"name": "Gi0/3", "counters": 5}),
        ]
        .into_iter()
        .filter_map(|row| row.as_object().cloned())
        .collect();
        store(&mut snapshot, Kind::Interfaces, rows, &[], &str::to_string);
        let interfaces = snapshot.interfaces.as_ref().unwrap();
        assert_eq!(interfaces.len(), 1);
        assert_eq!(interfaces[0].counters.in_errors, Some(7));
        assert_eq!(
            codes(&snapshot, Kind::Interfaces),
            vec![ProblemCode::Partial]
        );
        let message = &snapshot.problems[0].message;
        assert!(
            message.starts_with("2 of 3 rows did not fit the model and were dropped; first: ")
                && message.contains("Gi0/2"),
            "{message}"
        );

        // `extra` takes anything, as text.
        let mut snapshot = Snapshot::default();
        let facts =
            json!({"hostname": "sw1", "extra": {"ports": 48, "stack": ["a", "b"], "poe": true}});
        store(
            &mut snapshot,
            Kind::Facts,
            vec![facts.as_object().cloned().unwrap()],
            &[],
            &str::to_string,
        );
        let extra = &snapshot.facts.as_ref().unwrap().extra;
        assert_eq!(
            (
                extra["ports"].as_str(),
                extra["stack"].as_str(),
                extra["poe"].as_str()
            ),
            ("48", "a, b", "true")
        );
        assert_eq!(snapshot.problems, vec![]);
    }

    #[test]
    fn rows_that_share_a_key_are_paired_in_order() {
        let model = Kind::Interfaces.empty_row();
        let names = Names::for_kind(Kind::Interfaces, InterfaceNames::Cisco);
        let rows = |values: serde_json::Value| -> Vec<Row> {
            values
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|row| row.as_object().cloned())
                .collect()
        };
        // The same listing parsed twice: two rows are called Gi0/2 and each keeps its own counters.
        let mut existing = rows(json!([{"name": "Gi0/1"}, {"name": "Gi0/2"}, {"name": "Gi0/2"}]));
        let merged = merge(
            &mut existing.iter_mut().collect::<Vec<_>>(),
            rows(json!([
                {"name": "Gi0/2", "mtu": 1500},
                {"name": "Gi0/1", "mtu": 9000},
                {"name": "Gi0/2", "mtu": 1400},
                {"name": "Gi0/7", "mtu": 1},
            ])),
            &["name"],
            &names,
            &model,
        );
        assert_eq!(
            (merged.merged, merged.offered),
            (3, 4),
            "three of the four rows offered found a home"
        );
        assert_eq!(
            existing
                .iter()
                .map(|row| row.get("mtu").cloned())
                .collect::<Vec<_>>(),
            vec![Some(json!(9000)), Some(json!(1500)), Some(json!(1400))]
        );

        // One row per key on one side only: every new row goes into every row with that key.
        let mut existing = rows(json!([{"name": "Vlan10"}, {"name": "Vlan10"}]));
        let merged = merge(
            &mut existing.iter_mut().collect::<Vec<_>>(),
            rows(json!([{"name": "Vl10", "ipv4": ["10.0.0.1/24"]}])),
            &["name"],
            &names,
            &model,
        );
        assert_eq!((merged.merged, merged.offered), (1, 1));
        assert!(
            existing
                .iter()
                .all(|row| row["ipv4"] == json!(["10.0.0.1/24"]))
        );
    }

    #[test]
    fn commands_become_file_names() {
        for (command, slug) in [
            ("show mac address-table", "show_mac_address-table"),
            (
                "/ip route print terse without-paging",
                "ip_route_print_terse_without-paging",
            ),
            ("cat /proc/meminfo", "cat_proc_meminfo"),
            ("ip -j -s addr show", "ip_-j_-s_addr_show"),
            ("show ip route vrf *", "show_ip_route_vrf"),
            (
                "  show processes cpu | include CPU  ",
                "show_processes_cpu_include_CPU",
            ),
        ] {
            assert_eq!(command_slug(command), slug);
        }
    }

    /// Whole, the name of such a listing is longer than any file's may be, and
    /// a repository with it in cannot be checked out on Windows.
    #[test]
    fn a_listing_that_names_every_property_it_wants_has_a_name_a_file_can_have() {
        const LONG: &str = r#"
id: long_os
name: Long OS
policy:
  read_only: ['^/interface wireless print\b']
radio:
  stacks: {wireless: {}}
collect:
  radio:
    - command: /interface wireless print detail without-paging proplist=name,default-name,disabled,mode,ssid,band,channel-width,frequency,scan-list,country,distance
      stack: wireless
      parser: kv
      map: {interface: name, role: "'master'"}
    - command: /interface wireless print detail without-paging proplist=name,default-name,disabled,mode,ssid,band,channel-width,frequency,scan-list,country,tx-power
      stack: wireless
      merge_on: interface
      parser: kv
      map: {interface: name}
"#;
        let platform = Registry::empty().add(LONG, Origin::Builtin).unwrap();
        let steps = &platform.profile.collect[&Kind::Radio];
        // The two differ in their last word only. The checksums were worked
        // out elsewhere: captures that exist are called by them.
        for (step, name) in steps.iter().zip([
            "interface_wireless_print_detail_without-paging_proplist_name_default-na~0703fc7c",
            "interface_wireless_print_detail_without-paging_proplist_name_default-na~3c3350ff",
        ]) {
            assert_eq!(command_slug(&step.command), name);
            assert_eq!(name.len(), SLUG_LIMIT);
            assert_eq!(recorded_command(&platform, name), Ok(step.command.clone()));
        }
    }

    #[test]
    fn a_file_name_says_which_command_and_which_radio_its_output_is_of() {
        const RADIO_OS: &str = r#"
id: radio_os
name: Radio OS
policy:
  read_only: ['^show\b']
radio:
  stacks: {radio: {values: {interface: '[\w /.-]+'}}}
collect:
  radio:
    - {command: show radio brief, stack: radio, parser: kv, map: {interface: name, role: "'master'"}}
    - {command: "show radio {interface} status", stack: radio, per: row, merge_on: interface, parser: colon, map: {state: state}}
"#;
        let platform = Registry::empty().add(RADIO_OS, Origin::Builtin).unwrap();
        let status = "show radio {interface} status";
        // `0/1` and `0_1` can be two radios of one device.
        for (interface, name) in [
            ("wlan1", "show_radio_interface_status@wlan1"),
            ("0/1", "show_radio_interface_status@0%2F1"),
            ("0_1", "show_radio_interface_status@0_1"),
            ("Türm A", "show_radio_interface_status@T%C3%BCrm%20A"),
        ] {
            assert_eq!(row_slug(status, interface), name);
            assert_eq!(
                recorded_command(&platform, name),
                Ok(format!("show radio {interface} status"))
            );
        }
        assert_eq!(
            recorded_command(&platform, "show_radio_brief"),
            Ok("show radio brief".to_string())
        );
        for (name, reason) in [
            // Neither of the two is a command of the other form.
            (
                "show_radio_interface_status",
                "runs a command with this file name",
            ),
            (
                "show_radio_brief@wlan1",
                "runs a command with this file name",
            ),
            (
                "show_radio_interface_status@wlan1%3B",
                "never asks for this radio",
            ),
            ("show_radio_interface_status@", "never asks for this radio"),
            ("show_radio_interface_status@0%2", "two hexadecimal digits"),
        ] {
            let error = recorded_command(&platform, name).unwrap_err();
            assert!(error.contains(reason), "{name}: {error}");
        }
    }

    #[test]
    fn a_secret_is_taken_out_of_a_message_however_the_message_spells_it() {
        const SECRETIVE: &str = r#"
id: secretive_os
name: Secretive OS
config:
  secrets:
    - '\bpassphrase="(?P<secret>(?:[^"\\]|\\.)*)"'
    - '\bkey=(?P<secret>"[^"]*"|\S+)'
    - 'WPA-\w+'
    - '^(?P<secret>\S+) is the key$'
policy:
  read_only: ['^show\b']
collect:
  interfaces:
    - {command: show wireless interfaces, parser: kv, map: {name: name}}
"#;
        let mut registry = Registry::empty();
        let platform = registry.add(SECRETIVE, Origin::Builtin).unwrap();
        let escaped = r#"0 passphrase="a \"b\" horse""#;
        for (output, message, shown) in [
            // As it was printed; as the parser reads it, where `\"` is a
            // quote; and that inside JSON.
            (
                escaped,
                r#"first: 0 passphrase="a \"b\" horse""#,
                r#"first: 0 passphrase="********""#,
            ),
            (
                escaped,
                r#"cannot add 1 to a "b" horse"#,
                "cannot add 1 to ********",
            ),
            (
                escaped,
                r#"missing field `role` in {"mode":"a \"b\" horse"}"#,
                r#"missing field `role` in {"mode":"********"}"#,
            ),
            // The device wrapped the line and the parser joined it again.
            (
                "0 passphrase=\"correct\n   horse\"",
                "in {\"mode\":\"correct horse\"}",
                "in {\"mode\":\"******** ********\"}",
            ),
            // The whole match, where a pattern does not say which part.
            (
                "phrase WPA-horsebattery",
                "WPA-horsebattery is no number",
                "******** is no number",
            ),
            // Short, it is hidden where its key gives it away, and is any
            // number elsewhere.
            (
                "0 key=5180 frequency=5180",
                "first: 0 key=5180 frequency=5180",
                "first: 0 key=******** frequency=5180",
            ),
            // A mask in our own command would tell what is hidden.
            (
                "0 passphrase=\"wireless\"",
                "`show wireless interfaces`: first: 0 passphrase=\"wireless\"",
                "`show wireless interfaces`: first: 0 passphrase=\"********\"",
            ),
            // With no word in front of it, there is nothing to know a short one
            // by; and the pattern is written for one line of the output.
            (
                "one line\nab is the key\nab1cd is the key\nanother",
                "a table of ab1cd",
                "a table of ********",
            ),
            // However the device ends its lines.
            (
                "one line\r\nab1cd is the key\r\nanother",
                "a table of ab1cd",
                "a table of ********",
            ),
            // Nor by what is left of one when its escapes are read.
            (
                r#"0 passphrase="\"ab""#,
                r#"first: 0 passphrase="\"ab" in {"name":"ab"}"#,
                r#"first: 0 passphrase="********" in {"name":"ab"}"#,
            ),
            // Two that overlap leave nothing of either.
            (
                "0 key=horse-battery\n1 key=battery-staple",
                "in horse-battery-staple",
                "in ********",
            ),
            // One that begins like another, where only the shorter stands.
            (
                "0 key=horse\n1 key=horse-battery-staple",
                "in horse-battery/2 and horse-battery-staple",
                "in ********-battery/2 and ********",
            ),
            // One whose key another one begins with: that one hides the key too.
            (
                "0 passphrase=\"key=horse\"\n1 key=horse-battery",
                "in key=horse-battery",
                "in ********",
            ),
            // One that runs into itself.
            (
                "0 key=coco",
                "in cocococo and cococo",
                "in ******** and ********",
            ),
            // Our own words look like a secret here, and are none.
            (
                "0 key=horse-battery",
                "not in the `key=value` form; first: 0 key=horse-battery",
                "not in the `key=value` form; first: 0 key=********",
            ),
            // No value is no secret, and a mask is one already.
            (
                "0 passphrase=\"\" key=********",
                "first: 0 passphrase=\"\" key=********",
                "first: 0 passphrase=\"\" key=********",
            ),
        ] {
            assert_eq!(Secrets::of(&platform, [output]).hide(message), shown);
        }

        // The preview of a step quotes the output as well.
        let collector = Collector::new(registry.expressions());
        let listing = &platform.profile.collect[&Kind::Interfaces][0];
        let error = collector
            .map_output(&platform, listing, "0 R ether1 key=horse-battery\n")
            .unwrap_err();
        assert!(error.ends_with("first: 0 R ether1 key=********"), "{error}");
    }

    /// Junos has a pattern for the value in quotes and one for the value
    /// without them, and the second takes the quote and the semicolon along.
    /// What a parser makes of the line has neither.
    #[test]
    fn a_secret_is_hidden_as_every_pattern_that_finds_it_has_it() {
        let (registry, _) = Registry::builtin();
        for (profile, output) in [
            ("juniper_junos", "encrypted-password \"$1$horse$battery\";"),
            ("juniper_junos", "encrypted-password $1$horse$battery;"),
            ("linux", "secret=\"$1$horse$battery\", user=admin"),
        ] {
            let platform = registry.get(profile).expect("a built-in profile");
            let secrets = Secrets::of(&platform, [output]);
            for (message, shown) in [
                ("`$1$horse$battery` is no number", "`********` is no number"),
                (
                    r#"in {"mode":"$1$horse$battery"}"#,
                    r#"in {"mode":"********"}"#,
                ),
            ] {
                assert_eq!(secrets.hide(message), shown, "{profile}: {output}");
            }
            let quoted = secrets.hide(&format!("first: {output}"));
            assert!(!quoted.contains("horse"), "{quoted}");
        }
    }

    /// The patterns that ship for the IOS family end in `$`, and a secret is
    /// seldom on the last line of what a device prints.
    #[tokio::test]
    async fn a_secret_at_the_end_of_any_line_is_hidden_not_only_on_the_last() {
        for more in ["", "\n", "\n and more\n", "\r\n and more\r\n"] {
            let snapshot = read_policies(&format!("tunnel key 7 0822455D0A16{more}")).await;
            let message = failure(&snapshot);
            assert!(message.contains("tunnel key 7 ********"), "{message}");
            let said = format!("{:?}{:?}", snapshot.problems, snapshot.steps);
            assert!(!said.contains("0822455D0A16"), "{said}");
        }
    }

    #[test]
    fn a_secret_is_hidden_wherever_the_cut_of_a_message_falls() {
        let platform = Registry::empty()
            .add(
                "id: a\nname: A\nconfig: {secrets: ['key=(?P<secret>\\S+)']}\n",
                Origin::Builtin,
            )
            .unwrap();
        // One that the cut goes through, and one longer than any message.
        for secret in ["correct-horse", &"horse".repeat(MESSAGE_LIMIT)] {
            let secrets = Secrets::of(&platform, [format!("0 key={secret}").as_str()]);
            for before in MESSAGE_LIMIT - 20..MESSAGE_LIMIT + 2 {
                // As the device says it, and as we do, without its key.
                for key in ["key=", ""] {
                    let message = format!("{}{key}{secret} and more", "é".repeat(before));
                    let shown = secrets.hide(&message);
                    assert!(
                        !shown.contains("cor") && !shown.contains("hor"),
                        "{before} before {key}: {shown}"
                    );
                    let (text, _) = shown.split_once('…').expect("it was cut");
                    let begins = before + key.len();
                    let after = MESSAGE_LIMIT.saturating_sub(begins + secret.len());
                    assert_eq!(
                        text.chars().count(),
                        MESSAGE_LIMIT.min(begins + MASK.len() + after),
                        "{before} before {key}"
                    );
                }
            }
        }
        // The note counts what is not shown of the message.
        let secrets = Secrets::of(&platform, ["key=correct-horse"]);
        let message = format!("correct-horse{}", "é".repeat(MESSAGE_LIMIT));
        assert_eq!(
            secrets.hide(&message),
            format!(
                "{MASK}{}… (13 more characters)",
                "é".repeat(MESSAGE_LIMIT - 13)
            )
        );
    }

    /// Against the plain way of doing it, one secret after another, which a
    /// device that prints thousands of them would make too slow.
    #[test]
    fn what_a_message_shows_is_all_that_no_secret_covers() {
        let platform = Registry::empty()
            .add(
                "id: a\nname: A\nconfig: {secrets: ['k=(?P<secret>\\S+)']}\n",
                Origin::Builtin,
            )
            .unwrap();
        // The same texts on every run, of few letters: secrets that begin with
        // one another, overlap, and stand behind their key or without it.
        let mut state = 0x2545_f491_u32;
        let mut text = |longest: u32| {
            let mut next = |below: u32| {
                state ^= state << 13;
                state ^= state >> 17;
                state ^= state << 5;
                state % below
            };
            let pieces = ["a", "a", "b", "k=", "\"", "\\", "é", " "];
            (0..next(longest))
                .map(|_| pieces[next(8) as usize])
                .collect::<String>()
        };
        for round in 0..500 {
            let row = (1..12).map(|length| "a".repeat(length)).skip(round % 12);
            let output: String = (0..6)
                .map(|_| text(9))
                .chain(row)
                .map(|secret| format!("k={secret}\n"))
                .collect();
            let secrets = Secrets::of(&platform, [output.as_str()]);
            let message = text(40);
            let mut covered = vec![false; message.len()];
            for one in &secrets.spelled {
                for (at, _) in message.char_indices() {
                    if message[at..].starts_with(&one.said) {
                        covered[at + one.stays..at + one.said.len()].fill(true);
                    }
                }
            }
            let plain: Vec<u8> = message
                .bytes()
                .zip(covered)
                .filter_map(|(byte, covered)| (!covered).then_some(byte))
                .collect();
            let shown = secrets.hide(&message);
            assert_eq!(
                shown.replace(MASK, "").into_bytes(),
                plain,
                "{message:?} became {shown:?} beside {output:?}"
            );
        }
    }

    /// The built-in profile whose QoS read these tests are about.
    fn cisco_ios() -> (Collector, Arc<Platform>) {
        let (registry, errors) = Registry::builtin();
        assert_eq!(errors, vec![], "the built-in profiles load");
        let platform = registry.get("cisco_ios").expect("cisco_ios is built in");
        (Collector::new(registry.expressions()), platform)
    }

    #[tokio::test]
    async fn no_policy_is_an_empty_table_and_a_refused_read_is_no_table() {
        let (collector, ios) = cisco_ios();

        // A device with nothing attached answers with nothing. That is a
        // read that worked: zero rows, and no problem.
        let mut bare = Recorded::new().with("show policy-map interface", "");
        let snapshot = collector.collect(&mut bare, &ios, &[Kind::Qos]).await;
        assert_eq!(snapshot.qos, Some(vec![]));
        assert_eq!(snapshot.rows(Kind::Qos), Some(vec![]));
        assert!(snapshot.has(Kind::Qos));
        assert_eq!(snapshot.problems, vec![]);

        // A device that refuses the command has told us nothing about its
        // policies, and the snapshot must not look as if it had none.
        let mut refusing = Recorded::new();
        let snapshot = collector.collect(&mut refusing, &ios, &[Kind::Qos]).await;
        assert_eq!(snapshot.qos, None);
        assert_eq!(snapshot.rows(Kind::Qos), None);
        assert!(!snapshot.has(Kind::Qos));
        assert_eq!(codes(&snapshot, Kind::Qos), vec![ProblemCode::Failed]);

        // A platform without the read is a third thing again.
        let (collector, acme) = platform();
        let mut any = Recorded::new();
        let snapshot = collector.collect(&mut any, &acme, &[Kind::Qos]).await;
        assert_eq!(snapshot.qos, None);
        assert_eq!(codes(&snapshot, Kind::Qos), vec![ProblemCode::Unsupported]);
        assert!(any.commands_run().is_empty());
    }

    #[tokio::test]
    async fn output_the_qos_template_cannot_place_fails_the_read_whole() {
        let (collector, platform) = cisco_ios();
        // The second class starts where nothing in a policy does, so its
        // place in the tree cannot be told. Reading on would file its
        // counters under a guess, so the read stops — and the class that
        // could be read is not kept either, because a table that leaves a
        // class out without saying so is worse than none.
        let output = " GigabitEthernet0/1\n\n  Service-policy output: WAN\n\n    Class-map: VOICE (match-all)\n      10 packets, 800 bytes\n  Class-map: VIDEO (match-all)\n      20 packets, 1600 bytes\n";
        let mut device = Recorded::new().with("show policy-map interface", output);
        let snapshot = collector
            .collect(&mut device, &platform, &[Kind::Qos])
            .await;
        assert_eq!(snapshot.qos, None);
        assert_eq!(codes(&snapshot, Kind::Qos), vec![ProblemCode::Failed]);
        let message = &snapshot.problems[0].message;
        assert!(
            message.contains("at an indentation this profile does not know")
                && message.contains("Class-map: VIDEO"),
            "{message}"
        );
    }

    /// What `cisco_ios` makes of an answer to `show policy-map interface`.
    async fn read_policies(output: &str) -> Snapshot {
        let (collector, platform) = cisco_ios();
        let mut device = Recorded::new().with("show policy-map interface", output);
        collector
            .collect(&mut device, &platform, &[Kind::Qos])
            .await
    }

    /// The one problem a failed QoS read reports.
    fn failure(snapshot: &Snapshot) -> &str {
        assert_eq!(snapshot.qos, None, "{:?}", snapshot.problems);
        assert_eq!(codes(snapshot, Kind::Qos), vec![ProblemCode::Failed]);
        &snapshot.problems[0].message
    }

    #[tokio::test]
    async fn an_answer_that_is_not_a_listing_of_policies_is_not_read_as_no_policy() {
        // All hand-written. A device that says something this profile does
        // not understand has not said that nothing is attached.
        let message = read_policies("QoS statistics are not available on this platform\n").await;
        assert!(
            failure(&message).contains("does not begin with the name of an interface"),
            "{:?}",
            message.problems
        );

        // What may stand before the first interface without being one: the
        // two lines of `exec prompt timestamp`, and a log message that
        // reached the terminal.
        let preamble = "Load for five secs: 1%/0%; one minute: 1%; five minutes: 1%\nTime source is NTP, 10:11:12.123 UTC Mon Nov 23 2026\n\n*Nov 23 10:11:12.001: %LINK-3-UPDOWN: Interface GigabitEthernet0/2, changed state to up\n";
        let nothing_attached = read_policies(preamble).await;
        assert_eq!(nothing_attached.qos, Some(vec![]));
        assert_eq!(nothing_attached.problems, vec![]);
        let attached = format!(
            "{preamble} GigabitEthernet0/1\n\n  Service-policy output: WAN\n\n    Class-map: class-default (match-any)\n      10 packets, 800 bytes\n"
        );
        let snapshot = read_policies(&attached).await;
        assert_eq!(snapshot.problems, vec![]);
        assert_eq!(snapshot.qos.as_ref().map(Vec::len), Some(1));
        // A router whose clock was never set words the second line otherwise.
        let unset_clock = read_policies(
            "Load for five secs: 0%/0%; one minute: 0%; five minutes: 0%\nNo time source, *00:11:35.455 UTC Mon Mar 1 1993\n",
        )
        .await;
        assert_eq!(unset_clock.qos, Some(vec![]));
        assert_eq!(unset_clock.problems, vec![]);

        // A log message is no part of the listing wherever it lands, also
        // between a policer's counter and the action on the line after it.
        let whole = include_str!(
            "../tests/profiles/cisco_ios/captures/qos-lab-policed-input/show_policy-map_interface.txt"
        );
        let interrupted = whole.replace(
            "          drop\n",
            "*Nov 23 10:11:12.001: %SYS-5-CONFIG_I: Configured from console by admin on vty0\n          drop\n",
        );
        assert_ne!(interrupted, whole);
        assert_eq!(
            read_policies(&interrupted).await.qos,
            read_policies(whole).await.qos
        );
    }

    #[tokio::test]
    async fn a_class_is_never_filed_under_a_name_it_was_not_printed_under() {
        // All hand-written. Each answer is missing one of the three lines
        // that say where a class belongs; before, the classes were filed
        // under whatever had been named last (or under no interface at all).
        let class = "    Class-map: B (match-all)\n      2 packets, 200 bytes\n";
        let mut wrong: Vec<String> = Vec::new();
        let first = " GigabitEthernet0/1\n\n  Service-policy output: FIRST\n\n    Class-map: A (match-all)\n      1 packets, 100 bytes\n\n";
        for (output, expected) in [
            (
                format!("  Service-policy output: FIRST\n\n{class}"),
                "does not begin with the name of an interface",
            ),
            (
                format!("{first} GigabitEthernet0/2\n\n{class}"),
                "a class before the policy of its interface is named",
            ),
            (
                format!("{first}  Service-policy input:\n\n{class}"),
                "without the name of a policy",
            ),
            (
                format!(" GigabitEthernet0/2\n\n  Service-policy input:\n\n{class}"),
                "followed by something other than `Service-policy input|output: NAME`",
            ),
            (
                format!("{first}      Service-policy :\n\n    {class}"),
                "a `Service-policy :` line without the name of a policy",
            ),
            (
                // Four tabs are not four columns: a tab has no column.
                format!("{first}\t\t\t\tClass-map: B (match-all)\n"),
                "at an indentation this profile does not know",
            ),
            (
                // The line ends before it says how the class matches.
                format!("{first}    Class-map: B"),
                "a class whose line is incomplete",
            ),
        ] {
            let snapshot = read_policies(&output).await;
            let refused = snapshot.qos.is_none()
                && snapshot
                    .problems
                    .iter()
                    .any(|problem| problem.message.contains(expected));
            if !refused {
                wrong.push(format!(
                    "expected `{expected}`, got {:?} and {:?}",
                    snapshot.qos, snapshot.problems
                ));
            }
        }
        // All of them, so that one that is read does not hide the next.
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }

    #[tokio::test]
    async fn a_number_is_not_read_from_a_line_that_ends_inside_it() {
        // The simulator's shaped uplink (synthetic), cut in the middle of
        // the shaper's rate: `cir 5000` of `cir 5000000, bc 20000, be 20000`.
        let whole = include_str!(
            "../tests/profiles/cisco_ios/captures/qos-lab-shaped-uplink/show_policy-map_interface.txt"
        );
        let at = whole.find("cir 5000000,").expect("the shaper's line") + "cir 5000".len();
        let snapshot = read_policies(&whole[..at]).await;
        assert_eq!(snapshot.problems, vec![]);
        let classes = snapshot.qos.as_ref().unwrap();
        assert_eq!(classes.len(), 1);
        assert_eq!(
            classes[0].rate_bps, None,
            "5000 is the beginning of 5000000"
        );
        // What stood on whole lines before the cut is read as it is.
        assert_eq!(classes[0].queue_dropped_packets, Some(2031));
        assert_eq!(
            read_policies(whole).await.qos.unwrap()[0].rate_bps,
            Some(5_000_000)
        );
    }

    #[tokio::test]
    async fn a_class_further_in_than_any_policy_announced_for_it_is_the_attached_policys() {
        // Hand-written. The first interface has three levels; on the second
        // the attached policy is shown as far in as the innermost of them,
        // and nothing announces a policy inside it. Its class used to be
        // filed under the innermost policy of the interface before.
        let output = " GigabitEthernet0/1\n\n  Service-policy output: TOP\n\n    Class-map: A (match-all)\n      1 packets, 100 bytes\n      Service-policy : MID\n        Class-map: B (match-all)\n          2 packets, 200 bytes\n          Service-policy : LEAF\n            Class-map: C (match-all)\n              3 packets, 300 bytes\n\n GigabitEthernet0/2\n\n  Service-policy output: OTHER\n\n            Class-map: D (match-all)\n              4 packets, 400 bytes\n\n GigabitEthernet0/3\n\n  Service-policy output: THIRD\n\n    Class-map: E (match-all)\n      5 packets, 500 bytes\n      Service-policy : INNER\n            Class-map: F (match-all)\n              6 packets, 600 bytes\n";
        let snapshot = read_policies(output).await;
        assert_eq!(snapshot.problems, vec![]);
        let place = |class: &str, policy: &str, parent: Option<&str>| {
            (
                class.to_string(),
                policy.to_string(),
                parent.map(str::to_string),
            )
        };
        assert_eq!(
            tree(&snapshot),
            [
                place("A", "TOP", None),
                place("B", "MID", Some("A")),
                place("C", "LEAF", Some("B")),
                place("D", "OTHER", None),
                place("E", "THIRD", None),
                // Announced one level in, shown two levels in: still INNER's.
                place("F", "INNER", Some("E")),
            ]
        );
        assert_eq!(
            snapshot.qos.as_ref().unwrap()[3].interface,
            "GigabitEthernet0/2"
        );
    }

    #[tokio::test]
    async fn a_class_that_counts_packets_alone_does_not_take_the_bytes_of_a_match_statement() {
        // Hand-written: the class line of the Catalyst 6500 sample in
        // Cisco's reference (`N packets`, no bytes) above match statements
        // that count both, as older releases print them for match-any.
        let output = " GigabitEthernet3/1\n\n  Service-policy input: in1\n\n    Class-map: p1 (match-any)\n      12 packets\n      Match:  precedence 1\n        7 packets, 700 bytes\n        5 minute rate 0 bps\n      Match:  precedence 2\n        5 packets, 500 bytes\n        5 minute rate 0 bps\n";
        let snapshot = read_policies(output).await;
        assert_eq!(snapshot.problems, vec![]);
        let classes = snapshot.qos.as_ref().unwrap();
        assert_eq!(
            (classes[0].packets, classes[0].bytes),
            (Some(12), None),
            "700 is the first match statement's, not the class's"
        );
    }

    #[tokio::test]
    async fn counters_in_the_upper_half_of_64_bits_are_read_exactly_or_not_at_all() {
        // Hand-written, with numbers no interface has ever counted: what
        // matters is that none of them comes out as a different number.
        let output = " TenGigabitEthernet1/1/1\n\n  Service-policy output: BIG\n\n    Class-map: HUGE (match-all)\n      18446744073709551615 packets, 18446744073709551614 bytes\n      5 minute offered rate 9999999999 bps, drop rate 4294967296 bps\n      Match: any\n      Queueing\n      queue limit 64 packets\n      (queue depth/total drops/no-buffer drops) 4294967296/9300000000000000001/0\n      (pkts output/bytes output) 1/1\n      shape (average) cir 100000000000, bc 400000000, be 400000000\n      police:\n          cir 40000000000 bps, bc 1250000000 bytes\n        conformed 9007199254740993 packets, 9007199254740995 bytes; actions:\n          transmit\n        exceeded 9300000000000000003 packets, 18446744073709551001 bytes; actions:\n          drop\n        conformed 65000 bps, exceed 98000 bps\n\n    Class-map: class-default (match-any)\n      4294967296 packets, 281474976710656 bytes\n      5 minute offered rate 0 bps, drop rate 0 bps\n      Match: any\n      Priority: 40000000 kbps, burst bytes 1500, b/w exceed drops: 9007199254740993\n";
        let snapshot = read_policies(output).await;
        let classes = snapshot.qos.as_ref().expect("the rows are kept");
        let huge = &classes[0];
        assert_eq!(huge.packets, Some(u64::MAX));
        assert_eq!(huge.bytes, Some(u64::MAX - 1));
        assert_eq!(huge.rate_bps, Some(100_000_000_000));
        assert_eq!(huge.queued_packets, Some(4_294_967_296));
        // Both beyond 2^63, where a float is 2048 wide.
        assert_eq!(huge.queue_dropped_packets, Some(9_300_000_000_000_000_001));
        assert_eq!(huge.police_dropped_packets, Some(9_300_000_000_000_000_003));
        // Their sum does not fit in 64 bits. It is left out and reported,
        // not replaced by the largest number that does fit.
        assert_eq!(huge.dropped_packets, None);
        assert_eq!(codes(&snapshot, Kind::Qos), vec![ProblemCode::Partial]);
        assert!(
            snapshot.problems[0]
                .message
                .contains("map.dropped_packets: number out of range"),
            "{:?}",
            snapshot.problems
        );
        let default = &classes[1];
        assert_eq!(default.rate_bps, Some(40_000_000_000));
        // 2^53 + 1, which a float cannot hold.
        assert_eq!(default.queue_dropped_packets, Some(9_007_199_254_740_993));
        assert_eq!(default.dropped_packets, Some(9_007_199_254_740_993));
    }

    #[tokio::test]
    async fn the_rows_of_an_old_wred_table_are_not_taken_for_a_circuit_below_the_interface() {
        // Hand-written after the first sample of Cisco's reference (the
        // layout before hierarchical queueing, WRED table at the left
        // margin), with a table by DSCP instead of by precedence: its rows
        // begin `af11`, `cs1`, which look like the name of an interface.
        let output = " Serial3/1\n  Service-policy output: mypolicy\n    Class-map: silver (match-all)\n      0 packets, 0 bytes\n      5 minute offered rate 0 bps, drop rate 0 bps\n      Match: ip precedence 1\n      Weighted Fair Queueing\n        Output Queue: Conversation 266\n        Bandwidth 80 (kbps)\n        (pkts matched/bytes matched) 0/0\n        (depth/total drops/no-buffer drops) 0/7/0\n         exponential weight: 9\n         mean queue depth: 0\ndscp      Transmitted       Random drop      Tail drop    Minimum Maximum  Mark\n          pkts/bytes        pkts/bytes       pkts/bytes    thresh  thresh  prob\naf11          0/0               3/300            4/400         20      40  1/10\ncs1           0/0               0/0              0/0           24      40  1/10\ndefault       0/0               0/0              0/0           26      40  1/10\n    Class-map: class-default (match-any)\n      9 packets, 900 bytes\n      5 minute offered rate 0 bps, drop rate 0 bps\n      Match: any\n";
        let snapshot = read_policies(output).await;
        assert_eq!(snapshot.problems, vec![]);
        let classes = snapshot.qos.as_ref().unwrap();
        assert_eq!(
            classes
                .iter()
                .map(|class| (
                    class.class.as_str(),
                    class.interface.as_str(),
                    class.rate_bps,
                    class.queue_dropped_packets,
                    class.packets
                ))
                .collect::<Vec<_>>(),
            vec![
                ("silver", "Serial3/1", Some(80_000), Some(7), Some(0)),
                ("class-default", "Serial3/1", None, None, Some(9)),
            ]
        );
        // A real circuit below the interface is still refused.
        let dlci = read_policies(" Serial3/1.1: DLCI 201 -\n  Service-policy output: X\n").await;
        assert!(
            failure(&dlci).contains("a policy attached below the interface"),
            "{:?}",
            dlci.problems
        );
    }

    /// Every number of a row, in a fixed order.
    fn numbers(class: &QosClass) -> [Option<u64>; 10] {
        [
            class.rate_bps,
            class.packets,
            class.bytes,
            class.dropped_packets,
            class.dropped_bytes,
            class.queue_dropped_packets,
            class.police_dropped_packets,
            class.queued_packets,
            class.offered_rate_bps,
            class.drop_rate_bps,
        ]
    }

    /// Whether `cut`, read from an answer that was cut short, says anything
    /// the whole answer does not: every class it has must stand where the
    /// whole answer puts it, and every number must be the whole answer's or
    /// be absent.
    fn says_nothing_else(cut: &[QosClass], whole: &[QosClass]) -> Result<(), String> {
        if cut.len() > whole.len() {
            return Err(format!(
                "{} classes, the whole has {}",
                cut.len(),
                whole.len()
            ));
        }
        for (cut, whole) in cut.iter().zip(whole) {
            let place = |class: &QosClass| {
                (
                    class.interface.clone(),
                    class.direction,
                    class.policy.clone(),
                    class.class.clone(),
                    class.parent.clone(),
                )
            };
            if place(cut) != place(whole) {
                return Err(format!("{:?} is not {:?}", place(cut), place(whole)));
            }
            for (cut_number, whole_number) in numbers(cut).iter().zip(numbers(whole)) {
                if cut_number.is_some() && *cut_number != whole_number {
                    return Err(format!(
                        "{}: {cut_number:?} where the whole answer has {whole_number:?}",
                        cut.class
                    ));
                }
            }
        }
        Ok(())
    }

    #[tokio::test]
    async fn an_answer_cut_short_never_turns_into_a_different_number() {
        // The session only hands over an answer that ended in a prompt, so
        // this should not happen; if it ever does, a wrong counter must not
        // be what comes of it. The samples are the simulator's two and the
        // hand-written three-level one (all synthetic; see their SOURCE.md).
        let samples = [
            include_str!(
                "../tests/profiles/cisco_ios/captures/qos-lab-policed-input/show_policy-map_interface.txt"
            ),
            include_str!(
                "../tests/profiles/cisco_ios/captures/qos-lab-shaped-uplink/show_policy-map_interface.txt"
            ),
            include_str!(
                "../tests/profiles/cisco_ios/captures/qos-synthetic-three-levels/show_policy-map_interface.txt"
            ),
        ];
        let (collector, platform) = cisco_ios();
        let mut failed = 0;
        let mut read = 0;
        for sample in samples {
            let mut device = Recorded::new().with("show policy-map interface", sample);
            let whole = collector
                .collect(&mut device, &platform, &[Kind::Qos])
                .await
                .qos
                .expect("the whole sample is read");
            // Cut after every line, and (for the first, shortest sample)
            // after every character.
            let every_character = sample.len() < 1_000;
            for (at, character) in sample.char_indices() {
                if !every_character && character != '\n' {
                    continue;
                }
                let prefix = &sample[..at];
                let mut device = Recorded::new().with("show policy-map interface", prefix);
                let snapshot = collector
                    .collect(&mut device, &platform, &[Kind::Qos])
                    .await;
                let Some(cut) = &snapshot.qos else {
                    assert_eq!(codes(&snapshot, Kind::Qos), vec![ProblemCode::Failed]);
                    failed += 1;
                    continue;
                };
                read += 1;
                if let Err(difference) = says_nothing_else(cut, &whole) {
                    panic!(
                        "cut after {at} characters ({:?}): {difference}",
                        prefix.lines().last().unwrap_or("")
                    );
                }
            }
        }
        // Both things happen: a cut in the middle of a line that cannot be
        // read is an error, a cut between lines leaves rows with less in them.
        assert!(failed > 20 && read > 100, "{failed} failed, {read} read");
    }

    #[tokio::test]
    async fn a_policer_whose_action_did_not_arrive_has_not_dropped_nothing() {
        // The simulator's policer sample (synthetic), cut after the line
        // that counts the exceeding packets and before the one that says
        // they are dropped. Before, this read as a policer that drops
        // nothing: 0 where the whole answer says 4687.
        let whole = include_str!(
            "../tests/profiles/cisco_ios/captures/qos-lab-policed-input/show_policy-map_interface.txt"
        );
        let at = whole.find("          drop\n").expect("the action line");
        let snapshot = read_policies(&whole[..at]).await;
        assert_eq!(snapshot.problems, vec![]);
        let class = &snapshot.qos.as_ref().unwrap()[0];
        assert_eq!(class.packets, Some(7812));
        assert_eq!(class.police_dropped_packets, None);
        assert_eq!(class.dropped_packets, None);
        assert_eq!(class.dropped_bytes, None);
        // The whole answer, for comparison.
        let snapshot = read_policies(whole).await;
        let class = &snapshot.qos.as_ref().unwrap()[0];
        assert_eq!(class.police_dropped_packets, Some(4687));
        assert_eq!(class.dropped_bytes, Some(3_750_000));
    }

    #[tokio::test]
    async fn what_a_device_printed_is_quoted_in_a_problem_only_up_to_a_limit() {
        // A class line no rule can place is quoted in the error. This one is
        // 300 000 characters long.
        let line = format!("Class-map: {} (match-all)", "A".repeat(300_000));
        let output = format!(" GigabitEthernet0/0\n\n  Service-policy output: X\n\n{line}\n");
        let snapshot = read_policies(&output).await;
        let message = failure(&snapshot);
        assert!(
            message.contains("Input Line: Class-map: AAAA"),
            "{}",
            &message[..300]
        );
        assert!(
            message.ends_with(" more characters)"),
            "{}",
            &message[message.len() - 60..]
        );
        assert!(message.chars().count() < MESSAGE_LIMIT + 40);
        let step_error = snapshot.steps[0].error.as_deref().expect("the step failed");
        assert!(step_error.chars().count() < MESSAGE_LIMIT + 40);

        // A message that fits is left as it is, whatever it is made of.
        let no_secrets = Secrets { spelled: vec![] };
        let short = "é".repeat(MESSAGE_LIMIT);
        assert_eq!(no_secrets.hide(&short), short);
        let long = no_secrets.hide(&"é".repeat(MESSAGE_LIMIT + 3));
        assert!(
            long.ends_with("é… (3 more characters)"),
            "{}",
            &long[long.len() - 40..]
        );
    }

    #[tokio::test]
    async fn a_queue_listing_printed_as_a_table_is_a_failed_read_not_an_empty_one() {
        // Hand-written. `mikrotik_routeros` asks for `print stats detail`;
        // should a release answer with a table all the same, its rows carry
        // no `key=value` and the parser reads none of them.
        let (registry, errors) = Registry::builtin();
        assert_eq!(errors, vec![]);
        let platform = registry.get("mikrotik_routeros").expect("built in");
        let collector = Collector::new(registry.expressions());
        let simple = "/queue simple print stats detail without-paging";
        let tree = "/queue tree print stats detail without-paging";
        let table = "Flags: X - disabled, I - invalid \n #   NAME    PARENT  PACKET-MARK  RATE  PACKET-RATE  QUEUED-BYTES  QUEUED-PACKETS  BYTES  PACKETS  DROPPED\n 0   wan-up  ether1  all          0     0            0             0               1000   10       1\n";
        let legend = "Flags: X - disabled, I - invalid \n";

        let mut device = Recorded::new().with(simple, table).with(tree, table);
        let snapshot = collector
            .collect(&mut device, &platform, &[Kind::Qos])
            .await;
        assert_eq!(
            snapshot.qos, None,
            "queues exist, so this is not `no queues`"
        );
        assert_eq!(codes(&snapshot, Kind::Qos), vec![ProblemCode::Failed]);
        assert!(
            snapshot.problems[0]
                .message
                .contains("not in the `key=value` form this parser reads")
                && snapshot.problems[0].message.contains("0   wan-up  ether1"),
            "{:?}",
            snapshot.problems
        );

        // No queues at all is still an empty table and no problem.
        let mut device = Recorded::new().with(simple, legend).with(tree, legend);
        let snapshot = collector
            .collect(&mut device, &platform, &[Kind::Qos])
            .await;
        assert_eq!(snapshot.qos, Some(vec![]));
        assert_eq!(snapshot.problems, vec![]);
    }

    #[tokio::test]
    async fn neither_half_is_read_from_a_queue_counter_that_is_not_a_pair() {
        // Hand-written. A simple queue counts `upload/download`; a value of
        // any other shape used to give up its first or its last number as
        // one of the halves.
        let (registry, errors) = Registry::builtin();
        assert_eq!(errors, vec![]);
        let platform = registry.get("mikrotik_routeros").expect("built in");
        let collector = Collector::new(registry.expressions());
        let simple = " 0    name=\"odd\" target=ether3 bytes=1 packets=3/4/5 dropped=/6 queued-packets=7/ \n 1    name=\"even\" target=ether4 bytes=10/20 packets=30/40 dropped=50/60 queued-packets=70/80 \n";
        let mut device = Recorded::new()
            .with("/queue simple print stats detail without-paging", simple)
            .with(
                "/queue tree print stats detail without-paging",
                "Flags: X - disabled, I - invalid \n",
            );
        let snapshot = collector
            .collect(&mut device, &platform, &[Kind::Qos])
            .await;
        assert_eq!(snapshot.problems, vec![]);
        let read: Vec<_> = snapshot
            .qos
            .as_ref()
            .unwrap()
            .iter()
            .map(|queue| {
                (
                    queue.class.as_str(),
                    queue.direction.as_str(),
                    [
                        queue.bytes,
                        queue.packets,
                        queue.dropped_packets,
                        queue.queued_packets,
                    ],
                )
            })
            .collect();
        assert_eq!(
            read,
            vec![
                ("odd", "in", [None; 4]),
                ("even", "in", [Some(10), Some(30), Some(50), Some(70)]),
                ("odd", "out", [None; 4]),
                ("even", "out", [Some(20), Some(40), Some(60), Some(80)]),
            ]
        );
    }

    /// (class, policy, parent) of every row, in order.
    fn tree(snapshot: &Snapshot) -> Vec<(String, String, Option<String>)> {
        snapshot
            .qos
            .as_ref()
            .unwrap_or_else(|| panic!("no qos table: {:?}", snapshot.problems))
            .iter()
            .map(|class| {
                (
                    class.class.clone(),
                    class.policy.clone(),
                    class.parent.clone(),
                )
            })
            .collect()
    }

    #[tokio::test]
    async fn the_policy_tree_is_read_the_same_whichever_column_the_output_starts_in() {
        let (collector, platform) = cisco_ios();
        // Hand-written, three levels deep; see the case's SOURCE.md.
        let standard = include_str!(
            "../tests/profiles/cisco_ios/captures/qos-synthetic-three-levels/show_policy-map_interface.txt"
        );
        let mut device = Recorded::new().with("show policy-map interface", standard);
        let expected = tree(
            &collector
                .collect(&mut device, &platform, &[Kind::Qos])
                .await,
        );
        assert_eq!(
            expected[..6],
            [
                ("SITE-A", "TOP", None),
                ("DATA", "MID", Some("SITE-A")),
                ("GOLD", "LEAF", Some("DATA")),
                ("class-default", "LEAF", Some("DATA")),
                ("class-default", "MID", Some("SITE-A")),
                ("class-default", "TOP", None),
            ]
            .map(|(class, policy, parent)| (
                class.to_string(),
                policy.to_string(),
                parent.map(str::to_string)
            ))
        );

        // IOS does not start every policy in the same column (a port-channel
        // subinterface is shown one further in), so everything below the
        // interface line is moved as a block: one column out, up to three in.
        for shift in [-1_i32, 1, 2, 3] {
            let mut device =
                Recorded::new().with("show policy-map interface", &moved(standard, shift));
            let snapshot = collector
                .collect(&mut device, &platform, &[Kind::Qos])
                .await;
            // Three columns in, the innermost of the three policies leaves
            // the columns a policy is looked for in. That is an error, not
            // a guess.
            if shift == 3 {
                assert_eq!(codes(&snapshot, Kind::Qos), vec![ProblemCode::Failed]);
                assert!(
                    snapshot.problems[0]
                        .message
                        .contains("nested deeper than three levels"),
                    "{:?}",
                    snapshot.problems
                );
                continue;
            }
            assert_eq!(snapshot.problems, vec![], "moved by {shift}");
            assert_eq!(tree(&snapshot), expected, "moved by {shift}");
        }
    }

    /// `output` with everything below each interface line moved `shift`
    /// columns to the right (to the left when negative).
    fn moved(output: &str, shift: i32) -> String {
        output
            .lines()
            .map(|line| {
                let is_interface = line.starts_with(' ') && !line.starts_with("  ");
                match shift {
                    _ if is_interface || line.is_empty() => line.to_string(),
                    -1 => line[1..].to_string(),
                    _ => format!("{}{line}", " ".repeat(shift as usize)),
                }
            })
            .map(|line| line + "\n")
            .collect()
    }

    #[tokio::test]
    async fn an_attached_policy_shown_further_in_is_not_taken_for_a_nested_one() {
        let (collector, platform) = cisco_ios();
        // The simulator's sample of a shaper with a queueing policy inside
        // it (synthetic), as it stands…
        let nested = include_str!(
            "../tests/profiles/cisco_ios/captures/qos-lab-shaped-uplink/show_policy-map_interface.txt"
        );
        // …and a flat policy on another interface.
        let flat = include_str!(
            "../tests/profiles/cisco_ios/captures/qos-lab-policed-input/show_policy-map_interface.txt"
        );
        let place = |class: &str, policy: &str, parent: Option<&str>| {
            (
                class.to_string(),
                policy.to_string(),
                parent.map(str::to_string),
            )
        };
        let nested_tree = [
            place("class-default", "WAN-EDGE", None),
            place("VOICE", "WAN-QUEUE", Some("class-default")),
            place("VIDEO", "WAN-QUEUE", Some("class-default")),
            place("class-default", "WAN-QUEUE", Some("class-default")),
        ];
        let flat_tree = [
            place("USERS", "LIMIT-USERS", None),
            place("class-default", "LIMIT-USERS", None),
        ];

        // Three columns further in, the attached policy's classes stand
        // where a nested policy's would. Nothing announced a nested policy,
        // so they are the attached policy's — and the policy that *is*
        // announced inside one of them is still told apart.
        let mut device = Recorded::new().with("show policy-map interface", &moved(nested, 3));
        let snapshot = collector
            .collect(&mut device, &platform, &[Kind::Qos])
            .await;
        assert_eq!(snapshot.problems, vec![]);
        assert_eq!(tree(&snapshot), nested_tree);

        // The same holds right after a policy that did have one inside it:
        // the name of that inner policy is not left standing for the next
        // attached policy to be filed under.
        let both = format!("{nested}\n{}", moved(flat, 3));
        let mut device = Recorded::new().with("show policy-map interface", &both);
        let snapshot = collector
            .collect(&mut device, &platform, &[Kind::Qos])
            .await;
        assert_eq!(snapshot.problems, vec![]);
        assert_eq!(tree(&snapshot), [&nested_tree[..], &flat_tree[..]].concat());
        let classes = snapshot.qos.as_ref().unwrap();
        assert_eq!(classes[4].interface, "GigabitEthernet0/0");
        assert_eq!(classes[3].interface, "GigabitEthernet0/1");
    }

    #[tokio::test]
    async fn a_priority_class_gives_its_drops_however_its_rate_is_worded() {
        let (collector, platform) = cisco_ios();
        // Hand-written. The second class's line is how IOS XE is remembered
        // to word `priority` without a rate; it is in no reference and no
        // recording, which is the point: a wording the profile has not seen
        // must not cost the class its drop counter.
        let output = " GigabitEthernet0/1\n\n  Service-policy output: WAN\n\n    Class-map: VOICE (match-any)\n      10 packets, 800 bytes\n      Priority: 10% (5000 kbps), burst bytes 125000, b/w exceed drops: 3\n\n    Class-map: SIGNAL (match-any)\n      20 packets, 1600 bytes\n      Priority: Strict, b/w exceed drops: 7\n";
        let mut device = Recorded::new().with("show policy-map interface", output);
        let snapshot = collector
            .collect(&mut device, &platform, &[Kind::Qos])
            .await;
        assert_eq!(snapshot.problems, vec![]);
        let classes = snapshot.qos.as_ref().unwrap();
        assert_eq!(
            classes
                .iter()
                .map(|class| (
                    class.class.as_str(),
                    class.rate_bps,
                    class.queue_dropped_packets,
                    class.dropped_packets
                ))
                .collect::<Vec<_>>(),
            vec![
                ("VOICE", Some(5_000_000), Some(3), Some(3)),
                // No rate was printed, so none is claimed.
                ("SIGNAL", None, Some(7), Some(7)),
            ]
        );
    }

    #[tokio::test]
    async fn a_qos_row_that_does_not_say_which_way_is_dropped_and_counted() {
        const DIRECTIONLESS: &str = r#"
id: qos_os
name: QoS OS
policy: {read_only: ['^show\b']}
collect:
  qos:
    - command: show queues
      parser: {regex: '(?m)^(?P<name>\S+) (?P<way>\S+) (?P<packets>\d+)$'}
      map: {class: name, direction: way, packets: packets}
"#;
        let mut registry = Registry::empty();
        let platform = registry.add(DIRECTIONLESS, Origin::User).unwrap();
        let collector = Collector::new(registry.expressions());
        let mut device = Recorded::new().with(
            "show queues",
            "voice out 10\nvideo sideways 20\nbulk input 30\n",
        );
        let snapshot = collector
            .collect(&mut device, &platform, &[Kind::Qos])
            .await;
        let classes = snapshot.qos.as_ref().expect("the other rows are kept");
        assert_eq!(
            classes
                .iter()
                .map(|class| (class.class.as_str(), class.direction, class.packets))
                .collect::<Vec<_>>(),
            vec![
                ("voice", crate::model::Direction::Out, Some(10)),
                ("bulk", crate::model::Direction::In, Some(30)),
            ]
        );
        assert_eq!(codes(&snapshot, Kind::Qos), vec![ProblemCode::Partial]);
        let message = &snapshot.problems[0].message;
        assert!(
            message.contains("1 of 3 rows did not fit the model") && message.contains("sideways"),
            "{message}"
        );
    }

    #[test]
    fn verbatim_interface_names_are_left_alone() {
        let names = Names::for_kind(Kind::Interfaces, InterfaceNames::Verbatim);
        let mut row = json!({"name": "vlan10"}).as_object().cloned().unwrap();
        names.canonicalise(&mut row);
        assert_eq!(row["name"], "vlan10");
        assert_ne!(
            names.match_key("name", &json!("vlan10")),
            names.match_key("name", &json!("Vlan10"))
        );

        let names = Names::for_kind(Kind::Vlans, InterfaceNames::Cisco);
        let mut row = json!({"name": "Gi0/1", "interfaces": ["Gi0/1", "Fa0/2"]})
            .as_object()
            .cloned()
            .unwrap();
        names.canonicalise(&mut row);
        assert_eq!(
            Value::Object(row),
            json!({"name": "Gi0/1", "interfaces": ["GigabitEthernet0/1", "FastEthernet0/2"]}),
            "a VLAN's own name is not an interface name"
        );
        let names = Names::for_kind(Kind::Interfaces, InterfaceNames::Cisco);
        assert_eq!(
            names.match_key("name", &json!("gi 0/1")),
            names.match_key("name", &json!("GigabitEthernet0/1"))
        );
    }

    #[tokio::test]
    async fn a_port_that_admits_only_tagged_frames_is_in_no_vlan_without_a_tag() {
        // The listings of the whole router beside the profile (7.16.2), with
        // the one word changed that the router prints for such a port.
        let (registry, _) = Registry::builtin();
        let platform = registry.get("mikrotik_routeros").unwrap();
        let collector = Collector::new(registry.expressions());
        macro_rules! listed {
            ($file:literal) => {
                include_str!(concat!(
                    "../tests/profiles/mikrotik_routeros/captures/chr-7.16.2/",
                    $file
                ))
            };
        }
        let ports = listed!("interface_bridge_port_print_detail.txt");
        let tagged_only = ports.replace(
            "pvid=30 frame-types=admit-all",
            "pvid=30 frame-types=admit-only-vlan-tagged",
        );
        assert_ne!(ports, tagged_only);
        // Its console cut a letter in two.
        let interfaces = String::from_utf8_lossy(include_bytes!(
            "../tests/profiles/mikrotik_routeros/captures/chr-7.16.2/interface_print_detail.txt"
        ))
        .replace("\r\n", "\n");
        for (ports, untagged) in [(ports, true), (tagged_only.as_str(), false)] {
            let mut device = Recorded::new()
                .with(
                    "/interface vlan print detail",
                    listed!("interface_vlan_print_detail.txt"),
                )
                .with("/interface print detail", &interfaces)
                .with("/interface list print detail", "")
                .with(
                    "/interface bridge print detail",
                    "0 R name=\"br-campus\" vlan-filtering=yes \n",
                )
                .with(
                    "/interface bridge vlan print detail",
                    listed!("interface_bridge_vlan_print_detail.txt"),
                )
                .with("/interface bridge port print detail", ports);
            let snapshot = collector
                .collect(&mut device, &platform, &[Kind::Vlans])
                .await;
            assert_eq!(snapshot.problems, vec![]);
            let vlans = snapshot.vlans.unwrap();
            let students = vlans.iter().find(|vlan| vlan.id == Some(30)).unwrap();
            let has = |ports: &[String]| ports.iter().any(|port| port == "access-b2");
            assert_eq!(
                (
                    has(&students.interfaces),
                    has(students.untagged.as_deref().unwrap_or_default())
                ),
                (untagged, untagged),
                "{students:?}"
            );
        }
    }

    #[tokio::test]
    async fn a_bridge_that_looks_at_no_tags_puts_nothing_in_a_vlan() {
        // RouterOS prints the table and a `pvid=1` for it all the same.
        let (registry, _) = Registry::builtin();
        let platform = registry.get("mikrotik_routeros").unwrap();
        let collector = Collector::new(registry.expressions());
        for (filtering, listed, port_vlan) in [("yes", 2, Some(20)), ("no", 0, None)] {
            let bridge = format!(" 0 R name=\"br1\" vlan-filtering={filtering} \n");
            let mut device = Recorded::new()
                .with(
                    "/interface print detail",
                    " 0 R name=\"ether2\" type=\"ether\" \n",
                )
                .with("/ip address print detail", "")
                .with("/ipv6 address print detail", "")
                .with("/interface vlan print detail", "")
                // What RouterOS before 6.36 says, which has no such lists.
                .with(
                    "/interface list print detail",
                    "bad command name list (line 1 column 12)",
                )
                .with("/interface bridge print detail", &bridge)
                .with(
                    "/interface bridge vlan print detail",
                    " 0   bridge=br1 vlan-ids=10 tagged=ether2 untagged=\"\" \n",
                )
                .with(
                    "/interface bridge port print detail",
                    " 0   interface=ether2 bridge=br1 pvid=20 frame-types=admit-all \n",
                );
            let snapshot = collector
                .collect(&mut device, &platform, &[Kind::Interfaces, Kind::Vlans])
                .await;
            assert_eq!(snapshot.problems, vec![], "{filtering}");
            assert_eq!(snapshot.vlans.unwrap().len(), listed, "{filtering}");
            assert_eq!(
                snapshot.interfaces.unwrap()[0].vlan,
                port_vlan,
                "{filtering}"
            );
        }
    }

    /// Written by hand from the forms Cisco documents for IOS and IOS XE, and
    /// the one a lab router prints. No real device was asked.
    #[tokio::test]
    async fn the_bindings_of_ios_are_read_in_each_of_their_forms() {
        let (registry, _) = Registry::builtin();
        let platform = registry.get("cisco_ios").unwrap();
        let collector = Collector::new(registry.expressions());
        let output = "\
Bindings from all pools not associated with VRF:
IP address          Client-ID/              Lease expiration        Type       State      Interface
                    Hardware address/
                    User name
10.1.10.11          0102.aa00.0000.11       Mar 01 2027 12:00 AM    Automatic  Active     Vlan10
10.1.10.12          02aa.0000.0012          Infinite                Manual
10.1.10.13          0063.6973.636f.2d30.    Mar 02 2027 06:30 PM    Automatic
                    3261.612e.3030.3030.
                    2e30.3031
10.1.10.14          0102.aa00.0000.14       Mar-01-2027_12:00AM     Automatic
";
        let mut device = Recorded::new().with("show ip dhcp binding", output);
        let snapshot = collector
            .collect(&mut device, &platform, &[Kind::Leases])
            .await;
        assert_eq!(snapshot.problems, vec![]);
        let leases = snapshot.leases.unwrap();
        let said: Vec<_> = leases
            .iter()
            .map(|lease| {
                (
                    lease.address.as_str(),
                    lease.mac.as_str(),
                    lease.state,
                    lease.reserved,
                    lease.expires.as_deref().unwrap_or_default(),
                    lease.interface.as_str(),
                )
            })
            .collect();
        use crate::model::LeaseState::{Active, Reserved};
        assert_eq!(
            said,
            [
                (
                    "10.1.10.11",
                    "02:aa:00:00:00:11",
                    Active,
                    false,
                    "Mar 01 2027 12:00 AM",
                    "Vlan10"
                ),
                (
                    "10.1.10.12",
                    "02:aa:00:00:00:12",
                    Reserved,
                    true,
                    "Infinite",
                    ""
                ),
                ("10.1.10.13", "", Active, false, "Mar 02 2027 06:30 PM", ""),
                (
                    "10.1.10.14",
                    "02:aa:00:00:00:14",
                    Active,
                    false,
                    "Mar-01-2027_12:00AM",
                    ""
                ),
            ]
        );
        assert_eq!(
            leases[2].client_id.as_deref(),
            Some("0063.6973.636f.2d30.3261.612e.3030.3030.2e30.3031")
        );

        let mut device = Recorded::new().with(
            "show ip dhcp binding",
            "Bindings from all pools not associated with VRF:\nIP address  Client-ID/  Lease expiration  Type\n10.1.10.11 in a form nobody knows at all\n",
        );
        let snapshot = collector
            .collect(&mut device, &platform, &[Kind::Leases])
            .await;
        assert!(snapshot.leases.is_none(), "{:?}", snapshot.leases);
        assert_eq!(codes(&snapshot, Kind::Leases), [ProblemCode::Failed]);
    }
}
