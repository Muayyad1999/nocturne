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

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use nocturne_app::App;
use nocturne_app::collect;
use nocturne_app::connect::Cli;
use nocturne_drivers::hier::{ConfigTree, Syntax};
use nocturne_drivers::ifname;
use nocturne_drivers::model::{Direction, Interface, Kind, Neighbor, QosClass, Route};
use nocturne_drivers::policy::CommandClass;
use nocturne_drivers::profile::Platform;
use regex::Regex;
use std::sync::LazyLock;

use crate::apart;
use crate::compare::{self, Ask, Shown};
use crate::model::{Check, Intent, Plan, Said, Verify};
use crate::plan;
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

/// Run every check the options ask for. `before` is the configuration the
/// drift check confirmed the plan was computed against, `after` is the one
/// the device shows now (both already fetched by the caller). `exact` is
/// [`exact_configuration`] of the change's intent.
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
    verify: &Verify,
    baseline: &Baseline,
    before: &str,
    after: &str,
    syntax: Syntax,
    hide: &Hider,
) -> Vec<Check> {
    let mut checks = Vec::new();

    if verify.config {
        let mut against = against_the_plan(plan, before, after, &cli.platform);
        if let Some(Against { differences, .. }) = &mut against {
            confirm(cli, differences, syntax).await;
        }
        checks.push(config_check(against, exact, after, syntax, hide));
    }
    if let Some(check) = qos_check(app, cli, plan, before, syntax).await {
        checks.push(check);
    }

    let kinds = wanted_kinds(verify);
    let now = if kinds.is_empty() {
        None
    } else {
        match collect::run_on(app, cli, &kinds).await {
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
                    notes: Vec::new(),
                });
                None
            }
        }
    };

    if verify.neighbors {
        checks.push(neighbor_check(baseline, now.as_ref()));
    }
    if verify.interfaces {
        checks.push(interface_check(
            baseline,
            now.as_ref(),
            &shut_down_by(plan, syntax),
        ));
    }
    if verify.routes {
        checks.push(route_check(baseline, now.as_ref()));
    }
    for address in &verify.pings {
        checks.push(ping_check(cli, address).await);
    }
    checks.into_iter().map(|check| hide.check(check)).collect()
}

/// A device held against what the plan said it would be.
struct Against {
    differences: Vec<compare::Difference>,
    /// Lines whose effect the plan could not tell.
    unpredicted: Vec<String>,
    /// Lines no configuration of the device shows.
    unseen: Vec<String>,
}

/// `None` where nothing was predicted: on a grammar the engine cannot apply
/// commands to.
fn against_the_plan(
    plan: &Plan,
    before: &str,
    after: &str,
    platform: &Platform,
) -> Option<Against> {
    let syntax = platform.profile.config.syntax;
    let (predicted, report) = plan::predicted(before, plan, platform);
    (report.supported && !plan.commands.is_empty() || !plan.predicted_sha256.is_empty()).then(
        || Against {
            differences: compare::explain(
                &plan::in_its_words(platform, ConfigTree::parse(before, syntax)),
                &predicted,
                &plan::in_its_words(platform, ConfigTree::parse(after, syntax)),
                &plan.commands,
                syntax,
            ),
            unpredicted: report.unmodelled,
            unseen: report.unseen,
        },
    )
}

