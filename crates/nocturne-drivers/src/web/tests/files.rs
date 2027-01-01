//! Every request and every table of the eleven files against what the makers
//! print.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{Map, Value, json};

use super::super::fill::{Ask, Sent};
use super::super::spec::{By, Make};
use super::super::time::Zone;
use super::super::{Outcome, Span, Target, Visit};
use super::bench::{Bench, documented, now, root};
use super::{FILES, make};
use crate::camera::{self, Is, Kind, TOPICS};

const SPAN: (&str, &str) = ("2026-12-25T00:00:00Z", "2026-12-25T23:00:00Z");

fn span() -> Span {
    Span {
        from: SPAN.0.into(),
        to: SPAN.1.into(),
    }
}

/// Central Europe, as the documented answers are set.
pub fn zone() -> Zone {
    super::super::time::Posix::read("CET-1:00:00DST01:00:00,M3.5.0/02:00:00,M10.5.0/03:00:00")
        .expect("a zone")
        .zone()
}

fn expected(id: &str) -> Value {
    let text = std::fs::read_to_string(root().join(format!("{id}.json"))).unwrap_or_default();
    serde_json::from_str(&text).unwrap_or(Value::Null)
}

/// Everything a file reads, out of the documented answers.
fn everything(id: &str) -> Value {
    let make = make(id);
    let mut bench = Bench::new(make.clone());
    bench.know.zone = Some(zone());
    let mut visit = Visit::new(&make, &mut bench);
    visit.zone = Some(zone());
    let target = Target {
        channel: 1,
        ..Target::default()
    };
    let rows =
        |rows: Vec<Map<String, Value>>| Value::Array(rows.into_iter().map(Value::Object).collect());
    let mut all = Map::new();
    let mut reads = Map::new();
    for topic in TOPICS {
        if make.reads.contains_key(topic.name) {
            let reading = now(visit.topic(topic.name, target, Some(&span())));
            reads.insert(topic.name.into(), rows(reading.rows));
        }
    }
    all.insert("reads".into(), reads.into());
    let mut settings = Map::new();
    for property in camera::PROPERTIES {
        for (number, way) in make
            .settings
            .get(property.name)
            .into_iter()
            .flatten()
            .enumerate()
        {
            if way
                .steps
                .iter()
                .any(|step| matches!(step.by, By::Standard(_)))
            {
                continue;
            }
            // Each way alone, also one that stands behind another.
            let mut one = (*make).clone();
            one.settings.insert(property.name.into(), vec![way.clone()]);
            let one = std::sync::Arc::new(one);
            let mut bench = Bench::new(one.clone());
            let mut visit = Visit::new(&one, &mut bench);
            visit.zone = Some(zone());
            let setting = now(visit.setting(property.name, target));
            let name = match number {
                0 => property.name.to_string(),
                number => format!("{} ({number})", property.name),
            };
            assert!(!setting.ours.is_empty(), "{id} {name}: {:?}", setting.why);
            settings.insert(name, setting.ours.into());
        }
    }
    all.insert("settings".into(), settings.into());
    if make.kind == Kind::Recorder {
        all.insert("channels".into(), rows(now(visit.channels()).rows));
    }
    if !make.recordings.is_empty() {
        all.insert(
            "recordings".into(),
            rows(now(visit.recordings(1, &span())).rows),
        );
    }
    all.insert("presets".into(), rows(now(visit.presets(1)).rows));
    all.into()
}

/// The values beside the answers were compared with them by eye, and are
/// written here by `NOCTURNE_WRITE_EXPECTED=1`.
#[test]
fn every_documented_answer_is_read_into_the_common_words() {
    for id in FILES
        .iter()
        .filter(|id| id.contains("hua_") || id.contains("vision_") || id.contains("view_"))
    {
        let told = everything(id);
        if std::env::var_os("NOCTURNE_WRITE_EXPECTED").is_some() {
            let text = serde_json::to_string_pretty(&told).expect("JSON");
            std::fs::write(root().join(format!("{id}.json")), text + "\n").expect("written");
            continue;
        }
        pretty_assertions::assert_eq!(told, expected(id), "{id}");
    }
}

