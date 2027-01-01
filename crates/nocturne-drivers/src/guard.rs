//! The revert a device performs by itself when nobody confirms in time: the
//! lines that arm it, what the device says of it, and how it is taken away.
//!
//! What the lines are is data (`radio.guard` of a profile, [`RadioGuard`]).
//! How a guard is used is the same on every platform and is here once, for
//! whatever it stands behind: a radio that changes its channel, or any change
//! that may cut a device off. Nothing here knows what the lines it is given
//! undo.
//!
//! **From when a device counts.** Some timers count from the moment the entry
//! is added, and nothing has to be worked out. Others count from the device's
//! start, which is the only kind that survives a clock that is set back or a
//! power cut that loses it, and they run at whole multiples of their interval
//! after that start: an entry added with the wanted delay as its interval runs
//! at any moment between now and then. So for such a device the interval is
//! chosen ([`interval`]): the one, from the delay to [`MOST`] times the delay,
//! whose next multiple is the first that is far enough ahead. Where the count
//! began is asked of the timer itself, with an entry that does nothing and is
//! due years ahead (the *probe*), and not read off the device's uptime, which
//! begins up to a minute earlier and not by the same span at every start.
//!
//! **Armed means read back.** Whatever was sent, a guard is armed when the
//! device lists it, says that it has not run, and prints a next run that is far
//! enough ahead and not too far. Until then the change it protects has not
//! begun, so everything that goes wrong here ends with the entry taken away
//! and nothing done.
//!
//! Nothing here reads a clock of ours, and nothing here sends: [`Console`] is
//! the change engine's session, and the one caller is the change engine.

use async_trait::async_trait;
use regex::Regex;

use crate::instant::{self, DeviceInstant};
use crate::parse;
use crate::policy::CommandClass;
use crate::profile::Platform;
use crate::radio::{CountsFrom, GuardEntry, RadioGuard, filled_in};

/// What the name of every guard begins with. It is how an entry of Nocturne's
/// is told from anybody else's.
pub const PREFIX: &str = "nocturne-guard-";

/// The longest interval chosen, as a multiple of the delay. After a restart
/// with the guard armed the device reverts one interval after its timer comes
/// up, so this is also how late it may then be.
pub const MOST: u32 = 4;

/// How long it takes, in seconds, from a reading of the device's clock until an
/// entry sent after it is there, if nothing is known of this device yet.
const ARMING_S: u32 = 10;

/// How often a guard is armed anew when the device says that it is due at the
/// wrong moment. Each try asks again where the count began.
const TRIES: usize = 2;

/// The change engine's session with the device.
#[async_trait]
pub trait Console: Send {
    /// Runs a command that reads, and gives back what the device printed. A
    /// device that refuses it is an error, as a lost session is.
    async fn read(&mut self, command: &str) -> Result<String, String>;
    /// Sends a line that changes the device.
    async fn send(&mut self, line: &str) -> Result<(), String>;
}

/// The name of the guard of a change: [`PREFIX`] and the change's id, with the
/// stage of a change that arms two (1 or 2).
pub fn name(id: &str, stage: Option<u8>) -> Result<String, String> {
    let name = match stage {
        None => format!("{PREFIX}{id}"),
        Some(stage) => format!("{PREFIX}{id}-{stage}"),
    };
    check_name(&name)?;
    Ok(name)
}

/// The patterns that find a leftover, and the line of one in a configuration,
/// look for exactly this form: an entry under another name would be found by
/// nobody.
fn check_name(name: &str) -> Result<(), String> {
    let id = name.strip_prefix(PREFIX).unwrap_or_default();
    let id = ["-1", "-2"]
        .iter()
        .find_map(|stage| id.strip_suffix(stage))
        .unwrap_or(id);
    let of_an_id = |ch: char| ch.is_ascii_lowercase() || ('2'..='7').contains(&ch);
    if id.len() == 16 && id.chars().all(of_an_id) {
        Ok(())
    } else {
        Err(format!("`{name}` is not the name of a guard"))
    }
}

