//! What must still be true after the change.
//!
//! The configuration is compared with the plan's own prediction — not with
//! "something changed", but with *exactly what was predicted* — and the
//! device's view of the network is compared with the one taken minutes
//! earlier over the same session: a neighbour that was there before must
//! still be there, an interface that was up must still be up unless the
//! change was meant to shut it down, and anything the operator asked the
//! device to be able to ping must still answer.
//!
//! A check that cannot be run (a platform that does not collect neighbours,
//! say) is reported as not run. It never passes by default, and it never
//! fails the change by itself.

use std::collections::{BTreeSet, VecDeque};

use nocturne_app::App;
use nocturne_app::AppError;
use nocturne_app::collect::{self, Problem, ProblemCode};
use nocturne_app::connect::Cli;
use nocturne_drivers::hier::{ConfigTree, Syntax};
use nocturne_drivers::ifname;
use nocturne_drivers::model::{Direction, Interface, Kind, Neighbor, QosClass, Route};
use nocturne_drivers::ping;
use nocturne_drivers::profile::ConfigSpec;
use regex::Regex;
use std::sync::LazyLock;

use crate::apart;
use crate::compare;
use crate::model::{Check, Intent, Plan, Verify};
use crate::redact::Hider;

/// The name of the check of the running configuration.
pub const CONFIGURATION: &str = "configuration";

/// The name of the check that says nothing could be read at all.
const STATE: &str = "state";

/// What the device looked like before the change.
#[derive(Clone, Debug, Default)]
pub struct Baseline {
    pub neighbors: Option<Vec<Neighbor>>,
    pub interfaces: Option<Vec<Interface>>,
    pub routes: Option<Vec<Route>>,
    /// Why a kind is missing, for the step detail.
    pub notes: Vec<String>,
}

fn wanted_kinds(verify: &Verify) -> Vec<Kind> {
    let mut kinds = Vec::new();
    if verify.neighbors {
        kinds.push(Kind::Neighbors);
    }
    if verify.interfaces {
        kinds.push(Kind::Interfaces);
    }
    if verify.routes {
        kinds.push(Kind::Routes);
    }
    kinds
}

/// Read what verification will need, over the session that is about to make
/// the change. Best effort: what cannot be read is noted, not fatal.
pub async fn snapshot(app: &App, cli: &mut Cli, verify: &Verify) -> Baseline {
    let kinds = wanted_kinds(verify);
    if kinds.is_empty() {
        return Baseline::default();
    }
    match collect::run_on(app, cli, &kinds).await {
        Ok(snapshot) => {
            let mut baseline = Baseline {
                neighbors: snapshot.neighbors.clone(),
                interfaces: snapshot.interfaces.clone(),
                routes: snapshot.routes.clone(),
                notes: Vec::new(),
            };
            for problem in &snapshot.problems {
                if kinds.contains(&problem.kind) {
                    baseline.notes.push(format!(
                        "{} could not be read before the change ({}), so that check is skipped",
                        problem.kind.as_str(),
                        problem.message
                    ));
                }
            }
            baseline
        }
        Err(err) => Baseline {
            notes: vec![format!(
                "nothing could be read before the change ({}), so the neighbour, interface and route checks are skipped",
                err.message
            )],
            ..Baseline::default()
        },
    }
}

/// Interfaces this change shuts down on purpose: they are allowed to go down.
fn shut_down_by(plan: &Plan, syntax: Syntax) -> BTreeSet<String> {
    crate::protect::locate(&plan.commands, syntax)
        .into_iter()
        .filter(|item| item.line == "shutdown")
        .flat_map(|item| item.sections.clone())
        .filter_map(|section| section.strip_prefix("interface ").map(str::to_string))
        .map(|name| ifname::long(&name).to_ascii_lowercase())
        .collect()
}

/// The configuration a device must equal after the change, when the change
/// says so in as many words: an exact intended configuration (a restore, an
/// undo). Anything else only says what to send.
pub fn exact_configuration(intent: &Intent) -> Option<String> {
    match intent {
        Intent::Intended {
            config,
            exact: true,
            apart,
        } => Some(apart::whole(config, apart.as_deref())),
        _ => None,
    }
}

/// One thing to look at after a change.
#[derive(Clone, Debug)]
enum Look {
    Config,
    /// Which policies the device reports attached, where the plan decides it.
    Qos,
    /// A kind of state, compared with what it was before the change.
    State(Kind),
    Ping(String),
}

/// Everything the options ask to look at after a change, and what was found.
///
/// A look that gets no answer ends its session. The ones behind it are still
/// to be made then, in another session: that one command hung says nothing
/// about them.
pub struct Checks<'a> {
    plan: &'a Plan,
    intent: &'a Intent,
    baseline: &'a Baseline,
    before: &'a str,
    after: &'a str,
    still_to_make: VecDeque<Look>,
    kinds: Vec<Kind>,
    first: Vec<Check>,
    now: collect::Snapshot,
    pings: Vec<Check>,
}

