//! A camera for the tests. It writes down what it was asked, reads a request
//! the way a device would (and not with the code that wrote it), answers what
//! the maker's document answers, and keeps what it was told.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::Arc;

use super::super::fill::{Know, Rendered, Sent};
use super::super::spec::{Language, Make, Request, Verb};
use super::super::{Device, Heard, Outcome, Question, Refusals, Reply, Standard};
use super::chance::{Dice, spoilt};
use crate::camera::{Class, Purpose};
use serde_json::{Value, json};

pub fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/web")
}

/// One documented answer.
#[derive(Clone, Debug)]
pub struct Documented {
    pub source: String,
    pub mark: String,
    pub status: u16,
    pub kind: String,
    pub body: Vec<u8>,
}

impl Documented {
    pub fn read(text: &str) -> Documented {
        let text = text.replace("\r\n", "\n");
        let (head, body) = text.split_once("\n\n").expect("a head and a body");
        let says = |name: &str| {
            head.lines()
                .find_map(|line| line.strip_prefix(name)?.strip_prefix(": "))
                .map(str::to_string)
        };
        let body = body.strip_suffix('\n').unwrap_or(body);
        let body = match says("body").as_deref() {
            Some("hex") => {
                let digits: String = body.split_whitespace().collect();
                (0..digits.len())
                    .step_by(2)
                    .map(|at| u8::from_str_radix(&digits[at..at + 2], 16).expect("hex"))
                    .collect()
            }
            _ => body.as_bytes().to_vec(),
        };
        Documented {
            source: says("source").expect("says where it is from"),
            mark: says("mark").expect("says how sure it is"),
            status: says("status")
                .and_then(|s| s.parse().ok())
                .expect("a status"),
            kind: says("type").expect("a type"),
            body,
        }
    }
}

fn family(id: &str) -> &'static [&'static str] {
    match id {
        "dahua_camera" => &["dahua_camera", "_dahua"],
        "dahua_recorder" => &["dahua_recorder", "_dahua"],
        "uniview_camera" => &["uniview_camera"],
        "uniview_recorder" => &["uniview_recorder", "uniview_camera"],
        "hikvision_camera" => &["hikvision_camera"],
        "hikvision_recorder" => &["hikvision_recorder", "hikvision_camera"],
        _ => &[],
    }
}

/// The name of a file for a document: `/Channels/{channel}/Media` is
/// `Channels.channel.Media`, and a number is a channel there.
fn is_of(stem: &str, doc: &str) -> bool {
    let (stem, doc): (Vec<&str>, Vec<&str>) = (
        stem.split('.').collect(),
        doc.trim_matches('/').split('/').collect(),
    );
    stem.len() == doc.len()
        && stem.iter().zip(&doc).all(|(stem, doc)| {
            stem == doc
                || stem.strip_prefix("channel").is_some_and(|rest| {
                    doc.strip_suffix(rest)
                        .is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
                })
        })
}

pub fn documented(id: &str, request: &str, doc: Option<&str>) -> Option<Documented> {
    for id in family(id) {
        let dir = root().join(id);
        let one = dir.join(format!("{request}.txt"));
        if let Ok(text) = std::fs::read_to_string(one) {
            return Some(Documented::read(&text));
        }
        for entry in std::fs::read_dir(dir.join(request)).into_iter().flatten() {
            let path = entry.expect("an entry").path();
            let stem = path
                .file_stem()
                .and_then(|stem| stem.to_str())
                .expect("a name");
            if doc.is_some_and(|doc| is_of(stem, doc)) {
                let text = std::fs::read_to_string(&path).expect("readable");
                return Some(Documented::read(&text));
            }
        }
    }
    None
}

/// Undoes `%41`, with nothing of ours.
pub fn undone(text: &str) -> String {
    let bytes = text.as_bytes();
    let (mut at, mut out) = (0, Vec::new());
    while at < bytes.len() {
        if bytes[at] == b'%' {
            out.push(u8::from_str_radix(&text[at + 1..at + 3], 16).expect("two hex digits"));
            at += 3;
        } else {
            out.push(bytes[at]);
            at += 1;
        }
    }
    String::from_utf8(out).expect("UTF-8")
}

