//! What holds for every device there is, tried with more of them than anybody
//! would think up: evidence thrown together by chance, and bytes that make no
//! sense. The chance is the same in every run.

mod common;

use std::ops::Range;
use std::time::{Duration, Instant};

use common::{Chance, NOW, PLAIN, devices, seen};
use nocturne_identify::finder::{ANSWER_MAX, EXAMPLE_UUID};
use nocturne_identify::packs::Own;
use nocturne_identify::{
    Identity, LIST_MAX, Observation, PAGE_MAX, Packs, SEEN_MAX, Said, State, Strength, Word,
};
use serde_json::{Value, json};

/// How often something is tried: some seconds of work in a debug build. A
/// number and no time, so that a fast computer tries exactly what a slow one
/// does and nobody meets a failure another cannot repeat. Before a release, or
/// after a change of the engine, `NOCTURNE_TRIES=50` tries fifty times as much.
fn tries(count: usize) -> Range<usize> {
    let more = std::env::var("NOCTURNE_TRIES").ok();
    0..count * more.and_then(|more| more.parse().ok()).unwrap_or(1)
}

/// A single step that takes this long hangs, however busy the computer is.
const HANGS: Duration = Duration::from_secs(20);

/// A device made of the evidence of several.
fn thrown_together(chance: &mut Chance, all: &[Observation]) -> Vec<Observation> {
    (0..1 + chance.below(9))
        .map(|at| {
            let mut one = chance.of(all).clone();
            // Each over its own way, or the next would take its place.
            one.via = format!("way {at}");
            if chance.below(4) == 0 {
                one.login = None;
            }
            one
        })
        .collect()
}

fn everything_seen() -> Vec<Observation> {
    devices().into_iter().flat_map(|device| device.1).collect()
}

/// What supports an answer stands under it. So a word that rises although
/// nothing new stands there was raised by something that says nothing about it.
#[test]
fn evidence_that_supports_nothing_never_raises_a_word() {
    let packs = Packs::built_in();
    let all = everything_seen();
    let mut chance = Chance(44);
    let mut rose = 0;
    for _ in tries(3_000) {
        let mut known = thrown_together(&mut chance, &all);
        let before = packs.identify(&known, NOW);
        let mut more = match chance.below(5) {
            0 => Observation::nothing("onvif.model", State::Refused, NOW, ""),
            1 => seen("http.title", "Welcome"),
            2 => seen("nobody.knows", "Hikvision"),
            3 => seen("onvif.manufacturer", "General"),
            _ => chance.of(&all).clone(),
        };
        more.via = "the new one".to_owned();
        known.push(more.clone());
        let after = packs.identify(&known, NOW);
        for question in PLAIN {
            let (was, is) = (
                before.said(*question).unwrap(),
                after.said(*question).unwrap(),
            );
            if is.word > was.word {
                let supports = is.why.iter().any(|why| !was.why.contains(why));
                // Who knows the maker reads its model names as that maker means
                // them: "SD-10" is a projector of one and a camera of others.
                let names_a_maker = [&after.brand, &after.builder]
                    .into_iter()
                    .flat_map(|maker| maker.why.iter().chain(&maker.against))
                    .any(|why| why.via == more.via);
                let stands = |why| is.why.contains(why) || is.against.contains(why);
                let mut readings = was.why.iter().chain(&was.against);
                let reads_anew =
                    names_a_maker && readings.any(|why| why.says.ends_with(" so") && !stands(why));
                assert!(
                    supports || reads_anew,
                    "{question:?} rose by {more:?}:\n{was:#?}\n{is:#?}"
                );
                rose += 1;
            }
        }
    }
    assert!(rose > 100, "{rose} rose");
}

/// A statement that says something else than all a device said so far; none
/// when it is torn between all the kinds that stand here.
fn against(question: &str, was: &Said) -> Option<Observation> {
    let kinds = [
        ("printer", "_ipp._tcp"),
        ("recorder", "_axis-nvr._tcp"),
        ("speaker", "_sonos._tcp"),
        ("light", "_lifx._udp"),
    ];
    let (field, value) = match question {
        "kind" => {
            let other = |(kind, _): &&(&str, &str)| !was.values().iter().any(|one| one == kind);
            ("mdns.type", kinds.iter().find(other)?.1)
        }
        "brand" => ("maker.brand", "Nobody Else Ltd"),
        "model" => ("onvif.scope.hardware", "QZX-0000-NOBODY"),
        _ => ("maker.serial", "QZX0000NOBODY"),
    };
    let mut one = seen(field, value);
    one.via = "the one against".to_owned();
    Some(one)
}

