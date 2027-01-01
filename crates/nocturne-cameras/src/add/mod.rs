//! Cameras come in: typed, pasted, out of a list, taken from what the search
//! found or from a channel of a recorder. One way in for all of them, so that
//! one camera is one row whichever way it came.
//!
//! Two sightings are one camera by serial number with maker, or by MAC
//! address. **Never by address and never by name**: an address is given to the
//! next camera when the old one dies, and half of all cameras are called like
//! their model. What fits a camera that is here fills what nobody had written
//! about it and changes nothing else: a list is a claim.

pub mod pattern;

use std::collections::{BTreeMap, HashMap, HashSet};

use nocturne_app::error::{AppError, AppResult};
use nocturne_app::inventory::{self, DeviceInput};
use nocturne_app::jobs::{self, JobSpec};
use nocturne_app::model::{Device, MonitorSpec, Transport};
use nocturne_app::util::{new_id, now_ms};
use nocturne_app::{App, AppBuilder, credentials};
use nocturne_drivers::ifname;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::changed::{self, What};
use crate::db::{self, Added, Edit, Kept, Step, World, Writing};
use crate::import::{self, Login};
use crate::model::{
    Camera, How, Kind, Label, OnBox, Ports, Streams, Through, address, limits, mac, who,
};
use crate::place;
use crate::save::{
    self,
    whole::{self, Before},
};

/// Where a camera is knocked at that does not answer an echo.
const KNOCK_AT: u32 = 554;

/// One camera as somebody wrote it down.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct NewRow {
    /// Its line in the list it comes from.
    pub row: usize,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub kind: Option<Kind>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub number: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub address: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stream: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub maker: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub serial: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mac: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub building: Option<String>,
    /// The switch or box it is plugged into, with its port if that stands in
    /// the same cell: `SW-B2 Gi1/0/7`, `ATTIC-B port 3`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hangs_on: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub port: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub looks_at: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub notes: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub credential_id: Option<String>,
    /// Which of the passwords of its list (`logins` of the request).
    #[serde(skip_serializing_if = "Option::is_none")]
    pub login: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub through: Option<Through>,
}

/// A switch nobody can ask, which a list names and the inventory does not
/// know.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct NewBox {
    pub name: String,
    pub building: Option<String>,
    pub hangs_on: Option<String>,
    pub port: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Channel {
    pub recorder_id: String,
    pub channel: u16,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Params {
    /// Things the search found, by their `ref`.
    pub things: Vec<String>,
    pub channels: Vec<Channel>,
    pub rows: Vec<NewRow>,
    pub boxes: Vec<NewBox>,
    /// The everyday login of all of them.
    pub credential_id: Option<String>,
    /// The building of those that name none.
    pub site: Option<String>,
    /// The passwords of a list just read, by the word `cameras.import.read`
    /// gave for them: they go into the vault.
    pub logins: Option<String>,
    /// Say what would happen, and do nothing.
    pub dry_run: bool,
    /// How these rows came: `import` for a list, `typed` by hand.
    pub how: How,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Joined {
    pub row: usize,
    pub device_id: String,
    pub name: String,
    /// Where that camera hangs, in one line: no camera is named without it.
    #[serde(rename = "where", skip_serializing_if = "String::is_empty")]
    pub place: String,
    /// `serial`, `mac` or `thing`.
    pub by: &'static str,
    /// Where the list says something else than what stands here. Nothing of
    /// it was changed.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub differs: Vec<Differs>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Differs {
    pub field: &'static str,
    pub here: String,
    pub list: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Refusal {
    /// A device of this name or address is here already.
    Here,
    /// The list says it a second time.
    Twice,
    /// It cannot be what it says it is.
    Wrong,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Refused {
    pub row: usize,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub field: Option<&'static str>,
    pub word: Refusal,
    pub why: String,
    /// The device that is in the way, and where it hangs if it is a camera.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub device_id: Option<String>,
    #[serde(rename = "where", skip_serializing_if = "String::is_empty")]
    pub place: String,
    /// A name that is free, where the name is all that is in the way.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub propose: Option<String>,
}

/// Something of a row that was not taken as it stands; the camera itself was.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Remark {
    pub row: usize,
    pub field: &'static str,
    pub why: String,
}

/// A switch the rows name, and whether anybody knows it.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct NamedBox {
    pub name: String,
    pub rows: usize,
    pub known: bool,
    /// The building all of its rows name, where they agree.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub building: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct New {
    pub row: usize,
    pub name: String,
    /// Once it is there.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub device_id: Option<String>,
    #[serde(rename = "where", skip_serializing_if = "String::is_empty")]
    pub place: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Outcome {
    pub added: Vec<New>,
    pub joined: Vec<Joined>,
    pub refused: Vec<Refused>,
    pub remarks: Vec<Remark>,
    pub boxes: Vec<NamedBox>,
    /// What *Undo* takes.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub step: Option<String>,
    /// Entries of the vault that were made.
    pub logins: usize,
}

/// Something wrong with a row, before it is put into the answer.
struct Wrong {
    field: Option<&'static str>,
    word: Refusal,
    why: String,
    device_id: Option<String>,
    propose: Option<String>,
}

impl Wrong {
    fn of(field: &'static str, why: impl Into<String>) -> Wrong {
        Wrong {
            field: Some(field),
            word: Refusal::Wrong,
            why: why.into(),
            device_id: None,
            propose: None,
        }
    }

    fn here(field: &'static str, device: &Device, why: String) -> Wrong {
        Wrong {
            word: Refusal::Here,
            device_id: Some(device.id.clone()),
            ..Wrong::of(field, why)
        }
    }
}

/// A device that is to be made.
struct Draft {
    row: usize,
    input: DeviceInput,
    camera: Camera,
    login: Option<usize>,
}

/// What a camera that is here did not know of itself.
struct Fill {
    device_id: String,
    input: DeviceInput,
    camera: Camera,
    edits: Vec<Edit>,
}

/// What every row becomes.
struct Plan {
    drafts: Vec<Draft>,
    fills: Vec<Fill>,
    outcome: Outcome,
}

/// A switch or box and a port on it, out of one cell: the longest name that is
/// known, and what is left of the text. `None` where the cell is another
/// device's name, or where what is left cannot be a port: `SW-HQ-2` is not
/// `SW-HQ`, and `Attic east` is not a port `east` of `Attic`.
///
/// Only devices of the real network: a list is about the cameras there.
pub fn hangs_on<'a>(
    world: &'a World,
    boxes: &'a [NewBox],
    cell: &str,
) -> Option<(Carrier<'a>, Option<String>)> {
    let cell = cell.trim();
    let known = world
        .rows
        .iter()
        .map(|row| &row.device)
        .filter(|device| device.network().is_none())
        .filter(|device| Kind::of(device).is_none_or(|kind| kind == Kind::Recorder))
        .map(|device| (device.name.as_str(), Carrier::Device(device)))
        .chain(boxes.iter().map(|one| (one.name.trim(), Carrier::New(one))));
    known
        .filter_map(|(name, carrier)| {
            let rest = after_name(cell, name)?;
            Some((name.len(), carrier, port_in(rest)?))
        })
        .max_by_key(|(length, ..)| *length)
        .map(|(_, carrier, port)| (carrier, port))
}

/// What follows a device's name, if the cell begins with it and the name ends
/// there. A domain behind it is part of the name.
fn after_name<'c>(cell: &'c str, name: &str) -> Option<&'c str> {
    let begins = cell.get(..name.len())?;
    if name.is_empty() || begins.to_lowercase() != name.to_lowercase() {
        return None;
    }
    let mut rest = &cell[name.len()..];
    if let Some(domain) = rest.strip_prefix('.')
        && domain.starts_with(|c: char| c.is_ascii_alphabetic())
    {
        rest = domain.trim_start_matches(|c: char| c.is_ascii_alphanumeric() || ".-".contains(c));
    }
    rest.chars()
        .next()
        .is_none_or(|c| c.is_whitespace() || "/:,(#;".contains(c))
        .then_some(rest)
}

