//! Whether the lines of a change can be typed on its device, asked while
//! somebody can still do something about the answer.
//!
//! The session driver refuses what a console would not take as text
//! (`nocturne_drivers::typed`), and that is what keeps a device safe. This
//! asks the same question earlier: when a change is written, before a plan is
//! made and before one is approved. It answers in words for a person, with
//! secret values hidden.

use nocturne_app::error::{AppError, AppResult};
use nocturne_app::model::Device;
use nocturne_app::{App, inventory, profiles};
use nocturne_drivers::detect::GENERIC;
use nocturne_drivers::hier::{self, Syntax};
use nocturne_drivers::profile::Platform;
use nocturne_drivers::typed::{self, Reason, Typing, Untypable};
use serde_json::{Value, json};

use crate::model::{Change, Intent, Risk, RiskLevel};
use crate::redact::Hider;

/// Look at what was asked for, when it is asked for.
///
/// Tabs between words are made blanks here, in the change itself, so that
/// what is stored, planned, hashed, shown and sent is one text.
pub fn accept(app: &App, intent: &mut Intent, device: &Device) -> AppResult<()> {
    tidy(intent);
    // Of a device nobody has told the type of yet, only what is a key press
    // everywhere can be said. The plan asks again, logged in to it.
    let platform = profiles::platform(app, &device.profile)
        .ok()
        .filter(|platform| platform.id() != GENERIC);
    let hide = Hider::for_device(app, &device.id);
    match intent {
        Intent::Lines { lines, as_typed } => {
            if let Some(line) = as_typed.iter().find(|line| !lines.contains(line)) {
                return Err(AppError::invalid(format!(
                    "`{}` is to be sent as it is typed, and is not one of the lines for `{}`",
                    hide.line(line),
                    device.name
                )));
            }
            check_lines(lines, platform.as_deref(), &device.name, &hide)
        }
        // Most of a whole configuration is there already and is never typed:
        // its letters are looked at once it is known which lines are. A key
        // press belongs in no configuration.
        Intent::Intended { config, .. } => {
            for (index, line) in config.split('\n').enumerate() {
                let line = line.trim_matches(' ');
                if let Some(problem) = typed::key_press(line) {
                    return Err(refusal(
                        &problem,
                        line,
                        Some(index),
                        None,
                        &device.name,
                        &hide,
                    ));
                }
            }
            Ok(())
        }
    }
}

fn tidy(intent: &mut Intent) {
    let clean = |line: &str| typed::without_tabs(line.trim_end_matches(['\r', '\n'])).into_owned();
    match intent {
        Intent::Lines { lines, as_typed } => {
            for line in lines.iter_mut().chain(as_typed) {
                *line = clean(line);
            }
        }
        Intent::Intended { config, .. } => {
            if config.contains(['\t', '\r']) {
                // Only the line endings of Windows: a line break anywhere
                // else in a line is the Enter key.
                *config = typed::without_tabs(&config.replace("\r\n", "\n")).into_owned();
            }
        }
    }
}

/// One command of a hand-written list: where it begins, and its text. The
/// lines of a banner are one command, and its text is kept as it was written;
/// each of them alone would be typed as a command of its own.
pub struct Written {
    pub index: usize,
    pub text: String,
    pub banner: bool,
}

/// The commands a hand-written list of lines means on a console that reads
/// what is typed to it like this.
pub fn commands_of(lines: &[String], syntax: Syntax, typing: &Typing) -> Vec<Written> {
    let mut commands = Vec::with_capacity(lines.len());
    let mut index = 0;
    while let Some(line) = lines.get(index) {
        // A banner without an end is left as it is, and refused for that.
        let end = (syntax == Syntax::Ios)
            .then(|| typing.opens_banner(line.trim()))
            .flatten()
            .and_then(|sign| {
                lines[index + 1..]
                    .iter()
                    .position(|line| line.contains(sign))
            })
            .map(|after| index + 1 + after);
        commands.push(Written {
            index,
            text: match end {
                Some(end) => lines[index..=end].join("\n"),
                None => line.clone(),
            },
            banner: end.is_some(),
        });
        index = end.unwrap_or(index) + 1;
    }
    commands
}