fn one_less(word: Word) -> Word {
    match word {
        Word::Confirmed => Word::Sure,
        Word::Sure => Word::Likely,
        _ => Word::Possible,
    }
}

#[test]
fn what_excludes_an_answer_always_lowers_it_by_one_word() {
    let packs = Packs::built_in();
    let all = everything_seen();
    let mut chance = Chance(45);
    let mut tried = [0; 4];
    for _ in tries(2_000) {
        let known = thrown_together(&mut chance, &all);
        let before = packs.identify(&known, NOW);
        for (at, question) in ["kind", "brand", "model", "serial"].into_iter().enumerate() {
            let said = |identity: &Identity| match question {
                "kind" => identity.kind.clone(),
                "brand" => identity.brand.clone(),
                "model" => identity.model.clone(),
                _ => identity.serial.clone(),
            };
            let was = said(&before);
            if was.word == Word::Unknown || was.by.is_some() {
                continue;
            }
            let Some(one) = against(question, &was) else {
                continue;
            };
            let with = [&known[..], &[one]].concat();
            let is = said(&packs.identify(&with, NOW));
            if was
                .values()
                .iter()
                .any(|old| is.value.as_ref() == Some(old))
            {
                // By one word, however many speak against it.
                let was_lowered = was
                    .against
                    .iter()
                    .any(|why| why.strength.is_some_and(Strength::excludes));
                let most = if was_lowered {
                    was.word
                } else {
                    one_less(was.word)
                };
                assert!(is.word <= most, "{question}: {was:#?}\n{is:#?}");
                assert!(
                    is.against.iter().any(|why| why.via == "the one against"),
                    "and it is named: {is:#?}"
                );
            } else {
                // Another answer stands there now, or several; better than the
                // old one only when the new evidence is what speaks for it.
                let new_speaks = is.why.iter().any(|why| why.via == "the one against");
                assert!(is.word <= was.word || new_speaks, "{was:#?}\n{is:#?}");
            }
            tried[at] += 1;
        }
    }
    assert!(tried.iter().all(|count| *count > 100), "{tried:?}");
}

/// Text as the worst device on the network would write it.
fn nonsense(chance: &mut Chance, known: &[Value]) -> Value {
    let strange = [
        "\u{202e}live\u{2066}",
        "\0\0",
        "${model}",
        "'; DROP",
        "%s%n",
        "<x a='",
        "🎥",
        "\r\n\r\nHTTP/1.1",
        "(((((",
        "\\",
        "{uuid}",
        "ﬀ",
        "İ",
        "ß",
    ];
    match chance.below(9) {
        0 => Value::Null,
        1 => json!(chance.next()),
        2 => json!(f64::from_bits(chance.next())),
        3 => json!(
            (0..chance.below(40))
                .map(|_| chance.next() % 70_000)
                .collect::<Vec<_>>()
        ),
        4 => json!({"a": [{"b": null}]}),
        5 => Value::from((*chance.of(&strange)).repeat(1 + chance.below(3_000))),
        6 => {
            let bytes: Vec<u8> = (0..chance.below(200))
                .map(|_| chance.next() as u8)
                .collect();
            Value::from(String::from_utf8_lossy(&bytes).into_owned())
        }
        // A real one with something strange in the middle of it.
        _ => {
            let Some(text) = chance.of(known).as_str().map(str::to_owned) else {
                return json!(true);
            };
            let at = (0..=text.len())
                .cycle()
                .skip(chance.below(text.len() + 1))
                .find(|at| text.is_char_boundary(*at))
                .unwrap();
            Value::from(format!(
                "{}{}{}",
                &text[..at],
                chance.of(&strange),
                &text[at..]
            ))
        }
    }
}

