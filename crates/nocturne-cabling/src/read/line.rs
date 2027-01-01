//! What people write in one line: what goes where, what stands in which unit,
//! what sort of rack.

use crate::ident::fold;
use crate::model::{FrameForm, GearKind};

use super::cell::{Mac, cable_type, colour, length_mm, macs, number, one_line, sockets, unit};
use super::lexicon::{kind_by_name, levels, place_name, thing_kind};
use super::things::without_length;

/// `SW-B2 1-24 to Panel A 1-24 blue 1m`, and longer ways: `SW-B2 7 → Panel A 7
/// → jack 204-2 → Camera 14`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Way {
    /// What it goes through, from end to end.
    pub stops: Vec<String>,
    pub colour: Option<String>,
    pub length_mm: Option<u32>,
    pub cable_type: Option<String>,
}

const TO: &[&str] = &[
    " <-> ", " --> ", " -> ", " => ", " → ", " ⇒ ", " ↔ ", "->", "→", " to ", " nach ", " vers ",
    " الى ", " إلى ",
];

pub(super) fn way(line: &str) -> Option<Way> {
    let line = one_line(line);
    let mut stops: Vec<String> = Vec::new();
    let mut rest = line.as_str();
    loop {
        let lower = rest.to_lowercase();
        // Small letters can be longer than the capitals they come from; then
        // the places in the two texts are not the same.
        let looked_at = if lower.len() == rest.len() {
            lower.as_str()
        } else {
            rest
        };
        let next = TO
            .iter()
            .filter_map(|word| looked_at.find(word).map(|at| (at, word.len())))
            .min_by_key(|(at, len)| (*at, usize::MAX - len));
        let Some((at, len)) = next else { break };
        stops.push(rest[..at].trim().to_owned());
        rest = rest[at + len..].trim_start();
    }
    if stops.is_empty() {
        return None;
    }
    let mut way = Way::default();
    let last = way.take_look(rest);
    stops.push(last);
    if stops.iter().any(String::is_empty) {
        return None;
    }
    way.stops = stops;
    Some(way)
}

impl Way {
    /// What is said of the cord stands behind its last end, in any order.
    fn take_look(&mut self, text: &str) -> String {
        let mut words: Vec<&str> = text
            .split_whitespace()
            .map(|word| word.trim_matches([',', ';']))
            .filter(|word| !word.is_empty())
            .collect();
        while words.len() > 1 {
            let last = words[words.len() - 1];
            let two = format!("{} {last}", words[words.len() - 2]);
            if words.len() > 2
                && self.length_mm.is_none()
                && length_mm(last, None).is_none()
                && let Some(mm) = length_mm(&two, None)
            {
                self.length_mm = Some(mm);
                words.truncate(words.len() - 2);
            } else if let Some(mm) = length_mm(last, None).filter(|_| self.length_mm.is_none()) {
                self.length_mm = Some(mm);
                words.pop();
            } else if let Some(word) = colour(last).filter(|_| self.colour.is_none()) {
                self.colour = Some(word.to_owned());
                words.pop();
            } else if let Some(word) = cable_type(last).filter(|_| self.cable_type.is_none()) {
                self.cable_type = Some(word);
                words.pop();
            } else {
                break;
            }
        }
        words.join(" ")
    }
}

/// Whether a line says what is plugged into what: both ends with a number at
/// their end, and neither of them a place.
pub(super) fn connects(line: &str) -> bool {
    way(line).is_some_and(|way| {
        way.stops.iter().take(2).all(|stop| {
            let ends_in_a_port = stop
                .split_whitespace()
                .next_back()
                .is_some_and(|last| last.chars().any(|ch| ch.is_ascii_digit()));
            let words = stop.split_whitespace().count();
            ends_in_a_port && (2..=6).contains(&words) && place_name(stop).is_none()
        })
    })
}

