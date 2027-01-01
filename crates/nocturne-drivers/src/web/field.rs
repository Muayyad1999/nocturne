//! One field of ours in a maker's answer, read and written.
//!
//! What is read can be written back, and the other way round: a value that
//! stands in no row of its table is shown as the maker says it and is never
//! rounded to one that does.

use std::collections::BTreeMap;

use chrono::{DateTime, Utc};
use indexmap::IndexMap;
use serde_json::{Map, Value, json};

use super::answer::is_one_of;
use super::forms;
use super::spec::{At, Chosen, Field, Form, Nth, Pick, ROW, Scale, WeekForm};
use super::time::{self, Iso, Posix, Summer, Turn, Zone};
use super::tree::{Node, Path, What, said};
use crate::camera::{DAYS, Is, WEEKS};

/// Which camera, which set and which of several.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Target {
    /// From 1. A camera has one lens, 1, where nobody said more.
    pub channel: u32,
    pub set: u32,
    pub slot: u32,
}

/// A value the maker has and we have no word for.
pub fn says(text: &str) -> Value {
    json!({ "says": text })
}

/// What a value that could not be translated says, as the maker writes it.
pub fn as_said(value: &Value) -> Option<&str> {
    value.as_object()?.get("says")?.as_str()
}

/// Where a way looks in an answer.
#[derive(Clone, Debug)]
pub struct Spot<'n> {
    pub root: &'n Node,
    base: Option<Path>,
    pub target: Target,
    pub asks_from: u32,
    pub tells_from: u32,
    /// The device's own zone, once it is known.
    pub zone: Option<Zone>,
    /// The number of the row this is about.
    row: Option<u32>,
}

/// What a write would put where.
#[derive(Clone, Debug, PartialEq)]
pub enum Put {
    /// In place of a value that is there.
    One(Path, Value),
    /// One more entry of a list whose holder is there.
    More(Path, Value),
    /// A list written anew.
    List(Path, Vec<Value>),
}

impl<'n> Spot<'n> {
    pub fn new(root: &'n Node, target: Target) -> Spot<'n> {
        Spot {
            root,
            base: None,
            target,
            asks_from: 1,
            tells_from: 1,
            zone: None,
            row: None,
        }
    }

    /// The same answer, seen from one of its rows.
    pub fn in_row(&self, row: u32, node: &'n Node) -> Spot<'n> {
        Spot {
            root: node,
            base: None,
            row: Some(row),
            ..self.clone()
        }
    }

    /// A path of the file, with the numbers of this camera in it.
    pub fn path(&self, text: &str) -> Option<Path> {
        let index = self.target.channel.checked_sub(1)?;
        let text = text
            .replace("{index}", &index.to_string())
            .replace("{channel}", &(index + self.asks_from).to_string())
            .replace("{set}", &self.target.set.to_string())
            .replace("{slot}", &self.target.slot.to_string());
        let path = Path::read(&text).ok()?;
        Some(match &self.base {
            Some(base) => path.under(base),
            None => path,
        })
    }

    /// Goes to `base`. Whether it is there shows when a field is read.
    pub fn at_base(mut self, base: Option<&str>) -> Option<Spot<'n>> {
        if let Some(base) = base {
            self.base = Some(self.path(base)?);
        }
        Some(self)
    }

    /// Goes to the entry of a list that fits. `None`: no entry does.
    pub fn at_pick(mut self, pick: &Pick) -> Option<Spot<'n>> {
        let list = self.path(&pick.list)?;
        let wanted = match pick.nth {
            Nth::First => 0,
            Nth::Number(number) => number,
            Nth::Slot => self.target.slot,
        };
        // `{channel}` among the values is the number the device itself gives
        // this camera.
        let channel = (self.target.channel.checked_sub(1)? + self.tells_from).to_string();
        let ours = |value: &Value| match value {
            Value::String(text) if text == "{channel}" => Value::from(channel.clone()),
            other => other.clone(),
        };
        let tests: Vec<(String, Value)> = pick
            .where_
            .iter()
            .map(|(path, value)| (path.clone(), ours(value)))
            .collect();
        let mut found = Vec::new();
        for (number, entry) in self.root.each(&Path::read(&format!("{list}[*]")).ok()?) {
            let outer = Path::read(&format!("{list}[{number}]")).ok()?;
            let fits = |node: &Node| {
                tests.iter().all(|(path, value)| {
                    let said_ = Path::read(path)
                        .ok()
                        .and_then(|path| node.text_at(&path))
                        .as_ref()
                        .and_then(said);
                    said_.is_some_and(|said| is_one_of(&said, std::slice::from_ref(value)))
                })
            };
            match &pick.inside {
                Some(inside) => {
                    let inside_path = Path::read(&format!("{inside}[*]")).ok()?;
                    for (n, entry) in entry.each(&inside_path) {
                        if fits(entry) {
                            let here = Path::read(&format!("{inside}[{n}]")).ok()?;
                            found.push(here.under(&outer));
                        }
                    }
                }
                None if pick.any => {
                    if any_fits(entry, &tests) {
                        found.push(outer);
                    }
                }
                None => {
                    if fits(entry) {
                        found.push(outer);
                    }
                }
            }
        }
        self.base = Some(found.into_iter().nth(wanted as usize)?);
        Some(self)
    }

    fn text(&self, path: &str) -> Option<Value> {
        self.root.text_at(&self.path(path)?)
    }
}

/// `ContentInfo.ContentType: 12` of an entry whose `ContentInfo` is a list:
/// one of them says it.
fn any_fits(entry: &Node, tests: &[(String, Value)]) -> bool {
    tests.iter().all(|(path, value)| {
        let Some((list, field)) = path.rsplit_once('.') else {
            return false;
        };
        let many = format!("{list}[*].{field}");
        [many.as_str(), path.as_str()].iter().any(|path| {
            Path::read(path).is_ok_and(|path| {
                entry.each(&path).iter().any(|(_, node)| {
                    node.value()
                        .and_then(said)
                        .is_some_and(|said| is_one_of(&said, std::slice::from_ref(value)))
                })
            })
        })
    })
}