/// Hand-written lines, as they will be typed. Comments are never sent, so
/// their letters are their own; but nobody reads past a key press in one.
pub fn check_lines(
    lines: &[String],
    platform: Option<&Platform>,
    device: &str,
    hide: &Hider,
) -> AppResult<()> {
    for (index, line) in lines.iter().enumerate() {
        let line = line.trim_matches([' ', '\t']);
        if let Some(problem) = typed::key_press(line) {
            return Err(refusal(&problem, line, Some(index), None, device, hide));
        }
    }
    let Some(platform) = platform else {
        return Ok(());
    };
    let profile = &platform.profile;
    for command in commands_of(lines, profile.config.syntax, &profile.cli.typing) {
        let text = command.text.trim();
        if text.is_empty() || text.starts_with(['!', '#']) {
            continue;
        }
        if let Err(mut problem) = platform.keys_for(text, true) {
            // Said about the line it stands in, as it was given.
            let row = problem.row.take().unwrap_or(1) - 1;
            let line = text.split('\n').nth(row).unwrap_or(text);
            return Err(refusal(
                &problem,
                line,
                Some(command.index + row),
                Some(platform),
                device,
                hide,
            ));
        }
    }
    Ok(())
}

/// Commands Nocturne worked out from an intended configuration.
pub fn check_commands(
    commands: &[String],
    platform: &Platform,
    device: &str,
    hide: &Hider,
) -> AppResult<()> {
    for command in commands {
        if let Err(problem) = platform.keys_for(command, true) {
            return Err(refusal(
                &problem,
                command,
                None,
                Some(platform),
                device,
                hide,
            ));
        }
    }
    Ok(())
}

/// Commands that put something back, without those that cannot be typed, and
/// those, named for a person.
///
/// What stood on the device before somebody's change may have been put there
/// another way (over SNMP, from a file, by a console told to take eight
/// bits). The rest of the way back is still worth having; what is missing
/// from it has to be known before the change is approved.
pub fn way_back(
    commands: Vec<String>,
    platform: &Platform,
    hide: &Hider,
) -> (Vec<String>, Vec<String>) {
    let syntax = platform.profile.config.syntax;
    let leaves = |line: &str| matches!(line.trim(), "exit" | "quit" | "end" | "return");
    let mut kept: Vec<String> = Vec::with_capacity(commands.len());
    let mut lost: Vec<String> = Vec::new();
    let mut section: Option<&str> = None;
    let mut index = 0;
    while let Some(command) = commands.get(index) {
        index += 1;
        let opens = hier::opens_section(command, syntax);
        match platform.keys_for(command, true) {
            Ok(_) => {
                kept.push(command.clone());
                if opens {
                    section = Some(command);
                } else if leaves(command) {
                    section = None;
                }
            }
            Err(problem) => {
                let (line, told) = shown(command, &problem, hide);
                let open = match section {
                    Some(open) if !opens || hier::opens_nested(command, syntax) => {
                        format!("{} / ", hide.line(open.trim()))
                    }
                    _ => String::new(),
                };
                let what = match problem.reason {
                    Reason::Long => "it is longer than the console takes".to_string(),
                    _ if told => format!("`{}`, letter {}", problem.character, problem.letter),
                    _ => "a letter of its secret value".to_string(),
                };
                lost.push(format!("`{open}{line}` ({what})"));
                if opens {
                    // What belongs inside it would be typed into whatever
                    // section is open instead.
                    index += inside(command, &commands[index..], syntax);
                }
            }
        }
    }
    (kept, lost)
}

/// How many of the commands after the one that opens a section belong to it,
/// its `exit` included.
fn inside(section: &str, commands: &[String], syntax: Syntax) -> usize {
    let mut depth = 1;
    for (index, command) in commands.iter().enumerate() {
        if matches!(command.trim(), "exit" | "quit") {
            depth -= 1;
            if depth == 0 {
                return index + 1;
            }
        } else if hier::opens_section(command, syntax) {
            if !hier::opens_nested(command, syntax) {
                return index;
            }
            depth += 1;
        } else if hier::is_global(command, syntax) && !hier::belongs_in(command, section) {
            return index;
        }
    }
    commands.len()
}

/// The lines [`way_back`] had to leave out, as a warning of the plan.
pub fn lost_warning(lost: &[String], device: &str) -> Option<String> {
    let first: Vec<&str> = lost.iter().take(4).map(String::as_str).collect();
    let more = match lost.len().checked_sub(first.len()) {
        None | Some(0) => String::new(),
        Some(more) => format!(" and {more} more"),
    };
    (!lost.is_empty()).then(|| {
        format!(
            "Nocturne cannot put this back on `{device}`, because it cannot be typed there as it stands: {}{more}. Somebody would have to do it by hand.",
            first.join(", ")
        )
    })
}