#[derive(Clone, Copy)]
pub enum Carrier<'a> {
    Device(&'a Device),
    New(&'a NewBox),
}

/// `port 7`, `/ Gi1/0/7`, `: 7`, `(7)`: the port. `Some(None)` where nothing
/// is said of one, `None` where the text is something else.
fn port_in(text: &str) -> Option<Option<String>> {
    let around = |c: char| c.is_whitespace() || "/:,;-–()#".contains(c);
    let text = text.trim();
    // A sign or a word before it says that a port follows, whatever its name.
    let mut said = text.starts_with(|c: char| !c.is_whitespace() && around(c));
    let mut text = text.trim_matches(around);
    let lowered = text.to_lowercase();
    for word in ["port", "interface", "if"] {
        // By the length of the word: what follows it may grow when it is
        // lowered (`İ`), and a count from the end would miss.
        if lowered
            .strip_prefix(word)
            .is_some_and(|rest| !rest.starts_with(char::is_alphabetic))
            && let Some(rest) = text.get(word.len()..)
        {
            text = rest;
            said = true;
            break;
        }
    }
    let text = text.trim_matches(|c: char| c.is_whitespace() || ":#.".contains(c));
    if text.is_empty() {
        return Some(None);
    }
    let port = ifname::short(text);
    let one = !text.contains(char::is_whitespace);
    // `GigabitEthernet 1/0/7`: known by its being written shorter.
    let interface = ifname::short(&text.split_whitespace().collect::<String>()) != text
        && port.contains(|c: char| c.is_ascii_digit())
        && !port.contains(char::is_whitespace);
    (one && (said || text.contains(|c: char| c.is_ascii_digit())) || interface)
        .then_some(Some(port))
}

/// The box of a port somebody wrote, as the record keeps it.
fn on_box(device_id: String, port: Option<String>, how: How, by: &str, at: i64) -> OnBox {
    OnBox {
        device: device_id,
        port,
        how,
        by: by.to_string(),
        at,
    }
}

/// Stands for a box that is made with the same press, until it has an id.
fn to_come(name: &str) -> String {
    format!("{TO_COME}{}", name.trim().to_lowercase())
}

const TO_COME: &str = "new:";

struct Planner<'a> {
    world: &'a World,
    params: &'a Params,
    pattern: String,
    by: String,
    at: i64,
    serials: HashMap<String, &'a str>,
    macs: HashMap<String, &'a str>,
    /// Host and web port of every camera: two behind one address are two only
    /// if they listen on different ports.
    addresses: HashMap<(String, Option<u16>), &'a str>,
    names: HashMap<String, &'a str>,
    numbers: HashMap<u32, &'a str>,
    /// The same for the rows before this one, with their line.
    met: HashMap<String, usize>,
}