/// The interval for an entry that is sent at `now` and runs no sooner than
/// `delay` seconds after it is there, on a timer that began to count at `start`:
/// the one whose next multiple is the nearest of those that leave `margin`
/// seconds for the line to arrive and the delay after that. Of those that come
/// at the same moment it is the shortest, because after a restart the device
/// waits one interval.
///
/// The multiple is counted from `now` and not from when the line should have
/// arrived: with one in between, a line that is quicker than that would be run
/// at once.
///
/// `None` when no interval up to [`MOST`] times the delay does it, and when
/// `start` is after `now`: then the two do not belong together.
pub fn interval(start: i64, now: i64, margin: u32, delay: u32) -> Option<u32> {
    let since = now.checked_sub(start).filter(|since| *since >= 0)?;
    let least = delay.max(1).saturating_add(margin);
    (least..=delay.saturating_mul(MOST))
        .filter_map(|interval| {
            let every = i64::from(interval);
            let ahead = every - since % every;
            (ahead >= i64::from(least)).then_some((ahead, interval))
        })
        .min()
        .map(|(_, interval)| interval)
}

/// A guard the device has said is armed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Armed {
    pub name: String,
    /// What the entry was given as its interval, in seconds.
    pub interval_s: u32,
    /// How long after the reading of `clock` it is due. At least the delay that
    /// was asked for, less the few seconds it took to arm.
    pub due_in_s: u32,
    /// The device's clock in that reading, which later readings are held
    /// against.
    pub clock: DeviceInstant,
    pub due: DeviceInstant,
    /// What was sent to arm it.
    pub lines: Vec<String>,
}

/// Why a guard is not armed.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{why}")]
pub struct NotArmed {
    pub why: String,
    /// An entry may still be on the device: it was there before, or what was
    /// sent could not be read back as gone. Its name is the guard's, so a
    /// reading of what was left behind finds it.
    pub left: bool,
}

/// How a guard was taken away. The device has shown that it is gone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Ended {
    /// The entry was there when it was to be removed. One that was not has run,
    /// or somebody removed it.
    pub was_there: bool,
    /// The device has the mark the revert leaves when it ran. `None`: that
    /// could not be read. A device forgets marks, so `false` alone proves
    /// nothing.
    pub marked: Option<bool>,
}

/// The guard of a platform.
#[derive(Clone, Copy)]
pub struct Guard<'p> {
    platform: &'p Platform,
    spec: &'p RadioGuard,
}

/// What became of one try.
enum Failed {
    /// It was armed and is due at the wrong moment.
    Mistimed(String),
    Other(String),
}

impl<'p> Guard<'p> {
    /// `None` when the platform has no such revert.
    pub fn of(platform: &'p Platform) -> Option<Guard<'p>> {
        let spec = platform.profile.radio.guard.as_ref()?;
        Some(Guard { platform, spec })
    }

    pub fn spec(&self) -> &'p RadioGuard {
        self.spec
    }

    /// The lines that arm a guard which runs `undo`, in this order, every
    /// `interval_s` seconds until it has run. Without `undo` it removes itself,
    /// leaves its mark and does nothing else.
    ///
    /// On a device that counts from its start the interval is known only when
    /// it is armed ([`Guard::arm`]). Before that, for a person to look at, the
    /// wanted delay stands in its place: nothing else in the lines depends on
    /// it.
    pub fn arm_lines(
        &self,
        name: &str,
        interval_s: u32,
        undo: &[String],
    ) -> Result<Vec<String>, String> {
        check_name(name)?;
        let mut body = Vec::new();
        for line in &self.spec.body {
            if line.trim() == "{rollback}" {
                for line in undo {
                    body.push(self.checked(line, "undo")?);
                }
            } else {
                let line = with(line, &[("name", name)])?;
                body.push(self.checked(&line, "revert")?);
            }
        }
        self.entry_lines(name, interval_s, &as_body(self.spec, &body))
    }

