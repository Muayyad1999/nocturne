//! The dead-man switch of IOS: a reload scheduled with `reload in` and taken
//! away with `reload cancel`, which the `cisco_ios` device type arms before a
//! risky change and disarms once the change is known to be good. It runs on
//! the simulated clock.
//!
//! h2-qos-templates-and-sim-11: lab devices had a bare `reload` only, so any
//! change the planner rated high risk failed at "arm guard" and could not be
//! rehearsed in a lab at all.

mod common;

use common::*;
use nocturne_netsim::Lab;

const MINUTE: u64 = 60 * SECOND;

/// A router whose saved configuration says `hostname R1`, running one that
/// says `hostname CHANGED`.
fn router_with_unsaved_change() -> (Lab, u32) {
    let mut lab = Lab::new("guard");
    let r1 = node(&mut lab, "router", "R1");
    exec(&mut lab, r1, "write memory");
    cfg(&mut lab, r1, "hostname CHANGED");
    (lab, r1)
}

fn hostname(lab: &Lab, node: u32) -> String {
    lab.running_config(node)
        .unwrap()
        .lines()
        .find_map(|line| line.strip_prefix("hostname "))
        .unwrap_or_default()
        .to_string()
}

#[test]
fn a_reload_scheduled_in_minutes_comes_back_with_the_saved_configuration_when_its_time_comes() {
    let (mut lab, r1) = router_with_unsaved_change();
    let armed = exec(&mut lab, r1, "reload in 5");
    assert!(
        armed.contains("Reload scheduled for ")
            && armed.contains(" (in 5 minutes) by console\n")
            && armed.contains("Reload reason: Reload Command"),
        "{armed}"
    );
    let shown = exec(&mut lab, r1, "show reload");
    assert!(shown.starts_with("Reload scheduled for "), "{shown}");

    lab.advance(5 * MINUTE - SECOND);
    assert_eq!(hostname(&lab, r1), "CHANGED", "not yet");
    lab.advance(2 * SECOND);
    // What was not saved is gone, as after any reload.
    assert_eq!(hostname(&lab, r1), "R1");
    assert_eq!(
        exec(&mut lab, r1, "show reload"),
        "No reload is scheduled.\n"
    );
}

#[test]
fn a_scheduled_reload_that_is_cancelled_never_comes() {
    let (mut lab, r1) = router_with_unsaved_change();
    exec(&mut lab, r1, "reload in 0:05");
    let cancelled = exec(&mut lab, r1, "reload cancel");
    assert!(
        cancelled.contains("*** --- SHUTDOWN ABORTED ---"),
        "{cancelled}"
    );
    lab.advance(30 * MINUTE);
    assert_eq!(hostname(&lab, r1), "CHANGED");
    assert_eq!(
        exec(&mut lab, r1, "show reload"),
        "No reload is scheduled.\n"
    );
}

#[test]
fn a_later_reload_in_takes_the_place_of_the_earlier_one() {
    let (mut lab, r1) = router_with_unsaved_change();
    exec(&mut lab, r1, "reload in 5");
    exec(&mut lab, r1, "reload in 1:00");
    lab.advance(30 * MINUTE);
    assert_eq!(
        hostname(&lab, r1),
        "CHANGED",
        "the five minutes were replaced"
    );
    lab.advance(31 * MINUTE);
    assert_eq!(hostname(&lab, r1), "R1");
}

