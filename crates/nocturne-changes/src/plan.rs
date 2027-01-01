//! Turning an intent into the exact commands that will be sent, and working
//! out what they will do before anybody is asked to approve them.
//!
//! Everything here happens over one CLI session and changes nothing on the
//! device: it reads the running configuration, computes the commands,
//! *applies them to a copy of the configuration in memory* to predict the
//! result, computes the rollback from the same pair, and classifies the lot.
//! The prediction is what the apply compares the device against afterwards,
//! so what is shown, what is sent and what is verified are the same thing.

use nocturne_app::App;
use nocturne_app::collect;
use nocturne_app::connect::Cli;
use nocturne_app::error::{AppError, AppResult};
use nocturne_app::model::Device;
use nocturne_app::util::now_ms;
use nocturne_drivers::hier::{self, ApplyReport, ConfigTree, Syntax};
use nocturne_drivers::model::{Interface, Kind, Neighbor};
use nocturne_drivers::policy::CommandClass;
use nocturne_drivers::profile::Platform;
use nocturne_drivers::session::DriverError;
use nocturne_drivers::typed::Typing;
use serde_json::json;
use sha2::{Digest, Sha256};

use crate::abbrev::{self, Verdict};
use crate::apart::{self, Running};
use crate::apply;
use crate::compare;
use crate::db;
use crate::model::{GuardPlan, Intent, Options, Plan, ProtectedHit, RiskLevel};
use crate::protect;
use crate::redact::{self, Hider};
use crate::risk;
use crate::rollback::named;
use crate::settings::Settings;
use crate::typed;

/// Sub-commands that only mean something inside a section. Typing one at the
/// top level is a mistake, not a command to guess at.
const SUB_COMMANDS: &[&str] = &[
    "switchport",
    "shutdown",
    "description ",
    "ip address ",
    "ip ospf ",
    "ip access-group ",
    "ip helper-address ",
    "speed ",
    "duplex ",
    "channel-group ",
    "spanning-tree portfast",
    "spanning-tree bpduguard",
    "spanning-tree cost",
    "spanning-tree port-priority",
    "exec-timeout ",
    "transport input",
    "transport output",
    "access-class ",
    "network ",
    "neighbor ",
    "redistribute ",
    "passive-interface ",
    "standby ",
    "encapsulation ",
    "vrf forwarding ",
    "permit ",
    "deny ",
    "remark ",
    "name ",
];

/// Apply `commands` to `running` and give back the predicted configuration.
pub fn predict(running: &str, commands: &[String], syntax: Syntax) -> (ConfigTree, ApplyReport) {
    let mut tree = ConfigTree::parse(running, syntax);
    let report = tree.apply(commands, syntax);
    (tree, report)
}

/// Check a hand-written list of configuration lines.
///
/// Returns the lines as they will be sent, plus the words in them Nocturne
/// does not recognise (which stop the change from being called low risk).
///
/// A refusal names the line it is about, and a refusal is an error message:
/// it goes to the caller, into a job's record and its log. So the line is
/// named with its secret value hidden (`hide`), like everything else that is
/// said about a change.
fn validate_lines(
    lines: &[String],
    syntax: Syntax,
    typing: &Typing,
    hide: &Hider,
) -> AppResult<(Vec<String>, Vec<String>)> {
    let mut commands: Vec<String> = Vec::new();
    let mut unknown: Vec<String> = Vec::new();
    let mut section: Option<String> = None;
    for typed::Written {
        index,
        text,
        banner,
    } in typed::commands_of(lines, syntax, typing)
    {
        let line = text.trim();
        if line.is_empty() || line.starts_with('!') || line.starts_with('#') {
            continue;
        }
        // The line as it may be quoted.
        let shown = hide.text(line);
        let shown = shown.as_str();
        let refuse = |message: String| {
            Err(AppError::invalid(message).with_details(json!({
                "index": index,
                "line": shown,
                "section": section.as_deref().map(|open| hide.line(open)),
            })))
        };
        if !banner && line.contains(['\n', '\r']) {
            return refuse(format!(
                "`{shown}` contains a line break; give one command per line"
            ));
        }
        let lower = line.to_ascii_lowercase();
        if lower.starts_with("interface range ") {
            return refuse(format!(
                "`{shown}` configures several ports at once, and Nocturne cannot predict (or verify, or roll back) what it does to each of them. Write one `interface …` section per port."
            ));
        }
        if syntax == Syntax::Ios {
            // Examined with its value hidden: a community or a password made
            // of lower-case letters is a value, not a keyword somebody
            // abbreviated or one Nocturne does not know — and the word that
            // is reported ends up in an error or in the reasons for the risk.
            // (Of a banner only the first line is a command.)
            match abbrev::inspect(shown.lines().next().unwrap_or(shown)) {
                Verdict::Full => {}
                Verdict::Refuse(message) => {
                    // The rules know a secret by the keywords in front of it,
                    // and these are the keywords that were not understood:
                    // the line is pointed at, not quoted.
                    return Err(AppError::invalid(message).with_details(json!({"index": index})));
                }
                Verdict::Unknown(word) => {
                    if !unknown.contains(&word) {
                        unknown.push(word);
                    }
                }
            }
            // A marking the prediction cannot spell the way the device will
            // print it back would be sent, and the change rolled back by its
            // own verification.
            if let Some(problem) = hier::marking_problem(line) {
                return refuse(hide.text(&format!(
                    "`{shown}` cannot be checked after it is sent: {problem}"
                )));
            }
        }
        let opens = hier::opens_section(line, syntax);
        if lower == "exit" || lower == "quit" || lower == "end" {
            section = None;
            commands.push(line.to_string());
            continue;
        }
        if opens {
            section = Some(line.to_string());
            commands.push(line.to_string());
            continue;
        }
        match &section {
            None => {
                if let Some(sub) = SUB_COMMANDS.iter().find(|sub| {
                    lower.starts_with(**sub)
                        || lower
                            .strip_prefix("no ")
                            .is_some_and(|rest| rest.starts_with(**sub))
                }) {
                    return refuse(format!(
                        "`{shown}` is a sub-command (`{}` belongs inside a section): put the `interface …`, `line …`, `router …` or `vlan …` line it belongs to in front of it.",
                        sub.trim()
                    ));
                }
            }
            Some(open) => {
                if hier::is_global(line, syntax) {
                    let open = hide.line(open);
                    return refuse(format!(
                        "`{shown}` is a top-level command but `{open}` is still open. Put an `exit` in front of it: Nocturne will not guess whether you meant it to apply to `{open}`."
                    ));
                }
            }
        }
        commands.push(line.to_string());
    }
    if commands.is_empty() {
        return Err(AppError::invalid(
            "there are no configuration lines to send",
        ));
    }
    Ok((commands, unknown))
}

