//! What a person writes about a camera, and nothing else.
//!
//! What a camera *says* of itself is a reading, and where it hangs is asked
//! for. Neither is ever copied in here.

use nocturne_app::error::{AppError, AppResult};
use nocturne_app::model::Device;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

pub mod address;

pub use address::Cleaned;

/// What one record may hold. Every limit is refused in words where it is
/// met: a name that is silently cut is a wrong name on a printed list.
pub mod limits {
    /// Cameras, recorders and the like in one inventory ("What must hold").
    pub const CAMERAS: usize = 2_000;
    /// A name: what fits a line of a list and a label on a box.
    pub const NAME: usize = 120;
    /// One line somebody types: where it looks, why it is there.
    pub const LINE: usize = 500;
    /// The note of the inventory record.
    pub const NOTE: usize = 10_000;
    /// Nicknames and earlier names of one camera.
    pub const NAMES: usize = 20;
    /// Lenses with something to say about them, and channels of a recorder.
    pub const CHANNELS: u16 = 256;
    /// The highest number people still say as a number.
    pub const NUMBER: u32 = 999_999;
    /// Days film may be promised for: ten years.
    pub const DAYS: u32 = 3_650;
}

/// What kind of thing it is. Kept once, as the `role` of its device.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    #[default]
    Camera,
    Recorder,
    Encoder,
    Intercom,
}

impl Kind {
    pub const ALL: [Kind; 4] = [Kind::Camera, Kind::Recorder, Kind::Encoder, Kind::Intercom];

    pub fn as_str(self) -> &'static str {
        match self {
            Kind::Camera => "camera",
            Kind::Recorder => "recorder",
            Kind::Encoder => "encoder",
            Kind::Intercom => "intercom",
        }
    }

    pub fn of_role(role: &str) -> Option<Kind> {
        Kind::ALL
            .into_iter()
            .find(|kind| role.trim().eq_ignore_ascii_case(kind.as_str()))
    }

    pub fn of(device: &Device) -> Option<Kind> {
        Kind::of_role(&device.role)
    }
}

/// Whether it is meant to work at all. A spare on the shelf is not missing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum State {
    #[default]
    InUse,
    Spare,
    NotMounted,
    Retired,
}

impl State {
    pub fn as_str(self) -> &'static str {
        match self {
            State::InUse => "in_use",
            State::Spare => "spare",
            State::NotMounted => "not_mounted",
            State::Retired => "retired",
        }
    }
}

/// One lens of one box: what one tile shows.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Lens {
    pub device_id: String,
    #[serde(default = "first_channel")]
    pub channel: u16,
}

fn first_channel() -> u16 {
    1
}

/// What there is to say about one lens of a box that has several.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct LensNote {
    #[serde(default = "first_channel")]
    pub channel: u16,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub looks_at: Option<String>,
    /// 0, 90, 180 or 270 degrees.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub turn: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fisheye: Option<bool>,
}

/// The cameras beside it, as somebody standing there would name them.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Beside {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub left: Option<Lens>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub right: Option<Lens>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub opposite: Option<Lens>,
}

/// What a lens sees that somebody may ask about.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Shows {
    Street,
    Neighbour,
    Workplace,
    Private,
}

/// In no batch, and restarted from no list.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct HandsOff {
    pub why: String,
    pub by: String,
    pub at: i64,
    /// Just these settings are left alone; empty for all of them.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub only: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PoweredBy {
    Port,
    /// No watts at the port are then no fault.
    OwnSupply,
}

/// Where its services listen, if not where its device type says.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Ports {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub http: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub https: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rtsp: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub onvif: Option<u16>,
}

/// Stream addresses somebody typed. Always without a login
/// ([`address::without_login`]).
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Streams {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub main: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub light: Option<String>,
}

/// Entries of the vault by their id, never what is in them.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Logins {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub changes: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub onvif: Option<String>,
}

/// It has no address of its own: a channel of this recorder is the only way.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Through {
    pub recorder: String,
    pub channel: u16,
}

/// How a person came to know it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum How {
    #[default]
    Typed,
    Test,
    Photo,
    Import,
}

/// Which box it is plugged into, as somebody wrote it. Until Places is there.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct OnBox {
    #[serde(rename = "box")]
    pub device: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub port: Option<String>,
    pub how: How,
    pub by: String,
    pub at: i64,
}

/// A person said "plugged in directly": that port is its own. Said of the port
/// that was on the screen, and worth nothing on the next one it is moved to.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Direct {
    /// The device id of the switch.
    pub switch: String,
    pub port: String,
    pub by: String,
    pub at: i64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Mount {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub height_m: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub lens_mm: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

/// A box that hung here before this one.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Earlier {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub serial: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mac: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    pub until: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub change_id: Option<String>,
}