impl<'a> Checks<'a> {
    /// `before` is the configuration the drift check confirmed the plan was
    /// computed against, `after` is the one the device shows now (both already
    /// fetched by the caller).
    pub fn new(
        verify: &Verify,
        plan: &'a Plan,
        intent: &'a Intent,
        baseline: &'a Baseline,
        before: &'a str,
        after: &'a str,
    ) -> Checks<'a> {
        let kinds = wanted_kinds(verify);
        let config = verify.config.then_some(Look::Config);
        Checks {
            plan,
            intent,
            baseline,
            before,
            after,
            still_to_make: config
                .into_iter()
                .chain([Look::Qos])
                .chain(kinds.iter().copied().map(Look::State))
                .chain(verify.pings.iter().cloned().map(Look::Ping))
                .collect(),
            kinds,
            first: Vec::new(),
            now: collect::Snapshot::default(),
            pings: Vec::new(),
        }
    }

    /// Look at one thing after the other, until all is done or one hangs.
    pub async fn make(&mut self, app: &App, cli: &mut Cli, hide: &Hider) {
        let platform = cli.platform.clone();
        let config = &platform.profile.config;
        while !cli.session().hung_up()
            && let Some(look) = self.still_to_make.pop_front()
        {
            match look {
                Look::Config => self.first.push(config_check(
                    self.plan,
                    self.intent,
                    config,
                    self.before,
                    self.after,
                    hide,
                )),
                Look::Qos => {
                    let attached = qos_check(app, cli, self.plan, self.before, config.syntax);
                    self.first.extend(attached.await);
                }
                // Kind by kind, so that it is known which of them hung.
                Look::State(kind) => match collect::run_on(app, cli, &[kind]).await {
                    Ok(read) => {
                        match kind {
                            Kind::Neighbors => self.now.neighbors = read.neighbors,
                            Kind::Interfaces => self.now.interfaces = read.interfaces,
                            _ => self.now.routes = read.routes,
                        }
                        self.now.problems.extend(read.problems);
                    }
                    // Once is enough: it is the device that is gone.
                    Err(_) if self.first.iter().any(|check| check.name == STATE) => {}
                    Err(err) => self.first.push(Check {
                        name: STATE.into(),
                        ok: false,
                        detail: format!(
                            "the device could not be read after the change: {}",
                            err.message
                        ),
                        not_run: false,
                    }),
                },
                Look::Ping(address) => self.pings.push(ping_check(cli, &address).await),
            }
        }
    }

    pub fn is_done(&self) -> bool {
        self.still_to_make.is_empty()
    }

    /// No session is left for what is still to be made. A ping somebody asked
    /// for was to prove something, so without it the change has not passed.
    pub fn give_up(&mut self, why: &str) {
        let why = format!("a check before it got no answer: {why}");
        for look in std::mem::take(&mut self.still_to_make) {
            match look {
                // The first asks the device nothing and is never left over. Of
                // the other nobody knows here whether the plan needs it.
                Look::Config | Look::Qos => {}
                Look::State(kind) => self.now.problems.push(Problem {
                    kind,
                    code: ProblemCode::Failed,
                    message: why.clone(),
                }),
                Look::Ping(address) => self.pings.push(Check {
                    name: format!("ping {address}"),
                    ok: false,
                    detail: format!("the ping was not made: {why}"),
                    not_run: false,
                }),
            }
        }
    }

    /// What was found, in the order a person is told.
    ///
    /// A check's detail is kept in the change, published and logged: every one
    /// of them leaves here through `hide`, whatever it quotes — configuration
    /// lines, a device's answer to a ping, the reason a read failed.
    pub fn found(self, syntax: Syntax, hide: &Hider) -> Vec<Check> {
        let Checks {
            plan,
            baseline,
            now,
            mut first,
            pings,
            ..
        } = self;
        // Where nothing predicts what the lines do, nothing says which interfaces
        // they switch off either, and the device is asked.
        let switched_off = if plan.predicted_sha256.is_empty() {
            switched_off(baseline, &now)
        } else {
            BTreeSet::new()
        };
        for kind in self.kinds {
            first.push(match kind {
                Kind::Neighbors => neighbor_check(baseline, &now, &switched_off),
                Kind::Interfaces => {
                    interface_check(baseline, &now, &shut_down_by(plan, syntax), &switched_off)
                }
                _ => route_check(baseline, &now),
            });
        }
        first
            .into_iter()
            .chain(pings)
            .map(|check| hide.check(check))
            .collect()
    }
}

fn name_of(kind: Kind) -> &'static str {
    match kind {
        // As a person reads it in the list of checks.
        Kind::Neighbors => "neighbours",
        other => other.as_str(),
    }
}

