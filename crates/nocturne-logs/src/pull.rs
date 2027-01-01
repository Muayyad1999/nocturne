//! `logs.pull`: reading a device's own log buffer.
//!
//! Most of a campus will never send syslog — nobody configured it, the
//! device predates the policy, it is behind a firewall that drops UDP 514.
//! For those devices the log screen would be empty, which reads as "nothing
//! happened here" when it means "nobody is listening". So the buffer the
//! device keeps for itself is read over the ordinary read-only CLI path and
//! stored like any other line, marked `via: pull`.
//!
//! Two things are deliberately different from a received line:
//!
//! * **The timestamp is the device's own.** A buffer is history; stamping it
//!   all at the moment of the pull would put a week of events in one second
//!   of the histogram. When the device wrote a date and a time it is used
//!   (`ts_source: device`); when it wrote an uptime, or nothing, the time of
//!   the pull is used and `ts_source` says `received`. A RouterOS router is
//!   asked for its clock in the same session, so its times are read by its
//!   own day and time zone. An IOS buffer, and a router whose clock could
//!   not be read, are read in this machine's time zone, which is a guess.
//! * **Rules do not run over it.** A pulled line is old news, and a signal
//!   means "act on this now" — backing a switch up because its buffer still
//!   remembers a change from last Tuesday is not what the configuration
//!   feature is being told.

use std::collections::HashSet;
use std::net::SocketAddr;

use chrono::{Datelike, Local, NaiveDate, NaiveDateTime, TimeZone};
use nocturne_app::util::now_ms;
use nocturne_app::{App, AppError, AppResult, connect, inventory};
use nocturne_drivers::hier::Syntax;
use nocturne_netprobe::syslog::{self, SyslogMessage};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::db::{self, Prepared};
use crate::routeros::{self, Clock};
use crate::settings::LogsSettings;
use crate::state::LogsState;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Pulled {
    pub device_id: String,
    pub command: String,
    /// Lines the buffer held that look like log lines.
    pub read: usize,
    pub stored: usize,
    /// Lines already stored from an earlier pull.
    pub duplicates: usize,
    /// Lines with something in them that could not be read as log lines.
    /// When *nothing* could be read the pull is an error instead.
    pub unread: usize,
    /// Lines older than log lines are kept (`retention_days`). They are not
    /// stored: they would be gone within the hour, and news again at the
    /// next pull.
    pub too_old: usize,
    /// Lines whose time came from the device rather than from the pull.
    pub dated_by_device: usize,
    pub oldest_at: Option<i64>,
    pub newest_at: Option<i64>,
    pub note: String,
}

/// The command that prints the log buffer of a platform.
fn command_for(platform: &nocturne_drivers::profile::Platform) -> AppResult<&'static str> {
    match platform.profile.config.syntax {
        Syntax::Ios => Ok("show logging"),
        Syntax::Routeros => Ok(ROUTEROS_LOG),
        _ => Err(AppError::new(
            "unsupported",
            format!(
                "Nocturne does not know how to read the log buffer of a {} device ({}); \
                 point it at this Nocturne instance with `logs.device_setup` instead",
                platform.profile.name, platform.profile.id
            ),
        )),
    }
}

const ROUTEROS_LOG: &str = "/log print without-paging";

/// One line out of a buffer, ready to be stored.
struct Line {
    message: SyslogMessage,
    /// When the device wrote it; `None` when it does not say.
    at: Option<i64>,
    /// What tells this line from another one in the next pull as well.
    fingerprint: i64,
}

