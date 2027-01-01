//! The corpus every redactor of the program is held to.
//!
//! `corpus.txt` holds the commands that carry a secret, maker by maker;
//! `ordinary.txt` the lines that only look as if they did; `lost.txt` the
//! ordinary lines a redactor does hide something of, each with the reason.
//! This is how they are read and asked about. Each crate with a redactor of
//! its own includes this file (`#[path = …] mod secrets;`) and asks it, so a
//! command added to the corpus is asked of all of them at once.

// Each crate that includes this uses the part its redactor needs.
#![allow(dead_code)]

use std::collections::HashSet;

const CORPUS: &str = include_str!("corpus.txt");
const ORDINARY: &str = include_str!("ordinary.txt");
const LOST: &str = include_str!("lost.txt");

/// What stands for a hidden value when two texts are compared.
const HOLE: &str = "@@";

/// A value survives when this many characters in a row of it do.
const PIECE: usize = 6;

/// One command, as a device writes it.
#[derive(Clone, Debug)]
pub struct Entry {
    /// The device type's id, or the maker where Nocturne ships no profile.
    pub platform: &'static str,
    /// Where the command is described (a tag explained at the corpus's head).
    pub source: &'static str,
    pub text: String,
    /// The text with a hole where each secret stands.
    pub hidden: String,
    pub values: Vec<String>,
}

/// Where an entry is put before a redactor is asked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    /// In the middle of a configuration.
    Middle,
    /// The same with the line ends of a session and of Windows.
    MiddleCrlf,
    /// Typed at the prompt of the device.
    Prompt,
    /// Quoted by the device or a server in a message of its log.
    Log,
    /// Alone: a page or a window that starts and ends right there.
    Alone,
    /// A line of a difference, with its mark in front.
    Diff,
    /// Named with the section it stands in (`line vty 0 4 / password …`).
    Path,
    /// Taken back, the way a change undoes a line it sent.
    Undone,
}

pub const PLACES: &[Place] = &[
    Place::Middle,
    Place::MiddleCrlf,
    Place::Prompt,
    Place::Log,
    Place::Alone,
    Place::Diff,
    Place::Path,
    Place::Undone,
];

impl Entry {
    pub fn is_one_line(&self) -> bool {
        !self.text.contains('\n')
    }

    fn prompt(&self) -> &'static str {
        match self.platform {
            "cisco_xr" => "RP/0/RP0/CPU0:PE1(config)#",
            "juniper_junos" => "admin@fw1# ",
            "huawei_vrp" => "[SW1-aaa]",
            "h3c_comware" => "[SW1-radius-campus]",
            "fortios" => "FGT1 (radius) # ",
            "panos" => "admin@PA-1# ",
            "mikrotik_routeros" => "[admin@CORE] > ",
            "linux" => "root@srv1:~# ",
            "vyos" => "vyos@vyos# ",
            "cisco_asa" => "ASA1(config-tunnel-ipsec)# ",
            _ => "SW1(config-if)#",
        }
    }

    /// `line` inside a message of this platform's log.
    fn logged(&self, line: &str) -> String {
        match self.platform {
            "cisco_asa" => {
                format!("%ASA-5-111008: User 'admin' executed the '{line}' command.")
            }
            "juniper_junos" | "vyos" => {
                format!("mgd[812]: UI_CMDLINE_READ_LINE: User 'admin', command '{line} '")
            }
            "huawei_vrp" | "h3c_comware" => format!(
                "%%01SHELL/5/CMDRECORD(s)[1]:Recorded command information. (Task=VT0, Ip=10.0.0.9, User=admin, Command=\"{line}\")"
            ),
            "fortios" => format!(
                "date=2026-11-13 devname=\"FGT1\" logdesc=\"Attribute configured\" msg=\"Edit user.radius RAD1: {line}\""
            ),
            "mikrotik_routeros" => format!("script,info CORE: ran {line}"),
            "linux" | "panos" => format!("Nov 13 22:04:01 srv1 deploy[812]: wrote: {line}"),
            _ => format!(
                "<189>123: Nov 13 22:04:01.123: %PARSER-5-CFGLOG_LOGGEDCMD: User:admin  logged command:{line}"
            ),
        }
    }

    /// `text` (the entry's own, or its form with holes) put in `place`;
    /// `None` where an entry of several lines has no place.
    pub fn at(&self, place: Place, text: &str) -> Option<String> {
        if !self.is_one_line() && !matches!(place, Place::Middle | Place::MiddleCrlf | Place::Alone)
        {
            return None;
        }
        let middle = || format!("hostname CORE\n! a line before\n{text}\n! a line after\nend\n");
        Some(match place {
            Place::Middle => middle(),
            Place::MiddleCrlf => middle().replace('\n', "\r\n"),
            Place::Prompt => format!(
                "{prompt}{text}\n{prompt}\n",
                prompt = self.prompt(),
                text = text.trim_start()
            ),
            Place::Log => self.logged(text.trim_start()),
            Place::Alone => text.to_string(),
            Place::Diff => format!(" hostname CORE\n-{text}\n+{text}\n end\n"),
            Place::Path => format!("section of it / {}", text.trim_start()),
            Place::Undone => {
                let no = match self.platform {
                    // A server's files hold no commands to take back.
                    "linux" => return None,
                    "huawei_vrp" | "h3c_comware" => "undo",
                    _ => "no",
                };
                let line = text.trim_start();
                let indent = &text[..text.len() - line.len()];
                format!("{indent}{no} {line}")
            }
        })
    }
}