// ----------------------------------------------------------------- reading

/// Reads a field. `None`: the answer does not have it.
pub fn read(
    field: &Field,
    is: Is,
    spot: &Spot<'_>,
    others: &IndexMap<String, Field>,
) -> Option<Value> {
    let (one, text);
    match &field.at {
        At::One(path) if path == ROW => return spot.row?.checked_add(1).map(Value::from),
        At::One(path) => {
            let whole = spot.path(path)?;
            if let Some(form) = field.form
                && let Some(value) = read_shape(field, form, spot, &whole)
            {
                return value;
            }
            if whole.is_many() {
                return read_list(field, &whole, spot);
            }
            one = spot.root.text_at(&whole)?;
        }
        At::Either(paths) => {
            let word = chosen(field, spot, others)?;
            let (_, path) = paths.iter().find(|(name, _)| *name == word)?;
            one = spot.text(path)?;
        }
        At::All(paths) => return read_together(field, is, spot, paths),
    }
    text = said(&one)?;
    if is_one_of(&text, &field.nothing_when) {
        return None;
    }
    if let Some(table) = &field.table
        && field.form.is_none()
    {
        let ours = table
            .iter()
            .find(|(_, theirs)| is_one_of(&text, theirs))
            .map(|(ours, _)| ours.as_str());
        return Some(match ours {
            Some(ours) => typed(ours, is).unwrap_or_else(|| says(&text)),
            None => says(&text),
        });
    }
    Some(read_one(field, is, spot, &text).unwrap_or_else(|| says(&text)))
}

/// A single text as our value; `None` when it is not what the field holds.
fn read_one(field: &Field, is: Is, spot: &Spot<'_>, text: &str) -> Option<Value> {
    if let Some(form) = field.form {
        return read_form(field, form, is, spot, text);
    }
    if let Some(scale) = field.scale {
        let theirs: f64 = text.parse().ok()?;
        let ours = match scale {
            Scale::Times(times) => theirs / times,
            Scale::Between(low, high) if (low..=high).contains(&theirs) => {
                ((theirs - low) / (high - low) * 100.0).round()
            }
            Scale::Between(..) => return None,
        };
        return number(ours, 3);
    }
    if let Some(grid) = field.grid {
        let theirs: f64 = text.parse().ok()?;
        // Off the grid is no place of ours: neither edge is where it stands.
        return (0.0..=grid)
            .contains(&theirs)
            .then(|| number(theirs / grid, 5))
            .flatten();
    }
    let text = cut(field, text)?;
    if let Some(sign) = &field.line_break {
        return Some(Value::String(text.replace(sign.as_str(), "\n")));
    }
    if is == Is::Whole(1, 1_024) && matches!(&field.at, At::One(_)) && is_counted(field) {
        let theirs: u32 = text.parse().ok()?;
        let index = theirs.checked_sub(spot.tells_from)?;
        return index.checked_add(1).map(Value::from);
    }
    typed(text, is)
}

/// The number of a camera, which a make may count from 0.
fn is_counted(field: &Field) -> bool {
    field.place.ends_with(".index") || field.place.ends_with(".channel")
}

fn cut<'t>(field: &Field, text: &'t str) -> Option<&'t str> {
    let text = match &field.after {
        Some(after) => text.split_once(after.as_str())?.1,
        None => text,
    };
    let text = match &field.upto {
        Some(upto) => text.split(upto.as_str()).next().unwrap_or(text),
        None => text,
    };
    Some(text.trim())
}

/// A number without a `.0`, and with no more digits than mean something.
pub(super) fn number(value: f64, digits: i32) -> Option<Value> {
    if !value.is_finite() {
        return None;
    }
    let by = 10_f64.powi(digits);
    let value = (value * by).round() / by;
    if value.fract() == 0.0 && value.abs() < 9e15 {
        return Some(Value::from(value as i64));
    }
    Some(Value::from(value))
}

/// A text as the kind of value its field holds.
fn typed(text: &str, is: Is) -> Option<Value> {
    Some(match is {
        Is::Bool => match text.to_ascii_lowercase().as_str() {
            "true" | "1" => Value::Bool(true),
            "false" | "0" => Value::Bool(false),
            _ => return None,
        },
        Is::Whole(..) => {
            let whole = |n: &f64| n.fract() == 0.0 && n.abs() < 9e15;
            number(text.parse().ok().filter(whole)?, 0)?
        }
        Is::Number | Is::Percent | Is::Place => number(text.parse().ok()?, 5)?,
        Is::Word(words) => {
            let word = words.iter().find(|word| **word == text)?;
            Value::from(*word)
        }
        Is::Address => {
            if !text.is_empty() {
                text.parse::<std::net::IpAddr>().ok()?;
            }
            Value::from(text)
        }
        Is::Text | Is::Any | Is::Moment => Value::from(text),
        Is::List => json!([text]),
        Is::Week | Is::Area => return None,
    })
}

fn read_list(field: &Field, path: &Path, spot: &Spot<'_>) -> Option<Value> {
    let entries = spot.root.each(path);
    if entries.is_empty() {
        // A list without an entry has no line of its own where a make answers
        // in lines. Its holder says whether it was looked at.
        let holder = path.whole_list()?.parent()?;
        spot.root.find(&holder)?;
    }
    Some(Value::Array(
        entries
            .into_iter()
            .filter_map(|(_, node)| said(node.value()?))
            .filter(|text| !text.is_empty())
            .map(|text| Value::from(ours_of(field, &text).unwrap_or(&text)))
            .collect(),
    ))
}