    /// The lines that add the entry which only shows when it would run.
    fn probe_lines(&self, name: &str) -> Result<Vec<String>, String> {
        self.entry_lines(name, self.spec.probe_s.unwrap_or_default(), "")
    }

    fn entry_lines(&self, name: &str, interval_s: u32, body: &str) -> Result<Vec<String>, String> {
        check_name(name)?;
        if interval_s == 0 {
            return Err("a revert that is due at once protects nothing".into());
        }
        let delay = with(&self.spec.delay, &[("seconds", &interval_s.to_string())])?;
        self.spec
            .arm
            .iter()
            .map(|line| {
                let line = with(line, &[("name", name), ("delay", &delay), ("body", body)])?;
                self.change(line)
            })
            .collect()
    }

    /// The lines that remove a guard, whether or not it is there.
    pub fn disarm_lines(&self, name: &str) -> Result<Vec<String>, String> {
        check_name(name)?;
        let line = |line: &String| self.change(with(line, &[("name", name)])?);
        self.spec.disarm.iter().map(line).collect()
    }

    /// Prints the device's clock.
    pub fn clock_command(&self) -> Result<String, String> {
        self.reads(self.spec.clock.command.clone())
    }

    /// Prints the entry of one guard.
    pub fn check_command(&self, name: &str) -> Result<String, String> {
        check_name(name)?;
        self.reads(with(&self.spec.check, &[("name", name)])?)
    }

    /// Shows whether a guard has run.
    pub fn mark_command(&self, name: &str) -> Result<String, String> {
        check_name(name)?;
        self.reads(with(&self.spec.mark_read.command, &[("name", name)])?)
    }

    /// Prints every guard the device has.
    pub fn leftover_command(&self) -> Result<String, String> {
        self.reads(self.spec.leftover.command.clone())
    }

    /// A line the device will run by itself: one line, and nothing that is
    /// worse than a change. It stands between quotes in the line that is sent,
    /// where the policy does not look.
    fn checked(&self, line: &str, what: &str) -> Result<String, String> {
        let line = line.trim();
        if line.is_empty() || line.chars().any(char::is_control) {
            return Err(format!(
                "a line of the {what} is empty or is more than one line: {line:?}"
            ));
        }
        let verdict = self.platform.policy.classify(line);
        if verdict.class > CommandClass::Change {
            return Err(format!("no revert may hold it: {}", verdict.reason));
        }
        Ok(line.to_string())
    }

    fn change(&self, line: String) -> Result<String, String> {
        self.as_one(line, CommandClass::Change)
    }

    fn reads(&self, command: String) -> Result<String, String> {
        self.as_one(command, CommandClass::ReadOnly)
    }

    fn as_one(&self, line: String, class: CommandClass) -> Result<String, String> {
        sendable(self.platform, line.trim(), class)
    }

    /// The device's clock, in its answer to [`Guard::clock_command`].
    pub fn read_clock(&self, answer: &str) -> Result<DeviceInstant, String> {
        let answer = answer.trim();
        let unread = |why: String| format!("the device's time could not be read: {why}");
        if let Some(error) = self.platform.find_error(answer, false) {
            return Err(unread(format!("it answered {}", quoted(error))));
        }
        let clock = &self.spec.clock;
        let mut parts = Vec::with_capacity(clock.fields.len());
        for (field, pattern) in &clock.fields {
            let part = first_group(pattern, answer)
                .ok_or_else(|| unread(format!("its answer has no {field}")))?;
            parts.push((field.as_str(), part));
        }
        let text = with(&clock.instant, &parts)?;
        instant::read(&text, &clock.formats, None).ok_or_else(|| {
            unread(format!(
                "{} is in none of the forms the device type declares",
                quoted(&text)
            ))
        })
    }

