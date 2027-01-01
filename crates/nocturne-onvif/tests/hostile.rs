//! What a stranger sends. Answers of real devices with something broken in
//! them, over and over, from a fixed seed: nothing here may panic, run on
//! without an end, or take a secret with it into what it says.

mod common;

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use chrono::TimeDelta;
use common::shelf::Shelf;
use common::*;
use nocturne_onvif::{
    Address, Args, Class, Device, Fields, Fill, Names, Op, Profile, Purpose, Recording, Speed,
    Target, WAYS, Zone, answer, http, question, read_lasting, read_moment, streams, tree, xml,
};
use pretty_assertions::assert_eq;
use serde_json::json;

/// Good enough for breaking things, and the same on every machine.
struct Dice(u64);

impl Dice {
    fn roll(&mut self, below: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % below.max(1) as u64) as usize
    }

    fn one<'a, T: ?Sized>(&mut self, of: &[&'a T]) -> &'a T {
        of[self.roll(of.len())]
    }
}

impl Dice {
    /// `FUZZ=7` begins somewhere else and goes on for seven times as long: for
    /// an evening, by hand.
    fn new(seed: u64) -> Dice {
        Dice(seed ^ (times() as u64 - 1))
    }
}

fn times() -> usize {
    let times = std::env::var("FUZZ").ok().and_then(|n| n.parse().ok());
    times.unwrap_or(1).max(1)
}

/// What breaks a program that believes what it reads.
const NASTY: &[&str] = &[
    "",
    " ",
    "-1",
    "0",
    "1e999",
    "-1e999",
    "NaN",
    "inf",
    "4294967296",
    "18446744073709551616",
    "-9223372036854775808",
    "0x10",
    "1.0.0",
    "PT",
    "PT-1S",
    "P99999999999999Y",
    "PT1e99S",
    "true",
    "TRUE ",
    "9999-12-31T23:59:59Z",
    "0000-00-00T00:00:00Z",
    "2026-02-30T25:61:61Z",
    "+262143-12-31T00:00:00Z",
    "<",
    ">",
    "&",
    "&amp;",
    "&#0;",
    "&#xD800;",
    "&#x110000;",
    "&lol;",
    "]]>",
    "<![CDATA[",
    "<!--",
    "-->",
    "<!DOCTYPE a [<!ENTITY b \"c\">]>",
    "<?xml?>",
    "</a>",
    "<a>",
    "<a",
    "/>",
    "\"",
    "'",
    "\0",
    "\u{FEFF}",
    "\u{202E}",
    "ä",
    "\u{10FFFF}",
    "xmlns=\"\"",
    "xmlns:tt=\"\"",
    "http://",
    "http://[::1",
    "rtsp://a:b@c:99999/",
    "http://192.0.2.14/",
    "http://203.0.113.9/",
    "//",
    "CET-1CEST,M3.5.0,M10.5.0/3",
    "M13.9.9/99",
    "255.255.255.255",
    "::",
    "192.0.2.14",
    "33",
];

/// Breaks it in one to six places.
fn broken(good: &[u8], dice: &mut Dice) -> Vec<u8> {
    let mut bad = good.to_vec();
    for _ in 0..=dice.roll(6) {
        let at = dice.roll(bad.len());
        let more = (at + 1 + dice.roll(64)).min(bad.len());
        match dice.roll(9) {
            0 => bad.truncate(at),
            1 if !bad.is_empty() => bad[at] = dice.roll(256) as u8,
            2 if !bad.is_empty() => drop(bad.drain(at..more)),
            3 => {
                let twice = bad[at.min(more)..more].to_vec();
                bad.splice(at..at, twice);
            }
            4 => {
                let word = dice.one(NASTY);
                bad.splice(at..at, word.bytes());
            }
            // The likeliest to get through to what reads the values: a text or
            // an attribute, whole, for something else.
            _ => {
                let (open, close) = if dice.roll(2) == 0 {
                    (b'>', b'<')
                } else {
                    (b'"', b'"')
                };
                let Some(from) = bad[at.min(bad.len())..].iter().position(|b| *b == open) else {
                    continue;
                };
                let from = at + from + 1;
                let Some(to) = bad[from..].iter().position(|b| *b == close) else {
                    continue;
                };
                let word = dice.one(NASTY);
                bad.splice(from..from + to, word.bytes());
            }
        }
    }
    bad
}

