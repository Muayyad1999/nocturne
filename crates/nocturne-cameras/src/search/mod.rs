//! Found by half a word: `14`, `gate`, `b nrth`, the last four of a MAC.
//!
//! Every typed word has to be somewhere. It is looked for at the beginning of
//! a word of everything a camera is known by; where none begins with it, as
//! its letters in this order inside one word, because that is what a hurried
//! hand leaves of `north`.

use std::collections::HashMap;

use nocturne_app::App;
use nocturne_app::AppBuilder;
use nocturne_app::model::DeviceRow;
use nocturne_app::util::now_ms;
use parking_lot::Mutex;

use crate::model::Camera;
use crate::place::Where;

/// When each camera was last opened: among equals the one somebody was just
/// looking at comes first. Kept while the program runs, because opening a
/// page is no reason to write to a disk.
#[derive(Default)]
pub struct Opened(Mutex<HashMap<String, i64>>);

pub fn opened(app: &App, device_id: &str) {
    app.state::<Opened>()
        .0
        .lock()
        .insert(device_id.to_string(), now_ms());
}

pub fn last_opened(app: &App) -> HashMap<String, i64> {
    app.state::<Opened>().0.lock().clone()
}

/// How well a word fits: where it was found, and whether as it stands. Less
/// is better.
type Fit = u32;

/// Words shorter than this are only looked for at a beginning: two letters in
/// this order are inside almost every word.
const LETTERS: usize = 3;

fn words(text: &str) -> impl Iterator<Item = String> + '_ {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
        .map(str::to_lowercase)
}

/// The letters of `short` in this order inside `long`.
fn letters_of(short: &str, long: &str) -> bool {
    let mut rest = long.chars();
    short.chars().all(|wanted| rest.any(|c| c == wanted))
}

fn hex(text: &str) -> String {
    text.chars()
        .filter(char::is_ascii_hexdigit)
        .collect::<String>()
        .to_lowercase()
}

/// Everything a camera is known by, in the order in which it counts.
pub struct Known {
    fields: [Vec<String>; 5],
    /// Addresses are typed as a whole, or from their beginning.
    whole: Vec<String>,
    macs: Vec<String>,
}

impl Known {
    pub fn of(row: &DeviceRow, camera: &Camera, place: &Where) -> Known {
        let all =
            |texts: &[&str]| -> Vec<String> { texts.iter().flat_map(|text| words(text)).collect() };
        let also: Vec<&str> = camera.also.iter().map(String::as_str).collect();
        let (mut at, mut rest): (Vec<&str>, Vec<&str>) = (Vec::new(), Vec::new());
        if let Some(building) = &place.building {
            at.push(&building.name);
        }
        at.extend(place.floor.as_deref());
        at.extend(place.written.as_deref());
        for port in [&place.switch, &place.on_box].into_iter().flatten() {
            at.push(&port.name);
            at.extend(port.port.as_deref());
        }
        at.extend(camera.looks_at.as_deref());
        rest.extend(row.device.tags.iter().map(String::as_str));
        rest.push(&row.device.notes);
        let (mut whole, mut macs) = (vec![row.device.address.to_lowercase()], Vec::new());
        if let Some(facts) = &row.state.facts {
            rest.push(&facts.vendor);
            rest.push(&facts.model);
            whole.push(facts.serial.to_lowercase());
        }
        if let Some(label) = &camera.label {
            rest.extend(label.maker.as_deref());
            rest.extend(label.model.as_deref());
            whole.extend(label.serial.as_deref().map(str::to_lowercase));
            macs.extend(label.mac.as_deref().map(hex));
        }
        for earlier in &camera.before {
            whole.extend(earlier.serial.as_deref().map(str::to_lowercase));
            macs.extend(earlier.mac.as_deref().map(hex));
        }
        Known {
            fields: [
                camera.number.iter().map(u32::to_string).collect(),
                all(&[&row.device.name]),
                all(&also),
                all(&at),
                all(&rest),
            ],
            whole,
            macs,
        }
    }