/// The log lines of a buffer dump, and how many lines of it were something
/// else that nobody expected there.
fn lines_of(
    command: &str,
    output: &str,
    clock: Option<&Clock>,
    source: SocketAddr,
    now: i64,
) -> (Vec<Line>, usize) {
    if command == ROUTEROS_LOG {
        let buffer = routeros::read_buffer(output, clock, now);
        let lines = buffer
            .lines
            .into_iter()
            .map(|line| {
                let mut message = syslog::parse(line.content.as_bytes(), source);
                message.timestamp = Some(line.stamp);
                message.raw = line.raw;
                Line {
                    message,
                    at: line.at,
                    fingerprint: db::fingerprint(&line.key),
                }
            })
            .collect();
        return (lines, buffer.unread);
    }
    let found = buffer_lines(output);
    // `show logging` prints its counters whatever the buffer holds. Output
    // with no log line in it that does not even look like that page was not
    // understood, which is another thing than an empty buffer.
    let known = !found.is_empty() || output.to_ascii_lowercase().contains("logging");
    let known = known || output.contains("Log Buffer (");
    let unread = if known {
        0
    } else {
        output
            .lines()
            .filter(|line| !line.trim().is_empty())
            .count()
    };
    let lines = found
        .iter()
        .map(|line| {
            let message = syslog::parse(line.as_bytes(), source);
            Line {
                at: message
                    .timestamp
                    .as_deref()
                    .and_then(|timestamp| device_time(timestamp, now)),
                fingerprint: db::fingerprint(&message.raw),
                message,
            }
        })
        .collect();
    (lines, unread)
}

/// The lines of `show logging` that are log lines: it prints a page of
/// counters first, then `Log Buffer (…):` and the lines.
pub fn buffer_lines(output: &str) -> Vec<String> {
    let mut lines = Vec::new();
    let mut in_buffer = false;
    for raw in output.lines() {
        let line = raw.trim_end();
        if line.trim().is_empty() {
            continue;
        }
        if line.contains("Log Buffer (") {
            in_buffer = true;
            continue;
        }
        if in_buffer || has_mnemonic(line) {
            lines.push(line.trim_start().to_string());
        }
    }
    lines
}

fn has_mnemonic(line: &str) -> bool {
    let bytes = line.as_bytes();
    bytes.iter().enumerate().any(|(index, byte)| {
        *byte == b'%'
            && line[index + 1..]
                .split(':')
                .next()
                .is_some_and(|tag| tag.len() < 64 && tag.matches('-').count() >= 2)
    })
}

/// Months as every platform in reach spells them.
const MONTHS: [&str; 12] = [
    "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec",
];

/// A device's own timestamp as milliseconds since the epoch.
///
/// Year-less forms (which is most of them) are read as the most recent
/// matching date: a line stamped `Dec 31` seen on `Jan 2` belongs to last
/// year. The time zone is this machine's, because the line does not say and
/// a NOC's devices and its workstation are normally in the same one.
/// A lone `00:02:11` is no date: with `service timestamps log uptime` IOS
/// means two minutes after the device booted. A timestamp that cannot be
/// read leaves the entry stamped with the time of the pull. (RouterOS
/// writes its times differently and has its own reader, `routeros`.)
pub fn device_time(timestamp: &str, now: i64) -> Option<i64> {
    let text = timestamp.trim().trim_start_matches(['*', '.']).trim();
    if text.is_empty() {
        return None;
    }
    if text.as_bytes().first().is_some_and(u8::is_ascii_digit) && text.len() >= 10 {
        if let Ok(fixed) = chrono::DateTime::parse_from_rfc3339(text) {
            return Some(fixed.timestamp_millis());
        }
        for format in ["%Y-%m-%d %H:%M:%S%.f", "%Y-%m-%dT%H:%M:%S%.f"] {
            if let Ok(naive) = NaiveDateTime::parse_from_str(text, format) {
                return local(naive);
            }
        }
    }
    let mut month = None;
    let mut day = None;
    let mut year = None;
    let mut time = None;
    for token in text.split([' ', '\t', '/']).filter(|part| !part.is_empty()) {
        let lowered = token.to_ascii_lowercase();
        if month.is_none()
            && lowered.len() >= 3
            && let Some(index) = MONTHS.iter().position(|name| lowered.starts_with(name))
        {
            month = Some(index as u32 + 1);
            continue;
        }
        if token.contains(':') && token.matches(':').count() == 2 {
            time = Some(token);
            continue;
        }
        if let Ok(number) = token.parse::<u32>() {
            match number {
                1_900..=2_200 => year = Some(number as i32),
                1..=31 if day.is_none() => day = Some(number),
                _ => {}
            }
        }
    }
    let time = time?;
    let (hour, minute, second, nanos) = {
        let mut parts = time.split(':');
        let hour: u32 = parts.next()?.parse().ok()?;
        let minute: u32 = parts.next()?.parse().ok()?;
        let rest = parts.next()?;
        let (second, fraction) = match rest.split_once('.') {
            Some((second, fraction)) => (second, fraction),
            None => (rest, ""),
        };
        let second: u32 = second.parse().ok()?;
        let nanos: u32 = fraction
            .chars()
            .filter(char::is_ascii_digit)
            .chain(std::iter::repeat('0'))
            .take(9)
            .collect::<String>()
            .parse()
            .unwrap_or(0);
        (hour, minute, second, nanos)
    };
    let reference = Local.timestamp_millis_opt(now).single()?.naive_local();
    let (month, day) = match (month, day) {
        (Some(month), Some(day)) => (month, day),
        _ => return None,
    };
    let build = |year: i32| -> Option<i64> {
        let date = NaiveDate::from_ymd_opt(year, month, day)?;
        local(date.and_hms_nano_opt(hour, minute, second, nanos)?)
    };
    match year {
        Some(year) => build(year),
        None => {
            let candidate = build(reference.year())?;
            // A date in the future means the year rolled over since.
            if candidate > now + 86_400_000 {
                build(reference.year() - 1)
            } else {
                Some(candidate)
            }
        }
    }
}