/// Nothing an honest device sends takes longer, and nobody waits for one.
fn soon<T>(what: &str, run: impl FnOnce() -> T) -> T {
    within(5, what, run)
}

fn within<T>(seconds: u64, what: &str, run: impl FnOnce() -> T) -> T {
    let begun = Instant::now();
    let done = run();
    assert!(
        begun.elapsed() < Duration::from_secs(seconds),
        "{what}: {:?}",
        begun.elapsed()
    );
    done
}

/// As much as an answer may hold, and every one of it another: what looks at
/// all of them for each of them would still be at it tomorrow.
#[test]
fn a_flood_of_different_names_costs_no_more_than_one_of_the_same() {
    let children: String = (0..190_000).map(|n| format!("<n{n}/>")).collect();
    let names = message(&format!(
        "<tev:GetEventPropertiesResponse>{children}</tev:GetEventPropertiesResponse>"
    ));
    within(20, "names", || {
        let told = answer(Op::GetEventProperties, &names).unwrap();
        assert_eq!(told.as_object().unwrap().len(), 190_000);
    });

    let all: String = (0..50_000)
        .map(|n| {
            format!("<Profiles token=\"{n}\"><VideoEncoderConfiguration token=\"{n}\"/></Profiles>")
        })
        .collect();
    let profiles = message(&format!(
        "<trt:GetProfilesResponse>{all}</trt:GetProfilesResponse>"
    ));
    within(20, "profiles", || {
        let told = answer(Op::GetProfiles, &profiles).unwrap();
        let all: Vec<Profile> = serde_json::from_value(told).unwrap();
        assert_eq!(all.len(), 50_000);
        assert!(all[1].encoder.is_some());
        assert!(soon("streams", || streams(&all, "0")).main.is_some());
    });

    // And it can go back: an object of a setting, or the marks of a pull point.
    let spaces: String = (0..60_000)
        .map(|n| format!("<a xmlns=\"u{n}\"/><b xmlns=\"u{n}\" c=\"1\"/>"))
        .collect();
    let hundred: String = (0..250)
        .map(|n| format!(" xmlns:p{n}=\"s{n}\" a{n}=\"p{n}:x\""))
        .collect();
    let deep = (0..30).fold(String::from("<e/>").repeat(50_000), |inside, level| {
        let hundred = hundred.replace("=\"s", &format!("=\"{}", ["s", "t"][level % 2]));
        format!("<d{hundred}>{inside}</d>")
    });
    for (what, text) in [("namespaces", spaces), ("prefixes", deep)] {
        let element = xml::read(format!("<x>{text}</x>").as_bytes()).unwrap();
        let written = within(20, what, || xml::write(&element));
        // All of them stand on the outermost one, and that is more than we read
        // ourselves: such a device is refused when its object is to go back.
        let again = xml::read(written.as_bytes());
        assert_eq!(again.is_ok(), what == "prefixes", "{what}");
    }
}

#[test]
fn broken_answers_end_in_a_value_or_in_a_reason() {
    let mut dice = Dice::new(0x6e6f_6374_7572_6e65);
    let all: Vec<(Op, Vec<u8>)> = RECORDED
        .iter()
        .map(|(name, op)| (*op, recorded(name)))
        .collect();
    let (mut read, mut refused) = (0, 0);
    for round in 0..3000 * times() {
        let (op, good) = &all[dice.roll(all.len())];
        let bad = broken(good, &mut dice);
        // Sometimes it is the answer to something else.
        let op = if dice.roll(10) == 0 {
            all[dice.roll(all.len())].0
        } else {
            *op
        };
        soon(&format!("round {round}, {op:?}"), || {
            if let Ok(element) = xml::read(&bad) {
                // What is written back to a device is what was read from it.
                let text = xml::write(&element);
                let again = xml::read(text.as_bytes())
                    .unwrap_or_else(|why| panic!("{round}, {why}: {text}"));
                assert_eq!(xml::write(&again), xml::write(&element), "round {round}");
            }
            let _ = tree(op, &bad);
            match answer(op, &bad) {
                Ok(told) => {
                    read += 1;
                    if let Ok(all) = serde_json::from_value::<Vec<Profile>>(told) {
                        streams(&all, "000");
                    }
                }
                Err(why) => {
                    refused += 1;
                    assert!(why.to_string().len() < 2000, "round {round}: {why}");
                }
            }
        });
    }
    // Both happen often, or this looks at nothing.
    assert!(
        read > 500 && refused > 500,
        "{read} read, {refused} refused"
    );
}