/// What a request carries in its line, as the device reads it.
pub fn query(line: &str) -> Vec<(String, String)> {
    line.split_once('?')
        .map(|(_, query)| query)
        .unwrap_or_default()
        .split('&')
        .filter(|pair| !pair.is_empty())
        .map(|pair| {
            let (name, value) = pair.split_once('=').unwrap_or((pair, ""));
            (undone(name), undone(value))
        })
        .collect()
}

#[derive(Clone, Debug)]
pub struct Fixed {
    pub status: u16,
    pub kind: String,
    pub body: String,
}

pub struct Bench {
    pub make: Arc<Make>,
    pub know: Know,
    /// Every request that went out: its name, its line, its body.
    pub sent: Vec<(String, String, String)>,
    pub classes: Vec<Class>,
    pub standards: Vec<(Standard, Purpose)>,
    /// What it answers to a request instead of the documented answer. Several:
    /// one after the other, and the last one from then on.
    pub says: BTreeMap<String, Vec<Fixed>>,
    /// What the standard's engine gives, by operation.
    pub common: BTreeMap<String, Value>,
    pub silent: Vec<String>,
    /// It has none of the maker's own requests, as another make.
    pub other: bool,
    /// Spoils what it answers now and then.
    pub mangle: Option<Dice>,
    /// What was written, by the line that reads it.
    kept: BTreeMap<String, Documented>,
    pub refused: Vec<String>,
    /// How often it refused the login, over every visit.
    pub logins: Refusals,
}

impl Bench {
    pub fn new(make: Arc<Make>) -> Bench {
        let secrets = ["new", "old", "manager", "camera"]
            .map(|name| (name.to_string(), format!("12345678-{name}")))
            .into();
        Bench {
            know: Know {
                secrets: super::super::Hidden(secrets),
                zone: None,
                key: Some(json!({
                    "RSAPublicKeyE": "010001",
                    "RSAPublicKeyN": super::super::seal::tests::N.trim(),
                })),
            },
            make,
            sent: Vec::new(),
            classes: Vec::new(),
            standards: Vec::new(),
            says: BTreeMap::new(),
            common: BTreeMap::new(),
            silent: Vec::new(),
            other: false,
            mangle: None,
            kept: BTreeMap::new(),
            refused: Vec::new(),
            logins: Refusals::default(),
        }
    }

    pub fn answers(&mut self, request: &str, status: u16, body: &str) {
        let kind = if body.trim_start().starts_with('{') {
            "application/json"
        } else if body.trim_start().starts_with('<') {
            "application/xml"
        } else {
            "text/plain"
        };
        self.says
            .entry(request.to_string())
            .or_default()
            .push(Fixed {
                status,
                kind: kind.to_string(),
                body: body.to_string(),
            });
    }

    pub fn count(&self, request: &str) -> usize {
        self.sent
            .iter()
            .filter(|(name, _, _)| name == request)
            .count()
    }

    fn judge(&mut self, request: &Request, answer: &Documented) -> Heard {
        let mut body = answer.body.clone();
        spoilt(&mut self.mangle, &mut body);
        self.make.judge(
            request,
            &Reply {
                status: answer.status,
                kind: &answer.kind,
                body: &body,
            },
        )
    }

    fn hear(&mut self, rendered: &Rendered) -> Heard {
        let make = self.make.clone();
        let request = make.request(&rendered.name).expect("its own request");
        let body = match &rendered.body {
            Sent::Text { text, .. } => text.clone(),
            Sent::File { part } => format!("(file {part:?})"),
            Sent::Nothing { .. } => String::new(),
        };
        self.sent
            .push((rendered.name.clone(), rendered.line.clone(), body.clone()));
        self.classes.push(rendered.class);
        if self.silent.contains(&rendered.name) {
            return Heard::of(Outcome::Silent, "nothing came");
        }
        if self.other {
            return Heard::of(Outcome::Absent, "this device does not have it");
        }
        if let Some(says) = self.says.get_mut(&rendered.name) {
            let fixed = if says.len() > 1 {
                says.remove(0)
            } else {
                says[0].clone()
            };
            return self.judge(
                request,
                &Documented {
                    source: String::new(),
                    mark: String::new(),
                    status: fixed.status,
                    kind: fixed.kind,
                    body: fixed.body.into_bytes(),
                },
            );
        }
        if rendered.name == "set_clock" {
            let time = query(&rendered.line).pop().expect("a time").1;
            self.answers("clock", 200, &format!("result={time}"));
        }
        let doc = self.doc_of(rendered);
        if let Some(store) = &make.api.store {
            if rendered.name == store.write {
                self.keep(rendered, &body);
                let ok = documented(&make.id, &rendered.name, None).expect("an answer to a write");
                return self.judge(request, &ok);
            }
            if rendered.name == store.read
                && let Some(kept) = doc.as_ref().and_then(|doc| self.kept.get(doc)).cloned()
            {
                return self.judge(request, &kept);
            }
        }
        match documented(&make.id, &rendered.name, doc.as_deref()) {
            Some(answer) => self.judge(request, &answer),
            None => panic!("{}: no documented answer to {}", make.id, rendered.line),
        }
    }

