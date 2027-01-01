//! What a server says before anybody asks. Nothing is typed in return.

use std::time::Duration;

use nocturne_identify::{FIELD_MAX, Observation};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

use super::{Dial, Fail, Limits, Told, open};
use crate::util;

/// A greeting of Telnet has no end that could be seen; this much silence after its last word is one.
const QUIET: Duration = Duration::from_millis(700);
/// Answers to the other side's offers. An honest server makes about ten.
const OFFERS: usize = 64;

// RFC 854: the byte that begins a command, and the commands.
const COMMAND: u8 = 255;
const DONT: u8 = 254;
const DO: u8 = 253;
const WONT: u8 = 252;
const WILL: u8 = 251;
const BEGIN: u8 = 250;
const END: u8 = 240;

#[derive(Clone, Copy, PartialEq)]
enum Sort {
    Ssh,
    Telnet,
    Ftp,
}

fn usual(port: u16) -> Option<Sort> {
    match port {
        22 | 2222 => Some(Sort::Ssh),
        23 | 2323 => Some(Sort::Telnet),
        21 | 2121 => Some(Sort::Ftp),
        _ => None,
    }
}

pub(super) fn field_of(port: u16) -> &'static str {
    match usual(port) {
        Some(Sort::Telnet) => "telnet.banner",
        Some(Sort::Ftp) => "ftp.banner",
        Some(Sort::Ssh) | None => "ssh.banner",
    }
}

pub(super) async fn hear(
    dial: &dyn Dial,
    limits: &Limits,
    port: u16,
    at: i64,
    via: &str,
) -> Result<Told, Fail> {
    let mut stream = open(dial, limits, port).await?;
    let mut raw = Vec::new();
    let mut offers = Offers::default();
    let until = tokio::time::Instant::now() + limits.answer();
    let mut buffer = [0u8; 1024];
    let mut ended = None;
    while raw.len() < FIELD_MAX {
        let quiet = if offers.text.is_empty() {
            until
        } else {
            until.min(tokio::time::Instant::now() + QUIET)
        };
        let length = match tokio::time::timeout_at(quiet, stream.read(&mut buffer)).await {
            Ok(Ok(0)) => break,
            Ok(Ok(length)) => length,
            Ok(Err(error)) => {
                ended = Some(Fail::of(&error));
                break;
            }
            Err(_) => break,
        };
        raw.extend_from_slice(&buffer[..length]);
        let answer = offers.take(&buffer[..length]);
        // "Will you?" "No." Without this some servers say nothing more. It is no word of a login.
        if !answer.is_empty() && stream.write_all(&answer).await.is_err() {
            break;
        }
        if is_whole(&offers.text) {
            break;
        }
    }
    let sort = sort_of(&offers, port);
    let text = String::from_utf8_lossy(&offers.text);
    let said = match sort {
        Some(Sort::Ssh) => text
            .lines()
            .map(str::trim_end)
            .find(|line| line.starts_with("SSH-"))
            .map(str::to_owned),
        Some(Sort::Ftp) => greeting_of_ftp(&text),
        Some(Sort::Telnet) => Some(text.trim_start_matches(['\0', '\r', '\n']).to_owned())
            .filter(|text| !text.trim().is_empty()),
        None => None,
    };
    let field = match sort {
        Some(Sort::Ssh) => "ssh.banner",
        Some(Sort::Telnet) => "telnet.banner",
        Some(Sort::Ftp) => "ftp.banner",
        None => field_of(port),
    };
    match said {
        Some(said) => Ok(Told::answered(vec![Observation::value(
            field,
            util::cut(&said, FIELD_MAX),
            at,
            via,
        )])),
        None if raw.is_empty() => Err(ended.unwrap_or_else(|| {
            Fail::silent("it took the connection and said nothing")
        })),
        None => Err(Fail::broken("its greeting is of no sort we know")),
    }
}

/// Whether the greeting is complete, so that nobody has to wait for silence.
fn is_whole(text: &[u8]) -> bool {
    let whole_lines = match text.iter().rposition(|byte| *byte == b'\n') {
        Some(end) => &text[..end],
        None => return false,
    };
    whole_lines
        .split(|byte| *byte == b'\n')
        .any(|line| line.starts_with(b"SSH-") || line.starts_with(b"220 "))
}

fn sort_of(offers: &Offers, port: u16) -> Option<Sort> {
    let text = &offers.text;
    let begins = |front: &[u8]| {
        text.split(|byte| *byte == b'\n')
            .any(|line| line.starts_with(front))
    };
    if begins(b"SSH-") {
        Some(Sort::Ssh)
    } else if offers.seen {
        Some(Sort::Telnet)
    } else if text.starts_with(b"220") && usual(port) != Some(Sort::Telnet) {
        // Mail servers begin like this as well; they are not asked.
        Some(Sort::Ftp)
    } else {
        usual(port).filter(|sort| *sort == Sort::Telnet)
    }
}

/// The words without the number in front, which is how the collections of known greetings have
/// them.
fn greeting_of_ftp(text: &str) -> Option<String> {
    let lines: Vec<&str> = text
        .lines()
        .map(str::trim_end)
        .filter_map(|line| {
            let rest = line.strip_prefix("220")?;
            rest.strip_prefix([' ', '-'])
        })
        .map(str::trim_start)
        .filter(|line| !line.is_empty())
        .collect();
    (!lines.is_empty()).then(|| lines.join("\n"))
}

/// Takes the talk about options out of what Telnet sends, and says no to every one of them.
#[derive(Default)]
struct Offers {
    text: Vec<u8>,
    /// Whether there was any such talk: then it is Telnet, whatever the port.
    seen: bool,
    state: Reading,
    answered: usize,
}

#[derive(Clone, Copy, Default, PartialEq)]
enum Reading {
    #[default]
    Text,
    Command,
    Option(u8),
    Inside,
    InsideCommand,
}

impl Offers {
    /// The text goes into `text`, the answer to what was offered is given back.
    fn take(&mut self, bytes: &[u8]) -> Vec<u8> {
        let mut answer = Vec::new();
        for byte in bytes.iter().copied() {
            self.state = match (self.state, byte) {
                (Reading::Text, COMMAND) => Reading::Command,
                (Reading::Text, other) => {
                    self.text.push(other);
                    Reading::Text
                }
                (Reading::Command, COMMAND) => {
                    self.text.push(COMMAND);
                    Reading::Text
                }
                (Reading::Command, DO | DONT | WILL | WONT) => {
                    self.seen = true;
                    Reading::Option(byte)
                }
                (Reading::Command, BEGIN) => Reading::Inside,
                (Reading::Command, _) => Reading::Text,
                (Reading::Option(offer), option) => {
                    let no = match offer {
                        DO => Some(WONT),
                        WILL => Some(DONT),
                        _ => None,
                    };
                    if let Some(no) = no
                        && self.answered < OFFERS
                    {
                        self.answered += 1;
                        answer.extend_from_slice(&[COMMAND, no, option]);
                    }
                    Reading::Text
                }
                (Reading::Inside, COMMAND) => Reading::InsideCommand,
                (Reading::Inside, _) => Reading::Inside,
                (Reading::InsideCommand, END) => Reading::Text,
                (Reading::InsideCommand, _) => Reading::Inside,
            };
        }
        answer
    }
}