/// Drop the commands that remove configuration, keeping the sections that
/// still have something to do. This is what makes an `Intended` change
/// additive: the configuration must be *present*, not exclusive.
///
/// `running` is what the device has, `config` what has to be present.
fn strip_removals(
    commands: &[String],
    running: &ConfigTree,
    config: &ConfigTree,
    syntax: Syntax,
) -> Vec<String> {
    let leaves = |line: &str| matches!(line.trim(), "exit" | "quit" | "end" | "return");
    let has = |tree: &ConfigTree, path: &[&str], line: &str| {
        let path: Vec<&str> = path.iter().copied().chain([line]).collect();
        tree.find(&path).is_some()
    };
    let mut open: Vec<&str> = Vec::new();
    let mut kept: Vec<&String> = Vec::new();
    for command in commands {
        let line = command.trim();
        let lower = line.to_ascii_lowercase();
        if leaves(line) {
            open.pop();
            kept.push(command);
            continue;
        }
        let removes = lower.starts_with("no ")
            || lower.starts_with("undo ")
            || lower.starts_with("default interface ")
            || lower.starts_with("delete ")
            || lower.contains("switchport trunk allowed vlan remove ")
            // How a suspended VLAN is no longer one: nobody asked for that by
            // not saying that it is suspended (`asked_anyway`).
            || lower == "state active"
            // `aaa new-model` takes back the `no aaa new-model` a device
            // prints. That `config` does not repeat the one does not ask for
            // the other, and where it does ask, once is enough.
            || (has(running, &open, &format!("no {line}"))
                && (!has(config, &open, line) || (open.is_empty() && kept.contains(&command))));
        if removes {
            continue;
        }
        if hier::opens_section(line, syntax) {
            if !hier::opens_nested(line, syntax) {
                open.clear();
            }
            open.push(line);
        }
        kept.push(command);
    }

    // A section that has nothing left to do in it is not worth entering,
    // unless entering it is what makes it: `vlan 40` has no other line.
    let mut out: Vec<String> = Vec::new();
    let mut index = 0;
    while index < kept.len() {
        let line = kept[index];
        if !hier::opens_section(line, syntax) {
            out.push(line.clone());
            index += 1;
            continue;
        }
        let mut body = 0;
        let mut end = index + 1;
        while end < kept.len() {
            let next = kept[end].trim();
            if leaves(next)
                || (hier::opens_section(next, syntax) && !hier::opens_nested(next, syntax))
            {
                break;
            }
            body += 1;
            end += 1;
        }
        let made = !hier::opens_nested(line, syntax) && !has(running, &[], line.trim());
        if body > 0 || made {
            out.push(line.clone());
            index += 1;
            continue;
        }
        index = end;
        if index < kept.len() && matches!(kept[index].trim(), "exit" | "quit") {
            index += 1;
        }
    }
    out
}

/// What an additive configuration asks for that remediation leaves out, because
/// a device that has it prints nothing: `state active` in a VLAN is the same
/// as no such line, and still makes a suspended one active again. Asked for
/// and not so yet, it is sent as it was written.
fn asked_anyway(running: &str, config: &str, commands: &[String], syntax: Syntax) -> Vec<String> {
    let (mut tree, _) = predict(running, commands, syntax);
    let mut section: Option<&str> = None;
    let mut out = Vec::new();
    for raw in config.lines() {
        let line = raw.trim();
        if !raw.starts_with(char::is_whitespace) {
            section = hier::opens_section(line, syntax).then_some(line);
        }
        let within = section.filter(|open| *open != line);
        if !hier::is_said_anyway(within, line) {
            continue;
        }
        let sent: Vec<String> = match within {
            Some(open) => vec![open.to_string(), line.to_string(), "exit".to_string()],
            None => vec![line.to_string()],
        };
        let before = tree.render();
        tree.apply(&sent, syntax);
        if tree.render() != before {
            out.extend(sent);
        }
    }
    out
}

/// The first `limit` of a list of lines, each quoted, and how many more
/// there are.
fn first_few(lines: &[String], limit: usize) -> String {
    let shown: Vec<String> = lines
        .iter()
        .take(limit)
        .map(|line| format!("`{line}`"))
        .collect();
    match lines.len() - shown.len() {
        0 => shown.join(", "),
        more => format!("{} and {more} more", shown.join(", ")),
    }
}