/// `SW-B1 42`, `SW-B1: U41-42`, `U42 SW-B1`: what, and its units from the
/// lower to the upper.
pub(super) fn in_units(text: &str) -> Option<(String, (u32, u32))> {
    let text = one_line(text)
        .replace(" - ", "-")
        .replace(" – ", "-")
        .replace([':', '='], " ");
    let words: Vec<&str> = text
        .split_whitespace()
        .filter(|word| !matches!(*word, "-" | "@"))
        .collect();
    let is_word = |word: &str| {
        matches!(
            word.to_lowercase().as_str(),
            "u" | "he" | "ru" | "unit" | "units"
        )
    };
    // `42`, `41-42`, `U42`, `42U`: a word with a number in it and no more is a
    // name, `B42`.
    let is_unit = |word: &str| {
        let plain: String = word
            .to_lowercase()
            .trim_start_matches(['u', 'h', 'e', 'r'])
            .trim_end_matches(['u', 'h', 'e', 'r'])
            .to_owned();
        plain
            .chars()
            .all(|ch| ch.is_ascii_digit() || matches!(ch, '-' | '–' | '/' | 'u'))
            .then(|| unit(word))
            .flatten()
    };
    let (first, last) = (words.first()?, words.last()?);
    let (name, units) = if let Some(units) = is_unit(last).filter(|_| words.len() > 1) {
        (&words[..words.len() - 1], units)
    } else if let Some(units) = is_unit(first) {
        (&words[1..], units)
    } else {
        // `U 42 SW-B1`
        let second = words.get(1).filter(|_| is_word(first))?;
        (&words[2..], is_unit(second)?)
    };
    let name = match name.split_last() {
        Some((word, rest)) if is_word(word) && !rest.is_empty() => rest,
        _ => name,
    };
    (!name.is_empty()).then(|| (name.join(" "), units))
}

/// A rack as one line has it, `Rack 1, wall, 12`. What is not said is missing.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct RackLine {
    pub name: String,
    pub form: Option<FrameForm>,
    pub units: Option<u32>,
    pub inches: Option<u32>,
    pub depth_mm: Option<u32>,
    /// What of it says nothing.
    pub left: Vec<String>,
}

pub(super) fn rack(text: &str) -> RackLine {
    let mut parts = text
        .split([',', ';', '\t', '|'])
        .map(one_line)
        .filter(|part| !part.is_empty());
    let mut rack = RackLine {
        name: parts.next().unwrap_or_default(),
        ..RackLine::default()
    };
    for part in parts {
        if let Some(form) = form(&part).filter(|_| rack.form.is_none()) {
            rack.form = Some(form);
        } else if let Some(inches) = inches(&part).filter(|_| rack.inches.is_none()) {
            rack.inches = Some(inches);
        } else if let Some(units) = height(&part).filter(|_| rack.units.is_none()) {
            rack.units = Some(units);
        } else if let Some(mm) = length_mm(&part, None).filter(|_| rack.depth_mm.is_none()) {
            rack.depth_mm = Some(mm);
        } else {
            rack.left.push(part);
        }
    }
    rack
}

/// How many units high: `12`, `42U`, `12 HE`.
pub(super) fn height(text: &str) -> Option<u32> {
    let (count, rest) = number(text)?;
    let rest = fold(rest).key;
    let is_units = matches!(
        rest.as_str(),
        "" | "u" | "he" | "ru" | "units" | "unit" | "hoheneinheiten" | "ue"
    );
    (is_units
        && count.fract() == 0.0
        && (1.0..=f64::from(crate::model::MAX_UNITS)).contains(&count))
    .then_some(count as u32)
}

/// 10, 19, 21 or 23, where the text says that it is the width.
fn inches(text: &str) -> Option<u32> {
    let (count, rest) = number(text)?;
    let is_inches = matches!(
        fold(rest).key.as_str(),
        "\"" | "''" | "”" | "in" | "inch" | "inches" | "zoll"
    ) || matches!(rest.trim(), "\"" | "''" | "”" | "″");
    let count = count as u32;
    (is_inches && matches!(count, 10 | 19 | 21 | 23)).then_some(count)
}

/// What sort of rack, by the words people use.
pub(super) fn form(text: &str) -> Option<FrameForm> {
    let key: String = fold(text)
        .key
        .chars()
        .filter(|ch| ch.is_alphanumeric())
        .collect();
    let has = |words: &[&str]| words.iter().any(|word| key.contains(word));
    Some(
        if has(&["wall", "wand", "mural", "pared", "جداري", "حائط"]) {
            FrameForm::Wall
        } else if has(&["4post", "fourpost", "openframe", "openrack", "offen"]) {
            FrameForm::FourPost
        } else if has(&["2post", "twopost", "relay"]) {
            FrameForm::TwoPost
        } else if has(&["street", "outdoorcabinet", "strasse"]) {
            FrameForm::Street
        } else if has(&["bracket", "winkel"]) {
            FrameForm::Bracket
        } else if has(&["shelf", "regal", "etagere"]) {
            FrameForm::Shelf
        } else if has(&["dinrail", "hutschiene"]) || key == "din" {
            FrameForm::Din
        } else if has(&["plate", "backboard", "montageplatte"]) {
            FrameForm::Plate
        } else if has(&[
            "cabinet",
            "schrank",
            "enclosure",
            "closed",
            "standing",
            "floor",
            "baie",
            "armoire",
            "armario",
            "كابينة",
            "خزانة",
            "stand",
        ]) {
            FrameForm::Cabinet
        } else {
            return None;
        },
    )
}