/// What its label, its delivery note or somebody's list says it is.
///
/// Kept apart from what the camera itself or the network said, and shown with
/// a pen beside it: a list is right until somebody swaps a camera.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Label {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub maker: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub model: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub serial: Option<String>,
    /// `aa:bb:cc:dd:ee:ff`, whatever way it was typed.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mac: Option<String>,
    pub how: How,
    pub by: String,
    pub at: i64,
}

/// The record beside an inventory device. Everything in it was written by a
/// person; a field that is not there was not written.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Camera {
    pub device_id: String,
    pub rev: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub number: Option<u32>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub also: Vec<String>,
    pub state: State,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub state_at: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub looks_at: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub lenses: Vec<LensNote>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub beside: Option<Beside>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub order: Option<f64>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub shows: Vec<Shows>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub why: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub keep_days: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hands_off: Option<HandsOff>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub powered_by: Option<PoweredBy>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ports: Option<Ports>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub streams: Option<Streams>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub logins: Option<Logins>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub through: Option<Through>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub on_box: Option<OnBox>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub direct: Option<Direct>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mount: Option<Mount>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub before: Vec<Earlier>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub label: Option<Label>,
}

/// The fields of the record that `cameras.save` may set.
pub const RECORD_FIELDS: [&str; 20] = [
    "number",
    "also",
    "state",
    "looks_at",
    "lenses",
    "beside",
    "order",
    "shows",
    "why",
    "keep_days",
    "hands_off",
    "powered_by",
    "ports",
    "streams",
    "logins",
    "through",
    "on_box",
    "direct",
    "mount",
    "label",
];

/// The fields of the inventory's record that are written from here too. Its
/// `site` is not among them: the building comes from the switch.
pub const DEVICE_FIELDS: [&str; 6] = ["name", "address", "port", "notes", "tags", "kind"];

/// A refusal that names the camera and the field, so that a table can say it
/// in the cell.
pub fn refused(device_id: &str, field: &str, message: impl Into<String>) -> AppError {
    AppError::invalid(message)
        .with_details(serde_json::json!({"device_id": device_id, "field": field}))
}

/// Who is writing. Until there are people in the program everybody is the
/// computer they sit at, or whoever holds the server's token.
pub fn who(app: &nocturne_app::App) -> String {
    if app.local_access() {
        "This computer".to_string()
    } else {
        "Whoever holds the server's token".to_string()
    }
}

/// A MAC address in any spelling as `aa:bb:cc:dd:ee:ff`.
pub fn mac(text: &str) -> Option<String> {
    // As nearly every table writes it, and there are half a million rows.
    let plain = text.len() == 17
        && text.bytes().enumerate().all(|(at, byte)| {
            if at % 3 == 2 {
                byte == b':'
            } else {
                byte.is_ascii_digit() || matches!(byte, b'a'..=b'f')
            }
        });
    if plain {
        return Some(text.to_string());
    }
    nocturne_tools::mac::info(text.trim())
        .ok()
        .map(|info| info.colon.to_ascii_lowercase())
}

impl Camera {
    pub fn new(device_id: &str) -> Camera {
        Camera {
            device_id: device_id.to_string(),
            ..Camera::default()
        }
    }

    /// The record with `value` in `field`; `null` takes the field away.
    ///
    /// Who and when are stamped here and never taken from the caller, or a
    /// script could write that somebody else had looked.
    pub fn with_field(
        &self,
        field: &str,
        value: &Value,
        by: &str,
        at: i64,
    ) -> AppResult<(Camera, Vec<Cleaned>)> {
        let fail = |message: String| refused(&self.device_id, field, message);
        let mut cleaned = Vec::new();
        let mut value = value.clone();
        match field {
            "hands_off" | "on_box" | "label" | "direct" => {
                if let Value::Object(map) = &mut value {
                    map.insert("by".into(), by.into());
                    map.insert("at".into(), at.into());
                }
            }
            "streams" => {
                if let Value::Object(map) = &mut value {
                    for (_, stream) in map.iter_mut() {
                        if let Value::String(text) = stream {
                            let without = address::without_login(text);
                            *stream = without.address.clone().into();
                            cleaned.push(without);
                        }
                    }
                }
            }
            _ => {}
        }
        let mut body = match serde_json::to_value(self)? {
            Value::Object(body) => body,
            _ => Map::new(),
        };
        if value.is_null() {
            body.remove(field);
        } else {
            body.insert(field.to_string(), value);
        }
        let mut next: Camera = serde_json::from_value(Value::Object(body))
            .map_err(|err| fail(format!("`{field}` cannot be read: {err}")))?;
        next.tidy();
        if next.state != self.state {
            next.state_at = Some(at);
        }
        next.check(field)?;
        Ok((next, cleaned))
    }