/// The one check that makes a change honest: is the device what the plan said
/// it would be?
fn config_check(
    against: Option<Against>,
    exact: Option<&str>,
    after: &str,
    syntax: Syntax,
    hide: &Hider,
) -> Check {
    let Some(Against {
        differences,
        unpredicted,
        unseen,
    }) = against
    else {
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
                    notes: Vec::new(),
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
                    notes: Vec::new(),
                }
            };
        }
        return Check {
            name: "configuration".into(),
            ok: false,
            detail: "the result of this change could not be predicted, so the configuration cannot be checked against it".into(),
            not_run: false,
            notes: Vec::new(),
        };
    };
    let notes = compare::notes(&differences, hide);
    let mut said = compare::said(&notes, 6);
    if !unseen.is_empty() {
        said.push(format!(
            "no configuration of this device shows {}, so nothing here says whether it took it",
            compare::quoted(&unseen, 4, hide)
        ));
    }
    let said = said.join("; ");
    // One line of which nobody knows what it does may have taken anything away
    // or changed it. What was sent besides it has to be there all the same.
    if !unpredicted.is_empty() {
        let ok = !notes.iter().any(|note| note.said == Said::Missing);
        let lines: Vec<String> = unpredicted
            .iter()
            .map(|line| format!("`{}`", hide.line(line)))
            .collect();
        let found = if said.is_empty() {
            "nothing else is different".to_string()
        } else {
            said
        };
        return Check {
            name: "configuration".into(),
            ok,
            detail: format!(
                "what {} changes could not be predicted, so look at it on the device: {found}",
                lines.join(", ")
            ),
            not_run: ok,
            notes,
        };
    }
    let ok = !notes.iter().any(|note| note.said.fails());
    Check {
        name: "configuration".into(),
        ok,
        detail: match (ok, said.is_empty()) {
            (true, true) => {
                "the running configuration is exactly what the plan predicted".to_string()
            }
            (true, false) => {
                format!("the running configuration is what the plan predicted; {said}")
            }
            (false, _) => {
                format!("the running configuration is not what the plan predicted — {said}")
            }
        },
        not_run: false,
        notes,
    }
}

/// Lines that are nowhere in the configuration the device prints: ask it for
/// everything it runs with, and call those it has the default.
async fn confirm(cli: &mut Cli, differences: &mut [compare::Difference], syntax: Syntax) {
    let asks: Vec<Ask> = differences
        .iter()
        .filter_map(|difference| difference.ask.clone())
        .collect();
    if asks.is_empty() {
        return;
    }
    let answers = ask(cli, &asks, syntax).await;
    let mut answers = answers.into_iter();
    for difference in differences
        .iter_mut()
        .filter(|difference| difference.ask.is_some())
    {
        match answers.next().unwrap_or(Answer::Unknown) {
            Answer::Has => {
                difference.said = Said::Default;
                difference.why = Some("it is the default, and the device has it".into());
            }
            Answer::HasNot => {
                difference.said = Said::Missing;
                difference.why =
                    Some("asked for its defaults too, the device does not have it".into());
            }
            Answer::Unknown if difference.said == Said::Default => {
                difference.why = Some("nothing says that it is on".into());
            }
            Answer::Unknown => {}
        }
    }
}

/// What a device says of a line when it is asked for its defaults too.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Answer {
    Has,
    HasNot,
    /// This device type cannot be asked, or it did not answer that.
    Unknown,
}

