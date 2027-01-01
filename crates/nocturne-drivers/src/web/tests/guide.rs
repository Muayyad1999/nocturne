//! The chapter on cameras in `docs/profiles.md`: its examples load and do what
//! it says they do, and it explains every key and every word there is.

use std::collections::BTreeMap;

use serde_json::Value;

use super::super::spec::known;
use super::super::{Device, Heard, Outcome, Question, Refusals, Reply, Target, Visit};
use super::bench::now;
use super::files::zone;
use crate::camera::{self, Is, Purpose};
use crate::profile::{Maturity, Origin, Registry};

fn chapter() -> String {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../docs/profiles.md");
    let text = std::fs::read_to_string(path).expect("docs/profiles.md");
    let text = text.replace("\r\n", "\n");
    let (_, chapter) = text
        .split_once("\n## Cameras and recorders: a make is a file\n")
        .expect("the chapter");
    chapter.to_string()
}

/// The fenced blocks: what stands behind the three signs, and the block.
fn blocks(text: &str) -> Vec<(String, String)> {
    let mut all = Vec::new();
    let mut lines = text.lines();
    while let Some(line) = lines.next() {
        let Some(head) = line.strip_prefix("```") else {
            continue;
        };
        let body: Vec<&str> = lines.by_ref().take_while(|line| *line != "```").collect();
        all.push((head.to_string(), body.join("\n")));
    }
    all
}

/// Answers what the guide says it answers, and nothing else.
struct Printed {
    make: std::sync::Arc<super::super::Make>,
    answers: BTreeMap<String, String>,
    logins: Refusals,
}

impl Device for Printed {
    fn refusals(&mut self) -> &mut Refusals {
        &mut self.logins
    }

    async fn ask(&mut self, question: Question, purpose: Purpose) -> Heard {
        let Question::Ours(ask) = question else {
            return Heard::of(Outcome::Absent, "");
        };
        let sent = self
            .make
            .render(purpose, &ask, &Default::default())
            .expect("a request of the guide");
        let doc = ask.values.get("doc").and_then(Value::as_str);
        let name = format!("{}.{}.{}", self.make.id, ask.name, doc.unwrap_or_default());
        let Some(answer) = self.answers.get(&name) else {
            return Heard::of(Outcome::Absent, format!("the guide has no {name}"));
        };
        self.make.judge(
            self.make.request(&sent.name).expect("a request"),
            &Reply {
                status: 200,
                kind: "application/json",
                body: answer.as_bytes(),
            },
        )
    }
}

#[test]
fn every_example_in_the_guide_loads() {
    let chapter = chapter();
    let (mut registry, _) = Registry::builtin();
    let mut answers = BTreeMap::new();
    let (mut files, mut given) = (0, 0);
    for (head, body) in blocks(&chapter) {
        let words: Vec<&str> = head.split(' ').collect();
        match words[..] {
            ["yaml"] => {
                assert!(body.starts_with("# profile\n"), "{body}");
                let platform = registry
                    .add(&body, Origin::User)
                    .unwrap_or_else(|error| panic!("{}", error.problems.join("\n")));
                let make = platform.profile.web.as_ref().expect("a camera's file");
                assert!(!platform.profile.description.is_empty());
                assert_eq!(platform.profile.maturity, Maturity::Experimental);
                assert!(!make.lines().is_empty() || !make.streams.is_empty());
                files += 1;
            }
            ["json", "answer", name] => {
                answers.insert(name.to_string(), body);
            }
            ["json", "gives", name] => {
                let (id, what) = name.split_once('.').expect("a file and a word");
                let platform = registry.get(id).expect(id);
                let make = platform.profile.web.clone().expect(id);
                let mut device = Printed {
                    make: make.clone(),
                    answers: answers.clone(),
                    logins: Refusals::default(),
                };
                let mut visit = Visit::new(&make, &mut device);
                visit.zone = Some(zone());
                let target = Target {
                    channel: 1,
                    ..Target::default()
                };
                let told = if what == "channels" {
                    now(visit.channels())
                        .rows
                        .into_iter()
                        .map(Value::Object)
                        .collect()
                } else if let Some(topic) = camera::topic(what) {
                    let mut rows = now(visit.topic(what, target, None)).rows;
                    if topic.one {
                        Value::Object(rows.remove(0))
                    } else {
                        rows.into_iter().map(Value::Object).collect()
                    }
                } else {
                    Value::Object(now(visit.setting(what, target)).ours)
                };
                let wanted: Value = serde_json::from_str(&body).expect("JSON");
                pretty_assertions::assert_eq!(told, wanted, "{name}");
                given += 1;
            }
            [""] => {}
            _ => panic!("nobody tries a block of `{head}`"),
        }
    }
    assert!(files >= 5 && given >= 5, "{files} files, {given} answers");
}

