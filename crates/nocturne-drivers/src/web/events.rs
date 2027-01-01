//! What a device reports by itself, out of the one long answer in which it
//! does so.
//!
//! The answer never ends and comes in pieces of any size. Of an event only
//! what it is, its state, its camera and its time are kept: a maker puts whole
//! tables beside them, and sometimes a name or a face.

use serde_json::Value;

use super::answer::is_one_of;
use super::spec::{EventsBy, Make, Parts};
use super::tree::{self, Path, said};
use crate::camera::EVENTS;

/// One part. The largest documented one, with everything a clever camera sees
/// in a picture, has some 40 kB.
pub const MAX_PART: usize = 1024 * 1024;
/// The lines before a part.
const MAX_HEAD: usize = 8 * 1024;
/// A maker's word for a kind of event.
const MAX_WORD: usize = 100;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Start,
    Stop,
    /// It happened, and has no end.
    Pulse,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Report {
    Event {
        /// Our word, where there is one.
        what: Option<&'static str>,
        /// The maker's, always kept.
        theirs: String,
        state: State,
        /// From 1.
        channel: Option<u32>,
        /// As the device wrote it: by its own clock.
        at: Option<String>,
    },
    /// "Still here."
    Beat,
    /// A part that could not be read. The next one may be fine.
    Unreadable,
}

/// Reads the answer as it comes.
#[derive(Debug)]
pub struct Listener<'m> {
    way: &'m EventsBy,
    tells_from: u32,
    buffer: Vec<u8>,
    /// Up to here the buffer was looked through for the end of a part without
    /// a length: a device that sends byte by byte costs no more than another.
    searched: usize,
    /// What is thrown away until the next boundary.
    lost: bool,
}

impl Make {
    /// The maker's own event stream: the request that opens it, and who reads
    /// it. Nothing where the standard's pull point is all there is.
    pub fn listener(&self) -> Option<(&str, Listener<'_>)> {
        self.events.iter().find_map(|way| match way {
            EventsBy::Request { name, .. } => Some((
                name.as_str(),
                Listener {
                    way,
                    tells_from: self.api.tells_from,
                    buffer: Vec::new(),
                    searched: 0,
                    lost: false,
                },
            )),
            EventsBy::PullPoint { .. } => None,
        })
    }

    /// The topics this maker adds to the standard's, with our words, for the
    /// engine that pulls them.
    pub fn topics(&self) -> &[(String, String)] {
        self.events
            .iter()
            .find_map(|way| match way {
                EventsBy::PullPoint { names } => Some(names.as_slice()),
                EventsBy::Request { .. } => None,
            })
            .unwrap_or_default()
    }

    /// After so many seconds without anything the connection is dead.
    pub fn beat_s(&self) -> Option<u32> {
        self.events.iter().find_map(|way| match way {
            EventsBy::Request { beat_s, .. } => *beat_s,
            EventsBy::PullPoint { .. } => None,
        })
    }
}

