//! The guard against a pretend scheduler. What the scheduler does and how it
//! prints was seen on RouterOS 7.16.2 and 6.49.17 (Cloud Hosted Router, 1
//! January 2027): entries with `start-time=startup` run at whole multiples of
//! their interval after a start that is not the uptime's, whatever the clock
//! does; version 6 prints no date for today and no year for this year. The
//! listings of `the_listings_two_real_versions_printed_are_read` are theirs.

use std::sync::Arc;

use chrono::{DateTime, Datelike, NaiveDateTime};
use pretty_assertions::assert_eq;
use regex::Regex;

use super::*;
use crate::profile::Platform;
use crate::radio::section_tests::{BRIDGE, ROUTER, load, with};

const NAME: &str = "nocturne-guard-abcdefghijklmn27";
const OTHER: &str = "nocturne-guard-abcdefghijklmn27-1";

fn seconds(text: &str) -> i64 {
    NaiveDateTime::parse_from_str(text, "%Y-%m-%d %H:%M:%S")
        .unwrap()
        .and_utc()
        .timestamp()
}

fn date(seconds: i64) -> NaiveDateTime {
    DateTime::from_timestamp(seconds, 0).unwrap().naive_utc()
}

fn at(text: &str) -> DeviceInstant {
    DeviceInstant {
        text: text.into(),
        seconds: seconds(text),
    }
}

/// A scheduler's entry.
struct Entry {
    name: String,
    interval: i64,
    /// What it runs, as the device holds it after it has read the quotes.
    runs: String,
    due: i64,
}

/// A router with nothing but a clock, a scheduler and a log. Time is the time
/// since its scheduler began to count.
struct Router {
    /// How version 6 prints a moment.
    six: bool,
    time: i64,
    /// What its clock said when the scheduler began to count.
    began: i64,
    /// How long it takes over each line that is sent.
    takes: i64,
    entries: Vec<Entry>,
    log: Vec<String>,
    /// Lines that were run by an entry, and when.
    ran: Vec<(i64, String)>,
    sent: Vec<String>,
    fault: Option<Fault>,
}

#[derive(Clone, Copy, PartialEq)]
enum Fault {
    /// A line that adds an entry is refused.
    AddRefused,
    /// Entries cannot be removed.
    RemoveRefused,
    /// The session ends with the first line that removes an entry.
    LostAtRemove,
    /// An entry goes on standing there when its moment has passed.
    NeverRuns,
    /// The listing is refused after something was sent.
    ListingRefused,
    /// It counts from somewhere else than the probe showed.
    ProbeLies,
}

impl Router {
    fn new(clock: &str, up: i64) -> Router {
        Router {
            six: false,
            time: up,
            began: seconds(clock) - up,
            takes: 0,
            entries: Vec::new(),
            log: Vec::new(),
            ran: Vec::new(),
            sent: Vec::new(),
            fault: None,
        }
    }

    fn version_6(mut self) -> Router {
        self.six = true;
        self
    }

    fn pass(&mut self, seconds: i64) {
        self.time += seconds;
        if self.fault == Some(Fault::NeverRuns) {
            return;
        }
        while let Some(index) = self.entries.iter().position(|entry| entry.due <= self.time) {
            let entry = &mut self.entries[index];
            let moment = entry.due;
            entry.due += entry.interval;
            let (name, runs) = (entry.name.clone(), entry.runs.clone());
            for line in runs.split("; ").filter(|line| !line.is_empty()) {
                if line.contains("/system scheduler remove") {
                    self.entries.retain(|entry| entry.name != name);
                } else if line.starts_with(":log info") {
                    self.log.push(format!("script,info {name} ran"));
                } else {
                    self.ran.push((moment, line.to_string()));
                }
            }
        }
    }

    fn clock(&self) -> String {
        let now = date(self.began + self.time);
        let date = if self.six {
            now.format("%b/%d/%Y").to_string().to_lowercase()
        } else {
            now.format("%Y-%m-%d").to_string()
        };
        format!(
            "                  time: {}\n                  date: {date}\n  time-zone-autodetect: yes\n",
            now.format("%H:%M:%S")
        )
    }