/// A part of a line that says for itself what it is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Part {
    /// "in Building C"
    In(String),
    /// "hangs on SW-CORE Gi1/0/5"
    HangsOn(String),
    /// "8 ports"
    Ports(String),
    Kind(GearKind),
    Address(String),
    Mac(String),
}

const IN: &[&str] = &[
    "in the ", "in ", "im ", "inside ", "at the ", "at ", "dans ", "en ", "في ",
];
const HANGS_ON: &[&str] = &[
    "hangs on ",
    "hanging on ",
    "hangs off ",
    "connected to ",
    "connects to ",
    "plugged into ",
    "uplink to ",
    "uplink: ",
    "uplink ",
    "fed by ",
    "fed from ",
    "hängt an ",
    "haengt an ",
    "angeschlossen an ",
    "connecté à ",
    "conectado a ",
];

/// Cut behind the first of these words, whatever its capitals.
fn behind<'t>(text: &'t str, words: &[&str]) -> Option<&'t str> {
    words.iter().find_map(|word| {
        let head = text.get(..word.len())?;
        (head.to_lowercase() == *word).then(|| text[word.len()..].trim())
    })
}

/// What one cell says it is, without a heading over it.
pub(super) fn part(text: &str, is_a_place: impl Fn(&str) -> bool) -> Option<Part> {
    let text = text.trim().trim_end_matches('.');
    if let Some(rest) = behind(text, HANGS_ON).filter(|rest| !rest.is_empty()) {
        return Some(Part::HangsOn(rest.to_owned()));
    }
    if let Some(rest) = behind(text, IN).filter(|rest| is_a_place(rest)) {
        return Some(Part::In(rest.to_owned()));
    }
    let lower = text.to_lowercase();
    let says_ports = ["port", "poe", "rj45", "puerto", "منفذ", "منافذ"]
        .iter()
        .any(|word| lower.contains(word));
    if says_ports
        && text.starts_with(|ch: char| ch.is_numeric())
        && sockets(text).is_some()
        && text.split_whitespace().count() <= 8
    {
        return Some(Part::Ports(text.to_owned()));
    }
    // "unmanaged switch" says what, "Switch 3" which.
    (!text.contains(|ch: char| ch.is_numeric()))
        .then(|| thing_kind(text))
        .flatten()
        .filter(|_| text.split_whitespace().count() <= 4)
        .map(Part::Kind)
}

/// `SW-1`, `Camera 12`, or what something is called: no beginning of the name
/// of a place, as `UPS room 2` is.
fn is_a_name(text: &str, is_there: impl Fn(&str) -> bool) -> bool {
    if is_there(text) || text.split_whitespace().any(|word| found_by(word).is_some()) {
        return true;
    }
    // `ATTIC-C`: capitals, a dash and which one, as people call their boxes.
    // `NORTH-WING` says itself that it is a place.
    let is_called_so = !text.contains(char::is_whitespace)
        && !text.contains(char::is_lowercase)
        && text.rsplit_once(['-', '_']).is_some_and(|(what, which)| {
            what.chars().filter(|ch| ch.is_alphabetic()).count() >= 2
                && (1..=4).contains(&which.chars().count())
        });
    if is_called_so && place_name(text).is_none() {
        return true;
    }
    text.contains(|ch: char| ch.is_ascii_digit() || matches!(ch, '-' | '_'))
        && kind_by_name(text).is_some()
        && place_name(text).is_none()
}

/// An address or a MAC address as one word: a device is found by it, and it is
/// no part of a name.
pub(super) fn found_by(word: &str) -> Option<Part> {
    if without_length(word).parse::<std::net::IpAddr>().is_ok() {
        Some(Part::Address(word.to_owned()))
    } else if !word.bytes().all(|byte| byte.is_ascii_digit()) && matches!(macs(word), Mac::Are(_)) {
        // Twelve digits in a line are as well the number on a sticker.
        Some(Part::Mac(word.to_owned()))
    } else {
        None
    }
}

