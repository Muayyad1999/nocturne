//! What is sent for an operation, and what is made of the answers.
//!
//! No radio has been recorded: every answer here was written by hand, in the
//! shape the patterns of the two example profiles were written for. They show
//! what this code does with an answer, and nothing about a device.

use pretty_assertions::assert_eq;
use serde_json::json;

use super::render::Values;
use super::section_tests::{BRIDGE, ROUTER, load, with};
use super::*;
use crate::model::{Radio, RadioRole};
use crate::profile::{Origin, Registry};

fn radio(row: serde_json::Value) -> Radio {
    serde_json::from_value(row).unwrap()
}

/// A master with everything the stack requires.
fn tower() -> Radio {
    radio(json!({
        "stack": "wireless", "interface": "wlan1", "default_name": "wlan1", "role": "master",
        "mode": "bridge", "country": "latvia", "regulatory_mode": "regulatory-domain",
        "configured_frequency": "5180", "configured_width": "20mhz", "scan_list": "default,5560",
        "managed_by": "none", "auto_channel": false, "virtual_of": "none"
    }))
}

fn set(values: &mut Values, name: &str, value: &str) {
    values.insert(name.into(), value.into());
}

fn rendered(yaml: &str, operation: &str, given: &[(&str, &str)]) -> Result<Vec<String>, String> {
    let platform = load(yaml);
    let stack = platform.profile.radio.stacks.keys().next().unwrap().clone();
    let mut values = values(&tower());
    for (name, value) in given {
        set(&mut values, name, value);
    }
    render(&platform, &stack, operation, &values)
}

#[test]
fn an_operation_is_sent_as_the_profile_says_with_the_radios_own_values() {
    for (operation, given, lines) in [
        (
            "allowed",
            &[][..],
            &[
                "/interface wireless info allowed-channels wlan1",
                r#"/interface wireless info country-info "latvia""#,
            ][..],
        ),
        (
            "effective_scan_list",
            &[],
            &["/interface wireless info scan-list wlan1"],
        ),
        ("scan", &[], &["/interface wireless scan wlan1 rounds=1"]),
        (
            "set_channel",
            &[("control_mhz", "5745")],
            &["/interface wireless set wlan1 frequency=5745"],
        ),
        (
            "set_scan",
            &[("scan_list", "default,5560,5745")],
            &["/interface wireless set wlan1 scan-list=default,5560,5745"],
        ),
    ] {
        assert_eq!(rendered(ROUTER, operation, given).unwrap(), lines);
    }
    let lab = [("interface", "Dot11Radio0"), ("control_mhz", "5745")];
    assert_eq!(
        rendered(BRIDGE, "set_channel", &lab).unwrap(),
        ["radio Dot11Radio0 set channel 5745"]
    );
}

#[test]
fn a_change_without_what_it_sets_is_not_sent_with_what_is_there() {
    for (operation, missing) in [("set_scan", "scan_list"), ("set_channel", "control_mhz")] {
        let error = rendered(ROUTER, operation, &[]).unwrap_err();
        assert!(error.contains(&format!("`{{{missing}}}`")), "{error}");
    }
    for operation in ["config_check", "guard", "single_peer", "nothing"] {
        let error = rendered(ROUTER, operation, &[]).unwrap_err();
        assert!(error.contains("has no operation"), "{error}");
    }
    let error = render(&load(ROUTER), "w60g", "allowed", &values(&tower())).unwrap_err();
    assert!(error.contains("has no radio stack `w60g`"), "{error}");
}

#[test]
fn a_value_that_is_more_than_a_value_is_refused() {
    for name in [
        "wlan 1",
        "wlan1 country=latvia",
        "wlan1;/system reboot",
        "wlan1\n/system reboot",
        "wlan1\"",
        "wlan1,wlan2",
        "wl\u{e5}n1",
        "{country}",
        "",
        " ",
    ] {
        let error = rendered(
            ROUTER,
            "set_channel",
            &[("interface", name), ("control_mhz", "5745")],
        )
        .expect_err(name);
        assert!(error.contains("does not match"), "{name:?}: {error}");
    }
    for mhz in ["5745 country=x", "57450000", "5.7", "auto"] {
        assert!(rendered(ROUTER, "set_channel", &[("control_mhz", mhz)]).is_err());
    }
}

