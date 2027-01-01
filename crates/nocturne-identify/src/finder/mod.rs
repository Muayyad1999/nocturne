//! The makers' own questions: which bytes to send, and what an answer says.
//!
//! Two sorts. A [`Finder`] is one packet to everybody, or to one address after
//! the other; whoever understands it answers. A [`WebQuestion`] is an address
//! only one firmware serves, asked of one device without a login, where the
//! refusal is the answer.
//!
//! Both are data of the packs. Nothing is sent here: whoever has a socket gets
//! a [`Packet`] from [`Finder::question`] and hands every datagram that comes
//! back to [`Finder::read`]. This crate has no source of chance either, so the
//! number a search is known by is handed in.

mod answer;

use std::fmt;
use std::net::IpAddr;

use serde::Serialize;
use serde_json::Value;

use crate::observation::{FIELD_MAX, Observation, PAGE_MAX, cut, text_of};
pub use answer::{ANSWER_MAX, DEPTH_MAX};
use answer::{Content, Width};

/// How long a question may be: one packet that no network has to cut in two.
pub const QUESTION_MAX: usize = 1_400;

/// The number `bytes_are` and the examples of the packs are written with. A
/// real search takes a new one every time.
pub const EXAMPLE_UUID: &str = "7b0a0000-0000-4000-8000-000000000001";

/// A maker's own search.
#[derive(Clone, Debug)]
pub struct Finder {
    pub id: String,
    /// "Dahua's own search".
    pub name: String,
    /// What it finds, for the page that lists every question.
    pub finds: String,
    /// Where it was learnt: the name of a source of the packs.
    pub from: String,
    /// The pack it came with.
    pub pack: String,
    /// Whether it may be sent. One that came with a pack from elsewhere is off
    /// until a person switched it on.
    pub on: bool,
    pub verified: Option<String>,
    pub ask: Ask,
    pub hear: Option<Hear>,
    /// The field that tells one device from another when sixty answer from
    /// the same address, as new cameras do.
    pub one_is: String,
    pub(crate) head: Vec<Head>,
    pub(crate) text: String,
    pub(crate) answer: Answer,
    pub(crate) fields: Vec<(String, Take)>,
    pub(crate) state: Option<StateWords>,
    pub(crate) empty_when: Vec<(String, String)>,
    pub(crate) bytes_are: Vec<u8>,
    pub(crate) example: AnswerExample,
}

/// A question ready to be sent. Whoever sends it needs to know no maker.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Packet {
    pub to: Vec<To>,
    /// The UDP port it goes to.
    pub port: u16,
    /// The address of [`To::Group`].
    pub group: Option<IpAddr>,
    pub bytes: Vec<u8>,
    /// After how many milliseconds the same is sent once more: one packet can
    /// be lost.
    pub again_ms: Vec<u64>,
    /// How long answers are listened for, from the first packet on.
    pub hear_ms: u64,
    /// Where answers come in beside the port it was sent from.
    pub hear: Option<Hear>,
}

/// To whom a finder's packet goes, and how often.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Ask {
    pub udp: u16,
    pub to: Vec<To>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub group: Option<IpAddr>,
    /// After how many milliseconds the same is asked once more: one packet
    /// can be lost.
    pub again_ms: Vec<u64>,
    /// How many seconds answers are waited for.
    pub for_s: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum To {
    /// Everybody who joined the group.
    Group,
    Broadcast,
    /// One address after the other, for networks behind a router.
    OneAddress,
}

/// Where answers come in when they do not come back to the port that asked.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Hear {
    pub udp: u16,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub join: Option<IpAddr>,
    /// Devices say this by themselves, so it is worth listening without
    /// asking.
    pub always: bool,
}

/// A piece of the bytes in front of the text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Head {
    Bytes(Vec<u8>),
    /// The length of the text, in so many bytes.
    Length {
        bytes: usize,
        little: bool,
    },
}