    /// The entry of a guard, in the device's answer to
    /// [`Guard::check_command`]; `None` when the device says that there is
    /// none. `now` is its clock, read just before.
    ///
    /// Only an answer that shows nothing, or other entries, says that there is
    /// none: this is what ends the watch over a guard, and a refusal nobody
    /// has declared must not.
    pub fn read_entry(
        &self,
        name: &str,
        answer: &str,
        now: &DeviceInstant,
    ) -> Result<Option<GuardEntry>, String> {
        let entries = self.entries(answer)?;
        let Some((_, text)) = entries.into_iter().find(|(found, _)| *found == name) else {
            return Ok(None);
        };
        let armed = &self.spec.armed;
        if groups(&armed.run_count, text).len() > 1 {
            return Err(format!("the device has two entries named {name}"));
        }
        let entry = self.entry(name, text, Some(now));
        match first_group(&armed.next_run, text) {
            Some(printed) if entry.next_run.is_none() => Err(format!(
                "when {name} runs next could not be read: {} is in none of the forms the device type declares",
                quoted(printed)
            )),
            _ => Ok(Some(entry)),
        }
    }

    /// Every guard the device has, each once, in its answer to
    /// [`Guard::leftover_command`]. A next run that cannot be read is left out
    /// and the entry is not: that it is there is what matters.
    pub fn read_leftovers(
        &self,
        answer: &str,
        now: Option<&DeviceInstant>,
    ) -> Result<Vec<GuardEntry>, String> {
        let entries = self.entries(answer)?;
        Ok(entries
            .into_iter()
            .map(|(name, text)| self.entry(name, text, now))
            .collect())
    }

    fn entry(&self, name: &str, text: &str, now: Option<&DeviceInstant>) -> GuardEntry {
        let armed = &self.spec.armed;
        GuardEntry {
            name: name.to_string(),
            run_count: first_group(&armed.run_count, text).and_then(|count| count.parse().ok()),
            next_run: first_group(&armed.next_run, text)
                .and_then(|next| instant::read(next, &armed.formats, now)),
        }
    }

