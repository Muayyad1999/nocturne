use super::*;
use crate::profile::{PolicySpec, Registry};

/// The policy of a device type that comes with Nocturne.
fn shipped(id: &str) -> Policy {
    let (registry, errors) = Registry::builtin();
    assert!(errors.is_empty(), "{errors:#?}");
    registry.get(id).expect(id).policy().clone()
}

fn patterns(list: &[&str]) -> Vec<String> {
    list.iter().map(|pattern| pattern.to_string()).collect()
}

fn spec(read_only: &[&str], disruptive: &[&str], dangerous: &[&str]) -> PolicySpec {
    PolicySpec {
        read_only: patterns(read_only),
        disruptive: patterns(disruptive),
        dangerous: patterns(dangerous),
        ..PolicySpec::default()
    }
}

/// The same lists where the command line is a shell.
fn shell(read_only: &[&str], disruptive: &[&str], dangerous: &[&str]) -> Policy {
    Policy::new(&PolicySpec {
        shell: true,
        ..spec(read_only, disruptive, dangerous)
    })
    .unwrap()
}

fn cli(read_only: &[&str], disruptive: &[&str], dangerous: &[&str]) -> Policy {
    Policy::new(&spec(read_only, disruptive, dangerous)).unwrap()
}

fn class(command: &str) -> CommandClass {
    shipped("cisco_ios").classify(command).class
}

#[test]
fn show_commands_and_their_abbreviations_are_read_only() {
    for command in [
        "show running-config",
        "sh ip int br",
        "sho ver",
        "show interfaces status | include connected",
        "show run | section router ospf",
        "ping 10.0.0.1",
        "traceroute 8.8.8.8",
        "terminal length 0",
        "dir flash:",
        "  show vlan brief  ",
    ] {
        assert_eq!(class(command), CommandClass::ReadOnly, "{command}");
    }
}

#[test]
fn anything_unknown_is_a_change() {
    for command in [
        "configure terminal",
        "conf t",
        "write memory",
        "wr",
        "copy running-config startup-config",
        "copy run start",
        "copy running-config tftp://10.0.0.5/backup.cfg",
        "clear counters",
        "interface Gi0/1",
        "shutdown",
        "vlan 30",
        "debug ip packet",
        "show",
    ] {
        assert_eq!(class(command), CommandClass::Change, "{command}");
    }
}

#[test]
fn destructive_commands_are_flagged_even_abbreviated() {
    for command in [
        "reload",
        "rel in 5",
        "erase startup-config",
        "er st",
        "write erase",
        "wr e",
        "format flash:",
        "delete /force flash:config.text",
        "del vlan.dat",
        "configure replace flash:backup.cfg",
        "copy tftp://10.0.0.5/x.cfg startup-config",
        "copy flash:old.cfg running-config",
        "copy scp://user@10.0.0.5/ios.bin flash:",
        "tclsh",
        "clear line 2",
    ] {
        assert_eq!(class(command), CommandClass::Dangerous, "{command}");
    }
}

#[test]
fn pipes_that_write_and_chained_commands_are_not_read_only() {
    assert_eq!(
        class("show running-config | redirect tftp://10.0.0.5/leak.cfg"),
        CommandClass::Change
    );
    assert_eq!(
        class("show tech-support | tee flash:tech.txt"),
        CommandClass::Change
    );
    assert_eq!(class("show tech | append flash:x"), CommandClass::Change);
    assert_eq!(class("show version ; reload"), CommandClass::Dangerous);
    assert_eq!(
        class("show version\nconfigure terminal"),
        CommandClass::Change
    );
    // A pipe or semicolon inside a quoted regex is just text.
    assert_eq!(
        class("show logging | include \"err|crit;\""),
        CommandClass::ReadOnly
    );
}

