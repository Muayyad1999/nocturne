//! What an answer means. A camera says "no" in many ways: with a status, with
//! a word in an answer that came with status 200, with an empty body, with a
//! page for people. Which of them is which stands in the file.

use std::fmt;

use serde_json::Value;

use super::spec::{Answers, Dialect, Done, Language, Login, Make, Request};
use super::tree::{self, Node, Path, Unreadable, said};
use crate::camera::{Class, Word};

/// As much of a device's own words as is kept beside a refusal.
const MAX_SAID: usize = 300;

/// What came back.
#[derive(Clone, Copy, Debug)]
pub struct Reply<'r> {
    pub status: u16,
    /// The `Content-Type`, where there was one.
    pub kind: &'r str,
    pub body: &'r [u8],
}

/// How a question or an order ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// It answered, or it says that it did it.
    Done,
    /// It answered, and there is nothing.
    Empty,
    /// This device does not have it: the next way may be tried.
    Absent,
    /// The login was refused.
    LoginRefused,
    /// Said to an account without the right; for a login that never worked
    /// here it may as well mean that the login is wrong.
    NotAllowed,
    /// It says that it will not or could not.
    Failed,
    /// It answered a question, and the answer cannot be used.
    Broken,
    /// An order whose answer says neither yes nor no. It is judged by reading,
    /// and never sent again.
    Unknown,
    // What no answer says: whoever has the connection does.
    /// It wants a login, and none was offered.
    NeedsLogin,
    /// Nobody listens at that address and port.
    Closed,
    /// Nothing came in time. For an order this is as good as `Unknown`.
    Silent,
    /// Nobody asked, for the reason beside it.
    NotAsked,
}

/// An answer, judged and read.
#[derive(Clone, PartialEq)]
pub struct Heard {
    pub outcome: Outcome,
    /// In words, for everything but `Done`. May hold the device's own words.
    pub why: Option<String>,
    pub tree: Node,
    /// The XML text itself, when the whole document goes back.
    pub text: Option<String>,
    /// Written, and it works after a restart.
    pub restart_needed: bool,
}

/// What a device answers may hold the passwords of its cameras: a line for a
/// log says how it ended and not what was in it.
impl fmt::Debug for Heard {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Heard")
            .field("outcome", &self.outcome)
            .field("why", &self.why)
            .field("restart_needed", &self.restart_needed)
            .finish_non_exhaustive()
    }
}

impl Default for Heard {
    fn default() -> Heard {
        Heard::of(Outcome::Empty, "")
    }
}

impl Heard {
    pub fn of(outcome: Outcome, why: impl Into<String>) -> Heard {
        let why = why.into();
        Heard {
            outcome,
            why: (!why.is_empty()).then_some(why),
            tree: Node::default(),
            text: None,
            restart_needed: false,
        }
    }

    /// An answer that already is in the common words: what the standard's
    /// engine gives.
    pub fn common(value: &Value) -> Heard {
        let tree = tree::json(value.to_string().as_bytes());
        match tree {
            Ok(tree) => Heard {
                tree,
                ..Heard::of(Outcome::Done, "")
            },
            Err(why) => Heard::of(Outcome::Broken, why.to_string()),
        }
    }

    pub fn word(&self) -> Word {
        match self.outcome {
            Outcome::Done => Word::Value,
            Outcome::Empty => Word::Empty,
            Outcome::Absent => Word::NotSupported,
            Outcome::LoginRefused | Outcome::NotAllowed | Outcome::Failed => Word::Refused,
            Outcome::Broken | Outcome::Unknown => Word::Broken,
            Outcome::NeedsLogin => Word::NeedsLogin,
            Outcome::Closed => Word::Closed,
            Outcome::Silent => Word::Timeout,
            Outcome::NotAsked => Word::NotAsked,
        }
    }
}

enum Parsed {
    Empty,
    Tree(Box<Node>, Option<String>, Option<String>),
    Unreadable(Unreadable),
}