    fn printed(&self, due: i64) -> String {
        let (now, due) = (date(self.began + self.time), date(self.began + due));
        let text = match self.six {
            false => due.format("%Y-%m-%d %H:%M:%S"),
            true if now.date() == due.date() => due.format("%H:%M:%S"),
            true if now.year() == due.year() => due.format("%b/%d %H:%M:%S"),
            true => due.format("%b/%d/%Y %H:%M:%S"),
        };
        text.to_string().to_lowercase()
    }

    fn listing(&self, of: impl Fn(&str) -> bool) -> String {
        let mut text = "Flags: X - disabled \n".to_string();
        for (index, entry) in self.entries.iter().filter(|e| of(&e.name)).enumerate() {
            text.push_str(&format!(
                " {index}   name=\"{}\" start-time=startup interval={}s \n     on-event={} owner=\"admin\" \n     policy=ftp,reboot,read,write run-count=0 next-run={} \n\n",
                entry.name,
                entry.interval,
                entry.runs,
                self.printed(entry.due)
            ));
        }
        text
    }

    fn names(&self) -> Vec<&str> {
        self.entries.iter().map(|entry| &entry.name[..]).collect()
    }
}

/// A text between quotes as the console reads it.
fn unquoted(text: &str) -> String {
    let mut read = String::new();
    let mut chars = text.chars();
    while let Some(ch) = chars.next() {
        read.extend(if ch == '\\' { chars.next() } else { Some(ch) });
    }
    read
}

#[async_trait]
impl Console for Router {
    async fn read(&mut self, command: &str) -> Result<String, String> {
        self.pass(0);
        if self.fault == Some(Fault::ListingRefused)
            && !self.sent.is_empty()
            && command.starts_with("/system scheduler")
        {
            return Ok("expected end of command (line 1 column 25)\n".into());
        }
        let wanted = Regex::new("(name|message)(=|~)\"([^\"]+)\"").unwrap();
        let wanted = wanted
            .captures(command)
            .map(|found| (found[2].to_string(), found[3].to_string()));
        Ok(match (command, wanted) {
            ("/system clock print", _) => self.clock(),
            (_, Some((how, name))) if command.starts_with("/system scheduler print detail") => {
                let pattern = match how.as_str() {
                    "=" => format!("^{name}$"),
                    _ => name,
                };
                let pattern = Regex::new(&pattern).unwrap();
                self.listing(|entry| pattern.is_match(entry))
            }
            (_, Some((_, mark))) if command.starts_with("/log print") => self
                .log
                .iter()
                .filter(|line| line.contains(&mark))
                .map(|line| format!(" 05:11:41 {line} \n"))
                .collect(),
            _ => panic!("nobody asks a router `{command}`"),
        })
    }

    async fn send(&mut self, line: &str) -> Result<(), String> {
        self.sent.push(line.to_string());
        self.pass(self.takes);
        let name = line
            .strip_prefix("/system scheduler remove [find name=")
            .and_then(|rest| rest.strip_suffix(']'));
        if let Some(name) = name {
            return match self.fault {
                Some(Fault::RemoveRefused) => Err("failure: no permission".into()),
                Some(Fault::LostAtRemove) => Err("the session was lost".into()),
                _ => {
                    self.entries.retain(|entry| entry.name != name);
                    Ok(())
                }
            };
        }
        let add = Regex::new(
            r#"^/system scheduler add name=(\S+) start-time=startup interval=(\d+)s on-event="(.*)"$"#,
        )
        .unwrap();
        let found = add
            .captures(line)
            .unwrap_or_else(|| panic!("nobody sends a router `{line}`"));
        if self.fault == Some(Fault::AddRefused) {
            return Err("failure: not enough permissions".into());
        }
        let interval: i64 = found[2].parse().unwrap();
        let shift = match self.fault {
            Some(Fault::ProbeLies) if interval < 1_000_000 => interval / 2,
            _ => 0,
        };
        self.entries.push(Entry {
            name: found[1].to_string(),
            interval,
            runs: unquoted(&found[3]),
            due: ((self.time + shift) / interval + 1) * interval - shift,
        });
        Ok(())
    }
}