#[test]
fn generic_policy_covers_other_vendors_basics() {
    let policy = shipped("generic");
    assert!(policy.is_read_only("display current-configuration"));
    assert!(policy.is_read_only("get system status"));
    assert!(policy.is_read_only("show configuration | display set"));
    assert_eq!(
        policy.classify("request system reboot").class,
        CommandClass::Dangerous
    );
    assert_eq!(
        policy.classify("/system reset-configuration").class,
        CommandClass::Dangerous
    );
    assert_eq!(
        policy.classify("commit confirmed 5").class,
        CommandClass::Change
    );
    assert_eq!(
        policy
            .classify("show configuration | save /var/tmp/x")
            .class,
        CommandClass::Change
    );
}

#[test]
fn shell_lines_are_judged_command_by_command() {
    let policy = shell(
        &[
            r"^uname(\s+-[a-z]+)*$",
            r"^cat\s+/proc/[\w/]+$",
            r"^grep\s+[\w .'|-]+$",
        ],
        &[],
        &[r"^rm\b", r"^reboot\b"],
    );
    for command in [
        "uname -a",
        "cat /proc/meminfo",
        "cat /proc/meminfo | grep MemTotal",
        "uname -a; cat /proc/uptime",
        "uname -a && cat /proc/uptime",
        "cat /proc/meminfo | grep 'Mem|Swap'",
    ] {
        assert_eq!(
            policy.classify(command).class,
            CommandClass::ReadOnly,
            "{command}"
        );
    }
    for command in [
        // What follows a pipe or a control operator is a command of its own.
        "cat /proc/meminfo | sh",
        "uname -a && touch /tmp/x",
        "uname -a || touch /tmp/x",
        "uname -a & touch /tmp/x",
        // Substitutions run commands, redirections write files, even inside double quotes.
        "uname -a $(touch /tmp/x)",
        "uname `touch /tmp/x`",
        "grep \"$(touch /tmp/x)\"",
        "cat /proc/meminfo > /tmp/x",
        "cat /proc/meminfo 2>/dev/null",
        "cat < /proc/meminfo",
        "FOO=1 uname -a",
    ] {
        assert_eq!(
            policy.classify(command).class,
            CommandClass::Change,
            "{command}"
        );
    }
    for command in [
        "uname -a; rm -rf /tmp/x",
        "cat /proc/meminfo | rm -rf /tmp/x",
        "uname -a && reboot",
    ] {
        assert_eq!(
            policy.classify(command).class,
            CommandClass::Dangerous,
            "{command}"
        );
    }
    let verdict = policy.classify("cat /proc/meminfo | sh");
    assert!(verdict.reason.contains("`sh`"), "{}", verdict.reason);
    // On a network CLI a `|` is followed by a filter, and `sh` is none.
    let cli = cli(&[r"^cat\b"], &[], &[r"^rm\b"]);
    assert_eq!(
        cli.classify("cat /proc/meminfo | sh").class,
        CommandClass::Change
    );
}

#[test]
fn disruptive_sorts_between_change_and_dangerous() {
    use CommandClass::{Change, Dangerous, Disruptive, ReadOnly};
    assert!(ReadOnly < Change && Change < Disruptive && Disruptive < Dangerous);
    assert_eq!(serde_json::to_value(Disruptive).unwrap(), "disruptive");

    // A line is as bad as its worst part, so the order is what decides a
    // line that mixes them, whichever part comes first.
    let policy = cli(&[r"^show\b"], &[r"^survey\b"], &[r"^reload\b"]);
    for (line, class) in [
        ("show version ; survey wlan1", Disruptive),
        ("configure terminal ; survey wlan1", Disruptive),
        ("survey wlan1 ; configure terminal", Disruptive),
        ("survey wlan1 ; reload", Dangerous),
        ("reload ; survey wlan1", Dangerous),
        ("show version ; configure terminal", Change),
    ] {
        assert_eq!(policy.classify(line).class, class, "{line}");
    }

    // One command on the disruptive and the dangerous list is dangerous,
    // the worse of the two, on a network CLI and in a shell alike.
    let lists: [&[&str]; 3] = [&[r"^show\b"], &[r"^survey\b"], &[r"^survey\s+all\b"]];
    let both = cli(lists[0], lists[1], lists[2]);
    let verdict = both.classify("survey all");
    assert_eq!(verdict.class, Dangerous, "{verdict:?}");
    assert_eq!(
        verdict.reason,
        "`survey all` can take the device, its configuration or its software away"
    );
    assert_eq!(both.classify("survey wlan1").class, Disruptive);
    assert_eq!(
        shell(lists[0], lists[1], lists[2])
            .classify("survey all")
            .class,
        Dangerous
    );
}