impl Make {
    /// Judges what a device answered to one of this make's requests.
    pub fn judge(&self, request: &Request, reply: &Reply<'_>) -> Heard {
        let dialect = &self.api.dialect;
        let login = &self.api.login;
        let asks = request.class == Class::Read;
        if request.answer != Answers::Words && (200..300).contains(&reply.status) {
            let whole = match request.answer {
                Answers::Jpeg => reply.body.starts_with(&[0xff, 0xd8]),
                _ => !reply.body.is_empty() && !self.is_in_words(reply),
            };
            if whole {
                return Heard::of(Outcome::Done, "");
            }
        }

        let parsed = parse(dialect, reply);
        let look = Look {
            parsed: &parsed,
            make: self,
        };
        if login.refused.contains(&reply.status) || look.says_any(&login.refused_in_answer) {
            return Heard::of(Outcome::LoginRefused, look.words(reply));
        }
        if login.not_allowed.contains(&reply.status) || look.says_any(&login.not_allowed_in_answer)
        {
            return Heard::of(Outcome::NotAllowed, look.words(reply));
        }
        if dialect.absent.status.contains(&reply.status) || look.says_any(&dialect.absent.codes) {
            return Heard::of(Outcome::Absent, "this device does not have it");
        }
        if let Some(why) = usual(login, reply.status) {
            return Heard::of(why, look.words(reply));
        }
        if !(200..300).contains(&reply.status) {
            return Heard::of(Outcome::Failed, look.words(reply));
        }
        let text = String::from_utf8_lossy(reply.body);
        if dialect
            .refused
            .as_ref()
            .is_some_and(|refused| refused.is_match(&text))
        {
            return Heard::of(Outcome::Failed, look.words(reply));
        }
        if asks {
            self.hear_reading(request, &parsed, look, reply)
        } else {
            let heard = self.hear_order(request, look, &text, reply);
            // What was asked for did not come, whatever the status says: no
            // empty frame, and no page that somebody takes for a picture.
            match (request.answer, heard.outcome) {
                (Answers::Words, _) => heard,
                (Answers::Jpeg, Outcome::Done | Outcome::Unknown) => {
                    Heard::of(Outcome::Broken, "it answered, and not with a picture")
                }
                (_, Outcome::Done | Outcome::Unknown) => {
                    Heard::of(Outcome::Broken, "it answered, and not with a film")
                }
                _ => heard,
            }
        }
    }

    /// Whether what came instead of a film is something to read: an error with
    /// status 200 is not kept as a film of a few hundred bytes.
    fn is_in_words(&self, reply: &Reply<'_>) -> bool {
        // The longest refusal is far shorter, and the shortest film longer.
        const LONGEST: usize = 64 * 1024;
        let kind = reply.kind.to_ascii_lowercase();
        if kind.starts_with("text/") || kind.contains("json") || kind.contains("xml") {
            return true;
        }
        reply.body.len() <= LONGEST
            && (matches!(reply.body.trim_ascii_start().first(), Some(b'{' | b'<'))
                || self
                    .api
                    .dialect
                    .refused
                    .as_ref()
                    .is_some_and(|refused| refused.is_match(&String::from_utf8_lossy(reply.body))))
    }