    fn word(&self, typed: &str) -> Option<Fit> {
        for (rank, field) in (0..).zip(&self.fields) {
            if field.iter().any(|word| word.starts_with(typed)) {
                return Some(rank * 2);
            }
        }
        if self.whole.iter().any(|text| {
            !text.is_empty()
                && (text.starts_with(typed) || (typed.len() >= 4 && text.ends_with(typed)))
        }) {
            return Some(8);
        }
        let digits = hex(typed);
        let only_hex = typed
            .chars()
            .all(|c| c.is_ascii_hexdigit() || matches!(c, ':' | '-' | '.'));
        if only_hex && digits.len() >= 4 && self.macs.iter().any(|mac| mac.contains(&digits)) {
            return Some(8);
        }
        if typed.chars().count() >= LETTERS {
            for (rank, field) in (0..).zip(&self.fields) {
                if field.iter().any(|word| letters_of(typed, word)) {
                    return Some(rank * 2 + 11);
                }
            }
        }
        None
    }

    /// How well all of it fits, or `None` where one typed word is nowhere.
    pub fn fits(&self, query: &str) -> Option<Fit> {
        query
            .split_whitespace()
            .map(|typed| {
                let typed = typed.to_lowercase();
                self.word(&typed).or_else(|| {
                    // `gate-3`, `sw-b2`: typed as one, known as two words.
                    let parts: Vec<String> = words(&typed).collect();
                    (parts.len() > 1)
                        .then(|| {
                            parts
                                .iter()
                                .map(|part| self.word(part))
                                .try_fold(0, |sum, fit| fit.map(|fit| sum.max(fit)))
                        })
                        .flatten()
                })
            })
            .try_fold(0, |sum, fit| fit.map(|fit| sum + fit))
    }
}

pub fn init(builder: &mut AppBuilder) {
    builder.state(Opened::default());
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Label;
    use crate::place::{Building, Port};

    fn known(name: &str, number: u32, building: &str) -> Known {
        let row = DeviceRow {
            device: nocturne_app::model::Device {
                name: name.into(),
                address: "192.0.2.14".into(),
                tags: vec!["Parking".into()],
                ..Default::default()
            },
            state: Default::default(),
        };
        let camera = Camera {
            number: Some(number),
            also: vec!["The fox".into()],
            label: Some(Label {
                mac: Some("3c:ef:8c:00:4f:21".into()),
                serial: Some("6K0A1B2PAG9F3D1".into()),
                ..Label::default()
            }),
            ..Camera::default()
        };
        let place = Where {
            building: Some(Building {
                name: building.into(),
                ..Building::default()
            }),
            switch: Some(Port {
                name: "SW-B2".into(),
                port: Some("7".into()),
                ..Port::default()
            }),
            ..Where::default()
        };
        Known::of(&row, &camera, &place)
    }

    #[test]
    fn a_name_with_letters_missing_is_found() {
        let camera = known("North gate", 14, "Building B");
        for query in [
            "14",
            "nor",
            "gate north",
            "b nrth",
            "gte",
            "fox",
            "b2",
            "sw-b2",
            "192.0.2.1",
            "4F21",
            "4f:21",
            "8c00.4f21",
            "pag9f3d1",
            "6k0a",
            "park",
        ] {
            assert!(camera.fits(query).is_some(), "{query}");
        }
        for query in [
            "15",
            "south",
            "gate south",
            "192.0.3",
            "ngt x",
            "4f22",
            "gb",
        ] {
            assert!(camera.fits(query).is_none(), "{query}");
        }
    }

    #[test]
    fn a_number_stands_before_a_name_and_a_name_before_a_place() {
        let by_number = known("Yard", 3, "Building B").fits("3").unwrap();
        let by_name = known("Gate 3", 8, "Building B").fits("3").unwrap();
        let by_place = known("Yard", 8, "Hall 3").fits("3").unwrap();
        assert!(by_number < by_name && by_name < by_place);
        // Letters left out never stand before what was typed right.
        let guessed = known("North", 8, "Hall").fits("nrth").unwrap();
        assert!(guessed > by_place);
    }
}