/// The commands a change means on this device, and why they are or are not
/// safe. The session is used to read; nothing is written.
///
/// `undo`: this takes a change back. Nobody can edit such a plan, so a line
/// of it that cannot be typed is left out and said, and not refused.
pub async fn plan_on(
    app: &App,
    cli: &mut Cli,
    intent: &Intent,
    options: &Options,
    undo: bool,
) -> AppResult<Plan> {
    let device = cli.device.clone();
    let platform = cli.platform.clone();
    let syntax = platform.profile.config.syntax;
    let settings = Settings::read(app);
    let by_hand = platform.profile.config.why_not_computed();
    // Asked first: where nothing is worked out there is nothing to read for
    // it, and the sentence is all there is to say.
    if let (Intent::Intended { .. }, Some(why)) = (intent, by_hand) {
        return Err(AppError::invalid(why));
    }

    // Everything this plan says about its lines — a refusal, a warning, a
    // reason — goes through this, taught the configuration it is about.
    let hide = Hider::for_platform(&platform);
    let read = apart::read(app, cli, apart::intended(&platform, intent))
        .await
        .map_err(|err| hide.error(err))?;
    // What the change is about, which the device may not print all of.
    let running = read.whole();
    let Running { printed, apart } = read;
    let keeps_apart = platform.profile.config.apart.as_ref();
    hide.learn(&running);
    match intent {
        Intent::Lines { lines } => hide.learn_lines(lines),
        Intent::Intended { config, .. } => hide.learn(config),
    }
    let (version, _) = app.store().config_insert(
        &device.id,
        "running",
        &printed,
        "pre-change",
        "read while planning a change",
    )?;

    let mut warnings: Vec<String> = Vec::new();
    // Named only where it is needed below: what this device does not print.
    let kept_apart = keeps_apart.filter(|_| apart.is_some());
    if let Some(spec) = kept_apart {
        warnings.push(format!(
            "`{}` shows no {what} in its running configuration, so Nocturne reads them on their own, before the change and after it. Only what that shows of them is checked, and can be put back.",
            device.name,
            what = spec.what
        ));
    }
    let (mut commands, unknown) = match intent {
        Intent::Lines { lines } => {
            typed::check_lines(lines, Some(&platform), &device.name, &hide)?;
            validate_lines(
                &apart::as_read(&platform, lines.clone()),
                syntax,
                &platform.profile.cli.typing,
                &hide,
            )?
        }
        Intent::Intended {
            config,
            exact,
            apart,
        } => {
            let config = apart::config_as_read(&platform, config);
            let untold = exact
                .then(|| apart::with_untold(&platform, &config, apart.as_deref(), &running))
                .flatten();
            if let (Some(_), Some(spec)) = (&untold, keeps_apart) {
                warnings.push(format!(
                    "`{}` shows its {what} in its running configuration now, and the configuration this goes back to was written without them: which there were is not known. They stay as they are.",
                    device.name,
                    what = spec.what
                ));
            }
            let config = untold.unwrap_or_else(|| apart::whole(&config, apart.as_deref()));
            let remediation = platform.profile.config.remediate(&running, &config);
            if !remediation.supported {
                return Err(AppError::invalid(hide.text(&format!(
                    "Nocturne cannot work out the difference between two configurations on `{}` ({}). {} Give the exact commands to send instead.",
                    platform.profile.name,
                    platform.id(),
                    remediation.warnings.join(" ")
                ))));
            }
            warnings.extend(remediation.warnings);
            let commands = if *exact {
                remediation.commands
            } else {
                let mut commands = strip_removals(
                    &remediation.commands,
                    &ConfigTree::parse(&running, syntax),
                    &ConfigTree::parse(&config, syntax),
                    syntax,
                );
                let asked = asked_anyway(&running, &config, &commands, syntax);
                commands.extend(asked);
                commands
            };
            (commands, Vec::new())
        }
    };

    let mut lost = Vec::new();
    if undo {
        let (kept, left_out) = typed::way_back(commands.clone(), &platform, &hide);
        if !kept.is_empty() {
            commands = kept;
            warnings.extend(typed::lost_warning(&left_out, &device.name));
            lost = left_out;
        }
    }
    typed::check_commands(&commands, &platform, &device.name, &hide)?;

    // The pipeline configures; it does not operate the device.
    if let Some((command, verdict)) = commands
        .iter()
        .map(|command| (command, platform.policy().classify(command)))
        .find(|(_, verdict)| verdict.class == CommandClass::Dangerous)
    {
        let command = hide.line(command);
        return Err(AppError::forbidden(format!(
            "`{command}` is refused: {}. The change pipeline configures devices, it does not operate them — use the terminal, deliberately, for that.",
            verdict.reason
        ))
        .with_details(json!({"command": command, "reason": verdict.reason})));
    }

    // A placeholder is never sent. A hand-written line that carries one is
    // refused before it gets here; this is for the lines computed from an
    // intended configuration that was copied out of a view which hides
    // values (or out of a device that masks its own): sending the line would
    // configure the placeholder as the key.
    if let Some(command) = commands
        .iter()
        .find(|command| redact::has_placeholder(command))
    {
        return Err(AppError::invalid(format!(
            "`{}` holds a redaction placeholder where a value should be, and sending it would configure the placeholder itself. The configuration it comes from was copied from a view that hides secret values: give the real value (read the change or the configuration with `redact: false`).",
            hide.line(command)
        )));
    }

    // It is there whatever the change does, and seen in no configuration: made,
    // it would be missing afterwards, and given another name, nobody would see
    // that it kept it when the change was undone.
    if let Some(spec) = keeps_apart
        && let Some(line) = apart::fixed(&platform, &commands)
    {
        return Err(AppError::invalid(format!(
            "`{}` is about one of the {} that every device of this type has and that no configuration of it shows, so what this change did to it could be neither checked nor undone. Leave it out of this change.",
            hide.line(&line),
            spec.what
        )));
    }

    // Sent, the line would be missing after the change whatever the device made
    // of it; and undoing it would take it away where it had been there before.
    if let Some(spec) = kept_apart
        && let Some((line, section)) = apart::unseen(&platform, &commands)
    {
        return Err(AppError::invalid(format!(
            "`{}` in `{section}` could be neither checked nor undone on `{}`: its running configuration shows no {}, and what is read of them on its own says nothing about such a line. Leave it out of this change, and configure it by hand. If it is not meant for `{section}`, put an `exit` in front of it.",
            hide.line(line),
            device.name,
            spec.what
        )));
    }

    // The rules for the lines of a QoS change are about what is in force after
    // each of them. Where lines are only a candidate until a commit takes them
    // together, nothing on the way is, and the device judges the whole.
    let line_by_line = syntax == Syntax::Ios && platform.profile.config.commit.is_empty();

    // Somebody who types the shares of a policy class by class, or runs a
    // template again, does not know what the device has: a share that goes up
    // comes before the one that makes room for it, and the device refuses it
    // although the policy as a whole fits. The lines are the same, each sent
    // once, but for those that come to nothing; the plan shows their order, and
    // says that it is not the one given.
    if line_by_line
        && matches!(intent, Intent::Lines { .. })
        && let Some(order) = hier::qos_room_first(&running, &commands)
    {
        let mut said = format!(
            "These lines are sent in another order than they were given. As given, {}. So what makes room goes first ({}), and the others follow as they were given.",
            order.why,
            first_few(&order.moved, 6)
        );
        if !order.left_out.is_empty() {
            said.push_str(&format!(
                " What is typed in a class that these lines take out again is left out ({}): sent after the class is gone, it would make it anew.",
                first_few(&order.left_out, 6)
            ));
        }
        warnings.push(said);
        commands = order.commands;
    }

    // The device refuses to remove a class map or policy map in use, to name
    // one that is not there yet, to attach a second policy in one direction,
    // to let a policy reserve more than 99 percent and to give its classes
    // bandwidth in two units, and not all of those refusals are worded so that
    // the driver sees them: sent, such a change would be half taken — the lines
    // before the refused one stay — and caught only by its verification. So it
    // is refused here, before anything is sent, with the reason and the way
    // past it.
    if line_by_line && let Some(refusal) = hier::qos_refusal(&running, &commands) {
        let line = hide.line(&commands[refusal.index]);
        let message = match intent {
            Intent::Lines { .. } => format!(
                "`{line}` would be refused by `{}`: {}.",
                device.name, refusal.message
            ),
            Intent::Intended { .. } => format!(
                "the commands worked out from the intended configuration would be refused by `{}` at `{line}`: {}. Check that the intended configuration defines every class map and policy map it uses, and that no policy in it reserves more than 99 percent or gives its classes bandwidth both in percent and in kbit/s.",
                device.name, refusal.message
            ),
        };
        return Err(AppError::invalid(hide.text(&message))
            .with_details(json!({"index": refusal.index, "line": line})));
    }

    // What the device will look like afterwards.
    let base = ConfigTree::parse(&running, syntax);
    let base_render = base.render();
    let (predicted_tree, report) = predict(&running, &commands, syntax);
    let predicted = predicted_tree.render();
    let guard_spec = platform.profile.config.guard.clone();
    // Whoever asks for one counts on it. A plan without it would be the
    // change they did not ask for.
    if guard_spec.is_none() && options.guard_minutes.is_some_and(|minutes| minutes > 0) {
        return Err(AppError::new(
            "unsupported",
            format!(
                "This change asks for a dead-man switch, and there is none on this device type ({}): a line that cuts Nocturne off from `{}` cannot be taken back from here. Plan it without one if that is acceptable.",
                platform.profile.name, device.name
            ),
        ));
    }
    if guard_spec.is_none() && !commands.is_empty() {
        // Before everything else there is to say about this plan.
        warnings.insert(
            0,
            format!(
                "There is no dead-man switch on this device type ({}): a line that cuts Nocturne off from `{}` cannot be taken back from here.",
                platform.profile.name, device.name
            ),
        );
    }
    warnings.extend(report.warnings.clone());
    for line in &report.unmodelled {
        warnings.push(format!(
            "Nocturne cannot predict what `{line}` changes, so the configuration after this change cannot be fully checked."
        ));
    }
    // What a share in kbit/s has to fit in is the rate of the place it applies
    // in. A configuration does not always give it, and what counts where it
    // does is the device's own (how much of it may be reserved, whether a
    // port's `bandwidth` is what it shares out), so this is said and not
    // refused: a wrong refusal could not be got past, and the device's own is
    // one the driver knows, at the first line that does not fit. A device whose
    // configuration does not fit by these figures already goes by others.
    if syntax == Syntax::Ios
        && base.qos_short().is_none()
        && let Some(short) = predicted_tree.qos_short()
    {
        warnings.push(format!(
            "By the rates the configuration gives, {short}: `{}` may refuse that line, and the change is then rolled back. Raise the rate, or ask for less.",
            device.name
        ));
    }
    // The same of a share that fits at the end and not on the way there, where
    // no order of the lines was found that avoids it.
    if line_by_line && let Some(why) = hier::qos_over_on_the_way(&running, &commands) {
        warnings.push(format!(
            "On the way, {why}, and no order of these lines avoids that: `{}` may refuse that line, and the change is then rolled back. Give each class its share once, or make this two changes, the one that lowers a share first.",
            device.name
        ));
    }
    let prediction_supported = report.supported && report.unmodelled.is_empty();
    let diff = hier::text_diff(&base_render, &predicted, Some(3));
    if commands.is_empty() {
        warnings.push(format!(
            "There is nothing to do on `{}`: its configuration already matches.",
            device.name
        ));
    }

    // The rollback is the same difference in the other direction — and it is
    // checked by applying it to the prediction.
    let mut rollback = Vec::new();
    let mut rollback_ok = commands.is_empty();
    if let Some(why) = by_hand {
        warnings.push(format!(
            "If a line is refused or a check fails, nothing is sent to undo this change: what the device accepted stays on it, and the record shows what is different. {why}"
        ));
    } else if prediction_supported && !commands.is_empty() {
        let back = platform.profile.config.remediate(&predicted, &base_render);
        let (kept, left_out) = typed::way_back(back.commands, &platform, &hide);
        rollback = kept;
        warnings.extend(typed::lost_warning(&left_out, &device.name));
        if !back.supported {
            warnings.push(
                "Nocturne cannot compute how to undo this change on this platform; it would have to be undone by hand."
                    .into(),
            );
        } else if rollback.is_empty() {
            warnings.push(
                "Nocturne could not derive any command that undoes this change; there would be nothing to roll back to."
                    .into(),
            );
        } else {
            let (restored, _) = predict(&predicted, &rollback, syntax);
            let differences = compare::differences(&base, &restored);
            if differences.is_empty() {
                rollback_ok = true;
            } else {
                warnings.push(format!(
                    "The computed rollback does not put the configuration back exactly ({}); after a failure the device may need attention by hand.",
                    differences.describe(4, &hide)
                ));
            }
            // A rollback is sent the way the change is, and a line of it the
            // device refuses leaves the device half way back: a person
            // approving the change is told now, not when it fails.
            if line_by_line && let Some(refusal) = hier::qos_refusal(&predicted, &rollback) {
                rollback_ok = false;
                warnings.push(format!(
                    "Undoing this change would be refused by `{}` at `{}`: {}; after a failure the device may need attention by hand.",
                    device.name,
                    hide.line(&rollback[refusal.index]),
                    refusal.message
                ));
            }
        }
        for warning in back.warnings {
            warnings.push(format!("Undoing this change: {warning}"));
        }
    } else if !prediction_supported {
        warnings.push(
            "Because the result cannot be predicted, no rollback could be computed from it.".into(),
        );
    }

    // What this device is, and what the commands would touch.
    let collected_neighbors = collect::latest(app, &device.id, Kind::Neighbors)?;
    let neighbors_collected = collected_neighbors.is_some();
    let neighbors: Vec<Neighbor> = collected_neighbors
        .map(|stored| stored.typed())
        .unwrap_or_default();
    let interfaces: Vec<Interface> = collect::latest(app, &device.id, Kind::Interfaces)?
        .map(|stored| stored.typed())
        .unwrap_or_default();
    let mut survey = protect::survey(&device, &base, syntax, &neighbors, &interfaces);
    // Collected and empty says no port has a neighbour; never collected says
    // nothing. The survey only sees an empty list, so the note that none were
    // ever collected is this plan's to keep or drop: the QoS kinds take a port
    // for a possible uplink on exactly that fact.
    survey.neighbors_collected = neighbors_collected;
    if neighbors_collected {
        survey
            .notes
            .retain(|note| !note.starts_with(protect::NO_NEIGHBORS_NOTE));
    }
    warnings.extend(survey.notes.clone());
    let mut protected_hits = protect::detect(&device, &survey, &commands, syntax);

    let guard_spec = platform.profile.config.guard.clone();
    let mut risk = risk::assess(&risk::Inputs {
        commands: &commands,
        syntax,
        protected_hits: &protected_hits,
        rollback_ok,
        maturity: platform.profile.maturity,
        has_guard: guard_spec.is_some(),
        unknown_keywords: &unknown,
        prediction_supported,
    });
    typed::falls_short(&mut risk, &lost);

    // A switch an earlier change left armed here goes off whatever this one
    // does. Where the device still holds something of that change, the switch
    // is its way back: to take that away and save keeps what the other left,
    // and a person decides that, whatever the lines of this change are.
    let left = db::guard_left(app, &device.id, &printed, syntax)?;
    if let Some(left) = left.as_ref().filter(|left| left.needed) {
        risk.level = risk.level.max(RiskLevel::High);
        risk.reasons.insert(
            0,
            format!(
                "`{}` left the {} of this device armed, to undo what it left on it",
                left.armed.title, left.armed.guard.name
            ),
        );
    }
    let mut wanted = guard_plan(&guard_spec, options, &settings, risk.level, left.is_some());
    // What a device keeps apart from its configuration it keeps over a reload
    // too: "every change that was not saved" is not all of this one.
    if let (Some(guard), Some(spec)) = (&mut wanted, kept_apart) {
        guard.effect = format!(
            "{}. Its {} are kept apart from that and may stay as they are at that moment: check them afterwards.",
            guard.effect.trim().trim_end_matches('.'),
            spec.what
        );
    }
    let saved = match &wanted {
        Some(_) => read_saved(cli, &platform).await,
        None => None,
    };
    // A switch that reloads the device is a way back only to what is saved.
    // With nothing saved it takes everything away, which is worse than a
    // change that went wrong, so none is armed there: not by the risk, and
    // not because somebody asked for one.
    let nothing_saved = matches!(saved, Some(Saved::Nothing));
    let guard = wanted.clone().filter(|_| !nothing_saved);
    if nothing_saved {
        risk::without_a_switch(
            &mut risk,
            "nothing is saved on this device for a dead-man switch to go back to",
        );
    }
    if let Some(left) = &left {
        let (earlier, switch) = (&left.armed.title, &left.armed.guard);
        let state = if left.needed {
            String::new()
        } else {
            format!(
                " The running configuration is as it was before `{earlier}`, so nothing is left for it to undo."
            )
        };
        let what_now = match &guard {
            None => format!(
                "This change arms none of its own ({}), so nothing in it cancels that one: cancel it by hand first ({}), or it goes off during this change or after it.",
                if nothing_saved {
                    "nothing is saved on the device"
                } else {
                    "`guard_minutes` is 0"
                },
                apply::cancelling(switch)
            ),
            Some(_) => {
                let saves = if options.save { ", and saves" } else { "" };
                let after = if left.needed {
                    format!(
                        " From then on nothing takes away what `{earlier}` left on the device: make sure that this change puts it right."
                    )
                } else {
                    String::new()
                };
                format!(
                    "This change arms its own before it sends anything, which takes the place of that one, and cancels it once it has passed its checks{saves}.{after}"
                )
            }
        };
        warnings.push(format!(
            "`{earlier}` left the {} of `{}` armed: unless somebody has cancelled it since, it fires at about {} by Nocturne's clock ({}).{state} {what_now}",
            switch.name,
            device.name,
            apply::utc(left.armed.fires_at()),
            apply::clause(&switch.effect),
        ));
    }
    if let (Some(saved), Some(switch)) = (&saved, &wanted) {
        warnings.extend(comes_back_with(
            saved,
            &device.name,
            switch,
            &printed,
            syntax,
            &hide,
        ));
    }
    if guard.is_none()
        && protected_hits
            .iter()
            .any(|hit| protect::is_management_or_access(&hit.kind))
    {
        warnings.push(match guard_spec {
            Some(_) if nothing_saved => format!(
                "This change touches the way Nocturne reaches `{}`: if it cuts the session, the device will not undo it by itself.",
                device.name
            ),
            Some(_) => "This change touches the management path and no dead-man switch will be armed; set `guard_minutes` so the device undoes the change by itself if it cuts the session.".into(),
            None => format!(
                "This change touches the way Nocturne reaches `{}`: if it cuts the session, the device will not undo it by itself.",
                device.name
            ),
        });
    }
    // Lines somebody typed, on a device type with nothing to take them back:
    // the name is typed out for every one of them, because `detect` does not
    // know every line that can cut the way in. Not a part of the risk, which
    // is about what these lines do; whether there is a switch is counted
    // there on its own.
    if platform.profile.config.guard.is_none() && matches!(intent, Intent::Lines { .. }) {
        protected_hits.push(ProtectedHit {
            kind: protect::NO_DEAD_MAN_SWITCH.into(),
            subject: device.name.clone(),
            command: String::new(),
            why: format!(
                "there is no dead-man switch on this device type: a line that cuts Nocturne off from `{}` cannot be taken back from here",
                device.name
            ),
        });
    }

    hide.learn_lines(&commands);
    hide.learn_lines(&rollback);
    let mut plan = Plan {
        plan_hash: plan_hash(
            &device,
            &commands,
            &rollback,
            &version.sha256,
            apart.as_deref(),
            options,
        ),
        commands,
        rollback,
        diff,
        risk,
        protected_hits,
        warnings,
        base_version_id: version.id,
        base_sha256: version.sha256,
        apart,
        predicted_sha256: if prediction_supported {
            hex::encode(Sha256::digest(predicted.as_bytes()))
        } else {
            String::new()
        },
        guard,
        no_way_back: by_hand.unwrap_or_default().to_string(),
        planned_at: now_ms(),
        profile: platform.profile.id.clone(),
        maturity: platform.profile.maturity.as_str().to_string(),
    };
    // The lines are kept exactly as they will be sent; what is said about
    // them (warnings, reasons, why a resource is protected) quotes them, and
    // is kept with the values hidden.
    hide.said_about(&mut plan);
    Ok(plan)
}