#[derive(Clone, Debug)]
pub(crate) struct Answer {
    pub starts: Vec<u8>,
    pub skip: usize,
    pub form: Form,
    /// What must stand in the answer as it stood in the question.
    pub same: Vec<(String, String)>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Form {
    Json,
    Xml,
    Tlv { number: Width, length: Width },
}

impl Form {
    pub fn tlv(number: &str, length: &str) -> Option<Form> {
        let width = |word: &str| match word {
            "u8" => Some(Width::U8),
            "u16be" => Some(Width::U16Be),
            _ => None,
        };
        Some(Form::Tlv {
            number: width(number)?,
            length: width(length)?,
        })
    }
}

/// Where a field stands in the answer, and what is made of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Take {
    pub from: Spot,
    pub as_: As,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Spot {
    Path(String),
    /// The piece with this number, or else with that one.
    Piece(u16, Option<u16>),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum As {
    Text,
    Mac,
    Number,
    Flag,
}

/// Turns what a device says of its state into a word.
#[derive(Clone, Debug)]
pub(crate) struct StateWords {
    pub at: String,
    pub keep_bits: Option<u64>,
    pub words: Vec<(String, String)>,
}

/// An answer in the pack, and what must be read from it.
#[derive(Clone, Debug)]
pub(crate) struct AnswerExample {
    /// The bytes of an answer, or its text: the head is then built in front.
    pub bytes: Result<Vec<u8>, String>,
    pub gives: Vec<(String, Value)>,
}

/// Why nothing was read from a datagram.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Unread {
    /// Something else that came in on the port.
    NotAnAnswer,
    /// An answer to a question somebody else asked: another computer searches
    /// at the same time, and its answers go to the whole group.
    ToSomebodyElse,
    /// An answer to this question that makes no sense. Worth keeping for
    /// support.
    Broken(String),
}

impl fmt::Display for Unread {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Unread::NotAnAnswer => f.write_str("this is no answer to the question"),
            Unread::ToSomebodyElse => f.write_str("this answers a question somebody else asked"),
            Unread::Broken(why) => write!(f, "the answer cannot be read: {why}"),
        }
    }
}

impl std::error::Error for Unread {}

const UUID: &str = "{uuid}";

/// The field that says which finder a thing has answered.
pub(crate) const SEARCH: &str = "maker.search";

/// A number for a question may hold letters, digits and hyphens. Anything else
/// would change the text it is put into.
fn clean(uuid: &str) -> String {
    uuid.chars()
        .filter(|letter| letter.is_ascii_alphanumeric() || *letter == '-')
        .take(64)
        .collect()
}

impl Finder {
    /// The packet to send. `uuid` has to be a new one for every search, so
    /// that its answers can be told from those of others; a finder that does
    /// not use it ignores it.
    pub fn question(&self, uuid: &str) -> Packet {
        Packet {
            to: self.ask.to.clone(),
            port: self.ask.udp,
            group: self.ask.group,
            bytes: self.bytes(uuid),
            again_ms: self.ask.again_ms.clone(),
            hear_ms: self.ask.for_s * 1_000,
            hear: self.hear,
        }
    }

    fn bytes(&self, uuid: &str) -> Vec<u8> {
        self.with_head(self.text.replace(UUID, &clean(uuid)).as_bytes())
    }

    fn with_head(&self, text: &[u8]) -> Vec<u8> {
        let mut packet = Vec::new();
        for piece in &self.head {
            match piece {
                Head::Bytes(bytes) => packet.extend_from_slice(bytes),
                Head::Length { bytes, little } => {
                    let length = (text.len() as u64).to_le_bytes();
                    let length = &length[..*bytes];
                    if *little {
                        packet.extend_from_slice(length);
                    } else {
                        packet.extend(length.iter().rev());
                    }
                }
            }
        }
        packet.extend_from_slice(text);
        packet
    }