#[test]
fn nothing_a_device_says_stops_the_engine() {
    let packs = Packs::built_in();
    let fields: Vec<&str> = packs.fields().collect();
    let known: Vec<Value> = everything_seen().into_iter().map(|one| one.value).collect();
    let mut chance = Chance(46);
    let mut longest = Duration::ZERO;
    for _ in tries(3_000) {
        let all: Vec<Observation> = (0..chance.below(20))
            .map(|_| {
                let field = *chance.of(&fields);
                let at = match chance.below(4) {
                    0 => i64::MIN,
                    1 => i64::MAX,
                    _ => NOW,
                };
                Observation::value(field, nonsense(&mut chance, &known), at, "192.0.2.31")
            })
            .collect();
        let one = Instant::now();
        let identity = packs.identify(&all, NOW);
        longest = longest.max(one.elapsed());
        for question in PLAIN {
            let said = identity.said(*question).unwrap();
            for why in said.why.iter().chain(&said.against) {
                // Nothing a device wrote may turn a sentence round, break it
                // in two or push it off the screen.
                let turns = |letter: char| {
                    letter.is_control() || ('\u{202a}'..='\u{202e}').contains(&letter)
                };
                assert!(!why.says.contains(turns), "{:?}", why.says);
                assert!(why.says.chars().count() < 800, "{:?}", why.says);
            }
        }
    }
    assert!(longest < HANGS, "{longest:?}");
}

/// More than any device has is cut, and the time it costs has an end.
#[test]
fn a_flood_of_evidence_is_cut() {
    let packs = Packs::built_in();
    let page = "Login to ".repeat(PAGE_MAX);
    let many: Vec<u32> = (0..200_000).collect();
    let mut all: Vec<Observation> = (0..SEEN_MAX * 20)
        .map(|at| {
            let mut one = seen("http.title", format!("Login to {at}"));
            one.via = format!("way {at}");
            one.at = NOW - 1_000_000;
            one
        })
        .collect();
    all.push(seen("rtsp.sdp", page));
    all.push(seen("ports.tcp", json!(many)));
    all.push(seen("ipp.make_and_model", "HP LaserJet M404dn"));
    let start = Instant::now();
    let identity = packs.identify(&all, NOW);
    assert!(start.elapsed() < HANGS, "{:?}", start.elapsed());
    assert_eq!(
        identity.kind.value.as_deref(),
        Some("printer"),
        "the newest are kept"
    );
    // What a list holds beyond its limit is not looked at.
    let mut ports: Vec<u32> = vec![1; LIST_MAX];
    ports.push(502);
    assert!(
        !packs
            .identify(&[seen("ports.any", json!(ports))], NOW)
            .careful
    );
    ports.swap(0, LIST_MAX);
    assert!(
        packs
            .identify(&[seen("ports.any", json!(ports))], NOW)
            .careful
    );
}

#[test]
fn a_persons_word_is_never_pushed_out_by_newer_sightings() {
    let packs = Packs::built_in();
    let mut word = seen("person.kind", "camera").told();
    word.at = NOW - 400 * 24 * 3_600_000;
    let mut all = vec![word];
    all.extend((0..SEEN_MAX * 2).map(|at| {
        let mut one = seen("http.title", format!("Login to {at}"));
        one.via = format!("way {at}");
        one
    }));
    let kind = packs.identify(&all, NOW).kind;
    assert_eq!(kind.value.as_deref(), Some("camera"));
    assert_eq!(kind.word, Word::Confirmed);
}

/// What nothing follows from is named under every question. A page of nonsense
/// would stand there six times, in every list that is sent to a screen.
#[test]
fn a_page_nobody_understands_is_kept_short_under_the_answers() {
    let packs = Packs::built_in();
    let page = "\u{202e}<b>".repeat(PAGE_MAX);
    let broken = |field: &str, value: Value| Observation {
        value,
        ..Observation::nothing(field, State::Broken, NOW, "")
    };
    let many = vec![page.clone(); 50];
    for value in [json!(page), json!(many), json!({"a": page})] {
        let all = [
            broken("http.title", value.clone()),
            broken("onvif.model", value),
        ];
        let identity = packs.identify(&all, NOW);
        let text = serde_json::to_string(&identity).unwrap();
        assert!(text.contains("makes no sense"), "it is told: {text}");
        assert!(text.len() < 200_000, "{} bytes", text.len());
        assert!(!text.contains('\u{202e}'), "and turns no line round");
    }
}

