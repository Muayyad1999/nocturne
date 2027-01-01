//! What a person writes: one cell or forty, as one step that can be taken
//! back.
//!
//! Two people may have the same list open. An edit says which state of the
//! camera it was made in (`rev`); a field somebody else wrote since then is
//! not overwritten but comes back as a conflict, with what stands there now
//! and who wrote it. Every other field of the same press is saved.

pub mod whole;

use std::collections::{BTreeMap, HashMap, HashSet};

use nocturne_app::error::{AppError, AppResult};
use nocturne_app::inventory::{self, DeviceInput};
use nocturne_app::model::{Device, MonitorSpec};
use nocturne_app::util::{new_id, now_ms};
use nocturne_app::{App, AppBuilder, credentials};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use self::whole::Before;
use crate::changed::{self, What};
use crate::db::{self, Edit, Kept, Step, World, Writing};
use crate::model::{DEVICE_FIELDS, Kind, Ports, RECORD_FIELDS, address, limits, refused, who};

/// Cameras in one step: more than one inventory holds is a mistake.
const MOST: usize = limits::CAMERAS;
/// Names in the audit entry of one step.
const AUDITED: usize = 200;

#[derive(Debug, Deserialize)]
pub struct Write {
    pub device_id: String,
    /// The `rev` of the row this was typed into.
    #[serde(default)]
    pub rev: i64,
    pub set: Map<String, Value>,
}