/// Takes the addresses out of what a line calls a thing: `SW-1 10.0.0.5`.
pub(super) fn without_addresses(name: &str) -> (String, Vec<Part>) {
    let mut parts = Vec::new();
    let rest: Vec<&str> = name
        .split_whitespace()
        .filter(|word| {
            let word = word.trim_matches(['(', ')', '[', ']', ',', ';']);
            let part = found_by(word);
            let is_name = part.is_none();
            parts.extend(part);
            is_name
        })
        .collect();
    if parts.is_empty() {
        return (name.to_owned(), parts);
    }
    (
        rest.join(" ").trim_matches([' ', ',', ':', '-']).to_owned(),
        parts,
    )
}

/// `8 ports Building B` in its two halves.
fn without_a_place(text: String, is_a_place: impl Fn(&str) -> bool) -> (Part, Option<Part>) {
    let blanks = text.match_indices(' ').map(|(at, _)| at);
    let place = blanks.into_iter().find(|at| {
        let (many, place) = (&text[..*at], text[*at..].trim());
        sockets(many).is_some()
            && many.contains(char::is_alphabetic)
            && (is_a_place(place) || levels(place).is_some())
    });
    match place {
        Some(at) => (
            Part::Ports(text[..at].trim_end_matches([' ', ',']).to_owned()),
            Some(Part::In(text[at..].trim().to_owned())),
        ),
        None => (Part::Ports(text), None),
    }
}