/// A plan that leaves something out is never one to wave through.
pub fn falls_short(risk: &mut Risk, lost: &[String]) {
    if lost.is_empty() {
        return;
    }
    risk.level = risk.level.max(RiskLevel::Medium);
    risk.reasons
        .push("it does not put everything back: part of it cannot be typed on this device".into());
}

/// Plans are kept, and one may be older than the rule it breaks (or than the
/// device type as it is now). It is not approved and not applied: the driver
/// would refuse it on the device, after the change had begun.
pub fn check_stored(app: &App, change: &Change) -> AppResult<()> {
    for target in &change.targets {
        let Some(plan) = &target.plan else { continue };
        let Ok(platform) = profiles::platform(app, &plan.profile) else {
            // Nothing can be sent without the device type either.
            continue;
        };
        let device = inventory::get(app, &target.device_id)
            .map(|device| device.name)
            .unwrap_or_else(|_| target.device_id.clone());
        let hide = Hider::for_platform(&platform);
        hide.learn_lines(&plan.commands);
        hide.learn_lines(&plan.rollback);
        for (lines, what) in [
            (&plan.commands, "sends"),
            (&plan.rollback, "would put back"),
        ] {
            for line in lines {
                if let Err(problem) = platform.keys_for(line, true) {
                    let told = refusal(&problem, line, None, None, &device, &hide);
                    return Err(AppError::conflict(format!(
                        "Plan `{}` again: a line it {what} cannot be typed. {}",
                        change.title, told.message
                    ))
                    .with_details(told.details.unwrap_or_default()));
                }
            }
        }
    }
    Ok(())
}

/// A line as it may be quoted, and whether the letter it is about can be told:
/// one inside a secret value cannot.
fn shown(line: &str, problem: &Untypable, hide: &Hider) -> (String, bool) {
    // Of a banner, the line of it that this is about.
    let line = match problem.row {
        Some(row) => line.split('\n').nth(row.saturating_sub(1)),
        None if problem.reason == Reason::Banner => line.split('\n').next(),
        None => Some(line),
    }
    .unwrap_or(line);
    let hidden = hide.line(&typed::visible(line));
    let at = problem.letter.saturating_sub(1);
    let up_to: String = line.chars().take(at + 1).collect();
    let from: String = line.chars().skip(at).collect();
    let told = matches!(problem.reason, Reason::Long)
        || hidden.starts_with(&typed::visible(&up_to))
        || hidden.ends_with(&typed::visible(&from));
    (hidden.trim().to_string(), told)
}