/// Ask the device for a part of its configuration with the defaults in it
/// (`config.running_all` of its profile), for each of these lines. Nothing is
/// said of the values: the questions name sections and the first words.
pub(crate) async fn ask(cli: &mut Cli, asks: &[Ask], syntax: Syntax) -> Vec<Answer> {
    /// Sections of a kind that are asked for one by one. Every port of a switch
    /// is one answer then, and not one each.
    const ONE_BY_ONE: usize = 4;
    let first = |text: &str| text.split_whitespace().next().unwrap_or("").to_string();
    let platform = cli.platform.clone();
    let mut sections: Vec<&str> = asks
        .iter()
        .map(|ask| ask.section.as_str())
        .filter(|section| !section.is_empty())
        .collect();
    sections.sort_unstable();
    sections.dedup();
    let many = |section: &str| {
        sections
            .iter()
            .filter(|other| first(other) == first(section))
            .count()
            > ONE_BY_ONE
    };
    let mut shown: BTreeMap<String, Option<Shown>> = BTreeMap::new();
    let mut refused = false;
    let mut out = Vec::with_capacity(asks.len());
    for ask in asks {
        let question = if ask.section.is_empty() {
            let line = ask.line.strip_prefix("no ").unwrap_or(&ask.line);
            let words: Vec<&str> = line.split_whitespace().take(2).collect();
            platform.lines_with_defaults(&words.join(" "))
        } else if many(&ask.section) {
            platform.section_with_defaults(&format!("{} ", first(&ask.section)), true)
        } else {
            platform.section_with_defaults(&ask.section, false)
        };
        let Some(question) = question else {
            out.push(Answer::Unknown);
            continue;
        };
        if !shown.contains_key(&question) {
            let answer = if refused {
                None
            } else {
                shown_by(cli, &question, syntax).await
            };
            // A device that does not know the command, or does not answer, is
            // not asked again.
            refused |= answer.is_none();
            shown.insert(question.clone(), answer);
        }
        out.push(match shown.get(&question) {
            Some(Some(shown)) => match ask.is_in(shown) {
                Some(true) => Answer::Has,
                Some(false) => Answer::HasNot,
                // It answered with the section and not with the line.
                None if !shown.is_empty() && !ask.line.starts_with("no ") => Answer::HasNot,
                None => Answer::Unknown,
            },
            _ => Answer::Unknown,
        });
    }
    out
}

/// Those of these lines the device says it has when it is asked for its
/// defaults too.
pub(crate) async fn has_anyway(cli: &mut Cli, asks: Vec<Ask>, syntax: Syntax) -> Vec<Ask> {
    if asks.is_empty() {
        return asks;
    }
    let answers = ask(cli, &asks, syntax).await;
    asks.into_iter()
        .zip(answers)
        .filter_map(|(ask, answer)| (answer == Answer::Has).then_some(ask))
        .collect()
}

/// The answer to such a question, `None` where there is none.
async fn shown_by(cli: &mut Cli, question: &str, syntax: Syntax) -> Option<Shown> {
    // Read like everything else, but for the time it may take: the device
    // writes its whole configuration to show one section of it.
    if cli.classify(question).class != CommandClass::ReadOnly
        || cli.platform.keys_for(question, false).is_err()
    {
        return None;
    }
    match cli
        .session()
        .exec_with_timeout(question, Duration::from_secs(120))
        .await
    {
        Ok(output) if output.error.is_none() => Some(Shown::of(&output.output, syntax)),
        Ok(_) => None,
        Err(err) => {
            tracing::debug!(%err, "a device did not show its defaults");
            // What is read next must not get this answer.
            let _ = cli.session().sync().await;
            None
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
    let (predicted, _) = crate::plan::predict(before, &plan.commands, &cli.platform);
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
            notes: Vec::new(),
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
                    notes: Vec::new(),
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
                notes: Vec::new(),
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
            notes: Vec::new(),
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
            notes: Vec::new(),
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
            notes: Vec::new(),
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
            detail: not_run("neighbours", baseline),
            not_run: true,
            notes: Vec::new(),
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
            notes: Vec::new(),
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
            notes: Vec::new(),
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
            detail: not_run("interfaces", baseline),
            not_run: true,
            notes: Vec::new(),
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
            notes: Vec::new(),
        }
    } else {
        Check {
            name,
            ok: false,
            detail: format!("interfaces that were up are now down: {}", down.join(", ")),
            not_run: false,
            notes: Vec::new(),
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
            detail: not_run("routes", baseline),
            not_run: true,
            notes: Vec::new(),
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
            notes: Vec::new(),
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
            notes: Vec::new(),
        }
    }
}

fn not_run(kind: &str, baseline: &Baseline) -> String {
    match baseline
        .notes
        .iter()
        .find(|note| note.starts_with(kind))
        .cloned()
    {
        Some(note) => format!("not checked: {note}"),
        None => format!(
            "not checked: this device type does not collect {kind}, so there is nothing to compare"
        ),
    }
}

