//! The settings section `places`, checked when it is written.

use nocturne_app::{App, AppBuilder, AppError, AppResult, settings};
use nocturne_cabling::ident::fold;
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const SECTION: &str = "places";

/// Everything Places can be told. Unknown keys are refused, so a slip in a
/// name is not a setting that quietly does nothing.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct PlacesSettings {
    /// The devices that lead out of the network, by `Ref`.
    pub way_out: Vec<String>,
    /// Setting a place offers to fill an empty Site in the inventory.
    pub fill_site: bool,
    /// How long a port must have been silent before it is called free.
    pub free_after_days: u32,
    /// How long an old reading is still shown with its time.
    pub too_old_hours: u32,
    /// After how long without anybody looking a record's pen is dashed.
    pub fade_after_days: u32,
    /// How long *Not now* puts a finding aside.
    pub ignore_days: u32,
    pub look_again_hours: u32,
    pub look_a_week: u32,
    pub uses: Vec<Use>,
    pub fields: Vec<OwnField>,
    /// The naming scheme (D9).
    pub scheme: Value,
    /// The lengths of cords there are in the store, for picking one.
    pub cords_mm: Vec<u32>,
    pub colours: Vec<ColourMeans>,
    pub alerts: Alerts,
    /// Which photographs a closet should have.
    pub ask_for: Vec<String>,
    pub report: Report,
    pub printers: Vec<Value>,
    /// How long a step can be taken back. Its line in the history stays.
    pub keep_steps_days: u32,
    pub keep_sightings_days: u32,
    pub keep_runs_days: u32,
}