    /// The names of the guards in a listing, each with the text from there to
    /// the next one's. An entry says its name again in what it runs.
    fn entries<'t>(&self, answer: &'t str) -> Result<Vec<(&'t str, &'t str)>, String> {
        if let Some(error) = self.platform.find_error(answer, false) {
            return Err(format!(
                "the device's entries could not be read: it answered {}",
                quoted(error)
            ));
        }
        let pattern = Regex::new(&self.spec.leftover.name).map_err(|err| err.to_string())?;
        let mut starts: Vec<(usize, &str)> = Vec::new();
        for found in pattern.captures_iter(answer).filter_map(|all| all.get(1)) {
            if starts.iter().all(|(_, name)| *name != found.as_str()) {
                starts.push((found.start(), found.as_str()));
            }
        }
        if starts.is_empty()
            && let Some(line) = parse::kv_other_text(answer)
            // Somebody else's entries: a listing all the same.
            && first_group(&self.spec.armed.next_run, answer).is_none()
        {
            return Err(format!(
                "the device's entries could not be read: it answered {}",
                quoted(line)
            ));
        }
        let ends = starts
            .iter()
            .skip(1)
            .map(|(start, _)| *start)
            .chain([answer.len()]);
        Ok(starts
            .iter()
            .zip(ends)
            .map(|((start, name), end)| (*name, &answer[*start..end]))
            .collect())
    }

    /// Whether the revert ran, in the device's answer to
    /// [`Guard::mark_command`]. An answer that is an error is no answer.
    pub fn read_mark(&self, name: &str, answer: &str) -> Result<bool, String> {
        let unread = |line: &str| {
            format!(
                "whether {name} ran could not be read: the device answered {}",
                quoted(line)
            )
        };
        if let Some(error) = self.platform.find_error(answer, false) {
            return Err(unread(error));
        }
        let mark = with(&self.spec.mark_read.present, &[("name", name)])?;
        let command = with(&self.spec.mark_read.command, &[("name", name)])?;
        // The command can hold the text it looks for.
        let mut lines = answer.lines().filter(|line| !line.contains(&command));
        if lines.any(|line| line.contains(&mark)) {
            return Ok(true);
        }
        // Asked for one mark, a device that has none prints nothing.
        match parse::kv_other_text(answer) {
            Some(line) if command != self.spec.mark_read.command => Err(unread(line)),
            _ => Ok(false),
        }
    }

    /// How many seconds from `now` an entry runs that is repeated every
    /// `interval_s`. An error when the device gives no next run, and when that
    /// cannot be one: an entry is never due further ahead than its interval. One
    /// that is overdue goes on printing the moment it should have run, and
    /// where that is printed without its date it reads as tomorrow's.
    pub fn due_in(
        &self,
        entry: &GuardEntry,
        now: &DeviceInstant,
        interval_s: u32,
    ) -> Result<u32, String> {
        let name = &entry.name;
        let next = entry
            .next_run
            .as_ref()
            .ok_or_else(|| format!("the device gives no next run for {name}"))?;
        let ahead = next.seconds.saturating_sub(now.seconds);
        let most = i64::from(interval_s) + i64::from(self.spec.tolerance_s);
        match u32::try_from(ahead) {
            Ok(seconds) if ahead <= most => Ok(seconds),
            _ => Err(format!(
                "{name} is overdue, or the device's clock was set while it was armed: its next run is {} and the clock says {}",
                quoted(&next.text),
                quoted(&now.text)
            )),
        }
    }

    /// Arms a guard that runs `undo` no sooner than `delay_s` from now, and
    /// reads back that it is armed.
    ///
    /// Where the device counts from its start the guard is due up to [`MOST`]
    /// times the delay ahead ([`Armed::due_in_s`]). When this fails, nothing
    /// that was sent is on the device any more, or [`NotArmed::left`] says that
    /// it may be. Nothing else may be sent before it has succeeded.
    pub async fn arm(
        &self,
        console: &mut dyn Console,
        name: &str,
        delay_s: u32,
        undo: &[String],
    ) -> Result<Armed, NotArmed> {
        let nothing = |why: String| NotArmed { why, left: false };
        let from_start = self.spec.counts_from == CountsFrom::DeviceStart;
        // What can be refused without the device is refused before anything is
        // sent to it, for the longest line there can be.
        let longest = if from_start {
            delay_s.saturating_mul(MOST)
        } else {
            delay_s
        };
        self.arm_lines(name, longest, undo).map_err(nothing)?;
        self.disarm_lines(name).map_err(nothing)?;
        if from_start {
            self.probe_lines(name).map_err(nothing)?;
        }
        if let (_, Some(_)) = self.look(console, name).await.map_err(nothing)? {
            return Err(NotArmed {
                why: format!("the device has an entry named {name} already"),
                left: true,
            });
        }

        let mut margin = ARMING_S;
        let mut tries = TRIES;
        loop {
            tries -= 1;
            let outcome = if from_start {
                self.arm_from_start(console, name, delay_s, undo, &mut margin)
                    .await
            } else {
                self.arm_from_now(console, name, delay_s, undo).await
            };
            let failed = match outcome {
                Ok(armed) => return Ok(armed),
                Err(failed) => failed,
            };
            let gone = self.take_away(console, name).await;
            let (why, again) = match failed {
                Failed::Mistimed(why) => (why, tries > 0),
                Failed::Other(why) => (why, false),
            };
            if let Err(left) = gone {
                return Err(NotArmed {
                    why: format!("{why}; {left}"),
                    left: true,
                });
            }
            if !again {
                return Err(nothing(why));
            }
        }
    }

    async fn arm_from_now(
        &self,
        console: &mut dyn Console,
        name: &str,
        delay_s: u32,
        undo: &[String],
    ) -> Result<Armed, Failed> {
        let armed = self.send_and_look(console, name, delay_s, undo).await?;
        if armed.due_in_s.abs_diff(delay_s) > self.spec.tolerance_s {
            return Err(Failed::Other(format!(
                "{name} is due in {} s and not in {delay_s} s",
                armed.due_in_s
            )));
        }
        Ok(armed)
    }

    async fn arm_from_start(
        &self,
        console: &mut dyn Console,
        name: &str,
        delay_s: u32,
        undo: &[String],
        margin: &mut u32,
    ) -> Result<Armed, Failed> {
        for line in self.probe_lines(name).map_err(Failed::Other)? {
            console.send(&line).await.map_err(Failed::Other)?;
        }
        let (now, probe) = self.look(console, name).await.map_err(Failed::Other)?;
        let next = probe.and_then(|probe| probe.next_run).ok_or_else(|| {
            Failed::Other("the device does not say when an entry would run".into())
        })?;
        self.take_away(console, name).await.map_err(Failed::Other)?;

        let start = next.seconds - i64::from(self.spec.probe_s.unwrap_or_default());
        let interval_s = interval(start, now.seconds, *margin, delay_s).ok_or_else(|| {
            Failed::Other(if start > now.seconds {
                format!(
                    "the device's timer would have begun to count after now: an entry is next due {} and the clock says {}",
                    quoted(&next.text),
                    quoted(&now.text)
                )
            } else {
                format!("{delay_s} s are too short for a revert on this device, which takes up to {margin} s to arm one")
            })
        })?;
        let armed = self.send_and_look(console, name, interval_s, undo).await?;
        // A device that takes long over its lines gets the time it needs.
        let took = armed.clock.seconds.saturating_sub(now.seconds);
        *margin = u32::try_from(took)
            .unwrap_or_default()
            .saturating_mul(2)
            .clamp(ARMING_S, delay_s.max(ARMING_S));
        if armed.due_in_s < delay_s.saturating_sub(ARMING_S) {
            return Err(Failed::Mistimed(format!(
                "{name} is due in {} s, and {delay_s} s are needed",
                armed.due_in_s
            )));
        }
        Ok(armed)
    }

    /// Sends the entry, and reads what the device has made of it.
    async fn send_and_look(
        &self,
        console: &mut dyn Console,
        name: &str,
        interval_s: u32,
        undo: &[String],
    ) -> Result<Armed, Failed> {
        let lines = self
            .arm_lines(name, interval_s, undo)
            .map_err(Failed::Other)?;
        for line in &lines {
            console.send(line).await.map_err(Failed::Other)?;
        }
        let (clock, entry) = self.look(console, name).await.map_err(Failed::Other)?;
        let entry = entry.ok_or_else(|| {
            Failed::Other(format!(
                "{name} is not on the device after it was armed: it was not taken, or it ran at once"
            ))
        })?;
        if entry.run_count != Some(0) {
            return Err(Failed::Other(match entry.run_count {
                Some(_) => format!("{name} has run already"),
                None => format!("the device does not say whether {name} has run"),
            }));
        }
        let due_in_s = self
            .due_in(&entry, &clock, interval_s)
            .map_err(Failed::Mistimed)?;
        Ok(Armed {
            name: name.to_string(),
            interval_s,
            due_in_s,
            clock,
            due: entry.next_run.unwrap_or_else(|| DeviceInstant {
                text: String::new(),
                seconds: 0,
            }),
            lines,
        })
    }

    /// The device's clock, and then the guard's entry. In this order an entry
    /// that prints no date is never behind the clock it is read with, unless it
    /// is overdue.
    pub async fn look(
        &self,
        console: &mut dyn Console,
        name: &str,
    ) -> Result<(DeviceInstant, Option<GuardEntry>), String> {
        let now = self.read_clock(&console.read(&self.clock_command()?).await?)?;
        let answer = console.read(&self.check_command(name)?).await?;
        let entry = self.read_entry(name, &answer, &now)?;
        Ok((now, entry))
    }

    /// Takes a guard away: looks whether it is there, removes it, and reads
    /// that it is gone. An error means that it may still be there.
    ///
    /// Whether it ran is read last, so that one that ran between the look and
    /// the removal is not taken for one that was removed in time.
    pub async fn disarm(&self, console: &mut dyn Console, name: &str) -> Result<Ended, String> {
        let (_, entry) = self.look(console, name).await?;
        let was_there = entry.is_some();
        if was_there {
            self.take_away(console, name).await?;
        }
        let mark = match console.read(&self.mark_command(name)?).await {
            Ok(answer) => self.read_mark(name, &answer),
            Err(error) => Err(error),
        };
        Ok(Ended {
            was_there,
            marked: mark.ok(),
        })
    }

    /// Removes an entry and reads that it is gone. A removal the device refused
    /// is no answer: what the reading shows is.
    async fn take_away(&self, console: &mut dyn Console, name: &str) -> Result<(), String> {
        let mut refused = None;
        for line in self.disarm_lines(name)? {
            if let Err(error) = console.send(&line).await {
                refused.get_or_insert(error);
            }
        }
        let still = match self.look(console, name).await {
            Ok((_, None)) => return Ok(()),
            Ok((_, Some(_))) => "is still on the device".to_string(),
            Err(error) => format!("could not be read as gone: {error}"),
        };
        Err(match refused {
            Some(error) => format!("{name} {still} (removing it: {error})"),
            None => format!("{name} {still}"),
        })
    }

    /// Every guard on the device, whoever armed it.
    pub async fn leftovers(&self, console: &mut dyn Console) -> Result<Vec<GuardEntry>, String> {
        let now = match console.read(&self.clock_command()?).await {
            Ok(answer) => self.read_clock(&answer).ok(),
            Err(_) => None,
        };
        let answer = console.read(&self.leftover_command()?).await?;
        self.read_leftovers(&answer, now.as_ref())
    }
}