impl<'a> Planner<'a> {
    fn new(
        world: &'a World,
        params: &'a Params,
        pattern: String,
        by: String,
        at: i64,
    ) -> Planner<'a> {
        let mut planner = Planner {
            world,
            params,
            pattern,
            by,
            at,
            serials: HashMap::new(),
            macs: HashMap::new(),
            addresses: HashMap::new(),
            names: HashMap::new(),
            numbers: HashMap::new(),
            met: HashMap::new(),
        };
        for row in &world.rows {
            planner
                .names
                .insert(row.device.name.to_lowercase(), &row.device.id);
        }
        for row in world.cameras() {
            let id = row.device.id.as_str();
            let camera = world.camera(id);
            if let Some(number) = camera.number {
                planner.numbers.insert(number, id);
            }
            // A lab is often a copy of the network, addresses and serial
            // numbers and all: what a list says is about the real camera.
            if row.device.lab.is_some() {
                continue;
            }
            for serial in [
                row.state.facts.as_ref().map(|facts| facts.serial.as_str()),
                camera
                    .label
                    .as_ref()
                    .and_then(|label| label.serial.as_deref()),
            ]
            .into_iter()
            .flatten()
            .filter(|serial| !serial.is_empty())
            {
                planner.serials.insert(serial.to_lowercase(), id);
            }
            if let Some(mac) = camera.label.as_ref().and_then(|label| label.mac.clone()) {
                planner.macs.insert(mac, id);
            }
            if !row.device.address.is_empty() {
                planner
                    .addresses
                    .insert((row.device.address.to_lowercase(), http(camera)), id);
            }
        }
        planner
    }

    fn called(&self, device_id: &str) -> &str {
        self.world
            .device(device_id)
            .map_or("another device", |device| device.name.as_str())
    }

    /// The first line that said this, if it is not this one.
    fn twice(&mut self, what: &str, value: &str, row: usize) -> Option<usize> {
        let key = format!("{what}:{}", value.to_lowercase());
        match self.met.get(&key) {
            Some(first) => Some(*first),
            None => {
                self.met.insert(key, row);
                None
            }
        }
    }

    fn plan(&mut self, rows: &[NewRow]) -> Plan {
        let mut plan = Plan {
            drafts: Vec::new(),
            fills: Vec::new(),
            outcome: Outcome {
                boxes: self.boxes(rows),
                ..Outcome::default()
            },
        };
        for (at, row) in rows.iter().enumerate() {
            let line = if row.row == 0 { at + 1 } else { row.row };
            let mut remarks = Vec::new();
            let became = match self.known(row, line, &mut remarks) {
                Ok(Some((joined, fill))) => {
                    plan.outcome.joined.push(joined);
                    plan.outcome.remarks.append(&mut remarks);
                    plan.fills.extend(fill);
                    continue;
                }
                Ok(None) => self.draft(row, line, &mut remarks),
                Err(wrong) => Err(wrong),
            };
            match became {
                Ok(draft) => {
                    plan.outcome.added.push(New {
                        row: line,
                        name: draft.input.name.clone().unwrap_or_default(),
                        device_id: None,
                        place: String::new(),
                    });
                    plan.outcome.remarks.append(&mut remarks);
                    plan.drafts.push(draft);
                }
                Err(wrong) => plan.outcome.refused.push(Refused {
                    row: line,
                    name: row.name.clone(),
                    field: wrong.field,
                    word: wrong.word,
                    why: wrong.why,
                    device_id: wrong.device_id,
                    place: String::new(),
                    propose: wrong.propose,
                }),
            }
        }
        plan
    }

    /// The switches the rows name.
    fn boxes(&self, rows: &[NewRow]) -> Vec<NamedBox> {
        let mut named: BTreeMap<String, (NamedBox, bool)> = BTreeMap::new();
        for row in rows {
            let Some(cell) = row
                .hangs_on
                .as_deref()
                .map(str::trim)
                .filter(|cell| !cell.is_empty())
            else {
                continue;
            };
            let found = hangs_on(self.world, &[], cell);
            let (name, known) = match &found {
                Some((Carrier::Device(device), _)) => (device.name.clone(), true),
                _ => (unknown_box(cell).0, false),
            };
            let building = row
                .building
                .as_deref()
                .or(self.params.site.as_deref())
                .map(str::trim)
                .filter(|building| !building.is_empty())
                .map(str::to_string);
            let entry = named.entry(name.to_lowercase()).or_insert_with(|| {
                (
                    NamedBox {
                        name,
                        rows: 0,
                        known,
                        building: building.clone(),
                    },
                    true,
                )
            });
            entry.0.rows += 1;
            // A row that names none does not disagree.
            match (&entry.0.building, building) {
                (None, Some(building)) => entry.0.building = Some(building),
                (Some(known), Some(building)) if *known != building => entry.1 = false,
                _ => {}
            }
        }
        named
            .into_values()
            .map(|(mut one, agree)| {
                if !agree || one.known {
                    one.building = None;
                }
                one
            })
            .collect()
    }

    /// Whether the row is a camera that is here already.
    fn known(
        &mut self,
        row: &NewRow,
        line: usize,
        remarks: &mut Vec<Remark>,
    ) -> Result<Option<(Joined, Option<Fill>)>, Wrong> {
        let serial = row
            .serial
            .as_deref()
            .map(str::trim)
            .filter(|serial| !serial.is_empty());
        let given = match row
            .mac
            .as_deref()
            .map(str::trim)
            .filter(|text| !text.is_empty())
        {
            Some(text) => Some(
                mac(text)
                    .ok_or_else(|| Wrong::of("mac", format!("`{text}` is not a MAC address")))?,
            ),
            None => None,
        };
        for (field, value) in [("serial", serial), ("mac", given.as_deref())] {
            if let Some(value) = value
                && let Some(first) = self.twice(field, value, line)
            {
                return Err(Wrong {
                    word: Refusal::Twice,
                    ..Wrong::of(
                        field,
                        format!("the camera of line {first} has the same one"),
                    )
                });
            }
        }
        let by_serial = serial
            .and_then(|serial| self.serials.get(&serial.to_lowercase()))
            .copied()
            .filter(|id| self.same_maker(id, row.maker.as_deref()));
        let (id, by) = match (
            by_serial,
            given.as_deref().and_then(|mac| self.macs.get(mac)),
        ) {
            (Some(id), _) => (id, "serial"),
            (None, Some(id)) => (*id, "mac"),
            (None, None) => return Ok(None),
        };
        Ok(Some(self.join(id, by, row, line, given, remarks)))
    }

    /// Two makers may give the same number; two writings of one maker are not
    /// two makers.
    fn same_maker(&self, id: &str, maker: Option<&str>) -> bool {
        let Some(maker) = maker.map(str::trim).filter(|maker| !maker.is_empty()) else {
            return true;
        };
        let known = self
            .world
            .row(id)
            .and_then(|row| row.state.facts.as_ref())
            .map(|facts| facts.vendor.clone())
            .filter(|vendor| !vendor.is_empty())
            .or_else(|| self.world.camera(id).label.as_ref()?.maker.clone());
        known.is_none_or(|known| {
            let (a, b) = (known.to_lowercase(), maker.to_lowercase());
            a.starts_with(&b) || b.starts_with(&a)
        })
    }

    fn join(
        &mut self,
        id: &str,
        by: &'static str,
        row: &NewRow,
        line: usize,
        mac: Option<String>,
        remarks: &mut Vec<Remark>,
    ) -> (Joined, Option<Fill>) {
        let device = &self.world.row(id).expect("it was found there").device;
        let camera = self.world.camera(id);
        let mut differs = Vec::new();
        let mut note = |field: &'static str, here: &str, list: &str| {
            if !list.is_empty() && !here.is_empty() && !here.eq_ignore_ascii_case(list) {
                differs.push(Differs {
                    field,
                    here: here.to_string(),
                    list: list.to_string(),
                });
            }
        };
        note("name", &device.name, row.name.trim());
        let list = |cell: &Option<String>| filled(cell).unwrap_or_default();
        note("building", &device.site, &list(&row.building));
        if let Some(label) = &camera.label {
            let here = |said: &Option<String>| said.clone().unwrap_or_default();
            note("maker", &here(&label.maker), &list(&row.maker));
            note("model", &here(&label.model), &list(&row.model));
            note("serial", &here(&label.serial), &list(&row.serial));
            note("mac", &here(&label.mac), mac.as_deref().unwrap_or_default());
        }
        let mut typed = row
            .address
            .as_deref()
            .and_then(|text| address::typed(text).ok());
        if let Some(typed) = &typed {
            note("address", &device.address, &typed.host);
        }
        // What it has none of is filled in, unless it is somebody else's: one
        // number and one address are one camera's, also within one list.
        if device.address.is_empty()
            && let Some(host) = typed.as_ref().map(|typed| typed.host.clone())
        {
            let http = typed.as_ref().and_then(|typed| typed.http);
            let holder = match self.addresses.get(&(host.to_lowercase(), http)) {
                Some(id) => Some(self.called(id).to_string()),
                None => self
                    .twice(
                        "address",
                        &format!("{host}:{}", http.unwrap_or_default()),
                        line,
                    )
                    .map(|first| format!("the camera of line {first}")),
            };
            if let Some(holder) = holder {
                note("address", &format!("{host} is {holder}"), &host);
                typed = None;
            }
        }
        let mut number = row.number;
        if let Some(list) = row.number {
            let taken = match camera.number {
                Some(here) => Some(here.to_string()),
                None if !(1..=limits::NUMBER).contains(&list) => {
                    Some(format!("a number is 1 to {}", limits::NUMBER))
                }
                None => (self.numbers.contains_key(&list)
                    || self.twice("number", &list.to_string(), line).is_some())
                .then(|| format!("{list} is taken")),
            };
            if let Some(taken) = taken {
                note("number", &taken, &list.to_string());
                number = None;
            }
        }

        let mut next = camera.clone();
        next.device_id = id.to_string();
        let mut input = DeviceInput::default();
        let mut edits = Vec::new();
        let mut edit = |field: &str, before: Value, after: Value| {
            edits.push(Edit {
                device_id: id.to_string(),
                field: field.to_string(),
                before,
                after,
                at: self.at,
                who: self.by.clone(),
            });
        };
        if next.number.is_none()
            && let Some(number) = number
        {
            next.number = Some(number);
            edit("number", Value::Null, number.into());
        }
        if next.looks_at.is_none()
            && let Some(looks_at) = filled(&row.looks_at)
        {
            edit("looks_at", Value::Null, looks_at.clone().into());
            next.looks_at = Some(looks_at);
        }
        let mut label = next.label.clone().unwrap_or_default();
        let before = label.clone();
        label.maker = label.maker.or_else(|| filled(&row.maker));
        label.model = label.model.or_else(|| filled(&row.model));
        label.serial = label.serial.or_else(|| filled(&row.serial));
        label.mac = label.mac.or(mac);
        if label != before {
            label.how = self.params.how;
            label.by = self.by.clone();
            label.at = self.at;
            edit("label", json!(next.label), json!(label));
            next.label = Some(label);
        }
        if let Some(cell) = filled(&row.hangs_on) {
            let said = hangs_on(self.world, &self.params.boxes, &cell).map(|(carrier, port)| {
                let port = port.or_else(|| filled(&row.port).map(|port| ifname::short(&port)));
                on_box(
                    match carrier {
                        Carrier::Device(device) => device.id.clone(),
                        Carrier::New(new) => to_come(&new.name),
                    },
                    port,
                    self.params.how,
                    &self.by,
                    self.at,
                )
            });
            match (said, &next.on_box) {
                (None, _) => remarks.push(Remark {
                    row: line,
                    field: "hangs_on",
                    why: format!(
                        "no device is called `{cell}`, and {} is here already: nothing was \
                         written of it",
                        device.name
                    ),
                }),
                (Some(on), None) if next.through.is_none() => {
                    edit("on_box", Value::Null, json!(on));
                    next.on_box = Some(on);
                }
                (Some(on), Some(here)) if here.device == on.device => {
                    let port = |on: &OnBox| on.port.clone().unwrap_or_default();
                    note("port", &port(here), &port(&on));
                }
                (Some(_), Some(here)) => {
                    let name = self.called(&here.device);
                    note(
                        "hangs_on",
                        &place::line::at(name, here.port.as_deref()),
                        &cell,
                    );
                }
                (Some(_), None) => {}
            }
        }
        if row.login.is_some() && self.params.logins.is_some() {
            remarks.push(Remark {
                row: line,
                field: "password",
                why: format!("{} is here already; its login stays as it is", device.name),
            });
        }
        // An address is filled into a camera that had none. One that has one
        // keeps it: a list is no proof that it moved.
        if device.address.is_empty()
            && let Some(typed) = typed
        {
            edit("address", "".into(), typed.host.clone().into());
            input.address = Some(typed.host);
            input.monitor = Some(MonitorSpec {
                enabled: true,
                ..device.monitor.clone()
            });
            edit("monitor", json!(device.monitor), json!(input.monitor));
        }
        let fill = (!edits.is_empty()).then(|| Fill {
            device_id: id.to_string(),
            input,
            camera: next,
            edits,
        });
        (
            Joined {
                row: line,
                device_id: id.to_string(),
                name: device.name.clone(),
                place: String::new(),
                by,
                differs,
            },
            fill,
        )
    }

    /// A name out of what the row says, where the pattern of the settings
    /// finds everything it asks for.
    fn by_pattern(&self, row: &NewRow) -> Option<String> {
        pattern::fill(
            &self.pattern,
            &pattern::Parts {
                building: filled(&row.building).or_else(|| filled(&self.params.site)),
                looks_at: filled(&row.looks_at),
                number: row.number,
            },
        )
    }

    fn draft(
        &mut self,
        row: &NewRow,
        line: usize,
        remarks: &mut Vec<Remark>,
    ) -> Result<Draft, Wrong> {
        let mut camera = Camera::default();
        let kind = row.kind.unwrap_or_default();

        // The address, and what else stood in it.
        let mut host = String::new();
        let mut ports = Ports::default();
        let mut streams = Streams::default();
        let mut held_a_login = false;
        for (field, text) in [("stream", &row.stream), ("address", &row.address)] {
            let Some(text) = filled(text) else {
                continue;
            };
            let typed = address::typed(&text).map_err(|why| Wrong::of(field, why))?;
            if field == "stream" && typed.stream.is_none() {
                // `http://…/video.cgi` is a stream too; what it is not is the
                // address of its page.
                let cleaned = address::without_login(&text);
                address::check_stream(&cleaned.address).map_err(|why| Wrong::of(field, why))?;
                streams.main = Some(cleaned.address);
                ports.http = typed.http;
            }
            held_a_login |= typed.held_a_login;
            host = typed.host;
            ports.http = typed.http.or(ports.http);
            ports.https = typed.https.or(ports.https);
            ports.rtsp = typed.rtsp.or(ports.rtsp);
            streams.main = typed.stream.or(streams.main);
        }
        if held_a_login {
            remarks.push(Remark {
                row: line,
                field: "address",
                why: "a login stood in it and was left out. Put it into the vault if it is needed"
                    .into(),
            });
        }
        if row.through.is_some() && !host.is_empty() {
            remarks.push(Remark {
                row: line,
                field: "through",
                why: "it has an address of its own, so it is not reached through the recorder"
                    .into(),
            });
        }
        let through = row.through.clone().filter(|_| host.is_empty());

        // Its name.
        let maker = filled(&row.maker);
        let model = filled(&row.model);
        let serial = filled(&row.serial);
        let hardware = row.mac.as_deref().and_then(mac);
        let name = match row.name.trim() {
            "" => match (row.number, host.as_str()) {
                _ if let Some(name) = self.by_pattern(row) => name,
                (Some(number), _) => format!("{} {number}", crate::say::one::kind_name(kind)),
                (None, "") => {
                    return Err(Wrong::of(
                        "name",
                        "neither a name nor an address nor a number",
                    ));
                }
                (None, host) => host.to_string(),
            },
            name => name.to_string(),
        };
        save::check_name("", &name).map_err(|err| Wrong::of("name", err.message))?;

        // Who else has it.
        if !host.is_empty() {
            let key = format!("{host}:{}", ports.http.unwrap_or_default());
            if let Some(first) = self.twice("address", &key, line) {
                return Err(Wrong {
                    word: Refusal::Twice,
                    ..Wrong::of("address", format!("line {first} has the same address"))
                });
            }
            if let Some(id) = self.addresses.get(&(host.to_lowercase(), ports.http)) {
                let device = self.world.device(id).expect("it was found there");
                return Err(Wrong::here(
                    "address",
                    device,
                    format!(
                        "{host} is the address of {}. If that one was replaced, say so there",
                        device.name
                    ),
                ));
            }
        }
        if let Some(through) = &through {
            let key = format!("{}:{}", through.recorder, through.channel);
            if self.twice("through", &key, line).is_some() {
                return Err(Wrong {
                    word: Refusal::Twice,
                    ..Wrong::of("through", "this channel stands there twice")
                });
            }
            if let Some(other) = self
                .world
                .cameras()
                .find(|other| self.world.camera(&other.device.id).through.as_ref() == Some(through))
            {
                return Err(Wrong::here(
                    "through",
                    &other.device,
                    format!("this channel is {} already", other.device.name),
                ));
            }
        }
        let propose = || {
            let more = if host.is_empty() {
                row.number.map(|number| number.to_string())
            } else {
                Some(host.clone())
            }?;
            let other = format!("{name} ({more})");
            (!self.names.contains_key(&other.to_lowercase())).then_some(other)
        };
        if let Some(id) = self.names.get(&name.to_lowercase()) {
            let device = self.world.device(id).expect("it was found there");
            return Err(Wrong {
                propose: propose(),
                ..Wrong::here(
                    "name",
                    device,
                    if Kind::of(device).is_some() {
                        format!("a camera called {} is here already", device.name)
                    } else {
                        format!(
                            "another device is called {}. If it is this camera, make it one on \
                             its page",
                            device.name
                        )
                    },
                )
            });
        }
        let proposed = propose();
        if let Some(first) = self.twice("name", &name, line) {
            return Err(Wrong {
                word: Refusal::Twice,
                propose: proposed,
                ..Wrong::of("name", format!("line {first} has the same name"))
            });
        }

        if let Some(number) = row.number {
            let holder = self
                .numbers
                .get(&number)
                .map(|id| self.called(id).to_string())
                .or_else(|| {
                    self.twice("number", &number.to_string(), line)
                        .map(|first| format!("the camera of line {first}"))
                });
            if !(1..=limits::NUMBER).contains(&number) {
                return Err(Wrong::of(
                    "number",
                    format!("a camera's number is 1 to {}", limits::NUMBER),
                ));
            }
            match holder {
                Some(holder) => remarks.push(Remark {
                    row: line,
                    field: "number",
                    why: format!("{number} is the number of {holder}; added without one"),
                }),
                None => camera.number = Some(number),
            }
        }

        camera.looks_at = filled(&row.looks_at);
        let label = Label {
            maker,
            model,
            serial,
            mac: hardware,
            how: self.params.how,
            by: self.by.clone(),
            at: self.at,
        };
        if label.maker.is_some()
            || label.model.is_some()
            || label.serial.is_some()
            || label.mac.is_some()
        {
            camera.label = Some(label);
        }
        if ports != Ports::default() {
            camera.ports = Some(ports.clone());
        }
        if streams != Streams::default() {
            camera.streams = Some(streams);
        }
        let mut notes = filled(&row.notes).unwrap_or_default();
        if let Some(cell) = filled(&row.hangs_on) {
            match hangs_on(self.world, &self.params.boxes, &cell) {
                Some((carrier, port)) => {
                    let port = port.or_else(|| filled(&row.port).map(|port| ifname::short(&port)));
                    camera.on_box = Some(on_box(
                        match carrier {
                            Carrier::Device(device) => device.id.clone(),
                            Carrier::New(new) => to_come(&new.name),
                        },
                        port,
                        self.params.how,
                        &self.by,
                        self.at,
                    ));
                }
                None => {
                    // What somebody wrote is not lost because it is not
                    // understood.
                    let said = match filled(&row.port) {
                        Some(port) => format!("{cell} {port}"),
                        None => cell.clone(),
                    };
                    if !notes.is_empty() {
                        notes.push('\n');
                    }
                    notes.push_str(&format!("Hangs on, by the list: {said}"));
                    remarks.push(Remark {
                        row: line,
                        field: "hangs_on",
                        why: format!("no device is called `{cell}`; it stands in the note"),
                    });
                }
            }
        }
        if let Some(through) = through {
            if self
                .world
                .device(&through.recorder)
                .and_then(Kind::of)
                .is_none_or(|kind| !matches!(kind, Kind::Recorder | Kind::Encoder))
            {
                return Err(Wrong::of(
                    "through",
                    "that is no recorder of this inventory",
                ));
            }
            camera.through = Some(through);
        }
        if let Some(looks_at) = &camera.looks_at
            && looks_at.chars().count() > limits::LINE
        {
            return Err(Wrong::of(
                "looks_at",
                format!("more than {} characters", limits::LINE),
            ));
        }
        if notes.chars().count() > limits::NOTE {
            return Err(Wrong::of(
                "notes",
                format!("more than {} characters", limits::NOTE),
            ));
        }

        let building = filled(&row.building).or_else(|| filled(&self.params.site));
        Ok(Draft {
            row: line,
            input: DeviceInput {
                name: Some(name),
                transport: Some(Transport::None),
                port: Some(ports.rtsp.map_or(KNOCK_AT, u32::from)),
                credential_id: filled(&row.credential_id)
                    .or_else(|| filled(&self.params.credential_id)),
                site: building,
                role: Some(kind.as_str().into()),
                tags: Some(row.tags.clone()),
                notes: Some(notes),
                monitor: Some(MonitorSpec {
                    enabled: !host.is_empty(),
                    ..MonitorSpec::default()
                }),
                address: Some(host),
                ..DeviceInput::default()
            },
            camera,
            login: row.login,
        })
    }
}

