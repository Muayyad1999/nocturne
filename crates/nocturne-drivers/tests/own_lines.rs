//! What the loader takes of a device type. The policy that judges everybody
//! else's commands comes out of the same file as the commands the type sends by
//! itself, so those are held against lists that no type can change.

use nocturne_drivers::profile::{Origin, Registry};

const TYPE: &str = r#"
id: acme
name: ACME
vendor: ACME
os: AcmeOS
cli:
  prompt: '^(?P<host>[\w.\-]+)[>#]\s?$'
  config_prompt: '^[\w.\-]+\(config[^)]*\)#\s?$'
  enable: {}
  init: ['terminal length 0']
config:
  syntax: ios
  enter: ['configure terminal']
  exit: ['end']
  save: ['write memory']
  running: 'show running-config'
  startup: 'show startup-config'
  guard:
    name: reload timer
    arm: ['reload in {minutes}']
    disarm: ['reload cancel']
    effect: the device reloads
policy:
  read_only: ['^show\b']
  dangerous: ['^reload', '^erase ']
"#;

fn load(yaml: &str) -> Result<(), String> {
    Registry::builtin()
        .0
        .add(yaml, Origin::User)
        .map(|_| ())
        .map_err(|err| err.to_string())
}

#[track_caller]
fn refused(from: &str, to: &str, names: &[&str]) {
    assert!(TYPE.contains(from), "{from}");
    let problem = load(&TYPE.replacen(from, to, 1)).expect_err(to);
    for name in names {
        assert!(problem.contains(name), "`{name}` is missing in: {problem}");
    }
}

#[test]
fn an_ordinary_type_is_taken_as_it_is() {
    load(TYPE).unwrap();
}

/// An answer and the key of a pager are typed at whatever looks like a question.
#[test]
fn an_answer_is_no_command() {
    let answers =
        |answer: &str| format!("enable: {{}}\n  answers: [{{prompt: 'x', answer: {answer}}}]");
    refused(
        "enable: {}",
        &answers("reload"),
        &["cli.answers[0]", "`reload`"],
    );
    refused(
        "enable: {}",
        &answers("\"yes\\nno shutdown\""),
        &["cli.answers[0]", "line break"],
    );
    refused(
        "enable: {}",
        "enable: {}\n  pager: {pattern: '--More--', key: \" \\nno shutdown\"}",
        &["cli.pager.key", "line break"],
    );
    refused(
        "enable: {}",
        "enable: {}\n  pager: {pattern: '--More--', key: 'reload'}",
        &["cli.pager.key", "`reload`"],
    );
    refused(
        "syntax: ios",
        "syntax: ios\n  answers: [{prompt: 'x', answer: 'erase flash:'}]",
        &["config.answers[0]", "`erase flash:`"],
    );
    for harmless in ["'yes'", "''", "'y'", "'no'"] {
        load(&TYPE.replacen("enable: {}", &answers(harmless), 1)).expect(harmless);
    }
}

/// One place after the other, each with a command that takes something away.
#[test]
fn a_type_sends_nothing_by_itself_that_its_place_is_not_for() {
    let init = "['terminal length 0']";
    refused(
        init,
        "['terminal length 0', 'write erase']",
        &["cli.init[1]", "`write erase`", "; leave it out"],
    );
    refused(init, "['no logging host 192.0.2.1']", &["cli.init[0]"]);
    refused(
        "enable: {}",
        "enable: {command: 'reload'}",
        &["cli.enable.command", "`reload`"],
    );
    refused(
        "enable: {}",
        "enable: {}\n  exit: 'reload'",
        &["cli.exit", "`reload`"],
    );
    refused(
        "['configure terminal']",
        "['configure terminal', 'no ip access-group 1 in']",
        &["config.enter[1]"],
    );
    refused(
        "exit: ['end']",
        "exit: ['end', 'erase startup-config']",
        &["config.exit[1]"],
    );
    refused(
        "['write memory']",
        "['write memory', 'write erase']",
        &["config.save[1]"],
    );
    refused(
        "['write memory']",
        "['copy running-config ftp://192.0.2.1/x']",
        &["config.save[0]"],
    );
    refused(
        "['reload in {minutes}']",
        "['reload']",
        &["config.guard.arm[0]"],
    );
    refused(
        "['reload cancel']",
        "['reload']",
        &["config.guard.disarm[0]"],
    );
    refused(
        "  save:",
        "  commit: ['commit', 'request system zeroize']\n  save:",
        &["config.commit[1]"],
    );
    refused(
        "  save:",
        "  abort: ['request system reboot']\n  save:",
        &["config.abort[0]"],
    );
}