#[test]
fn a_line_is_judged_with_the_values_in_it() {
    // Loaded with other names, and another command with this one. None of the
    // patterns of the values can know it.
    let survey = with(ROUTER, "disruptive: ['", "disruptive: ['\\bsniffer\\b', '");
    let named = [("interface", "sniffer"), ("control_mhz", "5745")];
    let error = rendered(&survey, "set_channel", &named).unwrap_err();
    assert!(error.starts_with("it is sent as a change, and"), "{error}");
    let error = rendered(&survey, "effective_scan_list", &named).unwrap_err();
    assert!(error.starts_with("it is sent as a read, and"), "{error}");

    let dangerous = with(ROUTER, "dangerous: ['", "dangerous: ['\\bboot\\b', '");
    let error = rendered(&dangerous, "scan", &[("interface", "boot")]).unwrap_err();
    assert!(error.starts_with("it is sent as a survey, and"), "{error}");

    // What the stack never changes, whatever it came in with, in any case.
    let forbidden = with(ROUTER, "never: ['", "never: ['\\btower\\b', '");
    let error = rendered(
        &forbidden,
        "set_channel",
        &[("interface", "TOWER"), ("control_mhz", "5745")],
    )
    .unwrap_err();
    assert!(error.contains(r"matches `\btower\b`"), "{error}");
}

#[test]
fn a_line_the_console_cuts_off_is_not_sent() {
    let short = with(ROUTER, "longest_line: 4096", "longest_line: 60");
    let short = short.replace(
        "{split: ',', number: '^[0-9]{4,5}$'}",
        "{split: ',', number: '[0-9]{4}'}",
    );
    // The guard does not fit in such a console, and is not what is asked here.
    let (before, guard) = short.split_once("  guard:\n").unwrap();
    let (_, after) = guard.split_once("collect:\n").unwrap();
    let (before, change) = before.split_once("      change:\n").unwrap();
    let (_, timing) = change.split_once("      timing:").unwrap();
    let operations = "operations: {allowed: [master, slave], scan: [slave], set_channel: [master], config_check: [master]}";
    let short = format!("{before}      timing:{timing}collect:\n{after}")
        .replace(operations, "operations: {}");
    let platform = load(&short);
    let mut values = values(&tower());
    assert!(render(&platform, "wireless", "effective_scan_list", &values).is_ok());
    set(&mut values, "interface", "wlan-with-a-name-of-31-letters1");
    let error = render(&platform, "wireless", "effective_scan_list", &values).unwrap_err();
    assert!(error.contains("60"), "{error}");
}

fn read(
    yaml: &str,
    operation: &str,
    role: RadioRole,
    texts: &[&str],
) -> Result<OperationRows, String> {
    let platform = load(yaml);
    let stack = platform.profile.radio.stacks.keys().next().unwrap().clone();
    read_operation(&platform, &stack, operation, role, texts)
}

/// The example stack with a parser for a second command that lists more than
/// one channel.
fn router() -> String {
    with(
        ROUTER,
        "parser: colon\n            map: {control_mhz: mhz, max_power_dbm: power}",
        r"parser: {regex: '(?m)^(?P<mhz>\d+)/(?P<power>\d+)dBm$'}
            map: {control_mhz: mhz, max_power_dbm: power}",
    )
}

#[test]
fn an_operation_read_parses_to_its_typed_rows() {
    let yaml = router();
    let read_allowed = read(
        &yaml,
        "allowed",
        RadioRole::Master,
        &[
            "5180 20/40 -\n5260 20 radar\n17:20:06 echo: system,info something else\n5745 20/40/80 -\n",
            "2412/20dBm\n5180/23dBm\n5260/20dBm\n",
        ],
    )
    .unwrap();
    let row = |control_mhz, widths: &[u32], radar, max_power_dbm| AllowedRow {
        control_mhz,
        widths: widths.to_vec(),
        radar: Some(radar),
        max_power_dbm,
        restrictions: vec![],
    };
    assert_eq!(
        read_allowed.rows,
        Rows::Allowed(vec![
            row(5180, &[20, 40], false, Some(23)),
            row(5260, &[20], true, Some(20)),
            // The second answer says nothing of it, and nothing is made up.
            row(5745, &[20, 40, 80], false, None),
        ])
    );
    assert!(read_allowed.unverified);

    let list = read(
        &yaml,
        "effective_scan_list",
        RadioRole::Slave,
        &["Flags: X - disabled\n 0 freq=5180\n 1 freq=5560\n 2 freq=5180\n"],
    )
    .unwrap();
    assert_eq!(
        list.rows,
        Rows::ScanList(vec![
            ScanEntry { control_mhz: 5180 },
            ScanEntry { control_mhz: 5560 }
        ])
    );

    let survey = read(
        &yaml,
        "scan",
        RadioRole::Master,
        &[" 0 address=48:8F:5A:00:00:01 ssid=\"a {name}; b\" freq=5180 sig=-71\n 1 address=48:8F:5A:00:00:02 freq=5200\n"],
    )
    .unwrap();
    assert!(!survey.unverified, "only the slave's is listed");
    assert_eq!(
        survey.rows,
        Rows::Heard(vec![
            Heard {
                address: "48:8F:5A:00:00:01".into(),
                ssid: Some("a {name}; b".into()),
                control_mhz: 5180,
                signal_dbm: Some(-71),
                ..Heard::default()
            },
            Heard {
                address: "48:8F:5A:00:00:02".into(),
                control_mhz: 5200,
                ..Heard::default()
            }
        ])
    );
    assert!(
        read(&yaml, "scan", RadioRole::Slave, &[""])
            .unwrap()
            .unverified,
        "and a survey may hear nobody"
    );
    // The guard's four reads are in `guard::tests`.
}

