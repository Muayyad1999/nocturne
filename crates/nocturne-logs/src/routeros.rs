//! How RouterOS writes a log line, in the three places one is read: its own
//! log print, a syslog datagram without topics, and a line about a link.
//!
//! None of it is guessed from the text of a line. `interface,info` in front
//! of a message is RouterOS's own mark; with `bsd-syslog=yes` a router
//! leaves it out, and `ether1 link down` could then be anybody's. So the
//! functions here that read words alone are only called for a device known
//! to run RouterOS.
//!
//! What is written here was read from RouterOS 7.16.2 and 6.49.17 (CHR) on
//! 1 January 2027; the recordings are in `tests/fixtures/routeros`.

use std::borrow::Cow;
use std::collections::HashMap;
use std::sync::LazyLock;

use chrono::{Datelike, Duration, FixedOffset, Local, NaiveDate, NaiveDateTime, NaiveTime};
use chrono::{Offset, TimeZone};
use regex::Regex;

/// What prints a router's own idea of the time.
pub const CLOCK_COMMAND: &str = "/system clock print";

fn regex(pattern: &str) -> Regex {
    Regex::new(pattern).expect("the pattern is a valid regular expression")
}

const MONTHS: [&str; 12] = [
    "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec",
];

/// What a router's clock showed just after its log was printed, and how far
/// its time zone is from UTC.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Clock {
    pub shown: NaiveDateTime,
    pub offset: FixedOffset,
}

impl Clock {
    /// Read `/system clock print`. `None` when the date, the time or the
    /// distance from UTC is not there: a clock read by half dates nothing.
    pub fn read(output: &str) -> Option<Clock> {
        let field = |name: &str| {
            output.lines().find_map(|line| {
                let (key, value) = line.split_once(':')?;
                (key.trim() == name).then(|| value.trim())
            })
        };
        let date = match written_date(field("date")?)? {
            Written::Full(date) => date,
            Written::ThisYear { .. } => return None,
        };
        let time = time_of(field("time")?)?;
        let offset = field("gmt-offset")?;
        let (sign, rest) = match offset.as_bytes().first()? {
            b'+' => (1, &offset[1..]),
            b'-' => (-1, &offset[1..]),
            _ => return None,
        };
        let (hours, minutes) = rest.split_once(':')?;
        let (hours, minutes): (u8, u8) = (hours.parse().ok()?, minutes.parse().ok()?);
        let seconds = i32::from(hours) * 3600 + i32::from(minutes) * 60;
        Some(Clock {
            shown: date.and_time(time),
            offset: FixedOffset::east_opt(sign * seconds)?,
        })
    }

    /// How far the router's clock is ahead of this machine's, in
    /// milliseconds; negative when it is behind.
    pub fn ahead_ms(&self, now: i64) -> i64 {
        moment(self.shown, Some(self)).map_or(0, |shown| shown - now)
    }
}

/// A date as a log line writes it.
enum Written {
    Full(NaiveDate),
    /// The year is the one the router's clock shows, and is left out.
    ThisYear {
        month: u32,
        day: u32,
    },
}

/// `jan/01`, `jan/01/2027` (RouterOS 6), `01-01`, `2027-01-01` (RouterOS 7).
fn written_date(text: &str) -> Option<Written> {
    let full = |year: &str, month: u32, day: &str| {
        if year.len() != 4 {
            return None;
        }
        NaiveDate::from_ymd_opt(year.parse().ok()?, month, day.parse().ok()?).map(Written::Full)
    };
    if text.contains('/') {
        let mut parts = text.split('/');
        let month = parts.next()?.to_ascii_lowercase();
        let month = MONTHS.iter().position(|name| *name == month)? as u32 + 1;
        let day = parts.next()?;
        return match (parts.next(), parts.next()) {
            (Some(year), None) => full(year, month, day),
            (None, None) => Some(Written::ThisYear {
                month,
                day: day.parse().ok()?,
            }),
            _ => None,
        };
    }
    let parts: Vec<&str> = text.split('-').collect();
    match parts.as_slice() {
        [year, month, day] => full(year, month.parse().ok()?, day),
        [month, day] => Some(Written::ThisYear {
            month: month.parse().ok()?,
            day: day.parse().ok()?,
        }),
        _ => None,
    }
}