#[test]
fn broken_words_end_in_a_value_or_in_none() {
    let mut dice = Dice::new(0x6c61_6d70);
    let good = [
        "2026-12-25T09:30:00.123Z",
        "2026-12-25T09:30:00+05:30",
        "PT1H30M2.5S",
        "P1DT2H",
        "CET-1CEST,M3.5.0/2,M10.5.0/3",
        "<+0330>-3:30",
        "UTC-02:00",
        "http://192.0.2.14:8080/a?b=c",
        "rtsp://user:pa/ss@word@192.0.2.14/x",
        "http://[2001:db8::1]:80/onvif",
    ];
    for _ in 0..40_000 * times() {
        let word = broken(dice.one(&good).as_bytes(), &mut dice);
        let word = String::from_utf8_lossy(&word).into_owned();
        read_moment(&word);
        read_lasting(&word);
        if let Some(zone) = Zone::read(&word) {
            assert_eq!(Zone::read(&zone.write()), Some(zone), "{word}");
        }
        if let Some(address) = Address::read(&word) {
            let (shown, debugged) = (address.to_string(), format!("{address:?}"));
            let told = shown.contains("user:pa") || debugged.contains("user:pa");
            // With something before the name it is a path that holds an `@`.
            let is_login = word.trim().starts_with("rtsp://user:pa/ss@word@")
                && word.matches("user:pa").count() == 1;
            assert!(!(told && is_login), "{word}: {shown}");
        }
        // Whatever stands around it, and however long it is.
        let secrets = secrets(&["pa/ss@word", "a&b"]);
        let said = format!("{word}pa/ss@word{word}a&amp;b{word}");
        let starred = secrets.out_of(&said);
        assert!(
            !starred.contains("pa/ss@word") && !starred.contains("a&amp;b"),
            "{said}"
        );
    }
}

#[tokio::test]
async fn broken_http_ends_in_a_reply_or_in_a_reason() {
    let mut dice = Dice::new(0x7069_7065);
    let good: [&[u8]; 4] = [
        b"HTTP/1.1 200 OK\r\nContent-Length: 11\r\nContent-Type: application/soap+xml\r\n\r\nhello world",
        b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n5\r\nhello\r\n6\r\n world\r\n0\r\n\r\n",
        b"HTTP/1.1 401 No\r\nWWW-Authenticate: Digest realm=\"a\", nonce=\"b\"\r\nContent-Length: 0\r\n\r\n",
        b"HTTP/1.1 100 Continue\r\n\r\nHTTP/1.1 400 Bad\r\n\r\n<x/>",
    ];
    let request = question(Op::GetHostname, &Args::none(), Purpose::Read, None).unwrap();
    let fill = Fill {
        secret: &|_| None,
        now: start(),
        message: [0; 16],
    };
    let body = request.bytes(&fill).unwrap();
    let to = Address::read("http://192.0.2.14/x").unwrap();
    let mut whole = 0;
    for _ in 0..20_000 * times() {
        let bad = broken(dice.one(&good), &mut dice);
        let mut io = tokio::io::join(bad.as_slice(), tokio::io::sink());
        if let Ok(reply) = http::exchange(&mut io, &to, &request, &body, &[]).await {
            whole += 1;
            assert!(reply.body.len() <= bad.len());
            assert!((200..600).contains(&reply.status));
        }
    }
    assert!(whole > 2000, "{whole}");
}