/// The one check that makes a change honest: is the device what the plan said
/// it would be?
fn config_check(
    plan: &Plan,
    intent: &Intent,
    config: &ConfigSpec,
    before: &str,
    after: &str,
    hide: &Hider,
) -> Check {
    let syntax = config.syntax;
    let check = |ok: bool, detail: String| Check {
        name: CONFIGURATION.into(),
        ok,
        detail,
        not_run: false,
    };
    if plan.predicted_sha256.is_empty() {
        // On a grammar the engine cannot apply commands to (RouterOS, Junos
        // `set`) nothing predicts what the lines do. A change that names the
        // configuration the device must end up with (a restore, an undo) is
        // checked against that instead: an undo there used to be held to the
        // configuration from before, and it still is.
        if let Some(wanted) = exact_configuration(intent) {
            let differences = compare::differences_of(&wanted, after, syntax);
            let order = config.order_differs(&wanted, after);
            return if !differences.is_empty() {
                check(
                    false,
                    format!(
                        "the running configuration is not the intended configuration — {}",
                        differences.describe(6, hide)
                    ),
                )
            } else if !order.is_empty() {
                check(
                    false,
                    format!(
                        "the running configuration has the lines of the intended configuration in another order: {}",
                        order
                            .iter()
                            .map(|start| format!("`{start}`"))
                            .collect::<Vec<_>>()
                            .join(", ")
                    ),
                )
            } else {
                check(true, "the running configuration is exactly the intended configuration (the result of the commands could not be predicted, so the device was compared with that)".into())
            };
        }
        // Nothing to hold the device against is no fault of the change: the
        // device took the lines, and what it shows for them is on record.
        return Check {
            not_run: true,
            ..check(
                true,
                format!(
                    "not checked against a prediction: the lines were accepted one by one, and {}",
                    if before == after {
                        "the configuration reads the same as before them"
                    } else {
                        "what is different in the configuration is shown with this record"
                    }
                ),
            )
        };
    }
    let (predicted, _) = crate::plan::predict(before, &plan.commands, syntax);
    let differences = compare::differences(&predicted, &ConfigTree::parse(after, syntax));
    if differences.is_empty() {
        check(
            true,
            "the running configuration is exactly what the plan predicted".into(),
        )
    } else {
        check(
            false,
            format!(
                "the running configuration is not what the plan predicted — {}",
                differences.describe(6, hide)
            ),
        )
    }
}

/// One interface and direction whose policy the plan decides.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Slot {
    /// The interface as the plan names it.
    interface: String,
    direction: Direction,
    /// What the prediction has attached there; `None`: nothing.
    policy: Option<String>,
}

/// Every interface and direction whose policy the plan decides — where it
/// attaches one or takes one off, and wherever a policy it changes applies
/// (directly or inside another; a policy whose class map changes counts) —
/// with what the prediction leaves attached there. Worked out from the
/// configuration before and the prediction, so it does not matter how the
/// lines were typed.
fn qos_slots(base: &ConfigTree, predicted: &ConfigTree) -> Vec<Slot> {
    let interface_key = |section: &str| {
        section
            .trim()
            .strip_prefix("interface ")
            .map(|name| ifname::long(name.trim()).to_ascii_lowercase())
    };
    let mut wanted: Vec<(String, bool)> = Vec::new();
    let mut want = |section: &str, output: bool| {
        if let Some(key) = interface_key(section)
            && !wanted.contains(&(key.clone(), output))
        {
            wanted.push((key, output));
        }
    };
    let (old, new) = (base.qos_attached(), predicted.qos_attached());
    for found in old
        .iter()
        .filter(|found| !new.contains(found))
        .chain(new.iter().filter(|found| !old.contains(found)))
    {
        want(&found.section, found.output);
    }
    let mut names = base.qos_policies();
    for name in predicted.qos_policies() {
        if !names.contains(&name) {
            names.push(name);
        }
    }
    for name in &names {
        let classes = predicted
            .qos_classes(name)
            .into_iter()
            .chain(base.qos_classes(name))
            .flatten();
        let changed = base.qos_policy(name) != predicted.qos_policy(name)
            || classes
                .into_iter()
                .any(|(class, _)| base.qos_class_map(&class) != predicted.qos_class_map(&class));
        if changed {
            for found in base
                .qos_applies(name)
                .iter()
                .chain(&predicted.qos_applies(name))
            {
                want(&found.section, found.output);
            }
        }
    }
    wanted
        .into_iter()
        .map(|(key, output)| {
            let here = new.iter().find(|found| {
                found.output == output && interface_key(&found.section).as_deref() == Some(&key)
            });
            Slot {
                interface: ifname::long(&key),
                direction: if output {
                    Direction::Out
                } else {
                    Direction::In
                },
                policy: here.map(|found| found.policy.clone()),
            }
        })
        .collect()
}