fn local(naive: NaiveDateTime) -> Option<i64> {
    Local
        .from_local_datetime(&naive)
        .earliest()
        .map(|moment| moment.timestamp_millis())
}

/// Read a device's log buffer and store what is not already there.
pub async fn pull(app: &App, device_reference: &str) -> AppResult<Pulled> {
    let device = inventory::find(app, device_reference)?;
    let mut cli = connect::cli(app, &device.id, connect::CliOptions::default()).await?;
    let command = match command_for(&cli.platform) {
        Ok(command) => command,
        Err(err) => {
            cli.close().await;
            return Err(err);
        }
    };
    let output = cli.read(command).await;
    // After the log and not before it: no line can then be younger than the
    // clock. A router that will not say what time it is has still handed
    // over its log, so this failing costs the time zone and not the pull.
    let clock = match &output {
        Ok(output) if command == ROUTEROS_LOG && output.error.is_none() => {
            Some(match cli.read(routeros::CLOCK_COMMAND).await {
                Ok(output) => match output.error {
                    None => Clock::read(&output.output)
                        .ok_or_else(|| "its answer was not understood".to_string()),
                    Some(error) => Err(error),
                },
                Err(err) => Err(err.message),
            })
        }
        _ => None,
    };
    cli.close().await;
    let output = output?;
    if let Some(error) = &output.error {
        return Err(AppError::new(
            "device_error",
            format!("`{command}` was refused by {}: {error}", device.name),
        ));
    }
    store(app, &device.id, command, &output.output, clock)
}