    /// Blanks are nothing written, and a MAC address has one spelling.
    fn tidy(&mut self) {
        fn trim(text: &mut Option<String>) {
            *text = text
                .take()
                .map(|text| text.trim().to_string())
                .filter(|text| !text.is_empty());
        }
        trim(&mut self.looks_at);
        trim(&mut self.why);
        let mut names: Vec<String> = Vec::new();
        for name in self.also.drain(..) {
            let name = name.trim().to_string();
            if !name.is_empty() && !names.iter().any(|known| known.eq_ignore_ascii_case(&name)) {
                names.push(name);
            }
        }
        self.also = names;
        for lens in &mut self.lenses {
            trim(&mut lens.name);
            trim(&mut lens.looks_at);
        }
        self.lenses.sort_by_key(|lens| lens.channel);
        self.shows.dedup();
        if let Some(on_box) = &mut self.on_box {
            trim(&mut on_box.port);
        }
        if let Some(direct) = &mut self.direct {
            direct.port = direct.port.trim().to_string();
        }
        if let Some(mount) = &mut self.mount {
            trim(&mut mount.note);
        }
        if let Some(label) = &mut self.label {
            trim(&mut label.maker);
            trim(&mut label.model);
            trim(&mut label.serial);
            trim(&mut label.mac);
            if let Some(known) = label.mac.as_deref().and_then(mac) {
                label.mac = Some(known);
            }
        }
        if self.label.as_ref().is_some_and(|label| {
            label.maker.is_none()
                && label.model.is_none()
                && label.serial.is_none()
                && label.mac.is_none()
        }) {
            self.label = None;
        }
        if self.beside == Some(Beside::default()) {
            self.beside = None;
        }
        if self.ports == Some(Ports::default()) {
            self.ports = None;
        }
        if self.streams == Some(Streams::default()) {
            self.streams = None;
        }
        if self.logins == Some(Logins::default()) {
            self.logins = None;
        }
        if self.mount == Some(Mount::default()) {
            self.mount = None;
        }
    }