/// The year a board without a battery for its clock starts in: until it is
/// told the time it writes `1970-01-02 00:00:12`. That is how long it has
/// been running and no date, and a line filed under it would be older than
/// anything that is kept, and gone within the hour.
const NO_CLOCK_YET: i32 = 1970;

fn time_of(text: &str) -> Option<NaiveTime> {
    NaiveTime::parse_from_str(text, "%H:%M:%S%.f").ok()
}

/// A router's wall clock as milliseconds since the epoch; without the
/// router's own clock, in this machine's time zone.
fn moment(wall: NaiveDateTime, clock: Option<&Clock>) -> Option<i64> {
    match clock {
        Some(clock) => clock.offset.from_local_datetime(&wall).single(),
        None => Local
            .from_local_datetime(&wall)
            .earliest()
            .map(|moment| moment.with_timezone(&moment.offset().fix())),
    }
    .map(|moment| moment.timestamp_millis())
}

/// One line of `/log print`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Printed {
    /// The line as the router printed it, without the blanks at its ends.
    pub raw: String,
    /// The date and time in front of it, as printed.
    pub stamp: String,
    /// Topics and message: what the router would have sent as syslog.
    pub content: String,
    /// When it was written. `None` when that cannot be told.
    pub at: Option<i64>,
    /// What makes this line the same line in the next print of the same
    /// buffer, where today's `06:10:00` has become `01-01 06:10:00`.
    pub key: String,
}

/// What a `/log print` held.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Buffer {
    pub lines: Vec<Printed>,
    /// Lines with something in them that are not log lines as far as this
    /// reader can tell. Counted, because "nothing was read" and "nothing
    /// was there" must not look the same.
    pub unread: usize,
}

/// How wide the console prints for a terminal that does not say how wide it
/// is: 80 columns, and one more in the first row of an entry.
const CONSOLE_COLUMNS: usize = 80;
/// The blanks at the end of a row that may have been lost on the way. A
/// row shorter than that was not broken off.
const LOST_BLANKS: usize = 8;

/// The entries of a printed log, each in one piece.
///
/// On a console the router breaks an entry after the last column, in the
/// middle of a word and of an address. The rest stands in the next row
/// without a time in front. Blanks at the end of a row do not survive the
/// way here, and are put back.
fn unbroken<'a>(output: &'a str, begins: &Regex) -> Vec<Cow<'a, str>> {
    let mut entries: Vec<Cow<str>> = Vec::new();
    // What the row before had room for, and how much of it was used.
    let mut room: Option<(usize, usize)> = None;
    for row in output.lines().map(str::trim_end) {
        let used = row.chars().count();
        if begins.is_match(row) {
            entries.push(row.into());
            room = Some((CONSOLE_COLUMNS + 1, used));
        } else if let (Some(entry), Some((columns, before)), false) =
            (entries.last_mut(), room, row.is_empty())
            && (columns - LOST_BLANKS..=columns).contains(&before)
        {
            let entry = entry.to_mut();
            entry.extend(std::iter::repeat_n(' ', columns - before));
            entry.push_str(row);
            room = Some((CONSOLE_COLUMNS, used));
        } else {
            entries.push(row.into());
            room = None;
        }
    }
    entries
}

