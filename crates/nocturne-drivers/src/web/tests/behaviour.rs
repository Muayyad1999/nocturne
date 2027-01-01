//! What the runtime promises, whatever the make: tried on the files that ship
//! and on a camera nobody makes.

use std::collections::BTreeMap;
use std::sync::Arc;

use serde_json::{Map, Value, json};
use serde_yaml_ng::Value as Yaml;

use super::super::ask::{Film, MAX_PAGES, MAX_ROWS};
use super::super::deed::{From, Progress, without_login};
use super::super::fill::Sent;
use super::super::spec::{By, Make};
use super::super::{
    Ask, Device, Gap, Outcome, Question, Reading, Refusals, Reply, Span, Standard, Target, Told,
    Visit, Wish, seal,
};
use super::bench::{Bench, documented, now, query};
use super::files::{docs, zone};
use super::refused::{EYE, mistakes};
use super::{FILES, make, registry};
use crate::camera::{Class, PROPERTIES, Purpose, TOPICS, USES, Word};
use crate::profile::{Maturity, Origin, Profile, Registry};

const ONE: Target = Target {
    channel: 1,
    set: 0,
    slot: 0,
};

fn files() -> impl Iterator<Item = &'static str> {
    FILES.into_iter().filter(|id| !id.starts_with('_'))
}

fn day() -> Span {
    Span {
        from: "2026-12-25T00:00:00Z".into(),
        to: "2026-12-25T23:00:00Z".into(),
    }
}

fn want(field: &str, value: Value) -> Map<String, Value> {
    [(field.to_string(), value)].into_iter().collect()
}

fn wish(word: Option<&str>, values: &[(&str, f64)]) -> Wish {
    Wish {
        channel: 1,
        word: word.map(str::to_string),
        values: values
            .iter()
            .map(|(name, value)| ((*name).to_string(), *value))
            .collect(),
    }
}

// ------------------------------------------------------------- what is there

/// A child over its parent by the rule every profile without a `kind` has:
/// maps merge, the rest is replaced, `_extra` is added. Written again here, so
/// that a change to the camera's way of merging shows when it reaches them.
fn laid_over(parent: Yaml, child: Yaml) -> Yaml {
    let (Yaml::Mapping(mut parent), Yaml::Mapping(child)) = (parent, child.clone()) else {
        return child;
    };
    for (key, value) in child {
        let name = key.as_str().expect("a name").to_string();
        if let Some(list) = name.strip_suffix("_extra") {
            let mut all = match parent.remove(list) {
                Some(Yaml::Sequence(all)) => all,
                _ => Vec::new(),
            };
            all.extend(value.as_sequence().expect("a list").clone());
            parent.insert(list.into(), Yaml::Sequence(all));
            continue;
        }
        let value = match parent.remove(&name) {
            Some(there) => laid_over(there, value),
            None => value,
        };
        parent.insert(key, value);
    }
    Yaml::Mapping(parent)
}

#[test]
fn every_profile_that_was_there_loads_to_the_same_value() {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("profiles");
    let mut files: BTreeMap<String, Yaml> = BTreeMap::new();
    for entry in std::fs::read_dir(dir).expect("the profiles") {
        let path = entry.expect("an entry").path();
        if path.extension().is_none_or(|kind| kind != "yaml") {
            continue;
        }
        let text = std::fs::read_to_string(path).expect("readable");
        let yaml: Yaml = serde_yaml_ng::from_str(&text).expect("YAML");
        let id = yaml["id"].as_str().expect("an id").to_string();
        files.insert(id, yaml);
    }
    fn whole(files: &BTreeMap<String, Yaml>, id: &str) -> Yaml {
        let own = files[id].clone();
        match own.get("extends").and_then(Yaml::as_str) {
            Some(parent) => {
                let mut parent = whole(files, parent);
                // No file inherits how far another one was checked.
                parent.as_mapping_mut().expect("a map").remove("maturity");
                laid_over(parent, own)
            }
            None => own,
        }
    }
    let registry = registry();
    let mut cameras = 0;
    let mut others = 0;
    for id in files.keys() {
        let merged = whole(&files, id);
        let platform = registry.get(id).expect(id);
        if merged.get("kind").is_some() {
            cameras += 1;
            assert!(platform.profile.web.is_some(), "{id}");
            continue;
        }
        others += 1;
        let alone: Profile = serde_yaml_ng::from_value(merged).expect(id);
        assert!(platform.profile.web.is_none(), "{id}");
        pretty_assertions::assert_eq!(alone, platform.profile, "{id}");
    }
    assert_eq!(cameras, FILES.len());
    assert!(others >= 9, "{others}");
    for summary in registry.list() {
        let camera = FILES.contains(&summary.id.as_str());
        assert_eq!(summary.kind.is_some(), camera, "{}", summary.id);
        // A file without a kind is listed as it always was.
        let told = serde_json::to_value(&summary).expect("JSON");
        assert_eq!(told.get("kind").is_some(), camera, "{told}");
    }
}

#[test]
fn a_camera_is_never_taken_for_something_with_a_command_line() {
    let (registry, _) = Registry::builtin();
    let mut cameras = 0;
    for platform in registry.platforms() {
        let profile = &platform.profile;
        if profile.web.is_none() {
            continue;
        }
        cameras += 1;
        let id = &profile.id;
        // Detection walks all types, and so do backup, collection and changes.
        assert!(profile.detect.sysobjectid.is_empty(), "{id}");
        assert!(profile.detect.sysdescr.is_empty(), "{id}");
        assert!(profile.detect.banner.is_empty(), "{id}");
        assert!(profile.detect.probes.is_empty(), "{id}");
        assert!(profile.collect.is_empty(), "{id}");
        assert!(!platform.policy().is_read_only("show version"), "{id}");
    }
    assert_eq!(cameras, 11);
}

#[test]
fn each_built_in_file_says_what_it_never_met() {
    for id in files() {
        let registry = registry();
        let platform = registry.get(id).expect(id);
        let make = platform.profile.web.as_ref().expect(id);
        assert_eq!(platform.profile.maturity, Maturity::Community, "{id}");
        assert!(make.proven.is_empty(), "{id}: nobody here has one");
        let maker = id.contains("dahua") || id.contains("uniview") || id.contains("hikvision");
        if maker && id.ends_with("camera") {
            assert!(
                platform
                    .profile
                    .description
                    .contains("Not checked against a real device yet"),
                "{id}"
            );
        }
        // A number out of a manual is this device's only when it says so.
        let lock = make.api.login.lock.as_ref().expect("how it locks");
        assert!(lock.assumed, "{id}: {lock:?}");
    }
}

// ------------------------------------------------------------ a twelfth make

