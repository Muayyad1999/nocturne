//! Everything that reads what came over the network, fed with what nobody
//! would send on purpose. The same numbers in every run: what fails once
//! fails again. `NOCTURNE_CHANCE=20` tries twenty times as much.

use serde_json::{Map, Value, json};

use super::super::deed::Wish;
use super::super::tree::{self, Node, Path};
use super::super::{Outcome, Reply, Span, Target, Visit, forms, time};
use super::bench::{Bench, documented, now, root};
use super::{FILES, make};
use crate::camera::{self, Is, TOPICS};
use crate::profile::{Origin, Registry};

/// xorshift64*.
#[derive(Clone, Debug)]
pub struct Dice(u64);

impl Dice {
    pub fn new(seed: u64) -> Dice {
        Dice(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }

    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    /// Below `end`, which is not nought.
    pub fn below(&mut self, end: usize) -> usize {
        (self.next() >> 16) as usize % end
    }

    fn of<'a, T>(&mut self, all: &'a [T]) -> &'a T {
        &all[self.below(all.len())]
    }

    /// Spoils a text in one of the ways that answers are spoilt.
    pub fn spoil(&mut self, text: &mut Vec<u8>) {
        for _ in 0..=self.below(4) {
            if text.is_empty() {
                text.push(self.next() as u8);
                continue;
            }
            let at = self.below(text.len());
            let to = (at + 1 + self.below(40)).min(text.len());
            match self.below(9) {
                0 => text[at] = self.next() as u8,
                1 => text.truncate(at),
                2 => {
                    text.drain(at..to);
                }
                3 => {
                    let twice = text[at..to].to_vec();
                    text.splice(at..at, twice);
                }
                4 => {
                    let sign = *self.of(b"{}[]<>&;=.,:\"'\\/-+e0189%\n\r\t \0\xff\xc3");
                    text.insert(at, sign);
                }
                5 => {
                    let much = *self.of(&[
                        "99999999999999999999999999",
                        "-9223372036854775808",
                        "4294967296",
                        "1e999",
                        "-0",
                        "0.1",
                        "null",
                        "true",
                        "",
                        "[4294967295]",
                        "[1023]",
                        "&#0;",
                        "&#x110000;",
                        "]]>",
                        "<![CDATA[",
                        "\u{202e}",
                        "\u{feff}",
                        "é",
                    ]);
                    text.splice(at..to, much.bytes());
                }
                6 => {
                    let sign = *self.of(b"[{<(");
                    text.splice(at..at, std::iter::repeat_n(sign, 300));
                }
                7 => {
                    // One number for another.
                    if let Some(digit) = text.iter().skip(at).position(u8::is_ascii_digit) {
                        text[at + digit] = b'0' + self.below(10) as u8;
                    }
                }
                _ => {
                    let from = self.below(text.len());
                    let end = (from + 1 + self.below(200)).min(text.len());
                    let other = text[from..end].to_vec();
                    text.splice(at..to, other);
                }
            }
        }
        text.truncate(300_000);
    }
}

fn rounds(count: usize) -> usize {
    let times = std::env::var("NOCTURNE_CHANCE")
        .ok()
        .and_then(|text| text.parse::<usize>().ok())
        .unwrap_or(1);
    count * times.max(1)
}

const IDS: [&str; 6] = [
    "dahua_camera",
    "dahua_recorder",
    "uniview_camera",
    "uniview_recorder",
    "hikvision_camera",
    "hikvision_recorder",
];

/// Every documented answer of the makers, as it stands in its file.
fn answers() -> Vec<Vec<u8>> {
    let mut all = Vec::new();
    let mut dirs = vec![root()];
    while let Some(dir) = dirs.pop() {
        for entry in std::fs::read_dir(dir).expect("the answers") {
            let path = entry.expect("an entry").path();
            if path.is_dir() {
                dirs.push(path);
            } else if path.extension().is_some_and(|kind| kind == "txt") {
                let text = std::fs::read_to_string(&path).expect("readable");
                all.push((path, super::bench::Documented::read(&text).body));
            }
        }
    }
    all.sort();
    all.into_iter().map(|(_, body)| body).collect()
}

fn size(node: &Node) -> usize {
    node.leaves().len()
}

#[test]
fn a_spoilt_answer_is_read_or_refused_and_never_grows() {
    let answers = answers();
    assert!(answers.len() > 150);
    let mut dice = Dice::new(1);
    let (mut read, mut refused) = (0, 0);
    for _ in 0..rounds(12_000) {
        let mut body = dice.of(&answers).clone();
        dice.spoil(&mut body);
        let text = String::from_utf8_lossy(&body).into_owned();
        for tree in [
            tree::keys(&text, "table."),
            tree::json(&body),
            tree::xml(&text).map(|(_, tree)| tree),
        ] {
            match tree {
                Ok(tree) => {
                    read += 1;
                    // A name takes a sign at least, and its end another one.
                    assert!(size(&tree) <= body.len() + 1, "{text}");
                    let again = Node::from_json(&tree.as_json());
                    assert!(size(&again) <= size(&tree) + 1);
                }
                Err(why) => {
                    refused += 1;
                    assert!(why.to_string().len() < 400, "{why}");
                }
            }
        }
        if let Ok((root, tree)) = tree::xml(&text) {
            // What is written into a document comes back out of it.
            if let Some((path, _)) = tree.leaves().first()
                && let Ok(path) = Path::read(path)
                && let Some(new) = tree::xml_with(&text, &tree, &[(path.clone(), "a<b&\"c".into())])
            {
                let (root_again, tree) = tree::xml(&new).expect("still XML");
                assert_eq!(root, root_again);
                assert_eq!(tree.text_at(&path), Some(json!("a<b&\"c")), "{new}");
            }
        }
    }
    assert!(
        read > 3_000 && refused > 3_000,
        "{read} read, {refused} not"
    );
}