/// Forms that read more than one text. `Some(None)`: not in the answer.
fn read_shape(field: &Field, form: Form, spot: &Spot<'_>, path: &Path) -> Option<Option<Value>> {
    match form {
        Form::Rows18x22 => {
            let Some(node) = spot.root.find(path) else {
                return Some(None);
            };
            let What::List(rows) = &node.what else {
                return Some(Some(says("no rows")));
            };
            let numbers: Option<Vec<u32>> = rows
                .values()
                .map(|row| said(row.value()?)?.parse().ok())
                .collect();
            let area = numbers.and_then(|rows| forms::area_from_rows(&rows));
            Some(Some(area.map_or_else(
                || says("another grid than 18 rows of 22"),
                |area| forms::area_as_ours(&area),
            )))
        }
        Form::WeekLines | Form::WeekObjects => {
            let week = field.week.as_ref()?;
            spot.root.find(path)?;
            let pieces = if form == Form::WeekLines {
                week_lines(week, spot, path)
            } else {
                week_objects(week, spot, path)
            };
            Some(Some(
                pieces
                    .and_then(|pieces| week.ours(&pieces))
                    .unwrap_or_else(|| says("a plan with pieces there is no word for")),
            ))
        }
        Form::Range | Form::Sizes if path.is_many() => {
            let texts: Vec<String> = spot
                .root
                .each(path)
                .into_iter()
                .filter_map(|(_, node)| said(node.value()?))
                .collect();
            if texts.is_empty() {
                return Some(None);
            }
            Some(read_form(field, form, Is::Any, spot, &texts.join(",")))
        }
        _ => None,
    }
}

fn week_lines(week: &WeekForm, spot: &Spot<'_>, path: &Path) -> Option<Vec<forms::Piece>> {
    let mut pieces = Vec::new();
    for (day, number) in &week.days {
        let line = Path::read(&format!("{path}[{number}][*]")).ok()?;
        let cells = spot.root.each(&line);
        if cells.is_empty() {
            return None;
        }
        for (_, cell) in cells {
            pieces.push(week.read_line(day, &said(cell.value()?)?)?);
        }
    }
    Some(pieces)
}

fn week_objects(week: &WeekForm, spot: &Spot<'_>, path: &Path) -> Option<Vec<forms::Piece>> {
    let (day_at, slots) = (
        Path::read(&week.day).ok()?,
        Path::read(&format!("{}[*]", week.slots)).ok()?,
    );
    let kinds_at = week.kinds_at.as_deref().map(Path::read);
    let mut pieces = Vec::new();
    for (_, node) in spot.root.each(&Path::read(&format!("{path}[*]")).ok()?) {
        let number: u32 = said(&node.text_at(&day_at)?)?.parse().ok()?;
        // A day of theirs that is none of the seven is the one for holidays.
        let Some((day, _)) = week.days.iter().find(|(_, theirs)| *theirs == number) else {
            continue;
        };
        let mut slots = node.each(&slots);
        // Some keep the list as long as it can be and say beside it how many
        // of its pieces count. More than there are: a part did not come.
        if let Some(count) = &week.count {
            let count: usize = said(&node.text_at(&Path::read(count).ok()?)?)?
                .parse()
                .ok()?;
            if count > slots.len() {
                return None;
            }
            slots.truncate(count);
        }
        for (_, slot) in slots {
            let text = |path: &str| said(&slot.text_at(&Path::read(path).ok()?)?);
            let kinds = match &kinds_at {
                Some(Ok(path)) => said(&slot.text_at(path)?)?.parse().ok()?,
                _ => 0,
            };
            pieces.push(forms::Piece {
                day: day.clone(),
                from: time::clock(&text(&week.from)?)?,
                to: time::clock(&text(&week.to)?)?,
                kinds,
            });
        }
    }
    Some(pieces)
}

fn read_together(field: &Field, is: Is, spot: &Spot<'_>, paths: &[String]) -> Option<Value> {
    if let Some(form) = field.form {
        let mut lists = Vec::new();
        for path in paths {
            let path = spot.path(path)?;
            let texts: Vec<String> = if path.is_many() {
                spot.root
                    .each(&path)
                    .into_iter()
                    .filter_map(|(_, node)| said(node.value()?))
                    .collect()
            } else {
                vec![said(&spot.root.text_at(&path)?)?]
            };
            lists.push(texts);
        }
        if lists.iter().all(Vec::is_empty) {
            return None;
        }
        return match form {
            Form::Range => range(&lists.concat().join(","), 1.0),
            Form::Sizes => {
                let [widths, heights] = lists.as_slice() else {
                    return None;
                };
                let cut = |texts: &[String]| -> Vec<String> {
                    texts
                        .join(",")
                        .split(',')
                        .map(|text| text.trim().to_string())
                        .collect()
                };
                let (widths, heights) = (cut(widths), cut(heights));
                if widths.len() != heights.len() {
                    // Which height belongs to which width cannot be told.
                    return Some(says(&format!(
                        "{} by {}",
                        widths.join(","),
                        heights.join(",")
                    )));
                }
                let sizes = widths.iter().zip(&heights).map(|(w, h)| format!("{w}x{h}"));
                Some(Value::Array(unique(sizes.filter(|size| is_size(size)))))
            }
            _ => None,
        };
    }
    let texts: Option<Vec<String>> = paths.iter().map(|path| said(&spot.text(path)?)).collect();
    let texts = texts?;
    let row = field.table.as_ref()?.iter().find(|(_, row)| {
        row.len() == texts.len()
            && row
                .iter()
                .zip(&texts)
                .all(|(theirs, text)| is_one_of(text, std::slice::from_ref(theirs)))
    });
    Some(match row {
        Some((ours, _)) => typed(ours, is)?,
        None => says(&texts.join(", ")),
    })
}