/// Store the lines of a buffer dump. Separate from the session so the
/// parsing and de-duplication can be tested against recorded output.
///
/// `clock` is what the device said the time was, or why it could not be
/// asked; `None` for a device that is not asked.
pub fn store(
    app: &App,
    device_id: &str,
    command: &str,
    output: &str,
    clock: Option<Result<Clock, String>>,
) -> AppResult<Pulled> {
    let state = app.state::<LogsState>();
    let now = now_ms();
    let index = crate::attribute::refresh(app, now, 30_000)?;
    let device = inventory::get(app, device_id)?;
    let source = device
        .address
        .trim()
        .parse::<std::net::IpAddr>()
        .map(|ip| SocketAddr::new(ip, 0))
        .unwrap_or_else(|_| "0.0.0.0:0".parse().expect("a valid socket address"));

    let (lines, unread) = lines_of(
        command,
        output,
        clock.as_ref().and_then(|clock| clock.as_ref().ok()),
        source,
        now,
    );
    if lines.is_empty() && unread > 0 {
        // Never "the buffer is empty": something was in it.
        app.audit(
            "logs.pull",
            Some(device_id),
            format!("Could not read the log of `{}`", device.name),
            json!({"command": command, "read": 0, "unread": unread}),
        );
        return Err(AppError::new(
            "device_error",
            format!(
                "`{command}` on {} printed {unread} lines and none of them could be read as a log line; nothing was stored",
                device.name
            ),
        ));
    }
    let printed = lines.iter().map(|line| line.fingerprint).collect();
    let one_at_a_time = state.pulling.lock();
    let known = db::known_of(app.store(), device_id, &printed)?;
    let read = lines.len();
    let mut batch: Vec<Prepared> = Vec::new();
    let mut duplicates = 0;
    let mut dated_by_device = 0;
    let mut too_old = 0;
    let kept_days = LogsSettings::load(app).retention_days;
    let kept_from = (kept_days > 0).then(|| now - i64::from(kept_days) * 86_400_000);
    // A device whose clock is behind writes an old date on a new line.
    let behind = match &clock {
        Some(Ok(clock)) => (-clock.ahead_ms(now)).max(0),
        _ => 0,
    };
    let mut seen = HashSet::new();
    for line in lines {
        if known.contains(&line.fingerprint) || !seen.insert(line.fingerprint) {
            duplicates += 1;
            continue;
        }
        let mut dated = line.at;
        // Only where the device was asked for its clock can an old line be
        // told from a line with a wrong date.
        if clock.is_some()
            && let (Some(at), Some(kept_from)) = (dated, kept_from)
            && at < kept_from
        {
            if at + behind < kept_from {
                too_old += 1;
                continue;
            }
            dated = None;
        }
        let mut prepared =
            crate::ingest::prepare(&state, &index, &line.message, now, "pull", Some(device_id));
        prepared.fp = line.fingerprint;
        if let Some(at) = dated {
            prepared.entry.ts = at;
            dated_by_device += 1;
        }
        if let Some(body) = prepared
            .entry
            .body
            .as_mut()
            .and_then(|body| body.as_object_mut())
        {
            body.insert(
                "ts_source".into(),
                json!(if dated.is_some() {
                    "device"
                } else {
                    "received"
                }),
            );
        }
        batch.push(prepared);
    }
    // Oldest first, so the ids of a buffer keep the order it was written in.
    batch.sort_by_key(|item| item.entry.ts);
    let stored = db::insert_batch(app.store(), &mut batch)?.stored;
    drop(one_at_a_time);
    state.syslog.counters.stored(stored as u64);
    crate::tail::offer(app, &batch);
    // Lines a device kept and never sent are lines a log platform has not
    // seen either. They say `via: pull` and carry the device's own time.
    crate::forward::offer(app, &index, batch.iter().map(|item| &item.entry));
    let mut note = notes(command, read, unread, clock.as_ref(), now);
    if too_old > 0 {
        let lines = match too_old {
            1 => "1 line is".to_string(),
            _ => format!("{too_old} lines are"),
        };
        if !note.is_empty() {
            note.push(' ');
        }
        note.push_str(&format!(
            "{lines} older than the {kept_days} days that log lines are kept, and not stored."
        ));
    }
    app.audit(
        "logs.pull",
        Some(device_id),
        format!("Read {stored} log lines from `{}`", device.name),
        json!({"command": command, "read": read, "duplicates": duplicates, "unread": unread, "too_old": too_old}),
    );
    Ok(Pulled {
        device_id: device_id.to_string(),
        command: command.to_string(),
        read,
        stored,
        duplicates,
        unread,
        too_old,
        dated_by_device,
        oldest_at: batch.first().map(|item| item.entry.ts),
        newest_at: batch.last().map(|item| item.entry.ts),
        note,
    })
}

/// How far a device's clock may be off before the answer says so.
const CLOCK_TOLERANCE_MS: i64 = 120_000;

/// What the numbers of a pull do not say by themselves.
fn notes(
    command: &str,
    read: usize,
    unread: usize,
    clock: Option<&Result<Clock, String>>,
    now: i64,
) -> String {
    if read == 0 {
        return format!(
            "`{command}` returned no log lines: the device's buffer is empty or logging to it is off"
        );
    }
    let mut notes = Vec::new();
    if unread > 0 {
        notes.push(match unread {
            1 => "1 more line could not be read as a log line and is not stored.".to_string(),
            _ => format!("{unread} more lines could not be read as log lines and are not stored."),
        });
    }
    match clock {
        Some(Err(why)) => notes.push(format!(
            "The device's own clock could not be read ({why}), so its times are taken to be in this machine's time zone."
        )),
        Some(Ok(clock)) if clock.ahead_ms(now).abs() > CLOCK_TOLERANCE_MS => {
            let ahead = clock.ahead_ms(now);
            notes.push(format!(
                "The device's clock is {} {}; the lines carry the times it wrote.",
                apart(ahead.abs()),
                if ahead > 0 { "ahead" } else { "behind" }
            ));
        }
        _ => {}
    }
    notes.join(" ")
}