#[test]
fn a_camera_that_answers_nonsense_is_heard_to_the_end() {
    let mut dice = Dice::new(2);
    let span = Span {
        from: "2026-12-25T00:00:00Z".into(),
        to: "2026-12-26T00:00:00Z".into(),
    };
    let target = Target {
        channel: 1,
        ..Target::default()
    };
    let makes: Vec<_> = IDS.into_iter().map(make).collect();
    for round in 0..rounds(40) {
        for make in &makes {
            let mut bench = Bench::new(make.clone());
            bench.know.zone = Some(super::files::zone());
            bench.mangle = Some(Dice::new(dice.next()));
            let mut visit = Visit::new(make, &mut bench);
            visit.zone = Some(super::files::zone());
            for topic in TOPICS {
                let reading = now(visit.topic(topic.name, target, Some(&span)));
                bounded(&reading.rows);
            }
            bounded(&now(visit.channels()).rows);
            bounded(&now(visit.recordings(1, &span)).rows);
            bounded(&now(visit.presets(1)).rows);
            let _ = now(visit.days(1, 2026, 12));
            for property in camera::PROPERTIES {
                let setting = now(visit.setting(property.name, target));
                // What was read fits what we said it is, whatever came.
                for (field, value) in &setting.ours {
                    let is = property.field(field).expect("a field");
                    if let Value::Object(said) = value
                        && said.contains_key("says")
                    {
                        continue;
                    }
                    assert!(is_a(is, value), "{} {field}: {value}", property.name);
                }
                if let Some((field, value)) = setting.ours.iter().next() {
                    let want: Map<String, Value> =
                        [(field.clone(), value.clone())].into_iter().collect();
                    if let Ok(prepared) = now(visit.prepare(property.name, target, &want, None)) {
                        now(visit.write(property.name, target, &want, prepared.way));
                    }
                }
            }
            for word in camera::USES {
                let wish = Wish {
                    channel: 1,
                    word: Some("start".into()),
                    ..Wish::default()
                };
                now(visit.act(word, &wish));
            }
            for stream in ["main", "light", "third", "still"] {
                let _ = now(visit.stream(stream, 1, None, 0));
            }
            // A search that goes on for ever ends here too.
            assert!(
                bench.sent.len() < 4_000,
                "{} in round {round}: {} requests",
                make.id,
                bench.sent.len()
            );
        }
    }
}

/// The kind of value that was promised. How far it goes is the device's own
/// word, and is shown as it came.
fn is_a(is: Is, value: &Value) -> bool {
    match is {
        Is::Whole(..) => value.is_i64(),
        Is::Number | Is::Percent | Is::Place => value.is_number(),
        Is::Text | Is::Moment => value.is_string(),
        Is::List => value
            .as_array()
            .is_some_and(|list| list.iter().all(Value::is_string)),
        Is::Any => true,
        Is::Bool | Is::Word(_) | Is::Address | Is::Week | Is::Area => {
            super::super::field::fits(is, value).is_ok()
        }
    }
}

fn bounded(rows: &[Map<String, Value>]) {
    assert!(rows.len() <= 20_000, "{}", rows.len());
}

#[test]
fn a_spoilt_report_is_an_event_or_nothing() {
    let mut dice = Dice::new(3);
    for id in ["dahua_recorder", "hikvision_camera"] {
        let make = make(id);
        let whole = documented(id, "listen", None).expect("a stream").body;
        for _ in 0..rounds(4_000) {
            let mut body = whole.clone();
            dice.spoil(&mut body);
            let (_, mut listener) = make.listener().expect("it reports");
            let mut told = 0;
            let mut rest = &body[..];
            while !rest.is_empty() {
                let (piece, after) = rest.split_at((1 + dice.below(300)).min(rest.len()));
                told += listener.hear(piece).len();
                rest = after;
            }
            assert!(told <= body.len() / 3 + 1, "{told} out of {}", body.len());
        }
    }
}