#[test]
fn a_new_make_is_a_file() {
    let dir = tempfile::tempdir().expect("a folder");
    std::fs::write(dir.path().join("acme_eye.yaml"), EYE.as_str()).expect("written");
    let (mut registry, errors) = Registry::builtin();
    assert!(errors.is_empty());
    assert!(registry.load_dir(dir.path()).is_empty());
    let platform = registry.get("acme_eye").expect("it is there");
    let make = platform.profile.web.clone().expect("a camera");

    // Its requests are written as it wants them.
    let mut bench = Bench::new(make.clone());
    bench.know.zone = Some(zone());
    bench.answers(
        "ask",
        200,
        r#"{"ok": true, "type": "Eye 7", "number": "0042", "mac": "A-B-C"}"#,
    );
    bench.answers("ask", 200, r#"{"ok": true, "now": "2026-12-25 09:05:07"}"#);
    bench.answers(
        "ask",
        200,
        r#"{"ok": true, "lens": [{"mirror": 0, "flip": 1}, {"mirror": 1, "flip": 0}]}"#,
    );
    bench.answers("tell", 200, r#"{"ok": true}"#);
    bench.answers("turn", 200, r#"{"ok": true}"#);
    let mut visit = Visit::new(&make, &mut bench);
    visit.zone = Some(zone());

    // Its answers are read into our words.
    let facts = now(visit.topic("facts", ONE, None));
    assert_eq!(facts.word(), Word::Value);
    assert_eq!(facts.rows[0]["model"], "Eye 7");
    assert_eq!(facts.rows[0]["serial"], "0042");
    assert!(facts.rows[0].get("mac").is_none_or(|mac| mac != "A-B-C"));
    let clock = now(visit.topic("clock", ONE, None));
    assert_eq!(clock.rows[0]["now"], "2026-12-25T08:05:07Z");

    // A setting is laid upon what the second lens has, and only that is sent.
    let second = Target { channel: 2, ..ONE };
    let turn = now(visit.setting("picture.turn", second));
    assert_eq!(turn.ours["turn"], "mirror");
    let wanted = want("turn", json!("half"));
    let prepared = now(visit.prepare("picture.turn", second, &wanted, None)).expect("prepared");
    assert_eq!(prepared.sends, ["tell picture"]);
    assert_eq!(prepared.before, want("turn", json!("mirror")));
    assert_eq!(prepared.after, want("turn", json!("half")));
    let written = now(visit.write("picture.turn", second, &wanted, prepared.way));
    assert_eq!(written.outcome, Outcome::Done, "{written:?}");

    // And it turns, and is told to stop.
    let acted = now(visit.act("move", &wish(None, &[("pan", -1.0)])));
    assert_eq!(acted.heard.outcome, Outcome::Done);
    assert!(!acted.stops_itself);
    let Some(Question::Ours(end)) = acted.end else {
        panic!("a movement that does not end by itself has an end");
    };
    let stop = make
        .render(Purpose::Use, &end, &bench.know)
        .expect("written");
    let Sent::Text { text, kind } = stop.body else {
        panic!("it has a body");
    };
    assert_eq!(
        (text.as_str(), kind),
        (r#"{"cmd":9,"fast":0}"#, "application/json")
    );

    let sent: Vec<(&str, &str)> = bench
        .sent
        .iter()
        .map(|(_, line, body)| (line.as_str(), body.as_str()))
        .collect();
    assert_eq!(
        sent,
        [
            ("/v1/ask?what=about", ""),
            ("/v1/ask?what=clock", ""),
            ("/v1/ask?what=picture", ""),
            ("/v1/ask?what=picture", ""),
            ("/v1/tell?lens%5B1%5D.flip=1", ""),
            ("/v1/turn", r#"{"cmd":1,"fast":5}"#),
        ]
    );
}

#[test]
fn a_child_replaces_one_field_and_keeps_the_rest() {
    let child = |more: &str| {
        let (mut registry, _) = Registry::builtin();
        let yaml = format!(
            "id: label\nname: Another label\nextends: dahua_camera\nmaturity: experimental\ndetect: {{identity: {{builder: amcrest, kind: [camera]}}}}\n{more}"
        );
        let platform = registry
            .add(&yaml, Origin::User)
            .unwrap_or_else(|why| panic!("{why:?}"));
        platform.profile.web.clone().expect("a camera")
    };
    let parent = make("dahua_camera");

    // One number of the pace; the others stay the parent's.
    let label = child("api: {pace: {gap_ms: 400}}");
    assert_eq!(label.api.pace.gap_ms, 400);
    assert_eq!(label.api.pace.at_once, parent.api.pace.at_once);
    assert_eq!(label.api.requests.len(), parent.api.requests.len());
    assert_eq!(label.settings.len(), parent.settings.len());
    assert_eq!(label.streams.len(), parent.streams.len());

    // One way of one setting: it stands first and the parent's behind it.
    let doc =
        |make: &Make, property: &str, way: usize| match &make.settings[property][way].steps[0].by {
            By::Doc(doc) => doc.clone(),
            other => panic!("{other:?}"),
        };
    let label =
        child("settings: {picture.sharp: [{doc: Sharp, keys: {sharpness: \"Sharp[{index}]\"}}]}");
    assert_eq!(doc(&label, "picture.sharp", 0), "Sharp");
    assert_eq!(doc(&label, "picture.sharp", 1), "VideoInSharpness");
    assert_eq!(doc(&label, "picture.look", 0), "VideoColor");

    // `only` drops the parent's ways of this one setting.
    let label = child(
        "settings: {picture.sharp: [{doc: Sharp, keys: {sharpness: \"Sharp[{index}]\"}, only: true}]}",
    );
    assert_eq!(label.settings["picture.sharp"].len(), 1);
    assert_eq!(
        label.settings["picture.look"].len(),
        parent.settings["picture.look"].len()
    );

    // Patterns are added and not replaced.
    let label = child("policy: {use: ['^GET /cgi-bin/other\\.cgi$']}");
    assert_eq!(label.policy.uses.len(), parent.policy.uses.len() + 1);
    // What a file proved and how sure it is, is its own.
    assert!(label.proven.is_empty());
}

#[test]
fn a_camera_does_not_inherit_from_a_command_line_nor_the_other_way_round() {
    let told = mistakes(
        "id: x\nname: X\nkind: camera\nextends: cisco_ios\ndetect: {identity: {speaks: rtsp, kind: [camera]}}",
    );
    assert!(told[0].contains("describes a command line"), "{told:?}");
    let told = mistakes("id: x\nname: X\nextends: dahua_camera\ncli: {prompt: '^x>$'}");
    assert!(
        told.iter().any(|line| line.starts_with("cli: unknown key")),
        "{told:?}"
    );
}

// --------------------------------------------------- what is written, and how

#[test]
fn a_field_the_device_did_not_send_is_never_written_back() {
    // Old firmware without the field: the plan says so, and nothing is sent.
    let make = make("dahua_camera");
    let mut bench = Bench::new(make.clone());
    bench.answers(
        "config",
        200,
        "table.VideoColor[0][0].Brightness=50\ntable.VideoColor[0][0].Contrast=50",
    );
    let mut visit = Visit::new(&make, &mut bench);
    let setting = now(visit.setting("picture.look", ONE));
    assert_eq!(
        setting.ours,
        json!({"brightness": 50, "contrast": 50})
            .as_object()
            .cloned()
            .unwrap()
    );
    let why = now(visit.prepare("picture.look", ONE, &want("gamma", json!(20)), None))
        .expect_err("it has no gamma");
    assert!(why.contains("gamma"), "{why}");
    let written = now(visit.write("picture.look", ONE, &want("gamma", json!(20)), 0));
    assert_eq!(
        (written.outcome, written.sent),
        (Outcome::NotAsked, 0),
        "{written:?}"
    );
    // The one it has goes alone.
    let written = now(visit.write("picture.look", ONE, &want("contrast", json!(60)), 0));
    assert_eq!(
        (written.outcome, written.sent),
        (Outcome::Done, 1),
        "{written:?}"
    );
    let (_, line, _) = bench.sent.last().expect("it was sent");
    assert_eq!(
        line,
        "/cgi-bin/configManager.cgi?action=setConfig&VideoColor[0][0].Contrast=60"
    );
}

/// The test's camera with pieces of its file replaced.
fn eye_with(changes: &[(&str, &str)]) -> Arc<Make> {
    let mut yaml = EYE.clone();
    for (old, new) in changes {
        assert_eq!(yaml.matches(old).count(), 1, "`{old}`");
        yaml = yaml.replace(old, new);
    }
    let (mut registry, _) = Registry::builtin();
    let platform = registry
        .add(&yaml, Origin::User)
        .unwrap_or_else(|error| panic!("{}", error.problems.join("\n")));
    platform.profile.web.clone().expect("a camera's file")
}

#[test]
fn the_next_way_is_tried_when_the_device_lacks_the_first_and_never_after_a_refusal() {
    let make = eye_with(&[(
        r#"[{doc: lenses, keys: {text: "lens[{index}].name"}}]"#,
        r#"[{doc: lenses, keys: {text: "lens[{index}].name"}}, {doc: titles, keys: {text: "title[{index}]"}}]"#,
    )]);
    let asked = |status: u16| {
        let mut bench = Bench::new(make.clone());
        bench.answers("ask", status, r#"{"ok": false}"#);
        bench.answers("ask", 200, r#"{"ok": true, "title": ["Gate"]}"#);
        let setting = now(Visit::new(&make, &mut bench).setting("name.channel", ONE));
        (setting, bench.count("ask"))
    };
    let (there, questions) = asked(404);
    assert_eq!(
        (there.word, there.way, questions),
        (Word::Value, Some(1), 2)
    );
    assert_eq!(there.ours["text"], "Gate");
    assert_eq!(there.gaps.len(), 1, "what the first said is not hidden");
    // A wrong login asked twice is the second of the three that lock it.
    for status in [401, 403, 500, 200] {
        let (refused, questions) = asked(status);
        assert_eq!((refused.word, questions), (Word::Refused, 1), "{status}");
    }
}

#[test]
fn what_nobody_here_knows_goes_back_as_it_came() {
    // A make that wants the whole thing back: a field of a firmware nobody has
    // seen must not be lost.
    let make = make("uniview_camera");
    let mut bench = Bench::new(make.clone());
    let body = r#"{"Response":{"ResponseURL":"/x","ResponseCode":0,"StatusCode":0,"Data":{"Brightness":128,"Contrast":128,"Saturation":130,"Sharpness":153,"ImageRotation":0,"FutureThing":{"Deep":[1,2,{"x":null}]}}}}"#;
    bench.answers("get_thing", 200, body);
    bench.answers(
        "put_thing",
        200,
        r#"{"Response":{"ResponseCode":0,"StatusCode":0,"Data":null}}"#,
    );
    let mut visit = Visit::new(&make, &mut bench);
    let written = now(visit.write("picture.look", ONE, &want("contrast", json!(100)), 0));
    assert_eq!(written.outcome, Outcome::Done, "{written:?}");
    let (_, line, body) = bench.sent.last().expect("it was sent");
    assert_eq!(line, "/LAPI/V1.0/Channels/0/Image/Enhance");
    let sent: Value = serde_json::from_str(body).expect("JSON");
    assert_eq!(sent["Contrast"], 255);
    assert_eq!(sent["Brightness"], 128);
    assert_eq!(sent["FutureThing"], json!({"Deep": [1, 2, {"x": null}]}));

    let make = super::make("hikvision_camera");
    let mut bench = Bench::new(make.clone());
    let before = "<?xml version=\"1.0\"?>\n<Time version=\"2.0\" xmlns=\"http://www.example.com/ver20\">\n<!-- kept -->\n<timeMode>NTP</timeMode><localTime>2026-12-25T10:05:07+01:00</localTime><new a=\"1\">&lt;x&gt;</new><timeZone>CST-1:00:00</timeZone></Time>";
    bench.answers("get_thing", 200, before);
    let mut visit = Visit::new(&make, &mut bench);
    let written = now(visit.write("time.zone", ONE, &want("offset_min", json!(120)), 0));
    assert_eq!(written.sent, 1, "{written:?}");
    let (_, _, body) = bench.sent.last().expect("it was sent");
    assert_eq!(*body, before.replace("CST-1:00:00", "CST-2:00:00"));
}

#[test]
fn channel_one_is_nought_where_the_make_counts_so() {
    let line = |id: &str, request: &str, channel: u32| {
        let make = make(id);
        let bench = Bench::new(make.clone());
        let ask = Ask::new(request).on(channel).with("stream", 0);
        make.render(Purpose::Read, &ask, &bench.know)
            .or_else(|_| make.render(Purpose::Use, &ask, &bench.know))
            .map(|rendered| rendered.line)
            .map_err(|why| why.to_string())
    };
    // One maker, two ways of counting: the camera from 0, the recorder from 1.
    assert_eq!(
        line("uniview_camera", "limits", 1).as_deref(),
        Ok("/LAPI/V1.0/Channels/0/Media/Video/Capabilities")
    );
    assert_eq!(
        line("uniview_recorder", "limits", 1).as_deref(),
        Ok("/LAPI/V1.0/Channels/1/Media/Video/Capabilities")
    );
    assert_eq!(
        line("dahua_recorder", "still", 3).as_deref(),
        Ok("/cgi-bin/snapshot.cgi?channel=3")
    );
    assert_eq!(
        line("hikvision_recorder", "still", 12).as_deref(),
        Ok("/ISAPI/Streaming/channels/1201/picture")
    );
    // The same place in an answer that counts from 0.
    let make = make("dahua_recorder");
    let mut bench = Bench::new(make.clone());
    bench.answers(
        "config",
        200,
        "table.ChannelTitle[0].Name=Gate\ntable.ChannelTitle[1].Name=Yard",
    );
    let mut visit = Visit::new(&make, &mut bench);
    let second = Target { channel: 2, ..ONE };
    assert_eq!(
        now(visit.setting("name.channel", second)).ours["text"],
        "Yard"
    );
    // There is no camera 0, and a make's word for "all" is not reached.
    for none in [0, 1_025, u32::MAX] {
        let told = line("dahua_recorder", "still", none).expect_err("no such camera");
        assert!(told.contains("between 1 and 1024"), "{told}");
    }
}

#[test]
fn a_camera_with_the_highest_number_there_is_is_no_fault_of_ours() {
    let make = make("dahua_recorder");
    let mut bench = Bench::new(make.clone());
    bench.answers(
        "channel_names",
        200,
        "table.ChannelTitle[0].Name=Gate\ntable.ChannelTitle[4294967295].Name=Yard",
    );
    bench.answers(
        "channel_state",
        200,
        r#"{"states": [{"channel": 0, "connectionState": "Connected"}, {"channel": 4294967295, "connectionState": "Connected"}]}"#,
    );
    let rows = now(Visit::new(&make, &mut bench).channels()).rows;
    assert!(rows.iter().any(|row| row["index"] == 1), "{rows:?}");
    assert!(rows.iter().all(|row| row["index"] != 0), "{rows:?}");
}

#[test]
fn an_error_inside_a_good_answer_is_an_error() {
    let judge = |id: &str, request: &str, body: &str| {
        let make = make(id);
        let kind = "text/plain";
        make.judge(
            make.request(request).expect(request),
            &Reply {
                status: 200,
                kind,
                body: body.as_bytes(),
            },
        )
    };
    let dahua = judge("dahua_camera", "set_config", "Error\nBad Request!");
    assert_eq!(dahua.outcome, Outcome::Failed);
    assert_eq!(
        judge("dahua_camera", "model", "Error\nNo such thing").outcome,
        Outcome::Failed
    );
    // A refusal is not kept as a film of fourteen bytes.
    let dahua = make("dahua_camera");
    for (kind, body, outcome) in [
        ("application/octet-stream", "DHAV and so on", Outcome::Done),
        (
            "application/octet-stream",
            "Error\r\nBad Request!",
            Outcome::Failed,
        ),
        ("TEXT/plain", "Error\r\nBad Request!", Outcome::Failed),
        (
            "application/json",
            r#"{"error": {"code": 1}}"#,
            Outcome::Broken,
        ),
        ("", r#" {"error": {"code": 1}}"#, Outcome::Broken),
        ("video/mp4", "<html>Login</html>", Outcome::Broken),
    ] {
        let heard = dahua.judge(
            dahua.request("fetch").expect("a request for film"),
            &Reply {
                status: 200,
                kind,
                body: body.as_bytes(),
            },
        );
        assert_eq!(heard.outcome, outcome, "{kind} {body}");
    }
    let dahua = judge("dahua_camera", "set_config", "Error\nBad Request!");
    assert_eq!(dahua.outcome, Outcome::Failed);
    // Neither success nor an error: nobody knows.
    assert_eq!(
        judge("dahua_camera", "set_config", "<html>Welcome</html>").outcome,
        Outcome::Unknown
    );
    assert_eq!(
        judge("dahua_camera", "set_config", "OK\r\n").outcome,
        Outcome::Done
    );

    let says = |response: u32, status: u32| {
        format!(
            r#"{{"Response":{{"ResponseCode":{response},"StatusCode":{status},"ResponseString":"x","Data":{{"a":1}}}}}}"#
        )
    };
    assert_eq!(
        judge("uniview_camera", "put_thing", &says(0, 0)).outcome,
        Outcome::Done
    );
    for (response, status) in [(1, 0), (0, 1), (2, 2)] {
        let heard = judge("uniview_camera", "put_thing", &says(response, status));
        assert_eq!(heard.outcome, Outcome::Failed, "{response} {status}");
        let heard = judge("uniview_camera", "limits", &says(response, status));
        assert_eq!(heard.outcome, Outcome::Failed, "{response} {status}");
    }
    assert_eq!(
        judge("uniview_camera", "put_thing", &says(3, 0)).outcome,
        Outcome::NotAllowed
    );
    assert_eq!(
        judge("uniview_camera", "put_thing", &says(0, 11)).outcome,
        Outcome::LoginRefused
    );
    assert_eq!(
        judge("uniview_camera", "limits", &says(4, 0)).outcome,
        Outcome::Absent
    );

    let says = |code: u32, sub: &str| {
        format!(
            "<ResponseStatus><statusCode>{code}</statusCode><statusString>x</statusString><subStatusCode>{sub}</subStatusCode></ResponseStatus>"
        )
    };
    assert_eq!(
        judge("hikvision_camera", "put_thing", &says(1, "ok")).outcome,
        Outcome::Done
    );
    assert_eq!(
        judge("hikvision_camera", "put_thing", &says(4, "badXmlFormat")).outcome,
        Outcome::Failed
    );
    assert_eq!(
        judge("hikvision_camera", "get_thing", &says(4, "notSupport")).outcome,
        Outcome::Absent
    );
    let restart = judge("hikvision_camera", "put_thing", &says(7, "rebootRequired"));
    assert_eq!(
        (restart.outcome, restart.restart_needed),
        (Outcome::Done, true)
    );

    // A recorder that takes a list says for each camera how it went.
    let add = |code: u32| {
        judge(
            "dahua_recorder",
            "channel_add",
            &format!(r#"{{"group":[{{"cameras":[{{"uniqueChannel":3,"failedCode":{code}}}]}}]}}"#),
        )
        .outcome
    };
    assert_eq!((add(0), add(1)), (Outcome::Done, Outcome::Failed));
}

#[test]
fn a_local_time_and_utc_give_the_same_moment() {
    // A winter's morning and a summer's in Central Europe, in the spelling of
    // each make.
    for (local, utc, epoch, offset) in [
        (
            "2026-12-25 09:05:07",
            "2026-12-25T08:05:07Z",
            1_798_185_907_i64,
            "+01:00",
        ),
        (
            "2026-07-25 10:05:07",
            "2026-07-25T08:05:07Z",
            1_784_966_707,
            "+02:00",
        ),
    ] {
        let clock = |id: &str, request: &str, body: String| {
            let make = make(id);
            let mut bench = Bench::new(make.clone());
            bench
                .common
                .insert("GetSystemDateAndTime".into(), json!({}));
            bench.answers(request, 200, &body);
            let mut visit = Visit::new(&make, &mut bench);
            visit.zone = Some(zone());
            now(visit.topic("clock", ONE, None)).rows[0]["now"].clone()
        };
        assert_eq!(
            clock("dahua_camera", "clock", format!("result={local}")),
            utc
        );
        assert_eq!(
            clock(
                "uniview_camera",
                "get_thing",
                format!(
                    r#"{{"Response":{{"ResponseCode":0,"StatusCode":0,"Data":{{"TimeZone":"GMT+01:00","DeviceTime":{epoch}}}}}}}"#
                )
            ),
            utc
        );
        let iso = local.replace(' ', "T");
        for written in [format!("{iso}{offset}"), iso.clone()] {
            assert_eq!(
                clock(
                    "hikvision_camera",
                    "get_thing",
                    format!("<Time><localTime>{written}</localTime></Time>")
                ),
                utc,
                "{written}"
            );
        }
    }
    // Without the zone a local time is not called UTC.
    let make = make("dahua_camera");
    let mut bench = Bench::new(make.clone());
    let mut visit = Visit::new(&make, &mut bench);
    let told = now(visit.topic("clock", ONE, None)).rows[0]["now"].clone();
    assert!(!told.as_str().expect("a text").ends_with('Z'), "{told}");
    // And no time is written in a zone nobody knows.
    let ask = Ask::new("set_clock").with("time", "2026-12-25T08:05:07Z");
    let why = make
        .render(Purpose::Change, &ask, &bench.know)
        .expect_err("no zone");
    assert!(why.to_string().contains("time zone is not known"), "{why}");
}

/// The values of a request for its placeholders: what fits, and what is told.
fn filled(make: &Make, name: &str, told: &[(&str, Value)]) -> Ask {
    let request = make.request(name).expect(name);
    let mut ask = Ask::new(name).on(1);
    for hole in request.placeholders() {
        let (pattern, argument) = hole.split_once(':').unwrap_or((&hole, &hole));
        if let Some(known) = make.values.get(pattern) {
            ask.values
                .insert(argument.into(), known.like.clone().into());
        }
    }
    for (name, value) in told {
        ask.values.insert((*name).into(), value.clone());
    }
    ask
}

fn texts_in(value: &Value, into: &mut Vec<Value>) {
    match value {
        Value::Object(map) => map.values().for_each(|value| texts_in(value, into)),
        Value::Array(list) => list.iter().for_each(|value| texts_in(value, into)),
        other => into.push(other.clone()),
    }
}

/// What the camera reads out of a request: every value it carries, decoded by
/// other means than those that wrote it.
fn as_the_camera_reads_it(id: &str, make: &Make, ask: &Ask, bench: &Bench) -> Vec<Value> {
    let rendered = make
        .render(Purpose::Change, ask, &bench.know)
        .unwrap_or_else(|why| panic!("{id}: {why}"));
    let mut read: Vec<Value> = query(&rendered.line)
        .into_iter()
        .map(|(_, value)| Value::from(value))
        .collect();
    if let Sent::Text { text, kind } = &rendered.body {
        match *kind {
            "application/json" => {
                let mut body: Value = serde_json::from_str(text).expect("JSON");
                // The key it gave comes back with what was sealed by it.
                let encrypts = make.api.dialect.encrypt.as_ref().filter(|_| {
                    let request = make.request(&ask.name).expect("a request");
                    request
                        .placeholders()
                        .iter()
                        .any(|hole| hole.starts_with("secret:"))
                });
                if let Some(encrypt) = encrypts {
                    let key = body
                        .as_object_mut()
                        .expect("a map")
                        .remove(&encrypt.send_key_as);
                    assert!(key.is_some(), "{id}: without its key it cannot open it");
                }
                let mut texts = Vec::new();
                texts_in(&body, &mut texts);
                if make.api.dialect.encrypt.is_some() {
                    for sealed in texts
                        .iter()
                        .filter_map(Value::as_str)
                        .filter(|text| text.len() > 100)
                    {
                        let opened = String::from_utf8(seal::tests::open(sealed));
                        read.push(opened.expect("UTF-8").into());
                    }
                }
                read.extend(texts);
            }
            _ => read.push(Value::from(text.clone())),
        }
    }
    read
}

#[test]
fn a_password_of_digits_stays_a_text() {
    let mut seen = 0;
    for id in files() {
        let make = make(id);
        for request in make.api.requests.values() {
            let secrets: Vec<String> = request
                .placeholders()
                .into_iter()
                .filter_map(|hole| hole.strip_prefix("secret:").map(str::to_string))
                .collect();
            if secrets.is_empty() {
                continue;
            }
            let mut bench = Bench::new(make.clone());
            for secret in &secrets {
                bench
                    .know
                    .secrets
                    .0
                    .insert(secret.clone(), "12345678".into());
            }
            let ask = filled(&make, &request.name, &[]);
            let read = as_the_camera_reads_it(id, &make, &ask, &bench);
            let texts = read
                .iter()
                .filter(|value| **value == json!("12345678"))
                .count();
            assert_eq!(texts, secrets.len(), "{id} {}: {read:?}", request.name);
            assert!(!read.contains(&json!(12_345_678)), "{id} {}", request.name);
            seen += 1;
        }
    }
    assert!(seen >= 8, "{seen}");
}

#[test]
fn every_odd_sign_is_written_as_the_make_wants_it() {
    const NAME: &str = "a&b=c d%41<é>\"'+#;/?\\ ]]>";
    const PASSWORD: &str = "p&q=r%20s+t\"u'v<w>\\é#;/?";
    const LOGIN: &str = "First.Last-2@x_y";
    let moment = json!("2026-11-03T22:45:09Z");
    let (mut names, mut passwords, mut logins, mut times) = (0, 0, 0, 0);
    for id in files() {
        let make = make(id);
        let mut bench = Bench::new(make.clone());
        bench.know.zone = Some(zone());
        for secret in ["new", "old", "manager", "camera"] {
            bench.know.secrets.0.insert(secret.into(), PASSWORD.into());
        }
        // Requests of their own.
        for request in make.api.requests.values() {
            let holes = request.placeholders();
            let holds = |start: &str| holes.iter().any(|hole| hole.starts_with(start));
            if !(holds("secret:") || holds("user")) {
                continue;
            }
            let ask = filled(
                &make,
                &request.name,
                &[("user", LOGIN.into()), ("manager", LOGIN.into())],
            );
            let read = as_the_camera_reads_it(id, &make, &ask, &bench);
            if holds("secret:") {
                assert!(
                    read.contains(&json!(PASSWORD)),
                    "{id} {}: {read:?}",
                    request.name
                );
                passwords += 1;
            }
            if holds("user") {
                assert!(
                    read.contains(&json!(LOGIN)),
                    "{id} {}: {read:?}",
                    request.name
                );
                logins += 1;
            }
        }
        // A name in a setting, and a time. The camera keeps what it is told.
        for (property, field, value) in [
            ("name.channel", "text", json!(NAME)),
            ("name.device", "text", json!(NAME)),
            ("time.now", "now", moment.clone()),
        ] {
            let mut one = (*make).clone();
            let Some(ways) = one.settings.get_mut(property) else {
                continue;
            };
            ways.retain(|way| {
                !way.steps
                    .iter()
                    .any(|step| matches!(step.by, By::Standard(_)))
            });
            if ways.is_empty() {
                continue;
            }
            let one = Arc::new(one);
            let mut bench = Bench::new(one.clone());
            bench.know.zone = Some(zone());
            let mut visit = Visit::new(&one, &mut bench);
            visit.zone = Some(zone());
            let written = now(visit.write(property, ONE, &want(field, value.clone()), 0));
            assert_eq!(
                written.outcome,
                Outcome::Done,
                "{id} {property}: {written:?}"
            );
            let there = now(visit.setting(property, ONE));
            assert_eq!(there.ours[field], value, "{id} {property}");
            match field {
                "now" => times += 1,
                _ => names += 1,
            }
        }
    }
    assert!(names >= 6 && times >= 6, "{names} names, {times} times");
    assert!(
        passwords >= 8 && logins >= 8,
        "{passwords} passwords, {logins} logins"
    );
    // A sign that would begin a second line is no name.
    let make = make("uniview_camera");
    let mut bench = Bench::new(make.clone());
    let mut visit = Visit::new(&make, &mut bench);
    let two = now(visit.prepare("name.channel", ONE, &want("text", json!("a\nb")), None));
    assert!(two.expect_err("one line").contains("one line"));
}

// ---------------------------------------------------------- what is not done

#[test]
fn a_sealed_password_says_which_key_is_asked_for_first() {
    let camera = make("uniview_camera");
    assert_eq!(camera.key_request("password"), Some("public_key"));
    assert_eq!(camera.key_request("account_add"), Some("public_key"));
    assert_eq!(
        camera.key_request("reboot"),
        None,
        "there is no secret in it"
    );
    assert_eq!(camera.key_request("nothing"), None);
    assert_eq!(make("dahua_camera").key_request("password"), None);
    // The documented answer to that request is a key as it is.
    let mut bench = Bench::new(camera.clone());
    let heard = now(bench.ask(Question::Ours(Ask::new("public_key")), Purpose::Read));
    bench.know.key = Some(heard.tree.as_json());
    let ask = filled(&camera, "password", &[]);
    camera
        .render(Purpose::Change, &ask, &bench.know)
        .expect("sealed");
    // Without one nothing goes out, and least of all the plain text.
    bench.know.key = None;
    let why = camera
        .render(Purpose::Change, &ask, &bench.know)
        .expect_err("no key");
    assert!(!why.to_string().contains("12345678"), "{why}");
}

#[test]
fn where_the_standard_has_its_own_accounts_nothing_of_it_is_signed() {
    let mut own = 0;
    for id in files() {
        let make = make(id);
        if !make.api.login.own_onvif_accounts {
            continue;
        }
        own += 1;
        // A camera that has none of its maker's requests: every way is tried,
        // to the last, and the last ones are the standard's.
        let mut bench = Bench::new(make.clone());
        bench.other = true;
        let mut visit = Visit::new(&make, &mut bench);
        visit.zone = Some(zone());
        let mut told = Vec::new();
        for topic in TOPICS {
            told.extend(now(visit.topic(topic.name, ONE, Some(&day()))).gaps);
        }
        told.extend(now(visit.channels()).gaps);
        told.extend(now(visit.recordings(1, &day())).gaps);
        for property in PROPERTIES {
            told.extend(now(visit.setting(property.name, ONE)).gaps);
            for way in 0..make.settings.get(property.name).map_or(0, Vec::len) {
                let wanted = Map::new();
                let _ = now(visit.write(property.name, ONE, &wanted, way));
                let field = property.fields[0].0;
                let _ = now(visit.write(property.name, ONE, &want(field, json!(1)), way));
            }
        }
        for operation in make.operations.keys() {
            for joins in [None, Some("dahua"), Some("axis")] {
                let mut values: BTreeMap<String, Value> = make
                    .values
                    .iter()
                    .map(|(name, known)| (name.clone(), known.like.clone().into()))
                    .collect();
                values.insert("number".into(), json!(3));
                let _ = now(visit.operate(
                    operation,
                    &Told {
                        channel: Some(1),
                        values,
                        joins: joins.map(str::to_string),
                    },
                ));
            }
        }
        for word in USES {
            let all = [
                ("pan", 1.0),
                ("preset", 3.0),
                ("output", 1.0),
                ("focus", 0.5),
                ("zoom", 0.5),
            ];
            let _ = now(visit.act(word, &wish(None, &all)));
        }
        told.extend(now(visit.presets(1)).gaps);
        for kind in ["main", "light", "third", "still"] {
            let _ = now(visit.stream(kind, 1, None, 0));
        }
        let _ = now(visit.playback(1, &day()));
        assert_eq!(bench.standards, [], "{id}");
        assert!(bench.sent.len() > 30, "{id}: {}", bench.sent.len());
        let why = "ONVIF has accounts of its own here";
        assert!(
            told.iter().any(|gap| gap.why.contains(why)),
            "{id}: {told:#?}"
        );

        // With a login chosen for it on this device the standard is asked.
        let mut bench = Bench::new(make.clone());
        bench.other = true;
        bench
            .common
            .insert("GetHostname".into(), json!({"text": "Gate"}));
        let mut visit = Visit::new(&make, &mut bench);
        visit.standard_login = true;
        assert_eq!(
            now(visit.setting("name.device", ONE)).ours["text"],
            "Gate",
            "{id}"
        );
        // Its accounts are not ours there, and the maker's password is not
        // changed through the other list.
        let deed = now(visit.operate("password", &Told::default()));
        assert!(
            !bench
                .standards
                .iter()
                .any(|(standard, _)| standard.ops == ["SetUser"]),
            "{id}: {deed:?}"
        );
    }
    assert!(own >= 4, "{own}");
}

#[test]
fn a_secret_of_the_list_never_reaches_a_value() {
    const SECRET: &str = "hunter2-of-the-camera";
    for (id, request, body) in [
        (
            "dahua_recorder",
            "config",
            format!(
                "table.RemoteDevice.uuid:System_CONFIG_NETCAMERA_INFO_0.Address=10.1.1.65\ntable.RemoteDevice.uuid:System_CONFIG_NETCAMERA_INFO_0.Password={SECRET}\ntable.RemoteDevice.uuid:System_CONFIG_NETCAMERA_INFO_0.PoEAuthKey={SECRET}"
            ),
        ),
        (
            "uniview_camera",
            "get_thing",
            format!(
                r#"{{"Response":{{"ResponseCode":0,"StatusCode":0,"Data":{{"PIN":"{SECRET}","a":[{{"UserPassword":"{SECRET}"}}]}}}}}}"#
            ),
        ),
        (
            "hikvision_camera",
            "get_thing",
            format!(
                "<User><userName>a</userName><password>{SECRET}</password><x><authToken>{SECRET}</authToken></x></User>"
            ),
        ),
    ] {
        let make = make(id);
        let heard = make.judge(
            make.request(request).expect(request),
            &Reply {
                status: 200,
                kind: "",
                body: body.as_bytes(),
            },
        );
        assert_eq!(heard.outcome, Outcome::Done, "{id}: {:?}", heard.why);
        assert!(
            heard.tree.as_json().to_string().contains(SECRET),
            "{id}: it was there"
        );
        let kept = make.without_secrets(&heard.tree).as_json().to_string();
        assert!(!kept.contains(SECRET), "{id}: {kept}");
        assert!(!format!("{heard:?}").contains(SECRET), "{id}: a debug line");
    }
    // A file cannot name such a field by a way round it: it names a row, and
    // the field is gone before the row is read.
    let yaml = EYE
        .replace("model: type", "model: \"{*}\"")
        .replace("serial: number", "serial: any.secret");
    assert!(
        mistakes(&yaml)
            .iter()
            .any(|line| line.contains("never reach a value"))
    );
}

#[test]
fn one_entry_of_a_list_may_be_the_secret() {
    let make = eye_with(&[("'(?i)secret$'", r"'(?i)secret$', '^slot\[1\]$'")]);
    let mut bench = Bench::new(make.clone());
    bench.answers(
        "ask",
        200,
        r#"{"ok": true, "slot": ["shown", "hunter2", "shown too"]}"#,
    );
    let heard = now(Visit::new(&make, &mut bench).read(Ask::new("ask").with("doc", "about")));
    let told = make.without_secrets(&heard.tree).as_json().to_string();
    assert!(
        told.contains("shown too") && !told.contains("hunter2"),
        "{told}"
    );
}

#[test]
fn a_device_that_repeats_a_password_is_not_believed_into_a_message() {
    let make = make("dahua_camera");
    let bench = Bench::new(make.clone());
    let ask = filled(&make, "password", &[]);
    let rendered = make
        .render(Purpose::Change, &ask, &bench.know)
        .expect("written");
    let echo = format!(
        "Error: bad request {} / 12345678%2Dnew / MTIzNDU2NzgtbmV3",
        rendered.line
    );
    let told = rendered.without_secrets(&echo);
    assert!(!told.contains("12345678-new"), "{told}");
    assert!(!told.contains("MTIzNDU2NzgtbmV3"), "{told}");
    // A server that writes its percent signs small.
    let mut know = bench.know.clone();
    know.secrets.0.insert("new".into(), "Pa=Ss/Öl".into());
    let rendered = make.render(Purpose::Change, &ask, &know).expect("written");
    for spelling in ["Pa=Ss/Öl", "Pa%3DSs%2F%C3%96l", "Pa%3dSs%2f%c3%96l"] {
        let told = rendered.without_secrets(&format!("bad {spelling}!"));
        assert!(!told.contains("Ss"), "{told}");
    }

    // And what it repeats under a name that is on the list is no reason of a
    // refusal, whether it came in fields or as a sentence.
    for body in [
        r#"{"error": {"message": "No", "messagePassword": "12345678-new"}}"#,
        "Bad request! Password 12345678-new",
    ] {
        let heard = make.judge(
            make.request("set_config").expect("a request"),
            &Reply {
                status: 400,
                kind: "text/plain",
                body: body.as_bytes(),
            },
        );
        let why = heard.why.expect("a reason");
        assert!(!why.contains("12345678-new"), "{why}");
        assert!(why.starts_with("status 400"), "{why}");
    }
}

// --------------------------------------------------------- pages and searches

/// A log line of the maker's, as its document prints it.
fn page(from: usize, count: usize) -> String {
    let mut text = format!("found={count}");
    for n in 0..count {
        text.push_str(&format!(
            "\nitems[{n}].RecNo={0}\nitems[{n}].Time=2026-12-25 09:00:{1:02}\nitems[{n}].Type=Row{0}\nitems[{n}].User=admin",
            from + n,
            n % 60
        ));
    }
    text
}

#[test]
fn a_search_is_read_to_its_end_and_always_closed() {
    let make = make("dahua_camera");
    let span = day();
    let run = |bench: &mut Bench| {
        bench.know.zone = Some(zone());
        let mut visit = Visit::new(&make, bench);
        visit.zone = Some(zone());
        now(visit.topic("log", ONE, Some(&span)))
    };
    // Pages shorter than what was asked are no end; an empty one is.
    let mut bench = Bench::new(make.clone());
    for page in [page(0, 3), page(3, 1), page(4, 2), "found=0".into()] {
        bench.answers("log_next", 200, &page);
    }
    let log = run(&mut bench);
    assert_eq!(log.rows.len(), 6, "{log:?}");
    assert!(!log.cut);
    assert_eq!(bench.count("log_start"), 1);
    assert_eq!(bench.count("log_next"), 4);
    assert_eq!(bench.count("log_close"), 1);

    // It breaks off in the middle: what came stays, the word says so, and the
    // search is closed all the same.
    let mut bench = Bench::new(make.clone());
    bench.answers("log_next", 200, &page(0, 3));
    bench.answers("log_next", 500, "Error");
    let log = run(&mut bench);
    assert_eq!(log.rows.len(), 3);
    assert!(!log.gaps.is_empty(), "{log:?}");
    assert_eq!(bench.count("log_close"), 1);

    // One that never ends is ended here.
    let mut bench = Bench::new(make.clone());
    for n in 0..MAX_PAGES + 5 {
        bench.answers("log_next", 200, &page(n, 1));
    }
    let log = run(&mut bench);
    assert!(log.cut);
    assert_eq!(bench.count("log_next"), MAX_PAGES);
    assert_eq!(bench.count("log_close"), 1);
    let mut bench = Bench::new(make.clone());
    for n in 0..40 {
        bench.answers("log_next", 200, &page(n * 100, 100));
    }
    let log = run(&mut bench);
    assert_eq!((log.rows.len(), log.cut), (MAX_ROWS, true));
    assert_eq!(bench.count("log_close"), 1);

    // Nothing was opened, so nothing is closed.
    let mut bench = Bench::new(make.clone());
    bench.answers("log_start", 200, "Error");
    let log = run(&mut bench);
    assert_eq!((bench.count("log_next"), bench.count("log_close")), (0, 0));
    assert_eq!(log.word(), Word::Refused);
}

#[test]
fn a_recorder_that_gives_its_first_page_for_ever_is_asked_twice() {
    // "For cameras only" says the document of the two numbers that turn the
    // page.
    let make = make("uniview_recorder");
    let mut bench = Bench::new(make.clone());
    let answer = documented("uniview_recorder", "find", None).expect("an answer");
    bench.answers("find", 200, &String::from_utf8(answer.body).expect("text"));
    let mut visit = Visit::new(&make, &mut bench);
    let film = now(visit.recordings(1, &day()));
    assert_eq!(film.rows.len(), 2, "{film:?}");
    assert!(!film.cut);
    assert_eq!(bench.count("find"), 2);
    assert!(
        bench.sent[0]
            .1
            .contains("Begin=1798156800&End=1798239600&Limit=100&Offset=0")
    );
    assert!(bench.sent[1].1.contains("Offset=2"));
}

#[test]
fn a_device_that_stays_on_its_last_page_is_not_asked_for_ever() {
    let make = make("dahua_camera");
    let mut bench = Bench::new(make.clone());
    for page in [page(0, 3), page(3, 2)] {
        bench.answers("log_next", 200, &page);
    }
    bench.know.zone = Some(zone());
    let mut visit = Visit::new(&make, &mut bench);
    visit.zone = Some(zone());
    let log = now(visit.topic("log", ONE, Some(&day())));
    assert_eq!((log.rows.len(), log.cut), (5, false), "{log:?}");
    assert_eq!(bench.count("log_next"), 3);
    assert_eq!(bench.count("log_close"), 1);
}

#[test]
fn what_a_file_says_of_every_row_is_said_of_the_standards_rows_too() {
    let make = eye_with(&[(
        "  clock:\n",
        "  storage: [{onvif: GetUsers, map: {name: name}, set: {maker: Acme}}]\n  clock:\n",
    )]);
    let mut bench = Bench::new(make.clone());
    bench
        .common
        .insert("GetUsers".into(), json!([{"name": "A"}, {"name": "B"}]));
    let mut visit = Visit::new(&make, &mut bench);
    visit.standard_login = true;
    let reading = now(visit.topic("storage", ONE, None));
    assert_eq!(
        json!(reading.rows),
        json!([{"name": "A", "maker": "Acme"}, {"name": "B", "maker": "Acme"}])
    );
}

#[test]
fn film_comes_sorted_and_a_recorder_that_has_none_says_so() {
    let make = make("hikvision_recorder");
    let item = |from: &str, to: &str| {
        format!(
            "<searchMatchItem><timeSpan><startTime>{from}</startTime><endTime>{to}</endTime></timeSpan></searchMatchItem>"
        )
    };
    let answer = |status: &str, items: &str| {
        format!(
            "<CMSearchResult><responseStatus>true</responseStatus><responseStatusStrg>{status}</responseStatusStrg><matchList>{items}</matchList></CMSearchResult>"
        )
    };
    let mut bench = Bench::new(make.clone());
    let late = item("2026-12-25T09:00:00Z", "2026-12-25T09:30:00Z");
    let early = item("2026-12-25T07:00:00Z", "2026-12-25T07:30:00Z");
    bench.answers("find", 200, &answer("MORE", &late));
    bench.answers("find", 200, &answer("OK", &early));
    let mut visit = Visit::new(&make, &mut bench);
    let film = now(visit.recordings(2, &day()));
    let from: Vec<&str> = film
        .rows
        .iter()
        .map(|row| row["from"].as_str().expect("a time"))
        .collect();
    assert_eq!(from, ["2026-12-25T07:00:00Z", "2026-12-25T09:00:00Z"]);
    assert_eq!(bench.count("find"), 2);
    let (first, second) = (&bench.sent[0].2, &bench.sent[1].2);
    assert!(first.contains("<trackID>201</trackID>"), "{first}");
    assert!(
        first.contains("<startTime>2026-12-25T00:00:00Z</startTime>"),
        "{first}"
    );
    assert!(
        second.contains("<searchResultPostion>1</searchResultPostion>"),
        "{second}"
    );

    let mut bench = Bench::new(make.clone());
    bench.answers("find", 200, &answer("NO MATCHES", ""));
    let mut visit = Visit::new(&make, &mut bench);
    assert_eq!(now(visit.recordings(2, &day())).word(), Word::Empty);
    // And one that could not be asked does not say "none".
    let mut bench = Bench::new(make.clone());
    bench.silent.push("find".into());
    let mut visit = Visit::new(&make, &mut bench);
    assert_eq!(now(visit.recordings(2, &day())).word(), Word::Timeout);
}

#[test]
fn the_days_of_a_month_are_read_from_whichever_spelling_answers() {
    let make = make("uniview_recorder");
    let mut bench = Bench::new(make.clone());
    bench.answers("days", 404, "");
    let mut visit = Visit::new(&make, &mut bench);
    let days = now(visit.days(1, 2026, 12)).expect("the days");
    assert!(
        days.len() >= 28 && days.contains(&Film::Some) && days.contains(&Film::None),
        "{days:?}"
    );
    assert_eq!((bench.count("days"), bench.count("days_stream")), (1, 1));
    // A day it says something nobody knows about is not called empty.
    let mut bench = Bench::new(make.clone());
    bench.answers(
        "days",
        200,
        r#"{"Response":{"ResponseCode":0,"StatusCode":0,"Data":{"DailyStatuses":[0,7]}}}"#,
    );
    let mut visit = Visit::new(&make, &mut bench);
    assert_eq!(
        now(visit.days(1, 2026, 12)).expect_err("unknown").word,
        Word::Broken
    );
}

// ------------------------------------------------------------------- settings

#[test]
fn what_the_device_says_it_cannot_do_is_not_sent() {
    let make = make("uniview_camera");
    let mut bench = Bench::new(make.clone());
    let mut visit = Visit::new(&make, &mut bench);
    let mut told = |field: &str, value: Value| {
        now(visit.prepare("video.main", ONE, &want(field, value), None))
            .map(|prepared| prepared.sends)
    };
    assert!(told("fps", json!(20)).is_ok());
    let why = told("fps", json!(60)).expect_err("over what it can");
    assert!(why.contains("25"), "{why}");
    let why = told("kbps", json!(100_000)).expect_err("over what it can");
    assert!(why.contains("16384"), "{why}");
    let why = now(visit.prepare(
        "video.main",
        ONE,
        &json!({"width": 1234, "height": 777})
            .as_object()
            .cloned()
            .expect("a map"),
        None,
    ))
    .expect_err("no such size");
    assert!(why.contains("1920x1080"), "{why}");
    assert_eq!(bench.count("put_thing"), 0);
}

#[test]
fn what_is_so_already_is_not_sent_again() {
    for id in ["dahua_camera", "uniview_camera", "hikvision_camera"] {
        let make = make(id);
        let store = make.api.store.as_ref().expect("a store").write.clone();
        let mut bench = Bench::new(make.clone());
        let mut visit = Visit::new(&make, &mut bench);
        visit.zone = Some(zone());
        let there = now(visit.setting("video.light", ONE));
        let prepared = now(visit.prepare("video.light", ONE, &there.ours, there.way)).expect(id);
        assert!(
            prepared.already && prepared.sends.is_empty(),
            "{id}: {prepared:?}"
        );
        let written = now(visit.write("video.light", ONE, &there.ours, 0));
        assert_eq!(
            (written.outcome, written.sent),
            (Outcome::Empty, 0),
            "{id}: {written:?}"
        );
        assert_eq!(bench.count(&store), 0, "{id}");
    }
}

#[test]
fn a_value_outside_what_a_field_can_hold_is_told_by_its_name() {
    let make = make("dahua_camera");
    let mut bench = Bench::new(make.clone());
    let mut visit = Visit::new(&make, &mut bench);
    for (property, field, value) in [
        ("picture.look", "brightness", json!(101)),
        ("picture.look", "brightness", json!("50")),
        ("picture.look", "colour", json!(5)),
        ("network.ipv4", "address", json!("camera.example.net")),
        // A device with one line there gets one, also where the second is empty.
        ("name.device", "text", json!("Gate\n")),
        ("name.device", "text", json!("Gate\nDoor")),
        ("network.ipv4", "prefix", json!(33)),
        ("picture.turn", "turn", json!("upside")),
        ("motion", "area", json!(["01"])),
        (
            "record.week",
            "week",
            json!([{"day": "mon", "from": "18:00", "to": "08:00", "kinds": ["always"]}]),
        ),
        (
            "record.week",
            "week",
            json!([{"day": "mon", "from": "08:00", "to": "09:00", "kinds": ["person"]}]),
        ),
    ] {
        let why = now(visit.prepare(property, ONE, &want(field, value.clone()), None))
            .expect_err("it does not fit");
        assert!(why.contains(field), "{property} {value}: {why}");
    }
    assert_eq!(bench.count("set_config"), 0);
}

#[test]
fn what_has_no_word_of_ours_is_shown_as_it_came_and_not_rounded() {
    let make = make("dahua_camera");
    let mut bench = Bench::new(make.clone());
    bench.answers(
        "config",
        200,
        "table.VideoImageControl[0].Mirror=true\ntable.VideoImageControl[0].Flip=false\ntable.VideoImageControl[0].Rotate90=1",
    );
    let mut visit = Visit::new(&make, &mut bench);
    let turn = now(visit.setting("picture.turn", ONE)).ours["turn"].clone();
    let says = super::super::field::as_said(&turn).expect("as the maker says it");
    assert!(says.contains("true") && says.contains('1'), "{says}");

    // A number outside what the file knows is neither the least nor the most.
    for theirs in ["0", "7", "-1", "1e3"] {
        let mut bench = Bench::new(make.clone());
        bench.answers(
            "config",
            200,
            &format!("table.Encode[0].MainFormat[0].Video.Quality={theirs}"),
        );
        let mut visit = Visit::new(&make, &mut bench);
        let quality = now(visit.setting("video.main", ONE)).ours["quality"].clone();
        assert_eq!(super::super::field::as_said(&quality), Some(theirs));
    }

    // And a place off the grid stands at neither edge of the picture.
    for (theirs, ours) in [
        ("0", Some(0.0)),
        ("8191", Some(1.0)),
        ("8192", None),
        ("-1", None),
    ] {
        let mut bench = Bench::new(make.clone());
        bench.answers(
            "config",
            200,
            &format!("table.VideoWidget[0].TimeTitle.Rect[0]={theirs}"),
        );
        let clock = now(Visit::new(&make, &mut bench).setting("text.clock", ONE));
        let left = &clock.ours["left"];
        assert_eq!(left.as_f64(), ours, "{left}");
        if ours.is_none() {
            assert_eq!(super::super::field::as_said(left), Some(theirs));
        }
    }
}

#[test]
fn an_answer_that_was_lost_is_not_called_failed() {
    let make = make("dahua_camera");
    let mut bench = Bench::new(make.clone());
    bench.silent.push("set_config".into());
    let mut visit = Visit::new(&make, &mut bench);
    let written = now(visit.write(
        "network.ipv4",
        ONE,
        &want("address", json!("192.0.2.40")),
        0,
    ));
    assert_eq!(written.outcome, Outcome::Unknown, "{written:?}");
    // The whole document goes in one request, or the camera moves half set.
    let (_, line, _) = bench.sent.last().expect("sent");
    for name in [
        "IPAddress=192.0.2.40",
        "SubnetMask=",
        "DefaultGateway=",
        "DhcpEnable=",
    ] {
        assert!(line.contains(&format!("Network.eth0.{name}")), "{line}");
    }
}

#[test]
fn the_second_step_waits_for_the_first() {
    // The switch to a time server, then the server: when the first is refused
    // the second is not sent.
    let make = make("uniview_camera");
    let wanted = json!({"kind": "manual", "server": "198.51.100.9"})
        .as_object()
        .cloned()
        .expect("a map");
    let mut bench = Bench::new(make.clone());
    bench.answers(
        "put_thing",
        200,
        r#"{"Response":{"ResponseCode":1,"StatusCode":1,"Data":null}}"#,
    );
    let mut visit = Visit::new(&make, &mut bench);
    let written = now(visit.write("time.source", ONE, &wanted, 0));
    assert_eq!(
        (written.outcome, written.sent),
        (Outcome::Failed, 0),
        "{written:?}"
    );
    assert_eq!(bench.count("put_thing"), 1);
    let mut bench = Bench::new(make.clone());
    let mut visit = Visit::new(&make, &mut bench);
    let written = now(visit.write("time.source", ONE, &wanted, 0));
    assert_eq!(
        (written.outcome, written.sent),
        (Outcome::Done, 2),
        "{written:?}"
    );

    // The first is taken, and then the device cannot be read or lacks the
    // second: nobody may take it for a device that is as it was.
    for (status, body) in [(404, ""), (200, "")] {
        let mut bench = Bench::new(make.clone());
        let first = documented("uniview_camera", "get_thing", Some("/System/Time/SyncMode"))
            .expect("the document");
        bench.answers(
            "get_thing",
            200,
            &String::from_utf8(first.body).expect("text"),
        );
        bench.answers("get_thing", status, body);
        let mut visit = Visit::new(&make, &mut bench);
        let written = now(visit.write("time.source", ONE, &wanted, 0));
        assert_eq!(written.sent, 1, "{written:?}");
        assert_eq!(written.outcome, Outcome::Failed, "{written:?}");
        assert!(
            written
                .why
                .expect("why")
                .contains("a part of it is written")
        );
    }
}

// ----------------------------------------------------------- operations, uses

#[test]
fn an_order_goes_out_by_its_own_door_and_no_other() {
    for id in files() {
        let make = make(id);
        let bench = {
            let mut bench = Bench::new(make.clone());
            bench.know.zone = Some(zone());
            bench
        };
        for request in make.api.requests.values() {
            if request
                .placeholders()
                .iter()
                .any(|hole| hole == "pairs" || hole == "thing")
            {
                continue;
            }
            // What starts a tour does not stop one.
            let code: &[(&str, Value)] = match request.name.as_str() {
                "ptz_stop" => &[("code", json!("Continuously"))],
                _ => &[],
            };
            let ask = filled(&make, &request.name, code);
            // Reading, use, a change: what each class of request passes.
            let passes = match request.class {
                Class::Read => [true, true, true],
                Class::Use => [false, true, false],
                Class::Change | Class::Disruptive | Class::Dangerous => [false, false, true],
            };
            for (purpose, passes) in [Purpose::Read, Purpose::Use, Purpose::Change]
                .iter()
                .zip(passes)
            {
                let told = make.render(*purpose, &ask, &bench.know);
                assert_eq!(
                    told.is_ok(),
                    passes,
                    "{id} {} {purpose:?}: {told:?}",
                    request.name
                );
            }
        }
    }
}

/// The loader tries the examples of a file; what stands for a placeholder
/// later may be another word, and with a policy written too wide only this
/// keeps it from being sent.
#[test]
fn a_question_that_becomes_an_order_by_what_is_filled_in_is_not_written() {
    let make = eye_with(&[
        ("/v1/ask?what={doc}", "/v1/ask?action={doc}"),
        (r"(ask|list)\?what=", r"(ask|list)\?action="),
    ]);
    let know = Bench::new(make.clone()).know;
    let write = |doc: &str| make.render(Purpose::Read, &Ask::new("ask").with("doc", doc), &know);
    assert!(write("about").is_ok());
    for order in ["reboot", "delete", "restore"] {
        let told = write(order).expect_err(order).to_string();
        assert!(told.contains("none that this device type allows"), "{told}");
    }
}

#[test]
fn no_value_leads_a_request_to_another_place() {
    // A pattern written too wide, and a policy to match.
    let make = eye_with(&[
        ("/v1/ask?what={doc}", "/v1/{doc}/state?what=about"),
        (r"/v1/(ask|list)\?what=[a-z]+", r"/v1/.+/state\?what=[a-z]+"),
        ("is: '^[a-z]{1,20}$'", "is: '^(?s).{1,40}$'"),
    ]);
    let know = Bench::new(make.clone()).know;
    let write = |doc: &str| make.render(Purpose::Read, &Ask::new("ask").with("doc", doc), &know);
    assert_eq!(
        write("lenses").expect("a question").line,
        "/v1/lenses/state?what=about"
    );
    for value in [
        "..",
        ".",
        "a/../..",
        "a/./b",
        "../restart",
        "..\\restart",
        "x?action=reboot",
    ] {
        assert!(write(value).is_err(), "{value}");
    }
    // What is typed arrives as it was typed.
    assert_eq!(
        write(" gate ").expect("a question").line,
        "/v1/%20gate%20/state?what=about"
    );
    for value in [
        "x?a=b",
        "x&b=c",
        "x\r\nGET /v1/restart HTTP/1.1",
        "x#",
        "é\0",
    ] {
        let line = write(value).expect(value).line;
        assert!(
            line.bytes().all(|sign| sign.is_ascii_graphic())
                && line.matches('?').count() == 1
                && !line.contains(['&', '#']),
            "{line}"
        );
    }
}

#[test]
fn the_password_of_every_camera_is_asked_for_by_no_door() {
    let make = eye_with(&[
        (
            "[{request: picture}]",
            "[{request: picture, with: {doc: lenses}}]",
        ),
        (
            "{get: \"/v1/picture?lens={channel}\"",
            "{get: \"/v1/picture?action={doc}\"",
        ),
        (
            r"'^GET /v1/picture\?lens=\d{1,4}$'",
            r"'^GET /v1/picture\?action=[a-zA-Z]+$'",
        ),
        ("is: '^[a-z]{1,20}$'", "is: '^[A-Za-z]{1,20}$'"),
    ]);
    let know = Bench::new(make.clone()).know;
    let write = |doc: &str| make.render(Purpose::Use, &Ask::new("picture").with("doc", doc), &know);
    assert!(write("lenses").is_ok());
    assert!(write("getCameraAll").is_err());

    // Nor when the word goes in the body, and the line says nothing.
    let make = eye_with(&[
        (
            "json: {cmd: \"{code}\",",
            "json: {cmd: \"{code}\", what: \"{doc}\",",
        ),
        (
            "stops_itself: false}",
            "stops_itself: false, with: {doc: lenses}}",
        ),
        ("with: {pan: 0}", "with: {pan: 0, doc: lenses}"),
    ]);
    let write = |doc: &str| {
        let ask = Ask::new("turn")
            .with("doc", doc)
            .with("code", 1)
            .with("pan", 1);
        make.render(Purpose::Use, &ask, &know)
    };
    write("lenses").expect("a use");
    assert!(write("getcameraall").is_err());
}

#[test]
fn a_refused_login_is_not_offered_again() {
    // One visit reads several things, and the device counts every try.
    let make = make("uniview_camera");
    let mut bench = Bench::new(make.clone());
    let names: Vec<String> = make.api.requests.keys().cloned().collect();
    for name in &names {
        bench.answers(name, 401, "");
    }
    let mut visit = Visit::new(&make, &mut bench);
    for topic in make.reads.keys() {
        let reading = now(visit.topic(topic, ONE, None));
        assert!(!reading.answered, "{topic}");
    }
    let setting = now(visit.setting("name.device", ONE));
    assert_eq!(setting.word, Word::Refused);
    let written = now(visit.write("name.device", ONE, &want("text", "Gate".into()), 0));
    assert_eq!((written.outcome, written.sent), (Outcome::LoginRefused, 0));
    // A dome that turns is stopped all the same, and once: whoever goes on
    // pushing would lock the camera as surely as a program.
    let stopped = now(visit.act("stop", &wish(None, &[])));
    assert!(stopped.way.is_some());
    now(visit.act("stop", &wish(None, &[])));
    assert_eq!(bench.sent.len(), 2, "{:?}", bench.sent);
    assert_eq!(bench.classes, [Class::Read, Class::Use]);
}

#[test]
fn a_look_every_minute_offers_a_refused_login_once_and_not_every_minute() {
    let make = make("dahua_camera");
    let mut bench = Bench::new(make.clone());
    for name in make.api.requests.keys() {
        bench.answers(name, 401, "");
    }
    for _ in 0..60 {
        let reading = now(Visit::new(&make, &mut bench).topic("facts", ONE, None));
        assert_eq!(reading.word(), Word::Refused);
    }
    assert_eq!(bench.sent.len(), 1, "{:?}", bench.sent);
    // A good answer to something that needs no login changes nothing of it.
    let free = Question::Ours(Ask::new("model"));
    bench.logins.heard(&make, &free, Outcome::Done);
    assert!(!bench.logins.may_try(&make, &free, Purpose::Read));
    // Where the standard has accounts of its own they are still unharmed.
    let standard = Question::Standard(Standard {
        login: true,
        ..Standard::default()
    });
    assert!(make.api.login.own_onvif_accounts);
    assert!(bench.logins.may_try(&make, &standard, Purpose::Read));
    // Another login was chosen, or a person said "try again".
    bench.logins = Refusals::default();
    now(Visit::new(&make, &mut bench).topic("facts", ONE, None));
    assert_eq!(bench.sent.len(), 2);
}

#[test]
fn what_comes_instead_of_a_picture_is_no_picture() {
    let heard = |make: &Arc<Make>, name: &str, body: &[u8]| {
        make.judge(
            make.request(name).expect("a request"),
            &Reply {
                status: 200,
                kind: "image/jpeg",
                body,
            },
        )
        .outcome
    };
    let plain = eye_with(&[("    done: {ok: true}\n", "")]);
    for body in ["", "<html>Login</html>", "GIF89a", r#"{"ok": true}"#] {
        // A make that knows no word for success, and one that does.
        for make in [&plain, &make("dahua_camera"), &make("uniview_camera")] {
            let name = if make.id == "acme_eye" {
                "picture"
            } else {
                "still"
            };
            assert_eq!(
                heard(make, name, body.as_bytes()),
                Outcome::Broken,
                "{body}"
            );
        }
    }
    assert_eq!(heard(&plain, "picture", b"\xff\xd8\xff\xe0"), Outcome::Done);
}

#[test]
fn a_list_that_could_not_be_read_is_not_called_empty() {
    // The list of the cameras is refused, and the list of their names is
    // answered: "this recorder has no cameras" would be a lie.
    let make = make("dahua_recorder");
    for (status, word) in [(500, Word::Refused), (403, Word::Refused)] {
        let mut bench = Bench::new(make.clone());
        bench.answers("channel_list", status, "");
        let reading = now(Visit::new(&make, &mut bench).channels());
        assert!(reading.rows.is_empty());
        assert_eq!(reading.word(), word, "{:?}", reading.gaps);
        assert_eq!(bench.sent.len(), 1, "names of nothing: {:?}", bench.sent);
    }
    // And where the recorder does say that there are none, there are none.
    let mut bench = Bench::new(make.clone());
    bench.answers("channel_list", 200, "table.RemoteDevice.x=1");
    let reading = now(Visit::new(&make, &mut bench).channels());
    assert_eq!(reading.word(), Word::Empty, "{:?}", reading.gaps);
    // Two lists of one thing: one failed, the other has nothing in it.
    let reading = Reading {
        answered: true,
        gaps: vec![Gap {
            what: "first".into(),
            word: Word::Timeout,
            why: String::new(),
            optional: false,
        }],
        ..Reading::default()
    };
    assert_eq!(reading.word(), Word::Timeout);
}

#[test]
fn a_page_for_people_is_never_taken_for_a_device_with_nothing_in_it() {
    // A login page with status 200, a proxy in between, another device at the
    // old address: none of them says "this recorder has no cameras".
    let html = "<html><head><title>Login</title></head><body><p>Hi</p></body></html>";
    let pages = [
        html.to_string(),
        format!("<!DOCTYPE html>\n{html}"),
        format!(
            "<?xml version=\"1.0\"?><!-- x -->{}",
            html.replace("html", "HTML")
        ),
        "<html><body><br><p>open".to_string(),
    ];
    for id in ["dahua_recorder", "uniview_recorder", "hikvision_recorder"] {
        let make = make(id);
        for page in &pages {
            let heard = make.judge(
                make.api.requests.values().next().expect("a request"),
                &Reply {
                    status: 200,
                    kind: "text/html",
                    body: page.as_bytes(),
                },
            );
            // Whoever looks for the fault is told what it was. To a make of JSON
            // a page that calls itself XML is that and no more.
            let why = heard.why.unwrap_or_default();
            assert!(
                why == "it answered with a page for people"
                    || (page.starts_with("<?xml") && why == "the answer is not JSON"),
                "{id}: {page}: {why}"
            );
            let mut bench = Bench::new(make.clone());
            for name in make.api.requests.keys() {
                bench.answers(name, 200, page);
            }
            let mut visit = Visit::new(&make, &mut bench);
            for topic in make.reads.keys() {
                let reading = now(visit.topic(topic, ONE, None));
                assert!(!reading.answered, "{id} {topic}: {reading:?}");
            }
            let reading = now(visit.channels());
            assert_ne!(reading.word(), Word::Empty, "{id}: {page}");
            assert!(!reading.answered && !reading.gaps.is_empty(), "{id}");
        }
    }
}

#[test]
fn an_answer_that_defines_signs_of_its_own_is_refused_and_not_read_without_them() {
    let make = make("hikvision_camera");
    let hear = |body: &str| {
        make.judge(
            make.request("get_thing").expect("a request"),
            &Reply {
                status: 200,
                kind: "application/xml",
                body: body.as_bytes(),
            },
        )
    };
    for body in [
        // Ten of these within each other would be a thousand million signs.
        r#"<!DOCTYPE a [<!ENTITY b "bbbb"><!ENTITY c "&b;&b;">]><a><name>&c;</name></a>"#,
        r#"<!DOCTYPE a SYSTEM "http://192.0.2.9/a.dtd"><a><name>Gate</name></a>"#,
        "<a><name>&b;</name></a>",
    ] {
        let heard = hear(body);
        assert_eq!(heard.outcome, Outcome::Broken, "{body}");
        let why = heard.why.unwrap_or_default();
        assert!(why.contains("entities of its own"), "{body}: {why}");
    }
    let heard = hear("<a><name>Gate &amp; yard &#8470;1</name></a>");
    assert_eq!(heard.tree.as_json()["name"], "Gate & yard \u{2116}1");
}

#[test]
fn an_answer_in_another_makes_words_is_not_called_empty() {
    let judge = |id: &str, request: &str, body: &str| {
        let make = make(id);
        make.judge(
            make.request(request).expect(request),
            &Reply {
                status: 200,
                kind: "",
                body: body.as_bytes(),
            },
        )
        .outcome
    };
    for body in [
        "{}",
        "[]",
        r#"{"error": {"code": 1}}"#,
        r#"{"Response": {}}"#,
    ] {
        assert_eq!(
            judge("uniview_camera", "who", body),
            Outcome::Broken,
            "{body}"
        );
    }
    // One that is in no language of this make: an address it does not serve.
    assert_eq!(judge("uniview_camera", "who", "<a>1</a>"), Outcome::Absent);
    assert_eq!(
        judge("hikvision_camera", "get_thing", r#"{"a": 1}"#),
        Outcome::Broken
    );
    // A make of lines answers some questions in JSON.
    assert_eq!(judge("dahua_camera", "model", r#"{"a": 1}"#), Outcome::Done);
    // And "done, and there is nothing" is still what it says.
    for data in ["", r#", "Data": null"#] {
        let body = format!(r#"{{"Response": {{"ResponseCode": 0, "StatusCode": 0{data}}}}}"#);
        assert_eq!(judge("uniview_camera", "who", &body), Outcome::Empty);
    }
}

#[test]
fn a_piece_behind_the_number_of_pieces_is_none() {
    // The list keeps its length and the number says how many of them count.
    let make = make("uniview_camera");
    let doc = "/Channels/0/Alarm/MotionDetection/WeekPlan";
    let there = documented("uniview_camera", "get_thing", Some(doc)).expect(doc);
    let whole: Value = serde_json::from_slice(&there.body).expect("JSON");
    let read = |count: u64| {
        let mut whole = whole.clone();
        let day = &mut whole["Response"]["Data"]["Days"][5];
        assert_eq!(day["TimeSectionInfos"].as_array().map(Vec::len), Some(2));
        day["Num"] = count.into();
        let mut bench = Bench::new(make.clone());
        bench.answers("get_thing", 200, &whole.to_string());
        let week =
            now(Visit::new(&make, &mut bench).setting("motion.week", ONE)).ours["week"].clone();
        week.as_array()
            .map(|week| week.iter().filter(|piece| piece["day"] == "sat").count())
    };
    assert_eq!((read(2), read(1), read(0)), (Some(2), Some(1), Some(0)));
    // More than it sent: part of the plan is missing, and nobody is shown the
    // rest as the whole of it.
    assert_eq!(read(3), None);
}

#[test]
fn a_shorter_list_leaves_nothing_of_the_longer_one_behind() {
    // Two computers may sign in, and then one: on a make that takes single
    // fields the second would go on being let in.
    let make = make("dahua_camera");
    let mut bench = Bench::new(make.clone());
    let mut visit = Visit::new(&make, &mut bench);
    let wanted = want("only", json!(["192.0.2.9"]));
    let written = now(visit.write("network.allow", ONE, &wanted, 0));
    assert_eq!(written.outcome, Outcome::Done, "{written:?}");
    let after = now(visit.setting("network.allow", ONE));
    assert_eq!(after.ours["only"], json!(["192.0.2.9"]));
    let (_, line, _) = bench
        .sent
        .iter()
        .find(|(name, _, _)| name == "set_config")
        .expect("it was sent");
    let fields = query(line);
    for (name, value) in [("TrustList[0]", "192.0.2.9"), ("TrustList[1]", "")] {
        let field = (format!("AccessFilter.{name}"), value.to_string());
        assert!(fields.contains(&field), "{line}");
    }
}

#[test]
fn a_day_of_a_plan_says_how_many_pieces_it_has() {
    let make = make("uniview_camera");
    let mut bench = Bench::new(make.clone());
    let mut visit = Visit::new(&make, &mut bench);
    let wanted = want(
        "week",
        json!([
            {"day": "mon", "from": "06:00", "to": "08:00", "kinds": ["always"]},
            {"day": "mon", "from": "17:00", "to": "22:00", "kinds": ["always"]},
            {"day": "sun", "from": "00:00", "to": "24:00", "kinds": ["always"]},
        ]),
    );
    let written = now(visit.write("motion.week", ONE, &wanted, 0));
    assert_eq!(written.outcome, Outcome::Done, "{written:?}");
    let (_, _, body) = bench.sent.last().expect("it was sent");
    let body: Value = serde_json::from_str(body).expect("JSON");
    let mut pieces = BTreeMap::new();
    for day in body["Days"].as_array().expect("the days") {
        let slots = day["TimeSectionInfos"].as_array().map_or(0, Vec::len) as u64;
        assert_eq!(day["Num"].as_u64(), Some(slots), "{day}");
        pieces.insert(day["ID"].as_u64().expect("its number"), slots);
    }
    assert_eq!((pieces[&1], pieces[&2], pieces[&7]), (2, 0, 1), "{body}");
}

#[test]
fn a_change_that_breaks_off_says_what_became_of_its_first_half() {
    let make = make("uniview_camera");
    let wanted = json!({"kind": "manual", "server": "198.51.100.9"})
        .as_object()
        .cloned()
        .expect("a map");
    let good = r#"{"Response":{"ResponseCode":0,"StatusCode":0,"Data":null}}"#;
    for (status, outcome) in [
        (401, Outcome::LoginRefused),
        (403, Outcome::NotAllowed),
        (500, Outcome::Failed),
        (200, Outcome::Unknown),
    ] {
        let mut bench = Bench::new(make.clone());
        bench.answers("put_thing", 200, good);
        bench.answers("put_thing", status, "");
        let written = now(Visit::new(&make, &mut bench).write("time.source", ONE, &wanted, 0));
        assert_eq!((written.outcome, written.sent), (outcome, 1), "{status}");
        let why = written.why.expect("a sentence");
        assert!(
            why.starts_with("a part of it is written, and then: "),
            "{why}"
        );

        let mut bench = Bench::new(make.clone());
        bench.answers("upgrade", status, "");
        let deed = now(Visit::new(&make, &mut bench).operate("firmware", &Told::default()));
        assert_eq!((deed.heard.outcome, deed.sent), (outcome, 1), "{status}");
        let why = deed.heard.why.expect("a sentence");
        assert!(why.starts_with("a part of it is done, and then: "), "{why}");
    }
}

#[test]
fn a_use_is_held_against_the_orders_as_a_question_is() {
    // A policy as wide as a hand can write it, and a preset that is deleted
    // where one is only gone to.
    let make = eye_with(&[
        (
            "{line: '^POST /v1/turn$', field: cmd, is: [1, 2, 9]}",
            "'^POST /v1/turn$'",
        ),
        (
            r#"code:   {is: '^\d$', like: "1", number: true}"#,
            r#"code:   {is: '^\w{1,20}$', like: "1"}"#,
        ),
    ]);
    let know = Bench::new(make.clone()).know;
    let write = |code: &str| {
        let ask = Ask::new("turn").with("code", code).with("pan", 0);
        make.render(Purpose::Use, &ask, &know)
    };
    for code in ["GotoPreset", "Cleared", "settle"] {
        assert!(write(code).is_ok(), "{code}");
    }
    for order in [
        "ClearPreset",
        "SetPreset",
        "removePreset",
        "erase",
        "Shutdown",
    ] {
        assert!(write(order).is_err(), "{order}");
    }
}

#[test]
fn a_dome_turns_the_way_it_was_pushed_and_stops_when_let_go() {
    let body = |id: &str, values: &[(&str, f64)]| {
        let make = make(id);
        let mut bench = Bench::new(make.clone());
        let mut visit = Visit::new(&make, &mut bench);
        let acted = now(visit.act("move", &wish(None, values)));
        assert_eq!(
            acted.heard.outcome,
            Outcome::Done,
            "{id}: {:?}",
            acted.heard.why
        );
        let Some(Question::Ours(end)) = acted.end else {
            panic!("{id}: nothing ends it");
        };
        let end = make
            .render(Purpose::Use, &end, &bench.know)
            .expect("the end");
        let end = match &end.body {
            Sent::Text { text, .. } => text.clone(),
            _ => end.line.clone(),
        };
        let (_, line, body) = bench.sent.last().expect("sent").clone();
        (
            if body.is_empty() { line } else { body },
            end,
            acted.stops_itself,
        )
    };
    let (start, end, by_itself) = body("dahua_camera", &[("pan", 0.5), ("tilt", -1.0)]);
    assert!(
        start.ends_with("code=Continuously&arg1=4&arg2=-8&arg3=0&arg4=0"),
        "{start}"
    );
    assert!(
        end.contains("action=stop") && end.contains("code=Continuously"),
        "{end}"
    );
    assert!(by_itself);
    let (start, end, by_itself) = body("uniview_camera", &[("pan", -1.0), ("tilt", 0.5)]);
    assert_eq!(start, r#"{"PTZCmd":1794,"Para1":9,"Para2":5,"Para3":0}"#);
    assert_eq!(end, r#"{"PTZCmd":2305,"Para1":0,"Para2":0,"Para3":0}"#);
    assert!(!by_itself);
    // Nearer and wider have a stop each: 2305 would not end them.
    let (start, end, _) = body("uniview_camera", &[("zoom", 1.0)]);
    assert!(
        start.contains("770") && end.contains("769"),
        "{start} {end}"
    );
    let (start, end, by_itself) = body("hikvision_camera", &[("pan", 0.001), ("zoom", -1.0)]);
    // Called otherwise, nobody would hurry to send it the end.
    assert!(!by_itself);
    assert_eq!(
        start,
        "<PTZData><pan>1</pan><tilt>0</tilt><zoom>-100</zoom></PTZData>"
    );
    assert_eq!(
        end,
        "<PTZData><pan>0</pan><tilt>0</tilt><zoom>0</zoom></PTZData>"
    );

    // No direction is no movement; more than all the way is all the way.
    let make = make("uniview_camera");
    let way = &make.uses["move"][0];
    assert!(
        make.ready("move", way, &wish(None, &[("pan", 0.0)]))
            .is_err()
    );
    assert!(
        make.ready("move", way, &wish(None, &[("pan", f64::NAN)]))
            .is_err()
    );
    let fast = make
        .ready("move", way, &wish(None, &[("pan", 40.0)]))
        .expect("clamped");
    let Question::Ours(ask) = fast.start else {
        panic!("ours")
    };
    assert_eq!(ask.values["pan"], json!(9));
}

#[test]
fn a_lamp_goes_on_and_off_and_a_position_is_asked_for_by_number() {
    let make = make("dahua_camera");
    let mut bench = Bench::new(make.clone());
    let mut visit = Visit::new(&make, &mut bench);
    let on = now(visit.act("lamp", &wish(Some("start"), &[])));
    assert_eq!(on.heard.outcome, Outcome::Done);
    let off = now(visit.act("lamp", &wish(Some("stop"), &[])));
    assert!(off.end.is_none());
    let goto = now(visit.act("goto", &wish(None, &[("preset", 4.0)])));
    assert_eq!(goto.heard.outcome, Outcome::Done);
    let nowhere = now(visit.act("goto", &wish(None, &[])));
    assert_eq!(nowhere.heard.outcome, Outcome::NotAsked);
    assert!(now(visit.is_on("lamp", 1)).is_some());
    let lines: Vec<&str> = bench
        .sent
        .iter()
        .map(|(_, line, _)| line.as_str())
        .collect();
    assert!(
        lines[0].contains("info[0].Type=1&info[0].IO=1&"),
        "{lines:?}"
    );
    assert!(
        lines[1].contains("info[0].Type=1&info[0].IO=2&"),
        "{lines:?}"
    );
    assert!(
        lines[2].contains("code=GotoPreset&arg1=0&arg2=4&arg3=0&arg4=0"),
        "{lines:?}"
    );
}

#[test]
fn a_lens_gets_both_numbers_or_none() {
    // A −1 drives the motor to its end: the one nobody moved is the one it has.
    let make = make("dahua_camera");
    let mut bench = Bench::new(make.clone());
    let mut visit = Visit::new(&make, &mut bench);
    let acted = now(visit.act("focus", &wish(None, &[("focus", 0.25)])));
    assert_eq!(acted.heard.outcome, Outcome::Done, "{acted:?}");
    let sent = query(&bench.sent.last().expect("sent").1);
    let zoom = &sent
        .iter()
        .find(|(name, _)| name == "zoom")
        .expect("the zoom")
        .1;
    let there = query(&format!(
        "?{}",
        String::from_utf8(documented("dahua_camera", "lens", None).expect("lens").body)
            .expect("text")
            .replace('\n', "&")
    ));
    let there = &there
        .iter()
        .find(|(name, _)| name == "status.Zoom")
        .expect("the zoom")
        .1;
    assert_eq!(
        zoom.parse::<f64>().expect("a number"),
        there.parse::<f64>().expect("a number")
    );
    // It does not say where the lens stands: nothing is sent.
    let mut bench = Bench::new(make.clone());
    bench.answers("lens", 404, "");
    let mut visit = Visit::new(&make, &mut bench);
    let acted = now(visit.act("focus", &wish(None, &[("focus", 0.25)])));
    assert_eq!(acted.heard.outcome, Outcome::NotAsked);
    assert_eq!(bench.count("focus"), 0);
}

#[test]
fn an_operation_is_sent_once_and_watched_to_its_end() {
    let make = make("uniview_camera");
    let mut bench = Bench::new(make.clone());
    let mut visit = Visit::new(&make, &mut bench);
    let told = Told {
        channel: Some(1),
        ..Told::default()
    };
    let deed = now(visit.operate("firmware", &told));
    assert_eq!(
        (deed.heard.outcome, deed.sent),
        (Outcome::Done, 2),
        "{deed:?}"
    );
    let task = deed.task.clone().expect("its number");
    for (state, percent, wanted) in [
        (2, 40, Progress::Going(Some(40.0))),
        (8, 100, Progress::Done),
        (
            6,
            0,
            Progress::HasIt(Some("it has this one already".into())),
        ),
        (9, 0, Progress::AskAgain),
        (
            10,
            0,
            Progress::Failed("wrong version for this model".into()),
        ),
    ] {
        let mut bench = Bench::new(make.clone());
        bench.answers(
            "upgrade_state",
            200,
            &format!(r#"{{"Response":{{"ResponseCode":0,"StatusCode":0,"Data":{{"Status":{state},"Percent":{percent}}}}}}}"#),
        );
        let mut visit = Visit::new(&make, &mut bench);
        assert_eq!(
            now(visit.progress("firmware", &told, Some(&task))),
            Some(wanted)
        );
    }
    assert!(
        bench.sent[1].1.contains("UpgradeTaskID="),
        "{:?}",
        bench.sent
    );

    // It took the announcement and then knows no such address for the file:
    // that is half a firmware, and not "this device does not have it".
    let mut bench = Bench::new(make.clone());
    bench.answers("upgrade", 404, "");
    let deed = now(Visit::new(&make, &mut bench).operate("firmware", &told));
    assert_eq!((deed.heard.outcome, deed.sent), (Outcome::Failed, 1));
    let why = deed.heard.why.expect("a sentence");
    assert!(why.starts_with("a part of it is done, and then: "), "{why}");

    // An order nobody answered may have been done: it is not sent again by
    // another way.
    let mut bench = Bench::new(make.clone());
    bench.silent.push("reboot".into());
    let mut visit = Visit::new(&make, &mut bench);
    let deed = now(visit.operate("restart", &told));
    assert_eq!(deed.heard.outcome, Outcome::Unknown);
    assert_eq!((bench.count("reboot"), bench.standards.len()), (1, 0));

    // No request is published: what a person does stands there instead.
    let make = super::make("uniview_recorder");
    let mut bench = Bench::new(make.clone());
    let mut visit = Visit::new(&make, &mut bench);
    let deed = now(visit.operate(
        "channel_password",
        &Told {
            channel: Some(7),
            ..Told::default()
        },
    ));
    assert!(deed.by_hand.expect("a sentence").contains("edit channel 7"));
    assert_eq!(bench.sent, []);
}

#[test]
fn a_camera_joins_by_the_request_of_its_maker() {
    let make = make("dahua_recorder");
    for (maker, request) in [
        (Some("dahua"), "channel_add"),
        (Some("axis"), "channel_add_onvif"),
        (None, "channel_add_onvif"),
    ] {
        let mut bench = Bench::new(make.clone());
        let mut visit = Visit::new(&make, &mut bench);
        let values = [
            ("user", json!("nocturne")),
            ("host", json!("192.0.2.31")),
            ("http", json!(80)),
            ("rtsp", json!(554)),
            ("maker", json!(37777)),
        ]
        .map(|(name, value)| (name.to_string(), value))
        .into();
        let deed = now(visit.operate(
            "channel_add",
            &Told {
                channel: Some(3),
                values,
                joins: maker.map(str::to_string),
            },
        ));
        assert_eq!(deed.heard.outcome, Outcome::Done, "{maker:?}: {deed:?}");
        assert_eq!(bench.sent.len(), 1);
        assert_eq!(bench.sent[0].0, request, "{maker:?}");
        let body: Value = serde_json::from_str(&bench.sent[0].2).expect("JSON");
        assert_eq!(body["group"][0]["cameras"][0]["uniqueChannel"], 3);
        assert_eq!(
            body["group"][0]["DeviceInfo"]["Password"],
            "12345678-camera"
        );
    }
}

// -------------------------------------------------------------------- streams

#[test]
fn the_login_never_stands_in_the_address_of_a_stream() {
    for (given, kept, held) in [
        (
            "rtsp://admin:secret@192.0.2.9:554/live",
            "rtsp://192.0.2.9:554/live",
            true,
        ),
        (
            "rtsp://admin:se@cret@192.0.2.9/a",
            "rtsp://192.0.2.9/a",
            true,
        ),
        (
            "RTSP://192.0.2.9/a?user=x&password=y&channel=1",
            "rtsp://192.0.2.9/a?channel=1",
            true,
        ),
        (
            "rtsp://[2001:db8::9]:554/a?b=c#d",
            "rtsp://[2001:db8::9]:554/a?b=c",
            false,
        ),
        (
            "http://192.0.2.9/pic?token=abc",
            "http://192.0.2.9/pic",
            true,
        ),
        // The name of the field escaped, and a `;` inside the password.
        (
            "http://192.0.2.9/pic?p%61ssword=hunter2&channel=1",
            "http://192.0.2.9/pic?channel=1",
            true,
        ),
        (
            "http://192.0.2.9/pic?pwd=hunter;2&channel=1",
            "http://192.0.2.9/pic?channel=1",
            true,
        ),
    ] {
        assert_eq!(
            without_login(given),
            Some((kept.to_string(), held)),
            "{given}"
        );
    }
    for none in [
        "",
        "live",
        "ftp://192.0.2.9/a",
        "rtsp:///a",
        "file:///etc/passwd",
        "rtsp://a b/",
        "rtsp://a\r\nb/",
        // A password with a sign nobody escaped, and a login in the path.
        "rtsp://admin:pa/ss@192.0.2.9/live",
        "rtsp://admin:12/34@192.0.2.9/live",
        "rtsp://admin:pa?ss@192.0.2.9/live",
        "rtsp://admin:pa#ss@192.0.2.9/live",
        "rtsp://admin:hunter2/live",
        "rtsp://admin:hunter2%40192.0.2.9/live",
        "rtsp://admin%3Ahunter2%40192.0.2.9/live",
        "rtsp://192.0.2.9:554/user=admin&password=x&channel=1&stream=0.sdp",
        "rtsp://192.0.2.9:554/user=admin_password=x_channel=1_stream=0.sdp?real",
        "rtsp://192.0.2.9:554/user%3Dadmin_password%3Dx_channel=1.sdp",
        "rtsp://192.0.2.9:554/live?channel=1;password=x",
        "rtsp://192.0.2.9:554/live?channel=1%3Buser=admin",
    ] {
        assert_eq!(without_login(none), None, "{none}");
    }
    assert_eq!(
        without_login(&format!("rtsp://a/{}", "x".repeat(4_000))),
        None
    );

    // A device that answers with its own password in the address.
    let make = make("uniview_camera");
    let mut bench = Bench::new(make.clone());
    bench.answers(
        "live_url",
        200,
        r#"{"Response":{"ResponseCode":0,"StatusCode":0,"Data":{"URL":"rtsp://admin:hunter2@192.0.2.31/media/video1"}}}"#,
    );
    let mut visit = Visit::new(&make, &mut bench);
    let (way, from) = now(visit.stream("main", 1, None, 0)).expect("an address");
    assert_eq!(way, 0);
    assert_eq!(
        from,
        From::Address {
            address: "rtsp://192.0.2.31/media/video1".into(),
            held_login: true
        }
    );
    // Nothing is at that address: the next way, by its number.
    let (way, from) = now(visit.stream("main", 1, None, 1)).expect("the printed form");
    assert_eq!((way, from), (1, From::Path("/media/video1".into())));
}

#[test]
fn an_address_somebody_typed_is_taken_as_it_is() {
    let make = make("rtsp_camera");
    let mut bench = Bench::new(make.clone());
    let mut visit = Visit::new(&make, &mut bench);
    let typed = "rtsp://u:p@192.0.2.50/h264";
    let (_, from) = now(visit.stream("main", 1, Some(typed), 0)).expect("the address");
    assert_eq!(
        from,
        From::Address {
            address: "rtsp://192.0.2.50/h264".into(),
            held_login: true
        }
    );
    let spoilt = now(visit.stream("main", 1, Some("rtsp://u:p/w@192.0.2.50/h264"), 0))
        .expect_err("half of a password would stand in it");
    assert!(!spoilt.why.contains("p/w"), "{spoilt:?}");
    assert!(spoilt.why.contains("typed"), "{spoilt:?}");
    assert_eq!(
        now(visit.stream("light", 1, None, 0))
            .expect_err("nobody typed one")
            .word,
        Word::NotAsked
    );
}

#[test]
fn film_is_played_from_the_devices_own_hour() {
    let path = |id: &str| {
        let make = make(id);
        let mut bench = Bench::new(make.clone());
        let mut visit = Visit::new(&make, &mut bench);
        visit.zone = Some(zone());
        let span = Span {
            from: "2026-07-25T08:05:07Z".into(),
            to: "2026-07-25T09:00:00Z".into(),
        };
        let film = now(visit.playback(2, &span)).expect("an address");
        assert!(film.reopen, "{id}");
        match film.from {
            From::Path(path) => path,
            other => panic!("{other:?}"),
        }
    };
    assert_eq!(
        path("dahua_recorder"),
        "/cam/playback?channel=2&starttime=2026_07_25_10_05_07&endtime=2026_07_25_11_00_00"
    );
    assert_eq!(
        path("uniview_recorder"),
        "/c2/b1784966707/e1784970000/replay/"
    );
    assert_eq!(
        path("hikvision_recorder"),
        "/ISAPI/Streaming/tracks/201?starttime=20260725T080507Z&endtime=20260725T090000Z"
    );
    let make = make("dahua_recorder");
    let mut bench = Bench::new(make.clone());
    let mut visit = Visit::new(&make, &mut bench);
    let why = now(visit.playback(2, &day())).expect_err("no zone");
    assert!(why.why.contains("time zone is not known"), "{why:?}");
}

#[test]
fn a_picture_that_is_switched_off_says_so() {
    let make = make("uniview_camera");
    let mut bench = Bench::new(make.clone());
    bench.answers(
        "get_thing",
        200,
        r#"{"Response":{"ResponseCode":0,"StatusCode":0,"Data":{"Enabled":0}}}"#,
    );
    let mut visit = Visit::new(&make, &mut bench);
    let why = now(visit.stream("still", 1, None, 0)).expect_err("it is off");
    assert_eq!(why.word, Word::Refused);
    assert!(why.why.contains("still.allowed"), "{why:?}");
}

#[test]
fn every_document_that_may_be_recorded_can_be_asked_for() {
    for id in files() {
        let make = make(id);
        let bench = Bench::new(make.clone());
        let Some(store) = &make.api.store else {
            continue;
        };
        let all = docs(&make)
            .into_iter()
            .chain(make.api.read_only_docs.iter().cloned());
        for doc in all {
            let ask = Ask::new(&store.read).on(1).with("doc", doc.as_str());
            make.render(Purpose::Read, &ask, &bench.know)
                .unwrap_or_else(|why| panic!("{id} {doc}: {why}"));
        }
    }
}