/// A word of ours with its fields, as the guide lists them.
fn line(name: &str, each: bool, fields: &[(&str, Is)]) -> String {
    let mut line = format!("{name}{}", if each { "*" } else { "" });
    line.push_str(&" ".repeat(24_usize.saturating_sub(line.len())));
    for (field, is) in fields {
        line.push(' ');
        line.push_str(field);
        if let Is::Word(words) = is {
            line.push_str(&match *words {
                words if words == camera::DAYS => "(DAY)".to_string(),
                words if words == camera::WEEKS => "(WEEK)".to_string(),
                words => format!("({})", words.join("|")),
            });
        }
    }
    line
}

#[test]
fn the_guide_explains_every_key_and_every_word() {
    let chapter = chapter();
    let keys = [
        known::FILE,
        known::DETECT,
        known::IDENTITY,
        known::NEW,
        known::PASSWORD,
        known::FIRST_PASSWORD,
        known::WATCHED,
        known::PAGE,
        known::VALUE,
        known::POLICY,
        known::USE_LINE,
        known::API,
        known::PORTS,
        known::LOGIN,
        known::LOCK,
        known::TRIES_LEFT,
        known::LOCKED,
        known::PACE,
        known::CHANNEL,
        known::DIALECT,
        known::ABSENT,
        known::ENCRYPT,
        known::STORE,
        known::REQUEST,
        known::READ,
        known::READ_FIELD,
        known::WAY,
        known::THEN,
        known::CHECK,
        known::WHEN,
        known::PICK,
        known::FIELD,
        known::WEEK_LINES,
        known::WEEK_OBJECTS,
        known::WHICH,
        known::OPERATION,
        known::WATCH,
        known::STREAM,
        known::USE,
        known::LOOK,
        known::EVENT,
        known::EVENT_MAP,
        known::EVENT_STATE,
        known::RECORDING,
        known::UNTIL,
        known::DAYS,
        known::SEARCH,
        known::CHANNELS,
        known::OWN_NETWORK,
        known::LIMITS,
    ];
    // In the text, not only in an example: there it is used, not explained.
    let text: String = chapter
        .split("```")
        .step_by(2)
        .collect::<Vec<_>>()
        .join("\n");
    let marked: std::collections::BTreeSet<&str> = text
        .split('`')
        .skip(1)
        .step_by(2)
        .flat_map(|code| code.split(|sign: char| !sign.is_alphanumeric() && sign != '_'))
        .collect();
    let mut missing: Vec<String> = keys
        .into_iter()
        .flatten()
        .filter(|key| !marked.contains(**key))
        .map(|key| format!("the key `{key}`"))
        .collect();

    let mut words = Vec::new();
    for property in camera::PROPERTIES {
        words.push(line(property.name, property.each_lens, property.fields));
    }
    for topic in camera::TOPICS
        .iter()
        .chain([&camera::CHANNELS, &camera::RECORDINGS])
    {
        words.push(line(topic.name, false, topic.fields));
    }
    for (list, all) in [
        (
            "operations",
            camera::OPERATIONS.iter().map(|(name, _)| *name).collect(),
        ),
        ("use", camera::USES.to_vec()),
        ("streams", camera::STREAMS.to_vec()),
        ("events", camera::EVENTS.to_vec()),
        ("channels.states", camera::CHANNEL_STATES.to_vec()),
        ("channels.reasons", camera::CHANNEL_REASONS.to_vec()),
        ("channels.power", camera::CHANNEL_POWER.to_vec()),
    ] as [(&str, Vec<&str>); 7]
    {
        words.push(format!("{list:<24} {}", all.join(" ")));
    }
    for operation in super::super::standard::OPERATIONS {
        if !marked.contains(operation.name) {
            missing.push(format!("the standard's `{}`", operation.name));
        }
    }
    // A long line goes on under the words of the one above.
    let listed = chapter.replace(&format!("\n{}", " ".repeat(25)), " ");
    missing.extend(
        words
            .into_iter()
            .filter(|line| !listed.contains(&format!("\n{line}\n"))),
    );
    assert!(
        missing.is_empty(),
        "not in the guide:\n{}",
        missing.join("\n")
    );
}