fn sections(file: &'static str) -> impl Iterator<Item = (&'static str, &'static str)> {
    let mut platform = "";
    file.lines().filter_map(move |line| {
        if let Some(name) = line
            .strip_prefix('[')
            .and_then(|rest| rest.strip_suffix(']'))
            .filter(|name| {
                name.chars()
                    .all(|ch| ch.is_ascii_alphanumeric() || ch == '_')
            })
        {
            platform = name;
            return None;
        }
        let skipped = line.trim().is_empty() || line.starts_with('#') || line.starts_with("::");
        (!skipped).then_some((platform, line))
    })
}

/// Every command that carries a secret.
pub fn corpus() -> Vec<Entry> {
    sections(CORPUS)
        .map(|(platform, line)| {
            let (source, line) = line.split_once("| ").expect("`source | line`");
            let line = line.replace('⏎', "\n").replace('¦', "");
            let (mut text, mut hidden, mut values) = (String::new(), String::new(), Vec::new());
            for (index, piece) in line.split(['«', '»']).enumerate() {
                text.push_str(piece);
                if index % 2 == 1 {
                    hidden.push_str(HOLE);
                    values.push(piece.to_string());
                } else {
                    hidden.push_str(piece);
                }
            }
            assert!(!values.is_empty(), "no secret is marked in: {line}");
            Entry {
                platform,
                source: source.trim(),
                text,
                hidden,
                values,
            }
        })
        .collect()
}

/// The commands of one device type.
pub fn corpus_of(platform: &str) -> Vec<Entry> {
    let mut entries = corpus();
    entries.retain(|entry| entry.platform == platform);
    entries
}

/// The lines that hold no secret: `(platform, line)`.
pub fn ordinary() -> Vec<(&'static str, &'static str)> {
    sections(ORDINARY).collect()
}

/// The ordinary lines something is hidden of all the same, by decision.
pub fn lost() -> Vec<(&'static str, &'static str)> {
    sections(LOST).collect()
}

/// The tags the corpus explains its sources under.
pub fn sources() -> Vec<&'static str> {
    CORPUS
        .lines()
        .filter_map(|line| line.strip_prefix(":: "))
        .map(|rest| rest.split('|').next().unwrap_or_default().trim())
        .collect()
}