fn unique(texts: impl Iterator<Item = String>) -> Vec<Value> {
    let mut all: Vec<Value> = Vec::new();
    for text in texts {
        let value = Value::from(text);
        if !all.contains(&value) {
            all.push(value);
        }
    }
    all
}

fn is_size(text: &str) -> bool {
    text.split_once('x').is_some_and(|(width, height)| {
        [width, height].iter().all(|side| {
            side.parse::<u32>()
                .is_ok_and(|side| (1..=32_768).contains(&side))
        })
    })
}

fn range(text: &str, scale: f64) -> Option<Value> {
    let numbers: Option<Vec<f64>> = text
        .split(',')
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(|text| text.parse::<f64>().ok().filter(|n| n.is_finite()))
        .collect();
    let numbers = numbers.filter(|numbers| !numbers.is_empty())?;
    let low = numbers.iter().copied().fold(f64::INFINITY, f64::min);
    let high = numbers.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    Some(json!({"min": number(low / scale, 3)?, "max": number(high / scale, 3)?}))
}

fn read_form(field: &Field, form: Form, is: Is, spot: &Spot<'_>, text: &str) -> Option<Value> {
    let moment = |utc: Option<DateTime<Utc>>| {
        utc.filter(|utc| time::is_usable(*utc))
            .map(|utc| Value::from(time::ours(utc)))
    };
    match form {
        Form::Mask => forms::mask(text).map(Value::from),
        Form::Mac => forms::mac(text).map(Value::from),
        Form::Bit => match text {
            "1" => Some(Value::Bool(true)),
            "0" => Some(Value::Bool(false)),
            _ => None,
        },
        Form::GmtText => time::gmt_text(text).map(Value::from),
        Form::Epoch => moment(DateTime::from_timestamp(text.parse().ok()?, 0)),
        Form::DeviceLocal => {
            let local = time::device_local(text)?;
            match spot.zone {
                Some(zone) => moment(zone.utc(local)),
                None => Some(Value::from(time::ours_local(local))),
            }
        }
        Form::Iso => match (time::iso(text)?, spot.zone) {
            (Iso::Sure(sure), _) => moment(Some(sure.to_utc())),
            (Iso::Local(local), Some(zone)) => moment(zone.utc(local)),
            (Iso::Local(local), None) => Some(Value::from(time::ours_local(local))),
        },
        Form::Packbits22x18 => {
            forms::area_from_packbits(text).map(|area| forms::area_as_ours(&area))
        }
        Form::Hex18x22 => forms::area_from_hex(text).map(|area| forms::area_as_ours(&area)),
        Form::List => Some(Value::Array(unique(
            text.split(',')
                .map(str::trim)
                .filter(|text| !text.is_empty())
                .map(|text| ours_of(field, text).unwrap_or(text).to_string()),
        ))),
        Form::Sizes => {
            let mut sizes = Vec::new();
            for word in text
                .split(',')
                .map(str::trim)
                .filter(|word| !word.is_empty())
            {
                let size = match ours_of(field, word) {
                    Some(size) => size.to_string(),
                    None => word.replace(['*', 'X'], "x").replace(' ', ""),
                };
                // A name nobody has described is kept as the maker says it.
                sizes.push(if is_size(&size) {
                    size
                } else {
                    word.to_string()
                });
            }
            Some(Value::Array(unique(sizes.into_iter())))
        }
        Form::Range => {
            let scale = match field.scale {
                Some(Scale::Times(times)) => times,
                _ => 1.0,
            };
            let range = range(text, scale)?;
            // Where our field is one number it is the most the device can.
            Some(match is {
                Is::Number | Is::Whole(..) => range.get("max")?.clone(),
                _ => range,
            })
        }
        Form::Rows18x22
        | Form::WeekLines
        | Form::WeekObjects
        | Form::PosixZone
        | Form::PosixSummer => None,
    }
}

fn ours_of<'f>(field: &'f Field, text: &str) -> Option<&'f str> {
    field
        .table
        .as_ref()?
        .iter()
        .find(|(_, theirs)| is_one_of(text, theirs))
        .map(|(ours, _)| ours.as_str())
}

/// The word that says which of several places holds the value.
fn chosen(field: &Field, spot: &Spot<'_>, others: &IndexMap<String, Field>) -> Option<String> {
    match field.chosen.as_ref()? {
        Chosen::By(other) => {
            let by = others.get(other)?;
            let word = read(by, Is::Any, spot, &IndexMap::new())?;
            said(&word)
        }
        Chosen::Which(at, table) => {
            let text = said(&spot.text(at)?)?;
            table
                .iter()
                .find(|(_, theirs)| is_one_of(&text, std::slice::from_ref(theirs)))
                .map(|(word, _)| word.clone())
        }
    }
}

/// Reads every field of a way. A form for half a text gives all the fields of
/// that half.
pub fn read_all(
    keys: &IndexMap<String, Field>,
    spot: &Spot<'_>,
    is: &dyn Fn(&str) -> Option<Is>,
) -> Map<String, Value> {
    let mut ours = Map::new();
    for (name, field) in keys {
        match field.form {
            Some(Form::PosixZone) => {
                if let Some(zone) = zone_text(field, spot) {
                    ours.insert(
                        "offset_min".into(),
                        match Posix::read(&zone) {
                            Some(read) => Value::from(read.zone().offset_min),
                            None => says(&zone),
                        },
                    );
                }
            }
            Some(Form::PosixSummer) => {
                if let Some(zone) = zone_text(field, spot) {
                    match Posix::read(&zone) {
                        Some(read) => summer_as_ours(read.zone().summer, &mut ours),
                        None => {
                            ours.insert("enabled".into(), says(&zone));
                        }
                    }
                }
            }
            _ => {
                let Some(is) = is(name) else { continue };
                if let Some(value) = read(field, is, spot, keys) {
                    ours.insert(name.clone(), value);
                }
            }
        }
    }
    ours
}