#[test]
fn a_list_that_was_not_read_whole_is_no_list() {
    let yaml = router();
    let good = "5180 20/40 -\n";
    for (texts, says) in [
        // Nothing at all, and nothing but a heading.
        (&["", "5180/23dBm\n"][..], "no channel in it"),
        // A line that was understood by nothing.
        (
            &["5180 20/40 -\n5260?\n5745 20 -\n", ""],
            "nothing could be made of `5260?`",
        ),
        (&[good, "5180/23dBm\n5260 unknown\n"], "`5260 unknown`"),
        // A refusal, of either command.
        (
            &["bad command name allowed-channels (line 1 column 26)\n", ""],
            "the device answered",
        ),
        (
            &[good, "expected end of command (line 1 column 9)\n"],
            "the device answered",
        ),
        // Words where a number belongs, and a channel that is two things.
        (&["5180 20/wide -\n", ""], "`widths` is \"wide\""),
        (&["5180 20 -\n5180 20 radar\n", ""], "5180 MHz twice"),
        (&["0 20 -\n", ""], "without its frequency"),
        (&[good], "2 commands, and 1 answers"),
        (&[good, "", ""], "2 commands, and 3 answers"),
    ] {
        let error = read(&yaml, "allowed", RadioRole::Master, texts).expect_err(says);
        assert!(error.contains(says), "{texts:?}: {error}");
    }
    // The same line twice says nothing twice.
    let twice = read(
        &yaml,
        "allowed",
        RadioRole::Master,
        &["5180 20 -\n5180 20 -\n", ""],
    );
    assert!(matches!(twice.unwrap().rows, Rows::Allowed(rows) if rows.len() == 1));

    for listing in [
        // A table, text before the items, and a line that is no part of one.
        "# FREQUENCY\n0 5180\n",
        "action timed out\n 0 freq=5180\n",
        " 0 freq=5180\naction timed out - try again\n",
        // Items without the one thing that is asked for.
        " 0 freq=5180\n 1 name=x\n",
        " 0 freq=5180-5320\n",
    ] {
        let read = read(&yaml, "effective_scan_list", RadioRole::Master, &[listing]);
        assert!(read.is_err(), "{listing:?}: {read:?}");
    }
}

#[test]
fn a_heading_is_passed_over_by_a_match_that_takes_nothing() {
    let yaml = with(
        BRIDGE,
        r"(?m)^(?P<mhz>\d{4}) +(?P<widths>\S+) +(?P<power>\d+) +(?P<flags>\S+)'",
        r"(?m)^MHz .*$|^(?P<mhz>\d{4}) +(?P<widths>\S+) +(?P<power>\d+) +(?P<flags>\S+)'",
    );
    let answer = "MHz   Widths  Power Flags\n5180  20,40   23    -\n5260  20      20    radar\n";
    let rows = read(&yaml, "allowed", RadioRole::Master, &[answer]).unwrap();
    assert!(
        matches!(&rows.rows, Rows::Allowed(rows) if rows.len() == 2 && rows[1].radar == Some(true))
    );
    // Without the alternative the heading is a line nobody understood.
    let error = read(BRIDGE, "allowed", RadioRole::Master, &[answer]).unwrap_err();
    assert!(error.contains("`MHz   Widths"), "{error}");
}