fn http(camera: &Camera) -> Option<u16> {
    camera.ports.as_ref().and_then(|ports| ports.http)
}

fn filled(text: &Option<String>) -> Option<String> {
    text.as_deref()
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(str::to_string)
}

/// The name of a switch nobody knows, and its port, from one cell:
/// `ATTIC-B port 3`, `ATTIC-B / 3`. Without a word or a sign between them
/// nobody can tell where a name ends, and then all of it is the name.
pub fn unknown_box(cell: &str) -> (String, Option<String>) {
    let cell = cell.trim();
    let lowered = cell.to_lowercase();
    for between in [" port ", " / ", ": ", " - ", ", "] {
        if let Some(at) = lowered.find(between)
            && cell.is_char_boundary(at)
            && lowered.len() == cell.len()
        {
            let (name, rest) = cell.split_at(at);
            let port = port_in(&rest[between.len()..]).flatten();
            return (name.trim().to_string(), port);
        }
    }
    // `SW-9 Gi1/0/7`: no name of a device ends in numbers between strokes.
    if let Some((name, last)) = cell.rsplit_once(char::is_whitespace) {
        let numbers = last.trim_start_matches(|c: char| c.is_ascii_alphabetic());
        if numbers.contains('/')
            && numbers
                .split('/')
                .all(|part| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit()))
        {
            return (name.trim().to_string(), Some(ifname::short(last)));
        }
    }
    (cell.to_string(), None)
}

