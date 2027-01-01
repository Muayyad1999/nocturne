//! The makers' own questions, byte by byte, and what their answers say.

mod common;

use common::NOW;
use nocturne_identify::finder::{EXAMPLE_UUID, Finder, To, Unread};
use nocturne_identify::{Observation, Packs, Word};

fn finder(packs: &Packs, id: &str) -> Finder {
    packs.finder(id).unwrap().clone()
}

fn value<'a>(seen: &'a [Observation], field: &str) -> Option<&'a serde_json::Value> {
    let one = seen.iter().find(|one| one.field == field)?;
    Some(&one.value)
}

/// Written out here once more, from the makers' descriptions and not from the
/// pack: a packet that is a byte off finds nothing, and nobody is told.
#[test]
fn a_finder_builds_exactly_the_bytes_it_names() {
    let packs = Packs::built_in();
    let text = br#"{"method":"DHDiscover.search","params":{"mac":"","uni":1}}"#;
    let mut dahua = vec![
        0x20, 0, 0, 0, b'D', b'H', b'I', b'P', 0, 0, 0, 0, 0, 0, 0, 0,
    ];
    for _ in 0..2 {
        dahua.extend_from_slice(&(text.len() as u64).to_le_bytes());
    }
    dahua.extend_from_slice(text);
    let hikvision = format!(
        "<?xml version=\"1.0\" encoding=\"utf-8\"?><Probe><Uuid>{EXAMPLE_UUID}</Uuid>\
         <Types>inquiry</Types></Probe>"
    );
    let wanted: [(&str, u16, Option<&str>, Vec<u8>); 4] = [
        ("dahua_search", 37810, Some("239.255.255.251"), dahua),
        (
            "hikvision_search",
            37020,
            Some("239.255.255.250"),
            hikvision.into_bytes(),
        ),
        (
            "ubiquiti_search",
            10001,
            Some("233.89.188.1"),
            vec![1, 0, 0, 0],
        ),
        ("mikrotik_neighbours", 5678, None, vec![0, 0, 0, 0]),
    ];
    assert_eq!(packs.finders().count(), wanted.len(), "every one of them");
    for (id, port, group, bytes) in wanted {
        let packet = finder(&packs, id).question(EXAMPLE_UUID);
        assert_eq!(hex::encode(&packet.bytes), hex::encode(bytes), "{id}");
        assert_eq!(packet.port, port, "{id}");
        assert_eq!(
            packet.group.map(|ip| ip.to_string()).as_deref(),
            group,
            "{id}"
        );
        assert_eq!(packet.to.contains(&To::Group), group.is_some(), "{id}");
        assert_eq!(packet.hear_ms, 5_000, "{id}");
    }
    // The number of a search stands in the question and nothing else changes.
    let other = "11111111-2222-4333-8444-555555555555";
    let search = finder(&packs, "hikvision_search");
    let (one, two) = (
        search.question(EXAMPLE_UUID).bytes,
        search.question(other).bytes,
    );
    let two = String::from_utf8(two).unwrap();
    assert_eq!(two.replace(other, EXAMPLE_UUID).into_bytes(), one);
}

/// An answer to Hikvision's search as it is sent: to the whole group.
fn hikvision(uuid: &str, activated: &str) -> String {
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?><ProbeMatch><Uuid>{uuid}</Uuid><Types>inquiry</Types>\
         <DeviceDescription>DS-2CD2143G0-I</DeviceDescription><DeviceSN>DS-2CD2143G0-I20190101AAWRD12345678</DeviceSN>\
         <MAC>c0-56-e3-00-00-01</MAC><IPv4Address>192.0.2.64</IPv4Address><Activated>{activated}</Activated></ProbeMatch>"
    )
}

#[test]
fn an_answer_to_somebody_elses_question_is_dropped() {
    let packs = Packs::built_in();
    let search = finder(&packs, "hikvision_search");
    let mine = "11111111-2222-4333-8444-555555555555";
    let theirs = "99999999-2222-4333-8444-555555555555";
    let read = |answer: &str| search.read(mine, answer.as_bytes(), NOW, "192.0.2.64");
    assert_eq!(
        read(&hikvision(theirs, "true")),
        Err(Unread::ToSomebodyElse)
    );
    // Some firmware writes the number in capitals.
    assert!(read(&hikvision(&mine.to_uppercase(), "true")).is_ok());
    assert_eq!(read(&hikvision("", "true")), Err(Unread::ToSomebodyElse));
    // The question itself comes back from the group this computer is in.
    let question = search.question(mine).bytes;
    assert_eq!(
        search.read(mine, &question, NOW, ""),
        Err(Unread::NotAnAnswer)
    );
}

#[test]
fn what_an_answer_says_becomes_what_was_seen_and_says_what_it_is() {
    let packs = Packs::built_in();
    let search = finder(&packs, "hikvision_search");
    let seen = search
        .read(
            EXAMPLE_UUID,
            hikvision(EXAMPLE_UUID, "false").as_bytes(),
            NOW,
            "192.0.2.64",
        )
        .unwrap();
    assert_eq!(value(&seen, "maker.mac").unwrap(), "c0:56:e3:00:00:01");
    assert_eq!(
        value(&seen, "maker.state").unwrap(),
        "new",
        "nobody has set it up"
    );
    assert_eq!(value(&seen, "maker.search").unwrap(), "hikvision_search");
    assert!(
        seen.iter()
            .all(|one| one.at == NOW && one.via == "192.0.2.64")
    );
    let identity = packs.identify(&seen, NOW);
    assert_eq!(identity.builder.value.as_deref(), Some("hikvision"));
    assert_eq!(identity.model.value.as_deref(), Some("DS-2CD2143G0-I"));
    assert_eq!(identity.kind.word, Word::Sure);
}