/// Spoils bytes the way a bad line, a bad device or a bad person would.
fn spoil(chance: &mut Chance, bytes: &mut Vec<u8>) {
    for _ in 0..1 + chance.below(6) {
        let at = chance.below(bytes.len() + 1);
        match chance.below(6) {
            0 => bytes.truncate(at),
            1 => bytes.insert(at, chance.next() as u8),
            2 if at < bytes.len() => bytes[at] ^= 1 << chance.below(8),
            3 if at < bytes.len() => bytes[at] = *chance.of(b"<>{}[]\"&;:\0\xff"),
            4 => {
                let piece = bytes[at..bytes.len().min(at + 60)].to_vec();
                for _ in 0..chance.below(200) {
                    bytes.splice(at..at, piece.iter().copied());
                }
            }
            _ => bytes.extend((0..chance.below(40)).map(|_| chance.next() as u8)),
        }
    }
}

#[test]
fn nothing_that_comes_in_on_a_port_stops_a_finder() {
    let packs = Packs::built_in();
    let info =
        r#"{"mac":"3c:ef:8c:00:00:01","params":{"deviceInfo":{"DeviceClass":"VTO","Init":150}}}"#;
    let dahua = [
        &hex::decode("2000000044484950").unwrap()[..],
        &[0; 24],
        info.as_bytes(),
    ]
    .concat();
    let xml =
        format!("<ProbeMatch><Uuid>{EXAMPLE_UUID}</Uuid><MAC>c0-56-e3-00-00-01</MAC></ProbeMatch>");
    let answers = [
        ("dahua_search", dahua),
        ("hikvision_search", xml.into_bytes()),
        (
            "ubiquiti_search",
            hex::decode("010000140100060418d60000010b000441502d31").unwrap(),
        ),
        (
            "mikrotik_neighbours",
            hex::decode("000000010001000608550c0000010005000252 31".replace(' ', "")).unwrap(),
        ),
    ];
    for (id, answer) in &answers {
        let read = packs
            .finder(id)
            .unwrap()
            .read(EXAMPLE_UUID, answer, NOW, "");
        assert!(read.is_ok(), "{id} is right before it is spoilt: {read:?}");
    }
    let mut chance = Chance(47);
    let mut read = 0;
    for _ in tries(20_000) {
        let (id, answer) = chance.of(&answers);
        let mut bytes = answer.clone();
        spoil(&mut chance, &mut bytes);
        let one = Instant::now();
        if let Ok(seen) = packs
            .finder(id)
            .unwrap()
            .read(EXAMPLE_UUID, &bytes, NOW, "")
        {
            assert!(bytes.len() <= ANSWER_MAX);
            read += 1;
            packs.identify(&seen, NOW);
        }
        for question in packs.questions() {
            question.read(200, None, &bytes);
        }
        assert!(one.elapsed() < HANGS, "{id}: {}", hex::encode(&bytes));
    }
    assert!(read > 1_000, "{read} could still be read");
}

/// A pack comes from a file somebody was sent. It is read or refused.
#[test]
fn nothing_in_a_file_stops_the_reading_of_a_pack() {
    let packs = Packs::built_in();
    let text = "
makers:
  - {id: gatewell, name: Gatewell, models: [{re: '^GW-[0-9]+', kind: intercom, match: [GW-20]}]}
rules:
  - {id: gate, see: http.title, re: '^Gatewell (?P<model>GW-[0-9]+)$', gives: {builder: gatewell, model: '${model}'},
     strength: B, from: idea, match: [{v: Gatewell GW-20, model: GW-20}], reject: [Gatewell]}
  - {id: gate_ports, see: ports.tcp, table: {4321: gatewell}, gives: {builder: '${table}'}, strength: E, from: idea,
     match: [4321], reject: [80]}
off: [icon_hash]
";
    let own = |text: String| Own {
        name: "ours.yaml".to_owned(),
        text,
        asks_on: Vec::new(),
    };
    if let Err(refused) = packs.lay_over(&own(text.to_owned())) {
        panic!("it is right before it is spoilt: {refused}");
    }
    let mut chance = Chance(48);
    for _ in tries(2_000) {
        let mut bytes = text.as_bytes().to_vec();
        spoil(&mut chance, &mut bytes);
        let spoilt = String::from_utf8_lossy(&bytes).into_owned();
        let one = Instant::now();
        if let Err(refused) = packs.lay_over(&own(spoilt.clone())) {
            assert!(!refused.mistakes.is_empty(), "{spoilt}");
        }
        assert!(one.elapsed() < HANGS, "{spoilt}");
    }
}