/// What the search found, as rows.
async fn from_things(app: &App, things: &[String]) -> AppResult<Vec<NewRow>> {
    let mut rows = Vec::with_capacity(things.len());
    for reference in things {
        let answer = match app.rpc("identity.get", json!({"ref": reference})).await {
            Ok(answer) => answer,
            Err(err) if err.code == "unknown_method" => {
                return Err(AppError::unavailable(
                    "this build has no search for cameras. Type them, or paste a list",
                ));
            }
            Err(err) => return Err(err),
        };
        let thing = &answer["thing"];
        let text = |value: &Value| value.as_str().map(str::to_string);
        let said = |field: &str| text(&thing["identity"][field]["value"]);
        rows.push(NewRow {
            name: text(&thing["identity"]["label"]).unwrap_or_default(),
            kind: said("kind").as_deref().and_then(Kind::of_role),
            address: text(&thing["addresses"][0]["address"]),
            maker: said("brand").or_else(|| text(&thing["keys"]["maker"])),
            model: said("model"),
            serial: said("serial").or_else(|| text(&thing["keys"]["serial"])),
            mac: text(&thing["keys"]["macs"][0]),
            ..NewRow::default()
        });
    }
    Ok(rows)
}

fn from_channels(world: &World, channels: &[Channel]) -> Vec<NewRow> {
    channels
        .iter()
        .map(|one| NewRow {
            name: format!(
                "{} channel {}",
                world
                    .device(&one.recorder_id)
                    .map_or("Recorder", |device| device.name.as_str()),
                one.channel
            ),
            through: Some(Through {
                recorder: one.recorder_id.clone(),
                channel: one.channel,
            }),
            ..NewRow::default()
        })
        .collect()
}