    fn hear_reading(
        &self,
        request: &Request,
        parsed: &Parsed,
        look: Look<'_>,
        reply: &Reply<'_>,
    ) -> Heard {
        let dialect = &self.api.dialect;
        let (node, text) = match parsed {
            Parsed::Empty if dialect.absent.empty => {
                return Heard::of(Outcome::Absent, "it answered with nothing");
            }
            Parsed::Empty => return Heard::of(Outcome::Empty, "it answered with nothing"),
            Parsed::Unreadable(why) if dialect.absent.broken && is_wrong_language(why) => {
                return Heard::of(Outcome::Absent, why.to_string());
            }
            // "OK" to a question: a search was opened or closed.
            Parsed::Unreadable(why)
                if is_wrong_language(why)
                    && matches!(&dialect.done, Some(Done::Text(done))
                        if done.is_match(&String::from_utf8_lossy(reply.body))) =>
            {
                return Heard::of(Outcome::Done, "");
            }
            Parsed::Unreadable(why) => return Heard::of(Outcome::Broken, why.to_string()),
            Parsed::Tree(node, _, text) => (node.as_ref(), text.clone()),
        };
        // Here `done` is looked at only where it is said: a document of
        // settings does not say "OK" at its end.
        let tests = request.done.as_deref().or(match &dialect.done {
            Some(Done::Fields(tests)) => Some(tests),
            _ => None,
        });
        let failed = tests.is_some_and(|tests| {
            tests
                .iter()
                .any(|(path, good)| look.says(path).is_some_and(|said| !is_one_of(&said, good)))
        });
        if failed {
            return Heard::of(Outcome::Failed, look.words(reply));
        }
        // Where a make says "done" at a place and the answer has neither that
        // nor the data, it is not this make that answered.
        let says_done =
            tests.is_some_and(|tests| tests.iter().any(|(path, _)| look.says(path).is_some()));
        let inside = match &dialect.inside {
            None => Some(node),
            Some(path) => match Path::read(path).ok().and_then(|path| node.find(&path)) {
                Some(inside) if inside.value() == Some(&Value::Null) => None,
                inside => inside,
            },
        };
        match inside {
            Some(inside) => Heard {
                tree: inside.clone(),
                text,
                restart_needed: false,
                ..Heard::of(Outcome::Done, "")
            },
            None if says_done => Heard::of(Outcome::Empty, "it answered without any data"),
            None => Heard::of(
                Outcome::Broken,
                "it answered, and not in the words of this make",
            ),
        }
    }

    fn hear_order(
        &self,
        request: &Request,
        look: Look<'_>,
        text: &str,
        reply: &Reply<'_>,
    ) -> Heard {
        let dialect = &self.api.dialect;
        let tests = match (&request.done, &dialect.done) {
            (Some(tests), _) | (None, Some(Done::Fields(tests))) => tests,
            (None, Some(Done::Text(done))) => {
                return if done.is_match(text) {
                    self.done_with(look)
                } else {
                    Heard::of(
                        Outcome::Unknown,
                        "it answered, and not with the word for success",
                    )
                };
            }
            // No word for success is known: the status is all there is.
            (None, None) => return self.done_with(look),
        };
        let mut good = true;
        for (path, wanted) in tests {
            match look.says(path) {
                Some(said) if is_one_of(&said, wanted) => {}
                Some(_) => return Heard::of(Outcome::Failed, look.words(reply)),
                None => good = false,
            }
        }
        if good {
            self.done_with(look)
        } else {
            Heard::of(Outcome::Unknown, "it did not say whether it did it")
        }
    }

    fn done_with(&self, look: Look<'_>) -> Heard {
        let dialect = &self.api.dialect;
        let tree = match look.parsed {
            Parsed::Tree(node, ..) => {
                let inside = dialect
                    .inside
                    .as_ref()
                    .and_then(|path| Path::read(path).ok())
                    .and_then(|path| node.find(&path));
                inside.unwrap_or(node).clone()
            }
            _ => Node::default(),
        };
        Heard {
            tree,
            restart_needed: look.says_any(&dialect.restart_needed),
            ..Heard::of(Outcome::Done, "")
        }
    }
}

/// The two statuses every web server uses alike, where a file says nothing.
fn usual(login: &Login, status: u16) -> Option<Outcome> {
    match status {
        401 if login.refused.is_empty() => Some(Outcome::LoginRefused),
        403 if login.not_allowed.is_empty() => Some(Outcome::NotAllowed),
        _ => None,
    }
}

fn is_wrong_language(why: &Unreadable) -> bool {
    matches!(why, Unreadable::Not(_) | Unreadable::Page)
}