/// What is saved on a device whose dead-man switch would go back to it.
enum Saved {
    /// The saved configuration, as it was read.
    Text(String),
    /// Nothing was ever saved, or it was erased.
    Nothing,
    /// It could not be read, so whether there is any is not known.
    Unread(DriverError),
}

/// Read what a device would come back with. `None` for a platform that has no
/// saved configuration beside the running one: its switch goes back to
/// something else.
async fn read_saved(cli: &mut Cli, platform: &Platform) -> Option<Saved> {
    let config = &platform.profile.config;
    config.startup.as_ref()?;
    Some(match cli.session().fetch_config(true).await {
        Ok(text)
            if platform.nothing_saved(&text)
                || ConfigTree::parse(&text, config.syntax).roots.is_empty() =>
        {
            Saved::Nothing
        }
        Ok(text) => Saved::Text(text),
        Err(DriverError::Rejected { error, .. }) if platform.nothing_saved(&error) => {
            Saved::Nothing
        }
        Err(err) => Saved::Unread(err),
    })
}

/// What the dead-man switch would take away besides the change, or bring back:
/// the device comes back with its *saved* configuration, and somebody may have
/// changed the running one since it was saved. A person is told while there is
/// still time to save it.
fn comes_back_with(
    saved: &Saved,
    device: &str,
    switch: &GuardPlan,
    running: &str,
    syntax: Syntax,
    hide: &Hider,
) -> Option<String> {
    let saved = match saved {
        Saved::Text(text) => text,
        Saved::Nothing => {
            return Some(format!(
                "Nothing is saved on `{device}`: its {} would bring it back empty, so this change arms none. Save the running configuration and plan again to have a dead-man switch.",
                switch.name
            ));
        }
        Saved::Unread(err) => {
            return Some(format!(
                "Nocturne could not read what `{device}` has saved ({err}). If the dead-man switch fires, the device comes back with that, and empty if nothing was ever saved: make sure that its configuration is saved before this change."
            ));
        }
    };
    hide.learn(saved);
    // A device starts every configuration it writes with the same statement
    // (its software's version, on the IOS family). One that somebody typed or
    // copied there, or that another release wrote, also differs from the
    // running one in lines that nobody changed.
    let written_by = |text: &str| {
        ConfigTree::parse(text, syntax)
            .roots
            .first()
            .map(|node| node.text.trim().to_string())
    };
    let mut differ = compare::differences_of(saved, running, syntax);
    // The IOS family prints a certificate by its bytes in the running
    // configuration and by the name of its file in the saved one.
    for lines in [&mut differ.missing, &mut differ.unexpected] {
        lines.retain(|line| !line.starts_with("crypto pki certificate chain "));
    }
    if differ.is_empty() {
        return None;
    }
    if written_by(saved) != written_by(running) {
        return Some(format!(
            "Nocturne cannot tell whether everything `{device}` runs is saved: the software it runs now did not write its saved configuration. If the dead-man switch fires, the device comes back with the saved one. Save the running one before this change to be sure that nothing is lost."
        ));
    }
    let mut parts: Vec<String> = Vec::new();
    if !differ.unexpected.is_empty() {
        parts.push(format!("without {}", named(&differ.unexpected, hide)));
    }
    if !differ.missing.is_empty() {
        parts.push(format!("with {}", named(&differ.missing, hide)));
    }
    Some(format!(
        "What `{device}` runs is not what it has saved. If the dead-man switch fires, it comes back with its saved configuration: {}. Save the running one before this change if it is to stay.",
        parts.join(", and ")
    ))
}