/// The policies as the device itself reports them attached (the `qos` kind,
/// read as monitoring reads it) against where the plan put them. `None` when
/// the plan attaches, takes off and changes no policy. Where the device type
/// does not read `qos`, or the read fails, the check says it was not run.
async fn qos_check(
    app: &App,
    cli: &mut Cli,
    plan: &Plan,
    before: &str,
    syntax: Syntax,
) -> Option<Check> {
    if syntax != Syntax::Ios || plan.predicted_sha256.is_empty() {
        return None;
    }
    let (predicted, _) = crate::plan::predict(before, &plan.commands, syntax);
    let slots = qos_slots(&ConfigTree::parse(before, syntax), &predicted);
    if slots.is_empty() {
        return None;
    }
    let name = "qos".to_string();
    let platform = cli.platform.clone();
    if !collect::supported_kinds(&platform).contains(&Kind::Qos) {
        return Some(Check {
            name,
            ok: true,
            detail: format!(
                "not checked: this device type does not read which policies are attached to its interfaces (`qos`), so where {} sits now was not asked of the device",
                slots
                    .iter()
                    .map(|slot| format!(
                        "the {} policy of `{}`",
                        slot.direction.as_str(),
                        slot.interface
                    ))
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
            not_run: true,
        });
    }
    // A read that came back with a problem of its own may leave interfaces
    // out, so finding nothing on one of them proves nothing there.
    let (rows, partial) = match collect::run_on(app, cli, &[Kind::Qos]).await {
        Ok(snapshot) => match snapshot.qos {
            Some(rows) => {
                let partial = snapshot
                    .problems
                    .iter()
                    .find(|problem| problem.kind == Kind::Qos)
                    .map(|problem| problem.message.clone());
                (rows, partial)
            }
            None => {
                let why = snapshot
                    .problems
                    .iter()
                    .find(|problem| problem.kind == Kind::Qos)
                    .map(|problem| problem.message.clone())
                    .unwrap_or_else(|| "no reason given".into());
                return Some(Check {
                    name,
                    ok: true,
                    detail: format!(
                        "not checked: the policies attached to the interfaces could not be read after the change ({why})"
                    ),
                    not_run: true,
                });
            }
        },
        Err(err) => {
            return Some(Check {
                name,
                ok: true,
                detail: format!(
                    "not checked: the policies attached to the interfaces could not be read after the change ({})",
                    err.message
                ),
                not_run: true,
            });
        }
    };
    let key = |name: &str| ifname::long(name.trim()).to_ascii_lowercase();
    let mut wrong: Vec<String> = Vec::new();
    let mut right: Vec<String> = Vec::new();
    let mut unknown: Vec<String> = Vec::new();
    for slot in &slots {
        let here: Vec<&QosClass> = rows
            .iter()
            .filter(|row| {
                key(&row.interface) == key(&slot.interface) && row.direction == slot.direction
            })
            .collect();
        if here.is_empty() && partial.is_some() {
            unknown.push(format!(
                "the {} policy of `{}`",
                slot.direction.as_str(),
                slot.interface
            ));
            continue;
        }
        let mut top: Vec<&str> = here
            .iter()
            .filter(|row| row.parent.is_none())
            .map(|row| row.policy.as_str())
            .collect();
        top.sort_unstable();
        top.dedup();
        let place = format!(
            "the {} policy of `{}`",
            slot.direction.as_str(),
            slot.interface
        );
        match &slot.policy {
            None if here.is_empty() => right.push(format!("{place} is off, as planned")),
            None => wrong.push(format!(
                "{place} was to be taken off, and the device shows `{}` there",
                top.join("`, `")
            )),
            Some(policy) => {
                if top != [policy.as_str()] {
                    wrong.push(if top.is_empty() {
                        format!(
                            "{place} was to be `{policy}`, and the device shows no policy there"
                        )
                    } else {
                        format!(
                            "{place} was to be `{policy}`, and the device shows `{}` there",
                            top.join("`, `")
                        )
                    });
                    continue;
                }
                // Every class of the policy, and of each policy inside one of
                // them, is counted there.
                let mut missing: Vec<String> = Vec::new();
                let mut pending = vec![policy.clone()];
                let mut seen = 0;
                while let Some(current) = pending.pop() {
                    seen += 1;
                    if seen > 16 {
                        break;
                    }
                    for (class, child) in predicted.qos_classes(&current).unwrap_or_default() {
                        if !here
                            .iter()
                            .any(|row| row.policy == current && row.class == class)
                        {
                            missing.push(format!("`{current}` / `{class}`"));
                        }
                        if let Some(child) = child {
                            pending.push(child);
                        }
                    }
                }
                if missing.is_empty() {
                    right.push(format!("{place} is `{policy}`"));
                } else {
                    wrong.push(format!(
                        "{place} is `{policy}`, and the device counts nothing for {}",
                        missing.join(", ")
                    ));
                }
            }
        }
    }
    let unverified = if platform.profile.is_unverified(Kind::Qos) {
        " (read with a parser that has not yet met output recorded from a real device of this type)"
    } else {
        ""
    };
    Some(if !wrong.is_empty() {
        Check {
            name,
            ok: false,
            detail: format!(
                "the device does not report the policies where the plan put them: {}{unverified}",
                wrong.join("; ")
            ),
            not_run: false,
        }
    } else if let (false, Some(why)) = (unknown.is_empty(), &partial) {
        let shown = if right.is_empty() {
            String::new()
        } else {
            format!("; what it did show is as planned: {}", right.join("; "))
        };
        Check {
            name,
            ok: true,
            detail: format!(
                "not checked: the read of the attached policies was incomplete ({why}), so nothing can be said of {}{shown}{unverified}",
                unknown.join(", ")
            ),
            not_run: true,
        }
    } else {
        Check {
            name,
            ok: true,
            detail: format!(
                "the device reports the policies where the plan put them: {}{unverified}",
                right.join("; ")
            ),
            not_run: false,
        }
    })
}

/// The interfaces that were switched on and up before the change and are
/// switched off now, by [`key`]. One that is did not go down by itself.
fn switched_off(baseline: &Baseline, now: &collect::Snapshot) -> BTreeSet<String> {
    let after = now.interfaces.as_deref();
    let off: BTreeSet<String> = after
        .unwrap_or_default()
        .iter()
        .filter(|interface| interface.admin_up == Some(false))
        .map(|interface| key(&interface.name))
        .collect();
    baseline
        .interfaces
        .iter()
        .flatten()
        .filter(|interface| interface.admin_up == Some(true))
        .map(|interface| key(&interface.name))
        .filter(|name| off.contains(name))
        .collect()
}

/// An interface's name in the form two lists of them are compared by.
fn key(interface: &str) -> String {
    ifname::long(interface).to_ascii_lowercase()
}

/// `switched_off`: interfaces the change switched off. Who was heard there
/// cannot be heard any more, and that was meant.
fn neighbor_check(
    baseline: &Baseline,
    now: &collect::Snapshot,
    switched_off: &BTreeSet<String>,
) -> Check {
    let name = "neighbours".to_string();
    let (Some(before), Some(after)) = (&baseline.neighbors, &now.neighbors) else {
        return Check {
            name,
            ok: true,
            detail: not_run(Kind::Neighbors, baseline, now, baseline.neighbors.is_some()),
            not_run: true,
        };
    };
    let seen = |neighbor: &Neighbor| {
        (
            key(&neighbor.local_interface),
            neighbor.device.trim().to_ascii_lowercase(),
        )
    };
    let after_keys: BTreeSet<_> = after.iter().map(seen).collect();
    let (meant, lost): (Vec<&Neighbor>, Vec<&Neighbor>) = before
        .iter()
        .filter(|neighbor| !after_keys.contains(&seen(neighbor)))
        .partition(|neighbor| switched_off.contains(&key(&neighbor.local_interface)));
    let named = |neighbors: &[&Neighbor]| {
        neighbors
            .iter()
            .map(|neighbor| format!("{} on {}", neighbor.device, neighbor.local_interface))
            .collect::<Vec<_>>()
            .join(", ")
    };
    if lost.is_empty() {
        Check {
            name,
            ok: true,
            detail: if meant.is_empty() {
                format!("all {} neighbours are still there", before.len())
            } else {
                format!(
                    "every neighbour is still there, apart from those on an interface that was switched off during this change: {}",
                    named(&meant)
                )
            },
            not_run: false,
        }
    } else {
        Check {
            name,
            ok: false,
            detail: format!(
                "neighbours that were there before are gone: {}",
                named(&lost)
            ),
            not_run: false,
        }
    }
}

fn interface_check(
    baseline: &Baseline,
    now: &collect::Snapshot,
    expected_down: &BTreeSet<String>,
    switched_off: &BTreeSet<String>,
) -> Check {
    let name = "interfaces".to_string();
    let (Some(before), Some(after)) = (&baseline.interfaces, &now.interfaces) else {
        return Check {
            name,
            ok: true,
            detail: not_run(
                Kind::Interfaces,
                baseline,
                now,
                baseline.interfaces.is_some(),
            ),
            not_run: true,
        };
    };
    let state_now: std::collections::HashMap<String, &Interface> = after
        .iter()
        .map(|interface| (key(&interface.name), interface))
        .collect();
    let mut down: Vec<String> = Vec::new();
    let mut disabled: Vec<String> = Vec::new();
    for interface in before
        .iter()
        .filter(|interface| interface.oper_up == Some(true))
    {
        let key = key(&interface.name);
        if expected_down.contains(&key) {
            continue;
        }
        let Some(now) = state_now.get(&key) else {
            continue;
        };
        if now.oper_up != Some(false) {
            continue;
        }
        if switched_off.contains(&key) {
            disabled.push(interface.name.clone());
        } else {
            down.push(interface.name.clone());
        }
    }
    if down.is_empty() {
        Check {
            name,
            ok: true,
            detail: if disabled.is_empty() {
                match expected_down.len() {
                    0 => "every interface that was up is still up".into(),
                    shut => format!(
                        "every interface that was up is still up (apart from the {shut} this change shuts down)"
                    ),
                }
            } else {
                format!(
                    "every interface that was up is still up, apart from what was switched off during this change: {}",
                    disabled.join(", ")
                )
            },
            not_run: false,
        }
    } else {
        Check {
            name,
            ok: false,
            detail: format!("interfaces that were up are now down: {}", down.join(", ")),
            not_run: false,
        }
    }
}

fn route_check(baseline: &Baseline, now: &collect::Snapshot) -> Check {
    let name = "routes".to_string();
    let (Some(before), Some(after)) = (&baseline.routes, &now.routes) else {
        return Check {
            name,
            ok: true,
            detail: not_run(Kind::Routes, baseline, now, baseline.routes.is_some()),
            not_run: true,
        };
    };
    let key = |route: &Route| {
        (
            route.prefix.trim().to_ascii_lowercase(),
            route.next_hop.trim().to_ascii_lowercase(),
        )
    };
    let after_keys: BTreeSet<_> = after.iter().map(key).collect();
    let lost: Vec<String> = before
        .iter()
        .filter(|route| !after_keys.contains(&key(route)))
        .map(|route| {
            if route.next_hop.trim().is_empty() {
                route.prefix.clone()
            } else {
                format!("{} via {}", route.prefix, route.next_hop)
            }
        })
        .collect();
    if lost.is_empty() {
        Check {
            name,
            ok: true,
            detail: format!("all {} routes are still there", before.len()),
            not_run: false,
        }
    } else {
        Check {
            name,
            ok: false,
            detail: format!(
                "routes that were there before are gone: {}{}",
                lost.iter().take(6).cloned().collect::<Vec<_>>().join(", "),
                if lost.len() > 6 {
                    format!(" (and {} more)", lost.len() - 6)
                } else {
                    String::new()
                }
            ),
            not_run: false,
        }
    }
}

/// Why a check compared nothing. `before` is whether the device showed this
/// kind before the change: then it was the look afterwards that failed.
fn not_run(kind: Kind, baseline: &Baseline, now: &collect::Snapshot, before: bool) -> String {
    let name = name_of(kind);
    if before {
        let why = now.problems.iter().find(|problem| problem.kind == kind);
        let why = why.map_or(String::new(), |problem| format!(" ({})", problem.message));
        return format!(
            "not checked: the {name} could not be read after the change{why}, so what became of them is not known"
        );
    }
    let note = baseline
        .notes
        .iter()
        .find(|note| note.starts_with(kind.as_str()) || note.starts_with("nothing could be read"));
    match note {
        Some(note) => format!("not checked: {note}"),
        None => format!(
            "not checked: this device type does not collect {name}, so there is nothing to compare"
        ),
    }
}

static SUCCESS_RATE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)success rate is (\d+)\s*percent").expect("ping success pattern")
});
static PACKET_LOSS: LazyLock<Regex> = LazyLock::new(|| {
    // `0% packet loss`, and RouterOS's `packet-loss=0%`.
    Regex::new(r"(?i)(\d+)(?:\.\d+)?%\s*packet loss|packet-loss=(\d+)%")
        .expect("packet loss pattern")
});
/// Whether a device's ping came back, and how it says so; `None` when its
/// answer does not tell.
fn ping_verdict(text: &str) -> Option<(bool, String)> {
    let percent = |caps: regex::Captures<'_>| -> Option<u32> {
        caps.iter().skip(1).flatten().next()?.as_str().parse().ok()
    };
    if let Some(back) = SUCCESS_RATE.captures(text).and_then(percent) {
        return Some((back > 0, format!("{back}% of the packets came back")));
    }
    let loss = PACKET_LOSS.captures(text).and_then(percent)?;
    Some((loss < 100, format!("{loss}% packet loss")))
}