    fn check(&self, field: &str) -> AppResult<()> {
        let fail = |message: String| Err(refused(&self.device_id, field, message));
        let line = |what: &str, text: &Option<String>, most: usize| match text {
            Some(text) if text.chars().count() > most => fail(format!(
                "{what} has {} characters; {most} fit",
                text.chars().count()
            )),
            _ => Ok(()),
        };
        match field {
            "number" => {
                if let Some(number) = self.number
                    && !(1..=limits::NUMBER).contains(&number)
                {
                    return fail(format!(
                        "a camera's number is 1 to {}, not {number}",
                        limits::NUMBER
                    ));
                }
            }
            "also" => {
                if self.also.len() > limits::NAMES {
                    return fail(format!(
                        "{} other names; {} fit",
                        self.also.len(),
                        limits::NAMES
                    ));
                }
                for name in &self.also {
                    line("one of its other names", &Some(name.clone()), limits::NAME)?;
                }
            }
            "looks_at" => line("where it looks", &self.looks_at, limits::LINE)?,
            "why" => line("what it is for", &self.why, limits::LINE)?,
            "keep_days" => {
                if let Some(days) = self.keep_days
                    && !(1..=limits::DAYS).contains(&days)
                {
                    return fail(format!(
                        "film is kept 1 to {} days, not {days}",
                        limits::DAYS
                    ));
                }
            }
            "order" => {
                if self.order.is_some_and(|order| !order.is_finite()) {
                    return fail("its place in the walk is a number".into());
                }
            }
            "lenses" => {
                for pair in self.lenses.windows(2) {
                    if pair[0].channel == pair[1].channel {
                        return fail(format!("channel {} stands there twice", pair[0].channel));
                    }
                }
                for lens in &self.lenses {
                    if !(1..=limits::CHANNELS).contains(&lens.channel) {
                        return fail(format!(
                            "a channel is 1 to {}, not {}",
                            limits::CHANNELS,
                            lens.channel
                        ));
                    }
                    if lens
                        .turn
                        .is_some_and(|turn| ![0, 90, 180, 270].contains(&turn))
                    {
                        return fail("a picture is turned by 0, 90, 180 or 270 degrees".into());
                    }
                    line("the name of a lens", &lens.name, limits::NAME)?;
                    line("where a lens looks", &lens.looks_at, limits::LINE)?;
                }
            }
            "hands_off" => {
                if let Some(hands_off) = &self.hands_off {
                    if hands_off.why.trim().is_empty() {
                        return fail("say why it is to be left alone: whoever finds it in a year needs the reason".into());
                    }
                    line("the reason", &Some(hands_off.why.clone()), limits::LINE)?;
                }
            }
            "direct" => {
                if self
                    .direct
                    .as_ref()
                    .is_some_and(|direct| direct.switch.is_empty() || direct.port.is_empty())
                {
                    return fail("say on which port of which switch it is plugged in".into());
                }
            }
            "through" => {
                if let Some(through) = &self.through {
                    if !(1..=limits::CHANNELS).contains(&through.channel) {
                        return fail(format!(
                            "a channel is 1 to {}, not {}",
                            limits::CHANNELS,
                            through.channel
                        ));
                    }
                    if through.recorder == self.device_id {
                        return fail("it cannot be its own recorder".into());
                    }
                }
            }
            "on_box" => {
                if let Some(on_box) = &self.on_box {
                    if on_box.device == self.device_id {
                        return fail("it cannot hang on itself".into());
                    }
                    line("the port", &on_box.port, 64)?;
                }
            }
            "mount" => {
                if let Some(mount) = &self.mount {
                    if mount
                        .height_m
                        .is_some_and(|height| !(0.0..=1_000.0).contains(&height))
                    {
                        return fail("its height is 0 to 1000 metres".into());
                    }
                    if mount
                        .lens_mm
                        .is_some_and(|lens| !(0.1..=5_000.0).contains(&lens))
                    {
                        return fail("its lens is 0.1 to 5000 millimetres".into());
                    }
                    line("the note about its mount", &mount.note, limits::LINE)?;
                }
            }
            "label" => {
                if let Some(label) = &self.label {
                    for (what, text) in [
                        ("the maker", &label.maker),
                        ("the model", &label.model),
                        ("the serial number", &label.serial),
                    ] {
                        line(what, text, limits::NAME)?;
                    }
                    if let Some(text) = &label.mac
                        && mac(text).is_none()
                    {
                        return fail(format!("`{text}` is not a MAC address"));
                    }
                }
            }
            "streams" => {
                if let Some(streams) = &self.streams {
                    for stream in [&streams.main, &streams.light].into_iter().flatten() {
                        if let Err(why) = address::check_stream(stream) {
                            return fail(why);
                        }
                    }
                }
            }
            _ => {}
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn set(field: &str, value: Value) -> AppResult<Camera> {
        Camera::new("c1")
            .with_field(field, &value, "Sara", 7)
            .map(|(camera, _)| camera)
    }

    #[test]
    fn who_and_when_are_never_taken_from_the_caller() {
        let camera = set(
            "on_box",
            json!({"box": "b1", "port": " 3 ", "by": "somebody else", "at": 1}),
        )
        .unwrap();
        let on_box = camera.on_box.unwrap();
        assert_eq!((on_box.by.as_str(), on_box.at), ("Sara", 7));
        assert_eq!(on_box.port.as_deref(), Some("3"));
        assert_eq!(
            set(
                "direct",
                json!({"switch": "s1", "port": " 7 ", "by": "x", "at": 1})
            )
            .unwrap()
            .direct,
            Some(Direct {
                switch: "s1".into(),
                port: "7".into(),
                by: "Sara".into(),
                at: 7
            })
        );
        // Plugged in directly, and nobody knows where: that says nothing.
        for without in [json!(true), json!({}), json!({"switch": "s1"})] {
            assert!(set("direct", without.clone()).is_err(), "{without}");
        }
    }

    #[test]
    fn what_does_not_fit_is_refused_with_its_field_and_never_cut() {
        for (field, value) in [
            ("number", json!(0)),
            ("number", json!("fourteen")),
            ("looks_at", json!("x".repeat(limits::LINE + 1))),
            ("lenses", json!([{"channel": 2}, {"channel": 2}])),
            ("lenses", json!([{"channel": 1, "turn": 45}])),
            ("hands_off", json!({"why": " "})),
            ("through", json!({"recorder": "c1", "channel": 1})),
            ("label", json!({"mac": "not a mac"})),
            ("mount", json!({"height_m": -3})),
            ("streams", json!({"main": "gopher://192.0.2.1/"})),
            ("state", json!("lost")),
        ] {
            let err = set(field, value.clone()).expect_err(&format!("{field} {value}"));
            assert_eq!(err.details.as_ref().unwrap()["field"], field, "{err:?}");
        }
    }

    #[test]
    fn blanks_are_nothing_written_and_a_mac_has_one_spelling() {
        assert_eq!(set("looks_at", json!("  ")).unwrap().looks_at, None);
        assert_eq!(set("label", json!({"maker": ""})).unwrap().label, None);
        let label = set("label", json!({"mac": "3CEF.8C00.0102"})).unwrap();
        assert_eq!(
            label.label.unwrap().mac.as_deref(),
            Some("3c:ef:8c:00:01:02")
        );
        let camera = set("also", json!(["Old gate", "old gate ", ""])).unwrap();
        assert_eq!(camera.also, ["Old gate"]);
        let cleared = camera.with_field("also", &Value::Null, "Sara", 8).unwrap();
        assert!(cleared.0.also.is_empty());
    }
}
