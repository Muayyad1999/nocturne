//! The lab radio's schedule and marks at the prompt: `schedule add`,
//! `schedule remove`, `show schedule`, `log mark`, `show log marks`, and the
//! entry's line in configuration mode, from which a device boots.
//!
//! Like a radio's setting, an entry takes effect and is stored the moment it
//! is accepted, and nothing has to be saved.

use std::fmt::Write as _;

use crate::device::cli::grammar::Args;
use crate::device::ios::show::system;
use crate::device::ios::{Cx, Table, c, n, radio};
use crate::device::schedule::{LONGEST_INTERVAL_S, Schedule, name_valid, quoted, unquoted};
use crate::sim::node::Node;
use crate::util::clock::DateTime;

const NOT_QUOTED: &str = "% the text goes between double quotes, with \\\" for a quote in it";

pub(crate) fn exec_table() -> Table {
    vec![
        c(
            "schedule add <word:name;Name of the entry> startup interval <1-31536000:interval;Seconds to the first run, and between runs> run <line:text;Exec lines between quotes, separated by ;>",
            "Add an entry",
            add,
        ),
        c(
            "schedule remove <word:name;Name of the entry>",
            "Remove an entry",
            remove,
        ),
        c(
            // In brackets, so that the words below describe `log` too, which
            // the dictionary has for an access list's entries.
            "log (mark) <line:text;Text between quotes>",
            "Put a mark in the log",
            mark,
        ),
    ]
}

/// The reads. What an entry runs is configuration, so the schedule is shown
/// where the running configuration is: at the privileged prompt.
pub(crate) fn show_table(privileged: bool) -> Table {
    let mut t = vec![c(
        "show log [marks]",
        "Show the contents of logging buffers, or the marks",
        |cx: &mut Cx, a: &Args| {
            // `show log` is how everybody abbreviates `show logging`.
            let text = if a.has("marks") {
                marks(cx.n)
            } else {
                system::logging(cx.n)
            };
            cx.out.push_str(&text);
        },
    )];
    if privileged {
        t.push(c(
            "show schedule [<word:name;Name of the entry>]",
            "What runs by the clock",
            |cx: &mut Cx, a: &Args| {
                let text = schedule(cx.n, a.text("name"));
                cx.out.push_str(&text);
            },
        ));
    }
    t
}

pub(crate) fn config_table() -> Table {
    vec![n(
        "schedule <word:name;Name of the entry> ~ startup interval <1-31536000:interval;Seconds to the first run, and between runs> run <line:text;Exec lines between quotes, separated by ;>",
        "Run exec lines by the clock",
        config_line,
    )]
}

/// The entry a line describes, or why it describes none.
fn read(a: &Args) -> Result<(String, Schedule), &'static str> {
    let name = a.text("name").unwrap_or("");
    if !name_valid(name) {
        return Err("% invalid value");
    }
    let body = a.text("text").and_then(unquoted).ok_or(NOT_QUOTED)?;
    let interval_s = a
        .num("interval")
        .and_then(|s| u32::try_from(s).ok())
        .filter(|s| (1..=LONGEST_INTERVAL_S).contains(s))
        .ok_or("% invalid value")?;
    Ok((name.to_string(), Schedule { interval_s, body }))
}

fn add(cx: &mut Cx, a: &Args) {
    match read(a) {
        Ok((name, _)) if cx.n.cfg.schedules.contains_key(&name) => {
            cx.fail(format!("% schedule {name} exists"));
        }
        Ok((name, entry)) => take(cx, name, entry),
        Err(refusal) => cx.fail(refusal),
    }
}

/// An entry's line in configuration mode. Typing back what the device prints
/// changes nothing, the time to the next run included.
fn config_line(cx: &mut Cx, a: &Args) {
    if a.no {
        return forget(cx, a.text("name").unwrap_or(""));
    }
    match read(a) {
        Ok((name, entry)) if cx.n.cfg.schedules.get(&name) == Some(&entry) => {}
        Ok((name, entry)) => take(cx, name, entry),
        Err(refusal) => cx.fail(refusal),
    }
}

fn take(cx: &mut Cx, name: String, entry: Schedule) {
    cx.n.arm_schedule(cx.fx, &name, &entry);
    cx.n.cfg.schedules.insert(name, entry);
    stored(cx);
}

/// A name that is not there is not a mistake: the entry is gone, as asked.
fn remove(cx: &mut Cx, a: &Args) {
    let name = a.text("name").unwrap_or("");
    let silently_fails = match &cx.sh.scheduled {
        Some(running) => cx.n.faulty.keeps_entry && running == name,
        None => cx.n.faulty.remove_keeps_entry,
    };
    if !silently_fails {
        forget(cx, name);
    }
}

fn forget(cx: &mut Cx, name: &str) {
    if cx.n.cfg.schedules.remove(name).is_some() {
        cx.n.schedule_runs.remove(name);
        stored(cx);
    }
}

fn stored(cx: &mut Cx) {
    radio::store(cx.n);
    cx.touched = true;
    cx.stored = true;
}

fn mark(cx: &mut Cx, a: &Args) {
    match a.text("text").and_then(unquoted) {
        Some(text) => cx.n.mark(cx.fx.now, text),
        None => cx.fail(NOT_QUOTED),
    }
}

/// One line per entry, or for the one named; nothing for none. The next run is
/// printed as it was worked out when the entry was armed, in a form that is
/// neither the clock's nor ISO.
fn schedule(node: &Node, only: Option<&str>) -> String {
    let mut out = String::new();
    for (name, entry) in &node.cfg.schedules {
        if only.is_some_and(|only| only != name) {
            continue;
        }
        let _ = write!(out, "name={name} interval={}", entry.interval_s);
        let run = node.schedule_runs.get(name);
        if let Some(run) = run.filter(|_| !node.faulty.no_next_run) {
            // Three quarters of the wait early: far enough out to be seen on
            // a short wait, and still to come.
            let early = if node.faulty.due_early {
                i64::from(entry.interval_s) * 750
            } else {
                0
            };
            let t = DateTime::from_unix_ms(run.next_shown_ms - early);
            let _ = write!(
                out,
                " next-run={}/{:02}/{:02}-{:02}:{:02}:{:02}",
                t.year, t.month, t.day, t.hour, t.min, t.sec
            );
        }
        let _ = writeln!(
            out,
            " run-count={} run={}",
            run.map_or(0, |run| run.count),
            quoted(&entry.body)
        );
    }
    out
}

fn marks(node: &Node) -> String {
    let mut out = String::new();
    for (at_ms, text) in &node.marks {
        let stamp = DateTime::from_unix_ms(*at_ms).log_stamp(false);
        let _ = writeln!(out, "{stamp}: {text}");
    }
    out
}