/// The dialogue the `cisco_ios` device type has with IOS when it arms and
/// disarms the switch (`tests/profiles/cisco_ios/session/reload-guard.yml`
/// in `nocturne-drivers`): asked whether to save, it says no; asked to
/// confirm, it presses Enter.
#[test]
fn the_reload_timer_is_armed_and_cancelled_on_a_console_the_way_the_ios_device_type_does_it() {
    let (mut lab, r1) = router_with_unsaved_change();
    let c = lab.console_open(r1).unwrap();
    output(&mut lab, c);
    typed(&mut lab, c, "enable");
    let asked = typed(&mut lab, c, "reload in 10");
    assert!(
        asked.ends_with("System configuration has been modified. Save? [yes/no]: "),
        "{asked:?}"
    );
    let confirm = typed(&mut lab, c, "no");
    assert!(
        confirm.contains("Reload scheduled for ")
            && confirm.contains(" (in 10 minutes) by console")
            && confirm.contains("Reload reason: Reload Command")
            && confirm.ends_with("Proceed with reload? [confirm]"),
        "{confirm:?}"
    );
    let prompt = typed(&mut lab, c, "");
    assert!(prompt.ends_with("CHANGED#"), "{prompt:?}");
    let cancelled = typed(&mut lab, c, "reload cancel");
    assert!(
        cancelled.contains("\n***\r\n*** --- SHUTDOWN ABORTED ---\r\n***\r\n")
            || cancelled.contains("*** --- SHUTDOWN ABORTED ---"),
        "{cancelled:?}"
    );
    assert!(cancelled.ends_with("CHANGED#"), "{cancelled:?}");
    lab.advance(20 * MINUTE);
    assert_eq!(hostname(&lab, r1), "CHANGED");

    // Saved first, nothing is asked but the confirmation. (The console's
    // exec timeout has logged the session out meanwhile.)
    typed(&mut lab, c, "enable");
    typed(&mut lab, c, "write memory");
    let confirm = typed(&mut lab, c, "reload in 3");
    assert!(
        confirm.contains("(in 3 minutes) by console")
            && confirm.ends_with("Proceed with reload? [confirm]"),
        "{confirm:?}"
    );
    typed(&mut lab, c, "");
    lab.advance(3 * MINUTE + SECOND);
    assert_eq!(
        hostname(&lab, r1),
        "CHANGED",
        "saved: the reload brings the same name back"
    );
    assert_eq!(
        exec(&mut lab, r1, "show reload"),
        "No reload is scheduled.\n"
    );
}

/// Seconds since midnight of a time IOS writes as `HH:MM:SS`, with or without
/// the clock's `*` and fraction in front of the rest.
fn seconds_of_day(text: &str) -> u64 {
    let time = text
        .trim_start_matches('*')
        .split([' ', '.'])
        .next()
        .unwrap_or_default();
    time.split(':')
        .map(|part| {
            part.parse::<u64>()
                .unwrap_or_else(|_| panic!("a time: {text:?}"))
        })
        .fold(0, |total, part| total * 60 + part)
}

/// Simulated time alone decides when the reload comes: what IOS announces is
/// the device's own clock seven minutes on — a lab router's clock, which
/// nobody has set, says 1 March 1993, where a wall clock would say today —
/// and two labs given the same commands reload at the same instant.
#[test]
fn a_scheduled_reload_is_the_same_in_two_runs() {
    let run = || {
        let (mut lab, r1) = router_with_unsaved_change();
        let clock = exec(&mut lab, r1, "show clock");
        let armed = exec(&mut lab, r1, "reload in 7");
        lab.advance(7 * MINUTE + SECOND);
        (
            clock,
            armed,
            hostname(&lab, r1),
            lab.running_config(r1).unwrap(),
        )
    };
    let first = run();
    assert_eq!(first, run());
    let (clock, armed, name, _) = first;
    assert_eq!(name, "R1", "the reload came: {armed}");
    let at = armed
        .split("Reload scheduled for ")
        .nth(1)
        .and_then(|rest| rest.split(" (in 7 minutes)").next())
        .unwrap_or_else(|| panic!("no announcement: {armed:?}"));
    assert!(at.ends_with(" UTC Mon Mar 1 1993"), "{armed:?}");
    // The announcement rounds down to the second the command was typed in.
    let ahead = seconds_of_day(at) - seconds_of_day(&clock);
    assert!(
        (7 * 60..=7 * 60 + 1).contains(&ahead),
        "{clock:?} then {armed:?}"
    );
}

#[test]
fn a_delay_that_is_not_one_is_refused() {
    let (mut lab, r1) = router_with_unsaved_change();
    for delay in [
        "five",
        "1:60",
        ":30",
        "-1",
        "1:00:00",
        "99999999999999999999",
    ] {
        let said = exec(&mut lab, r1, &format!("reload in {delay}"));
        assert!(said.contains("% Invalid input"), "{delay}: {said}");
    }
    assert_eq!(
        exec(&mut lab, r1, "show reload"),
        "No reload is scheduled.\n"
    );
    // Beside them, delays written the two ways IOS takes them are taken.
    for delay in ["5", "999", "0:59", "1:00"] {
        exec(&mut lab, r1, &format!("reload in {delay}"));
        let shown = exec(&mut lab, r1, "show reload");
        assert!(
            shown.starts_with("Reload scheduled for "),
            "{delay}: {shown}"
        );
        exec(&mut lab, r1, "reload cancel");
    }
}