#[test]
fn a_parser_that_passes_over_lines_reads_no_operation() {
    for parser in [
        "raw",
        "{ntc: auto}",
        "{textfsm: \"Value MHZ (\\\\d+)\\n\\nStart\\n  ^${MHZ} -> Record\\n\"}",
    ] {
        let yaml = with(
            ROUTER,
            "parser: kv\n            map: {control_mhz: freq}",
            &format!("parser: {parser}\n            map: {{control_mhz: MHZ}}"),
        );
        let problems = Registry::empty()
            .add(&yaml, Origin::Builtin)
            .expect_err(parser)
            .problems;
        assert!(
            problems.iter().any(|problem| problem
                .starts_with("radio.stacks.wireless.effective_scan_list.steps[0].parser: ")
                && problem.contains("pass over a line")),
            "{problems:#?}"
        );
    }
}

#[test]
fn a_secret_in_an_answer_that_was_not_read_is_not_repeated() {
    let yaml = with(
        &router(),
        "radio:\n",
        "config: {secrets: ['(?:key)=(?P<secret>\\S+)']}\nradio:\n",
    );
    let error = read(
        &yaml,
        "effective_scan_list",
        RadioRole::Master,
        &["wpa key=topsecret1 was printed\n"],
    )
    .unwrap_err();
    assert!(
        error.contains("nothing could be made of") && !error.contains("topsecret1"),
        "{error}"
    );
}

#[test]
fn a_default_name_with_a_dot_in_it_finds_its_own_line_and_no_other() {
    let config = "/interface wireless set [ find default-name=wlanx1 ] frequency=5180\n\
                  /interface wireless set [ find default-name=wlan.1 ] frequency=5200 ssid=\"a b=c\" scan-list=default,5560\n\
                  /interface wireless set [ find default-name=wlan.12 ] frequency=5220\n";
    let platform = load(ROUTER);
    let stack = &platform.profile.radio.stacks["wireless"];
    let line = stack.line_of("wlan.1").unwrap();
    let found: Vec<&str> = config.lines().filter(|text| line.is_match(text)).collect();
    assert_eq!(found.len(), 1, "{found:?}");
    let pair = |key: &str, value: &str| (key.to_string(), value.to_string());
    assert_eq!(
        stack.properties(found[0]).unwrap(),
        [
            pair("frequency", "5200"),
            pair("ssid", "\"a b=c\""),
            pair("scan-list", "default,5560"),
        ],
        "and the selector is no property"
    );
    // One that is there twice shows twice: the second could be the change
    // nobody planned.
    assert_eq!(
        stack.properties("frequency=1 frequency=2").unwrap().len(),
        2
    );
    assert!(stack.line_of("").is_err(), "a name that was not read");
    // A count in the pattern is no name of a value.
    let counted = with(
        ROUTER,
        "line: '^/interface",
        r"line: '^/[a-z]{9} ?(?:wireless) set|^/interface",
    );
    assert!(
        load(&counted).profile.radio.stacks[0]
            .line_of("wlan1")
            .is_ok()
    );
}

#[test]
fn a_stacks_refuse_rules_are_one_evaluation_over_a_row() {
    let platform = load(ROUTER);
    let profile = &platform.profile;
    let ask = |change: serde_json::Value| {
        let mut row = serde_json::to_value(tower()).unwrap();
        for (field, value) in change.as_object().unwrap() {
            row[field] = value.clone();
        }
        refused(profile, "wireless", &radio(row))
    };
    // `managed_by: none` is a radio nobody manages.
    assert_eq!(ask(json!({})), Vec::<String>::new());
    assert_eq!(
        ask(json!({"managed_by": "capsman1", "regulatory_mode": "superchannel"})),
        [
            "capsman1 owns this radio's settings",
            "this radio is in a testing mode"
        ],
        "every rule that holds, with the row's own value"
    );
    assert_eq!(ask(json!({"auto_channel": true})).len(), 1);

    // What was not read is asked first, and is no "no".
    assert_eq!(
        ask(json!({"managed_by": null, "auto_channel": true})),
        [
            "could not read managed_by",
            "this radio is choosing its own channel"
        ]
    );
    let other = refused(profile, "wifi", &tower());
    assert!(other.len() == 1 && other[0].contains("no radio stack `wifi`"));

    // `none` is a "no" where the rule asks for one, too; and one sentence is
    // said once.
    let twice = load(&with(
        ROUTER,
        "      refuse:\n",
        "      refuse:\n        - {when: not country, why: this radio reports no country}\n        - {when: \"country == 'no_country_set'\", why: this radio reports no country}\n        - {when: \"not country or not mode\", why: this radio reports no country}\n",
    ));
    let mut tower = tower();
    for country in ["none", "None", "no_country_set"] {
        tower.country = Some(country.into());
        assert_eq!(
            refused(&twice.profile, "wireless", &tower),
            ["this radio reports no country"],
            "{country}"
        );
    }
}