/// A redacted text with a hole for every placeholder, whoever made it.
pub fn holes(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('<') {
        out.push_str(&rest[..at]);
        let tail = &rest[at..];
        let length = if tail.starts_with("<hidden>") {
            Some("<hidden>".len())
        } else {
            tail.strip_prefix("<secret:").and_then(|after| {
                let digits = after.bytes().take_while(u8::is_ascii_digit).count();
                let end = &after[digits..];
                let end = if end.starts_with(":weak>") {
                    ":weak>".len()
                } else if end.starts_with('>') {
                    1
                } else {
                    return None;
                };
                (digits > 0).then_some("<secret:".len() + digits + end)
            })
        };
        match length {
            Some(length) => {
                out.push_str(HOLE);
                rest = &tail[length..];
            }
            None => {
                out.push('<');
                rest = &tail[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

/// A piece of `value` that still stands in `shown`.
pub fn survivor<'a>(value: &'a str, shown: &str) -> Option<&'a str> {
    // The markers of a key say what was there and give nothing away.
    value
        .lines()
        .filter(|line| !line.contains("-----") && !line.contains(": "))
        .find_map(|line| {
            let starts: Vec<usize> = line.char_indices().map(|(at, _)| at).collect();
            if starts.len() <= PIECE {
                return (!line.is_empty() && shown.contains(line)).then_some(line);
            }
            (0..=starts.len() - PIECE).find_map(|first| {
                let end = starts.get(first + PIECE).copied().unwrap_or(line.len());
                let piece = &line[starts[first]..end];
                shown.contains(piece).then_some(piece)
            })
        })
}

/// What a redactor is asked for.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Wanted {
    /// No value survives, and every other character is where it was.
    Exact,
    /// No value survives. For a redactor that may write its text anew.
    NoValue,
}

/// Ask a redactor about every entry in every one of `places`, and say all
/// that went wrong at once.
pub fn hold(
    name: &str,
    entries: &[Entry],
    places: &[Place],
    wanted: Wanted,
    mut redact: impl FnMut(&str) -> String,
) {
    assert!(!entries.is_empty(), "{name}: nothing to ask about");
    let mut wrong: Vec<String> = Vec::new();
    let mut asked = 0usize;
    for entry in entries {
        for place in places {
            let Some(text) = entry.at(*place, &entry.text) else {
                continue;
            };
            asked += 1;
            let shown = redact(&text);
            if let Some(piece) = entry
                .values
                .iter()
                .find_map(|value| survivor(value, &shown))
            {
                wrong.push(format!(
                    "SHOWN `{piece}` [{}] {place:?}\n    in  {text:?}\n    out {shown:?}",
                    entry.platform
                ));
                continue;
            }
            // A key over several lines may leave its markers or take its
            // lines with it; that nothing of it is left is what matters.
            let whole = entry.values.iter().all(|value| !value.contains('\n'));
            if wanted == Wanted::Exact && whole {
                let expected = entry.at(*place, &entry.hidden).expect("the same place");
                let got = holes(&shown);
                if got != expected {
                    wrong.push(format!(
                        "LOST [{}] {place:?}\n    want {expected:?}\n    got  {got:?}",
                        entry.platform
                    ));
                }
            }
        }
    }
    report(name, asked, &wrong);
}

/// As [`hold`], with all the entries in one text for each place: for a
/// redactor whose rules take long, as those of every device type do, and for
/// what only a long text shows.
pub fn hold_together(
    name: &str,
    entries: &[Entry],
    places: &[Place],
    mut redact: impl FnMut(&str) -> String,
) {
    let mut wrong: Vec<String> = Vec::new();
    for place in places {
        // What stands between two entries belongs to neither.
        const BETWEEN: &str = "\nhostname CORE\n";
        let text: String = entries
            .iter()
            .filter_map(|entry| Some(entry.at(*place, &entry.text)? + BETWEEN))
            .collect();
        let shown = redact(&text);
        let whole = holes(&shown);
        let lines: HashSet<&str> = whole.lines().collect();
        for entry in entries {
            let Some(expected) = entry.at(*place, &entry.hidden) else {
                continue;
            };
            if let Some(piece) = entry.values.iter().find_map(|value| {
                // A PIN of four digits is a port somewhere else.
                survivor(value, &shown).filter(|_| value.len() >= PIECE)
            }) {
                wrong.push(format!(
                    "SHOWN `{piece}` [{}] {place:?}\n    in  {:?}",
                    entry.platform, entry.text
                ));
            }
            // A key over several lines has its own way of being hidden.
            if entry.values.iter().any(|value| value.contains('\n')) {
                continue;
            }
            for line in expected.lines().filter(|line| !lines.contains(line)) {
                wrong.push(format!(
                    "LOST [{}] {place:?}\n    want {line:?}",
                    entry.platform
                ));
            }
        }
    }
    report(name, entries.len() * places.len(), &wrong);
}

/// Ask a redactor to leave every ordinary line alone: in a configuration,
/// and by itself.
pub fn leaves_ordinary_lines(name: &str, mut redact: impl FnMut(&str) -> String) {
    let mut wrong: Vec<String> = Vec::new();
    let lines = ordinary();
    for (platform, line) in &lines {
        for text in [
            line.to_string(),
            format!("hostname CORE\n{line}\n! after\n"),
            format!("hostname CORE\r\n{line}\r\n! after\r\n"),
        ] {
            let shown = redact(&text);
            if shown != text {
                wrong.push(format!("[{platform}] {text:?}\n    became {shown:?}"));
                break;
            }
        }
    }
    report(name, lines.len(), &wrong);
}

fn report(name: &str, asked: usize, wrong: &[String]) {
    assert!(
        wrong.is_empty(),
        "{name}: {} of {asked} went wrong\n{}",
        wrong.len(),
        wrong.join("\n")
    );
}

/// What a page says a device prints and what it prints are two things: these
/// are the answers of a RouterOS 7.16.2 and a 6.49.17 (Cloud Hosted Router in
/// a virtual machine, 1 January 2027), with made-up secrets that hold a
/// quote, a backslash, a dollar and blanks, or are longer than a line.
/// Gives back all of it as the redactor shows it.
pub fn hides_what_routeros_prints(name: &str, mut redact: impl FnMut(&str) -> String) -> String {
    // Of each value its beginning and its end: half a password is shown too.
    const PARTS: &[&str] = &[
        "qz",
        "quoted",
        "aaa",
        "bbbb",
        "bb12",
        "cc25",
        "YFAnbWzJZ6vXn0n0b1qk9Yw5Yx1Yt0rJm2zqk3pQZkM",
        "QFAnbWzJZ6vXn0n0b1qk9Yw5Yx1Yt0rJm2zqk3pQZkQ",
        "12345",
        "#x",
        "comment\"",
        "no way",
        "x \"y",
        "words 8",
        "quote8",
    ];
    let mut wrong = Vec::new();
    let mut all = String::new();
    let mut asked = 0;
    // Git on Windows may have checked the file out with `\r\n`. A device sends
    // that too, whatever the machine: both are asked for on every one.
    let recorded = include_str!("routeros.txt").replace("\r\n", "\n");
    for answer in recorded.split("##### ").skip(1) {
        let (command, answer) = answer.split_once('\n').expect("a command, then its answer");
        for (ends, answer) in [
            ("", answer.to_string()),
            (" (CRLF)", answer.replace('\n', "\r\n")),
        ] {
            let shown = redact(&answer);
            asked += 1;
            for line in shown.lines() {
                if PARTS.iter().any(|part| line.contains(part)) {
                    wrong.push(format!("{command}{ends}: {line}"));
                }
            }
            if ends.is_empty() {
                all.push_str(&shown);
            }
        }
    }
    report(name, asked, &wrong);
    all
}