#[test]
fn every_request_has_its_documented_answer_beside_it() {
    let mut count = 0;
    for id in FILES {
        if id.starts_with('_') {
            continue;
        }
        let make = make(id);
        for request in make.api.requests.values() {
            let docs: BTreeSet<Option<String>> = match &make.api.store {
                Some(store) if store.read == request.name => {
                    docs(&make).into_iter().map(Some).collect()
                }
                _ => [None].into(),
            };
            for doc in docs {
                let what = format!("{id}: {} {doc:?}", request.name);
                let answer = documented(id, &request.name, doc.as_deref())
                    .unwrap_or_else(|| panic!("{what} has no documented answer"));
                assert!(answer.source.len() > 3, "{what}: where is it from?");
                assert!(
                    ["doc", "std", "seen"].contains(&answer.mark.as_str()),
                    "{what}"
                );
                let heard = make.judge(
                    request,
                    &super::super::Reply {
                        status: answer.status,
                        kind: &answer.kind,
                        body: &answer.body,
                    },
                );
                if request.name != "listen" {
                    assert_eq!(heard.outcome, Outcome::Done, "{what}: {:?}", heard.why);
                }
                count += 1;
            }
        }
    }
    assert!(count > 250, "only {count}");
}

/// Every document of the store that a file names, for the first camera.
pub fn docs(make: &Make) -> BTreeSet<String> {
    let mut docs = BTreeSet::new();
    let mut take = |text: &str| {
        let channel = make.api.asks_from.to_string();
        docs.insert(text.replace("{channel}", &channel));
    };
    for step in make.settings.values().flatten().flat_map(|way| &way.steps) {
        if let By::Doc(doc) = &step.by {
            take(doc);
        }
    }
    for read in make.reads.values().flatten() {
        for (name, value) in &read.with {
            if name == "doc"
                && let Some(doc) = value.as_str()
            {
                take(doc);
            }
        }
    }
    docs
}

/// Another value that fits, for the test that changes everything once.
fn another(is: Is, old: &Value, choices: &[String]) -> Option<Value> {
    Some(match is {
        Is::Bool => json!(!old.as_bool()?),
        // A zone that exists, in a file that counts them too.
        Is::Whole(-900, _) => json!(if old == &json!(330) { 60 } else { 330 }),
        Is::Whole(_, 60) => json!(60),
        Is::Whole(low, high) => {
            let old = old.as_i64()?;
            json!(if old < high { old + 1 } else { low })
        }
        Is::Number => json!(old.as_f64()? + 5.0),
        Is::Percent => json!(if old.as_f64()? > 50.0 { 0 } else { 100 }),
        Is::Place => json!(0.5),
        Is::Word(_) => json!(
            choices
                .iter()
                .find(|word| Some(word.as_str()) != old.as_str())?
        ),
        Is::Text => json!("a&b=c d%<é>\"'+#"),
        Is::Address => json!("192.0.2.77"),
        Is::List => json!(["192.0.2.9", "192.0.2.10", "192.0.2.11"]),
        Is::Moment => json!("2026-12-25T12:30:00Z"),
        Is::Week => json!([
            {"day": "mon", "from": "08:00", "to": "17:30", "kinds": ["always"]},
            {"day": "sun", "from": "00:00", "to": "24:00", "kinds": ["always"]},
        ]),
        Is::Area => {
            let mut rows = vec!["0".repeat(22); 18];
            rows[2] = format!("{}{}", "1".repeat(3), "0".repeat(19));
            json!(rows)
        }
        Is::Any => return None,
    })
}