#[test]
fn a_rule_that_looks_for_the_word_none_is_told_that_it_need_not() {
    for when in ["managed_by != 'none'", r#"managed_by | lower == \"None\""#] {
        let problems = Registry::empty()
            .add(
                &with(
                    ROUTER,
                    "{when: managed_by,",
                    &format!("{{when: \"{when}\","),
                ),
                Origin::Builtin,
            )
            .expect_err(when)
            .problems;
        assert!(
            problems.len() == 1
                && problems[0].starts_with("radio.stacks.wireless.refuse[0].when: ")
                && problems[0].contains("write `managed_by`"),
            "{problems:#?}"
        );
    }
}

#[test]
fn a_profile_that_is_likely_wrong_loads_and_says_so() {
    let warnings = |yaml: &str| load(yaml).warnings.clone();
    assert_eq!(warnings(ROUTER), Vec::<String>::new());
    assert_eq!(warnings(BRIDGE), Vec::<String>::new());

    // No sample of it is admitted, so its commands were not judged.
    let odd = warnings(&with(
        ROUTER,
        r"country: '^[A-Za-z0-9 ._-]{1,40}$'",
        "country: '^XQ$'",
    ));
    assert!(
        odd.len() == 1
            && odd[0].starts_with("radio.stacks.wireless.values.country: `^XQ$`")
            && odd[0].contains("latvia"),
        "{odd:#?}"
    );

    // A word for a command that takes the radio off the air, under the reads.
    for (read, word) in [
        (r"^/interface wireless \S+$", "snooper"),
        (r"^/interface wireless (?:align|freq-usage)\b", "align"),
        (r"^/tool (?:ping|flood-ping)\b", "flood-ping"),
    ] {
        let wide = warnings(&with(
            ROUTER,
            "  read_only:\n",
            &format!("  read_only:\n    - '{read}'\n"),
        ));
        assert!(
            wide.iter()
                .any(|warning| warning.starts_with("policy.read_only: ")
                    && warning.contains(&format!("`{word}`"))),
            "{read}: {wide:#?}"
        );
        assert!(
            !wide.iter().any(|warning| warning.contains("`scan`")),
            "`scan` is on the other list: {wide:#?}"
        );
    }
}

#[test]
fn a_type_that_reads_radios_says_what_takes_them_off_the_air() {
    let yaml = r#"
id: reads_radios
name: Reads radios
policy: {read_only: ['^show\b']}
radio: {stacks: {radio: {values: {interface: '[a-z]+[0-9]+'}}}}
collect:
  radio:
    - {command: show radio, stack: radio, parser: {regex: '(?P<name>\S+)'}, map: {interface: name}}
"#;
    let platform = load(yaml);
    assert_eq!(platform.warnings.len(), 1, "{:#?}", platform.warnings);
    assert!(platform.warnings[0].starts_with("policy.disruptive: "));
    // The list of device types hands it on.
    let mut registry = Registry::empty();
    registry.add(yaml, Origin::User).unwrap();
    assert_eq!(registry.list()[0].warnings, platform.warnings);
    // One that reads no radio has nothing to say of them.
    let (none, _) = yaml.split_once("collect:").unwrap();
    assert_eq!(load(none).warnings, Vec::<String>::new());
}

#[test]
fn no_built_in_type_has_a_warning() {
    for summary in Registry::builtin().0.list() {
        assert_eq!(summary.warnings, Vec::<String>::new(), "{}", summary.id);
    }
}

#[test]
fn what_no_console_takes_is_refused_when_the_section_is_loaded() {
    for (old, new, at) in [
        (
            "command: /interface wireless info scan-list {interface}",
            "command: /interface wireless info scan-list {interface} ?",
            "radio.stacks.wireless.effective_scan_list.steps[0].command: ",
        ),
        (
            "frequency={control_mhz}\"]",
            "frequency={control_mhz} comment=?\"]",
            "radio.stacks.wireless.change.set_channel.lines[0]: ",
        ),
        (
            "check: '/system scheduler print detail",
            "check: '/system scheduler print detail ? ",
            "radio.guard.check: ",
        ),
        ("\" ran\")'", "\" ran \u{e9}\")'", "radio.guard.arm[0]: "),
    ] {
        let problems = Registry::empty()
            .add(&with(ROUTER, old, new), Origin::Builtin)
            .expect_err(new)
            .problems;
        assert!(
            problems.len() == 1
                && problems[0].starts_with(at)
                && problems[0].contains(['?', '\u{e9}']),
            "{new}: {problems:#?}"
        );
    }
}