#[test]
fn a_command_on_both_lists_is_disruptive_not_read_only() {
    use crate::profile::{Origin, Registry};
    // The read-only patterns are as broad as RouterOS's are: `monitor`
    // reads, and so, by the pattern, does `align monitor`, which takes
    // the card into alignment mode.
    const PROFILE: &str = r#"
id: radio_os
name: Radio OS
policy:
  read_only:
    - '^/?interface(?:\s+[\w\-]+)*\s+monitor\s+[\w\-,.]+(?:\s+once)?\s*$'
    - '^/?interface(?:\s+wireless)?\s+print(?:\s+detail)?\s*$'
  disruptive:
    - '^/?interface\s+wireless\s+(?:scan|align)\b'
"#;
    let mut registry = Registry::empty();
    let platform = registry.add(PROFILE, Origin::User).unwrap();
    let policy = platform.policy();
    assert!(policy.is_read_only("/interface wireless monitor wlan1 once"));
    assert!(policy.is_read_only("/interface wireless print detail"));
    let survey = "/interface wireless align monitor wlan1";
    let verdict = policy.classify(survey);
    assert_eq!(verdict.class, CommandClass::Disruptive, "{verdict:?}");
    // The words a person reads wherever it is refused, as the
    // specification gives them.
    assert_eq!(
        verdict.reason,
        "`/interface wireless align monitor wlan1` takes the radio off the air; it can only be run as a survey, from Monitoring → Radio links"
    );
    assert_eq!(verdict.reason, format!("`{survey}` {DISRUPTIVE_REFUSAL}"));
    assert!(!policy.is_read_only(survey));

    // Behind an output filter on a network CLI, the command is still what
    // decides.
    let cli = cli(&[r"^show\b"], &[r"^show radio scan\b"], &[r"^reload\b"]);
    assert_eq!(
        cli.classify("show radio scan wlan1 | include 5180").class,
        CommandClass::Disruptive
    );
    assert_eq!(
        cli.classify("show radio status wlan1 | include 5180").class,
        CommandClass::ReadOnly
    );

    // The same where the command line is a shell, where a redirection
    // would otherwise decide first.
    let shell = shell(
        &[r"^radioctl\s+(?:status|survey)\b"],
        &[r"^radioctl\s+survey\b"],
        &[r"^reboot\b"],
    );
    for (line, class) in [
        ("radioctl status wlan0", CommandClass::ReadOnly),
        ("radioctl survey wlan0", CommandClass::Disruptive),
        ("radioctl survey wlan0 > /tmp/x", CommandClass::Disruptive),
        (
            "radioctl status wlan0 && radioctl survey wlan0",
            CommandClass::Disruptive,
        ),
        (
            "radioctl status wlan0 | radioctl survey wlan0",
            CommandClass::Disruptive,
        ),
    ] {
        assert_eq!(shell.classify(line).class, class, "{line}");
    }
}

