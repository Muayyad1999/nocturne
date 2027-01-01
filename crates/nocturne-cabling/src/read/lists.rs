//! Lists as people send them, and what becomes of each.
//!
//! The lists are in `fixtures/lists`, written by hand after the ways people
//! keep them: nobody's real network is in them. Beside each is what it is
//! read as, row by row. Somebody looked at every one of those; after a change
//! `NOCTURNE_WRITE_LISTS=1 cargo test -p nocturne-cabling lists` writes them
//! anew, and the difference is what has to be looked at.

use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::PathBuf;

use pretty_assertions::assert_eq;
use serde_json::{Value, json};

use crate::ident::Ref;
use crate::model::{Body, Cable, Contact, End, GearKind, Line as CableLine};
use crate::op::Op;
use crate::testing::Handful;

use super::cell::Day;
use super::*;

/// A few buildings with what is known of them: two switches of the inventory
/// and some boxes nobody can ask.
pub(super) fn campus() -> Handful {
    let mut few = Handful::new();
    few.place("hq", "HQ", None);
    if let Some(Body::Place(hq)) = few.rows.last_mut().map(|row| &mut row.body) {
        hq.kind = crate::model::PlaceKind::Site;
    }
    for (id, name) in [
        ("a", "Building A"),
        ("b", "Building B"),
        ("c", "Building C"),
        ("lib", "Library"),
    ] {
        few.place(id, name, Some("hq"));
        if let Some(Body::Place(place)) = few.rows.last_mut().map(|row| &mut row.body) {
            place.kind = crate::model::PlaceKind::Building;
        }
    }
    few.place("a1", "Floor 1", Some("a"));
    few.place("c1a", "Closet 1A", Some("a1"));
    few.place("r1", "Rack 1", Some("c1a"));
    let ports = |count: u32| -> Vec<String> { (1..=count).map(|n| format!("Gi1/0/{n}")).collect() };
    let device = |name: &str, address: &str, model: &str, serial: &str| Device {
        name: name.into(),
        address: Some(address.into()),
        model: Some(model.into()),
        serial: Some(serial.into()),
    };
    few.in_inventory(
        "core",
        device("SW-CORE", "10.0.0.1", "C9300-48P", "FCW2140L0GH"),
        &ports(48),
        Some("r1"),
    );
    few.in_inventory(
        "b2",
        device("SW-B2", "10.0.2.2", "C2960X-24PS-L", "FOC1111AAAA"),
        &ports(24),
        None,
    );
    few.in_inventory(
        "a1sw",
        device("SW-A1", "10.0.1.1", "C2960X-24PS-L", "FOC2222BBBB"),
        &ports(24),
        Some("a1"),
    );
    few.in_inventory(
        "r",
        device("SW-R", "10.0.3.1", "WS-C3750", "CAT0001"),
        &["Fa1/5".into(), "Fa1/6".into()],
        None,
    );
    few.box_of("attic", "ATTIC-A", "8", Some("a"));
    few.box_of("ppa", "PP-A", "24", Some("r1"));
    if let Some(Body::Gear(panel)) = few.rows.last_mut().map(|row| &mut row.body) {
        panel.kind = GearKind::Panel;
    }
    let mut omar = Contact::default();
    omar.rec.name = "Omar Haddad".into();
    omar.phone = Some("0911 555 01".into());
    few.add(Ref::parse("contact:omar").unwrap(), Body::Contact(omar));
    let port = |gear: &str, key: &str| End::Port {
        port: Ref::port(&Ref::gear(gear), crate::ident::Side::Front, key),
    };
    few.add(
        Ref::parse("cable:c1").unwrap(),
        Body::Cable(Cable {
            lines: vec![CableLine {
                n: 1,
                a: Some(port("core", "Gi1/0/2")),
                b: Some(port("a1sw", "Gi1/0/24")),
                state: None,
            }],
            ..Cable::default()
        }),
    );
    few
}

/// The days since 1970, for a place without summer time.
pub(super) fn begins(day: Day) -> i64 {
    let (y, m, d) = (
        i64::from(day.year),
        i64::from(day.month),
        i64::from(day.day),
    );
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let of_era = y.rem_euclid(400);
    let of_year = (153 * ((m + 9) % 12) + 2) / 5 + d - 1;
    (era * 146_097 + of_era * 365 + of_era / 4 - of_era / 100 + of_year - 719_468) * 86_400_000
}