    /// What one datagram says of the device that sent it, as observations made
    /// at `at` over `via`. `uuid` is the one that was asked with. Among them is
    /// `maker.search` with the name of this finder, because answering at all is
    /// a trace of its own. What was heard without asking is marked by the
    /// caller, with [`Observation::announced`].
    pub fn read(
        &self,
        uuid: &str,
        datagram: &[u8],
        at: i64,
        via: &str,
    ) -> Result<Vec<Observation>, Unread> {
        if datagram.len() > ANSWER_MAX {
            return Err(Unread::NotAnAnswer);
        }
        let body = datagram
            .starts_with(&self.answer.starts)
            .then(|| datagram.get(self.answer.skip..))
            .flatten()
            .ok_or(Unread::NotAnAnswer)?;
        // The question itself comes back when it was sent to a group this
        // computer listens to.
        if datagram == self.bytes(uuid) {
            return Err(Unread::NotAnAnswer);
        }
        let content = match self.answer.form {
            Form::Json => answer::json(body),
            Form::Xml => answer::xml(body),
            Form::Tlv { number, length } => answer::tlv(body, number, length),
        }
        .map_err(Unread::Broken)?;
        for (at, wanted) in &self.answer.same {
            let wanted = wanted.replace(UUID, &clean(uuid));
            let said = content.at(at);
            let said = said.as_ref().and_then(|said| text_of(said, FIELD_MAX));
            if said.is_none_or(|said| !said.eq_ignore_ascii_case(&wanted)) {
                return Err(Unread::ToSomebodyElse);
            }
        }

        let mut fields = read_fields(&content, &self.fields);
        if let Some(state) = &self.state
            && let Some(word) = state.word(&content)
        {
            fields.push(("maker.state".to_owned(), Value::from(word)));
        }
        for (field, other) in &self.empty_when {
            let value = |name: &str| {
                fields
                    .iter()
                    .find(|(field, _)| field == name)
                    .map(|f| f.1.clone())
            };
            if value(field).is_some() && value(field) == value(other) {
                fields.retain(|(name, _)| name != field);
            }
        }
        if fields.is_empty() {
            return Err(Unread::Broken("nothing it should say is in it".to_owned()));
        }
        fields.push((SEARCH.to_owned(), Value::from(self.id.as_str())));
        Ok(fields
            .into_iter()
            .map(|(field, value)| Observation::value(&field, value, at, via))
            .collect())
    }

    /// Everything that is wrong with it, found by its own example.
    pub(crate) fn check(&self) -> Vec<String> {
        let mut wrong = Vec::new();
        let packet = self.bytes(EXAMPLE_UUID);
        if packet.is_empty() {
            wrong.push("it asks nothing: `head` and `text` are both empty".to_owned());
        }
        if packet.len() > QUESTION_MAX {
            wrong.push(format!(
                "its question has {} bytes, and one packet carries {QUESTION_MAX}",
                packet.len()
            ));
        }
        if self.bytes_are != packet {
            wrong.push(format!(
                "`bytes_are` says otherwise: with {EXAMPLE_UUID} for {UUID} the question is {}",
                hex::encode(&packet)
            ));
        }
        let comes_back = self
            .answer
            .same
            .iter()
            .any(|(_, wanted)| wanted.contains(UUID));
        if comes_back && !self.text.contains(UUID) {
            wrong.push(format!(
                "the answer should bring back {UUID}, and the question does not send it"
            ));
        }
        let answer = match &self.example.bytes {
            Ok(bytes) => bytes.clone(),
            Err(text) => {
                let text = text.replace(UUID, EXAMPLE_UUID);
                let mut head = self.with_head(text.as_bytes());
                head.truncate(self.answer.skip);
                head.extend_from_slice(text.as_bytes());
                head
            }
        };
        let seen = match self.read(EXAMPLE_UUID, &answer, 0, "") {
            Ok(seen) => seen,
            Err(why) => {
                wrong.push(format!("its example cannot be read: {why}"));
                return wrong;
            }
        };
        for (field, wanted) in &self.example.gives {
            let said = seen.iter().find(|seen| seen.field == *field);
            let same = said
                .is_some_and(|said| text_of(&said.value, FIELD_MAX) == text_of(wanted, FIELD_MAX));
            if !same {
                let said = said.map_or("nothing".to_owned(), |said| said.value.to_string());
                wrong.push(format!(
                    "its example should give {field} = {wanted}, and gives {said}"
                ));
            }
        }
        wrong
    }
}

fn read_fields(content: &Content, fields: &[(String, Take)]) -> Vec<(String, Value)> {
    fields
        .iter()
        .filter_map(|(field, take)| Some((field.clone(), take.read(content)?)))
        .collect()
}

impl Take {
    fn read(&self, content: &Content) -> Option<Value> {
        let value = match &self.from {
            Spot::Path(path) => content.at(path)?,
            Spot::Piece(number, or) => {
                let piece = content.piece(*number).or_else(|| content.piece((*or)?))?;
                if self.as_ == As::Mac {
                    return mac(&hex::encode(piece)).map(Value::from);
                }
                let text = String::from_utf8_lossy(piece);
                Value::from(text.trim_matches(['\0', ' ', '\r', '\n', '\t']))
            }
        };
        let text = text_of(&value, FIELD_MAX)?;
        if text.is_empty() {
            return None;
        }
        match self.as_ {
            As::Text => Some(value),
            As::Mac => mac(&text).map(Value::from),
            As::Number => text.parse::<i64>().ok().map(Value::from),
            As::Flag => match text.to_ascii_lowercase().as_str() {
                "true" | "1" => Some(Value::from(true)),
                "false" | "0" => Some(Value::from(false)),
                _ => None,
            },
        }
    }
}