fn refusal(
    problem: &Untypable,
    line: &str,
    index: Option<usize>,
    platform: Option<&Platform>,
    device: &str,
    hide: &Hider,
) -> AppError {
    let on = format!("`{device}`");
    // The whole line as it could be typed, unless there is a secret in it.
    let written = platform
        .filter(|_| {
            matches!(problem.reason, Reason::Letter | Reason::Command) && hide.line(line) == line
        })
        .and_then(|platform| platform.profile.cli.typing.written(line));
    let strange = line.chars().filter(|ch| !ch.is_ascii()).count();
    let (line, told) = shown(line, problem, hide);
    // A key press is no part of a value anybody chose, and whoever reads this
    // has to learn that one is there.
    let told = told || matches!(problem.reason, Reason::Key | Reason::Tab | Reason::Break);
    let sentence = if told {
        problem.sentence(&on)
    } else {
        format!(
            "The secret value in this line holds a letter or sign that cannot be typed on {on} as it stands. Use one of plain Latin letters, digits and signs, and without those its console reads as a key or a command (such as `?`, `;` or `$`)."
        )
    };
    let origin = if index.is_some() {
        "The line"
    } else {
        "The line, worked out from the configurations"
    };
    let mut details = if told {
        serde_json::to_value(problem).unwrap_or_default()
    } else {
        json!({"reason": problem.reason})
    };
    if let Value::Object(fields) = &mut details {
        if let Some(index) = index {
            fields.insert("index".into(), index.into());
        }
        fields.insert("line".into(), line.clone().into());
        if let Some(written) = &written {
            fields.insert("instead_line".into(), written.clone().into());
        }
    }
    // One letter is named already; of more, nobody should be told one by one.
    let whole = written
        .filter(|_| strange > 1)
        .map(|written| format!(" All of it can be typed as `{written}`."))
        .unwrap_or_default();
    AppError::invalid(format!("{sentence}{whole} {origin}: `{line}`.")).with_details(details)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_section_that_cannot_be_opened_takes_what_belongs_in_it_along() {
        let (registry, _) = nocturne_drivers::profile::Registry::builtin();
        let platform = registry.get("cisco_ios").unwrap();
        let hide = Hider::for_patterns(&[]);
        // What nobody can open is left out with its lines, which would be
        // typed into the section before it. What stands beside it is kept.
        let now = "ntp server 192.0.2.9\n";
        let before = "\
class-map match-any caf\u{e9}
 match dscp ef
class-map match-any VOICE
 match dscp ef
policy-map WAN
 class caf\u{e9}
  bandwidth percent 10
 class VOICE
  priority percent 20
interface GigabitEthernet0/2
 description till 4
ntp server 192.0.2.1
";
        let commands = hier::remediate(now, before, Syntax::Ios).commands;
        let (kept, lost) = way_back(commands.clone(), &platform, &hide);
        let without = before
            .replace("class-map match-any caf\u{e9}\n match dscp ef\n", "")
            .replace(" class caf\u{e9}\n  bandwidth percent 10\n", "");
        assert_eq!(
            kept,
            hier::remediate(now, &without, Syntax::Ios).commands,
            "of {commands:#?}"
        );
        assert_eq!(lost.len(), 2, "{lost:?}");
        assert!(
            lost[0].starts_with("`class-map match-any caf\u{e9}`")
                && lost[1].starts_with("`policy-map WAN / class caf\u{e9}`"),
            "{lost:?}"
        );
    }

    #[test]
    fn a_secret_of_any_device_type_is_told_neither_in_the_refusal_nor_in_the_way_out() {
        let (registry, _) = nocturne_drivers::profile::Registry::builtin();
        for (profile, lines) in [
            (
                "cisco_ios",
                &[
                    "username ops secret @",
                    "enable secret @",
                    "snmp-server community @ RO",
                    "tacacs-server key @",
                    "neighbor 192.0.2.1 password @",
                    "crypto isakmp key @ address 192.0.2.1",
                ][..],
            ),
            (
                "cisco_xr",
                &["snmp-server community @ RO", "username ops secret @"],
            ),
            (
                "cisco_nxos",
                &["username ops password @", "snmp-server community @ ro"],
            ),
            (
                "arista_eos",
                &["username ops secret @", "snmp-server community @ ro"],
            ),
            (
                "hp_procurve",
                &[
                    "snmp-server community \"@\" unrestricted",
                    "password manager plaintext @",
                ],
            ),
            (
                "juniper_junos",
                &[
                    "set snmp community @ authorization read-only",
                    "set security ike policy a pre-shared-key ascii-text \"@\"",
                ],
            ),
            (
                "mikrotik_routeros",
                &[
                    "/user add name=ops password=\"@\"",
                    "/user add name=ops password=@",
                    "/ppp secret add name=ops password=\"@\"",
                    "/ip ipsec identity add secret=\"@\"",
                    "/radius add address=192.0.2.1 secret=\"@\"",
                    "/interface wireless security-profiles set default wpa2-pre-shared-key=\"@\"",
                ],
            ),
        ] {
            let platform = registry.get(profile).unwrap();
            let hide = Hider::for_platform(&platform);
            for line in lines {
                for secret in [
                    "Vault\u{e9}Door9",
                    "Vault\u{2019}Door9",
                    "Vault$Door9",
                    "Vault;Door9",
                    "Vault?Door9",
                ] {
                    let line = line.replace('@', secret);
                    let Err(refused) = check_lines(&[line], Some(&platform), "SW1", &hide) else {
                        continue;
                    };
                    let said = format!(
                        "{} {}",
                        refused.message,
                        refused.details.unwrap_or_default()
                    );
                    for part in ["Vault", "Door9", "instead", "\u{e9}", "\u{2019}", "\\\\C3"] {
                        assert!(!said.contains(part), "{profile}: {said}");
                    }
                }
            }
        }
    }
}