/// A whole sentence about one thing, `ATTIC-B 8 ports in Building C hangs on
/// SW-CORE Gi1/0/5`: its name, and what else it says. Nothing where there is
/// only a name. `is_there`: whether something is called so.
pub(super) fn sentence(
    text: &str,
    is_a_place: impl Fn(&str) -> bool + Copy,
    is_there: impl Fn(&str) -> bool + Copy,
) -> Option<(String, Vec<Part>)> {
    let text = one_line(text);
    let starts: Vec<usize> = text
        .char_indices()
        .filter(|(at, ch)| *at > 0 && matches!(ch, ' ' | ','))
        .map(|(at, _)| at)
        .collect();
    // Where one part ends and the next begins. What follows `in` goes up to
    // the next word of that sort, so they are looked for from behind.
    let mut parts: Vec<Part> = Vec::new();
    let mut end = text.len();
    for at in starts.iter().rev() {
        let piece = text[*at..end].trim_matches([' ', ',']);
        if piece.is_empty() {
            continue;
        }
        let found = part(piece, is_a_place).filter(|part| !matches!(part, Part::Kind(_)));
        if let Some(part) = found {
            // `8 ports Building B`: how many, and then where.
            let (part, place) = match part {
                Part::Ports(text) => without_a_place(text, is_a_place),
                part => (part, None),
            };
            parts.extend(place);
            // "24 ports" and not the "4 ports" behind a number: a part begins
            // at a word, so that cannot happen here.
            parts.push(part);
            end = *at;
        }
    }
    // `SW-1 Building B`: one blank is all that is left between two columns
    // once a table went through a chat.
    let is_placed = parts.iter().any(|part| matches!(part, Part::In(_)));
    let blank = starts.iter().copied().filter(|at| *at < end).find(|at| {
        let (name, place) = (text[..*at].trim(), text[*at..end].trim_matches([' ', ',']));
        !is_placed && is_a_name(name, is_there) && (is_a_place(place) || levels(place).is_some())
    });
    if let Some(at) = blank {
        let place = text[at..end].trim_matches([' ', ',']).to_owned();
        parts.push(Part::In(place));
        end = at;
    }
    let name = text[..end].trim_matches([' ', ',', ':', '-']);
    // `POE-01 is in Building B`
    let name = [" is", " ist"]
        .iter()
        .find_map(|verb| name.strip_suffix(verb))
        .unwrap_or(name)
        .trim_end()
        .to_owned();
    if parts.is_empty() || name.is_empty() {
        return None;
    }
    parts.reverse();
    Some((name, parts))
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    #[test]
    fn a_line_says_what_goes_where_and_with_which_cord() {
        let whole = way("SW-B2 1-24 to Panel A 1-24 blue 1m").unwrap();
        assert_eq!(whole.stops, ["SW-B2 1-24", "Panel A 1-24"]);
        assert_eq!(whole.colour.as_deref(), Some("blue"));
        assert_eq!(whole.length_mm, Some(1_000));
        let long = way("SW-B2 7 → Panel A 7 → jack 204-2 → Camera 14").unwrap();
        assert_eq!(
            long.stops,
            ["SW-B2 7", "Panel A 7", "jack 204-2", "Camera 14"]
        );
        let german = way("SW-B2 7 nach Panel A 7 cat6a blau 1,5 m").unwrap();
        assert_eq!(german.stops, ["SW-B2 7", "Panel A 7"]);
        assert_eq!(german.length_mm, Some(1_500));
        assert_eq!(german.cable_type.as_deref(), Some("cat6a"));
        assert_eq!(german.colour.as_deref(), Some("blue"));
        assert_eq!(way("SW-B2"), None);
        assert_eq!(way("to SW-B2"), None, "from where?");
    }

    #[test]
    fn a_switch_and_its_building_connect_nothing() {
        assert!(connects("SW-B2 1-24 to Panel A 1-24 blue"));
        assert!(connects("SW-B2 Gi1/0/5 -> SW-C1 24"));
        assert!(!connects("SW-B2 -> Building 3"));
        assert!(!connects("moved SW-1 to Building 2"));
        assert!(!connects("SW-B2"));
    }

    #[test]
    fn what_stands_in_which_unit() {
        let said =
            |text: &str| in_units(text).map(|(name, (from, to))| format!("{name}@{from}-{to}"));
        for (text, what) in [
            ("SW-B1 42", Some("SW-B1@42-42")),
            ("Panel A 40", Some("Panel A@40-40")),
            ("SW-B1: U41-42", Some("SW-B1@41-42")),
            ("U42 SW-B1", Some("SW-B1@42-42")),
            ("42: SW-B1", Some("SW-B1@42-42")),
            ("UPS 1 1-2", Some("UPS 1@1-2")),
            ("SW-B1 U 41 - 42", Some("SW-B1@41-42")),
            ("U 42 SW-B1", Some("SW-B1@42-42")),
            ("SW-B1", None),
        ] {
            assert_eq!(said(text).as_deref(), what, "{text}");
        }
    }

    #[test]
    fn a_rack_in_one_line() {
        let small = rack("Rack 1, wall, 12");
        assert_eq!(small.name, "Rack 1");
        assert_eq!(small.form, Some(FrameForm::Wall));
        assert_eq!(small.units, Some(12));
        let tall = rack("R2; 42U; cabinet; 19\"; 800 mm; donated");
        assert_eq!(
            (tall.units, tall.form, tall.inches, tall.depth_mm),
            (Some(42), Some(FrameForm::Cabinet), Some(19), Some(800))
        );
        assert_eq!(tall.left, ["donated"]);
    }

    #[test]
    fn a_box_nobody_can_read_in_one_sentence() {
        let is_a_place = |text: &str| place_name(text).is_some();
        let nobody = |_: &str| false;
        let (name, parts) = sentence(
            "ATTIC-B, 8 ports, in Building C, hangs on SW-CORE Gi1/0/5",
            is_a_place,
            nobody,
        )
        .unwrap();
        assert_eq!(name, "ATTIC-B");
        assert_eq!(
            parts,
            [
                Part::Ports("8 ports".into()),
                Part::In("Building C".into()),
                Part::HangsOn("SW-CORE Gi1/0/5".into()),
            ]
        );
        let (name, parts) = sentence("SW-B2 in building b", is_a_place, nobody).unwrap();
        assert_eq!((name.as_str(), parts.len()), ("SW-B2", 1));
        let said = sentence("POE-01 8 ports Building B", is_a_place, nobody).unwrap();
        let what = [Part::Ports("8 ports".into()), Part::In("Building B".into())];
        assert_eq!(said, ("POE-01".into(), what.to_vec()));
        let said = sentence("POE-01 is in Building B", is_a_place, nobody).unwrap();
        assert_eq!(said, ("POE-01".into(), vec![Part::In("Building B".into())]));
        assert_eq!(sentence("Switch in the hallway", is_a_place, nobody), None);
    }

    #[test]
    fn one_blank_between_a_name_and_its_building_is_enough() {
        let is_a_place = |text: &str| place_name(text).is_some();
        let is_there = |text: &str| text == "ATTIC B";
        for (text, what) in [
            ("SW-1 Building B", Some(("SW-1", "Building B"))),
            (
                "Camera 12 Library building",
                Some(("Camera 12", "Library building")),
            ),
            (
                "SW-1 Building B Floor 2",
                Some(("SW-1", "Building B Floor 2")),
            ),
            ("ATTIC B Building C", Some(("ATTIC B", "Building C"))),
            // Names of places, whatever they begin with.
            ("B-204 Server room", None),
            ("UPS room 2 Building B", None),
            ("Switch room", None),
            ("SW-1", None),
        ] {
            let said = sentence(text, is_a_place, is_there);
            let what = what.map(|(name, place)| (name.to_owned(), vec![Part::In(place.into())]));
            assert_eq!(said, what, "{text}");
        }
    }
}