impl StateWords {
    fn word(&self, content: &Content) -> Option<&str> {
        let value = content.at(&self.at)?;
        let mut text = text_of(&value, FIELD_MAX)?.into_owned();
        if let Some(bits) = self.keep_bits {
            text = (text.parse::<u64>().ok()? & bits).to_string();
        }
        self.words
            .iter()
            .find(|(said, _)| *said == text)
            .map(|(_, word)| word.as_str())
    }
}

/// A MAC address in one spelling, `aa:bb:cc:dd:ee:ff`. `None` for anything
/// that is not one device's: all zeros is what some firmware says before it
/// has read its own, and a group's address belongs to nobody.
pub fn mac(text: &str) -> Option<String> {
    let digits: Vec<u8> = text.bytes().filter(u8::is_ascii_hexdigit).collect();
    let others = text
        .bytes()
        .all(|byte| byte.is_ascii_hexdigit() || matches!(byte, b':' | b'-' | b'.' | b' '));
    if digits.len() != 12 || !others || digits.iter().all(|digit| *digit == b'0') {
        return None;
    }
    let digits = String::from_utf8(digits).ok()?.to_ascii_lowercase();
    let first = u8::from_str_radix(&digits[..2], 16).ok()?;
    if first & 1 == 1 {
        return None;
    }
    let pairs: Vec<&str> = (0..12).step_by(2).map(|at| &digits[at..at + 2]).collect();
    Some(pairs.join(":"))
}

/// An address only one firmware serves, asked of one device over its web port
/// and without a login.
#[derive(Clone, Debug)]
pub struct WebQuestion {
    pub id: String,
    /// The maker whose firmware serves it.
    pub maker: String,
    pub post: bool,
    pub path: String,
    pub body: Option<String>,
    pub from: String,
    pub pack: String,
    pub on: bool,
    pub(crate) fields: Vec<(String, Take)>,
}

impl WebQuestion {
    /// What came back, as fields: the status, the words of the sign-in
    /// question, the page; and what the page says, where the maker answers
    /// this without a login.
    pub fn read(&self, status: u16, realm: Option<&str>, body: &[u8]) -> Vec<(String, Value)> {
        let field = |name: &str| format!("ask.{}.{name}", self.id);
        let mut fields = vec![(field("status"), Value::from(status))];
        if let Some(realm) = realm {
            fields.push((field("realm"), Value::from(cut(realm, FIELD_MAX))));
        }
        let body = &body[..body.len().min(PAGE_MAX)];
        let text = String::from_utf8_lossy(body);
        if !text.trim().is_empty() {
            fields.push((field("body"), Value::from(cut(&text, PAGE_MAX))));
        }
        if (200..300).contains(&status)
            && !self.fields.is_empty()
            && let Ok(content) = answer::json(body)
        {
            fields.extend(read_fields(&content, &self.fields));
        }
        fields
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mac_has_one_spelling_and_belongs_to_one_device() {
        for text in [
            "3C:EF:8C:00:00:01",
            "3c-ef-8c-00-00-01",
            "3cef.8c00.0001",
            "3CEF8C000001",
        ] {
            assert_eq!(mac(text).as_deref(), Some("3c:ef:8c:00:00:01"), "{text}");
        }
        for text in [
            "",
            "3c:ef:8c:00:00",
            "3c:ef:8c:00:00:01:02",
            "00:00:00:00:00:00",
            "ff:ff:ff:ff:ff:ff",
            "01:00:5e:00:00:01",
            "gate 3cef8c000001x",
        ] {
            assert_eq!(mac(text), None, "{text}");
        }
    }

    #[test]
    fn a_number_that_would_change_the_question_does_not_get_into_it() {
        assert_eq!(clean("7b0a-01</Uuid><Password>"), "7b0a-01UuidPassword");
        assert_eq!(clean(&"a".repeat(500)).len(), 64);
    }
}