pub(super) fn read_in(few: &Handful, text: &str, choices: Value) -> Result<Reading, String> {
    let choices: Choices = serde_json::from_value(choices).expect("choices of this build");
    let uses = [("office".to_owned(), "Office".to_owned())];
    let around = Around {
        records: few,
        fields: &[],
        uses: &uses,
        remembered: &|_, _| None,
        begins: &begins,
    };
    read(text, &choices, &around)
}

/// One operation, short enough to be looked at.
fn said(op: &Op) -> String {
    let value = serde_json::to_value(op).unwrap();
    let Value::Object(mut fields) = value else {
        return String::new();
    };
    let word = fields.remove("op").unwrap_or_default();
    let fields: Vec<String> = fields
        .iter()
        .map(|(field, value)| match value {
            Value::String(text) => format!("{field}={text:?}"),
            other => format!("{field}={other}"),
        })
        .collect();
    format!("{} {}", word.as_str().unwrap_or_default(), fields.join(" "))
}

/// Everything that was made of a list, for a person to read.
pub(super) fn became(reading: &Reading) -> String {
    let mut all = String::new();
    let word = |value: &dyn erased::Word| value.word();
    let _ = write!(
        all,
        "about {} | cells parted by {}",
        word(&reading.about),
        word(&reading.separator)
    );
    match reading.header {
        Some(n) => {
            let _ = writeln!(all, " | headings in row {n}");
        }
        None => all.push_str(" | no headings\n"),
    }
    for title in &reading.titles {
        let _ = writeln!(all, "title: {title}");
    }
    for column in &reading.columns {
        let heading = column.heading.as_deref().unwrap_or("-");
        let _ = write!(all, "column {heading:?} is {}", column.role);
        if let Some(note) = &column.note {
            let _ = write!(all, " ({note})");
        }
        all.push('\n');
    }
    for question in &reading.questions {
        let answers: Vec<&str> = question
            .answers
            .iter()
            .map(|answer| answer.label.as_str())
            .collect();
        let _ = writeln!(
            all,
            "{} [{}] {} ({}) rows {:?}{}",
            if question.is_open() { "ASKS" } else { "takes" },
            question.ask,
            question.text,
            answers.join(" | "),
            question.rows,
            question
                .taken
                .as_ref()
                .map(|taken| format!(" taken: {taken}"))
                .unwrap_or_default()
        );
    }
    let counts: Vec<String> = reading
        .counts
        .iter()
        .filter(|(_, count)| **count > 0)
        .map(|(status, count)| format!("{count} {}", word(status)))
        .collect();
    let _ = writeln!(all, "rows: {}", counts.join(", "));
    for place in &reading.will_make.places {
        let _ = writeln!(
            all,
            "makes {} {:?} in {:?}{} for {} rows",
            place.kind.word(),
            place.name,
            place.path,
            if place.guessed { " (a guess)" } else { "" },
            place.rows
        );
    }
    for things in &reading.will_make.things {
        let _ = writeln!(all, "makes {} x {}", things.count, things.label);
    }
    for (what, count) in [
        ("cables", reading.will_make.cables),
        ("contacts", reading.will_make.contacts),
        ("ports written on", reading.will_make.ports),
    ] {
        if count > 0 {
            let _ = writeln!(all, "makes {count} {what}");
        }
    }
    for secret in &reading.will_make.secrets {
        let _ = writeln!(all, "keeps {} x {}", secret.count, secret.role);
    }
    for row in &reading.rows {
        let _ = writeln!(all, "\n{} {}: {}", row.n, word(&row.status), row.say);
        for cell in &row.cells {
            let text = match (&cell.text, cell.held) {
                (_, true) => "(held back)".to_owned(),
                (Some(text), _) => format!("{text:?}"),
                (None, _) => "-".to_owned(),
            };
            let mut more = Vec::new();
            more.extend(cell.role.as_ref().map(|role| format!("as {role}")));
            more.extend(cell.means.as_ref().map(|means| format!("means {means:?}")));
            more.extend(cell.of.as_ref().map(|of| format!("is {of}")));
            more.extend(cell.from.as_ref().map(|from| format!("from {from:?}")));
            more.extend(cell.there.as_ref().map(|there| {
                let taken = if cell.taken { ", taken" } else { "" };
                format!("there {there:?}{taken}")
            }));
            more.extend(cell.problem.as_ref().map(|why| format!("WRONG {why}")));
            if !more.is_empty() || cell.held {
                let _ = writeln!(all, "    {text} {}", more.join(", "));
            }
        }
        for pair in &row.pairs {
            let _ = writeln!(all, "    {} -- {}", pair.a, pair.b);
        }
        for op in row.ops.iter().chain(&row.after) {
            let _ = writeln!(all, "  > {}", said(op));
        }
    }
    all
}