async fn add(app: App, mut params: Params) -> AppResult<Value> {
    let world = World::load(&app)?;
    let mut rows = from_things(&app, &params.things).await?;
    rows.append(&mut from_channels(&world, &params.channels));
    rows.append(&mut params.rows);
    for (at, row) in rows.iter_mut().enumerate() {
        if row.row == 0 {
            row.row = at + 1;
        }
    }
    if rows.is_empty() && params.boxes.is_empty() {
        return Err(AppError::invalid("there is nothing to take in"));
    }
    let present = world.cameras().count();
    if present + rows.len() > limits::CAMERAS {
        return Err(AppError::invalid(format!(
            "one inventory holds {} cameras and recorders; {present} are here and {} would come",
            limits::CAMERAS,
            rows.len()
        )));
    }
    for id in rows
        .iter()
        .filter_map(|row| row.credential_id.as_deref())
        .chain(params.credential_id.as_deref())
        .filter(|id| !id.is_empty())
        .collect::<HashSet<_>>()
    {
        if app
            .store()
            .get::<Value>(nocturne_app::model::collections::CREDENTIALS, id)?
            .is_none()
        {
            return Err(AppError::invalid(
                "the chosen login is no longer in the vault",
            ));
        }
    }
    check_boxes(&world, &params.boxes)?;
    if params.dry_run {
        let mut planner = Planner::new(&world, &params, pattern::of(&app)?, who(&app), now_ms());
        let mut outcome = planner.plan(&rows).outcome;
        say_where(&app, &mut outcome).await?;
        return Ok(serde_json::to_value(outcome)?);
    }

    let logins = match &params.logins {
        Some(token) => import::take_logins(&app, token).ok_or_else(|| {
            AppError::not_found(
                "the passwords of this list (they wait ten minutes, and once); read it again",
            )
        })?,
        None => Vec::new(),
    };
    let title = match rows.len() {
        0 => format!(
            "Write down {}",
            crate::say::count(params.boxes.len(), "switch", "switches")
        ),
        1 => "Take in a camera".to_string(),
        many => format!("Take in {many} cameras"),
    };
    let spec = JobSpec::new("cameras.add", title).total(rows.len() as u64);
    let job = jobs::start(&app, spec, move |ctx| async move {
        let app = ctx.app().clone();
        let mut links = Vec::new();
        let mut outcome = take_in(&app, &ctx, &params, &rows, &logins, &mut links)?;
        // The passwords are in the vault or unwanted: gone either way.
        drop(logins);
        for (name, link) in links {
            match app.rpc("topology.manual.save", link).await {
                Ok(_) => {}
                Err(err) if err.code == "unknown_method" => ctx.warn(format!(
                    "{name}: this build has no map of the network, so what it hangs on is not kept"
                )),
                Err(err) => ctx.warn(format!("{name}: {}", err.message)),
            }
        }
        changed::tell(&app, &[], What::Where);
        say_where(&app, &mut outcome).await?;
        Ok(serde_json::to_value(outcome)?)
    });
    Ok(jobs::started(&job))
}

