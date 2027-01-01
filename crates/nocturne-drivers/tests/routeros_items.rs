//! RouterOS as items, on what real routers printed.
//!
//! `routeros/exports` was recorded on 1 January 2027 from RouterOS 7.16.2 and
//! 6.49.17 in a virtual machine, filled by hand with an item or two in every
//! menu that takes one: each router's configuration four times, as `/export`,
//! `/export terse`, `/export terse show-sensitive` and `/export verbose
//! show-sensitive` print it.

use nocturne_drivers::routeros::state::What;
use nocturne_drivers::routeros::{Config, Mode, differences, read, work_out};
use pretty_assertions::assert_eq;

const PLAIN_7: &str = include_str!("routeros/exports/7.16.2-plain.txt");
const TERSE_7: &str = include_str!("routeros/exports/7.16.2-terse.txt");
const SHOWN_7: &str = include_str!("routeros/exports/7.16.2-terse-show-sensitive.txt");
const VERBOSE_7: &str = include_str!("routeros/exports/7.16.2-verbose-show-sensitive.txt");
const PLAIN_6: &str = include_str!("routeros/exports/6.49.17-plain.txt");
const TERSE_6: &str = include_str!("routeros/exports/6.49.17-terse.txt");
const SHOWN_6: &str = include_str!("routeros/exports/6.49.17-terse-show-sensitive.txt");
const VERBOSE_6: &str = include_str!("routeros/exports/6.49.17-verbose-show-sensitive.txt");

/// What differs between two configurations, as text to read in a failure.
fn differ(expected: &str, actual: &str) -> String {
    let found = differences(&Config::read(expected), &Config::read(actual));
    let list = |sign: char, lines: &[String]| -> String {
        lines
            .iter()
            .map(|line| format!("{sign} {line}\n"))
            .collect()
    };
    format!(
        "{}{}",
        list('-', &found.missing),
        list('+', &found.unexpected)
    )
}

/// Play commands on a configuration and give the result.
fn played(running: &str, commands: &[String]) -> String {
    let mut config = Config::read(running);
    for command in commands {
        for line in read::read(command) {
            config
                .apply(&line)
                .unwrap_or_else(|why| panic!("{command}: {why}"));
        }
    }
    config.lines().join("\n")
}

#[test]
fn every_line_of_a_real_export_is_read_and_none_is_left_over() {
    for (text, version) in [
        (PLAIN_7, 7),
        (TERSE_7, 7),
        (SHOWN_7, 7),
        (VERBOSE_7, 7),
        (PLAIN_6, 6),
        (TERSE_6, 6),
        (SHOWN_6, 6),
        (VERBOSE_6, 6),
    ] {
        let config = Config::read(text);
        let unread: Vec<String> = config
            .entries
            .iter()
            .filter(|entry| !matches!(entry.what, What::Item(_)))
            .map(|entry| entry.render())
            .collect();
        assert_eq!(unread, Vec::<String>::new(), "RouterOS {version}");
        // As many items as the router printed lines that begin one.
        let printed = text
            .lines()
            .filter(|line| {
                let line = line.trim_start_matches('/');
                line.starts_with("add ")
                    || line.starts_with("set ")
                    || line == "add"
                    || line.contains(" add ") && text_starts_a_line(line)
                    || line.contains(" set ") && text_starts_a_line(line)
                    || line.ends_with(" add")
            })
            .count();
        assert_eq!(config.entries.len(), printed, "RouterOS {version}");
    }
}

/// A line of a terse export begins with its menu; one that goes on begins with
/// blanks.
fn text_starts_a_line(line: &str) -> bool {
    !line.starts_with(' ') && !line.contains("source=\":foreach")
        || line.starts_with("system script")
}

#[test]
fn an_export_says_the_same_in_lines_that_wrap_and_in_lines_that_do_not() {
    assert_eq!(differ(PLAIN_7, TERSE_7), "");
    assert_eq!(differ(PLAIN_6, TERSE_6), "");
}

#[test]
fn what_an_export_leaves_out_because_it_is_the_default_is_no_difference() {
    assert_eq!(differ(SHOWN_7, VERBOSE_7), "");
    assert_eq!(differ(SHOWN_6, VERBOSE_6), "");
}

#[test]
fn a_configuration_written_out_again_is_the_same_one() {
    for text in [PLAIN_7, SHOWN_7, VERBOSE_7, PLAIN_6, SHOWN_6, VERBOSE_6] {
        let config = Config::read(text);
        let again = Config::read(&config.lines().join("\n"));
        assert_eq!(config, again);
    }
}

#[test]
fn a_configuration_needs_nothing_to_become_itself() {
    for text in [PLAIN_7, TERSE_7, SHOWN_7, PLAIN_6, TERSE_6] {
        for mode in [Mode::Exact, Mode::Present] {
            let way = work_out(text, text, mode);
            assert_eq!(way.commands, Vec::<String>::new());
            assert_eq!(way.left, Vec::<String>::new());
        }
    }
}

#[test]
fn a_router_emptied_by_hand_gets_everything_back_but_what_nobody_knows() {
    for (text, shown) in [(TERSE_7, false), (SHOWN_7, true), (SHOWN_6, true)] {
        let empty: String = text
            .lines()
            .filter(|line| line.contains("interface=ether1") && line.starts_with("/ip address"))
            .collect();
        let way = work_out(&empty, text, Mode::Exact);
        let after = played(&empty, &way.commands);
        if shown {
            assert_eq!(way.left, Vec::<String>::new());
            assert_eq!(differ(text, &after), "");
        } else {
            // Version 7 does not say its secrets, and nothing is made without.
            assert!(
                way.left.iter().all(|left| left.contains("is not known")),
                "{:#?}",
                way.left
            );
            assert!(
                !way.commands
                    .iter()
                    .any(|line| line.contains("password=\"\""))
            );
            assert!(
                way.left
                    .iter()
                    .any(|left| left.contains("/ppp secret name=u1"))
            );
        }
        let back = work_out(&after, &empty, Mode::Exact);
        assert_eq!(differ(&empty, &played(&after, &back.commands)), "");
    }
}