/// The words of the wire, for anything that is one.
mod erased {
    pub trait Word {
        fn word(&self) -> String;
    }

    impl<T: serde::Serialize> Word for T {
        fn word(&self) -> String {
            serde_json::to_value(self)
                .ok()
                .and_then(|value| value.as_str().map(str::to_owned))
                .unwrap_or_default()
        }
    }
}

fn folder() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("fixtures/lists")
}

pub(super) fn list(name: &str) -> String {
    let all = lists();
    let path = all
        .iter()
        .find(|path| {
            path.file_name()
                .unwrap()
                .to_str()
                .unwrap()
                .starts_with(name)
        })
        .unwrap_or_else(|| panic!("there is a list {name}"));
    bytes::decode(&std::fs::read(path).unwrap(), None)
        .unwrap()
        .text
}

pub(super) fn lists() -> Vec<PathBuf> {
    let mut all: Vec<PathBuf> = std::fs::read_dir(folder())
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| path.extension().is_none_or(|end| end != "became"))
        .collect();
    all.sort();
    all
}

/// What somebody said along with a list, where the list alone is not enough.
fn said_with(name: &str) -> Value {
    match &name[..2] {
        "35" => json!({ "as": "units", "in": "place:r1" }),
        "36" => json!({ "as": "connect" }),
        "53" => json!({ "answers": { "behind the blank": "building" } }),
        _ => json!({}),
    }
}

#[test]
fn what_becomes_of_each_list() {
    let few = campus();
    let lists = lists();
    assert!(lists.len() >= 30, "{} lists", lists.len());
    let is_written = std::env::var_os("NOCTURNE_WRITE_LISTS").is_some();
    for path in lists {
        let name = path.file_name().unwrap().to_str().unwrap().to_owned();
        let bytes = std::fs::read(&path).unwrap();
        let text = bytes::decode(&bytes, None).unwrap().text;
        let reading = read_in(&few, &text, said_with(&name)).unwrap();
        let became = became(&reading);
        let beside = folder().join(format!("{}.became", &name[..name.find('.').unwrap()]));
        if is_written {
            std::fs::write(&beside, &became).unwrap();
            continue;
        }
        let expected = std::fs::read_to_string(&beside).unwrap_or_default();
        assert_eq!(became, expected, "{name}");
    }
}

/// The counts of a reading, without those that are nothing.
pub(super) fn counts(reading: &Reading) -> BTreeMap<String, u32> {
    reading
        .counts
        .iter()
        .filter(|(_, count)| **count > 0)
        .map(|(status, count)| (erased::Word::word(status), *count))
        .collect()
}

#[test]
fn a_number_behind_the_name_of_a_panel_is_its_port() {
    let few = campus();
    let list = "SW-B2 7 -> Panel A 7\nSW-B2 8 -> Panel A 8\nSW-B2 9 -> Patch panel 9\n";
    let reading = read_in(&few, list, json!({})).unwrap();
    let told = became(&reading);
    assert!(told.contains("makes 2 x patch panel"), "{told}");
    let question = &reading.questions[0];
    assert_eq!(
        (question.ask.as_str(), question.count),
        ("ports:panela", 2),
        "{told}"
    );
    assert_eq!(reading.rows[1].asks, ["ports:panela"], "{told}");
    assert!(told.contains("b=\"tmp:x1 8\""), "{told}");

    // Whoever calls them so can say it, once for all.
    let answers = json!({"answers": {"ports:panela": "new"}});
    let told = became(&read_in(&few, list, answers).unwrap());
    assert!(told.contains("makes 3 x patch panel"), "{told}");
}