/// Beside every camera of the answer where it hangs, or why that is not known.
async fn say_where(app: &App, outcome: &mut Outcome) -> AppResult<()> {
    let world = World::load(app)?;
    let places = place::of_all(app, &world).await?;
    let line = |id: &str| {
        world
            .device(id)
            .and_then(Kind::of)
            .map(|_| places.get(id).shown.line)
            .unwrap_or_default()
    };
    for one in &mut outcome.joined {
        one.place = line(&one.device_id);
    }
    for one in &mut outcome.added {
        one.place = one.device_id.as_deref().map(line).unwrap_or_default();
    }
    for one in &mut outcome.refused {
        one.place = one.device_id.as_deref().map(line).unwrap_or_default();
    }
    Ok(())
}

fn check_boxes(world: &World, boxes: &[NewBox]) -> AppResult<()> {
    let mut met = HashSet::new();
    for one in boxes {
        let name = one.name.trim();
        if name.is_empty() {
            return Err(AppError::invalid("a switch needs a name"));
        }
        save::check_name("", name)?;
        if world.named(name).is_some() || !met.insert(name.to_lowercase()) {
            return Err(AppError::conflict(format!(
                "a device called `{name}` is here already"
            )));
        }
        if let Some(cell) = filled(&one.hangs_on)
            && hangs_on(world, &[], &cell).is_none()
        {
            return Err(AppError::invalid(format!(
                "no device is called `{cell}`, so `{name}` cannot hang on it"
            )));
        }
    }
    Ok(())
}

/// Make them. Everything of one press is one step.
fn take_in(
    app: &App,
    ctx: &jobs::JobCtx,
    params: &Params,
    rows: &[NewRow],
    logins: &[Login],
    links: &mut Vec<(String, Value)>,
) -> AppResult<Outcome> {
    let writing = app.state::<Writing>();
    let _one_at_a_time = writing.0.lock();
    let world = World::load(app)?;
    let at = now_ms();
    let by = who(app);
    let mut planner = Planner::new(&world, params, pattern::of(app)?, by.clone(), at);
    let Plan {
        drafts,
        fills,
        outcome,
    } = planner.plan(rows);
    let mut before = Before {
        at: now_ms(),
        devices: fills
            .iter()
            .filter_map(|fill| world.device(&fill.device_id).cloned())
            .collect(),
        makes: drafts
            .iter()
            .filter_map(|draft| draft.input.name.clone())
            .chain(params.boxes.iter().map(|one| one.name.trim().to_string()))
            .collect(),
        logins: Vec::new(),
    };
    let work = Work {
        world: &world,
        planner: &planner,
        params,
        logins,
        step: new_id(),
        at,
        by,
    };
    db::begin(app, &work.step, &before)?;
    let plan = Plan {
        drafts,
        fills,
        outcome,
    };
    let made = work.make(app, ctx, plan, links, &mut before);
    // A list that gave nothing has no step either, and a password that was put
    // into the vault for it belongs to nobody.
    if made.as_ref().map_or(true, |outcome| outcome.step.is_none()) {
        whole::give_up(app, &work.step, &before);
    }
    made
}

/// One press, planned and about to be carried out.
struct Work<'a> {
    world: &'a World,
    planner: &'a Planner<'a>,
    params: &'a Params,
    logins: &'a [Login],
    step: String,
    at: i64,
    by: String,
}