fn undo() -> Vec<String> {
    vec![r#"/interface wireless set "wlan 1" frequency=5180"#.to_string()]
}

fn router() -> Arc<Platform> {
    load(ROUTER)
}

#[test]
fn the_interval_is_the_one_that_runs_soonest_and_not_too_soon() {
    // Every moment after the start is a case of its own.
    for delay in [4, 60, 100, 300] {
        let margin = 10;
        let least = delay + margin;
        for since in (0..2_000).chain([86_399, 31_536_123]) {
            let ahead = |interval: u32| i64::from(interval) - since % i64::from(interval);
            let possible = (least..=MOST * delay).filter(|one| ahead(*one) >= i64::from(least));
            let best = possible.min_by_key(|one| (ahead(*one), *one));
            assert_eq!(
                interval(1_000, 1_000 + since, margin, delay),
                best,
                "{delay} s, {since} s after the start"
            );
            assert!(best.is_some() || delay == 4, "{delay} s, {since} s");
        }
    }
    // With the delay itself as the interval it would run in 40 s here.
    assert_eq!(interval(0, 160, 0, 100), Some(130));
    assert_eq!(interval(0, 0, 10, 100), Some(110), "at the start itself");
    assert_eq!(interval(5, 4, 10, 100), None, "a count that has not begun");
    assert_eq!(
        interval(0, 50, 10, 3),
        None,
        "the line takes longer than that"
    );
    assert_eq!(interval(0, 50, 10, 0), None);
}

#[tokio::test]
async fn a_revert_is_armed_read_back_and_runs_no_sooner_than_asked() {
    let platform = router();
    let guard = Guard::of(&platform).unwrap();
    for six in [false, true] {
        for up in [30, 131, 1_999, 86_399, 40_000_000] {
            let mut router = Router::new("2027-01-01 12:00:00", up);
            router.six = six;
            router.takes = 1;
            let armed = guard.arm(&mut router, NAME, 100, &undo()).await.unwrap();
            assert!(
                (90..=400).contains(&armed.due_in_s) && armed.interval_s <= 400,
                "{armed:?}"
            );
            assert_eq!(router.names(), [NAME], "the probe is gone");
            assert!(router.ran.is_empty() && router.log.is_empty());
            assert_eq!(guard.leftovers(&mut router).await.unwrap().len(), 1);

            router.pass(i64::from(armed.due_in_s) - 1);
            assert!(router.ran.is_empty(), "a second before it is due");
            router.pass(1);
            let ran: Vec<&str> = router.ran.iter().map(|(_, line)| &line[..]).collect();
            assert_eq!(ran, [&undo()[0][..]], "what undoes the change, as written");
            router.pass(10_000);
            assert_eq!(router.ran.len(), 1, "once, and never again");
            assert_eq!(
                guard.disarm(&mut router, NAME).await.unwrap(),
                Ended {
                    was_there: false,
                    marked: Some(true)
                }
            );
        }
    }
}

#[tokio::test]
async fn a_revert_over_midnight_and_over_the_new_year_is_armed_on_both_versions() {
    let platform = router();
    let guard = Guard::of(&platform).unwrap();
    for clock in [
        "2026-06-30 23:59:10",
        "2026-12-31 23:59:10",
        "2028-02-28 23:59:10",
    ] {
        for six in [false, true] {
            let mut router = Router::new(clock, 500);
            router.six = six;
            let armed = guard.arm(&mut router, NAME, 100, &undo()).await.unwrap();
            assert_eq!(
                armed.due.seconds - armed.clock.seconds,
                i64::from(armed.due_in_s),
                "{clock}"
            );
            assert!((90..=400).contains(&armed.due_in_s), "{clock}: {armed:?}");
        }
    }
}

#[tokio::test]
async fn a_revert_that_is_armed_no_longer_goes_by_the_clock() {
    let platform = router();
    let guard = Guard::of(&platform).unwrap();
    let mut router = Router::new("2027-01-01 12:00:00", 500).version_6();
    let armed = guard.arm(&mut router, NAME, 100, &undo()).await.unwrap();
    let due = router.time + i64::from(armed.due_in_s);
    router.began -= 3_600;
    router.pass(i64::from(armed.due_in_s) + 1);
    assert_eq!(router.ran, [(due, undo()[0].clone())]);
}

#[tokio::test]
async fn an_entry_that_is_overdue_is_not_a_day_away() {
    let platform = router();
    let guard = Guard::of(&platform).unwrap();
    for six in [false, true] {
        let mut router = Router::new("2027-01-01 12:00:00", 500);
        router.six = six;
        router.fault = Some(Fault::NeverRuns);
        let armed = guard.arm(&mut router, NAME, 100, &undo()).await.unwrap();
        let (clock, entry) = guard.look(&mut router, NAME).await.unwrap();
        assert_eq!(
            guard.due_in(&entry.unwrap(), &clock, armed.interval_s),
            Ok(armed.due_in_s)
        );
        router.pass(i64::from(armed.due_in_s) + 40);
        let (clock, entry) = guard.look(&mut router, NAME).await.unwrap();
        let error = guard
            .due_in(&entry.unwrap(), &clock, armed.interval_s)
            .unwrap_err();
        assert!(error.contains("is overdue"), "{error}");
    }
}

#[tokio::test]
async fn a_device_gets_the_time_it_takes_and_a_quick_one_is_not_reverted_at_once() {
    let platform = router();
    let guard = Guard::of(&platform).unwrap();
    for takes in [0, 3, 12] {
        for up in 400..520 {
            let mut router = Router::new("2027-01-01 12:00:00", up);
            router.takes = takes;
            let armed = guard.arm(&mut router, NAME, 100, &undo()).await.unwrap();
            assert!(armed.due_in_s >= 90, "{takes} s, up {up} s: {armed:?}");
            assert_eq!(router.names(), [NAME]);
            if takes < 10 {
                assert!(armed.due_in_s >= 100, "{takes} s, up {up} s: {armed:?}");
                assert_eq!(router.sent.len(), 3, "the probe and one try");
            }
        }
    }
}

#[tokio::test]
async fn nothing_is_left_when_a_revert_cannot_be_armed() {
    let platform = router();
    let guard = Guard::of(&platform).unwrap();
    for (fault, says, left) in [
        (Fault::AddRefused, "not enough permissions", false),
        (Fault::ProbeLies, "is due in", false),
        (Fault::RemoveRefused, "is still on the device", true),
        (Fault::LostAtRemove, "the session was lost", true),
        (Fault::ListingRefused, "expected end of command", true),
    ] {
        // 70 s after a multiple of every interval that is tried: where the
        // count began elsewhere, the entry would run too soon.
        let mut router = Router::new("2027-01-01 12:00:00", 530);
        router.fault = Some(fault);
        let error = guard
            .arm(&mut router, NAME, 100, &undo())
            .await
            .expect_err(says);
        assert!(error.why.contains(says), "{error:?}");
        assert_eq!(error.left, left, "{error:?}");
        assert!(left || router.names().is_empty(), "{says}");
        assert!(
            error.left || router.sent.len() <= 8,
            "two tries, not more: {:#?}",
            router.sent
        );
    }
}

#[tokio::test]
async fn an_entry_that_is_there_already_is_not_touched() {
    let platform = router();
    let guard = Guard::of(&platform).unwrap();
    let mut router = Router::new("2027-01-01 12:00:00", 500);
    guard.arm(&mut router, NAME, 300, &undo()).await.unwrap();
    router.sent.clear();
    let error = guard
        .arm(&mut router, NAME, 300, &undo())
        .await
        .unwrap_err();
    assert!(error.left && error.why.contains("already"), "{error:?}");
    assert!(router.sent.is_empty(), "{:?}", router.sent);

    // Another one beside it is another one: how a change that takes longer
    // than thought is never without a revert.
    guard.arm(&mut router, OTHER, 600, &undo()).await.unwrap();
    assert_eq!(router.names(), [NAME, OTHER]);
    assert!(guard.disarm(&mut router, NAME).await.unwrap().was_there);
    assert_eq!(router.names(), [OTHER]);
}

#[tokio::test]
async fn a_revert_that_is_taken_away_is_read_as_gone() {
    let platform = router();
    let guard = Guard::of(&platform).unwrap();
    let mut router = Router::new("2027-01-01 12:00:00", 500);
    guard.arm(&mut router, NAME, 100, &undo()).await.unwrap();
    assert_eq!(
        guard.disarm(&mut router, NAME).await,
        Ok(Ended {
            was_there: true,
            marked: Some(false)
        })
    );
    assert!(router.names().is_empty() && router.ran.is_empty());

    guard.arm(&mut router, NAME, 100, &undo()).await.unwrap();
    router.fault = Some(Fault::RemoveRefused);
    let error = guard.disarm(&mut router, NAME).await.unwrap_err();
    assert!(
        error.contains("is still on the device") && error.contains("no permission"),
        "{error}"
    );
}

#[test]
fn what_cannot_be_a_revert_is_refused_before_anything_is_sent() {
    let platform = router();
    let guard = Guard::of(&platform).unwrap();
    let arm = |name: &str, seconds: u32, undo: &str| {
        guard
            .arm_lines(name, seconds, &[undo.to_string()])
            .unwrap_err()
    };
    let line = &undo()[0];
    for name in [
        "nocturne-guard-",
        "nocturne-guard-abc",
        "nocturne-guard-abcdefghijklmn27-3",
        "nocturne-guard-ABCDEFGHIJKLMN27",
        "nocturne-guard-abcdefghijklmn28",
        "nocturne-guard-abcdefghijklmn27]; /system reboot",
        "backup",
    ] {
        assert!(arm(name, 100, line).contains("is not the name of a guard"));
        assert!(guard.disarm_lines(name).is_err() && guard.check_command(name).is_err());
        assert!(guard.mark_command(name).is_err());
    }
    assert!(arm(NAME, 0, line).contains("protects nothing"));
    assert!(arm(NAME, 100, "/system reboot").contains("no revert may hold it"));
    assert!(arm(NAME, 100, "/interface wireless scan wlan1").contains("no revert may hold it"));
    assert!(arm(NAME, 100, "one\ntwo").contains("more than one line"));
    assert!(arm(NAME, 100, " ").contains("empty"));
    // The line that arms it is typed as any other, and a console that takes
    // 253 characters takes no more of this one.
    let long = format!(
        "/interface wireless set wlan1 comment={}",
        "x".repeat(4_200)
    );
    assert!(arm(NAME, 100, &long).contains("takes 4096"));

    assert_eq!(name("abcdefghijklmn27", None).unwrap(), NAME);
    assert_eq!(name("abcdefghijklmn27", Some(1)).unwrap(), OTHER);
    assert!(name("abcdefghijklmn27", Some(3)).is_err() && name("abc", None).is_err());
}

#[test]
fn the_lines_of_a_revert_are_quoted_once_and_in_order() {
    let platform = router();
    let guard = Guard::of(&platform).unwrap();
    assert_eq!(
        guard.arm_lines(NAME, 131, &undo()).unwrap(),
        [format!(
            r#"/system scheduler add name={NAME} start-time=startup interval=131s on-event="/system scheduler remove [find name={NAME}]; /interface wireless set \"wlan 1\" frequency=5180; :log info (\"{NAME}\" . \" ran\")""#
        )]
    );
    // What is put in is not looked at again, and every rule is applied to all
    // of the body: a `\` of the line's own stays one.
    let odd = [r#"/interface wireless set wlan1 comment="{name} a\\b \$x""#.to_string()];
    let line = &guard.arm_lines(NAME, 131, &odd).unwrap()[0];
    assert!(
        line.contains(r#"comment=\"{name} a\\\\b \\\$x\""#),
        "{line}"
    );
    // Without lines of a change: what the first stage of a drill arms.
    let drill = &guard.arm_lines(NAME, 60, &[]).unwrap()[0];
    assert!(
        drill.contains(&format!(
            r#"on-event="/system scheduler remove [find name={NAME}]; :log info"#
        )),
        "{drill}"
    );

    // The simulator's radio, from the forms it prints.
    let platform = load(BRIDGE);
    let guard = Guard::of(&platform).unwrap();
    let lines = guard
        .arm_lines(NAME, 100, &["radio Dot11Radio0 set channel 5745".into()])
        .unwrap();
    assert_eq!(
        lines,
        [format!(
            r#"schedule add {NAME} startup interval 100 run "schedule remove {NAME}; radio Dot11Radio0 set channel 5745; log mark \"{NAME} ran\"""#
        )]
    );
}

/// The simulator's radio: it counts from the arming, so there is no probe.
struct Bridge {
    counts: i64,
    due_in: i64,
    sent: Vec<String>,
    there: bool,
}

#[async_trait]
impl Console for Bridge {
    async fn read(&mut self, command: &str) -> Result<String, String> {
        let now = seconds("2024-01-01 02:33:00");
        Ok(match command {
            "show clock" => format!("{}\n", date(now).format("%H:%M:%S UTC %a %b %-d %Y")),
            "show log marks" => String::new(),
            _ if self.there => format!(
                "name={NAME} interval=100 next-run={} run-count={} run=\"schedule remove {NAME}; log mark \\\"{NAME} ran\\\"\"\n",
                date(now + self.due_in).format("%Y/%m/%d-%H:%M:%S"),
                self.counts
            ),
            _ => String::new(),
        })
    }

    async fn send(&mut self, line: &str) -> Result<(), String> {
        self.sent.push(line.to_string());
        self.there = line.starts_with("schedule add");
        Ok(())
    }
}

#[tokio::test]
async fn a_device_that_counts_from_the_arming_needs_no_probe_and_is_due_on_time() {
    let platform = load(BRIDGE);
    let guard = Guard::of(&platform).unwrap();
    let undo = ["radio Dot11Radio0 set channel 5745".to_string()];
    for (due_in, counts, says) in [
        (100, 0, None),
        (98, 0, None),
        (97, 0, Some("is due in 97 s and not in 100 s")),
        (103, 0, Some("is overdue")),
        (-1, 0, Some("is overdue")),
        (100, 1, Some("has run already")),
    ] {
        let mut bridge = Bridge {
            counts,
            due_in,
            sent: Vec::new(),
            there: false,
        };
        let armed = guard.arm(&mut bridge, NAME, 100, &undo).await;
        let adds = bridge.sent.iter().filter(|line| line.contains(" add "));
        match says {
            None => {
                assert_eq!(i64::from(armed.unwrap().due_in_s), due_in);
                assert_eq!(adds.count(), 1, "{:?}", bridge.sent);
            }
            Some(says) => {
                let error = armed.unwrap_err();
                assert!(error.why.contains(says), "{error:?}");
                assert!(!error.left && !bridge.there, "{due_in} s: {error:?}");
            }
        }
    }
}

#[test]
fn a_mark_read_that_answers_an_error_is_not_a_mark() {
    let platform = router();
    let guard = Guard::of(&platform).unwrap();
    let mark = format!(" 05:11:41 script,info {NAME} ran \n");
    assert_eq!(guard.read_mark(NAME, &mark), Ok(true));
    assert_eq!(guard.read_mark(NAME, "\n"), Ok(false));
    // The command that asks holds the text that is asked for, and the answer
    // of a device that refuses it can repeat it.
    let command = guard.mark_command(NAME).unwrap();
    for answer in [
        "expected end of command (line 1 column 12)\n".to_string(),
        format!("bad command name {command}\n"),
        "failure: not enough permissions\n".to_string(),
        "no such item\n".to_string(),
    ] {
        let error = guard.read_mark(NAME, &answer).unwrap_err();
        assert!(error.contains("could not be read"), "{answer}: {error}");
    }
    assert_eq!(
        guard.read_mark(NAME, &format!("{command}\n{mark}")),
        Ok(true)
    );
    let echoed = format!("> {command}\n");
    assert!(!matches!(guard.read_mark(NAME, &echoed), Ok(true)));
    // Another guard's.
    assert!(!matches!(guard.read_mark(OTHER, &mark), Ok(true)));

    // A device that is asked for all its marks answers with others.
    let platform = load(BRIDGE);
    let guard = Guard::of(&platform).unwrap();
    let marks = format!("Jan  1 02:34:40: {OTHER} ran\n");
    assert_eq!(guard.read_mark(NAME, &marks), Ok(false));
    assert_eq!(guard.read_mark(OTHER, &marks), Ok(true));
}

#[test]
fn a_leftover_listing_names_every_entry_it_holds() {
    let platform = router();
    let guard = Guard::of(&platform).unwrap();
    let third = "nocturne-guard-k3xmtq7mw2abzcde";
    // Each says its name again in what it runs, twice; and one is not ours.
    let entry = |index: usize, name: &str, next: &str| {
        format!(
            " {index}   name=\"{name}\" start-time=startup interval=51s \n     on-event=/system scheduler remove [find name={name}]; :log info (\"{name}\" . \" ran\") owner=\"admin\" run-count={index} next-run={next} \n\n"
        )
    };
    let listing = format!(
        "Flags: X - disabled \n{}{}{}{}",
        entry(0, NAME, "2020-03-04 05:08:02"),
        entry(1, OTHER, "jan/02 11:20:43"),
        entry(2, third, "never"),
        entry(3, "nightly", "2020-03-04 06:00:00"),
    );
    let now = at("2020-03-04 05:07:20");
    let found = guard.read_leftovers(&listing, Some(&now)).unwrap();
    let names: Vec<&str> = found.iter().map(|entry| &entry.name[..]).collect();
    assert_eq!(names, [NAME, OTHER, third]);
    assert_eq!(
        found
            .iter()
            .map(|entry| entry.run_count)
            .collect::<Vec<_>>(),
        [Some(0), Some(1), Some(2)],
        "each its own figures"
    );
    assert_eq!(
        found[0].next_run.as_ref().map(|next| next.seconds),
        Some(seconds("2020-03-04 05:08:02"))
    );
    assert_eq!(found[2].next_run, None, "it is there all the same");

    // One that is named by another's beginning is another one.
    assert_eq!(
        guard.read_entry(NAME, &entry(0, OTHER, "05:08:02"), &now),
        Ok(None)
    );
    let error = guard
        .read_entry(third, &entry(0, third, "never"), &now)
        .unwrap_err();
    assert!(error.contains("`never`"), "{error}");
    let twice = format!("{0}{0}", entry(0, NAME, "05:08:02"));
    assert!(guard.read_entry(NAME, &twice, &now).is_err());

    // None, somebody else's only, and no answer at all.
    for nothing in [
        "Flags: X - disabled \n",
        "",
        &entry(0, "nightly", "05:08:02"),
    ] {
        assert_eq!(guard.read_leftovers(nothing, Some(&now)), Ok(vec![]));
        assert_eq!(guard.read_entry(NAME, nothing, &now), Ok(None));
    }
    for refusal in [
        "expected end of command (line 1 column 9)",
        "failure: not enough permissions",
        "something nobody has declared",
    ] {
        let error = guard.read_entry(NAME, refusal, &now).unwrap_err();
        assert!(error.contains("could not be read"), "{error}");
        assert!(guard.read_leftovers(refusal, None).is_err());
    }
}

#[test]
fn the_listings_two_real_versions_printed_are_read() {
    let platform = router();
    let guard = Guard::of(&platform).unwrap();
    for (clock, entry, due_in) in [
        (
            "                  time: 04:07:20\n                  date: 2020-03-04\n  time-zone-autodetect: yes\n        time-zone-name: manual\n            gmt-offset: +00:00\n            dst-active: no\n",
            format!(
                "Flags: X - disabled\n 0   name=\"{NAME}\" start-time=startup interval=51s on-event=/system scheduler remove [find name={NAME}]; /system identity set name=old-name; :log info (\"{NAME}\" . \" ran\") owner=\"admin\" policy=ftp,reboot,read,write,policy,test,password,sniff,sensitive,romon run-count=0 next-run=2020-03-04 04:08:02\n"
            ),
            42,
        ),
        (
            "                  time: 05:11:12\n                  date: mar/04/2020\n  time-zone-autodetect: yes\n        time-zone-name: manual\n            gmt-offset: +00:00\n            dst-active: no\n",
            format!(
                "Flags: X - disabled\n 0   name=\"{NAME}\" start-time=startup interval=30s on-event=/system scheduler remove [find name={NAME}]; /system identity set name=old-name; :log info (\"{NAME}\" . \" ran\") owner=\"admin\" policy=ftp,reboot,read,write,policy,test,password,sniff,sensitive,romon run-count=0 next-run=05:11:41\n"
            ),
            29,
        ),
    ] {
        let now = guard.read_clock(clock).unwrap();
        let entry = guard.read_entry(NAME, &entry, &now).unwrap().unwrap();
        assert_eq!(entry.run_count, Some(0));
        assert_eq!(guard.due_in(&entry, &now, 51), Ok(due_in));
    }
    // A long entry is wrapped, and may be in the middle of its date. What
    // stands on the next line is no part of a date that is not there.
    let now = at("2020-03-04 04:07:20");
    for (printed, is) in [
        ("2020-03-04 \n     04:08:02 \n", "2020-03-04 04:08:02"),
        ("04:08:02 \n\n 10   name=\"nightly\"", "2020-03-04 04:08:02"),
    ] {
        let entry = format!(" 0   name=\"{NAME}\" run-count=0 next-run={printed}");
        let entry = guard.read_entry(NAME, &entry, &now).unwrap().unwrap();
        assert_eq!(entry.next_run.unwrap().seconds, seconds(is), "{printed:?}");
    }
    for (answer, says) in [
        ("expected end of command (line 1 column 9)", "it answered"),
        ("time: 05:11:12\n", "has no date"),
        ("time: 05:11\ndate: mar/04/2020\n", "none of the forms"),
    ] {
        let error = guard.read_clock(answer).unwrap_err();
        assert!(
            error.starts_with("the device's time could not be read") && error.contains(says),
            "{error}"
        );
    }
}

#[test]
fn a_platform_without_such_a_revert_has_none() {
    let platform = load("id: plain\nname: Plain\n");
    assert!(Guard::of(&platform).is_none());
}

#[test]
fn a_device_that_counts_from_its_start_says_how_that_is_seen() {
    let problems = |old: &str, new: &str| {
        crate::profile::Registry::empty()
            .add(&with(ROUTER, old, new), crate::profile::Origin::Builtin)
            .expect_err(new)
            .problems
    };
    for (old, new, says) in [
        ("    probe_s: 157680000\n", "", "give that delay in seconds"),
        ("probe_s: 157680000", "probe_s: 8640000", "give years"),
        (
            "counts_from: device_start",
            "counts_from: arming",
            "leave it out",
        ),
    ] {
        let problems = problems(old, new);
        assert_eq!(problems.len(), 1, "{problems:#?}");
        assert!(
            problems[0].starts_with("radio.guard.probe_s: ") && problems[0].contains(says),
            "{problems:#?}"
        );
    }
}