fn zone_text(field: &Field, spot: &Spot<'_>) -> Option<String> {
    let At::One(path) = &field.at else {
        return None;
    };
    said(&spot.text(path)?)
}

fn summer_as_ours(summer: Option<Summer>, into: &mut Map<String, Value>) {
    into.insert("enabled".into(), Value::Bool(summer.is_some()));
    let Some(summer) = summer else { return };
    into.insert("shift_min".into(), Value::from(summer.shift_min));
    for (name, turn) in [("from", summer.from), ("to", summer.to)] {
        into.insert(format!("{name}_month"), Value::from(turn.month));
        into.insert(
            format!("{name}_week"),
            Value::from(WEEKS[turn.week as usize - 1]),
        );
        into.insert(format!("{name}_day"), Value::from(DAYS[turn.day as usize]));
        into.insert(format!("{name}_hour"), Value::from(turn.hour));
    }
}

/// The zone that two readings of a device give together: the offset of
/// `time.zone` and the rule of `time.summer`, in our words.
pub fn zone_of(zone: &Value, summer: Option<&Value>) -> Option<Zone> {
    let offset_min = i32::try_from(zone.get("offset_min")?.as_i64()?).ok()?;
    let summer = match summer {
        Some(summer) if summer.get("enabled") == Some(&Value::Bool(true)) => {
            Some(summer_from_ours(summer)?)
        }
        _ => None,
    };
    Some(Zone { offset_min, summer })
}

fn summer_from_ours(ours: &Value) -> Option<Summer> {
    let turn = |name: &str| {
        let number = |part: &str| {
            ours.get(format!("{name}_{part}"))?
                .as_u64()
                .and_then(|number| u32::try_from(number).ok())
        };
        let place = |part: &str, words: &[&str]| {
            let word = ours.get(format!("{name}_{part}"))?.as_str()?.to_string();
            words.iter().position(|known| *known == word)
        };
        Some(Turn {
            month: number("month").filter(|month| (1..=12).contains(month))?,
            week: place("week", &WEEKS)? as u32 + 1,
            day: place("day", &DAYS)? as u32,
            hour: number("hour").filter(|hour| *hour < 24)?,
        })
    };
    Some(Summer {
        shift_min: ours
            .get("shift_min")
            .and_then(Value::as_i64)
            .and_then(|shift| i32::try_from(shift).ok())
            .filter(|shift| (1..=180).contains(shift))
            .unwrap_or(60),
        from: turn("from")?,
        to: turn("to")?,
    })
}

// ----------------------------------------------------------------- writing

/// Whether a value somebody wants is one the field can hold at all.
pub fn fits(is: Is, value: &Value) -> Result<(), String> {
    let number = |low: f64, high: f64| {
        let good = value.as_f64().is_some_and(|n| (low..=high).contains(&n));
        good.then_some(())
            .ok_or_else(|| format!("must be a number from {low} to {high}"))
    };
    match is {
        Is::Text | Is::Any => match value {
            Value::String(text) if !has_control(text) => Ok(()),
            Value::String(_) => Err("holds a sign that cannot be typed".into()),
            _ if is == Is::Any => Ok(()),
            _ => Err("must be a text".into()),
        },
        Is::Bool => value
            .is_boolean()
            .then_some(())
            .ok_or_else(|| "must be yes or no".into()),
        Is::Whole(low, high) => {
            if value.as_i64().is_none() {
                return Err("must be a whole number".into());
            }
            number(low as f64, high as f64)
        }
        Is::Number => number(0.0, 1e12),
        Is::Percent => number(0.0, 100.0),
        Is::Place => number(0.0, 1.0),
        Is::Word(words) => value
            .as_str()
            .is_some_and(|word| words.contains(&word))
            .then_some(())
            .ok_or_else(|| format!("must be one of: {}", words.join(", "))),
        Is::Address => value
            .as_str()
            .is_some_and(|text| text.is_empty() || text.parse::<std::net::IpAddr>().is_ok())
            .then_some(())
            .ok_or_else(|| "must be an address".into()),
        Is::List => value
            .as_array()
            .is_some_and(|list| {
                list.iter().all(|text| {
                    text.as_str()
                        .is_some_and(|text| !text.is_empty() && !has_control(text))
                })
            })
            .then_some(())
            .ok_or_else(|| "must be a list of texts".into()),
        Is::Week => value
            .is_array()
            .then_some(())
            .ok_or_else(|| "must be a list of pieces".into()),
        Is::Area => forms::area_from_ours(value)
            .map(|_| ())
            .ok_or_else(|| "must be 18 rows of 22 signs, each 0 or 1".into()),
        Is::Moment => value
            .as_str()
            .and_then(|text| text.parse::<DateTime<Utc>>().ok())
            .filter(|moment| time::is_usable(*moment))
            .map(|_| ())
            .ok_or_else(|| "must be a moment in UTC".into()),
    }
}

fn has_control(text: &str) -> bool {
    text.chars().any(|sign| sign.is_control() && sign != '\n')
}