/// Which language it is, by its first sign: a make that answers in lines
/// answers some questions in JSON. One that answers in JSON or in XML does so
/// always, and what comes in the other is not from it.
fn parse(dialect: &Dialect, reply: &Reply<'_>) -> Parsed {
    let body = reply
        .body
        .strip_prefix(b"\xef\xbb\xbf")
        .unwrap_or(reply.body);
    let body = body.trim_ascii();
    if body.is_empty() {
        return Parsed::Empty;
    }
    if body.len() > tree::MAX_ANSWER {
        return Parsed::Unreadable(Unreadable::TooLarge);
    }
    let language = match body[0] {
        b'{' | b'[' => Language::Json,
        b'<' => Language::Xml,
        _ => dialect.answers,
    };
    let other = match dialect.answers {
        Language::Json => (language != Language::Json).then_some("JSON"),
        Language::Xml => (language != Language::Xml).then_some("XML"),
        Language::Keys => None,
    };
    let is_page = std::str::from_utf8(body).is_ok_and(tree::is_page);
    let read = match language {
        _ if is_page => Err(Unreadable::Page),
        _ if let Some(own) = other => Err(Unreadable::Not(own)),
        Language::Json => tree::json(body).map(|node| (node, None, None)),
        Language::Xml => match std::str::from_utf8(body) {
            Ok(text) => tree::xml(text).and_then(|(root, node)| {
                if root.eq_ignore_ascii_case("html") {
                    return Err(Unreadable::Page);
                }
                Ok((node, Some(root), Some(text.to_string())))
            }),
            Err(_) => Err(Unreadable::Not("XML")),
        },
        // Names in old firmware come in the code page of their country: what
        // is no UTF-8 is shown with a mark and not thrown away.
        Language::Keys => tree::keys(&String::from_utf8_lossy(body), &dialect.strip)
            .map(|node| (node, None, None)),
    };
    match read {
        Ok((node, root, text)) => Parsed::Tree(Box::new(node), root, text),
        Err(why) => Parsed::Unreadable(why),
    }
}

pub(super) fn is_one_of(said_: &str, values: &[Value]) -> bool {
    values
        .iter()
        .filter_map(said)
        .any(|value| value.eq_ignore_ascii_case(said_))
}

#[derive(Clone, Copy)]
struct Look<'p> {
    parsed: &'p Parsed,
    make: &'p Make,
}

impl Look<'_> {
    /// What stands at a path, whose first step may be the name of the root.
    fn says(&self, path: &str) -> Option<String> {
        let Parsed::Tree(node, root, _) = self.parsed else {
            return None;
        };
        let path = Path::read(path).ok()?;
        let value = match root.as_ref().and_then(|root| path.after(root)) {
            Some(below) => node.text_at(&below),
            None => node.text_at(&path),
        };
        value.as_ref().and_then(said)
    }

    fn says_any(&self, tests: &[(String, Vec<Value>)]) -> bool {
        tests
            .iter()
            .any(|(path, values)| self.says(path).is_some_and(|said| is_one_of(&said, values)))
    }

    /// The device's own words, short and in one line, and no secret among them:
    /// some devices repeat in a refusal what they were sent.
    fn words(&self, reply: &Reply<'_>) -> String {
        let text = String::from_utf8_lossy(&reply.body[..reply.body.len().min(64 * 1024)]);
        let text = text.trim();
        let mut said_ = match self.parsed {
            Parsed::Tree(node, ..) => node
                .leaves()
                .into_iter()
                .filter(|(path, _)| {
                    let name = path.rsplit('.').next().unwrap_or(path);
                    if self.make.is_secret(name) {
                        return false;
                    }
                    let name = name.to_lowercase();
                    [
                        "string", "msg", "message", "text", "detail", "error", "reason", "code",
                    ]
                    .iter()
                    .any(|word| name.contains(word))
                })
                .filter_map(|(_, value)| said(value))
                .filter(|text| !text.is_empty())
                .collect::<Vec<_>>()
                .join(", "),
            _ if text.starts_with('<') => String::new(),
            _ if text
                .split(|sign: char| !sign.is_alphanumeric() && sign != '_')
                .any(|word| self.make.is_secret(word)) =>
            {
                String::new()
            }
            _ => text.split_whitespace().collect::<Vec<_>>().join(" "),
        };
        if said_.len() > MAX_SAID {
            let end = (0..=MAX_SAID)
                .rev()
                .find(|at| said_.is_char_boundary(*at))
                .unwrap_or(0);
            said_.truncate(end);
            said_.push('…');
        }
        if said_.is_empty() {
            format!("status {}", reply.status)
        } else if (200..300).contains(&reply.status) {
            said_
        } else {
            format!("status {}: {said_}", reply.status)
        }
    }
}