/// The dead-man switch that will be armed for this plan, if any. Where an
/// earlier change left one running (`left_armed`) the plan has one whatever
/// its risk, unless it was asked not to: armed again it takes the place of the
/// one that is running, and is cancelled with it once this change is good. One
/// that is not cancelled first, because the device would be without any if it
/// then refused to arm the other.
fn guard_plan(
    spec: &Option<nocturne_drivers::profile::Guard>,
    options: &Options,
    settings: &Settings,
    level: RiskLevel,
    left_armed: bool,
) -> Option<GuardPlan> {
    let spec = spec.as_ref()?;
    let wanted = match options.guard_minutes {
        Some(0) => return None,
        Some(minutes) => minutes,
        None if level >= RiskLevel::High || left_armed => settings.guard_minutes,
        None => return None,
    };
    let minutes = wanted.clamp(1, 240);
    let substitute = |commands: &[String]| -> Vec<String> {
        commands
            .iter()
            .map(|command| command.replace("{minutes}", &minutes.to_string()))
            .collect()
    };
    Some(GuardPlan {
        name: spec.name.clone(),
        minutes,
        arm: substitute(&spec.arm),
        disarm: substitute(&spec.disarm),
        effect: spec.effect.clone(),
    })
}

/// A plan is approved by its hash: anything that changes what would be sent,
/// what would undo it, which device it is for, what it was computed against
/// or how it would be applied makes the approval invalid.
pub(crate) fn plan_hash(
    device: &Device,
    commands: &[String],
    rollback: &[String],
    base_sha256: &str,
    apart: Option<&str>,
    options: &Options,
) -> String {
    let mut hasher = Sha256::new();
    let mut field = |text: &str| {
        hasher.update(text.as_bytes());
        hasher.update([0u8]);
    };
    field(&device.id);
    field(&device.name);
    for command in commands {
        field(command);
    }
    field("--rollback--");
    for command in rollback {
        field(command);
    }
    field(base_sha256);
    // Only where there is some, so that a plan approved before plans had it
    // keeps its hash.
    if let Some(apart) = apart {
        field("--apart--");
        field(apart);
    }
    field(&serde_json::to_string(options).unwrap_or_default());
    hex::encode(hasher.finalize())
}