/// What a CLI's filters may do is said per filter there.
#[test]
fn a_remark_on_what_stands_behind_a_pipe_is_for_shells() {
    refused(
        "  dangerous:",
        "  change:\n    - {match: '^show x', into: '^y', says: 'does z'}\n  dangerous:",
        &["change[0].into", "line.filters"],
    );
}

/// A backup sends these at every run. That a pattern in `read_only` would help
/// is said only where it would: the other lists are tried first.
#[test]
fn the_commands_that_read_the_configuration_have_to_be_reads() {
    refused(
        "running: 'show running-config'",
        "running: 'export compact'",
        &[
            "config.running",
            "`policy.read_only` pattern",
            "another command",
        ],
    );
    for place in ["running", "startup"] {
        for (command, why) in [
            ("reload", "can take the device"),
            ("radio scan wlan1", "takes the radio off the air"),
        ] {
            let problem = load(
                &TYPE
                    .replacen(
                        &format!("{place}: 'show {place}"),
                        &format!("{place}: '{command}' #"),
                        1,
                    )
                    .replacen("policy:", "policy:\n  disruptive: ['^radio scan\\b']", 1),
            )
            .unwrap_err();
            assert!(
                problem.contains(&format!("config.{place}"))
                    && problem.contains(why)
                    && problem.contains("use another command")
                    && !problem.contains("read_only"),
                "{problem}"
            );
        }
    }
    refused(
        "running: 'show running-config'",
        "running: 'show running-config ; erase startup-config'",
        &["config.running"],
    );
    refused(
        "startup: 'show startup-config'",
        "startup: 'write terminal'",
        &["config.startup"],
    );
}

#[test]
fn a_read_only_pattern_begins_where_the_command_begins() {
    let list = r"['^show\b']";
    refused(
        list,
        r"['^show\b', 'display']",
        &["policy.read_only[1]", "`display`"],
    );
    // The `^` belongs to the first alternative alone.
    refused(list, r"['^show\b|ping ']", &["policy.read_only[0]"]);
    load(&TYPE.replacen(list, r"['^(?:show|ping)\b']", 1)).unwrap();
}

#[test]
fn a_read_only_pattern_that_takes_a_harmful_command_with_it_is_named() {
    for wide in [
        r"['^show\b', '^.*$']",
        r"['^show\b', '^\w+ ']",
        r"['^show\b', '^/']",
    ] {
        refused(
            r"['^show\b']",
            wide,
            &["policy.read_only:", "would be a read"],
        );
    }
}

/// A probe is typed into a device of which nobody knows yet what it is.
#[test]
fn a_probe_has_to_be_a_read_on_a_device_nobody_knows() {
    let own = TYPE
        .replacen(r"['^show\b']", r"['^show\b', '^acme-identify$']", 1)
        .replacen(
            "policy:",
            "detect:\n  probes:\n    - {command: acme-identify, matches: ACME}\npolicy:",
            1,
        );
    let problem = load(&own).unwrap_err();
    assert!(problem.contains("acme-identify"), "{problem}");
    load(&own.replace("command: acme-identify", "command: show version")).unwrap();
}