/// Every field of every setting is changed once on a camera that keeps what it
/// is told, and read back.
#[test]
fn every_field_is_written_and_read_back_as_it_was_promised() {
    let mut written = BTreeMap::new();
    for id in FILES {
        if id.starts_with('_') {
            continue;
        }
        let make = make(id);
        for (name, ways) in &make.settings {
            let property = camera::property(name).expect("a property");
            for way in ways {
                if way
                    .steps
                    .iter()
                    .any(|step| matches!(step.by, By::Standard(_)))
                {
                    continue;
                }
                let mut one = (*make).clone();
                one.settings.insert(name.clone(), vec![way.clone()]);
                // What it can do is asked of another answer and tried elsewhere.
                one.settings[name][0]
                    .steps
                    .iter_mut()
                    .for_each(|step| step.limits = None);
                let one = std::sync::Arc::new(one);
                let fields: Vec<(String, Vec<String>)> = property
                    .fields
                    .iter()
                    .map(|(field, _)| {
                        let choices = way
                            .steps
                            .iter()
                            .flat_map(|step| &step.keys)
                            .filter(|(key, _)| key == field)
                            .flat_map(|(_, known)| choices(known))
                            .collect();
                        ((*field).to_string(), choices)
                    })
                    .collect();
                for (field, choices) in fields {
                    let mut bench = Bench::new(one.clone());
                    bench.know.zone = Some(zone());
                    let target = Target {
                        channel: 1,
                        ..Target::default()
                    };
                    let mut visit = Visit::new(&one, &mut bench);
                    visit.zone = Some(zone());
                    let now_ = now(visit.setting(name, target));
                    let Some(old) = now_.ours.get(&field) else {
                        continue;
                    };
                    let is = property.field(&field).expect("a field");
                    let value = match field.as_str() {
                        // One of these makes takes no name there, and another
                        // sends only the field of the kind it has.
                        "server" if old == "ntp.example.net" => Some(json!("time.example.net")),
                        "server" => Some(json!("198.51.100.123")),
                        _ => another(is, old, &choices),
                    };
                    let Some(value) = value else {
                        continue;
                    };
                    let what = format!("{id} {} {field}: {old} -> {value}", way.place);
                    let want: Map<String, Value> = [(field.clone(), value)].into_iter().collect();
                    let prepared = match now(visit.prepare(name, target, &want, None)) {
                        Ok(prepared) => prepared,
                        Err(why) => panic!("{what}: {why}"),
                    };
                    assert!(!prepared.already, "{what}");
                    assert_ne!(prepared.before, prepared.after, "{what}");
                    let done = now(visit.write(name, target, &want, prepared.way));
                    assert_eq!(done.outcome, Outcome::Done, "{what}: {:?}", done.why);
                    let after = now(visit.setting(name, target));
                    pretty_assertions::assert_eq!(after.ours, prepared.after, "{what}");
                    // One text holds the zone with its summer: without the one
                    // there are no hours for the other.
                    let gone =
                        name == "time.summer" && field == "enabled" && id.starts_with("hikvision");
                    for (other, before) in &now_.ours {
                        // There the two kinds of rate have a number each, and
                        // the plan showed the other one.
                        let other_number = id.starts_with("hikvision")
                            && (field.as_str(), other.as_str()) == ("rate", "kbps");
                        if *other != field && !gone && !other_number {
                            assert_eq!(after.ours.get(other), Some(before), "{what}: and {other}");
                        }
                    }
                    *written.entry(id).or_insert(0) += 1;
                }
            }
        }
    }
    println!("{written:?}");
    assert!(written["dahua_camera"] > 80, "{written:?}");
    assert!(written["uniview_camera"] > 60, "{written:?}");
    assert!(written["hikvision_camera"] > 30, "{written:?}");
}

fn choices(field: &super::super::spec::Field) -> Vec<String> {
    field
        .table
        .iter()
        .flatten()
        .map(|(ours, _)| ours.clone())
        .collect()
}

#[test]
fn an_order_is_shown_without_what_is_secret() {
    for id in FILES {
        if id.starts_with('_') {
            continue;
        }
        let make = make(id);
        let bench = Bench::new(make.clone());
        for request in make.api.requests.values() {
            if !request
                .placeholders()
                .iter()
                .any(|name| name.starts_with("secret:"))
            {
                continue;
            }
            let mut ask = Ask::new(&request.name).on(1);
            for name in request.placeholders() {
                let (pattern, argument) = name.split_once(':').unwrap_or((&name, &name));
                if let Some(known) = make.values.get(pattern) {
                    ask.values
                        .insert(argument.into(), known.like.clone().into());
                }
            }
            let rendered = make
                .render(crate::camera::Purpose::Change, &ask, &bench.know)
                .unwrap_or_else(|why| panic!("{id}: {why}"));
            assert!(!rendered.shown.contains("12345678"), "{}", rendered.shown);
            assert!(!format!("{rendered:?}").contains("12345678"));
            if let Sent::Text { text, .. } = &rendered.body {
                let sealed = make.api.dialect.encrypt.is_some();
                assert_eq!(text.contains("12345678"), !sealed, "{id} {}", request.name);
            }
        }
    }
}
