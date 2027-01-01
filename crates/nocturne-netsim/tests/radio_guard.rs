//! The lab radio's schedule and marks, its node options and the faults that
//! make them go wrong (`docs/dev/spec-netsim.md`, *The lab radio*): what a
//! change that may cut a radio off has to rest on. All text here is the
//! simulator's own output; nothing in it was recorded from a real radio.

mod common;

use common::radio::{
    advance_to, air, came_up, channel, link_up, linked_pair, pair, radio, set, state, went,
};
use common::{SECOND, cfg, exec, link, output, pc, typed};
use nocturne_netsim::{
    Fault, Lab, LabError, LabEvent, LabSpec, LinkId, NodeId, NodeOptions, NodeSpec, PduKind,
};

const MINUTE: u64 = 60 * SECOND;
const GUARD: &str = "nocturne-guard-k3xmtq7mw2abzcde";

/// The line that arms a revert, as the change engine will send it: the removal
/// first, then the way back, then the mark.
fn arming(name: &str, after: u32, back: &str) -> String {
    format!(
        "schedule add {name} startup interval {after} run \"schedule remove {name}; \
         radio Dot11Radio0 set {back}; log mark \\\"{name} ran\\\"\""
    )
}

fn arm(lab: &mut Lab, node: NodeId, name: &str, after: u32, back: &str) {
    assert_eq!(exec(lab, node, &arming(name, after, back)), "");
}

/// What a field of an entry's line says; `None` where it is not printed.
fn field(lab: &mut Lab, node: NodeId, name: &str, field: &str) -> Option<String> {
    let line = exec(lab, node, &format!("show schedule {name}"));
    let (head, _) = line.split_once(" run=")?;
    head.split(' ')
        .find_map(|pair| pair.strip_prefix(&format!("{field}=")))
        .map(str::to_string)
}

fn options(lab: &mut Lab, node: NodeId, change: impl FnOnce(&mut NodeOptions)) {
    let mut options = lab.node_options(node).unwrap();
    change(&mut options);
    lab.set_node_options(node, options).unwrap();
}

fn marks(lab: &mut Lab, node: NodeId) -> String {
    exec(lab, node, "show log marks")
}

/// The radio did not go down since the events were last taken.
fn assert_held(lab: &mut Lab, node: NodeId) {
    assert_eq!(went(&lab.take_events(), node, "down"), Vec::<u64>::new());
}

fn restart(lab: &mut Lab, node: NodeId) {
    lab.set_power(node, false);
    lab.set_power(node, true);
}

// --------------------------------------------------------------- the schedule

#[test]
fn a_schedule_fires_with_no_console_and_again_after_a_restart() {
    let mut lab = Lab::new("lab");
    let node = radio(&mut lab, "TOWER-A");
    advance_to(&mut lab, 7 * SECOND);
    let entry = "schedule add beat startup interval 30 run \"log mark \\\"beat\\\"\"";
    assert_eq!(exec(&mut lab, node, entry), "");

    // One interval after it was added, to the microsecond, and not before.
    advance_to(&mut lab, 37 * SECOND - 1);
    assert_eq!(marks(&mut lab, node), "");
    lab.advance(1);
    assert_eq!(marks(&mut lab, node), "Jan  1 00:00:37: beat\n");
    // And at that interval for as long as it stands.
    advance_to(&mut lab, 97 * SECOND);
    assert_eq!(
        marks(&mut lab, node),
        "Jan  1 00:00:37: beat\nJan  1 00:01:07: beat\nJan  1 00:01:37: beat\n"
    );

    // Off, nothing runs. On again, the entry is there, because it was stored
    // the moment it was added, and counts from the start of the node.
    advance_to(&mut lab, 100 * SECOND);
    lab.set_power(node, false);
    advance_to(&mut lab, 205 * SECOND);
    lab.set_power(node, true);
    advance_to(&mut lab, 235 * SECOND - 1);
    assert_eq!(marks(&mut lab, node), "");
    lab.advance(1);
    assert_eq!(marks(&mut lab, node), "Jan  1 00:03:55: beat\n");

    // Removed, it is over; removed again, that is no mistake.
    assert_eq!(exec(&mut lab, node, "schedule remove beat"), "");
    assert_eq!(exec(&mut lab, node, "schedule remove beat"), "");
    assert_eq!(exec(&mut lab, node, "show schedule"), "");
    lab.advance(10 * MINUTE);
    assert_eq!(marks(&mut lab, node).lines().count(), 1);
    restart(&mut lab, node);
    lab.advance(10 * MINUTE);
    assert_eq!(marks(&mut lab, node), "");
}

#[test]
fn a_schedule_body_with_a_quoted_string_runs_it() {
    let (mut lab, root, station, link) = linked_pair();
    // The specification's own example: armed at 02:33:00 with 100 s.
    advance_to(&mut lab, 9180 * SECOND);
    arm(&mut lab, root, GUARD, 100, "channel 5745");
    assert_eq!(
        exec(&mut lab, root, "show schedule"),
        "name=nocturne-guard-k3xmtq7mw2abzcde interval=100 next-run=2024/01/01-02:34:40 \
         run-count=0 run=\"schedule remove nocturne-guard-k3xmtq7mw2abzcde; radio Dot11Radio0 \
         set channel 5745; log mark \\\"nocturne-guard-k3xmtq7mw2abzcde ran\\\"\"\n"
    );
    // The move it guards strands the station, whose list holds 5745 only.
    lab.advance(30 * SECOND);
    set(&mut lab, root, &["channel 5805"]);
    lab.advance(70 * SECOND - 1);
    assert!(!link_up(&lab, link));
    assert_eq!(channel(&mut lab, root), "5805");

    // The entry goes, the radio comes home and the mark says that it ran.
    lab.advance(1);
    assert_eq!(channel(&mut lab, root), "5745");
    assert_eq!(exec(&mut lab, root, &format!("show schedule {GUARD}")), "");
    assert_eq!(
        marks(&mut lab, root),
        "Jan  1 02:34:40: nocturne-guard-k3xmtq7mw2abzcde ran\n"
    );
    lab.advance(5 * SECOND);
    assert!(link_up(&lab, link));
    assert_eq!(state(&mut lab, station), "up");
    lab.advance(10 * MINUTE);
    assert_eq!(marks(&mut lab, root).lines().count(), 1, "it ran once");

    // Quotes inside quotes, a `;`, a `|` and a backslash are text there.
    let odd = r#"schedule add odd startup interval 5 run "log mark \"a;b | c\"; log mark \"\\\"q\\\" \\\\\"; show clock | include UTC; log mark \"end\"""#;
    assert_eq!(exec(&mut lab, root, odd), "");
    lab.advance(5 * SECOND);
    let printed = marks(&mut lab, root);
    let texts: Vec<&str> = printed
        .lines()
        .skip(1)
        .map(|line| line.split_once(": ").unwrap().1)
        .collect();
    assert_eq!(texts, ["a;b | c", "\"q\" \\", "end"]);
}

#[test]
fn an_entry_may_add_the_next_one() {
    let mut lab = Lab::new("lab");
    let node = radio(&mut lab, "R");
    let second =
        r#"schedule add two startup interval 7 run \"log mark \\\"two\\\"; schedule remove two\""#;
    let first =
        format!("schedule add one startup interval 3 run \"schedule remove one; {second}\"");
    assert_eq!(exec(&mut lab, node, &first), "");
    lab.advance(3 * SECOND);
    assert_eq!(
        exec(&mut lab, node, "show schedule"),
        "name=two interval=7 next-run=2024/01/01-00:00:10 run-count=0 \
         run=\"log mark \\\"two\\\"; schedule remove two\"\n"
    );
    lab.advance(MINUTE);
    assert_eq!(marks(&mut lab, node), "Jan  1 00:00:10: two\n");
    assert_eq!(exec(&mut lab, node, "show schedule"), "");
}

