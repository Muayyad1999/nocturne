//! Two promises over every method of this feature, whoever builds it.
//!
//! Each delivery has a file here. It asks its methods, in an application whose
//! cameras came with a marked password and a marked user name, and gives the
//! answers back; the two tests below look at all of them.

#[path = "../common/mod.rs"]
mod common;

mod list;
mod s10;
mod s13;
mod s15;
mod s16a;
mod s16b;
mod s17;
mod s18;
mod s19;
mod s20;
mod s21;
mod s22;
mod s23;
mod s24;
mod s25;
mod s26;
mod s27;
mod s31;
mod s8b;
mod s9a;
mod s9b;
mod s9c;

use std::collections::HashSet;

use common::*;
use nocturne_app::AppConfig;
use serde_json::{Value, json};

/// What a method was asked and what it said.
pub struct Asked {
    pub method: &'static str,
    pub answer: Value,
}

/// Every method of this feature that the walk has no answer of, and why.
/// A method that is neither asked nor in here fails the test.
const NOT_ASKED: [(&str, &str); 0] = [];

async fn everything(net: &Net, cameras: &[String]) -> Vec<Asked> {
    let mut all = list::walk(net, cameras).await;
    all.extend(s8b::walk(net, cameras).await);
    all.extend(s9a::walk(net, cameras).await);
    all.extend(s9b::walk(net, cameras).await);
    all.extend(s9c::walk(net, cameras).await);
    all.extend(s10::walk(net, cameras).await);
    all.extend(s13::walk(net, cameras).await);
    all.extend(s15::walk(net, cameras).await);
    all.extend(s16a::walk(net, cameras).await);
    all.extend(s16b::walk(net, cameras).await);
    all.extend(s17::walk(net, cameras).await);
    all.extend(s18::walk(net, cameras).await);
    all.extend(s19::walk(net, cameras).await);
    all.extend(s20::walk(net, cameras).await);
    all.extend(s21::walk(net, cameras).await);
    all.extend(s22::walk(net, cameras).await);
    all.extend(s23::walk(net, cameras).await);
    all.extend(s24::walk(net, cameras).await);
    all.extend(s25::walk(net, cameras).await);
    all.extend(s26::walk(net, cameras).await);
    all.extend(s27::walk(net, cameras).await);
    all.extend(s31::walk(net, cameras).await);
    let asked: HashSet<&str> = all.iter().map(|one| one.method).collect();
    for method in net.app.methods() {
        if method.starts_with("cameras.") {
            assert!(
                asked.contains(method) || NOT_ASKED.iter().any(|(name, _)| *name == method),
                "`{method}` is not walked: ask it in tests/walk/<delivery>.rs"
            );
        }
    }
    all
}

/// Objects of an answer that name a camera.
fn named<'a>(value: &'a Value, cameras: &HashSet<String>, found: &mut Vec<&'a Value>) {
    match value {
        Value::Object(fields) => {
            let names_one = fields
                .get("device_id")
                .and_then(Value::as_str)
                .is_some_and(|id| cameras.contains(id));
            if names_one && fields.contains_key("name") {
                found.push(value);
            }
            for value in fields.values() {
                named(value, cameras, found);
            }
        }
        Value::Array(values) => {
            for value in values {
                named(value, cameras, found);
            }
        }
        _ => {}
    }
}

fn says_where(one: &Value) -> bool {
    let place = &one["where"];
    let line = place.as_str().or_else(|| place["line"].as_str());
    line.is_some_and(|line| !line.trim().is_empty())
}

#[tokio::test]
async fn no_camera_is_named_without_its_place() {
    let net = net();
    let cameras = list::cameras(&net).await;
    let answers = everything(&net, &cameras).await;
    let mut cameras: HashSet<String> = cameras.into_iter().collect();
    // Those that came while walking are cameras like the others.
    for row in net.rpc("cameras.list", json!({})).await["rows"]
        .as_array()
        .unwrap()
    {
        cameras.insert(row["device_id"].as_str().unwrap().into());
    }
    let mut seen = 0;
    for asked in &answers {
        let mut found = Vec::new();
        named(&asked.answer, &cameras, &mut found);
        seen += found.len();
        for one in found {
            assert!(
                says_where(one),
                "`{}` names a camera and not where it is: {one:#}",
                asked.method
            );
        }
    }
    assert!(
        seen >= 10,
        "only {seen} cameras were named: the walk walks nowhere"
    );
}

#[tokio::test]
async fn no_method_event_log_or_file_carries_a_secret() {
    let folder = tempfile::tempdir().unwrap();
    let net = net_in(AppConfig::at(folder.path()));
    let mut events = net.app.subscribe();
    let log = common::logged();
    let cameras = list::cameras(&net).await;
    let answers = everything(&net, &cameras).await;
    for asked in &answers {
        common::no_secret(asked.method, &asked.answer.to_string());
    }
    for method in [
        "jobs.list",
        "audit.list",
        "credentials.list",
        "devices.list",
    ] {
        // The vault says the user name of a login to whoever keeps it; the
        // password it says to nobody.
        let answer = net.rpc(method, json!({})).await.to_string();
        if method == "credentials.list" {
            assert!(!answer.contains(common::PASSWORD), "{method}: {answer}");
        } else {
            common::no_secret(method, &answer);
        }
    }
    tokio::time::sleep(std::time::Duration::from_millis(700)).await;
    let mut heard = 0;
    while let Ok(event) = events.try_recv() {
        heard += 1;
        common::no_secret(&event.topic, &event.payload.to_string());
    }
    assert!(heard > 0);
    common::no_secret("the log", &log.text());
    for file in common::files(folder.path()) {
        let bytes = std::fs::read(&file).unwrap();
        assert!(
            !bytes
                .windows(common::PASSWORD.len())
                .any(|window| window == common::PASSWORD.as_bytes()),
            "the password is in {}",
            file.display()
        );
    }
}