#[test]
fn a_line_with_a_key_press_in_it_is_what_it_lets_run_and_never_a_read() {
    use CommandClass::{Change, Dangerous, ReadOnly};
    for (line, class) in [
        // Ctrl+U and Ctrl+C take the `show` back, and the rest is run.
        ("show version\u{15}reload", Dangerous),
        ("show version\u{3}configure terminal", Change),
        // Ctrl+L draws the line again and leaves it as it is. Neither
        // half is a word of any list, or short for one.
        ("re\u{c}load", Dangerous),
        // A line break in quotes is the Enter key all the same.
        ("show \"version\nreload\"", Dangerous),
        // What a backspace, by either of its codes, a recalled line or a
        // key above ASCII makes of it is anybody's guess.
        ("show version\u{8}\u{8}", Change),
        ("show version\u{7f}", Change),
        ("show version\u{1b}[A", Change),
        ("show version\u{85}show clock", Change),
        ("\u{3}", Change),
        // It never makes a line better than it is without the key.
        ("reload\u{15}show version", Dangerous),
        // A tab completes the word before it. It takes nothing back, but what
        // comes of it only the device knows.
        ("show\tversion", Change),
        ("re\tload", Dangerous),
    ] {
        assert_eq!(shipped("cisco_ios").classify(line).class, class, "{line:?}");
    }
    // Where neither side is on a list the key is what there is to say, and
    // not that `[A` is no known command; it is shown, since a person
    // cannot see it.
    for (line, shown, key) in [
        (
            "show version\u{15}show clock",
            "show version^Ushow clock",
            "15",
        ),
        ("show version\u{1b}[A", "show version^[[A", "1B"),
        ("show version\u{7f}", "show version^?", "7F"),
    ] {
        assert_eq!(
            shipped("cisco_ios").classify(line).reason,
            format!(
                "`{shown}` holds a control character (U+00{key}), which is a key press to \
                 the device, so what it runs is not what is written here"
            )
        );
    }
    // One side on a list has that list's words, for that side alone.
    assert_eq!(
        shipped("cisco_ios")
            .classify("show version\u{15}reload")
            .reason,
        "`reload` can take the device, its configuration or its software away"
    );
    // In a shell the same keys edit the line.
    let shell = shell(&[r"^uname\b"], &[], &[r"^reboot\b"]);
    for (line, class) in [
        ("uname -a", ReadOnly),
        ("uname -a\u{15}reboot", Dangerous),
        ("uname -a\u{15}uname -r", Change),
    ] {
        assert_eq!(shell.classify(line).class, class, "{line:?}");
    }
}

#[test]
fn a_second_blank_does_not_take_a_command_off_its_list() {
    use CommandClass::{Change, Dangerous, Disruptive, ReadOnly};
    // The radio of docs/profiles.md, whose survey begins like a read.
    let lists: [&[&str]; 3] = [
        &[r"^radio (?:print|monitor)\b"],
        &[r"^radio monitor scan\b"],
        &[r"^factory reset\b"],
    ];
    for policy in [
        cli(lists[0], lists[1], lists[2]),
        shell(lists[0], lists[1], lists[2]),
    ] {
        for (line, class) in [
            ("radio monitor wlan1", ReadOnly),
            ("radio monitor scan wlan1", Disruptive),
            ("radio monitor  scan wlan1", Disruptive),
            ("radio monitor \t scan wlan1", Disruptive),
            ("radio   monitor scan wlan1", Disruptive),
            ("factory  reset", Dangerous),
            // The help is for the lists where a miss does harm.
            ("radio  monitor wlan1", Change),
        ] {
            assert_eq!(policy.classify(line).class, class, "{line:?}");
        }
        // It is quoted as it was written.
        assert_eq!(
            policy.classify("radio monitor  scan wlan1").reason,
            format!("`radio monitor  scan wlan1` {DISRUPTIVE_REFUSAL}")
        );
    }
}

#[test]
fn reasons_name_the_offending_part() {
    let verdict = shipped("cisco_ios").classify("show clock ; write erase");
    assert_eq!(verdict.class, CommandClass::Dangerous);
    assert!(verdict.reason.contains("write erase"));
}