#[test]
fn a_line_that_is_refused_ends_the_run_and_not_the_entry() {
    let mut lab = Lab::new("lab");
    let node = radio(&mut lab, "R");
    let end = |line: &str| {
        format!(
            "log mark \\\"before\\\"; {line}; log mark \\\"after\\\"",
            line = line.replace('"', "\\\"")
        )
    };
    // Refused by the radio, by the prompt, and for want of somebody to wait
    // for it, to answer it, or to log in again.
    for line in [
        "radio Dot11Radio0 set channel 5123",
        "radio Dot11Radio0 set channel",
        "radio Dot11Radio1 set channel 5745",
        "nonsense",
        "ping 10.0.0.1",
        "telnet 10.0.0.1",
        "radio Dot11Radio0 scan",
        "reload",
        "exit",
        "schedule add e startup interval 5 run \"show clock\"",
        "log mark unquoted",
    ] {
        let node = &node;
        lab.exec(*node, "schedule remove e").unwrap();
        restart(&mut lab, *node);
        set(&mut lab, *node, &["role root", "channel 5745"]);
        let entry = format!("schedule add e startup interval 5 run \"{}\"", end(line));
        assert_eq!(exec(&mut lab, *node, &entry), "", "{line}");
        lab.take_events();
        lab.advance(10 * SECOND);
        let printed = marks(&mut lab, *node);
        let texts: Vec<&str> = printed
            .lines()
            .map(|line| line.split_once(": ").unwrap().1)
            .collect();
        assert_eq!(texts, ["before", "before"], "{line}");
        assert_eq!(
            field(&mut lab, *node, "e", "run-count").as_deref(),
            Some("2"),
            "{line}"
        );
        assert_eq!(state(&mut lab, *node), "up", "{line}");
        assert_held(&mut lab, *node);
    }
    // Lines that are no mistake do not end it: blanks, a remark, a mode.
    lab.exec(node, "schedule remove e").unwrap();
    let entry = "schedule add e startup interval 5 run \";; ! a remark; configure terminal; \
                 hostname MOVED; end; log mark \\\"done\\\";\"";
    assert_eq!(exec(&mut lab, node, entry), "");
    lab.advance(5 * SECOND);
    assert!(lab.running_config(node).unwrap().contains("hostname MOVED"));
    assert!(marks(&mut lab, node).ends_with(": done\n"));
    // One that stops in configuration mode leaves it as a person would.
    exec(&mut lab, node, "schedule remove e");
    let entry = "schedule add e startup interval 5 run \"configure terminal; hostname LEFT\"";
    exec(&mut lab, node, entry);
    lab.take_events();
    lab.advance(5 * SECOND);
    let events = lab.take_events();
    assert!(
        events
            .iter()
            .any(|event| matches!(event, LabEvent::Syslog { message, .. }
        if message == "Configured from console by console"))
    );
    // Whoever shows the node hears that an entry ran, whatever it did.
    exec(&mut lab, node, "schedule remove e");
    let entry = "schedule add e startup interval 5 run \"show clock\"";
    exec(&mut lab, node, entry);
    lab.advance(SECOND);
    lab.take_events();
    lab.advance(4 * SECOND);
    assert_eq!(lab.take_events(), [LabEvent::NodeChanged { node }]);
}

#[test]
fn an_entry_that_is_not_one_is_refused_and_nothing_is_stored() {
    let mut lab = Lab::new("lab");
    let node = radio(&mut lab, "R");
    let quotes = "% the text goes between double quotes, with \\\" for a quote in it\n";
    for (line, answer) in [
        ("schedule add a startup interval 5 run show clock", quotes),
        ("schedule add a startup interval 5 run \"show clock", quotes),
        (
            "schedule add a startup interval 5 run \"show clock\" now",
            quotes,
        ),
        ("schedule add a startup interval 5 run \"\"", quotes),
        ("schedule add a startup interval 5 run \"a\\n\"", quotes),
        (
            "schedule add a=b startup interval 5 run \"show clock\"",
            "% invalid value\n",
        ),
        ("log mark done", quotes),
        ("log mark \"a\" \"b\"", quotes),
    ] {
        assert_eq!(exec(&mut lab, node, line), answer, "{line}");
    }
    for line in [
        "schedule add a startup interval 0 run \"show clock\"",
        "schedule add a startup interval 31536001 run \"show clock\"",
        "schedule add a startup interval 5s run \"show clock\"",
        "schedule add a interval 5 run \"show clock\"",
    ] {
        let answer = exec(&mut lab, node, line);
        assert!(
            answer.contains("% Invalid input detected"),
            "{line}: {answer}"
        );
    }
    assert_eq!(exec(&mut lab, node, "show schedule"), "");
    assert_eq!(marks(&mut lab, node), "");
    assert_eq!(lab.startup_config(node).unwrap(), "");

    // A name that is taken is not silently somebody else's entry.
    exec(
        &mut lab,
        node,
        "schedule add a startup interval 50 run \"show clock\"",
    );
    assert_eq!(
        exec(
            &mut lab,
            node,
            "schedule add a startup interval 5 run \"log mark \\\"x\\\"\""
        ),
        "% schedule a exists\n"
    );
    assert_eq!(
        field(&mut lab, node, "a", "interval").as_deref(),
        Some("50")
    );

    // Only a lab radio has any of it, and only at the privileged prompt.
    let router = lab.add_node("isr4321", Some("RT"), 0.0, 0.0);
    let router = router.unwrap_or_else(|_| {
        let model = nocturne_netsim::catalog()
            .into_iter()
            .find(|m| m.kind == nocturne_netsim::NodeKind::Router)
            .unwrap();
        lab.add_node(&model.id, Some("RT"), 0.0, 0.0).unwrap()
    });
    for line in [
        "schedule remove a",
        "show schedule",
        "log mark \"x\"",
        "show log marks",
    ] {
        let answer = exec(&mut lab, router, line);
        assert!(answer.contains('%'), "{line}: {answer}");
    }
    let console = lab.console_open(node).unwrap();
    typed(&mut lab, console, "");
    let answer = typed(&mut lab, console, "show schedule");
    assert!(answer.contains("% Invalid input detected"), "{answer}");
}

#[test]
fn an_entry_is_configuration_that_is_stored_at_once_and_types_back() {
    let (mut lab, root, _, _) = linked_pair();
    cfg(
        &mut lab,
        root,
        "banner motd ^C\nradio silence\nschedule maintenance on Sunday\n^C",
    );
    exec(&mut lab, root, "write memory");
    arm(&mut lab, root, GUARD, 100, "channel 5745");
    let line = format!(
        "schedule {GUARD} startup interval 100 run \"schedule remove {GUARD}; radio \
         Dot11Radio0 set channel 5745; log mark \\\"{GUARD} ran\\\"\""
    );
    let running = lab.running_config(root).unwrap();
    let at = |text: &str| {
        running
            .find(text)
            .unwrap_or_else(|| panic!("{text}\n{running}"))
    };
    assert!(at("\nradio Dot11Radio0 role=root") < at(&line), "{running}");
    assert!(at(&line) < at("\ninterface "), "{running}");
    let stored = lab.startup_config(root).unwrap();
    assert_eq!(stored.matches(line.as_str()).count(), 1, "{stored}");
    assert!(
        stored.contains("schedule maintenance on Sunday"),
        "{stored}"
    );

    // Typed back, the configuration changes nothing, and the entry goes on
    // counting from when it was added.
    let next = field(&mut lab, root, GUARD, "next-run");
    lab.advance(40 * SECOND);
    cfg(&mut lab, root, &line);
    assert_eq!(field(&mut lab, root, GUARD, "next-run"), next);
    pretty_assertions::assert_eq!(lab.running_config(root).unwrap(), running);

    // A saved lab has it, and its node starts with it.
    let copy = Lab::from_spec(&lab.to_spec()).unwrap();
    let id = copy.node_by_name("TOWER-A").unwrap();
    assert_eq!(copy.startup_errors(id), []);
    pretty_assertions::assert_eq!(copy.running_config(id).unwrap(), running);

    // Another line of the same name takes its place, from now; `no` takes it
    // away, from the stored configuration too.
    let begun = lab.now();
    cfg(
        &mut lab,
        root,
        &format!("schedule {GUARD} startup interval 20 run \"log mark \\\"new\\\"\""),
    );
    advance_to(&mut lab, begun + 20 * SECOND);
    assert!(marks(&mut lab, root).ends_with(": new\n"));
    cfg(&mut lab, root, &format!("no schedule {GUARD}"));
    assert!(!lab.running_config(root).unwrap().contains(GUARD));
    assert!(!lab.startup_config(root).unwrap().contains(GUARD));
    lab.advance(10 * MINUTE);
    assert_eq!(marks(&mut lab, root).lines().count(), 1);
}

