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

use std::collections::BTreeSet;

use nocturne_app::App;
use nocturne_app::AppError;
use nocturne_app::collect::{self, ProblemCode};
use nocturne_app::connect::Cli;
use nocturne_drivers::hier::{ConfigTree, Syntax};
use nocturne_drivers::ifname;
use nocturne_drivers::model::{Direction, Interface, Kind, Neighbor, QosClass, Route};
use nocturne_drivers::ping;
use regex::Regex;
use std::sync::LazyLock;

use crate::apart;
use crate::compare;
use crate::model::{Check, Intent, Plan, Verify};
use crate::redact::Hider;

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
pub enum Look {
    Config,
    /// Which policies the device reports attached, where the plan decides it.
    Qos,
    /// A kind of state, compared with what it was before the change.
    State(Kind),
    Ping(String),
}

/// Everything the options ask to look at, in the order it is done.
pub fn looks(verify: &Verify) -> Vec<Look> {
    let config = verify.config.then_some(Look::Config);
    let pings = verify.pings.iter().cloned().map(Look::Ping);
    config
        .into_iter()
        .chain([Look::Qos])
        .chain(wanted_kinds(verify).into_iter().map(Look::State))
        .chain(pings)
        .collect()
}

/// Make the checks of `looks`. `before` is the configuration the
/// drift check confirmed the plan was computed against, `after` is the one
/// the device shows now (both already fetched by the caller). `exact` is
/// [`exact_configuration`] of the change's intent.
///
/// A check that gets no answer ends its session. The looks behind it come
/// back with the checks, for the caller to take up in another session: that one
/// command hung says nothing about them.
///
/// A check's detail is kept in the change, published and logged: every one
/// of them leaves here through `hide`, whatever it quotes — configuration
/// lines, a device's answer to a ping, the reason a read failed.
#[allow(clippy::too_many_arguments)]
pub async fn run_checks(
    app: &App,
    cli: &mut Cli,
    plan: &Plan,
    exact: Option<&str>,
    looks: Vec<Look>,
    baseline: &Baseline,
    before: &str,
    after: &str,
    syntax: Syntax,
    hide: &Hider,
) -> (Vec<Check>, Vec<Look>) {
    let mut checks = Vec::new();
    let mut looks = looks.into_iter();
    while !cli.session().hung_up()
        && let Some(look) = looks.next()
    {
        match look {
            Look::Config => {
                checks.push(config_check(plan, exact, before, after, syntax, hide));
            }
            Look::Qos => checks.extend(qos_check(app, cli, plan, before, syntax).await),
            // Kind by kind, so that it is known which of them hung.
            Look::State(kind) => {
                let now = match collect::run_on(app, cli, &[kind]).await {
                    Ok(snapshot) => Some(snapshot),
                    Err(err) => {
                        checks.push(Check {
                            name: "state".into(),
                            ok: false,
                            detail: format!(
                                "the device could not be read after the change: {}",
                                err.message
                            ),
                            not_run: false,
                        });
                        None
                    }
                };
                checks.push(match kind {
                    Kind::Neighbors => neighbor_check(baseline, now.as_ref()),
                    Kind::Interfaces => {
                        interface_check(baseline, now.as_ref(), &shut_down_by(plan, syntax))
                    }
                    _ => route_check(baseline, now.as_ref()),
                });
            }
            Look::Ping(address) => checks.push(ping_check(cli, &address).await),
        }
    }
    let checks = checks.into_iter().map(|check| hide.check(check)).collect();
    (checks, looks.collect())
}