/// Read what `/log print without-paging` printed.
///
/// A line is `[date] time topics message`; there is no column header and no
/// number in front. RouterOS 7 puts one blank in front of every line and
/// RouterOS 6 one behind it. A line written today (by the router's clock)
/// carries the time alone, one of another day of this year the day as well,
/// and only one of another year the year. An entry may go on in the next
/// row ([`unbroken`]).
pub fn read_buffer(output: &str, clock: Option<&Clock>, now: i64) -> Buffer {
    static LINE: LazyLock<Regex> = LazyLock::new(|| {
        regex(
            r"^\s*(?P<stamp>(?:(?P<date>[a-z]{3}/\d{2}(?:/\d{4})?|(?:\d{4}-)?\d{2}-\d{2})\s+)?(?P<time>\d{2}:\d{2}:\d{2}(?:\.\d+)?)) (?P<content>(?P<topics>[a-z0-9!-]+(?:,[a-z0-9!-]+)*)(?: .*)?)$",
        )
    });
    let mut buffer = Buffer::default();
    let mut times_seen: HashMap<String, usize> = HashMap::new();
    for line in unbroken(output, &LINE) {
        let line = line.as_ref();
        if line.trim().is_empty() {
            continue;
        }
        let Some(found) = LINE.captures(line) else {
            buffer.unread += 1;
            continue;
        };
        let written = match found.name("date") {
            Some(date) => match written_date(date.as_str()) {
                Some(written) => Some(written),
                None => {
                    buffer.unread += 1;
                    continue;
                }
            },
            None => None,
        };
        let wall = time_of(&found["time"]).and_then(|time| wall_of(written, time, clock, now));
        let content = found["content"].to_string();
        // The same words in the same second are two events when the router
        // printed them twice: two wrong passwords in a row are two.
        let dated = match wall {
            Some(wall) => format!("{wall} {content}"),
            None => format!("{} {content}", &found["stamp"]),
        };
        let nth = times_seen.entry(dated.clone()).or_default();
        let key = match *nth {
            0 => dated,
            nth => format!("{dated} #{nth}"),
        };
        *nth += 1;
        buffer.lines.push(Printed {
            raw: line.trim_start().to_string(),
            stamp: found["stamp"].to_string(),
            at: wall
                .filter(|wall| wall.year() > NO_CLOCK_YET)
                .and_then(|wall| moment(wall, clock)),
            content,
            key,
        });
    }
    buffer
}

/// How long after midnight a time of day later than the clock's is still
/// taken for yesterday's: the log is printed first and the clock read after
/// it, which takes seconds.
const JUST_AFTER_MIDNIGHT: i64 = 600;

/// The router's wall clock when it wrote a line.
fn wall_of(
    written: Option<Written>,
    time: NaiveTime,
    clock: Option<&Clock>,
    now: i64,
) -> Option<NaiveDateTime> {
    // Without the router's clock this machine's stands in for it, in this
    // machine's time zone: the best that can be said, and the caller says
    // that it was done.
    let shown = match clock {
        Some(clock) => clock.shown,
        None => Local.timestamp_millis_opt(now).single()?.naive_local(),
    };
    match written {
        Some(Written::Full(date)) => Some(date.and_time(time)),
        Some(Written::ThisYear { month, day }) => {
            let wall = NaiveDate::from_ymd_opt(shown.year(), month, day)?.and_time(time);
            // The router leaves the year out because it is the one its
            // clock shows. Only when that clock was not read can the year
            // have turned in between.
            if clock.is_none() && wall > shown + Duration::days(1) {
                return Some(NaiveDate::from_ymd_opt(shown.year() - 1, month, day)?.and_time(time));
            }
            Some(wall)
        }
        None => {
            let wall = shown.date().and_time(time);
            if wall <= shown {
                return Some(wall);
            }
            let since_midnight = shown.signed_duration_since(shown.date().and_time(NaiveTime::MIN));
            // A later hour than the clock's. Midnight may have passed
            // between the two reads; anything else (the clock was set back,
            // or is not known) leaves the line without a date rather than
            // with one from the future.
            (since_midnight.num_seconds() < JUST_AFTER_MIDNIGHT).then(|| wall - Duration::days(1))
        }
    }
}

/// The interface a line about a link names: everything in front of the last
/// ` link up` or ` link down`, because a name may hold blanks, quotes, any
/// script — and the words `link up` themselves.
pub fn link_of(message: &str) -> Option<&str> {
    static LINK: LazyLock<Regex> =
        LazyLock::new(|| regex(r"^(?P<interface>.+) link (?:up(?: \([^()]*\))?|down)\s*$"));
    Some(LINK.captures(message)?.name("interface")?.as_str())
}

/// What a line sent with `bsd-syslog=yes` says once priority and timestamp
/// are off: the router's own name and the words.
///
/// Nothing marks where the name ends, and it may hold blanks. So the name
/// the router was last read with (`identity`) decides, and only when that is
/// not what the line begins with is the first word taken for it, as
/// everywhere else in syslog.
pub fn name_and_words<'a>(text: &'a str, identity: &str) -> (Option<&'a str>, &'a str) {
    let text = text.trim_start();
    if !identity.is_empty()
        && let Some(rest) = text.strip_prefix(identity)
        && let Some(words) = rest.strip_prefix(' ')
    {
        return (Some(&text[..identity.len()]), words);
    }
    match text.split_once(' ') {
        Some((name, words)) => (Some(name), words),
        None => (None, text),
    }
}