/// A lab file is written by hand too. However a line of it was typed, what the
/// radio boots from it is what it stores anew: an entry that was removed does
/// not come back with a restart, and a setting is not undone by the old line.
#[test]
fn a_line_of_a_lab_file_written_by_hand_is_rewritten_like_the_radios_own() {
    for (entry, settings) in [
        (
            " schedule g startup interval 50 run \"log mark \\\"g\\\"\"",
            " radio do0 tx-power=3",
        ),
        (
            "schedule g  startup interval 50 run  \"log mark \\\"g\\\"\" ",
            "radio  Dot11Radio0  tx-power=3",
        ),
        (
            "Sched g start int 50 r \"log mark \\\"g\\\"\"",
            "RAD do0 tx-power=3",
        ),
        (
            "do schedule add g startup interval 50 run \"log mark \\\"g\\\"\"",
            " DO radio do0 set tx-power 3",
        ),
    ] {
        let file = LabSpec {
            nodes: vec![NodeSpec {
                name: "R".into(),
                model: "radio-bridge".into(),
                startup_config: Some(format!("hostname X\n{settings}\n{entry}\nend\n")),
                ..NodeSpec::default()
            }],
            ..LabSpec::default()
        };
        let mut lab = Lab::from_spec(&file).unwrap();
        let node = lab.node_by_name("R").unwrap();
        assert_eq!(lab.startup_errors(node), [], "{entry}");
        let power = |lab: &Lab| {
            let config = lab.running_config(node).unwrap();
            config.split_once(" tx-power=").unwrap().1[..1].to_string()
        };
        assert_eq!(power(&lab), "3", "{settings}");
        // It runs, and it stands in the file once after it was stored anew.
        lab.advance(50 * SECOND);
        assert_eq!(marks(&mut lab, node), "Jan  1 00:00:50: g\n", "{entry}");
        set(&mut lab, node, &["tx-power 9"]);
        let stored = lab.startup_config(node).unwrap();
        assert_eq!(stored.matches("log mark").count(), 1, "{stored}");
        assert_eq!(stored.matches("tx-power").count(), 1, "{stored}");

        exec(&mut lab, node, "schedule remove g");
        restart(&mut lab, node);
        assert_eq!(exec(&mut lab, node, "show schedule"), "", "{entry}");
        assert_eq!(power(&lab), "9", "{settings}");
        lab.advance(10 * MINUTE);
        assert_eq!(marks(&mut lab, node), "", "{entry}");
    }
}

/// A node that starts with this text as its stored configuration.
fn started_with(config: &str) -> (Lab, NodeId) {
    let file = LabSpec {
        nodes: vec![NodeSpec {
            name: "R".into(),
            model: "radio-bridge".into(),
            startup_config: Some(config.into()),
            ..NodeSpec::default()
        }],
        ..LabSpec::default()
    };
    let lab = Lab::from_spec(&file).unwrap();
    let node = lab.node_by_name("R").unwrap();
    assert_eq!(lab.startup_errors(node), [], "{config}");
    (lab, node)
}

/// Only what the radio can write anew is taken out of a lab file: a line for a
/// radio it does not have stays, and is reported at every start.
#[test]
fn a_line_for_a_radio_the_node_has_not_stays_in_its_lab_file() {
    let wrong = "radio Dot11Radio1 tx-power=3";
    let file = LabSpec {
        nodes: vec![NodeSpec {
            name: "R".into(),
            model: "radio-bridge".into(),
            startup_config: Some(format!("hostname X\n{wrong}\nend\n")),
            ..NodeSpec::default()
        }],
        ..LabSpec::default()
    };
    let mut lab = Lab::from_spec(&file).unwrap();
    let node = lab.node_by_name("R").unwrap();
    for _ in 0..2 {
        let errors = lab.startup_errors(node);
        assert_eq!(errors.len(), 1, "{errors:?}");
        assert_eq!(errors[0].0, wrong);
        set(&mut lab, node, &["tx-power 9"]);
        restart(&mut lab, node);
    }
}

/// A line that took an entry away when the radio started has done its work: an
/// entry of that name that is added later is not taken away by it.
#[test]
fn an_entry_survives_a_restart_where_the_lab_file_once_removed_one_of_its_name() {
    for no in [
        "no schedule g",
        " NO  sched g",
        "no schedule g startup interval 50 run \"show clock\"",
        "do schedule remove g",
    ] {
        let (mut lab, node) = started_with(&format!(
            "schedule g startup interval 50 run \"show clock\"\n{no}\nend\n"
        ));
        assert_eq!(exec(&mut lab, node, "show schedule"), "", "{no}");
        let entry = "schedule add g startup interval 9 run \"log mark \\\"g\\\"\"";
        assert_eq!(exec(&mut lab, node, entry), "");
        restart(&mut lab, node);
        lab.advance(9 * SECOND);
        assert_eq!(marks(&mut lab, node), "Jan  1 00:00:09: g\n", "{no}");
    }
}

/// What is stored stands where the radio reads it at its next start, and not
/// behind a line that ends the reading of the file, or in a banner.
#[test]
fn a_setting_and_an_entry_are_stored_where_the_radio_will_read_them() {
    let banner = "no schedule changes on Sunday, 2^3 hours\nno schedule g\n\
                  schedule g startup interval 5 run \"x\"\nradio do0 tx-power=1\nend";
    for file in [
        "hostname X\nEND\n".to_string(),
        "hostname X".to_string(),
        format!("banner motd #\n{banner}\n#\nhostname X\nend\n"),
        format!(" BANN  login  ^Cfor you:\n{banner}\n^C\nhostname X\n"),
        "banner motd #end of the line#\nhostname X\nend\n".to_string(),
        "hostname X\nexit\nsnmp-server contact nobody\nend\n".to_string(),
        "hostname X\n EX\nradio do0 tx-power=3\n".to_string(),
        "interface BVI1\n no shutdown\n exit\nhostname X\nexit\n".to_string(),
        "hostname X\ndo disable\n".to_string(),
        "hostname X\nbanner motd #never closed\nend\n".to_string(),
    ] {
        let (mut lab, node) = started_with(&file);
        set(&mut lab, node, &["tx-power 9"]);
        let entry = "schedule add g startup interval 9 run \"log mark \\\"g\\\"\"";
        assert_eq!(exec(&mut lab, node, entry), "");
        let running = lab.running_config(node).unwrap();
        assert!(running.contains(" tx-power=9\n"), "{running}");
        assert_eq!(running.contains(banner), file.contains(banner), "{running}");
        restart(&mut lab, node);
        assert_eq!(lab.startup_errors(node), []);
        pretty_assertions::assert_eq!(lab.running_config(node).unwrap(), running);
    }
}

#[test]
fn the_clock_and_the_next_run_are_printed_in_two_forms_neither_of_them_iso() {
    let mut lab = Lab::new("lab");
    let node = radio(&mut lab, "R");
    // The last half second of a leap day, over which the next run falls.
    advance_to(&mut lab, 60 * 86_400 * SECOND - SECOND / 2);
    exec(
        &mut lab,
        node,
        "schedule add a startup interval 90 run \"show clock\"",
    );
    assert_eq!(
        exec(&mut lab, node, "show clock"),
        "23:59:59 UTC Thu Feb 29 2024\n"
    );
    assert_eq!(
        field(&mut lab, node, "a", "next-run").as_deref(),
        Some("2024/03/01-00:01:29")
    );
    exec(&mut lab, node, "log mark \"m\"");
    assert_eq!(marks(&mut lab, node), "Feb 29 23:59:59: m\n");
}

#[test]
fn a_clock_step_moves_the_printed_time_and_not_the_simulated_one() {
    let mut lab = Lab::new("lab");
    let node = radio(&mut lab, "R");
    advance_to(&mut lab, 10 * MINUTE);
    exec(
        &mut lab,
        node,
        "schedule add a startup interval 100 run \"log mark \\\"a\\\"\"",
    );
    lab.advance(30 * SECOND);
    let now = lab.now();
    let step = lab.inject(Fault::ClockStep { node, by_s: 3600 }).unwrap();
    assert_eq!(lab.now(), now);
    assert_eq!(
        exec(&mut lab, node, "show clock"),
        "01:10:30 UTC Mon Jan 1 2024\n"
    );
    // What was worked out before the step stays as it was, so the device's own
    // figure for the time left means nothing now.
    assert_eq!(
        field(&mut lab, node, "a", "next-run").as_deref(),
        Some("2024/01/01-00:11:40")
    );
    // The entry runs when its time has passed, and its mark and its next run
    // are on the new clock.
    lab.advance(70 * SECOND - 1);
    assert_eq!(marks(&mut lab, node), "");
    lab.advance(1);
    assert_eq!(marks(&mut lab, node), "Jan  1 01:11:40: a\n");
    assert_eq!(
        field(&mut lab, node, "a", "next-run").as_deref(),
        Some("2024/01/01-01:13:20")
    );
    // A restart is no time server; two steps add up, and one that is cleared
    // is taken back.
    let back = lab.inject(Fault::ClockStep { node, by_s: -7200 }).unwrap();
    restart(&mut lab, node);
    assert_eq!(
        exec(&mut lab, node, "show clock"),
        "23:11:40 UTC Sun Dec 31 2023\n"
    );
    lab.clear_fault(step);
    lab.clear_fault(back);
    assert_eq!(
        exec(&mut lab, node, "show clock"),
        "00:11:40 UTC Mon Jan 1 2024\n"
    );
}