static SUCCESS_RATE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)success rate is (\d+)\s*percent").expect("ping success pattern")
});
static PACKET_LOSS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)(\d+)(?:\.\d+)?%\s*packet loss").expect("packet loss pattern")
});

/// Ask the device itself to ping something it must still be able to reach.
async fn ping_check(cli: &mut Cli, address: &str) -> Check {
    let name = format!("ping {address}");
    let output = match cli.read(&format!("ping {address}")).await {
        Ok(output) => output,
        Err(err) => {
            return Check {
                name,
                ok: false,
                detail: format!("the ping could not be run: {}", err.message),
                not_run: false,
                notes: Vec::new(),
            };
        }
    };
    if let Some(error) = output.error {
        return Check {
            name,
            ok: false,
            detail: format!("the device refused the ping: {error}"),
            not_run: false,
            notes: Vec::new(),
        };
    }
    let text = output.output;
    let verdict = SUCCESS_RATE
        .captures(&text)
        .and_then(|caps| caps[1].parse::<u32>().ok())
        .map(|percent| (percent > 0, format!("{percent}% of the packets came back")))
        .or_else(|| {
            PACKET_LOSS
                .captures(&text)
                .and_then(|caps| caps[1].parse::<u32>().ok())
                .map(|loss| (loss < 100, format!("{loss}% packet loss")))
        });
    match verdict {
        Some((ok, detail)) => Check {
            name,
            ok,
            detail,
            not_run: false,
            notes: Vec::new(),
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
            notes: Vec::new(),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BEFORE: &str = "/interface bridge add name=bridge\n";

    /// What is said of a device that prints all it is asked about: nothing is
    /// put down to a default here.
    fn checked(
        plan: &Plan,
        exact: Option<&str>,
        before: &str,
        after: &str,
        profile: &str,
    ) -> Check {
        let (registry, _) = nocturne_drivers::profile::Registry::builtin();
        let platform = registry.get(profile).unwrap();
        config_check(
            against_the_plan(plan, before, after, &platform),
            exact,
            after,
            platform.profile.config.syntax,
            &Hider::for_patterns(&[]),
        )
    }

    fn unpredicted() -> Plan {
        Plan {
            commands: vec!["/ip dns static add name=printer.lab address=10.0.0.40".into()],
            predicted_sha256: String::new(),
            ..Plan::default()
        }
    }

    #[test]
    fn what_nothing_predicts_is_checked_against_the_configuration_the_change_names() {
        let wanted = "/interface bridge add name=bridge\n/ip dns static add name=printer.lab address=10.0.0.40\n";
        let plan = unpredicted();

        // The order a device prints its lines in is not a difference.
        let reached = "/ip dns static add name=printer.lab address=10.0.0.40\n/interface bridge add name=bridge\n";
        let check = checked(&plan, Some(wanted), BEFORE, reached, "mikrotik_routeros");
        assert!(check.ok, "{}", check.detail);

        let missed = "/interface bridge add name=bridge\n/ip dns static add name=other.lab address=10.0.0.9\n";
        let check = checked(&plan, Some(wanted), BEFORE, missed, "mikrotik_routeros");
        assert!(!check.ok);
        assert!(
            check.detail.contains("printer.lab") && check.detail.contains("other.lab"),
            "it names what differs: {}",
            check.detail
        );

        // A change that only says what to send still cannot be checked.
        let check = checked(&plan, None, BEFORE, reached, "mikrotik_routeros");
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
        let check = checked(&plan, None, before, &as_predicted, "cisco_ios");
        assert!(check.ok, "{}", check.detail);
        let swapped = format!(
            "{before}policy-map WAN\n class VIDEO\n  bandwidth percent 20\n class VOICE\n  priority percent 10\n"
        );
        let check = checked(&plan, None, before, &swapped, "cisco_ios");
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
                lines: vec!["hostname SW1".into()],
                as_typed: Vec::new(),
            }),
            None
        );
    }
}