/// Ask the device itself to ping something it must still be able to reach.
async fn ping_check(cli: &mut Cli, address: &str) -> Check {
    let name = format!("ping {address}");
    // Not `ping X`, which never ends on some platforms.
    let asked = match ping::ping_line(&cli.platform, address, 5) {
        Ok(command) => cli.read(&command).await,
        Err(reason) => Err(AppError::invalid(reason.to_string())),
    };
    let output = match asked {
        Ok(output) => output,
        Err(err) => {
            // Somebody asked for it, so a change without it has not passed.
            return Check {
                name,
                ok: false,
                detail: format!("the ping was not made: {}", err.message),
                not_run: false,
            };
        }
    };
    if let Some(error) = output.error {
        return Check {
            name,
            ok: false,
            detail: format!("the device refused the ping: {error}"),
            not_run: false,
        };
    }
    let text = output.output;
    match ping_verdict(&text) {
        Some((ok, detail)) => Check {
            name,
            ok,
            detail,
            not_run: false,
        },
        // Not being able to tell is not the same as success.
        None => Check {
            name,
            ok: false,
            detail: format!(
                "Nocturne could not tell from the device's answer whether the ping worked: {}",
                text.lines()
                    .rfind(|line| !line.trim().is_empty())
                    .unwrap_or("(no output)")
                    .trim()
            ),
            not_run: false,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BEFORE: &str = "/interface bridge add name=bridge\n";

    fn unpredicted() -> Plan {
        Plan {
            commands: vec!["/ip dns static add name=printer.lab address=10.0.0.40".into()],
            predicted_sha256: String::new(),
            ..Plan::default()
        }
    }

    fn typed() -> Intent {
        Intent::Lines { lines: Vec::new() }
    }

    fn routeros() -> ConfigSpec {
        ConfigSpec {
            syntax: Syntax::Routeros,
            ordered: vec!["^/ip firewall filter add\\b".into()],
            ..ConfigSpec::default()
        }
    }

    #[test]
    fn a_ping_is_read_in_the_words_of_the_device_that_sent_it() {
        // Recorded from RouterOS 7.16.2.
        let answered = "  SEQ HOST                                     SIZE TTL TIME       STATUS\n    0 10.213.4.1                                 56  64 2ms237us\n    1 10.213.4.1                                 56  64 1ms118us\n    sent=2 received=2 packet-loss=0% min-rtt=1ms118us avg-rtt=1ms677us max-rtt=2ms237us\n";
        let silent = "  SEQ HOST                                     SIZE TTL TIME       STATUS\n    0 10.213.4.2                                 84  64 778ms900us host unreachable\n    1 10.213.4.77                                                  timeout\n    sent=2 received=0 packet-loss=100%\n";
        assert_eq!(
            ping_verdict(answered),
            Some((true, "0% packet loss".into()))
        );
        assert_eq!(
            ping_verdict(silent),
            Some((false, "100% packet loss".into()))
        );
        assert_eq!(
            ping_verdict("Success rate is 80 percent (4/5)"),
            Some((true, "80% of the packets came back".into()))
        );
        assert_eq!(
            ping_verdict("5 packets transmitted, 0 received, 100% packet loss"),
            Some((false, "100% packet loss".into()))
        );
        assert_eq!(ping_verdict("nothing of the kind"), None);
    }

    #[test]
    fn what_nothing_predicts_is_checked_against_the_configuration_the_change_names() {
        let hide = Hider::for_patterns(&[]);
        let intended = |config: &str, exact: bool| Intent::Intended {
            config: config.into(),
            exact,
            apart: None,
        };
        let wanted = "/interface bridge add name=bridge\n/ip dns static add name=printer.lab address=10.0.0.40\n";
        let plan = unpredicted();
        let held_to = |intent: &Intent, after: &str| {
            config_check(&plan, intent, &routeros(), BEFORE, after, &hide)
        };

        // The order a device prints its lines in is not a difference.
        let reached = "/ip dns static add name=printer.lab address=10.0.0.40\n/interface bridge add name=bridge\n";
        let check = held_to(&intended(wanted, true), reached);
        assert!(check.ok && !check.not_run, "{}", check.detail);

        // Unless it is a list the device goes through from the top.
        let rules = "/ip firewall filter add action=accept chain=input\n/ip firewall filter add action=drop chain=input\n";
        let swapped = "/ip firewall filter add action=drop chain=input\n/ip firewall filter add action=accept chain=input\n";
        assert!(held_to(&intended(rules, true), rules).ok);
        let check = held_to(&intended(rules, true), swapped);
        assert!(!check.ok);
        assert!(check.detail.contains("another order"), "{}", check.detail);

        let missed = "/interface bridge add name=bridge\n/ip dns static add name=other.lab address=10.0.0.9\n";
        let check = held_to(&intended(wanted, true), missed);
        assert!(!check.ok);
        assert!(
            check.detail.contains("printer.lab") && check.detail.contains("other.lab"),
            "it names what differs: {}",
            check.detail
        );

        // A change that only says what to send (or what must be there, among
        // whatever else is) has nothing to be held to. That is no failure, and
        // it is not a check that passed either.
        for intent in [typed(), intended(wanted, false)] {
            let check = held_to(&intent, reached);
            assert!(check.ok && check.not_run, "{check:?}");
            assert!(
                check.detail.starts_with("not checked against a prediction"),
                "{}",
                check.detail
            );
        }
        assert!(
            held_to(&typed(), BEFORE)
                .detail
                .contains("reads the same as before"),
        );
    }

    #[test]
    fn an_interface_switched_off_by_lines_nobody_can_predict_is_meant_to_be_down() {
        let heard = |on: &str, device: &str| Neighbor {
            local_interface: on.into(),
            device: device.into(),
            ..Neighbor::default()
        };
        let interface = |name: &str, admin: bool, oper: bool| Interface {
            name: name.into(),
            admin_up: Some(admin),
            oper_up: Some(oper),
            ..Interface::default()
        };
        let baseline = Baseline {
            interfaces: Some(vec![
                interface("vlan20", true, true),
                interface("ether1", true, true),
            ]),
            neighbors: Some(vec![heard("vlan20", "desk"), heard("ether1", "core")]),
            ..Baseline::default()
        };
        let after = |rows: Vec<Interface>| collect::Snapshot {
            interfaces: Some(rows),
            neighbors: Some(vec![heard("ether1", "core")]),
            ..collect::Snapshot::default()
        };
        let switched_off = after(vec![
            interface("vlan20", false, false),
            interface("ether1", true, true),
        ]);
        let none = BTreeSet::new();
        let off = super::switched_off(&baseline, &switched_off);
        let check = interface_check(&baseline, &switched_off, &none, &off);
        assert!(check.ok, "{}", check.detail);
        assert!(
            check
                .detail
                .ends_with("switched off during this change: vlan20"),
            "{}",
            check.detail
        );
        // Nor is whoever was heard on it gone by accident.
        let check = neighbor_check(&baseline, &switched_off, &off);
        assert!(check.ok, "{}", check.detail);
        assert!(
            check.detail.ends_with(": desk on vlan20"),
            "{}",
            check.detail
        );
        assert!(!neighbor_check(&baseline, &switched_off, &none).ok);
        // A look that failed afterwards is no fault of the device type.
        let unread = collect::Snapshot::default();
        let check = interface_check(
            &baseline,
            &unread,
            &none,
            &super::switched_off(&baseline, &unread),
        );
        assert!(check.not_run);
        assert!(
            check.detail.contains("could not be read after"),
            "{}",
            check.detail
        );
        // Where the lines are understood, the lines say which ones.
        assert!(!interface_check(&baseline, &switched_off, &none, &none).ok);

        // One that is still switched on and has gone down was not meant to.
        let lost = after(vec![
            interface("vlan20", false, false),
            interface("ether1", true, false),
        ]);
        let off = super::switched_off(&baseline, &lost);
        let check = interface_check(&baseline, &lost, &none, &off);
        assert!(!check.ok);
        assert!(check.detail.ends_with(": ether1"), "{}", check.detail);
        // And whoever was heard on that one is lost.
        let silent = collect::Snapshot {
            neighbors: Some(Vec::new()),
            ..lost
        };
        let check = neighbor_check(&baseline, Some(&silent), &off);
        assert!(!check.ok);
        assert!(
            check.detail.ends_with("gone: core on ether1"),
            "{}",
            check.detail
        );
    }

    #[test]
    fn a_policy_whose_classes_the_device_holds_in_another_order_is_not_what_was_predicted() {
        // Every line is there, so a check that compared lines only would
        // pass it; but the device would now give video the first look at
        // every packet, and voice what is left.
        let hide = Hider::for_patterns(&[]);
        let ios = ConfigSpec {
            syntax: Syntax::Ios,
            ..ConfigSpec::default()
        };
        let before = "hostname R1\nclass-map match-any VOICE\n match dscp ef\nclass-map match-any VIDEO\n match dscp af41\n";
        let commands: Vec<String> = [
            "policy-map WAN",
            "class VOICE",
            "priority percent 10",
            "exit",
            "class VIDEO",
            "bandwidth percent 20",
        ]
        .iter()
        .map(|line| line.to_string())
        .collect();
        let plan = Plan {
            commands,
            predicted_sha256: "known".into(),
            ..Plan::default()
        };
        let as_predicted = format!(
            "{before}policy-map WAN\n class VOICE\n  priority percent 10\n class VIDEO\n  bandwidth percent 20\n"
        );
        let check = config_check(&plan, &typed(), &ios, before, &as_predicted, &hide);
        assert!(check.ok, "{}", check.detail);
        let swapped = format!(
            "{before}policy-map WAN\n class VIDEO\n  bandwidth percent 20\n class VOICE\n  priority percent 10\n"
        );
        let check = config_check(&plan, &typed(), &ios, before, &swapped, &hide);
        assert!(!check.ok);
        assert!(
            check
                .detail
                .contains("`policy-map WAN / classes in the order VOICE, VIDEO`"),
            "{}",
            check.detail
        );
    }

    #[test]
    fn only_an_exact_intended_configuration_names_what_the_device_must_be() {
        let config = "hostname SW1\n".to_string();
        assert_eq!(
            exact_configuration(&Intent::Intended {
                config: config.clone(),
                exact: true,
                apart: None
            }),
            Some(config.clone())
        );
        assert_eq!(
            exact_configuration(&Intent::Intended {
                config: config.clone(),
                exact: true,
                apart: Some("vlan 30\n".into())
            }),
            Some("hostname SW1\nvlan 30\n".into())
        );
        assert_eq!(
            exact_configuration(&Intent::Intended {
                config,
                exact: false,
                apart: None
            }),
            None,
            "an additive configuration says what must be present, not all there is"
        );
        assert_eq!(
            exact_configuration(&Intent::Lines {
                lines: vec!["hostname SW1".into()]
            }),
            None
        );
    }
}