/// Our value in the maker's spelling, for one place. Used for a field of a
/// document and for an argument of a request alike.
pub fn write_one(
    field: &Field,
    want: &Value,
    old: Option<&str>,
    zone: Option<Zone>,
) -> Result<Value, String> {
    if let Some(number) = want.as_f64()
        && (field.min.is_some_and(|min| number < min) || field.max.is_some_and(|max| number > max))
    {
        return Err(format!(
            "this device takes {} to {}",
            field.min.map_or("any".into(), |min| min.to_string()),
            field.max.map_or("any".into(), |max| max.to_string())
        ));
    }
    // A motion area is a list here and one text there.
    if let Some(form) = field.form {
        return write_form(form, want, old, zone).map(Value::from);
    }
    let text = said(want).ok_or("is not one value")?;
    if let Some(table) = &field.table {
        let row = table.iter().find(|(ours, _)| *ours == text);
        return match row.map(|(_, theirs)| theirs.as_slice()) {
            Some([theirs]) => Ok(theirs.clone()),
            _ => Err(format!(
                "this device has no `{text}`; it has {}",
                table
                    .iter()
                    .map(|(ours, _)| ours.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            )),
        };
    }
    if let Some(scale) = field.scale {
        let ours = want.as_f64().ok_or("must be a number")?;
        let theirs = match scale {
            Scale::Times(times) => ours * times,
            Scale::Between(low, high) => (low + ours / 100.0 * (high - low)).round(),
        };
        return number(theirs, 3).ok_or_else(|| "must be a number".into());
    }
    if let Some(grid) = field.grid {
        let ours = want.as_f64().ok_or("must be a number")?;
        return number((ours * grid).round(), 0).ok_or_else(|| "must be a number".into());
    }
    if let Some(sign) = &field.line_break {
        if text.contains(sign.as_str()) {
            return Err(format!("`{sign}` would begin a new line on this device"));
        }
        let text = want.as_str().unwrap_or_default();
        return Ok(Value::from(text.replace('\n', sign)));
    }
    // `text` is trimmed; a line that ends the value goes out as well.
    if want.as_str().is_some_and(|text| text.contains('\n')) {
        return Err("this device has one line here".into());
    }
    if field.only_address && !text.is_empty() && text.parse::<std::net::IpAddr>().is_err() {
        return Err("this device takes an address here and no name".into());
    }
    Ok(match want {
        // `said` trims; what a person typed goes as it was typed.
        Value::String(text) => Value::from(text.clone()),
        other => other.clone(),
    })
}

fn write_form(
    form: Form,
    want: &Value,
    old: Option<&str>,
    zone: Option<Zone>,
) -> Result<String, String> {
    let moment = || {
        want.as_str()
            .and_then(|text| text.parse::<DateTime<Utc>>().ok())
            .ok_or("must be a moment in UTC")
    };
    let local = |utc| {
        zone.and_then(|zone| zone.local(utc))
            .ok_or("the device's own time zone is not known")
    };
    let area = || forms::area_from_ours(want).ok_or("must be 18 rows of 22 signs");
    Ok(match form {
        Form::Mask => want
            .as_i64()
            .and_then(forms::as_mask)
            .ok_or("must be 0 to 32")?,
        Form::Bit => match want.as_bool() {
            Some(yes) => u8::from(yes).to_string(),
            None => return Err("must be yes or no".into()),
        },
        Form::Mac => want
            .as_str()
            .and_then(forms::mac)
            .ok_or("must be a MAC address")?,
        Form::GmtText => time::as_gmt_text(
            want.as_i64()
                .and_then(|minutes| i32::try_from(minutes).ok())
                .ok_or("must be minutes")?,
        ),
        Form::Epoch => moment()?.timestamp().to_string(),
        Form::DeviceLocal => local(moment()?)?.format("%Y-%m-%d %H:%M:%S").to_string(),
        Form::Iso => {
            // Written with the offset the device wrote, or without one where
            // it writes none.
            let utc = moment()?;
            match old.and_then(time::iso) {
                Some(Iso::Sure(there)) => utc
                    .with_timezone(there.offset())
                    .to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
                _ => time::ours_local(local(utc)?),
            }
        }
        Form::Packbits22x18 => forms::area_as_packbits(&area()?),
        Form::Hex18x22 => forms::area_as_hex(&area()?),
        _ => return Err("cannot be written".into()),
    })
}

/// A value in the kind the device itself uses for this place: a number stays a
/// number, and a number that came as a text stays a text.
pub(super) fn as_there(old: &Value, new: Value) -> Value {
    let Some(text) = said(&new) else { return new };
    match old {
        Value::String(_) => match new {
            Value::String(_) => new,
            _ => Value::from(text),
        },
        Value::Number(_) => text
            .parse::<i64>()
            .map(Value::from)
            .or_else(|_| text.parse::<f64>().map(Value::from))
            .unwrap_or(new),
        Value::Bool(_) => match text.as_str() {
            "true" | "1" => Value::Bool(true),
            "false" | "0" => Value::Bool(false),
            _ => new,
        },
        _ => new,
    }
}

/// What must be put where so that the fields of a way hold what is wanted.
/// Fields that hold it already are in it too; the caller compares. An error
/// names our field.
pub fn write_all(
    keys: &IndexMap<String, Field>,
    spot: &Spot<'_>,
    want: &Map<String, Value>,
) -> Result<BTreeMap<String, Vec<Put>>, (String, String)> {
    let mut puts = BTreeMap::new();
    for (name, field) in keys {
        let refused = |why: String| (name.clone(), why);
        match field.form {
            Some(form @ (Form::PosixZone | Form::PosixSummer)) => {
                let Some(text) = zone_text(field, spot) else {
                    return Err(refused("this device did not say its zone".into()));
                };
                let Some(there) = Posix::read(&text) else {
                    return Err(refused(format!("`{text}` is a zone nobody has described")));
                };
                let text = if form == Form::PosixZone {
                    let Some(offset) = want.get("offset_min").and_then(Value::as_i64) else {
                        continue;
                    };
                    there.with_offset(offset as i32)
                } else {
                    half_written(&there, want).map_err(refused)?
                };
                let At::One(path) = &field.at else { continue };
                let Some(path) = spot.path(path) else {
                    continue;
                };
                puts.insert(name.clone(), vec![Put::One(path, Value::from(text))]);
            }
            _ => {
                let Some(wanted) = want.get(name) else {
                    continue;
                };
                let put = write(field, spot, wanted, keys, want).map_err(refused)?;
                puts.insert(name.clone(), put);
            }
        }
    }
    Ok(puts)
}

fn half_written(there: &Posix, want: &Map<String, Value>) -> Result<String, String> {
    let mut ours = Map::new();
    summer_as_ours(there.zone().summer, &mut ours);
    for (name, value) in want {
        ours.insert(name.clone(), value.clone());
    }
    if ours.get("enabled") == Some(&Value::Bool(false)) {
        return Ok(there.with_summer(None));
    }
    let summer = summer_from_ours(&Value::Object(ours))
        .ok_or("summer time needs its month, week, day and hour, twice")?;
    Ok(there.with_summer(Some(summer)))
}

/// Where a field stands in this answer, for sending it along unchanged.
pub(super) fn places(field: &Field, spot: &Spot<'_>, keys: &IndexMap<String, Field>) -> Vec<Path> {
    let paths: Vec<&String> = match &field.at {
        At::One(path) => vec![path],
        At::All(paths) => paths.iter().collect(),
        At::Either(paths) => {
            let word = chosen(field, spot, keys);
            paths
                .iter()
                .filter(|(name, _)| Some(name) == word.as_ref())
                .map(|(_, path)| path)
                .collect()
        }
    };
    paths
        .into_iter()
        .filter_map(|path| spot.path(path))
        .filter(|path| !path.is_many())
        .collect()
}

const NOT_THERE: &str = "this device did not send this field, so it is not written";

fn write(
    field: &Field,
    spot: &Spot<'_>,
    want: &Value,
    keys: &IndexMap<String, Field>,
    all: &Map<String, Value>,
) -> Result<Vec<Put>, String> {
    let one = |path: &str, field: &Field| -> Result<Put, String> {
        let path = spot.path(path).ok_or(NOT_THERE)?;
        let old = spot.root.text_at(&path).ok_or(NOT_THERE)?;
        let new = write_one(field, want, said(&old).as_deref(), spot.zone)?;
        Ok(Put::One(path, as_there(&old, new)))
    };
    match &field.at {
        At::One(path) => match field.form {
            Some(Form::Rows18x22) => {
                let area = forms::area_from_ours(want).ok_or("must be 18 rows of 22 signs")?;
                let path = spot.path(path).ok_or(NOT_THERE)?;
                let rows = forms::area_as_rows(&area);
                let mut puts = Vec::new();
                for (n, row) in rows.iter().enumerate() {
                    let cell = path.at_number(n as u32);
                    let old = spot.root.text_at(&cell).ok_or(NOT_THERE)?;
                    puts.push(Put::One(cell, as_there(&old, Value::from(*row))));
                }
                Ok(puts)
            }
            Some(Form::WeekLines) => write_week_lines(field, spot, path, want),
            Some(Form::WeekObjects) => write_week_objects(field, spot, path, want),
            _ => {
                let whole = spot.path(path).ok_or(NOT_THERE)?;
                if whole.is_many() {
                    write_list(&whole, spot, want)
                } else {
                    Ok(vec![one(path, field)?])
                }
            }
        },
        At::All(paths) => {
            let text = said(want).unwrap_or_default();
            let row = field
                .table
                .as_ref()
                .and_then(|table| table.iter().find(|(ours, _)| *ours == text))
                .map(|(_, row)| row)
                .ok_or_else(|| format!("this device has no `{text}`"))?;
            paths
                .iter()
                .zip(row)
                .map(|(path, theirs)| {
                    let path = spot.path(path).ok_or(NOT_THERE)?;
                    let old = spot.root.text_at(&path).ok_or(NOT_THERE)?;
                    Ok(Put::One(path, as_there(&old, theirs.clone())))
                })
                .collect()
        }
        At::Either(paths) => {
            let path_of = |word: &str| {
                paths
                    .iter()
                    .find(|(name, _)| name == word)
                    .map(|(_, path)| path.as_str())
            };
            match field.chosen.as_ref() {
                Some(Chosen::By(other)) => {
                    let word = match all.get(other).and_then(said) {
                        Some(word) => Some(word),
                        None => chosen(field, spot, keys),
                    };
                    let path = word.as_deref().and_then(path_of).ok_or_else(|| {
                        format!("which field of the device it is depends on `{other}`")
                    })?;
                    Ok(vec![one(path, field)?])
                }
                Some(Chosen::Which(at, table)) => {
                    let word = which(table, want, spot, at)?;
                    let path = path_of(&word).ok_or(NOT_THERE)?;
                    let theirs = table
                        .iter()
                        .find(|(ours, _)| *ours == word)
                        .map(|(_, theirs)| theirs.clone())
                        .ok_or(NOT_THERE)?;
                    let at = spot.path(at).ok_or(NOT_THERE)?;
                    let old = spot.root.text_at(&at).ok_or(NOT_THERE)?;
                    Ok(vec![
                        Put::One(at, as_there(&old, theirs)),
                        one(path, field)?,
                    ])
                }
                None => Err(NOT_THERE.into()),
            }
        }
    }
}

/// Which place a value of ours belongs to: an address where the two places are
/// called `address` and `name`, else the one that holds it now.
fn which(
    table: &[(String, Value)],
    want: &Value,
    spot: &Spot<'_>,
    at: &str,
) -> Result<String, String> {
    let has = |word: &str| table.iter().any(|(ours, _)| ours == word);
    if has("address") && has("name") {
        let is_address = want
            .as_str()
            .is_some_and(|text| text.parse::<std::net::IpAddr>().is_ok());
        return Ok(if is_address { "address" } else { "name" }.to_string());
    }
    let now = spot.text(at).as_ref().and_then(said).unwrap_or_default();
    table
        .iter()
        .find(|(_, theirs)| is_one_of(&now, std::slice::from_ref(theirs)))
        .map(|(word, _)| word.clone())
        .ok_or_else(|| NOT_THERE.to_string())
}

/// A list of texts. What is left over of the old one is emptied: with a make
/// that takes single fields, a shorter list would else keep its old end.
fn write_list(path: &Path, spot: &Spot<'_>, want: &Value) -> Result<Vec<Put>, String> {
    let list = path.whole_list().ok_or(NOT_THERE)?;
    let holder = list.parent().ok_or(NOT_THERE)?;
    spot.root.find(&holder).ok_or(NOT_THERE)?;
    let wanted: Vec<String> = want
        .as_array()
        .ok_or("must be a list")?
        .iter()
        .filter_map(said)
        .collect();
    let there: Vec<u32> = spot.root.each(path).iter().map(|(n, _)| *n).collect();
    let mut puts = Vec::new();
    for (n, text) in wanted.iter().enumerate() {
        let cell = list.at_number(n as u32);
        puts.push(if there.contains(&(n as u32)) {
            Put::One(cell, Value::from(text.clone()))
        } else {
            Put::More(cell, Value::from(text.clone()))
        });
    }
    for n in there.into_iter().filter(|n| *n as usize >= wanted.len()) {
        puts.push(Put::One(list.at_number(n), Value::from("")));
    }
    Ok(puts)
}

fn write_week_lines(
    field: &Field,
    spot: &Spot<'_>,
    path: &str,
    want: &Value,
) -> Result<Vec<Put>, String> {
    let week = field.week.as_ref().ok_or(NOT_THERE)?;
    let path = spot.path(path).ok_or(NOT_THERE)?;
    let pieces = week.theirs(want)?;
    let mut puts = Vec::new();
    for (day, number) in &week.days {
        let row = path.at_number(*number);
        let cells = spot
            .root
            .each(&Path::read(&format!("{row}[*]")).map_err(|_| NOT_THERE)?);
        if cells.is_empty() {
            return Err(NOT_THERE.into());
        }
        let most = field
            .max
            .map_or(cells.len(), |max| (max as usize).min(cells.len()));
        let today: Vec<&forms::Piece> = pieces.iter().filter(|piece| piece.day == *day).collect();
        if today.len() > most {
            return Err(format!("this device has room for {most} pieces a day"));
        }
        for (n, (cell, _)) in cells.iter().enumerate() {
            let line = match today.get(n) {
                Some(piece) => week.write_line(piece),
                None => week.unused_line(),
            };
            puts.push(Put::One(row.at_number(*cell), Value::from(line)));
        }
    }
    Ok(puts)
}

fn write_week_objects(
    field: &Field,
    spot: &Spot<'_>,
    path: &str,
    want: &Value,
) -> Result<Vec<Put>, String> {
    let week = field.week.as_ref().ok_or(NOT_THERE)?;
    let path = spot.path(path).ok_or(NOT_THERE)?;
    let pieces = week.theirs(want)?;
    let most = field.max.map_or(usize::MAX, |max| max as usize);
    let day_at = Path::read(&week.day).map_err(|_| NOT_THERE)?;
    let mut puts = Vec::new();
    let mut seen = Vec::new();
    let days = spot
        .root
        .each(&Path::read(&format!("{path}[*]")).map_err(|_| NOT_THERE)?);
    for (row, node) in days {
        let number: Option<u32> = node
            .text_at(&day_at)
            .as_ref()
            .and_then(said)
            .and_then(|text| text.parse().ok());
        let Some((day, _)) = week.days.iter().find(|(_, theirs)| Some(*theirs) == number) else {
            continue;
        };
        seen.push(day.clone());
        let here = path.at_number(row);
        let today: Vec<&forms::Piece> = pieces.iter().filter(|piece| piece.day == *day).collect();
        if today.len() > most {
            return Err(format!("this device has room for {most} pieces a day"));
        }
        let under = |text: &str| -> Result<Path, String> {
            Ok(Path::read(text).map_err(|_| NOT_THERE)?.under(&here))
        };
        let slots = under(&week.slots)?;
        let counted = match &week.count {
            Some(count) => spot.root.text_at(&under(count)?).as_ref().and_then(said),
            None => None,
        };
        match spot.root.find(&slots).map(|node| &node.what) {
            Some(What::List(_)) => {}
            // A day with no pieces comes without the list, and says so by its
            // number: that is an empty list and not a field nobody knows.
            None if counted.as_deref() == Some("0") => {
                if today.is_empty() {
                    continue;
                }
            }
            _ => return Err(NOT_THERE.into()),
        }
        if let Some(count) = &week.count {
            let count = under(count)?;
            let old = spot.root.text_at(&count).ok_or(NOT_THERE)?;
            puts.push(Put::One(count, as_there(&old, Value::from(today.len()))));
        }
        let objects = today
            .iter()
            .map(|piece| {
                let mut object = Map::new();
                object.insert(
                    week.from.clone(),
                    Value::from(time::as_long_clock(piece.from)),
                );
                object.insert(week.to.clone(), Value::from(time::as_long_clock(piece.to)));
                if let Some(kinds) = &week.kinds_at {
                    object.insert(kinds.clone(), Value::from(piece.kinds));
                }
                Value::Object(object)
            })
            .collect();
        puts.push(Put::List(slots, objects));
    }
    let missing = pieces.iter().find(|piece| !seen.contains(&piece.day));
    if let Some(piece) = missing {
        return Err(format!("this device did not send {}", piece.day));
    }
    Ok(puts)
}