/// A length of time in its two largest units.
fn apart(ms: i64) -> String {
    let minutes = ms / 60_000;
    let (days, hours, minutes) = (minutes / 1_440, minutes / 60 % 24, minutes % 60);
    match (days, hours) {
        (0, 0) => format!("{minutes} min"),
        (0, _) => format!("{hours} h {minutes} min"),
        _ => format!("{days} d {hours} h"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The shape `show logging` prints on IOS and IOS-XE.
    const SHOW_LOGGING: &str = "\
Syslog logging: enabled (0 messages dropped, 3 messages rate-limited, 0 flushes, 0 overruns, xml disabled, filtering disabled)
    Console logging: level debugging, 31 messages logged, xml disabled
    Buffer logging: level debugging, 31 messages logged, xml disabled
    Trap logging: level informational, 33 message lines logged
        Logging to 10.10.99.100 (udp port 514, audit disabled, link up), 33 message lines logged

Log Buffer (8192 bytes):
*Mar  1 00:12:02.123: %SYS-5-CONFIG_I: Configured from console by admin on vty0 (10.0.0.5)
*Mar  1 00:12:10.001: %LINK-3-UPDOWN: Interface GigabitEthernet1/0/3, changed state to down
*Mar  1 00:12:11.002: %LINEPROTO-5-UPDOWN: Line protocol on Interface GigabitEthernet1/0/3, changed state to down
";

    #[test]
    fn the_counters_at_the_top_of_show_logging_are_not_log_lines() {
        let lines = buffer_lines(SHOW_LOGGING);
        assert_eq!(lines.len(), 3, "{lines:#?}");
        assert!(lines[0].starts_with("*Mar  1 00:12:02.123: %SYS-5-CONFIG_I"));
        assert!(
            !lines.iter().any(|line| line.contains("Buffer logging")),
            "the header counted as a log line"
        );
    }

    #[test]
    fn a_cisco_sequence_number_is_left_for_the_syslog_parser() {
        let lines = buffer_lines("45: *Mar  1 00:02:11.003: %SYS-5-RESTART: System restarted");
        assert_eq!(
            lines,
            ["45: *Mar  1 00:02:11.003: %SYS-5-RESTART: System restarted"]
        );
    }

    fn at(text: &str) -> i64 {
        chrono::DateTime::parse_from_rfc3339(text)
            .expect("a time")
            .timestamp_millis()
    }

    #[test]
    fn a_device_timestamp_without_a_year_is_read_as_the_most_recent_one() {
        let now = at("2026-11-13T09:00:00+00:00");
        let march = device_time("*Mar  1 00:12:02.123", now).expect("parsed");
        let december = device_time("Dec 31 23:59:00", now).expect("parsed");
        assert!(march < now, "March this year is behind us");
        assert!(
            december < now,
            "a December line seen in November is last December, not next"
        );
        assert!(
            now - december < 400 * 86_400_000,
            "and not from the last century"
        );
    }

    #[test]
    fn the_forms_devices_write_are_all_understood() {
        let now = at("2026-11-13T09:00:00+00:00");
        for form in [
            "2026-11-13T09:13:01.123+00:00",
            "2026-11-13 09:13:01",
            "Nov 13 09:13:01",
            "Nov 13 2026 09:13:01",
            "2026 Nov 13 09:13:01",
        ] {
            let parsed = device_time(form, now)
                .unwrap_or_else(|| panic!("`{form}` is a time a device writes"));
            assert!(
                (parsed - at("2026-11-13T09:13:01+00:00")).abs() < 86_400_000,
                "`{form}` landed at {parsed}"
            );
        }
        assert_eq!(device_time("1w2d", now), None, "an uptime is not a date");
        assert_eq!(device_time("", now), None);
        assert_eq!(
            device_time("00:02:11", now),
            None,
            "on IOS a bare time is an uptime, and a line stamped with one \
             keeps the time of the pull rather than a made-up date"
        );
    }
}