/// Read the platform of a device without connecting to it (for the plans
/// stored in a change).
pub fn platform_of(app: &App, device: &Device) -> Option<std::sync::Arc<Platform>> {
    nocturne_app::profiles::platform(app, &device.profile).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What is worked out for a device of the IOS grammar.
    fn remediate_ios(running: &str, intended: &str) -> Vec<String> {
        let ios = nocturne_drivers::profile::ConfigSpec {
            syntax: Syntax::Ios,
            ..Default::default()
        };
        ios.remediate(running, intended).commands
    }

    fn lines(lines: &[&str]) -> Vec<String> {
        lines.iter().map(|line| line.to_string()).collect()
    }

    /// The checks of a hand-written list, with the engine's own rules for
    /// what is a secret.
    fn validate_lines(lines: &[String], syntax: Syntax) -> AppResult<(Vec<String>, Vec<String>)> {
        super::validate_lines(lines, syntax, &Typing::default(), &Hider::for_patterns(&[]))
    }

    #[test]
    fn hand_written_lines_keep_their_order_and_drop_blanks() {
        let (commands, unknown) = validate_lines(
            &lines(&[
                "interface GigabitEthernet0/2",
                "",
                "! a comment",
                " description desk 14 ",
                "exit",
                "ntp server 192.0.2.1",
            ]),
            Syntax::Ios,
        )
        .unwrap();
        assert_eq!(
            commands,
            vec![
                "interface GigabitEthernet0/2",
                "description desk 14",
                "exit",
                "ntp server 192.0.2.1"
            ]
        );
        assert!(unknown.is_empty());
    }

    #[test]
    fn a_sub_command_without_its_section_is_refused() {
        let err = validate_lines(&lines(&["switchport access vlan 10"]), Syntax::Ios).unwrap_err();
        assert_eq!(err.code, "invalid");
        assert!(err.message.contains("sub-command"), "{}", err.message);

        // …and a top-level command inside an open section is refused too.
        let err = validate_lines(
            &lines(&["interface Gi0/1", "description x", "hostname OTHER"]),
            Syntax::Ios,
        )
        .unwrap_err();
        assert!(err.message.contains("exit"), "{}", err.message);

        // With the `exit` it is fine.
        assert!(
            validate_lines(
                &lines(&["interface Gi0/1", "description x", "exit", "hostname OTHER"]),
                Syntax::Ios
            )
            .is_ok()
        );
    }

    #[test]
    fn interface_range_and_abbreviations_are_refused() {
        let err = validate_lines(&lines(&["interface range Gi0/1 - 4"]), Syntax::Ios).unwrap_err();
        assert!(err.message.contains("several ports"), "{}", err.message);

        let err = validate_lines(&lines(&["int gi0/1"]), Syntax::Ios).unwrap_err();
        assert!(err.message.contains("`interface`"), "{}", err.message);
    }

    #[test]
    fn unknown_words_are_reported_but_the_line_is_kept() {
        let (commands, unknown) =
            validate_lines(&lines(&["frobnicate the-widget"]), Syntax::Ios).unwrap();
        assert_eq!(commands, vec!["frobnicate the-widget"]);
        assert_eq!(unknown, vec!["frobnicate"]);
    }

    #[test]
    fn a_plan_is_hashed_as_it_was_before_its_values_were_hidden() {
        // Approvals already given name hashes made this way, and the stored
        // lines they were made over are the ones sent. What a view shows is
        // not part of it: the same lines with their values hidden hash to
        // something else, which no approval names.
        let device = Device {
            id: "d1".into(),
            name: "SW1".into(),
            ..Device::default()
        };
        let options = Options::default();
        let hash = |commands: &[&str], rollback: &[&str]| {
            plan_hash(
                &device,
                &lines(commands),
                &lines(rollback),
                "the-base",
                None,
                &options,
            )
        };
        assert_eq!(
            hash(
                &["snmp-server community N0ctComm-R0 RO"],
                &["no snmp-server community N0ctComm-R0 RO"]
            ),
            // sha256 over the device's id and name, each line, the rollback,
            // the base and the options, each followed by a NUL: worked out
            // again outside Rust, not copied from a run of this function.
            "5be058fe90afe9918b6691bac301cc64882397f70d04187a9ff41be45cadffb3"
        );
        assert_ne!(
            hash(
                &["snmp-server community <secret:1> RO"],
                &["no snmp-server community <secret:1> RO"]
            ),
            hash(
                &["snmp-server community N0ctComm-R0 RO"],
                &["no snmp-server community N0ctComm-R0 RO"]
            )
        );
    }

    #[test]
    fn what_a_device_keeps_apart_is_part_of_what_is_approved() {
        let device = Device::default();
        let hash = |apart: Option<&str>| {
            plan_hash(
                &device,
                &lines(&["vlan 40"]),
                &lines(&["no vlan 40"]),
                "the-base",
                apart,
                &Options::default(),
            )
        };
        // None known, none there and another one there are three plans.
        let (unread, none, one) = (hash(None), hash(Some("")), hash(Some("vlan 20\n")));
        assert_ne!(unread, none);
        assert_ne!(none, one);
        assert_ne!(one, hash(Some("vlan 20\nvlan 30\n")));
    }

    #[test]
    fn a_secret_is_a_value_not_a_keyword_and_a_refusal_does_not_quote_it() {
        // A secret made of lower-case letters used to be taken for a keyword
        // Nocturne does not know (and named in the reasons for the risk), or
        // for an abbreviation of one it does (and the line refused).
        let (commands, unknown) = validate_lines(
            &lines(&[
                "enable secret lowercaseenablepw",
                "line vty 0 4",
                "password pass",
                "exit",
            ]),
            Syntax::Ios,
        )
        .unwrap();
        assert_eq!(
            commands,
            vec![
                "enable secret lowercaseenablepw",
                "line vty 0 4",
                "password pass",
                "exit"
            ],
            "what will be sent is what was written"
        );
        assert!(unknown.is_empty(), "{unknown:?}");

        // A refusal quotes the line with the value hidden…
        let err = validate_lines(
            &lines(&["neighbor 192.0.2.1 password lowercasebgppw"]),
            Syntax::Ios,
        )
        .unwrap_err();
        assert!(
            err.message
                .contains("`neighbor 192.0.2.1 password <hidden>` is a sub-command"),
            "{}",
            err.message
        );
        let details = err.details.clone().unwrap();
        assert_eq!(details["index"], 0);
        assert_eq!(details["line"], "neighbor 192.0.2.1 password <hidden>");
        assert!(
            !serde_json::to_string(&err)
                .unwrap()
                .contains("lowercasebgppw")
        );

        // …and where the keywords themselves were not understood, which is
        // what a secret is known by, it points at the line and quotes nothing.
        let err = validate_lines(
            &lines(&["hostname SW1", "en sec lowercaseenablepw"]),
            Syntax::Ios,
        )
        .unwrap_err();
        assert!(
            err.message.contains("`en` is an abbreviation"),
            "{}",
            err.message
        );
        assert_eq!(
            err.details.clone().unwrap(),
            serde_json::json!({"index": 1})
        );
        assert!(
            !serde_json::to_string(&err)
                .unwrap()
                .contains("lowercaseenablepw")
        );
    }

    #[test]
    fn additive_intent_drops_removals_and_the_sections_they_emptied() {
        let commands = lines(&[
            "vlan 30",
            "name Voice",
            "exit",
            "interface GigabitEthernet0/1",
            "switchport trunk allowed vlan add 30",
            "switchport trunk allowed vlan remove 20",
            "exit",
            "interface GigabitEthernet0/2",
            "no description",
            "exit",
            "no vlan 20",
        ]);
        assert_eq!(
            strip_removals(
                &commands,
                &ConfigTree::parse(
                    "interface GigabitEthernet0/1\ninterface GigabitEthernet0/2\n description x\nvlan 20\n",
                    Syntax::Ios
                ),
                &ConfigTree::parse("vlan 30\n name Voice\n", Syntax::Ios),
                Syntax::Ios
            ),
            vec![
                "vlan 30",
                "name Voice",
                "exit",
                "interface GigabitEthernet0/1",
                "switchport trunk allowed vlan add 30",
                "exit",
            ]
        );
    }

    /// A device prints some things it does not do: `no aaa new-model`, `no ip
    /// address`. A configuration that only had to be present, and did not
    /// repeat them, switched AAA on.
    #[test]
    fn additive_intent_takes_back_no_negation_and_makes_a_section_without_lines() {
        let running = "no aaa new-model\nno ip http server\ninterface Vlan1\n no ip address\n shutdown\nvlan 20\n";
        let additive = |config: &str| {
            strip_removals(
                &remediate_ios(running, config),
                &ConfigTree::parse(running, Syntax::Ios),
                &ConfigTree::parse(config, Syntax::Ios),
                Syntax::Ios,
            )
        };
        assert_eq!(
            additive("interface Vlan1\n description x\n"),
            ["interface Vlan1", "description x", "exit"]
        );
        assert_eq!(additive("ip http server\n"), ["ip http server"]);
        assert_eq!(
            additive("vlan 20\nvlan 40,41\n"),
            ["vlan 40", "exit", "vlan 41", "exit"]
        );
    }
}