impl Work<'_> {
    fn make(
        &self,
        app: &App,
        ctx: &jobs::JobCtx,
        plan: Plan,
        links: &mut Vec<(String, Value)>,
        before: &mut Before,
    ) -> AppResult<Outcome> {
        let Work {
            world,
            planner,
            params,
            logins,
            at,
            ..
        } = *self;
        let Plan {
            drafts,
            fills,
            mut outcome,
        } = plan;
        // Before anything else is written: a locked vault refuses, and then nothing
        // has happened yet. Only those a camera is taken in with: a row that was
        // refused, or whose camera is here, leaves no password behind.
        let mut vault: HashMap<usize, String> = HashMap::new();
        for at in drafts.iter().filter_map(|draft| draft.login) {
            let Some(login) = logins.get(at).filter(|_| !vault.contains_key(&at)) else {
                continue;
            };
            let name = free_name(app, "Cameras out of a list")?;
            before.logins.push(name.clone());
            db::begin(app, &self.step, before)?;
            let entry = credentials::create(
                app,
                credentials::CredentialInput {
                    // Without the user name: a name is written into the history of
                    // what was done, and the vault shows the user beside it.
                    name: Some(name),
                    username: Some(login.user.clone()),
                    password: Some(login.password.to_string()),
                    notes: Some("Out of a list of cameras".into()),
                    ..credentials::CredentialInput::default()
                },
            )?;
            vault.insert(at, entry.id);
        }
        outcome.logins = vault.len();
        outcome.added.clear();

        let mut added: Vec<Added> = Vec::new();
        let mut boxes: HashMap<String, String> = HashMap::new();
        for one in &params.boxes {
            let made = inventory::create(
                app,
                DeviceInput {
                    name: Some(one.name.trim().to_string()),
                    address: Some(String::new()),
                    transport: Some(Transport::None),
                    role: Some("switch".into()),
                    site: filled(&one.building),
                    ..DeviceInput::default()
                },
            );
            // Those before it are there already, and the step that takes them back
            // has to be written all the same.
            let device = match made {
                Ok(row) => row.device,
                Err(err) => {
                    ctx.warn(format!("{}: {}", one.name.trim(), err.message));
                    continue;
                }
            };
            if let Some(cell) = filled(&one.hangs_on)
                && let Some((Carrier::Device(above), port)) = hangs_on(&world, &[], &cell)
            {
                let port = port.or_else(|| filled(&one.port));
                links.push((
                    device.name.clone(),
                    json!({
                        "a": {"device": device.id},
                        "b": {"device": above.id, "interface": port},
                    }),
                ));
            }
            boxes.insert(to_come(&one.name), device.id.clone());
            added.push(Added {
                device_id: device.id,
                at: device.updated_at,
            });
        }
        // A box that was to come is there now.
        let settle = |camera: &mut Camera| {
            if let Some(on) = &mut camera.on_box
                && on.device.starts_with(TO_COME)
            {
                match boxes.get(&on.device) {
                    Some(id) => on.device.clone_from(id),
                    None => camera.on_box = None,
                }
            }
        };

        let mut kept: Vec<Kept> = Vec::new();
        for draft in drafts {
            if ctx.is_cancelled() {
                break;
            }
            let mut input = draft.input;
            if let Some(id) = draft.login.and_then(|login| vault.get(&login)) {
                input.credential_id = Some(id.clone());
            }
            let name = input.name.clone().unwrap_or_default();
            match inventory::create(app, input) {
                Ok(row) => {
                    let mut camera = draft.camera;
                    settle(&mut camera);
                    camera.device_id = row.device.id.clone();
                    camera.rev = at;
                    kept.push(Kept {
                        camera,
                        device_at: row.device.updated_at,
                    });
                    outcome.added.push(New {
                        row: draft.row,
                        name: row.device.name.clone(),
                        device_id: Some(row.device.id.clone()),
                        place: String::new(),
                    });
                    added.push(Added {
                        device_id: row.device.id,
                        at: row.device.updated_at,
                    });
                }
                Err(err) => outcome.refused.push(Refused {
                    row: draft.row,
                    name,
                    field: None,
                    word: Refusal::Wrong,
                    why: err.message,
                    device_id: None,
                    place: String::new(),
                    propose: None,
                }),
            }
            ctx.advance("");
        }
        let mut edits = Vec::new();
        for mut fill in fills {
            settle(&mut fill.camera);
            for edit in &mut fill.edits {
                if edit.field == "on_box" {
                    edit.after = json!(fill.camera.on_box);
                }
            }
            let device_at = if fill.input == DeviceInput::default() {
                world.kept(&fill.device_id).device_at
            } else {
                match inventory::update(app, &fill.device_id, fill.input) {
                    Ok(row) => row.device.updated_at,
                    // Those before it are in the inventory already: the step that
                    // takes them back has to be written all the same.
                    Err(err) => {
                        ctx.warn(format!(
                            "{}: {}",
                            planner.called(&fill.device_id),
                            err.message
                        ));
                        continue;
                    }
                }
            };
            fill.camera.rev = at.max(world.camera(&fill.device_id).rev + 1);
            edits.append(&mut fill.edits);
            kept.push(Kept {
                camera: fill.camera,
                device_at,
            });
        }

        if !added.is_empty() || !edits.is_empty() {
            let step = Step {
                id: self.step.clone(),
                at,
                who: self.by.clone(),
                title: title_of(&outcome, params.boxes.len()),
                added,
                logins: vault.into_values().collect(),
                ..Step::default()
            };
            db::commit(app, &step, &edits, &kept)?;
            let ids: Vec<String> = step
                .added
                .iter()
                .map(|added| added.device_id.clone())
                .collect();
            save::audit(
                app,
                "cameras.add",
                &step,
                &ids,
                json!({
                    "how": params.how,
                    "joined": outcome.joined.len(),
                    "refused": outcome.refused.len(),
                    "logins": outcome.logins,
                }),
            );
            let all: Vec<String> = kept
                .iter()
                .map(|one| one.camera.device_id.clone())
                .collect();
            changed::tell(app, &all, What::Record);
            outcome.step = Some(step.id);
        }
        Ok(outcome)
    }
}

/// An entry of the vault with this name, or the next that is free.
fn free_name(app: &App, name: &str) -> AppResult<String> {
    let taken: HashSet<String> = credentials::list(app)?
        .into_iter()
        .map(|entry| entry.name.to_lowercase())
        .collect();
    Ok(std::iter::once(name.to_string())
        .chain((2..).map(|n| format!("{name} {n}")))
        .find(|name| !taken.contains(&name.to_lowercase()))
        .expect("the numbers do not end"))
}

fn title_of(outcome: &Outcome, boxes: usize) -> String {
    let mut parts = Vec::new();
    if !outcome.added.is_empty() {
        parts.push(crate::say::count(outcome.added.len(), "camera", "cameras"));
    }
    if boxes > 0 {
        parts.push(crate::say::count(boxes, "switch", "switches"));
    }
    if parts.is_empty() {
        return format!(
            "Filled in what was missing on {}",
            crate::say::count(outcome.joined.len(), "camera", "cameras")
        );
    }
    format!("Took in {}", crate::say::listed(&parts))
}

pub fn init(builder: &mut AppBuilder) {
    pattern::init(builder);
    builder
        .router
        .add("cameras.add", |app: App, params: Params| async move {
            add(app, params).await
        });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_that_goes_on_is_the_name_of_another_switch() {
        for (cell, rest) in [
            ("SW-B2", Some("")),
            ("sw-b2 port 7", Some(" port 7")),
            ("SW-B2: 7", Some(": 7")),
            ("SW-B2.campus.example Gi1/0/7", Some(" Gi1/0/7")),
            ("SW-B2-EAST", None),
            ("SW-B2_7", None),
            ("SW-B21", None),
            ("SW-B", None),
        ] {
            assert_eq!(after_name(cell, "SW-B2"), rest, "{cell}");
        }
    }

    /// `İ` is longer when it is lowered, and a spreadsheet may hold any text.
    #[test]
    fn a_letter_that_grows_when_lowered_breaks_no_port() {
        assert!(port_in("port İİİİİİİİ").is_some());
    }

    #[test]
    fn a_port_is_read_out_of_the_cell_of_its_switch() {
        for (text, port) in [
            (" port 7", Some("7")),
            (" Gi1/0/7", Some("Gi1/0/7")),
            (" GigabitEthernet1/0/7", Some("Gi1/0/7")),
            (" / 7", Some("7")),
            (": 7", Some("7")),
            (" (7)", Some("7")),
            ("", None),
            (" port", None),
            (" port uplink east", None),
            (" ether5", Some("ether5")),
            (" GigabitEthernet 1/0/7", Some("Gi1/0/7")),
            (" / wan", Some("wan")),
        ] {
            assert_eq!(port_in(text).flatten().as_deref(), port, "{text:?}");
        }
        // No port at all: the name of the device went on.
        for text in [" east", " east port 3", " (east wing)"] {
            assert_eq!(port_in(text), None, "{text:?}");
        }
        assert_eq!(
            unknown_box("ATTIC-B port 3"),
            ("ATTIC-B".into(), Some("3".into()))
        );
        assert_eq!(unknown_box("Attic east"), ("Attic east".into(), None));
        assert_eq!(
            unknown_box("SW-9 Gi1/0/7"),
            ("SW-9".into(), Some("Gi1/0/7".into()))
        );
        assert_eq!(unknown_box("SW-9 24p"), ("SW-9 24p".into(), None));
    }
}