/// What is said of looks that no session was left for. A ping somebody asked
/// for was to prove something, so without it the change has not passed.
pub fn not_made(looks: &[Look], why: &str, hide: &Hider) -> Vec<Check> {
    looks
        .iter()
        .filter_map(|look| {
            let (name, ok) = match look {
                // It asks the device nothing, and is always among the first.
                // Of the other nobody knows here whether the plan needs it.
                Look::Config | Look::Qos => return None,
                Look::State(kind) => (name_of(*kind).to_string(), true),
                Look::Ping(address) => (format!("ping {address}"), false),
            };
            Some(hide.check(Check {
                name,
                ok,
                detail: format!("not checked: a check before it got no answer ({why})"),
                not_run: ok,
            }))
        })
        .collect()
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
    exact: Option<&str>,
    before: &str,
    after: &str,
    syntax: Syntax,
    hide: &Hider,
) -> Check {
    if plan.predicted_sha256.is_empty() {
        // On a grammar the engine cannot apply commands to (RouterOS, Junos
        // `set`) nothing predicts what the lines do. A change that names the
        // configuration the device must end up with is checked against that
        // instead: an undo there used to be held to the configuration from
        // before, and it still is.
        if let Some(wanted) = exact {
            let differences = compare::differences_of(wanted, after, syntax);
            return if differences.is_empty() {
                Check {
                    name: "configuration".into(),
                    ok: true,
                    detail: "the running configuration is exactly the intended configuration (the result of the commands could not be predicted, so the device was compared with that)".into(),
                    not_run: false,
                }
            } else {
                Check {
                    name: "configuration".into(),
                    ok: false,
                    detail: format!(
                        "the running configuration is not the intended configuration — {}",
                        differences.describe(6, hide)
                    ),
                    not_run: false,
                }
            };
        }
        return Check {
            name: "configuration".into(),
            ok: false,
            detail: "the result of this change could not be predicted, so the configuration cannot be checked against it".into(),
            not_run: false,
        };
    }
    let (predicted, _) = crate::plan::predict(before, &plan.commands, syntax);
    let differences = compare::differences(&predicted, &ConfigTree::parse(after, syntax));
    if differences.is_empty() {
        Check {
            name: "configuration".into(),
            ok: true,
            detail: "the running configuration is exactly what the plan predicted".into(),
            not_run: false,
        }
    } else {
        Check {
            name: "configuration".into(),
            ok: false,
            detail: format!(
                "the running configuration is not what the plan predicted — {}",
                differences.describe(6, hide)
            ),
            not_run: false,
        }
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

fn neighbor_check(baseline: &Baseline, now: Option<&collect::Snapshot>) -> Check {
    let name = "neighbours".to_string();
    let (Some(before), Some(after)) = (
        &baseline.neighbors,
        now.and_then(|now| now.neighbors.as_ref()),
    ) else {
        return Check {
            name,
            ok: true,
            detail: not_run(Kind::Neighbors, baseline, now),
            not_run: true,
        };
    };
    let key = |neighbor: &Neighbor| {
        (
            ifname::long(&neighbor.local_interface).to_ascii_lowercase(),
            neighbor.device.trim().to_ascii_lowercase(),
        )
    };
    let after_keys: BTreeSet<_> = after.iter().map(key).collect();
    let lost: Vec<String> = before
        .iter()
        .filter(|neighbor| !after_keys.contains(&key(neighbor)))
        .map(|neighbor| format!("{} on {}", neighbor.device, neighbor.local_interface))
        .collect();
    if lost.is_empty() {
        Check {
            name,
            ok: true,
            detail: format!("all {} neighbours are still there", before.len()),
            not_run: false,
        }
    } else {
        Check {
            name,
            ok: false,
            detail: format!(
                "neighbours that were there before are gone: {}",
                lost.join(", ")
            ),
            not_run: false,
        }
    }
}

fn interface_check(
    baseline: &Baseline,
    now: Option<&collect::Snapshot>,
    expected_down: &BTreeSet<String>,
) -> Check {
    let name = "interfaces".to_string();
    let (Some(before), Some(after)) = (
        &baseline.interfaces,
        now.and_then(|now| now.interfaces.as_ref()),
    ) else {
        return Check {
            name,
            ok: true,
            detail: not_run(Kind::Interfaces, baseline, now),
            not_run: true,
        };
    };
    let state_now: std::collections::HashMap<String, Option<bool>> = after
        .iter()
        .map(|interface| {
            (
                ifname::long(&interface.name).to_ascii_lowercase(),
                interface.oper_up,
            )
        })
        .collect();
    let mut down: Vec<String> = Vec::new();
    for interface in before
        .iter()
        .filter(|interface| interface.oper_up == Some(true))
    {
        let key = ifname::long(&interface.name).to_ascii_lowercase();
        if expected_down.contains(&key) {
            continue;
        }
        if state_now.get(&key) == Some(&Some(false)) {
            down.push(interface.name.clone());
        }
    }
    if down.is_empty() {
        Check {
            name,
            ok: true,
            detail: match expected_down.len() {
                0 => "every interface that was up is still up".into(),
                shut => format!(
                    "every interface that was up is still up (apart from the {shut} this change shuts down)"
                ),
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

fn route_check(baseline: &Baseline, now: Option<&collect::Snapshot>) -> Check {
    let name = "routes".to_string();
    let (Some(before), Some(after)) = (&baseline.routes, now.and_then(|now| now.routes.as_ref()))
    else {
        return Check {
            name,
            ok: true,
            detail: not_run(Kind::Routes, baseline, now),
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

fn not_run(kind: Kind, baseline: &Baseline, now: Option<&collect::Snapshot>) -> String {
    let note = baseline
        .notes
        .iter()
        .find(|note| note.starts_with(kind.as_str()) || note.starts_with("nothing could be read"));
    let problem = now.and_then(|now| {
        now.problems
            .iter()
            .find(|problem| problem.kind == kind && problem.code != ProblemCode::Unsupported)
    });
    let name = name_of(kind);
    match (note, problem) {
        (Some(note), _) => format!("not checked: {note}"),
        (None, Some(problem)) => format!(
            "not checked: the {name} could not be read after the change ({})",
            problem.message
        ),
        (None, None) => format!(
            "not checked: this device type does not collect {name}, so there is nothing to compare"
        ),
    }
}

static SUCCESS_RATE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)success rate is (\d+)\s*percent").expect("ping success pattern")
});
static PACKET_LOSS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)(\d+)(?:\.\d+)?%\s*packet loss").expect("packet loss pattern")
});
static ROUTEROS_LOSS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"packet-loss=(\d+)%").expect("RouterOS packet loss pattern"));

/// Whether anything came back, in the words of the platforms that say it.
fn came_back(text: &str) -> Option<(bool, String)> {
    SUCCESS_RATE
        .captures(text)
        .and_then(|caps| caps[1].parse::<u32>().ok())
        .map(|percent| (percent > 0, format!("{percent}% of the packets came back")))
        .or_else(|| {
            PACKET_LOSS
                .captures(text)
                .or_else(|| ROUTEROS_LOSS.captures(text))
                .and_then(|caps| caps[1].parse::<u32>().ok())
                .map(|loss| (loss < 100, format!("{loss}% packet loss")))
        })
}

/// Ask the device itself to ping something it must still be able to reach.
async fn ping_check(cli: &mut Cli, address: &str) -> Check {
    let name = format!("ping {address}");
    // Not `ping X`, which never ends on some platforms.
    let asked = match ping::ping_line(&cli.platform.profile, address, 5) {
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
    match came_back(&text) {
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

    /// The RouterOS lines are from MikroTik's own page on Ping.
    #[test]
    fn a_ping_says_in_the_words_of_every_platform_whether_anything_came_back() {
        let ok = |text| came_back(text).map(|(ok, _)| ok);
        for (answer, came) in [
            (
                " sent=3 received=3 packet-loss=0% min-rtt=1ms45us avg-rtt=1ms99us max-rtt=1ms163us",
                Some(true),
            ),
            (" sent=2 received=0 packet-loss=100%", Some(false)),
            (
                "5 packets transmitted, 4 received, 20% packet loss, time 4005ms",
                Some(true),
            ),
            (
                "5 packets transmitted, 0 received, 100% packet loss, time 4005ms",
                Some(false),
            ),
            ("Success rate is 80 percent (4/5)", Some(true)),
            ("Success rate is 0 percent (0/5)", Some(false)),
            ("PING 10.0.0.1 (10.0.0.1)", None),
        ] {
            assert_eq!(ok(answer), came, "{answer}");
        }
    }

    #[test]
    fn what_nothing_predicts_is_checked_against_the_configuration_the_change_names() {
        let hide = Hider::for_patterns(&[]);
        let wanted = "/interface bridge add name=bridge\n/ip dns static add name=printer.lab address=10.0.0.40\n";
        let plan = unpredicted();

        // The order a device prints its lines in is not a difference.
        let reached = "/ip dns static add name=printer.lab address=10.0.0.40\n/interface bridge add name=bridge\n";
        let check = config_check(
            &plan,
            Some(wanted),
            BEFORE,
            reached,
            Syntax::Routeros,
            &hide,
        );
        assert!(check.ok, "{}", check.detail);

        let missed = "/interface bridge add name=bridge\n/ip dns static add name=other.lab address=10.0.0.9\n";
        let check = config_check(&plan, Some(wanted), BEFORE, missed, Syntax::Routeros, &hide);
        assert!(!check.ok);
        assert!(
            check.detail.contains("printer.lab") && check.detail.contains("other.lab"),
            "it names what differs: {}",
            check.detail
        );

        // A change that only says what to send still cannot be checked.
        let check = config_check(&plan, None, BEFORE, reached, Syntax::Routeros, &hide);
        assert!(!check.ok);
        assert!(
            check.detail.contains("could not be predicted"),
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
        let check = config_check(&plan, None, before, &as_predicted, Syntax::Ios, &hide);
        assert!(check.ok, "{}", check.detail);
        let swapped = format!(
            "{before}policy-map WAN\n class VIDEO\n  bandwidth percent 20\n class VOICE\n  priority percent 10\n"
        );
        let check = config_check(&plan, None, before, &swapped, Syntax::Ios, &hide);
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