    /// Which document a request to the store names.
    fn doc_of(&self, rendered: &Rendered) -> Option<String> {
        match &*self.make.api.store.as_ref()?.read {
            "config" => query(&rendered.line)
                .into_iter()
                .find(|(name, _)| name == "name")
                .map(|(_, doc)| doc),
            _ => ["/LAPI/V1.0", "/ISAPI"]
                .iter()
                .find_map(|before| rendered.line.strip_prefix(before))
                .map(undone),
        }
    }

    fn now(&self, doc: &str) -> Documented {
        let store = self.make.api.store.as_ref().expect("a store");
        self.kept.get(doc).cloned().unwrap_or_else(|| {
            documented(&self.make.id, &store.read, Some(doc))
                .unwrap_or_else(|| panic!("no documented {doc}"))
        })
    }

    fn keep(&mut self, rendered: &Rendered, body: &str) {
        match self.make.api.dialect.answers {
            Language::Keys => {
                assert_eq!(rendered.verb, Verb::Get);
                for (name, value) in query(&rendered.line) {
                    if name == "action" {
                        continue;
                    }
                    let doc = name.split(['.', '[']).next().expect("a name").to_string();
                    let mut there = self.now(&doc);
                    let text = String::from_utf8(there.body.clone()).expect("text");
                    let line = format!("table.{name}=");
                    let mut found = false;
                    let mut lines: Vec<String> = text
                        .lines()
                        .map(|old| {
                            if old.starts_with(&line) {
                                found = true;
                                format!("{line}{value}")
                            } else {
                                old.to_string()
                            }
                        })
                        .collect();
                    if !found {
                        lines.push(format!("{line}{value}"));
                    }
                    there.body = lines.join("\n").into_bytes();
                    self.kept.insert(doc, there);
                }
            }
            Language::Json => {
                let doc = self.doc_of(rendered).expect("a document");
                let mut there = self.now(&doc);
                let mut whole: Value = serde_json::from_slice(&there.body).expect("JSON");
                whole["Response"]["Data"] = serde_json::from_str(body).expect("JSON");
                there.body = whole.to_string().into_bytes();
                self.kept.insert(doc, there);
            }
            _ => {
                let doc = self.doc_of(rendered).expect("a document");
                let mut there = self.now(&doc);
                there.body = body.as_bytes().to_vec();
                self.kept.insert(doc, there);
            }
        }
    }
}

impl Device for Bench {
    fn refusals(&mut self) -> &mut Refusals {
        &mut self.logins
    }

    async fn ask(&mut self, question: Question, purpose: Purpose) -> Heard {
        match question {
            Question::Ours(ask) => match self.make.clone().render(purpose, &ask, &self.know) {
                Ok(rendered) => self.hear(&rendered),
                Err(why) => {
                    self.refused.push(why.to_string());
                    Heard::of(Outcome::NotAsked, why.to_string())
                }
            },
            Question::Standard(standard) => {
                let heard = standard
                    .ops
                    .iter()
                    .find_map(|op| self.common.get(op))
                    .map_or_else(|| Heard::of(Outcome::Absent, ""), Heard::common);
                self.standards.push((standard, purpose));
                heard
            }
        }
    }
}

/// Runs something that waits for nobody.
pub fn now<F: Future>(future: F) -> F::Output {
    let mut future = std::pin::pin!(future);
    let mut context = std::task::Context::from_waker(std::task::Waker::noop());
    match future.as_mut().poll(&mut context) {
        std::task::Poll::Ready(output) => output,
        std::task::Poll::Pending => panic!("something waited, and nothing here makes it wait"),
    }
}