/// The words of a line without topics, without priority, time and the
/// router's name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Words<'a> {
    pub text: &'a str,
    pub quotes: Quotes,
}

/// Whether a line holds something a stranger chose. Without topics in front
/// nothing else tells where the router's own words end, and what such a line
/// seems to say besides (`… x added by admin`) is nobody's word.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Quotes {
    Nobody,
    /// A user name typed at a login that failed.
    Login,
    /// The name somebody gave himself who wants to use the network: a DHCP
    /// client's, a guest's of the hotspot, a caller's.
    Client,
}

impl Words<'_> {
    pub fn of(text: &str) -> Words<'_> {
        // Where the router's own words end, each at what tells it. The last
        // two (`<name> (<address>): trying to log in by …`, `user <name>
        // authentication failed`) are as MikroTik's pages on the hotspot
        // and PPP have them; no such line was recorded. A name can hold a
        // line break too: the API asks for no other.
        static QUOTING: LazyLock<Regex> = LazyLock::new(|| {
            regex(
                r"(?s)^(?:.*? )??(?:(?P<login>login failure for user .* from \S+ via \S+\s*$)|(?P<client>(?:de)?assigned [0-9A-Fa-f.:]\S* (?:for|to|from) |\([0-9A-Fa-f.:]+\): )|user .* (?P<caller>authentication failed))",
            )
        });
        // RouterOS 7 ends a change with the command in brackets, and what
        // somebody who may change the configuration wrote in there
        // (`comment="assigned 1 to x"`) must not hide the change.
        let command = match text.trim_end().ends_with([')', '>']) {
            true => [" (/", " (*"]
                .into_iter()
                .filter_map(|begins| text.find(begins))
                .min(),
            false => None,
        };
        let quotes = QUOTING.captures(text).map_or(Quotes::Nobody, |found| {
            // The first of them: what comes after it may be the quotation.
            let said = |name| {
                found
                    .name(name)
                    .is_some_and(|said| command.is_none_or(|command| said.start() < command))
            };
            if said("login") {
                Quotes::Login
            } else if said("client") || said("caller") {
                Quotes::Client
            } else {
                Quotes::Nobody
            }
        });
        Words { text, quotes }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn clock(date: &str, time: &str, offset: &str) -> Clock {
        Clock::read(&format!(
            "  time: {time}\r\n  date: {date}\r\n  time-zone-name: x\r\n  gmt-offset: {offset}\r\n"
        ))
        .expect("a clock")
    }

    fn at(text: &str) -> Option<i64> {
        Some(
            chrono::DateTime::parse_from_rfc3339(text)
                .expect("a time")
                .timestamp_millis(),
        )
    }

    #[test]
    fn both_versions_clocks_are_read_and_half_a_clock_is_none() {
        for date in ["2027-01-01", "jan/01/2027"] {
            let clock = clock(date, "11:20:00", "+03:00");
            assert_eq!(clock.ahead_ms(at("2027-01-01T08:20:00Z").unwrap()), 0);
        }
        assert_eq!(
            clock("2027-01-01", "11:20:00", "-09:30").ahead_ms(at("2027-01-01T20:50:00Z").unwrap()),
            0
        );
        assert_eq!(Clock::read("time: 11:20:00\ndate: 2027-01-01\n"), None);
        assert_eq!(Clock::read("expected end of command"), None);
        // Whatever a device prints there, it is read or it is not.
        for line in [
            "gmt-offset: +999999999:00",
            "gmt-offset: +-5:00",
            "gmt-offset: +",
            "gmt-offset: é",
        ] {
            let text = format!("time: 11:20:00\ndate: 2027-01-01\n{line}\n");
            assert_eq!(Clock::read(&text), None, "{line}");
        }
        assert_eq!(
            Clock::read("time: 11:20:00\ndate: 262142-12-31\ngmt-offset: +00:00\n"),
            None
        );
    }

    #[test]
    fn a_time_alone_is_today_by_the_routers_clock_and_not_by_this_machines() {
        // 23:30 on the last day of the year where this runs (UTC), already
        // the new year where the router stands.
        let clock = clock("2027-01-01", "02:30:00", "+03:00");
        let now = at("2026-12-31T23:30:00Z").unwrap();
        let buffer = read_buffer(
            " 2026-12-31 23:59:59 system,info a\n 01-01 00:00:10 system,info b\n 02:29:00 system,info c\n",
            Some(&clock),
            now,
        );
        let times: Vec<Option<i64>> = buffer.lines.iter().map(|line| line.at).collect();
        assert_eq!(
            times,
            [
                at("2026-12-31T20:59:59Z"),
                at("2026-12-31T21:00:10Z"),
                at("2026-12-31T23:29:00Z"),
            ]
        );
    }

    #[test]
    fn a_time_later_than_the_clock_is_yesterdays_only_just_after_midnight() {
        let line = "23:59:58 system,info a\n";
        let after_midnight = clock("2027-01-02", "00:00:03", "+00:00");
        assert_eq!(
            read_buffer(line, Some(&after_midnight), 0).lines[0].at,
            at("2027-01-01T23:59:58Z")
        );
        // The clock was set back: when that line was written cannot be told.
        let set_back = clock("2027-01-02", "09:00:00", "+00:00");
        let buffer = read_buffer(line, Some(&set_back), 0);
        assert_eq!(buffer.lines[0].at, None);
        assert_eq!(buffer.unread, 0, "the line itself was read");
    }

    #[test]
    fn a_line_has_the_same_key_today_and_tomorrow_and_twice_in_a_second_is_two() {
        let today = clock("2027-01-01", "12:00:00", "+00:00");
        let tomorrow = clock("2027-01-02", "12:00:00", "+00:00");
        let line = "system,error,critical login failure for user a from 192.0.2.9 via ssh";
        let keys = |output: &str, clock: &Clock| -> Vec<String> {
            read_buffer(output, Some(clock), 0)
                .lines
                .into_iter()
                .map(|line| line.key)
                .collect()
        };
        let first = keys(&format!(" 06:10:00 {line}\n 06:10:00 {line}\n"), &today);
        let second = keys(
            &format!(" 01-01 06:10:00 {line}\n 01-01 06:10:00 {line}\n"),
            &tomorrow,
        );
        assert_eq!(first, second);
        assert_ne!(first[0], first[1]);
    }

    #[test]
    fn what_is_not_a_log_line_is_counted_and_not_passed_over() {
        let buffer = read_buffer(
            "Flags: X - disabled\n 11:20:00 script,info hello\n\n xyz/01 11:20:00 script,info x\n",
            None,
            0,
        );
        assert_eq!((buffer.lines.len(), buffer.unread), (1, 2));
        assert_eq!(buffer.lines[0].content, "script,info hello");
    }

    #[test]
    fn a_link_line_gives_the_whole_name_whatever_is_in_it() {
        for (message, name) in [
            ("ether1 link down", "ether1"),
            ("ether1 link up (speed 1G, full duplex)", "ether1"),
            ("vlan test 3 link up", "vlan test 3"),
            ("a link up b link down", "a link up b"),
            ("qu\"ote\" \\ x link up", "qu\"ote\" \\ x"),
            ("مرحبا 1 link down", "مرحبا 1"),
        ] {
            assert_eq!(link_of(message), Some(name), "{message}");
        }
        assert_eq!(
            link_of("login failure for user a link down from 192.0.2.9 via ssh"),
            None
        );
    }

    #[test]
    fn a_name_with_blanks_ends_where_the_known_name_ends() {
        assert_eq!(
            name_and_words("Core Router dns changed by admin", "Core Router"),
            (Some("Core Router"), "dns changed by admin")
        );
        assert_eq!(
            name_and_words("edge-r6 dns changed by admin", ""),
            (Some("edge-r6"), "dns changed by admin")
        );
        assert_eq!(
            name_and_words("edge-r66 dns changed by admin", "edge-r6"),
            (Some("edge-r66"), "dns changed by admin"),
            "another name that begins the same is another name"
        );
    }
}