/// What a port is for, and what is to be expected on it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Use {
    pub id: String,
    pub name: String,
    pub icon: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub colour: Option<String>,
    pub expects: Expects,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Expects {
    pub addresses: Addresses,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vlan: Option<u32>,
    #[serde(default)]
    pub poe: bool,
    #[serde(default)]
    pub sleeps: bool,
    #[serde(default)]
    pub roams: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Addresses {
    One,
    Few,
    Many,
}

/// A field of one's own. What stands in one of kind `person` is about a
/// person, and is shown and forgotten like it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct OwnField {
    /// What a record keeps it under. Stays when the name changes.
    pub key: String,
    pub name: String,
    pub kind: FieldKind,
    /// What can be chosen, for `choice`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub choices: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FieldKind {
    Text,
    Number,
    Date,
    Choice,
    Address,
    Person,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ColourMeans {
    pub colour: String,
    pub means: String,
    #[serde(default, rename = "use", skip_serializing_if = "Option::is_none")]
    pub use_id: Option<String>,
}

/// Which findings are alerts, and how bad: a severity by word.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Alerts(pub std::collections::BTreeMap<String, Severity>);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    Critical,
    High,
    Medium,
    Low,
    Info,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Report {
    pub name: String,
    pub logo: String,
}

impl Default for PlacesSettings {
    fn default() -> PlacesSettings {
        PlacesSettings {
            way_out: Vec::new(),
            fill_site: true,
            free_after_days: 90,
            too_old_hours: 24,
            fade_after_days: 365,
            ignore_days: 30,
            look_again_hours: 24,
            look_a_week: 10,
            uses: usual_uses(),
            fields: Vec::new(),
            scheme: Value::Null,
            cords_mm: vec![250, 500, 1_000, 1_500, 2_000, 3_000, 5_000, 10_000],
            colours: Vec::new(),
            alerts: Alerts(
                [
                    ("closet_restarted".to_owned(), Severity::Medium),
                    ("keep_off_touched".to_owned(), Severity::High),
                ]
                .into(),
            ),
            ask_for: ["door", "front", "rear"].map(String::from).into(),
            report: Report::default(),
            printers: Vec::new(),
            keep_steps_days: 730,
            keep_sightings_days: 400,
            keep_runs_days: 400,
        }
    }
}

/// The nine that are there from the start.
fn usual_uses() -> Vec<Use> {
    let one = |id: &str, name: &str, icon: &str, addresses, sleeps, roams, poe| Use {
        id: id.into(),
        name: name.into(),
        icon: icon.into(),
        colour: None,
        expects: Expects {
            addresses,
            vlan: None,
            poe,
            sleeps,
            roams,
        },
    };
    vec![
        one(
            "camera",
            "Camera",
            "camera",
            Addresses::One,
            false,
            false,
            true,
        ),
        one("door", "Door", "door", Addresses::One, false, false, true),
        one(
            "access_point",
            "Access point",
            "access_point",
            Addresses::Many,
            false,
            false,
            true,
        ),
        one(
            "phone",
            "Phone",
            "phone",
            Addresses::Few,
            false,
            false,
            true,
        ),
        one(
            "printer",
            "Printer",
            "printer",
            Addresses::One,
            true,
            false,
            false,
        ),
        one(
            "computer",
            "Computer",
            "computer",
            Addresses::Few,
            true,
            true,
            false,
        ),
        one(
            "server",
            "Server",
            "server",
            Addresses::Few,
            false,
            false,
            false,
        ),
        one(
            "uplink",
            "Uplink",
            "uplink",
            Addresses::Many,
            false,
            false,
            false,
        ),
        one(
            "provider",
            "Provider",
            "provider",
            Addresses::Many,
            false,
            false,
            false,
        ),
    ]
}

pub fn get(app: &App) -> AppResult<PlacesSettings> {
    settings::get(app, SECTION)
}

pub fn init(builder: &mut AppBuilder) {
    settings::declare(builder, SECTION, &PlacesSettings::default());
    settings::check_writes(builder, SECTION, check);
}

/// The most entries a list in the settings may have.
const MOST: usize = 200;

/// A write as it was sent. Every key alone is laid over the defaults, so a
/// value stored wrong earlier never stands in the way of one put right.
fn check(patch: &Value) -> AppResult<()> {
    let Value::Object(patch) = patch else {
        return Err(AppError::invalid("Settings are written as an object."));
    };
    for (key, value) in patch {
        let mut all = serde_json::to_value(PlacesSettings::default())?;
        if value.is_object() && all[key].is_object() {
            // The core merges objects key by key; so is this one checked.
            for (inner, value) in value.as_object().into_iter().flatten() {
                all[key][inner] = value.clone();
            }
        } else {
            all[key] = value.clone();
        }
        let read: PlacesSettings = serde_json::from_value(all)
            .map_err(|err| AppError::invalid(format!("Places, {key}: {err}")))?;
        within(key, &read)?;
    }
    Ok(())
}

fn within(key: &str, settings: &PlacesSettings) -> AppResult<()> {
    let refuse = |why: String| Err(AppError::invalid(format!("Places, {key}: {why}")));
    let days = |value: u32, least: u32, most: u32| (least..=most).contains(&value);
    match key {
        "free_after_days" | "fade_after_days" | "ignore_days" => {
            let value = match key {
                "free_after_days" => settings.free_after_days,
                "fade_after_days" => settings.fade_after_days,
                _ => settings.ignore_days,
            };
            if !days(value, 1, 3_650) {
                return refuse("from 1 day to 3650".into());
            }
        }
        "keep_steps_days" | "keep_sightings_days" | "keep_runs_days" => {
            let value = match key {
                "keep_steps_days" => settings.keep_steps_days,
                "keep_sightings_days" => settings.keep_sightings_days,
                _ => settings.keep_runs_days,
            };
            if !days(value, 30, 36_500) {
                return refuse("from 30 days to 36500".into());
            }
        }
        "too_old_hours" | "look_again_hours" => {
            let value = if key == "too_old_hours" {
                settings.too_old_hours
            } else {
                settings.look_again_hours
            };
            if !days(value, 1, 24 * 365) {
                return refuse("from 1 hour to 8760".into());
            }
        }
        "look_a_week" if settings.look_a_week > 1_000 => {
            return refuse("at most 1000 a week".into());
        }
        "cords_mm" if settings.cords_mm.len() > MOST || settings.cords_mm.contains(&0) => {
            return refuse(format!("lengths above 0, at most {MOST} of them"));
        }
        "fields" => {
            if settings.fields.len() > MOST {
                return refuse(format!("at most {MOST} fields"));
            }
            for (at, field) in settings.fields.iter().enumerate() {
                let fits = !field.key.is_empty()
                    && field.key.len() <= 60
                    && field.key.bytes().all(|byte| {
                        byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_'
                    });
                if !fits {
                    return refuse(format!(
                        "`{}` is no key: small letters, digits and _",
                        field.key
                    ));
                }
                if fold(&field.name).is_empty() || field.name.chars().count() > 60 {
                    return refuse("every field needs a name of at most 60 characters".into());
                }
                if settings.fields[..at]
                    .iter()
                    .any(|other| other.key == field.key || fold(&other.name) == fold(&field.name))
                {
                    return refuse(format!("there are two fields called {}", field.name));
                }
                if field.kind == FieldKind::Choice && field.choices.is_empty() {
                    return refuse(format!("{} needs something to choose from", field.name));
                }
            }
        }
        "uses" => {
            if settings.uses.is_empty() || settings.uses.len() > MOST {
                return refuse(format!("from 1 to {MOST} uses"));
            }
            for (at, one) in settings.uses.iter().enumerate() {
                if one.id.trim().is_empty() || one.name.trim().is_empty() {
                    return refuse("every use needs an id and a name".into());
                }
                if settings.uses[..at].iter().any(|other| other.id == one.id) {
                    return refuse(format!("there are two uses `{}`", one.id));
                }
            }
        }
        _ => {}
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn refused(patch: Value) -> String {
        check(&patch).unwrap_err().to_string()
    }

    #[test]
    fn a_setting_that_cannot_work_is_refused_when_it_is_written() {
        for patch in [
            json!({"fill_site": false}),
            json!({"free_after_days": 30, "keep_steps_days": 365}),
            json!({"alerts": {"wrong_port": "low"}}),
            json!({"fields": [{"key": "asset_owner", "name": "Asset owner", "kind": "person"}]}),
            json!({"scheme": {"pattern": "A-{n}"}}),
            json!({"report": {"name": "Mill Lane"}}),
        ] {
            assert!(check(&patch).is_ok(), "{patch}");
        }
        assert!(refused(json!({"free_after_day": 30})).contains("free_after_day"));
        assert!(refused(json!({"free_after_days": 0})).contains("1 day"));
        assert!(refused(json!({"keep_steps_days": 1})).contains("30 days"));
        assert!(refused(json!({"fill_site": "yes"})).contains("fill_site"));
        assert!(refused(json!({"alerts": {"wrong_port": "loud"}})).contains("loud"));
        assert!(
            refused(json!({"fields": [{"key": "A b", "name": "x", "kind": "text"}]}))
                .contains("no key")
        );
        assert!(
            refused(json!({"fields": [
                {"key": "a", "name": "Door colour", "kind": "text"},
                {"key": "b", "name": "door-colour", "kind": "text"}
            ]}))
            .contains("two fields")
        );
        assert!(
            refused(json!({"fields": [{"key": "a", "name": "A", "kind": "choice"}]}))
                .contains("choose")
        );
    }

    #[test]
    fn the_uses_that_are_there_from_the_start_are_the_nine_of_the_specification() {
        let uses = PlacesSettings::default().uses;
        assert_eq!(uses.len(), 9);
        let by = |id: &str| {
            uses.iter()
                .find(|one| one.id == id)
                .unwrap()
                .expects
                .clone()
        };
        assert_eq!(
            (by("camera").addresses, by("camera").poe),
            (Addresses::One, true)
        );
        assert!(by("computer").sleeps && by("computer").roams);
        assert!(!by("phone").sleeps);
    }
}