fn find(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

impl Listener<'_> {
    /// Takes the next bytes and gives back what is whole.
    pub fn hear(&mut self, bytes: &[u8]) -> Vec<Report> {
        let mut told = Vec::new();
        for piece in bytes.chunks(64 * 1024) {
            self.buffer.extend_from_slice(piece);
            while let Some(part) = self.part() {
                told.push(part);
            }
            // Nothing that is whole is longer than this.
            if self.buffer.len() > MAX_PART + 2 * MAX_HEAD {
                self.drop_to(self.buffer.len());
                self.lost = true;
                told.push(Report::Unreadable);
            }
        }
        told
    }

    /// The next whole part. A boundary is a line that begins with two dashes;
    /// its name is not looked at, because two makes announce one name and send
    /// another.
    fn part(&mut self) -> Option<Report> {
        match self.boundary(0) {
            Some(0) => {}
            Some(begin) => {
                self.drop_to(begin);
                self.lost = false;
            }
            // What stands before a boundary is nobody's. Its first two signs
            // may be here already.
            None => {
                if self.buffer.len() > 2 {
                    self.drop_to(self.buffer.len() - 2);
                    self.lost = true;
                }
                return None;
            }
        }
        let near = self.buffer.len().min(MAX_HEAD);
        let Some(line) = find(&self.buffer[..near], b"\n") else {
            if near == MAX_HEAD {
                self.drop_to(near);
                self.lost = true;
                return Some(Report::Unreadable);
            }
            return None;
        };
        let line = line + 1;
        let (head, body) = match self.head(line) {
            Some(found) => found,
            None if self.buffer.len() - line > MAX_HEAD => {
                self.drop_to(line);
                self.lost = true;
                return Some(Report::Unreadable);
            }
            None => return None,
        };
        let length = String::from_utf8_lossy(&self.buffer[line..head])
            .lines()
            .find_map(|line| {
                let (name, value) = line.split_once(':')?;
                name.trim()
                    .eq_ignore_ascii_case("content-length")
                    .then(|| value.trim().parse::<usize>().ok())
                    .flatten()
            });
        let end = match length {
            Some(length) if length > MAX_PART => {
                self.drop_to(body);
                self.lost = true;
                return Some(Report::Unreadable);
            }
            Some(length) => {
                let end = body + length;
                if self.buffer.len() < end {
                    return None;
                }
                end
            }
            // Without a length only the next boundary says where it ends.
            None => {
                let from = body.max(self.searched.saturating_sub(2));
                let Some(end) = self.boundary(from) else {
                    self.searched = self.buffer.len();
                    return None;
                };
                if end - body > MAX_PART {
                    self.drop_to(end);
                    return Some(Report::Unreadable);
                }
                end
            }
        };
        let part = self.buffer[body..end].to_vec();
        self.drop_to(end);
        self.lost = false;
        Some(self.read(&part))
    }

    fn drop_to(&mut self, at: usize) {
        self.buffer.drain(..at);
        self.searched = 0;
    }

    /// Where the next boundary begins, from a place on. After something was
    /// thrown away only a line of its own is one.
    fn boundary(&self, from: usize) -> Option<usize> {
        let here = &self.buffer[from..];
        if from == 0 && !self.lost && here.starts_with(b"--") {
            return Some(0);
        }
        find(here, b"\n--").map(|at| from + at + 1)
    }

    /// Where the head of a part ends and its body begins.
    fn head(&self, from: usize) -> Option<(usize, usize)> {
        // Four signs more than the longest: the empty line may end there.
        let to = self.buffer.len().min(from + MAX_HEAD + 4);
        let here = &self.buffer[from..to];
        // A part without a head begins with the empty line.
        if here.starts_with(b"\r\n") {
            return Some((from, from + 2));
        }
        if here.starts_with(b"\n") {
            return Some((from, from + 1));
        }
        let long = find(here, b"\r\n\r\n").map(|at| (at, at + 4));
        let short = find(here, b"\n\n").map(|at| (at, at + 2));
        let (end, body) = match (long, short) {
            (Some(long), Some(short)) => long.min(short),
            (long, short) => long.or(short)?,
        };
        (end <= MAX_HEAD).then_some((from + end, from + body))
    }

    fn read(&self, part: &[u8]) -> Report {
        let text = String::from_utf8_lossy(part);
        let text = text.trim_start_matches('\u{feff}').trim();
        if text.is_empty() {
            return Report::Beat;
        }
        let EventsBy::Request { parts, .. } = self.way else {
            return Report::Unreadable;
        };
        match parts {
            Parts::Lines => self.line(text),
            Parts::Xml => self.xml(text),
        }
    }

    /// `Code=VideoMotion;action=Start;index=0;data={…}`
    fn line(&self, text: &str) -> Report {
        if text.eq_ignore_ascii_case("heartbeat") {
            return Report::Beat;
        }
        // `data` holds anything, also `;` and `=`.
        let head = text.split(";data=").next().unwrap_or(text);
        let field = |name: &str| {
            head.split(';').find_map(|pair| {
                let (there, value) = pair.split_once('=')?;
                there
                    .trim()
                    .eq_ignore_ascii_case(name)
                    .then(|| value.trim().to_string())
            })
        };
        let Some(theirs) = field("Code") else {
            return Report::Unreadable;
        };
        let state = match field("action").unwrap_or_default().as_str() {
            "Start" => State::Start,
            "Stop" => State::Stop,
            _ => State::Pulse,
        };
        self.event(theirs, state, field("index"), None)
    }

    fn xml(&self, text: &str) -> Report {
        let EventsBy::Request {
            what,
            state,
            channel,
            at,
            ..
        } = self.way
        else {
            return Report::Unreadable;
        };
        let Ok((_, node)) = tree::xml(text) else {
            return Report::Unreadable;
        };
        let text = |path: &Option<String>| {
            let path = Path::read(path.as_deref()?).ok()?;
            said(&node.text_at(&path)?).filter(|text| !text.is_empty())
        };
        let Some(theirs) = text(what) else {
            return Report::Unreadable;
        };
        let says = state
            .as_ref()
            .and_then(|(path, _, _)| text(&Some(path.clone())));
        let state = match (&says, state) {
            (Some(says), Some((_, start, _))) if is_one_of(says, start) => State::Start,
            (Some(says), Some((_, _, stop))) if is_one_of(says, stop) => State::Stop,
            _ => State::Pulse,
        };
        if let Some(says) = &says
            && self.is_beat(&theirs, says)
        {
            return Report::Beat;
        }
        self.event(theirs, state, text(channel), text(at))
    }

    fn is_beat(&self, theirs: &str, says: &str) -> bool {
        let EventsBy::Request { beat, .. } = self.way else {
            return false;
        };
        beat.iter().any(|(kind, state)| {
            kind.eq_ignore_ascii_case(theirs)
                && is_one_of(says, std::slice::from_ref(&Value::from(state.clone())))
        })
    }

    fn event(
        &self,
        theirs: String,
        state: State,
        channel: Option<String>,
        at: Option<String>,
    ) -> Report {
        let EventsBy::Request { names, .. } = self.way else {
            return Report::Unreadable;
        };
        if theirs.is_empty() || theirs.len() > MAX_WORD || theirs.chars().any(char::is_control) {
            return Report::Unreadable;
        }
        let what = names
            .iter()
            .find(|(known, _)| known.eq_ignore_ascii_case(&theirs))
            .and_then(|(_, ours)| EVENTS.iter().find(|word| *word == ours))
            .copied();
        let channel = channel
            .and_then(|text| text.parse::<u32>().ok())
            .and_then(|number| number.checked_sub(self.tells_from))
            .filter(|number| *number < 1_024)
            .map(|number| number + 1);
        Report::Event {
            what,
            theirs,
            state,
            channel,
            at: at.filter(|at| at.len() <= MAX_WORD),
        }
    }
}