#[test]
fn a_restart_resets_the_run_count_and_retimes_the_entry() {
    let mut lab = Lab::new("lab");
    let node = radio(&mut lab, "R");
    exec(
        &mut lab,
        node,
        "schedule add a startup interval 60 run \"log mark \\\"a\\\"\"",
    );
    advance_to(&mut lab, 150 * SECOND);
    assert_eq!(
        field(&mut lab, node, "a", "run-count").as_deref(),
        Some("2")
    );
    assert_eq!(
        field(&mut lab, node, "a", "next-run").as_deref(),
        Some("2024/01/01-00:03:00")
    );
    assert_eq!(marks(&mut lab, node).lines().count(), 2);

    let fault = lab.inject(Fault::PowerOff { node }).unwrap();
    lab.advance(5 * SECOND);
    lab.clear_fault(fault);
    assert_eq!(
        field(&mut lab, node, "a", "run-count").as_deref(),
        Some("0")
    );
    assert_eq!(
        field(&mut lab, node, "a", "next-run").as_deref(),
        Some("2024/01/01-00:03:35")
    );
    assert_eq!(marks(&mut lab, node), "", "the marks are gone");
    // The run that was due before the restart does not come.
    advance_to(&mut lab, 215 * SECOND - 1);
    assert_eq!(
        field(&mut lab, node, "a", "run-count").as_deref(),
        Some("0")
    );
    lab.advance(1);
    assert_eq!(
        field(&mut lab, node, "a", "run-count").as_deref(),
        Some("1")
    );
}

#[test]
fn an_entry_that_was_removed_and_added_again_counts_from_then() {
    let mut lab = Lab::new("lab");
    let node = radio(&mut lab, "R");
    let entry = "schedule add a startup interval 60 run \"log mark \\\"a\\\"\"";
    exec(&mut lab, node, entry);
    advance_to(&mut lab, 50 * SECOND);
    exec(&mut lab, node, "schedule remove a");
    exec(&mut lab, node, entry);
    advance_to(&mut lab, 110 * SECOND - 1);
    assert_eq!(marks(&mut lab, node), "");
    lab.advance(1);
    assert_eq!(marks(&mut lab, node), "Jan  1 00:01:50: a\n");
}

#[test]
fn show_log_is_still_the_log_and_the_log_keeps_the_latest_marks() {
    let mut lab = Lab::new("lab");
    let node = radio(&mut lab, "R");
    lab.advance(SECOND);
    let (log, logging) = (
        exec(&mut lab, node, "show log"),
        exec(&mut lab, node, "show logging"),
    );
    assert!(log.contains("LINEPROTO") || log.contains("Syslog"), "{log}");
    assert_eq!(log, logging);
    for number in 0..620 {
        exec(&mut lab, node, &format!("log mark \"{number}\""));
    }
    let printed = marks(&mut lab, node);
    assert_eq!(printed.lines().count(), 500);
    assert!(printed.starts_with("Jan  1 00:00:01: 120\n"), "{printed}");
    assert!(printed.ends_with("Jan  1 00:00:01: 619\n"), "{printed}");
}

#[test]
fn every_word_of_the_schedule_commands_is_explained() {
    let mut lab = Lab::new("lab");
    let node = radio(&mut lab, "R");
    let console = lab.console_open(node).unwrap();
    typed(&mut lab, console, "");
    typed(&mut lab, console, "enable");
    for (line, word) in [
        ("", "schedule"),
        ("schedule ", "add"),
        ("schedule ", "remove"),
        ("schedule add a ", "startup"),
        ("schedule add a startup ", "interval"),
        ("schedule add a startup interval 5 ", "run"),
        ("show ", "schedule"),
        ("show log ", "marks"),
        ("log ", "mark"),
    ] {
        lab.console_input(console, format!("{line}?").as_bytes());
        let listing = output(&mut lab, console);
        lab.console_input(console, b"\x15");
        output(&mut lab, console);
        let row = listing
            .lines()
            .map(str::trim)
            .find(|row| row.split_whitespace().next() == Some(word));
        assert!(
            row.is_some_and(|row| row.len() > word.len()) && !listing.contains("this entry"),
            "`{line}?`: {listing}"
        );
    }
}

// ------------------------------------------------------------- the instants

/// An hour of entries that retune, guard and mark, with restarts, late runs, a
/// clock that steps and a root that answers before it retunes, advanced in so
/// many steps: every change of a radio, every mark and how it all stands.
fn scheduled_hour(steps: u64) -> (Vec<(NodeId, u64, String)>, Vec<String>) {
    let (mut lab, root, station, _) = pair("5745,5765,5805");
    options(&mut lab, root, |o| {
        o.retune_after_ms = 1_234;
        o.same_value_restarts = true;
        o.station_ports = true;
    });
    options(&mut lab, station, |o| o.list_change_restarts = true);
    for (node, entry) in [
        (
            root,
            "schedule add out startup interval 97 run \"radio Dot11Radio0 set channel 5805; log mark \\\"out\\\"\"",
        ),
        (
            root,
            "schedule add home startup interval 211 run \"radio Dot11Radio0 set channel 5745; log mark \\\"home\\\"\"",
        ),
        (
            root,
            "schedule add same startup interval 401 run \"radio Dot11Radio0 set tx-power 20\"",
        ),
        (
            station,
            "schedule add list startup interval 331 run \"radio Dot11Radio0 set scan-list 5805,5745; log mark \\\"list\\\"\"",
        ),
        (
            station,
            "schedule add back startup interval 499 run \"radio Dot11Radio0 set scan-list 5745,5765,5805\"",
        ),
    ] {
        assert_eq!(exec(&mut lab, node, entry), "");
    }
    let mut changes = Vec::new();
    let walk = |lab: &mut Lab, changes: &mut Vec<_>, span: u64| {
        for step in 0..steps {
            let (from, to) = (span * step / steps, span * (step + 1) / steps);
            lab.advance(to - from);
            for event in lab.take_events() {
                if let LabEvent::Syslog {
                    node,
                    time,
                    message,
                    ..
                } = event
                {
                    changes.push((node, time, message));
                }
            }
        }
    };
    walk(&mut lab, &mut changes, 1_000 * SECOND + 17);
    lab.inject(Fault::GuardRunsLate {
        node: root,
        by_s: 41,
    })
    .unwrap();
    lab.inject(Fault::ClockStep {
        node: station,
        by_s: -90,
    })
    .unwrap();
    walk(&mut lab, &mut changes, 1_100 * SECOND + 3);
    restart(&mut lab, station);
    walk(&mut lab, &mut changes, 1_500 * SECOND);
    let reads = [root, station]
        .into_iter()
        .flat_map(|node| {
            [
                "show schedule",
                "show log marks",
                "show radio brief",
                "show radio peers",
                "show running-config",
                "show clock",
            ]
            .map(|read| (node, read))
        })
        .map(|(node, read)| exec(&mut lab, node, read))
        .collect();
    (changes, reads)
}

#[test]
fn one_advance_and_a_thousand_give_the_same_instants_with_a_schedule() {
    let (changes, reads) = scheduled_hour(1);
    assert!(changes.len() > 100, "{}", changes.len());
    for steps in [3, 1000] {
        let (again, same) = scheduled_hour(steps);
        pretty_assertions::assert_eq!(again, changes, "{steps} steps");
        pretty_assertions::assert_eq!(same, reads, "{steps} steps");
    }
}

// --------------------------------------------------------------- the options

#[test]
fn a_root_answers_its_set_before_it_retunes() {
    let (mut lab, root, station, link) = pair("5745,5805");
    options(&mut lab, root, |o| o.retune_after_ms = 1_500);
    advance_to(&mut lab, 10 * SECOND);
    assert!(link_up(&lab, link));
    lab.take_events();
    let set_at = lab.now();
    set(&mut lab, root, &["channel 5805"]);
    // Answered, stored and shown as set; the station is still served where it
    // was.
    assert!(lab.startup_config(root).unwrap().contains(" channel=5805 "));
    let detail = exec(&mut lab, root, "show radio Dot11Radio0");
    assert!(detail.contains("\nchannel: 5745\n"), "{detail}");
    assert!(detail.contains("\nconfigured-channel: 5805\n"), "{detail}");
    advance_to(&mut lab, set_at + 1_500_000 - 1);
    assert!(link_up(&lab, link));
    assert!(exec(&mut lab, root, "show radio peers").contains("TOWER-B"));
    lab.advance(1);
    assert!(!link_up(&lab, link));
    assert_eq!(channel(&mut lab, root), "5805");
    // Second in the station's list, found 2 × 2 + 3 s after the retune.
    lab.advance(MINUTE);
    let events = lab.take_events();
    assert_eq!(went(&events, station, "down"), [set_at + 1_500_000]);
    assert_eq!(came_up(&events, station), [set_at + 8_500_000]);

    // Set again before it went, it goes that long after the last answer, and
    // straight to where it was sent last; sent back, it never leaves.
    let again = lab.now();
    set(&mut lab, root, &["channel 5745"]);
    lab.advance(SECOND);
    set(&mut lab, root, &["channel 5765"]);
    advance_to(&mut lab, again + 2_500_000 - 1);
    assert_eq!(channel(&mut lab, root), "5805");
    lab.advance(1);
    assert_eq!(channel(&mut lab, root), "5765");
    set(&mut lab, root, &["channel 5805"]);
    lab.advance(MINUTE);
    lab.take_events();
    set(&mut lab, root, &["channel 5745"]);
    lab.advance(SECOND);
    set(&mut lab, root, &["channel 5805"]);
    lab.advance(MINUTE);
    assert_held(&mut lab, station);

    // What is not a `set channel` does not wait, and takes the retune with it.
    let now = lab.now();
    set(&mut lab, root, &["channel 5745", "ssid OTHER"]);
    assert_eq!(channel(&mut lab, root), "5745");
    assert!(!link_up(&lab, link));
    assert_eq!(lab.now(), now);
    // A station retunes nothing when its channel is set.
    options(&mut lab, station, |o| o.retune_after_ms = 1_500);
    set(&mut lab, root, &["ssid TOWERS"]);
    lab.advance(10 * SECOND);
    assert!(link_up(&lab, link));
    lab.take_events();
    set(&mut lab, station, &["channel 5805"]);
    lab.advance(MINUTE);
    assert_held(&mut lab, station);
}