/// An answer to Dahua's search with this information about the device.
fn dahua(info: &str) -> Vec<u8> {
    let text = format!(
        r#"{{"mac":"3c:ef:8c:00:00:01","method":"client.notifyDevInfo","params":{{"deviceInfo":{{{info}}}}}}}"#
    );
    let mut bytes = hex::decode("2000000044484950").unwrap();
    bytes.extend([0; 8]);
    for _ in 0..2 {
        bytes.extend((text.len() as u64).to_le_bytes());
    }
    bytes.extend(text.as_bytes());
    // Some firmware leaves a line behind it.
    bytes.extend(b"\n\0");
    bytes
}

#[test]
fn whether_it_was_set_up_is_read_from_its_last_bits_and_a_name_nobody_gave_is_none() {
    let packs = Packs::built_in();
    let search = finder(&packs, "dahua_search");
    let read = |info: &str| search.read("", &dahua(info), NOW, "").unwrap();
    for (init, state) in [
        (0, "old"),
        (1, "new"),
        (2, "set_up"),
        (149, "new"),
        (150, "set_up"),
    ] {
        let seen = read(&format!(r#""DeviceClass":"IPC","Init":{init}"#));
        assert_eq!(value(&seen, "maker.state").unwrap(), state, "{init}");
    }
    let works = read(r#""SerialNo":"5A0ABCDPAG12345","MachineName":"5A0ABCDPAG12345""#);
    assert_eq!(value(&works, "maker.label"), None);
    let named = read(r#""SerialNo":"5A0ABCDPAG12345","MachineName":"Gate north""#);
    assert_eq!(value(&named, "maker.label").unwrap(), "Gate north");
    assert_eq!(
        value(&named, "maker.state"),
        None,
        "not said is not made up"
    );
}

#[test]
fn what_is_no_answer_says_so_and_what_is_broken_says_why() {
    let packs = Packs::built_in();
    let search = finder(&packs, "dahua_search");
    let read = |bytes: &[u8]| search.read("", bytes, NOW, "");
    assert_eq!(read(b""), Err(Unread::NotAnAnswer));
    assert_eq!(read(b"HTTP/1.1 200 OK"), Err(Unread::NotAnAnswer));
    let whole = dahua(r#""DeviceClass":"IPC""#);
    assert!(matches!(read(&whole[..60]), Err(Unread::Broken(_))));
    let nothing = dahua(r#""Somewhere":"else""#);
    // The address of its card stands outside and is still worth something.
    assert!(value(&read(&nothing).unwrap(), "maker.mac").is_some());
    let long = [whole.as_slice(), &[b' '; 70_000]].concat();
    assert_eq!(read(&long), Err(Unread::NotAnAnswer));
}

/// The refusal is the answer, and the page of somebody else is not taken for
/// the maker's.
#[test]
fn a_question_over_the_web_keeps_the_words_of_the_refusal() {
    let packs = Packs::built_in();
    let dahua = packs.question("dahua_cgi").unwrap();
    let realm = "Login to 4K0ABCDPAJ12345";
    let fields = dahua.read(401, Some(realm), b"");
    assert_eq!(fields.len(), 2, "{fields:?}");
    assert!(fields.contains(&("ask.dahua_cgi.realm".to_owned(), realm.into())));

    let axis = packs.question("axis_basic").unwrap();
    let page = br#"{"apiVersion":"1.2","data":{"propertyList":{"Brand":"AXIS","ProdNbr":"M1065-LW","SerialNumber":"ACCC8E000001"}}}"#;
    let says = |status, page: &[u8]| -> Vec<String> {
        axis.read(status, None, page)
            .into_iter()
            .map(|one| one.0)
            .collect()
    };
    assert!(says(200, page).contains(&"maker.model".to_owned()));
    assert!(
        !says(404, page).contains(&"maker.model".to_owned()),
        "an error says nothing"
    );
    assert!(!says(200, b"<html>hello</html>").contains(&"maker.model".to_owned()));
}

/// Nothing of the packs asks with a login, and nothing goes to a printer's raw
/// port, where every byte comes out on paper.
#[test]
fn no_question_signs_in_or_prints() {
    let packs = Packs::built_in();
    for finder in packs.finders() {
        let bytes = finder.question(EXAMPLE_UUID).bytes;
        let text = String::from_utf8_lossy(&bytes).to_lowercase();
        assert!(
            !text.contains("password") && !text.contains("login"),
            "{}",
            finder.id
        );
        assert!(!(9100..=9107).contains(&finder.ask.udp), "{}", finder.id);
    }
    for question in packs.questions() {
        assert!(question.path.starts_with('/') && !question.path.starts_with("//"));
        let text = format!(
            "{}{}",
            question.path,
            question.body.as_deref().unwrap_or("")
        );
        let text = text.to_lowercase();
        for word in ["pass", "pwd", "token", "auth", "user"] {
            assert!(!text.contains(word), "{}: {text}", question.id);
        }
    }
}