#[test]
fn a_verdict_is_given_on_every_answer() {
    let mut dice = Dice::new(4);
    let answers = answers();
    for id in IDS {
        let make = make(id);
        let requests: Vec<_> = make.api.requests.values().collect();
        for _ in 0..rounds(1_500) {
            let request = dice.of(&requests);
            let mut body = dice.of(&answers).clone();
            if dice.below(2) == 0 {
                dice.spoil(&mut body);
            }
            let status = *dice.of(&[
                200, 200, 204, 301, 400, 401, 403, 404, 500, 501, 599, 0, 65535,
            ]);
            let kind = *dice.of(&[
                "application/json",
                "text/plain",
                "application/xml",
                "",
                "image/jpeg",
                "\u{0}",
            ]);
            let heard = make.judge(
                request,
                &Reply {
                    status,
                    kind,
                    body: &body,
                },
            );
            if heard.outcome != Outcome::Done {
                assert_eq!(size(&heard.tree), 0, "what is no good answer is not read");
            }
            assert!(
                heard.why.as_ref().is_none_or(|why| why.len() < 700),
                "{:?}",
                heard.why
            );
        }
    }
}

#[test]
fn a_spoilt_text_is_no_time_no_zone_and_no_area() {
    let mut dice = Dice::new(5);
    let likely = [
        "2026-12-25T10:05:07+01:00",
        "2026-12-25T09:05:07Z",
        "2026-12-25 10:05:07",
        "CST-8:00:00",
        "CET-1:00:00DST01:00:00,M3.5.0/02:00:00,M10.5.0/03:00:00",
        "GMT+05:45",
        "24:00:00",
        "1 08:00:00-18:00:00",
        "255.255.252.0",
        "3c:ef:8c:00:00:01",
        "fffffc000000",
        "gf8A/w==",
        "rtsp://admin:a%40b@192.0.2.31:554/x?y=1",
        "Encode[0].MainFormat[*].Video",
    ];
    for _ in 0..rounds(60_000) {
        let mut text = dice.of(&likely).as_bytes().to_vec();
        dice.spoil(&mut text);
        let text = String::from_utf8_lossy(&text).into_owned();
        time::iso(&text);
        time::device_local(&text);
        time::clock(&text);
        if let Some(offset) = time::gmt_text(&text) {
            assert_eq!(
                time::gmt_text(&time::as_gmt_text(offset)),
                Some(offset),
                "{text}"
            );
        }
        if let Some(posix) = time::Posix::read(&text) {
            let zone = posix.zone();
            for month in 1..=12 {
                let day = chrono::NaiveDate::from_ymd_opt(2026, month, 28).expect("a day");
                let noon = day.and_hms_opt(2, 30, 0).expect("an hour");
                if let Some(utc) = zone.utc(noon) {
                    zone.local(utc);
                }
            }
        }
        forms::mac(&text);
        if let Some(prefix) = forms::mask(&text) {
            assert_eq!(
                forms::as_mask(i64::from(prefix)).as_deref(),
                Some(text.trim())
            );
        }
        if let Some(area) = forms::area_from_packbits(&text) {
            let again = forms::area_as_packbits(&area);
            assert_eq!(forms::area_from_packbits(&again), Some(area));
        }
        if let Some(area) = forms::area_from_hex(&text) {
            assert_eq!(forms::area_from_hex(&forms::area_as_hex(&area)), Some(area));
        }
        if let Some((address, _)) = super::super::deed::without_login(&text) {
            let host = address.split("//").nth(1).unwrap_or_default();
            let host = host.split(['/', '?', '#']).next().unwrap_or_default();
            assert!(!host.contains('@'), "{text} -> {address}");
        }
        if let Ok(path) = Path::read(&text) {
            let mut node = Node::default();
            node.put(&path, json!(1));
            assert!(size(&node) <= 1);
        }
    }
}

/// A file is written by a person, and may come from the network all the same.
#[test]
fn a_spoilt_file_is_loaded_or_refused() {
    let mut dice = Dice::new(6);
    let files: Vec<Vec<u8>> = FILES
        .iter()
        .map(|id| {
            let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("profiles")
                .join(format!("{id}.yaml"));
            std::fs::read(path).expect("the file")
        })
        .collect();
    let (mut registry, _) = Registry::builtin();
    let (mut good, mut bad) = (0, 0);
    for _ in 0..rounds(400) {
        let mut text = dice.of(&files).clone();
        dice.spoil(&mut text);
        let text = String::from_utf8_lossy(&text).into_owned();
        match registry.add(&text, Origin::User) {
            Ok(_) => good += 1,
            Err(error) => {
                bad += 1;
                let told: usize = error.problems.iter().map(String::len).sum();
                assert!(told < 200_000, "{told} signs of complaint");
            }
        }
    }
    assert!(good > 20 && bad > 100, "{good} good, {bad} bad");
}

/// So that the bench can be told to spoil what it answers.
pub fn spoilt(dice: &mut Option<Dice>, body: &mut Vec<u8>) {
    if let Some(dice) = dice
        && dice.below(3) == 0
    {
        dice.spoil(body);
    }
}

#[test]
fn the_dice_fall_the_same_way_twice() {
    let throw = || {
        let mut dice = Dice::new(7);
        let mut text = b"table.General.MachineName=Gate".to_vec();
        (0..50).for_each(|_| dice.spoil(&mut text));
        text
    };
    assert_eq!(throw(), throw());
}