#[test]
fn settling_waits_for_a_retune_that_was_answered_for() {
    let (mut lab, root, _, link) = pair("5745,5805");
    options(&mut lab, root, |o| o.retune_after_ms = 40_000);
    advance_to(&mut lab, 10 * SECOND);
    set(&mut lab, root, &["channel 5805"]);
    lab.settle(10 * MINUTE);
    assert_eq!(channel(&mut lab, root), "5805");
    assert!(link_up(&lab, link));
}

#[test]
fn a_channel_the_list_does_not_mark_can_still_make_the_root_wait() {
    let (mut lab, root, _, link) = linked_pair();
    let list = exec(&mut lab, root, "show radio channels Dot11Radio0");
    options(&mut lab, root, |o| o.unmarked_radar = Some(5805));
    assert_eq!(
        exec(&mut lab, root, "show radio channels Dot11Radio0"),
        list,
        "the list says nothing of it"
    );
    assert!(
        list.lines()
            .any(|row| row.starts_with("5805") && row.ends_with('-'))
    );
    let now = lab.now();
    set(&mut lab, root, &["channel 5805"]);
    assert_eq!(state(&mut lab, root), "radar-wait");
    advance_to(&mut lab, now + MINUTE - 1);
    assert_eq!(state(&mut lab, root), "radar-wait");
    lab.advance(1);
    assert_eq!(state(&mut lab, root), "up");
    // The next one is not treated so, unless the channel reaches over to it.
    set(&mut lab, root, &["channel 5785"]);
    assert_eq!(state(&mut lab, root), "up");
    set(&mut lab, root, &["width 40", "offset 10"]);
    assert_eq!(state(&mut lab, root), "radar-wait");
    set(&mut lab, root, &["width 20", "offset 0", "channel 5745"]);
    lab.advance(10 * SECOND);
    assert!(link_up(&lab, link));
}

#[test]
fn a_list_change_restarts_an_associated_station_only_where_the_option_says_so() {
    let (mut lab, root, station, link) = linked_pair();
    set(&mut lab, station, &["scan-list 5805,5745"]);
    lab.advance(MINUTE);
    assert_held(&mut lab, station);

    options(&mut lab, station, |o| o.list_change_restarts = true);
    let now = lab.now();
    set(&mut lab, station, &["scan-list 5180,5805,5745"]);
    assert!(!link_up(&lab, link));
    assert_eq!(state(&mut lab, station), "searching");
    lab.advance(MINUTE);
    // Third in its new list.
    assert_eq!(came_up(&lab.take_events(), station), [now + 9 * SECOND]);
    // The same list again is no change, and a root walks nothing.
    set(
        &mut lab,
        station,
        &["scan-list 5180,5805,5745", "tx-power 19"],
    );
    options(&mut lab, root, |o| o.list_change_restarts = true);
    set(&mut lab, root, &["scan-list 5180"]);
    lab.advance(MINUTE);
    assert_held(&mut lab, station);
}

#[test]
fn a_value_set_again_restarts_the_radio_only_where_the_option_says_so() {
    let (mut lab, root, station, link) = linked_pair();
    for node in [root, station] {
        set(&mut lab, node, &["tx-power 20", "ssid TOWERS"]);
    }
    set(&mut lab, root, &["channel 5745"]);
    lab.advance(MINUTE);
    assert_held(&mut lab, station);

    options(&mut lab, root, |o| o.same_value_restarts = true);
    for setting in ["channel 5745", "tx-power 20"] {
        let now = lab.now();
        set(&mut lab, root, &[setting]);
        assert!(!link_up(&lab, link), "{setting}");
        lab.advance(MINUTE);
        let events = lab.take_events();
        assert_eq!(came_up(&events, station), [now + 5 * SECOND], "{setting}");
    }
    // Another value of something that starts nothing still starts nothing.
    set(&mut lab, root, &["tx-power 19"]);
    assert!(link_up(&lab, link));
    // And the blink waits with the answer where a retune does.
    options(&mut lab, root, |o| o.retune_after_ms = 700);
    let now = lab.now();
    set(&mut lab, root, &["channel 5745"]);
    assert!(link_up(&lab, link));
    lab.advance(MINUTE);
    let events = lab.take_events();
    assert_eq!(went(&events, station, "down"), [now + 700_000]);
    assert_eq!(came_up(&events, station), [now + 5_700_000]);
    // A station that is set again searches again.
    options(&mut lab, station, |o| o.same_value_restarts = true);
    let now = lab.now();
    set(&mut lab, station, &["ssid TOWERS"]);
    lab.advance(MINUTE);
    assert_eq!(came_up(&lab.take_events(), station), [now + 5 * SECOND]);
}

#[test]
fn a_node_reports_the_software_it_is_given() {
    let (mut lab, root, station, _) = linked_pair();
    assert!(exec(&mut lab, root, "show version").contains(", Version 1.4(2)R, "));
    options(&mut lab, root, |o| o.software = Some("1.5(1)R".into()));
    let version = exec(&mut lab, root, "show version");
    assert!(version.contains(", Version 1.5(1)R, "), "{version}");
    assert!(version.contains(".1.5-1.R.bin"), "{version}");
    assert!(!version.contains("1.4"), "{version}");
    assert!(exec(&mut lab, station, "show version").contains("1.4(2)R"));
    // And so it tells its neighbours.
    for node in [root, station] {
        cfg(&mut lab, node, "cdp run\ninterface Dot11Radio0\ncdp enable");
    }
    lab.advance(2 * MINUTE);
    let heard = exec(&mut lab, station, "show cdp neighbors detail");
    assert!(heard.contains(", Version 1.5(1)R, "), "{heard}");
    // The option is a radio's: a router goes on saying what it is.
    let router = lab.add_node("router", Some("RT"), 0.0, 0.0).unwrap();
    let before = exec(&mut lab, router, "show version");
    options(&mut lab, router, |o| o.software = Some("1.5(1)R".into()));
    assert_eq!(exec(&mut lab, router, "show version"), before);
}

/// The address of a host's card, as the host prints it.
fn mac_of(lab: &mut Lab, host: NodeId) -> String {
    let printed = exec(lab, host, "ipconfig /all");
    printed
        .lines()
        .find(|line| line.contains("Physical Address"))
        .and_then(|line| line.split(": ").nth(1))
        .unwrap_or_else(|| panic!("{printed}"))
        .trim()
        .to_string()
}