#[derive(Debug, Deserialize)]
pub struct Params {
    pub rows: Vec<Write>,
    /// What the step is called in the history; made from its fields if absent.
    #[serde(default)]
    pub title: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Conflict {
    pub device_id: String,
    pub field: String,
    /// What stands there now.
    pub now: Value,
    /// Who wrote it, as far as that is known.
    pub by: String,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Rev {
    pub device_id: String,
    pub rev: i64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Saved {
    /// What *Undo* takes; none where nothing was different.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub step: Option<String>,
    pub rows: Vec<Rev>,
    pub conflicts: Vec<Conflict>,
    /// Cameras whose typed address held a login. It was not kept.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub login_left_out: Vec<String>,
    /// Devices a taken-back step had added, and which are gone again.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub removed: Vec<String>,
    /// Devices it had added that somebody has worked on since. They stay.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub kept: Vec<String>,
    /// Entries of the vault the step had made and that stay there, by name:
    /// something else uses them, or somebody has changed them since.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub logins_kept: Vec<String>,
}

/// What a field holds at this moment.
pub fn field_now(device: &Device, kept: &Kept, field: &str) -> AppResult<Value> {
    Ok(match field {
        "name" => device.name.clone().into(),
        "address" => device.address.clone().into(),
        "port" => device.port.into(),
        "notes" => device.notes.clone().into(),
        "tags" => json!(device.tags),
        // Of a device that is none yet, what it was: *Undo* gives it back.
        "kind" => match Kind::of(device) {
            Some(kind) => json!(kind),
            None => device.role.clone().into(),
        },
        "monitor" => json!(device.monitor),
        _ => serde_json::to_value(&kept.camera)?
            .get(field)
            .cloned()
            .unwrap_or(Value::Null),
    })
}

fn device_input(device_id: &str, field: &str, value: &Value, mode: Mode) -> AppResult<DeviceInput> {
    let text = || -> AppResult<String> {
        match value {
            Value::Null => Ok(String::new()),
            Value::String(text) => Ok(text.trim().to_string()),
            _ => Err(refused(device_id, field, format!("`{field}` is a text"))),
        }
    };
    let mut input = DeviceInput::default();
    match field {
        "name" => {
            let name = text()?;
            if name.is_empty() {
                return Err(refused(device_id, field, "a camera needs a name"));
            }
            check_name(device_id, &name)?;
            input.name = Some(name);
        }
        "address" => input.address = Some(text()?),
        "notes" => {
            let notes = text()?;
            if notes.chars().count() > limits::NOTE {
                return Err(refused(
                    device_id,
                    field,
                    format!(
                        "the note has {} characters; {} fit",
                        notes.chars().count(),
                        limits::NOTE
                    ),
                ));
            }
            input.notes = Some(notes);
        }
        "tags" => {
            input.tags = Some(if value.is_null() {
                Vec::new()
            } else {
                serde_json::from_value(value.clone())
                    .map_err(|_| refused(device_id, field, "tags are a list of words"))?
            });
        }
        "port" => {
            let port = match value {
                Value::Null => 0,
                _ => value
                    .as_u64()
                    .filter(|port| (1..=65_535).contains(port))
                    .ok_or_else(|| refused(device_id, field, "a port is 1 to 65535"))?,
            };
            input.port = Some(port as u32);
        }
        "kind" if mode == Mode::PutBack => input.role = Some(text()?),
        "kind" => {
            let kind: Kind = serde_json::from_value(value.clone()).map_err(|_| {
                refused(
                    device_id,
                    field,
                    "it is a camera, a recorder, an encoder or an intercom",
                )
            })?;
            input.role = Some(kind.as_str().into());
        }
        "monitor" => input.monitor = serde_json::from_value(value.clone())?,
        _ => {}
    }
    Ok(input)
}

pub fn check_name(device_id: &str, name: &str) -> AppResult<()> {
    let length = name.chars().count();
    if length > limits::NAME {
        return Err(refused(
            device_id,
            "name",
            format!("the name has {length} characters; {} fit", limits::NAME),
        ));
    }
    if name.chars().any(char::is_control) {
        return Err(refused(
            device_id,
            "name",
            "the name holds a line break or another sign that cannot be seen",
        ));
    }
    Ok(())
}

fn merge(into: &mut DeviceInput, from: DeviceInput) {
    macro_rules! take {
        ($($field:ident),*) => { $(if from.$field.is_some() { into.$field = from.$field; })* };
    }
    take!(name, address, port, notes, tags, role, monitor);
}

/// An address as it was typed, taken apart: the host stays the address, a
/// port goes to the ports, a whole stream address to the streams, and a login
/// nowhere.
fn take_apart(row: &mut Write, kept: &Kept) -> AppResult<bool> {
    let Some(Value::String(text)) = row.set.get("address") else {
        return Ok(false);
    };
    if text.trim().is_empty() {
        return Ok(false);
    }
    let typed = address::typed(text).map_err(|why| refused(&row.device_id, "address", why))?;
    row.set.insert("address".into(), typed.host.into());
    if (typed.http.is_some() || typed.https.is_some() || typed.rtsp.is_some())
        && !row.set.contains_key("ports")
    {
        let mut ports = kept.camera.ports.clone().unwrap_or_default();
        ports = Ports {
            http: typed.http.or(ports.http),
            https: typed.https.or(ports.https),
            rtsp: typed.rtsp.or(ports.rtsp),
            onvif: ports.onvif,
        };
        row.set.insert("ports".into(), serde_json::to_value(ports)?);
    }
    if let Some(stream) = typed.stream
        && !row.set.contains_key("streams")
    {
        let mut streams = kept.camera.streams.clone().unwrap_or_default();
        streams.main = Some(stream);
        row.set
            .insert("streams".into(), serde_json::to_value(streams)?);
    }
    Ok(typed.held_a_login)
}

/// One device on its way from what it is to what it shall be.
struct Draft {
    before: Kept,
    after: Kept,
    device: Device,
    input: DeviceInput,
    edits: Vec<Edit>,
}

/// What undoing puts back may be older than today's rules; it is put back as
/// it was, and not as somebody new might write it.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Typed,
    PutBack,
}

/// Write rows as one step. Refused as a whole where one of them cannot be.
pub fn write(
    app: &App,
    rows: Vec<Write>,
    title: Option<String>,
    undoes: Option<String>,
    mode: Mode,
) -> AppResult<Saved> {
    if rows.len() > MOST {
        return Err(AppError::invalid(format!(
            "{} cameras in one step; {MOST} at most",
            rows.len()
        )));
    }
    let writing = app.state::<Writing>();
    let _one_at_a_time = writing.0.lock();
    let world = World::load(app)?;
    if let Some(undoes) = &undoes
        && db::step(app, undoes)?.is_some_and(|step| step.undone.is_some())
    {
        return Err(taken_back());
    }
    let by = who(app);
    let newest = rows
        .iter()
        .map(|row| world.camera(&row.device_id).rev)
        .max()
        .unwrap_or_default();
    // Later than everything it follows, also where two presses fall into the
    // same millisecond or the clock was put back.
    let at = now_ms().max(newest + 1);

    let mut saved = Saved::default();
    let mut drafts: Vec<Draft> = Vec::with_capacity(rows.len());
    let mut met = HashSet::new();
    for mut row in rows {
        if !met.insert(row.device_id.clone()) {
            return Err(refused(
                &row.device_id,
                "device_id",
                "the same camera stands in this step twice",
            ));
        }
        let device = inventory::get(app, &row.device_id)?;
        if Kind::of(&device).is_none() && !row.set.contains_key("kind") {
            return Err(refused(
                &row.device_id,
                "kind",
                format!(
                    "`{}` is not a camera. Say first that it is one",
                    device.name
                ),
            ));
        }
        let before = world.kept(&row.device_id);
        // Whether it is asked follows from the address written in this row.
        let mut with_address = false;
        if mode == Mode::Typed {
            if let Some(field) = row.set.keys().find(|field| {
                !RECORD_FIELDS.contains(&field.as_str()) && !DEVICE_FIELDS.contains(&field.as_str())
            }) {
                return Err(refused(
                    &row.device_id,
                    field,
                    match field.as_str() {
                        "site" | "building" => {
                            "the building comes from the switch it hangs on; write it there".into()
                        }
                        _ => format!("`{field}` cannot be written here"),
                    },
                ));
            }
            if take_apart(&mut row, &before)? {
                saved.login_left_out.push(row.device_id.clone());
            }
            // What was not asked because it had no address is asked once it has
            // one. Without one nothing is asked, and the inventory switches it
            // off: that is written down here, or *Undo* could not switch it on.
            let address = match row.set.get("address") {
                Some(Value::String(address)) => Some(address.trim().is_empty()),
                Some(Value::Null) => Some(true),
                _ => None,
            };
            let watched = match address {
                Some(true) if device.monitor.enabled => Some(false),
                Some(false) if device.address.is_empty() && !device.monitor.enabled => Some(true),
                _ => None,
            };
            if let Some(enabled) = watched
                && !row.set.contains_key("monitor")
            {
                with_address = true;
                row.set.insert(
                    "monitor".into(),
                    json!(MonitorSpec {
                        enabled,
                        ..device.monitor.clone()
                    }),
                );
            }
        }
        let elsewhere = device.updated_at > row.rev && device.updated_at != before.device_at;
        let mut draft = Draft {
            after: before.clone(),
            before,
            device,
            input: DeviceInput::default(),
            edits: Vec::new(),
        };
        for (field, value) in &row.set {
            let now = field_now(&draft.device, &draft.before, field)?;
            let of_device = DEVICE_FIELDS.contains(&field.as_str()) || field == "monitor";
            let wanted = if of_device {
                let input = device_input(&row.device_id, field, value, mode)?;
                let wanted = after_input(&draft.device, &input, field, value);
                merge(&mut draft.input, input);
                wanted
            } else if mode == Mode::PutBack {
                // With who wrote it and when, which `with_field` would stamp
                // anew.
                draft.after.camera = put_back(&draft.after.camera, field, value)?;
                value.clone()
            } else {
                let (camera, cleaned) = draft.after.camera.with_field(field, value, &by, at)?;
                if cleaned.iter().any(|cleaned| cleaned.held_a_login)
                    && !saved.login_left_out.contains(&row.device_id)
                {
                    saved.login_left_out.push(row.device_id.clone());
                }
                let next = Kept {
                    camera,
                    device_at: draft.after.device_at,
                };
                let wanted = field_now(&draft.device, &next, field)?;
                draft.after = next;
                wanted
            };
            if same(&wanted, &now) {
                undo_draft(&mut draft, field)?;
                continue;
            }
            let other = db::edited_since(app, &row.device_id, field, row.rev)?
                .map(|edit| edit.who)
                .or_else(|| (of_device && elsewhere).then(|| "Somebody in Devices".to_string()));
            if let Some(other) = other
                && mode == Mode::Typed
                && field != "monitor"
            {
                undo_draft(&mut draft, field)?;
                saved.conflicts.push(Conflict {
                    device_id: row.device_id.clone(),
                    field: field.clone(),
                    now,
                    by: other,
                });
                continue;
            }
            draft.edits.push(Edit {
                device_id: row.device_id.clone(),
                field: field.clone(),
                before: now,
                after: wanted,
                at,
                who: by.clone(),
            });
        }
        let refused = |conflict: &Conflict| {
            conflict.device_id == row.device_id && conflict.field == "address"
        };
        if with_address && saved.conflicts.iter().any(refused) {
            draft.edits.retain(|edit| edit.field != "monitor");
            undo_draft(&mut draft, "monitor")?;
        }
        drafts.push(draft);
    }
    check_references(&world, &drafts)?;
    check_numbers(&world, &drafts)?;
    let names = order_of_names(&world, &drafts)?;

    let changed: Vec<&Draft> = drafts
        .iter()
        .filter(|draft| !draft.edits.is_empty())
        .collect();
    if changed.is_empty() && undoes.is_none() {
        saved.rows = revs(
            &World::load(app)?,
            drafts.iter().map(|draft| &draft.device.id),
        );
        return Ok(saved);
    }
    let step = Step {
        id: new_id(),
        at,
        who: by,
        title: title
            .map(|title| title.trim().chars().take(200).collect::<String>())
            .filter(|title| !title.is_empty())
            .unwrap_or_else(|| title_of(&changed)),
        undoes,
        ..Step::default()
    };

    let mut kept: Vec<Kept> = Vec::new();
    for draft in &changed {
        let mut after = draft.after.clone();
        after.camera.device_id = draft.device.id.clone();
        after.camera.rev = at;
        kept.push(after);
    }
    let edits: Vec<Edit> = changed
        .iter()
        .flat_map(|draft| draft.edits.iter().cloned())
        .collect();
    // The inventory writes device by device and may refuse the tenth (a vault
    // entry that is gone, an address a device cannot be without). Then the
    // nine before it are put back: a step is done whole or not at all.
    let before = Before {
        at,
        devices: changed.iter().map(|draft| draft.device.clone()).collect(),
        ..Before::default()
    };
    db::begin(app, &step.id, &before)?;
    let written = write_devices(app, &changed, names, &mut kept)
        .and_then(|()| db::commit(app, &step, &edits, &kept));
    if let Err(err) = written {
        whole::give_up(app, &step.id, &before);
        return Err(err);
    }

    let ids: Vec<String> = changed
        .iter()
        .map(|draft| draft.device.id.clone())
        .collect();
    audit(
        app,
        if step.undoes.is_some() {
            "cameras.undo"
        } else {
            "cameras.save"
        },
        &step,
        &ids,
        json!({"fields": fields_of(&edits)}),
    );
    changed::tell(app, &ids, What::Record);
    if edits.iter().any(|edit| {
        ["on_box", "direct", "through", "label", "address"].contains(&edit.field.as_str())
    }) {
        changed::tell(app, &ids, What::Where);
    }
    saved.rows = revs(
        &World::load(app)?,
        drafts.iter().map(|draft| &draft.device.id),
    );
    saved.step = Some(step.id);
    Ok(saved)
}

fn write_devices(
    app: &App,
    changed: &[&Draft],
    names: Vec<(String, String)>,
    kept: &mut [Kept],
) -> AppResult<()> {
    let update = |draft: &Draft, input: DeviceInput| {
        inventory::update(app, &draft.device.id, input).map_err(|err| {
            let details = json!({"device_id": draft.device.id});
            AppError::new(err.code, format!("{}: {}", draft.device.name, err.message))
                .with_details(details)
        })
    };
    for (device_id, name) in names {
        let draft = changed
            .iter()
            .find(|draft| draft.device.id == device_id)
            .expect("only these are given names");
        let input = DeviceInput {
            name: Some(name),
            ..DeviceInput::default()
        };
        update(draft, input)?;
    }
    for (draft, kept) in changed.iter().zip(kept) {
        let input = DeviceInput {
            name: None,
            ..draft.input.clone()
        };
        if input != DeviceInput::default() {
            update(draft, input)?;
        }
        kept.device_at = inventory::get(app, &draft.device.id)?.updated_at;
    }
    Ok(())
}

/// A record with a field as it once stood there.
fn put_back(
    camera: &crate::model::Camera,
    field: &str,
    value: &Value,
) -> AppResult<crate::model::Camera> {
    let mut body = serde_json::to_value(camera)?;
    if let Value::Object(body) = &mut body {
        if value.is_null() {
            body.remove(field);
        } else {
            body.insert(field.to_string(), value.clone());
        }
    }
    Ok(serde_json::from_value(body)?)
}

/// Take one field out of a draft again, because it is not to be written.
fn undo_draft(draft: &mut Draft, field: &str) -> AppResult<()> {
    match field {
        "name" => draft.input.name = None,
        "address" => draft.input.address = None,
        "port" => draft.input.port = None,
        "notes" => draft.input.notes = None,
        "tags" => draft.input.tags = None,
        "kind" => draft.input.role = None,
        "monitor" => draft.input.monitor = None,
        _ => {
            let was = field_now(&draft.device, &draft.before, field)?;
            draft.after.camera = put_back(&draft.after.camera, field, &was)?;
            if field == "state" {
                draft.after.camera.state_at = draft.before.camera.state_at;
            }
        }
    }
    Ok(())
}

/// What the device will hold, in the form [`field_now`] reads.
fn after_input(device: &Device, input: &DeviceInput, field: &str, value: &Value) -> Value {
    match field {
        "name" => json!(input.name),
        "address" => json!(input.address),
        "notes" => json!(input.notes),
        "tags" => {
            // As the inventory cleans them.
            let mut tags: Vec<String> = Vec::new();
            for tag in input.tags.iter().flatten() {
                let tag = tag.trim().trim_start_matches('#').to_string();
                if !tag.is_empty() && !tags.iter().any(|known| known.eq_ignore_ascii_case(&tag)) {
                    tags.push(tag);
                }
            }
            json!(tags)
        }
        "port" => json!(input.port.filter(|port| *port != 0)),
        "kind" => json!(input.role),
        "monitor" => json!(input.monitor.as_ref().unwrap_or(&device.monitor)),
        _ => value.clone(),
    }
}

/// The same thing written again, whoever and whenever: no edit.
fn same(a: &Value, b: &Value) -> bool {
    fn without_stamp(value: &Value) -> Value {
        match value {
            Value::Object(map) if map.contains_key("by") && map.contains_key("at") => {
                Value::Object(
                    map.iter()
                        .filter(|(key, _)| !["by", "at"].contains(&key.as_str()))
                        .map(|(key, value)| (key.clone(), value.clone()))
                        .collect(),
                )
            }
            _ => value.clone(),
        }
    }
    let empty = |value: &Value| match value {
        Value::Null => true,
        Value::Array(list) => list.is_empty(),
        _ => false,
    };
    (empty(a) && empty(b)) || without_stamp(a) == without_stamp(b)
}

/// The devices a record points to are there, and are what it says.
fn check_references(world: &World, drafts: &[Draft]) -> AppResult<()> {
    for draft in drafts {
        let id = &draft.device.id;
        for edit in &draft.edits {
            match edit.field.as_str() {
                "on_box" => {
                    if let Some(on) = &draft.after.camera.on_box {
                        let Some(device) = world.device(&on.device) else {
                            return Err(refused(id, "on_box", "that box is not in the inventory"));
                        };
                        if Kind::of(device).is_some_and(|kind| kind != Kind::Recorder) {
                            return Err(refused(
                                id,
                                "on_box",
                                format!("`{}` is a camera, not a switch", device.name),
                            ));
                        }
                    }
                }
                "direct" => {
                    if let Some(direct) = &draft.after.camera.direct
                        && world
                            .device(&direct.switch)
                            .is_none_or(|device| Kind::of(device).is_some())
                    {
                        return Err(refused(id, "direct", "that is no switch of this inventory"));
                    }
                }
                "through" => {
                    if let Some(through) = &draft.after.camera.through
                        && world
                            .device(&through.recorder)
                            .and_then(Kind::of)
                            .is_none_or(|kind| !matches!(kind, Kind::Recorder | Kind::Encoder))
                    {
                        return Err(refused(
                            id,
                            "through",
                            "that is no recorder of this inventory",
                        ));
                    }
                }
                _ => {}
            }
        }
    }
    Ok(())
}

/// A number belongs to one camera. Counted when all rows of the step are in
/// place, so that two cameras can change theirs with each other.
fn check_numbers(world: &World, drafts: &[Draft]) -> AppResult<()> {
    let touched: HashMap<&str, Option<u32>> = drafts
        .iter()
        .map(|draft| (draft.device.id.as_str(), draft.after.camera.number))
        .collect();
    let mut held: BTreeMap<u32, &str> = BTreeMap::new();
    for row in world.cameras() {
        let id = row.device.id.as_str();
        if let Some(number) = match touched.get(id) {
            Some(_) => None,
            None => world.camera(id).number,
        } {
            held.insert(number, id);
        }
    }
    for draft in drafts {
        let Some(number) = draft.after.camera.number else {
            continue;
        };
        if let Some(other) = held.insert(number, &draft.device.id)
            && draft.edits.iter().any(|edit| edit.field == "number")
        {
            return Err(AppError::conflict(format!(
                "number {number} is already that of `{}`",
                world
                    .device(other)
                    .map_or("another camera", |device| device.name.as_str())
            ))
            .with_details(
                json!({"device_id": draft.device.id, "field": "number", "held_by": other}),
            ));
        }
    }
    Ok(())
}

/// In which order names are given, so that no moment has two devices of one
/// name. Two that change theirs with each other need a third one in between.
fn order_of_names(world: &World, drafts: &[Draft]) -> AppResult<Vec<(String, String)>> {
    let mut held: HashMap<String, String> = world
        .rows
        .iter()
        .map(|row| (row.device.name.to_lowercase(), row.device.id.clone()))
        .collect();
    let mut wanted: Vec<(String, String, String)> = drafts
        .iter()
        .filter_map(|draft| {
            Some((
                draft.device.id.clone(),
                draft.device.name.clone(),
                draft.input.name.clone()?,
            ))
        })
        .collect();
    let mut targets: HashMap<String, String> = HashMap::new();
    for (id, _, name) in &wanted {
        if let Some(other) = targets.insert(name.to_lowercase(), id.clone()) {
            return Err(AppError::conflict(format!(
                "two cameras of this step would be called `{name}`"
            ))
            .with_details(json!({"device_id": id, "field": "name", "held_by": other})));
        }
    }
    let mut order = Vec::new();
    while !wanted.is_empty() {
        let free = wanted.iter().position(|(id, _, name)| {
            held.get(&name.to_lowercase())
                .is_none_or(|holder| holder == id)
        });
        let index = match free {
            Some(index) => index,
            None => {
                let (id, _, name) = &wanted[0];
                let holder = &held[&name.to_lowercase()];
                if !wanted.iter().any(|(other, _, _)| other == holder) {
                    return Err(AppError::conflict(format!(
                        "another device is already called `{name}`"
                    ))
                    .with_details(json!({"device_id": id, "field": "name", "held_by": holder})));
                }
                // Everybody waits for somebody: one steps aside.
                let aside = format!("{} ({})", wanted[0].1, new_id());
                let (id, was, _) = &wanted[0];
                held.remove(&was.to_lowercase());
                held.insert(aside.to_lowercase(), id.clone());
                order.push((id.clone(), aside.clone()));
                wanted[0].1 = aside;
                continue;
            }
        };
        let (id, was, name) = wanted.remove(index);
        held.remove(&was.to_lowercase());
        held.insert(name.to_lowercase(), id.clone());
        order.push((id, name));
    }
    Ok(order)
}

fn fields_of(edits: &[Edit]) -> Vec<&str> {
    let mut fields: Vec<&str> = edits.iter().map(|edit| edit.field.as_str()).collect();
    fields.sort_unstable();
    fields.dedup();
    fields
}

/// What a person reads in the history. It names fields, never a value: an
/// address somebody typed with a login was cleaned, a note was not.
fn title_of(changed: &[&Draft]) -> String {
    let edits: Vec<Edit> = changed
        .iter()
        .flat_map(|draft| draft.edits.iter().cloned())
        .collect();
    let fields: Vec<String> = fields_of(&edits)
        .into_iter()
        .filter(|field| *field != "monitor")
        .map(|field| field.replace('_', " "))
        .collect();
    let who = match changed {
        [one] => one.device.name.clone(),
        many => format!("{} cameras", many.len()),
    };
    format!("{who}: {} written", crate::say::listed(&fields))
}

pub(crate) fn audit(app: &App, action: &str, step: &Step, ids: &[String], detail: Value) {
    let mut detail = detail;
    detail["step"] = step.id.clone().into();
    detail["count"] = ids.len().into();
    detail["device_ids"] = json!(ids.iter().take(AUDITED).collect::<Vec<_>>());
    app.audit(
        action,
        match ids {
            [one] => Some(one.as_str()),
            _ => None,
        },
        step.title.clone(),
        detail,
    );
}

fn revs<'a>(world: &World, ids: impl Iterator<Item = &'a String>) -> Vec<Rev> {
    ids.map(|id| Rev {
        device_id: id.clone(),
        rev: world.rev(id),
    })
    .collect()
}

#[derive(Debug, Deserialize)]
struct UndoParams {
    step: String,
}

/// Take a step back: every field that still holds what the step wrote. What
/// somebody wrote since stays, and is named.
fn undo(app: &App, step: &str) -> AppResult<Saved> {
    let done = db::step(app, step)?.ok_or_else(|| AppError::not_found("this step"))?;
    if done.undone.is_some() {
        return Err(taken_back());
    }
    let mut rows: BTreeMap<String, Write> = BTreeMap::new();
    let mut conflicts = Vec::new();
    let world = World::load(app)?;
    let added: HashSet<&str> = done
        .added
        .iter()
        .map(|added| added.device_id.as_str())
        .collect();
    for edit in db::edits_of_step(app, step)? {
        if added.contains(edit.device_id.as_str()) {
            continue;
        }
        let Some(device) = world.device(&edit.device_id) else {
            continue;
        };
        let now = field_now(device, &world.kept(&edit.device_id), &edit.field)?;
        if same(&now, &edit.after) {
            rows.entry(edit.device_id.clone())
                .or_insert_with(|| Write {
                    device_id: edit.device_id.clone(),
                    rev: i64::MAX,
                    set: Map::new(),
                })
                .set
                .insert(edit.field, edit.before);
        } else {
            let by = db::edited_since(app, &edit.device_id, &edit.field, done.at)?
                .map_or_else(|| "Somebody in Devices".to_string(), |later| later.who);
            conflicts.push(Conflict {
                device_id: edit.device_id,
                field: edit.field,
                now,
                by,
            });
        }
    }

    // What was written goes back first, as one step that is done or is not.
    // Only then is anything deleted: the other way round, a refusal here would
    // leave the cameras gone and the rest of the step standing.
    let undoes = done.id.clone();
    let mut saved = write(
        app,
        rows.into_values().collect(),
        Some(format!("Taken back: {}", done.title)),
        Some(undoes),
        Mode::PutBack,
    )?;
    saved.conflicts.append(&mut conflicts);
    let gone = finish_undo(app, step)?;
    db::finished(app, step)?;
    Ok(Saved {
        removed: gone.removed,
        kept: gone.kept,
        logins_kept: gone.logins_kept,
        ..saved
    })
}

/// The second half of taking a step back: what it had added goes again. It is
/// done once more when the program was ended between the two halves.
fn finish_undo(app: &App, step: &str) -> AppResult<Saved> {
    let mut saved = Saved::default();
    let Some(done) = db::step(app, step)? else {
        return Ok(saved);
    };
    let added: HashSet<&str> = done
        .added
        .iter()
        .map(|added| added.device_id.as_str())
        .collect();
    // What the step added and nobody has touched since goes again.
    let world = World::load(app)?;
    for one in &done.added {
        match world.device(&one.device_id) {
            Some(device)
                if device.updated_at == one.at
                    && world.camera(&one.device_id).rev <= done.at
                    && !hung_on(&world, &one.device_id, &added) =>
            {
                saved.removed.push(one.device_id.clone());
            }
            Some(_) => saved.kept.push(one.device_id.clone()),
            None => {}
        }
    }
    if !saved.removed.is_empty()
        && let Err(err) = inventory::delete(app, &saved.removed)
    {
        // It refuses all of them or none.
        tracing::warn!(%err, "what a step had added stays");
        saved.kept.append(&mut saved.removed);
    }
    if !done.logins.is_empty() {
        saved.logins_kept = take_logins_out(app, &done)?;
    }
    Ok(saved)
}

/// The passwords of a list leave the vault with the cameras they came with.
/// Which of them stay is answered, by name: nobody else would ever look.
fn take_logins_out(app: &App, done: &Step) -> AppResult<Vec<String>> {
    let world = World::load(app)?;
    let mut stay = Vec::new();
    for entry in credentials::list(app)? {
        if !done.logins.contains(&entry.id) {
            continue;
        }
        let written = world.rows.iter().any(|row| {
            let logins = world.camera(&row.device.id).logins.as_ref();
            logins.is_some_and(|logins| {
                [&logins.changes, &logins.onvif].contains(&&Some(entry.id.clone()))
            })
        });
        // The vault refuses by itself where a device uses it.
        let went = !written
            && entry.updated_at == entry.created_at
            && credentials::delete(app, &entry.id).is_ok();
        if !went {
            stay.push(entry.name);
        }
    }
    Ok(stay)
}

fn taken_back() -> AppError {
    AppError::conflict("this step has been taken back already")
}

/// Whether something that stays hangs on this device: a camera written on the
/// box or behind the recorder, or whatever is signed in to through it.
fn hung_on(world: &World, device_id: &str, going: &HashSet<&str>) -> bool {
    world.rows.iter().any(|row| {
        !going.contains(row.device.id.as_str()) && {
            let camera = world.camera(&row.device.id);
            let box_of = camera.on_box.as_ref().map(|on| on.device.as_str());
            let recorder = camera.through.as_ref().map(|by| by.recorder.as_str());
            [row.device.jump_device_id.as_deref(), box_of, recorder].contains(&Some(device_id))
        }
    })
}

pub fn init(builder: &mut AppBuilder) {
    builder.on_start(|app| {
        if let Err(err) = whole::recover(app) {
            tracing::error!(%err, "a step that was cut off could not be put back");
        }
    });
    builder
        .router
        .add("cameras.save", |app: App, params: Params| async move {
            write(&app, params.rows, params.title, None, Mode::Typed)
        });
    builder
        .router
        .add("cameras.undo", |app: App, params: UndoParams| async move {
            undo(&app, &params.step)
        });
}