/// A whole device that lies: everything that can be read from it is read, and
/// everything that can be changed is planned and sent.
#[tokio::test]
async fn a_device_that_lies_all_the_time_harms_nobody() {
    let dice = Arc::new(Mutex::new(Dice::new(0x6c69_6172)));
    let changes = [
        ("name.device", json!({"text": "gate"})),
        ("name.channel", json!({"text": "Gate"})),
        ("text.own", json!({"text": "x", "left": 0.5, "top": 0.5})),
        (
            "network.ipv4",
            json!({"address": "192.0.2.15", "prefix": 24, "dns1": "192.0.2.1"}),
        ),
        ("network.ports", json!({"http": 8080})),
        (
            "network.allow",
            json!({"enabled": true, "kind": "only", "only": ["192.0.2.0/24"]}),
        ),
        ("time.zone", json!({"offset_min": 120})),
        ("time.summer", json!({"enabled": false})),
        ("time.now", json!({"now": "now"})),
        (
            "video.main",
            json!({"codec": "h265", "fps": 12, "kbps": 1000, "quality": 50}),
        ),
        ("picture.look", json!({"brightness": 30})),
        ("picture.exposure", json!({"longest_ms": 30})),
        ("picture.turn", json!({"turn": "none"})),
        (
            "picture.masks",
            json!({"enabled": true, "left": 0.1, "top": 0.1, "right": 0.2, "bottom": 0.2}),
        ),
    ];
    let (mut planned, mut met) = (0, 0);
    for round in 0..80 * times() {
        let camera = Camera::new(Login::Open);
        let (mut shelf, dice) = (Shelf::new(), dice.clone());
        camera.script(move |asked| {
            let mut dice = dice.lock().unwrap();
            let good = if asked.op.class() == Class::Read {
                let known = RECORDED.iter().find(|(_, op)| *op == asked.op);
                match (shelf.lists.contains_key(&asked.op), known) {
                    (true, _) => shelf.answer(asked)?.ok()?.1,
                    (false, Some((name, _))) => recorded(name),
                    _ => return None,
                }
            } else {
                let name = asked.body().name().to_owned();
                message(&format!("<r:{name}Response xmlns:r=\"urn:r\"/>"))
            };
            // Now and then it is honest, or nobody gets past the first step.
            let said = if dice.roll(3) == 0 {
                broken(&good, &mut dice)
            } else {
                good
            };
            Some(Ok((if dice.roll(30) == 0 { 500 } else { 200 }, said)))
        });
        let begun = Instant::now();
        let device = Device::meet(camera.clone()).await;
        met += 1;
        let to = Target::channel(1);
        let mut sheet = device.sheet();
        for way in WAYS {
            let _ = sheet.read(way.property, &to).await;
            let _ = sheet.limits(way.property, &to).await;
        }
        for (name, wanted) in &changes {
            let wanted: Fields = wanted.as_object().unwrap().clone();
            let _ = sheet.change(name, &to, &wanted).await;
        }
        if let Ok(steps) = sheet.steps() {
            for step in steps {
                planned += 1;
                let _ = device.send(&step.request).await;
            }
            let _ = sheet.off(&device).await;
        }
        if let Ok(dome) = device.dome(1).await {
            let _ = device.pointing(&dome).await;
            let _ = device.presets(&dome).await;
            for pan in [1.0, -1.0] {
                let speed = Speed {
                    pan,
                    ..Speed::default()
                };
                if let Ok(push) = dome.push(speed, Duration::from_secs(1)) {
                    assert!(
                        push.ends_after <= Duration::from_secs(3600),
                        "{round}: {push:?}"
                    );
                }
            }
        }
        let _ = device.focus_motor(1).await;
        if let Ok(mut listening) = device.listen().await {
            for _ in 0..3 {
                let _ = device.hear(&mut listening, &Names::standard()).await;
            }
        }
        if let Ok(found) = device.recordings().await {
            for recording in found.found.iter().take(2) {
                let recording: &Recording = recording;
                let (from, to) = (start(), start() + TimeDelta::hours(1));
                let _ = device.film_of(recording, from, to).await;
            }
        }
        if let Ok(all) = device.profiles().await {
            for profile in all.iter().take(3) {
                let _ = device.stream_address(profile).await;
            }
        }
        // All of it goes to the device and nowhere else.
        for asked in camera.asked() {
            assert_eq!(asked.host, "192.0.2.14", "round {round}, {:?}", asked.op);
        }
        assert!(
            camera.asked().len() < 2000,
            "round {round}: {}",
            camera.asked().len()
        );
        assert!(begun.elapsed() < Duration::from_secs(20), "round {round}");
    }
    assert!(planned > 50, "{planned} in {met}: this looks at nothing");
}