/// The lines of a revert as they stand in the line that arms it.
pub(crate) fn as_body(spec: &RadioGuard, lines: &[String]) -> String {
    spec.escape
        .iter()
        .fold(lines.join(&spec.join), |body, (from, to)| {
            body.replace(from.as_str(), to)
        })
}

/// A line as it may be sent: of the class its use needs, and typed by the
/// console of this platform as it stands.
pub(crate) fn sendable(
    platform: &Platform,
    line: &str,
    class: CommandClass,
) -> Result<String, String> {
    let verdict = platform.policy.classify(line);
    if verdict.class != class {
        let what = match class {
            CommandClass::ReadOnly => "it is sent as a read",
            CommandClass::Disruptive => "it is sent as a survey",
            _ => "it is sent as a change",
        };
        return Err(format!("{what}, and {}", verdict.reason));
    }
    platform
        .keys_for(line, false)
        .map_err(|problem| problem.sentence("this device"))?;
    Ok(line.to_string())
}

/// A template with its names filled in, every one of them.
fn with(template: &str, values: &[(&str, &str)]) -> Result<String, String> {
    filled_in(template, |name| {
        values
            .iter()
            .find(|(given, _)| *given == name)
            .map(|(_, value)| value.to_string())
    })
}

fn groups<'t>(pattern: &str, text: &'t str) -> Vec<&'t str> {
    let Ok(pattern) = Regex::new(pattern) else {
        return Vec::new();
    };
    pattern
        .captures_iter(text)
        .filter_map(|all| all.get(1).or_else(|| all.get(0)))
        .map(|found| found.as_str().trim())
        .collect()
}

fn first_group<'t>(pattern: &str, text: &'t str) -> Option<&'t str> {
    groups(pattern, text)
        .into_iter()
        .next()
        .filter(|found| !found.is_empty())
}

/// What a device printed, for a sentence: at most so much of it.
fn quoted(text: &str) -> String {
    const MOST_SHOWN: usize = 120;
    let text = text.trim();
    match text.char_indices().nth(MOST_SHOWN) {
        Some((end, _)) => format!("`{}…`", &text[..end]),
        None => format!("`{text}`"),
    }
}

#[cfg(test)]
mod tests;