#[test]
fn a_root_with_station_ports_learns_each_station_on_a_port_of_its_own() {
    let mut lab = Lab::new("cell");
    let root = radio(&mut lab, "ROOT");
    set(
        &mut lab,
        root,
        &[
            "role root",
            "ssid N",
            "key K",
            "channel 5745",
            "max-stations 3",
        ],
    );
    let noc = pc(&mut lab, "NOC", "10.0.0.1", None);
    link(&mut lab, noc, "Ethernet0", root, "GigabitEthernet0");
    let mut stations: Vec<(NodeId, LinkId, String, String)> = Vec::new();
    for number in 1..=3 {
        let station = radio(&mut lab, &format!("S{number}"));
        let over = air(&mut lab, root, station, 70.0);
        set(
            &mut lab,
            station,
            &["role non-root", "ssid N", "key K", "scan-list 5745"],
        );
        let ip = format!("10.0.0.1{number}");
        let host = pc(&mut lab, &format!("PC{number}"), &ip, None);
        link(&mut lab, host, "Ethernet0", station, "GigabitEthernet0");
        let mac = mac_of(&mut lab, host);
        stations.push((station, over, ip, mac));
        lab.advance(10 * SECOND);
    }
    // The port column of a host's row in the root's bridge table.
    let port_of = |lab: &mut Lab, mac: &str| -> Option<String> {
        let digits = |text: &str| text.replace([':', '.', '-'], "").to_lowercase();
        let table = exec(lab, root, "show mac address-table");
        table
            .lines()
            .map(|row| row.split_whitespace().collect::<Vec<_>>())
            .find(|row| row.len() == 4 && digits(row[1]) == digits(mac))
            .map(|row| row[3].to_string())
    };
    let ping_all = |lab: &mut Lab, count: usize| {
        for (_, _, ip, _) in stations.iter().take(count) {
            exec(lab, noc, &format!("ping {ip}"));
            let again = exec(lab, noc, &format!("ping {ip}"));
            assert_eq!(common::replies(&again), 4, "{ip}: {again}");
        }
    };
    ping_all(&mut lab, 3);
    for (.., mac) in &stations {
        assert_eq!(port_of(&mut lab, mac).as_deref(), Some("Do0"));
    }

    options(&mut lab, root, |o| o.station_ports = true);
    ping_all(&mut lab, 3);
    for (number, (.., mac)) in stations.iter().enumerate() {
        let port = format!("Do0.{}", number + 1);
        assert_eq!(port_of(&mut lab, mac), Some(port));
    }
    // The far ends learn on their radio, and what is on the wire stays there.
    let noc_mac = mac_of(&mut lab, noc);
    assert_eq!(port_of(&mut lab, &noc_mac).as_deref(), Some("Gi0"));
    let far = exec(&mut lab, stations[0].0, "show mac address-table");
    assert!(far.contains("Do0\n") && !far.contains("Do0."), "{far}");
    // No list of interfaces shows such a port.
    assert!(!exec(&mut lab, root, "show interfaces").contains("Radio0."));

    // A station that leaves takes its port with it; one that stays keeps its
    // own; the next to join gets the number that is free.
    let gone = lab
        .inject(Fault::LinkDown {
            link: stations[0].1,
        })
        .unwrap();
    assert_eq!(port_of(&mut lab, &stations[0].3), None);
    assert_eq!(port_of(&mut lab, &stations[1].3).as_deref(), Some("Do0.2"));
    let second = lab
        .inject(Fault::LinkDown {
            link: stations[1].1,
        })
        .unwrap();
    lab.clear_fault(gone);
    lab.advance(10 * SECOND);
    lab.clear_fault(second);
    lab.advance(10 * SECOND);
    ping_all(&mut lab, 3);
    for (number, (.., mac)) in stations.iter().enumerate() {
        let port = format!("Do0.{}", number + 1);
        assert_eq!(port_of(&mut lab, mac), Some(port), "{number}");
    }
    options(&mut lab, root, |o| o.station_ports = false);
    assert_eq!(port_of(&mut lab, &stations[2].3), None);
    ping_all(&mut lab, 3);
    assert_eq!(port_of(&mut lab, &stations[2].3).as_deref(), Some("Do0"));
}

/// The usual link is one of a kind: its root has one station, and what it sends
/// itself goes there too.
#[test]
fn a_root_reaches_what_is_behind_its_only_station_over_that_stations_port() {
    let (mut lab, root, station, _) = linked_pair();
    options(&mut lab, root, |o| o.station_ports = true);
    for (node, ip) in [(root, "10.0.0.1"), (station, "10.0.0.2")] {
        cfg(
            &mut lab,
            node,
            &format!("interface BVI1\nip address {ip} 255.255.255.0\nno shutdown"),
        );
    }
    lab.advance(SECOND);
    exec(&mut lab, root, "ping 10.0.0.2");
    let printed = exec(&mut lab, root, "ping 10.0.0.2");
    assert!(printed.contains("(5/5)"), "{printed}");
    let table = exec(&mut lab, root, "show mac address-table");
    assert!(table.contains(" Do0.1\n"), "{table}");
    assert!(!table.contains(" Do0\n"), "{table}");
}

#[test]
fn a_nodes_options_are_saved_with_the_lab_and_say_nothing_while_they_are_off() {
    let mut lab = Lab::new("lab");
    let node = radio(&mut lab, "R");
    let text = |lab: &Lab| serde_json::to_value(lab.to_spec()).unwrap()["nodes"][0].clone();
    assert!(text(&lab).get("options").is_none());
    let given = NodeOptions {
        list_change_restarts: true,
        same_value_restarts: true,
        retune_after_ms: 250,
        software: Some("2.0".into()),
        unmarked_radar: Some(5785),
        site: Some("Hill 3".into()),
        station_ports: true,
        ..NodeOptions::default()
    };
    lab.set_node_options(node, given.clone()).unwrap();
    assert_eq!(
        text(&lab)["options"],
        serde_json::json!({
            "accepts_disallowed": false,
            "list_change_restarts": true,
            "same_value_restarts": true,
            "retune_after_ms": 250,
            "software": "2.0",
            "unmarked_radar": 5785,
            "site": "Hill 3",
            "station_ports": true,
        })
    );
    let read: LabSpec =
        serde_json::from_str(&serde_json::to_string(&lab.to_spec()).unwrap()).unwrap();
    let copy = Lab::from_spec(&read).unwrap();
    let id = copy.node_by_name("R").unwrap();
    assert_eq!(copy.node_options(id).unwrap(), given);
    // A file from before there were any of these reads as it did.
    let old: NodeOptions = serde_json::from_str(r#"{"accepts_disallowed": true}"#).unwrap();
    assert_eq!(
        old,
        NodeOptions {
            accepts_disallowed: true,
            ..NodeOptions::default()
        }
    );
}

#[test]
fn an_option_that_cannot_be_is_refused_and_nothing_changes() {
    let mut lab = Lab::new("lab");
    let node = radio(&mut lab, "R");
    let before = lab.node_options(node).unwrap();
    let software = |text: &str| NodeOptions {
        software: Some(text.into()),
        ..NodeOptions::default()
    };
    let site = |text: &str| NodeOptions {
        site: Some(text.into()),
        ..NodeOptions::default()
    };
    let radar = |mhz| NodeOptions {
        unmarked_radar: Some(mhz),
        ..NodeOptions::default()
    };
    let long = "9".repeat(65);
    for options in [
        software(""),
        software("1.0, RELEASE"),
        software("1\n2"),
        software(&long),
        site(" "),
        site("a\tb"),
        site(&long),
        radar(0),
        radar(4899),
        radar(6101),
    ] {
        let refused = lab.set_node_options(node, options.clone());
        assert!(
            matches!(&refused, Err(LabError::InvalidSpec(why)) if why.starts_with("R: ")),
            "{options:?}: {refused:?}"
        );
        assert_eq!(lab.node_options(node).unwrap(), before);
        let file = LabSpec {
            nodes: vec![NodeSpec {
                name: "R".into(),
                model: "radio-bridge".into(),
                options,
                ..NodeSpec::default()
            }],
            ..LabSpec::default()
        };
        assert!(Lab::from_spec(&file).is_err());
    }
    // Characters are counted and not their bytes: a mast has a name in any
    // script.
    let mast = site(&"برج".repeat(21));
    lab.set_node_options(node, mast.clone()).unwrap();
    assert_eq!(lab.node_options(node).unwrap(), mast);
}

// ---------------------------------------------------------------- the faults

#[test]
fn each_fault_does_what_it_says() {
    // A guard of 40 s armed at 10 s on a linked pair, with one fault standing.
    let armed = |fault: &dyn Fn(NodeId) -> Fault| {
        let (mut lab, root, _, _) = linked_pair();
        let id = lab.inject(fault(root)).unwrap();
        set(&mut lab, root, &["channel 5765"]);
        arm(&mut lab, root, "g", 40, "channel 5745");
        (lab, root, id)
    };
    let next = |lab: &mut Lab, node| field(lab, node, "g", "next-run");
    let count = |lab: &mut Lab, node| field(lab, node, "g", "run-count");
    let on_time = Some("2024/01/01-00:00:50".to_string());

    // It runs at once: nothing is left to read back, and the radio is home.
    let (mut lab, root, _) = armed(&|node| Fault::GuardRunsAtOnce { node });
    lab.advance(SECOND);
    assert_eq!(exec(&mut lab, root, "show schedule"), "");
    assert_eq!(marks(&mut lab, root), "Jan  1 00:00:10: g ran\n");
    assert_eq!(channel(&mut lab, root), "5745");
    // And an entry that stays runs at its interval from then on.
    exec(
        &mut lab,
        root,
        "schedule add e startup interval 30 run \"show clock\"",
    );
    lab.advance(SECOND);
    assert_eq!(
        field(&mut lab, root, "e", "run-count").as_deref(),
        Some("1")
    );
    lab.advance(60 * SECOND);
    assert_eq!(
        field(&mut lab, root, "e", "run-count").as_deref(),
        Some("3")
    );

    // It is printed on time and runs late.
    let (mut lab, root, _) = armed(&|node| Fault::GuardRunsLate { node, by_s: 25 });
    assert_eq!(next(&mut lab, root), on_time);
    advance_to(&mut lab, 75 * SECOND - 1);
    assert_eq!(next(&mut lab, root), on_time);
    assert_eq!(channel(&mut lab, root), "5765");
    lab.advance(1);
    assert_eq!(exec(&mut lab, root, "show schedule"), "");
    assert_eq!(marks(&mut lab, root), "Jan  1 00:01:15: g ran\n");

    // Of two such faults the longer wait counts.
    for by_s in [25, 5] {
        let node = root;
        lab.inject(Fault::GuardRunsLate { node, by_s }).unwrap();
    }
    let now = lab.now();
    arm(&mut lab, root, "g", 40, "channel 5745");
    advance_to(&mut lab, now + 65 * SECOND - 1);
    assert_eq!(marks(&mut lab, root).lines().count(), 1);
    lab.advance(1);
    assert_eq!(marks(&mut lab, root).lines().count(), 2);

    // It is printed early, or not at all, and runs on time; and so it is
    // printed again once the fault is cleared.
    for (fault, printed) in [
        (
            &(|node| Fault::GuardDueEarly { node }) as &dyn Fn(NodeId) -> Fault,
            Some("2024/01/01-00:00:20".to_string()),
        ),
        (&|node| Fault::GuardNoNextRun { node }, None),
    ] {
        let (mut lab, root, id) = armed(fault);
        assert_eq!(next(&mut lab, root), printed);
        assert_eq!(count(&mut lab, root).as_deref(), Some("0"));
        advance_to(&mut lab, 30 * SECOND);
        assert_eq!(count(&mut lab, root).as_deref(), Some("0"));
        lab.clear_fault(id);
        assert_eq!(next(&mut lab, root), on_time);
        advance_to(&mut lab, 50 * SECOND);
        assert_eq!(marks(&mut lab, root), "Jan  1 00:00:50: g ran\n");
    }

    // It does not get rid of itself, and runs again and again. At the prompt
    // it can be removed, and an entry can remove another one.
    let (mut lab, root, _) = armed(&|node| Fault::GuardKeepsEntry { node });
    advance_to(&mut lab, 90 * SECOND);
    assert_eq!(count(&mut lab, root).as_deref(), Some("2"));
    assert_eq!(marks(&mut lab, root).lines().count(), 2);
    exec(&mut lab, root, "schedule remove g");
    assert_eq!(exec(&mut lab, root, "show schedule"), "");
    arm(&mut lab, root, "g", 40, "channel 5745");
    exec(
        &mut lab,
        root,
        "schedule add e startup interval 5 run \"schedule remove g\"",
    );
    lab.advance(5 * SECOND);
    assert_eq!(next(&mut lab, root), None);

    // The prompt does not get rid of it, and says nothing; it does.
    let (mut lab, root, id) = armed(&|node| Fault::GuardRemoveKeepsEntry { node });
    assert_eq!(exec(&mut lab, root, "schedule remove g"), "");
    assert_eq!(next(&mut lab, root), on_time);
    advance_to(&mut lab, 50 * SECOND);
    assert_eq!(exec(&mut lab, root, "show schedule"), "");
    arm(&mut lab, root, "g", 40, "channel 5745");
    lab.clear_fault(id);
    exec(&mut lab, root, "schedule remove g");
    assert_eq!(exec(&mut lab, root, "show schedule"), "");

    // It gets rid of itself and does nothing more: no way home, no mark.
    let (mut lab, root, _) = armed(&|node| Fault::GuardStopsAfterRemove { node });
    lab.advance(5 * MINUTE);
    assert_eq!(exec(&mut lab, root, "show schedule"), "");
    assert_eq!(marks(&mut lab, root), "");
    assert_eq!(channel(&mut lab, root), "5765");

    // The clock: `a_clock_step_moves_the_printed_time_and_not_the_simulated_one`.

    // A setting that is accepted and not stored, and one that is.
    let line_of = |lab: &Lab, node| {
        let config = lab.running_config(node).unwrap();
        let line = config.lines().find(|l| l.starts_with("radio ")).unwrap();
        line.to_string()
    };
    let (mut lab, root, station, link) = linked_pair();
    let before = line_of(&lab, root);
    let id = lab
        .inject(Fault::SettingNotTaken {
            node: root,
            property: "channel".into(),
        })
        .unwrap();
    set(&mut lab, root, &["channel 5805"]);
    assert_eq!(line_of(&lab, root), before);
    assert!(lab.startup_config(root).unwrap().contains(&before));
    assert!(link_up(&lab, link));
    assert_eq!(
        exec(&mut lab, root, "radio Dot11Radio0 set channel 5123"),
        "% channel 5123 is not allowed in country zz\n",
        "what is refused is refused still"
    );
    set(&mut lab, root, &["tx-power 19"]);
    assert_eq!(
        line_of(&lab, root),
        before.replace("tx-power=20", "tx-power=19")
    );
    set(&mut lab, station, &["channel 5805"]);
    assert!(line_of(&lab, station).contains(" channel=5805 "));
    lab.clear_fault(id);
    set(&mut lab, root, &["channel 5805"]);
    assert_eq!(channel(&mut lab, root), "5805");

    // A setting that changes another property along with its own, every time,
    // in the configuration mode too; its own is left alone.
    let (mut lab, root, _, _) = linked_pair();
    lab.inject(Fault::SetAlsoChanges {
        node: root,
        property: "tx-power".into(),
    })
    .unwrap();
    for power in [19, 18] {
        set(&mut lab, root, &["max-stations 2"]);
        let moved = before
            .replace("max-stations=1", "max-stations=2")
            .replace("tx-power=20", &format!("tx-power={power}"));
        assert_eq!(line_of(&lab, root), moved);
    }
    cfg(&mut lab, root, "radio Dot11Radio0 max-stations=1");
    assert!(line_of(&lab, root).ends_with(" max-stations=1 tx-power=17"));
    set(&mut lab, root, &["tx-power 25"]);
    assert!(line_of(&lab, root).ends_with(" tx-power=25"));
    // A restart sets nothing.
    restart(&mut lab, root);
    assert!(line_of(&lab, root).ends_with(" tx-power=25"));
}

#[test]
fn a_node_with_a_fault_of_c3_is_a_lab_radio() {
    let mut lab = Lab::new("lab");
    let node = radio(&mut lab, "R");
    let host = pc(&mut lab, "PC", "10.0.0.1", None);
    type Make = fn(NodeId) -> Fault;
    let all: [(Make, serde_json::Value); 10] = [
        (
            |node| Fault::GuardRunsAtOnce { node },
            serde_json::json!({"guard_runs_at_once": {"node": 1}}),
        ),
        (
            |node| Fault::GuardRunsLate { node, by_s: 5 },
            serde_json::json!({"guard_runs_late": {"node": 1, "by_s": 5}}),
        ),
        (
            |node| Fault::GuardDueEarly { node },
            serde_json::json!({"guard_due_early": {"node": 1}}),
        ),
        (
            |node| Fault::GuardNoNextRun { node },
            serde_json::json!({"guard_no_next_run": {"node": 1}}),
        ),
        (
            |node| Fault::GuardKeepsEntry { node },
            serde_json::json!({"guard_keeps_entry": {"node": 1}}),
        ),
        (
            |node| Fault::GuardRemoveKeepsEntry { node },
            serde_json::json!({"guard_remove_keeps_entry": {"node": 1}}),
        ),
        (
            |node| Fault::GuardStopsAfterRemove { node },
            serde_json::json!({"guard_stops_after_remove": {"node": 1}}),
        ),
        (
            |node| Fault::SettingNotTaken {
                node,
                property: "key".into(),
            },
            serde_json::json!({"setting_not_taken": {"node": 1, "property": "key"}}),
        ),
        (
            |node| Fault::SetAlsoChanges {
                node,
                property: "ssid".into(),
            },
            serde_json::json!({"set_also_changes": {"node": 1, "property": "ssid"}}),
        ),
        (
            |node| Fault::ClockStep { node, by_s: -5 },
            serde_json::json!({"clock_step": {"node": 1, "by_s": -5}}),
        ),
    ];
    for (fault, wire) in &all {
        assert_eq!(serde_json::to_value(fault(node)).unwrap(), *wire);
        assert_eq!(
            serde_json::from_value::<Fault>(wire.clone()).unwrap(),
            fault(node)
        );
        assert!(
            matches!(lab.inject(fault(host)), Err(LabError::Unsupported(why)) if why == "PC has no radio")
        );
        assert!(matches!(
            lab.inject(fault(99)),
            Err(LabError::UnknownNode(99))
        ));
        lab.inject(fault(node)).unwrap();
    }
    for fault in [
        Fault::SettingNotTaken {
            node,
            property: "colour".into(),
        },
        Fault::SetAlsoChanges {
            node,
            property: String::new(),
        },
        Fault::ClockStep {
            node,
            by_s: i64::MIN,
        },
        Fault::ClockStep {
            node,
            by_s: 315_360_001,
        },
    ] {
        assert!(matches!(lab.inject(fault), Err(LabError::Unsupported(_))));
    }
    assert_eq!(lab.faults().len(), all.len());
    // They go with the node.
    lab.remove_node(node).unwrap();
    assert_eq!(lab.faults(), []);
}

// ------------------------------------------------- what a probe and a trace say

/// A switch with the target on one port and, on another, a host behind a cable
/// that loses everything.
fn lossy_side() -> (Lab, NodeId, LinkId) {
    let mut lab = Lab::new("side");
    let switch = lab
        .add_node(
            &nocturne_netsim::catalog()
                .into_iter()
                .find(|m| m.kind == nocturne_netsim::NodeKind::Switch)
                .unwrap()
                .id,
            Some("SW"),
            0.0,
            0.0,
        )
        .unwrap();
    let ports = lab.snapshot().nodes[0].interfaces.clone();
    let port = |n: usize| {
        ports
            .iter()
            .filter(|i| i.name.contains("Ethernet"))
            .nth(n)
            .unwrap()
            .name
            .clone()
    };
    let from = pc(&mut lab, "FROM", "10.0.0.1", None);
    let to = pc(&mut lab, "TO", "10.0.0.2", None);
    let aside = pc(&mut lab, "ASIDE", "10.0.0.3", None);
    link(&mut lab, from, "Ethernet0", switch, &port(0));
    link(&mut lab, to, "Ethernet0", switch, &port(1));
    let bad = link(&mut lab, aside, "Ethernet0", switch, &port(2));
    lab.settle(MINUTE);
    (lab, from, bad)
}

#[test]
fn a_copy_lost_on_another_cable_does_not_fail_a_ping() {
    let (mut lab, from, bad) = lossy_side();
    let to = "10.0.0.2".parse().unwrap();
    let loss = |link| Fault::PacketLoss { link, percent: 100 };
    let id = lab.inject(loss(bad)).unwrap();
    // The request for the address floods the switch, and the copy on the bad
    // cable is lost. The one that matters is not.
    let probe = lab.probe_ping(from, to);
    assert!(probe.ok, "{}", probe.reason);
    // Where the lost copy was the one that mattered, that is the reason.
    let probe = lab.probe_ping(from, "10.0.0.3".parse().unwrap());
    assert!(!probe.ok);
    assert!(
        probe.reason.contains("lost on the cable"),
        "{}",
        probe.reason
    );
    lab.clear_fault(id);
    assert!(lab.probe_ping(from, "10.0.0.3".parse().unwrap()).ok);
}

/// The switch floods the ping, and the router gets its copy: from there on there
/// is one frame, and one that is lost is lost. Only where another copy may have
/// got through is there anything to try again.
#[test]
fn a_loss_behind_a_router_is_not_one_of_several_copies() {
    let (mut lab, _, bad) = lossy_side();
    lab.remove_link(bad).unwrap();
    let router = lab.add_node("router", Some("RT"), 0.0, 0.0).unwrap();
    let switch = lab.node_by_name("SW").unwrap();
    let snapshot = lab.snapshot();
    let ports = |node: NodeId| -> Vec<String> {
        let view = snapshot.nodes.iter().find(|n| n.id == node).unwrap();
        view.interfaces
            .iter()
            .filter(|port| port.name.contains("Ethernet"))
            .map(|port| port.name.clone())
            .collect()
    };
    let (near, far) = (&ports(router)[0], &ports(router)[1]);
    link(&mut lab, router, near, switch, &ports(switch)[2]);
    cfg(
        &mut lab,
        router,
        &format!(
            "interface {near}\nip address 10.0.0.254 255.255.255.0\nno shutdown\n\
             interface {far}\nip address 10.0.1.254 255.255.255.0\nno shutdown"
        ),
    );
    let from = pc(&mut lab, "NEAR", "10.0.0.9", Some("10.0.0.254"));
    let to = pc(&mut lab, "BEHIND", "10.0.1.1", Some("10.0.1.254"));
    link(&mut lab, from, "Ethernet0", switch, &ports(switch)[3]);
    let last = link(&mut lab, to, "Ethernet0", router, far);
    lab.settle(5 * MINUTE);
    exec(&mut lab, from, "ping 10.0.1.1");
    lab.inject(Fault::PacketLoss {
        link: last,
        percent: 50,
    })
    .unwrap();
    let mut lost = 0;
    for _ in 0..40 {
        exec(&mut lab, switch, "clear mac address-table dynamic");
        lab.advance(SECOND);
        let probe = lab.probe_ping(from, "10.0.1.1".parse().unwrap());
        lost += usize::from(probe.reason.contains("failed at RT"));
    }
    // Half of the requests do not get over that cable. Tried again, hardly one
    // in ten would end there.
    assert!((12..30).contains(&lost), "{lost} of 40");
}

/// How a trace of a connection ended, and whether a cable ate a frame of it.
fn connect(lab: &mut Lab, from: NodeId, to: &str) -> (String, bool) {
    lab.take_events();
    let trace = lab
        .start_trace(from, to.parse().unwrap(), PduKind::Tcp { port: 4444 })
        .unwrap();
    lab.advance(MINUTE);
    let events = lab.take_events();
    let lost = events.iter().any(|event| {
        matches!(event, LabEvent::Packet(p)
            if p.trace == Some(trace) && p.decision.contains("lost on the cable"))
    });
    let said = events.into_iter().find_map(|event| match event {
        LabEvent::TraceDone {
            trace: t, summary, ..
        } if t == trace => Some(summary),
        _ => None,
    });
    (said.unwrap(), lost)
}

#[test]
fn a_trace_gives_its_final_answer_as_the_reason_and_not_a_loss_before_it() {
    let (mut lab, from, bad) = lossy_side();
    lab.inject(Fault::PacketLoss {
        link: bad,
        percent: 100,
    })
    .unwrap();
    // The request for the address floods the switch and loses a copy; the one
    // that matters is answered. What ends the trace is the ARP that was not
    // ready.
    let (said, lost) = connect(&mut lab, from, "10.0.0.2");
    assert!(lost);
    assert!(
        said.contains("failed at FROM") && said.contains("ARP"),
        "{said}"
    );
    // Nobody listens there. The switch has forgotten where the far end is and
    // floods the connection itself: a copy is lost, and the other refused.
    let switch = lab.node_by_name("SW").unwrap();
    exec(&mut lab, switch, "clear mac address-table dynamic");
    let (said, lost) = connect(&mut lab, from, "10.0.0.2");
    assert!(lost);
    assert_eq!(
        said,
        "TCP connection from FROM to 10.0.0.2 port 4444 failed: 10.0.0.2 refused the \
         connection with a TCP RST: nothing accepts connections on port 4444."
    );
    // Where no copy got there, the loss is the reason.
    let (said, _) = connect(&mut lab, from, "10.0.0.3");
    assert!(
        said.contains("failed at SW: The frame is lost on the cable"),
        "{said}"
    );
}

#[test]
fn a_command_that_was_cut_says_so() {
    let (mut lab, _, station, _) = linked_pair();
    let cut = "% stopped after ten simulated minutes: the command was still running\n";
    let began = lab.now();
    let printed = exec(&mut lab, station, "radio Dot11Radio0 scan");
    assert!(
        printed.ends_with(cut) && printed.contains("TOWER-A"),
        "{printed}"
    );
    assert_eq!(lab.now(), began + 10 * MINUTE);
    let printed = exec(&mut lab, station, "ping 10.9.9.9 repeat 100000");
    assert!(printed.ends_with(&format!("\n{cut}")), "{printed}");
    // It had its ten minutes in full, also where nothing happens at their end.
    let began = lab.now();
    let printed = exec(&mut lab, station, "ping 10.9.9.9 repeat 1000 timeout 7");
    assert!(printed.ends_with(cut), "{printed}");
    assert_eq!(lab.now(), began + 10 * MINUTE);
    // One that came to its end has nothing to add.
    for command in ["radio Dot11Radio0 scan rounds 1", "ping 10.9.9.9 repeat 2"] {
        let printed = exec(&mut lab, station, command);
        assert!(!printed.contains("% stopped"), "{printed}");
    }
    // At a console it is the person who stops it.
    let console = lab.console_open(station).unwrap();
    for line in ["enable", "", "radio Dot11Radio0 scan"] {
        typed(&mut lab, console, line);
    }
    lab.advance(30 * MINUTE);
    assert!(!output(&mut lab, console).contains("% stopped"));
}
