//! Device-type profiles at run time.
//!
//! The built-in pack ships inside the binary; profiles a user writes (or the
//! assistant drafts) are stored in the database and layered on top. A user
//! profile with the id of a built-in replaces it, and deleting it brings the
//! built-in back.

use std::sync::Arc;

use nocturne_drivers::expr::Expressions;
use nocturne_drivers::own_lines::{self, ReadsApart};
use nocturne_drivers::profile::{Origin, Platform, Profile, ProfileSummary, Registry};
use parking_lot::RwLock;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::app::{App, AppBuilder, NoParams};
use crate::error::{AppError, AppResult};
use crate::model::Device;
use crate::model::collections::DEVICES;
use crate::store::Store;
use crate::util::now_ms;

const COLLECTION: &str = "profiles";

/// A user profile as stored.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct StoredProfile {
    id: String,
    yaml: String,
    updated_at: i64,
    /// Which [`GATE`] the person had before them when they saved it.
    gate: u32,
}

/// Counts up when what a policy calls a read changes for a type that stays as
/// it is, so that whoever wrote one earlier is told.
const GATE: u32 = 1;

/// A profile that could not be loaded, and why.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ProfileProblem {
    pub id: String,
    pub origin: Origin,
    pub problems: Vec<String>,
}

pub struct ProfilesState {
    registry: RwLock<Arc<Registry>>,
    problems: RwLock<Vec<ProfileProblem>>,
    /// Profiles shipped by feature crates (see [`register`]).
    extras: RwLock<Vec<String>>,
}

/// Built-ins first, then user profiles (parents before children).
fn build(store: &Store, extras: &[String]) -> AppResult<(Registry, Vec<ProfileProblem>)> {
    let (mut registry, errors) = Registry::builtin();
    let mut problems: Vec<ProfileProblem> = errors
        .into_iter()
        .map(|err| ProfileProblem {
            id: err.profile,
            origin: Origin::Builtin,
            problems: err.problems,
        })
        .collect();
    // Profiles that feature crates ship count as built-in.
    for yaml in extras {
        if let Err(err) = registry.add(yaml, Origin::Builtin) {
            problems.push(ProfileProblem {
                id: err.profile,
                origin: Origin::Builtin,
                problems: err.problems,
            });
        }
    }

    let mut pending: Vec<StoredProfile> = store.list(COLLECTION)?;
    pending.sort_by(|a, b| a.id.cmp(&b.id));
    loop {
        let before = pending.len();
        let mut waiting = Vec::new();
        let mut failed = Vec::new();
        for stored in pending {
            match registry.add(&stored.yaml, Origin::User) {
                Ok(_) => {}
                Err(err)
                    if err
                        .problems
                        .iter()
                        .any(|problem| problem.starts_with("extends:")) =>
                {
                    waiting.push(stored)
                }
                Err(err) => failed.push(ProfileProblem {
                    id: stored.id,
                    origin: Origin::User,
                    problems: err.problems,
                }),
            }
        }
        problems.extend(failed);
        pending = waiting;
        if pending.is_empty() {
            break;
        }
        if pending.len() == before {
            // Whatever is left has a missing or cyclic parent: report the real error.
            for stored in pending {
                if let Err(err) = registry.add(&stored.yaml, Origin::User) {
                    problems.push(ProfileProblem {
                        id: stored.id,
                        origin: Origin::User,
                        problems: err.problems,
                    });
                }
            }
            break;
        }
    }
    Ok((registry, problems))
}

fn rebuild(app: &App) -> AppResult<()> {
    let state = app.state::<ProfilesState>();
    let extras = state.extras.read().clone();
    let (registry, problems) = build(app.store(), &extras)?;
    *state.registry.write() = Arc::new(registry);
    *state.problems.write() = problems;
    Ok(())
}

/// The current registry. Cheap to call; hold it for as long as needed.
pub fn registry(app: &App) -> Arc<Registry> {
    app.state::<ProfilesState>().registry.read().clone()
}

pub fn expressions(app: &App) -> Arc<Expressions> {
    registry(app).expressions()
}

/// The compiled platform for a profile id.
pub fn platform(app: &App, id: &str) -> AppResult<Arc<Platform>> {
    registry(app).get(id).ok_or_else(|| {
        // It is there and was not taken, perhaps since an upgrade that looks
        // closer: whoever uses it is told what to repair.
        if let Some(why) = problems(app)
            .iter()
            .find(|problem| problem.id == id)
            .and_then(|problem| problem.problems.first())
        {
            return AppError::invalid(format!(
                "the device type `{id}` cannot be used: {why}"
            ))
            .with_details(json!({"hint": "Repair it under Settings → Device types, or choose another type for this device."}));
        }
        AppError::not_found(format!("device type `{id}`"))
            .with_details(json!({"hint": "Choose another device type for this device, or add a profile with this id under Settings → Device types."}))
    })
}

pub fn problems(app: &App) -> Vec<ProfileProblem> {
    app.state::<ProfilesState>().problems.read().clone()
}

/// Ship a profile with a feature crate (e.g. the lab's simulated host). Call
/// from the feature's `init`, after the core's. The profile counts as built-in:
/// users can override it but not delete it.
pub fn register(builder: &mut AppBuilder, yaml: &str) {
    let state = builder.get::<ProfilesState>();
    state.extras.write().push(yaml.to_string());
    let extras = state.extras.read().clone();
    match build(builder.store(), &extras) {
        Ok((registry, problems)) => {
            for problem in problems
                .iter()
                .filter(|problem| problem.origin == Origin::Builtin)
            {
                tracing::warn!(profile = %problem.id, problems = ?problem.problems, "device type could not be loaded");
            }
            *state.registry.write() = Arc::new(registry);
            *state.problems.write() = problems;
        }
        Err(err) => {
            tracing::error!(%err, "device types could not be rebuilt after registering a profile")
        }
    }
}

/// The profiles that exist without any user profile: the bundled pack and feature-registered ones.
fn shipped(app: &App) -> Registry {
    let extras = app.state::<ProfilesState>().extras.read().clone();
    let mut registry = Registry::builtin().0;
    for yaml in &extras {
        let _ = registry.add(yaml, Origin::Builtin);
    }
    registry
}

#[derive(Serialize)]
pub struct ProfileList {
    pub profiles: Vec<ProfileRow>,
    pub problems: Vec<ProfileProblem>,
    /// Types of a person that were written before the policies were read the way
    /// they are now.
    pub outdated: Vec<OutdatedProfile>,
}

/// A type that somebody made out of a built-in one, before that one was
/// repaired: the repair is not in the copy.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct OutdatedProfile {
    pub id: String,
    /// The built-in type it takes the place of, or was made from.
    pub builtin: String,
    /// It has the id of that type, so that one is not used at all.
    pub replaces: bool,
    #[serde(flatten)]
    pub apart: ReadsApart,
}

/// What [`ProfileList::outdated`] is made of. Saving a type again, changed or
/// not, takes it off the list: somebody has looked at it.
pub fn outdated(app: &App) -> AppResult<Vec<OutdatedProfile>> {
    let stored: Vec<StoredProfile> = app.store().list(COLLECTION)?;
    let stored: Vec<StoredProfile> = stored
        .into_iter()
        .filter(|stored| stored.gate < GATE)
        .collect();
    if stored.is_empty() {
        return Ok(Vec::new());
    }
    Ok(find_outdated(&stored, &registry(app), &shipped(app)))
}

fn find_outdated(
    stored: &[StoredProfile],
    current: &Registry,
    shipped: &Registry,
) -> Vec<OutdatedProfile> {
    let mut found: Vec<OutdatedProfile> = stored
        .iter()
        .filter_map(|stored| {
            let mine = current.get(&stored.id)?;
            let model = made_from(&mine, shipped)?;
            let apart = own_lines::reads_apart(mine.policy(), model.policy());
            // One that only extends a built-in type got the repair with it.
            (apart != ReadsApart::default()).then(|| OutdatedProfile {
                id: stored.id.clone(),
                replaces: shipped.get(&stored.id).is_some(),
                builtin: model.id().to_string(),
                apart,
            })
        })
        .collect();
    found.sort_by(|a, b| a.id.cmp(&b.id));
    found
}

/// The built-in type a person's own was made from: the one whose id it has, the
/// one it extends, or the one for the same operating system.
fn made_from(mine: &Platform, shipped: &Registry) -> Option<Arc<Platform>> {
    let extends = mine.profile.extends.as_deref().unwrap_or_default();
    shipped
        .get(mine.id())
        .or_else(|| shipped.get(extends).filter(|parent| !parent.is_abstract()))
        .or_else(|| {
            let os = mine.profile.os.trim();
            shipped
                .platforms()
                .filter(|other| !other.is_abstract() && !os.is_empty())
                .find(|other| other.profile.os.eq_ignore_ascii_case(os))
                .cloned()
        })
}

/// Said in the log at every start, until somebody has looked.
fn warn_of_outdated(store: &Store, current: &Registry) {
    let Ok(stored) = store.list::<StoredProfile>(COLLECTION) else {
        return;
    };
    let stored: Vec<StoredProfile> = stored
        .into_iter()
        .filter(|stored| stored.gate < GATE)
        .collect();
    if stored.is_empty() {
        return;
    }
    for one in find_outdated(&stored, current, &Registry::builtin().0) {
        tracing::warn!(
            profile = %one.id,
            builtin = %one.builtin,
            still_read = ?one.apart.reads_more,
            no_longer_read = ?one.apart.reads_less,
            "a device type of yours was written before its built-in type was repaired; compare the two under Settings, Device types, and save yours once"
        );
    }
}

#[derive(Serialize)]
pub struct ProfileRow {
    #[serde(flatten)]
    pub summary: ProfileSummary,
    /// A user profile that replaces a built-in of the same id.
    pub overrides_builtin: bool,
    /// Devices currently using this profile.
    pub devices: usize,
}

pub fn list(app: &App) -> AppResult<ProfileList> {
    let devices: Vec<Device> = app.store().list(DEVICES)?;
    let builtins = shipped(app);
    let profiles = registry(app)
        .list()
        .into_iter()
        .map(|summary| ProfileRow {
            overrides_builtin: summary.origin == Origin::User
                && builtins.get(&summary.id).is_some(),
            devices: devices
                .iter()
                .filter(|device| device.profile == summary.id)
                .count(),
            summary,
        })
        .collect();
    Ok(ProfileList {
        profiles,
        problems: problems(app),
        outdated: outdated(app)?,
    })
}

#[derive(Serialize)]
pub struct ProfileDetail {
    pub id: String,
    pub origin: Origin,
    /// The YAML as written (before `extends` is applied).
    pub yaml: String,
    /// The profile with inheritance applied; `null` when it does not load.
    pub resolved: Option<Profile>,
    pub updated_at: Option<i64>,
}

pub fn get(app: &App, id: &str) -> AppResult<ProfileDetail> {
    let stored: Option<StoredProfile> = app.store().get(COLLECTION, id)?;
    let refused = problems(app)
        .iter()
        .any(|problem| problem.origin == Origin::User && problem.id == id);
    // One that does not load is opened as it was written: nobody can repair
    // what he is not shown. Nor may the built-in type of the same id, which is
    // used meanwhile, stand in its place.
    if let Some(stored) = stored.as_ref().filter(|_| refused) {
        return Ok(ProfileDetail {
            id: stored.id.clone(),
            origin: Origin::User,
            yaml: stored.yaml.clone(),
            resolved: None,
            updated_at: Some(stored.updated_at),
        });
    }
    let platform = platform(app, id)?;
    Ok(ProfileDetail {
        id: id.to_string(),
        origin: platform.origin,
        yaml: platform.source.clone(),
        resolved: Some(platform.profile.clone()),
        updated_at: stored.map(|stored| stored.updated_at),
    })
}

#[derive(Serialize)]
pub struct Validation {
    pub ok: bool,
    pub id: String,
    pub problems: Vec<String>,
    /// The profile with inheritance applied, when it is valid.
    pub resolved: Option<Profile>,
}

/// Check a profile without saving it.
pub fn validate(app: &App, yaml: &str) -> AppResult<Validation> {
    // Validate against a scratch registry so a failed attempt cannot disturb the live one.
    let extras = app.state::<ProfilesState>().extras.read().clone();
    let (mut scratch, _) = build(app.store(), &extras)?;
    Ok(match scratch.add(yaml, Origin::User) {
        Ok(platform) => {
            let id = platform.profile.id.clone();
            let mut problems = Vec::new();
            if id.trim().is_empty() {
                problems.push(
                    "id: a profile needs an id (lower-case letters, digits and underscores)"
                        .to_string(),
                );
            } else if !id
                .chars()
                .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
            {
                problems.push(format!(
                    "id: `{id}` may only contain lower-case letters, digits and underscores"
                ));
            }
            Validation {
                ok: problems.is_empty(),
                id,
                resolved: problems.is_empty().then(|| platform.profile.clone()),
                problems,
            }
        }
        Err(err) => Validation {
            ok: false,
            id: err.profile,
            problems: err.problems,
            resolved: None,
        },
    })
}

/// Save a user profile (new, changed, or an override of a built-in).
pub fn save(app: &App, yaml: &str) -> AppResult<ProfileDetail> {
    let checked = validate(app, yaml)?;
    if !checked.ok {
        return Err(AppError::invalid(format!(
            "the profile has problems: {}",
            checked.problems.join("; ")
        ))
        .with_details(json!({"problems": checked.problems})));
    }
    let existed = app
        .store()
        .get::<StoredProfile>(COLLECTION, &checked.id)?
        .is_some();
    let stored = StoredProfile {
        id: checked.id.clone(),
        yaml: yaml.to_string(),
        updated_at: now_ms(),
        gate: GATE,
    };
    app.store().put(COLLECTION, &stored.id, &stored)?;
    rebuild(app)?;
    app.audit(
        "profile.save",
        None,
        format!(
            "{} device type `{}`",
            if existed { "Updated" } else { "Added" },
            checked.id
        ),
        serde_json::Value::Null,
    );
    app.publish(
        "profiles.changed",
        &json!({"id": checked.id, "change": if existed { "updated" } else { "created" }}),
    );
    get(app, &checked.id)
}

#[derive(Debug, Serialize)]
pub struct Deleted {
    /// The built-in profile of the same id is active again.
    pub restored_builtin: bool,
    /// Devices that were using the profile and now have none.
    pub devices_affected: usize,
}

pub fn delete(app: &App, id: &str) -> AppResult<Deleted> {
    if app.store().get::<StoredProfile>(COLLECTION, id)?.is_none() {
        return Err(match registry(app).get(id) {
            Some(_) => AppError::invalid(format!(
                "`{id}` is a built-in device type and cannot be deleted"
            )),
            None => AppError::not_found(format!("device type `{id}`")),
        });
    }
    let devices: Vec<Device> = app.store().list(DEVICES)?;
    let children: Vec<String> = registry(app)
        .list()
        .into_iter()
        .filter(|summary| summary.extends.as_deref() == Some(id) && summary.origin == Origin::User)
        .map(|summary| summary.id)
        .collect();
    let restored_builtin = shipped(app).get(id).is_some();
    if !children.is_empty() && !restored_builtin {
        return Err(AppError::conflict(format!(
            "other device types extend `{id}` ({}); change or delete them first",
            children.join(", ")
        )));
    }
    app.store().delete(COLLECTION, id)?;
    rebuild(app)?;
    let devices_affected = if restored_builtin {
        0
    } else {
        devices.iter().filter(|device| device.profile == id).count()
    };
    app.audit(
        "profile.delete",
        None,
        format!("Deleted device type `{id}`"),
        serde_json::Value::Null,
    );
    app.publish("profiles.changed", &json!({"id": id, "change": "deleted"}));
    Ok(Deleted {
        restored_builtin,
        devices_affected,
    })
}

#[derive(Deserialize)]
struct IdParams {
    id: String,
}

#[derive(Deserialize)]
struct YamlParams {
    yaml: String,
}

pub fn init(builder: &mut AppBuilder) {
    let (registry, problems) = match build(builder.store(), &[]) {
        Ok(built) => built,
        Err(err) => {
            tracing::error!(%err, "user device types could not be read; only the built-in pack is loaded");
            let (registry, errors) = Registry::builtin();
            let problems = errors
                .into_iter()
                .map(|err| ProfileProblem {
                    id: err.profile,
                    origin: Origin::Builtin,
                    problems: err.problems,
                })
                .collect();
            (registry, problems)
        }
    };
    for problem in &problems {
        tracing::warn!(profile = %problem.id, problems = ?problem.problems, "device type could not be loaded");
    }
    warn_of_outdated(builder.store(), &registry);
    builder.state(ProfilesState {
        registry: RwLock::new(Arc::new(registry)),
        problems: RwLock::new(problems),
        extras: RwLock::new(Vec::new()),
    });

    let router = &mut builder.router;
    router.add("profiles.list", |app: App, _: NoParams| async move {
        list(&app)
    });
    router.add("profiles.get", |app: App, params: IdParams| async move {
        get(&app, &params.id)
    });
    router.add(
        "profiles.validate",
        |app: App, params: YamlParams| async move { validate(&app, &params.yaml) },
    );
    router.add("profiles.save", |app: App, params: YamlParams| async move {
        save(&app, &params.yaml)
    });
    router.add("profiles.delete", |app: App, params: IdParams| async move {
        delete(&app, &params.id)
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::AppConfig;
    use crate::testing;
    use serde_json::{Value, json};

    fn app() -> App {
        let mut builder = AppBuilder::new(AppConfig::in_memory()).unwrap();
        crate::credentials::init(&mut builder);
        crate::inventory::init(&mut builder);
        init(&mut builder);
        builder.build()
    }

    /// A copy does not get the repair of what it was copied from.
    #[tokio::test]
    async fn an_old_copy_of_a_builtin_type_says_what_it_reads_differently_until_it_is_saved() {
        let copy = |id: &str, ping: &str| {
            testing::LAB_IOS
                .replace("id: test_ios", &format!("id: {id}"))
                .replace("'^ping '", ping)
        };
        let replaced = copy("cisco_ios", "'^ping ', '^more '");
        let beside = copy("my_switch", "'^who$'");
        let child = "id: my_child\nextends: linux\nname: Mine\n";
        let mut builder = AppBuilder::new(AppConfig::in_memory()).unwrap();
        for (id, yaml) in [
            ("cisco_ios", replaced.as_str()),
            ("my_switch", beside.as_str()),
            ("my_child", child),
        ] {
            // As the version before this one wrote it: without `gate`.
            builder
                .store()
                .put(
                    COLLECTION,
                    id,
                    &json!({"id": id, "yaml": yaml, "updated_at": 1}),
                )
                .unwrap();
        }
        crate::credentials::init(&mut builder);
        crate::inventory::init(&mut builder);
        init(&mut builder);
        let app = builder.build();

        let list = app.rpc("profiles.list", Value::Null).await.unwrap();
        assert_eq!(list["problems"], json!([]));
        let outdated = list["outdated"].as_array().unwrap();
        let has = |row: &Value, key: &str, line: &str| {
            row[key].as_array().unwrap().iter().any(|one| one == line)
        };
        assert_eq!(
            outdated
                .iter()
                .map(|row| (&row["id"], &row["builtin"], &row["replaces"]))
                .collect::<Vec<_>>(),
            [
                (&json!("cisco_ios"), &json!("cisco_ios"), &json!(true)),
                (&json!("my_switch"), &json!("cisco_ios"), &json!(false)),
            ],
            "one that only extends a built-in type was repaired with it: {list}"
        );
        assert!(
            has(&outdated[0], "reads_more", "more ftp://192.0.2.1/x"),
            "{list}"
        );
        assert!(has(&outdated[1], "reads_less", "ping 192.0.2.1"), "{list}");

        // Somebody has looked at one of them and leaves it as it is.
        app.rpc("profiles.save", json!({"yaml": replaced}))
            .await
            .unwrap();
        let list = app.rpc("profiles.list", Value::Null).await.unwrap();
        let left: Vec<&Value> = list["outdated"]
            .as_array()
            .unwrap()
            .iter()
            .map(|row| &row["id"])
            .collect();
        assert_eq!(left, [&json!("my_switch")]);
    }

    #[tokio::test]
    async fn the_type_of_a_camera_says_that_it_is_one_wherever_it_is_shown() {
        let app = app();
        let listed = app.rpc("profiles.list", Value::Null).await.unwrap();
        let kind_of = |id: &str| {
            listed["profiles"]
                .as_array()
                .unwrap()
                .iter()
                .find(|profile| profile["id"] == id)
                .unwrap()
                .get("kind")
                .cloned()
        };
        assert_eq!(kind_of("dahua_recorder"), Some(json!("recorder")));
        assert_eq!(kind_of("cisco_ios"), None);

        let camera = app
            .rpc("profiles.get", json!({"id": "dahua_camera"}))
            .await
            .unwrap();
        assert_eq!(camera["resolved"]["kind"], "camera");
        let checked = app
            .rpc("profiles.validate", json!({"yaml": camera["yaml"]}))
            .await
            .unwrap();
        assert_eq!(checked["resolved"]["kind"], "camera", "{checked}");
        let switch = app
            .rpc("profiles.get", json!({"id": "cisco_ios"}))
            .await
            .unwrap();
        assert!(switch["resolved"].get("kind").is_none());
    }

    #[tokio::test]
    async fn user_profiles_are_validated_saved_listed_and_deleted() {
        let app = app();
        let mut events = app.subscribe();

        let bad = app
            .rpc(
                "profiles.validate",
                json!({"yaml": "id: Bad Id\ncli:\n  prompt: '(unclosed'\n"}),
            )
            .await
            .unwrap();
        assert_eq!(bad["ok"], false);
        assert!(!bad["problems"].as_array().unwrap().is_empty());
        assert_eq!(
            app.rpc("profiles.save", json!({"yaml": "id: x\nnonsense_key: 1\n"}))
                .await
                .unwrap_err()
                .code,
            "invalid"
        );
        // A rejected profile leaves nothing behind.
        assert_eq!(
            app.rpc("profiles.get", json!({"id": "x"}))
                .await
                .unwrap_err()
                .code,
            "not_found"
        );

        let ok = app
            .rpc("profiles.validate", json!({"yaml": testing::LAB_IOS}))
            .await
            .unwrap();
        assert_eq!(
            (ok["ok"].as_bool(), ok["id"].as_str()),
            (Some(true), Some("test_ios"))
        );
        assert_eq!(ok["resolved"]["config"]["syntax"], "ios");
        assert_eq!(
            app.rpc("profiles.get", json!({"id": "test_ios"}))
                .await
                .unwrap_err()
                .code,
            "not_found",
            "validate must not register"
        );

        let saved = app
            .rpc("profiles.save", json!({"yaml": testing::LAB_IOS}))
            .await
            .unwrap();
        assert_eq!(
            (saved["origin"].as_str(), saved["resolved"]["name"].as_str()),
            (Some("user"), Some("Test IOS"))
        );
        assert!(
            saved["yaml"]
                .as_str()
                .unwrap()
                .contains("terminal length 0")
        );
        assert!(
            platform(&app, "test_ios")
                .unwrap()
                .policy
                .is_read_only("show version")
        );

        // A child of a user profile, saved afterwards.
        let child = "id: test_ios_child\nextends: test_ios\nname: Child\n";
        app.rpc("profiles.save", json!({"yaml": child}))
            .await
            .unwrap();
        assert_eq!(
            platform(&app, "test_ios_child")
                .unwrap()
                .profile
                .config
                .running,
            "show running-config"
        );

        app.rpc(
            "devices.create",
            json!({"name": "sw1", "address": "10.0.0.1", "profile": "test_ios"}),
        )
        .await
        .unwrap();
        let listed = app.rpc("profiles.list", Value::Null).await.unwrap();
        let row = listed["profiles"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["id"] == "test_ios")
            .unwrap();
        assert_eq!(
            (
                row["devices"].as_u64(),
                row["overrides_builtin"].as_bool(),
                row["can_configure"].as_bool()
            ),
            (Some(1), Some(false), Some(true))
        );

        // The parent cannot go while a child extends it.
        assert_eq!(
            app.rpc("profiles.delete", json!({"id": "test_ios"}))
                .await
                .unwrap_err()
                .code,
            "conflict"
        );
        app.rpc("profiles.delete", json!({"id": "test_ios_child"}))
            .await
            .unwrap();
        let deleted = app
            .rpc("profiles.delete", json!({"id": "test_ios"}))
            .await
            .unwrap();
        assert_eq!(
            (
                deleted["restored_builtin"].as_bool(),
                deleted["devices_affected"].as_u64()
            ),
            (Some(false), Some(1))
        );
        assert_eq!(
            app.rpc("profiles.delete", json!({"id": "test_ios"}))
                .await
                .unwrap_err()
                .code,
            "not_found"
        );

        let mut changes = Vec::new();
        while let Ok(event) = events.try_recv() {
            if event.topic == "profiles.changed" {
                changes.push(event.payload["change"].as_str().unwrap().to_string());
            }
        }
        assert_eq!(changes, ["created", "created", "deleted", "deleted"]);
    }

    /// Whoever wrote a type that an upgrade no longer takes has to be told what
    /// to write instead, and to be given his text back to write it in. Until he
    /// has, a built-in type of the same name must not be shown as his.
    #[tokio::test]
    async fn a_type_that_does_not_load_any_more_is_named_opened_as_written_and_repaired() {
        let broken = |id: &str| {
            testing::LAB_IOS
                .replace("id: test_ios", &format!("id: {id}"))
                .replace(
                    "['terminal length 0']",
                    "['terminal length 0', 'write erase']",
                )
        };
        let mut builder = AppBuilder::new(AppConfig::in_memory()).unwrap();
        for id in ["my_switch", "cisco_ios"] {
            builder
                .store()
                .put(
                    COLLECTION,
                    id,
                    &json!({"id": id, "yaml": broken(id), "updated_at": 7}),
                )
                .unwrap();
        }
        crate::credentials::init(&mut builder);
        crate::inventory::init(&mut builder);
        init(&mut builder);
        let app = builder.build();

        let list = app.rpc("profiles.list", Value::Null).await.unwrap();
        let problems = list["problems"].as_array().unwrap();
        assert_eq!(problems.len(), 2, "{problems:?}");
        for problem in problems {
            assert_eq!(problem["origin"], "user");
            let said = problem["problems"][0].as_str().unwrap();
            assert!(said.contains("cli.init[1]: `write erase`"), "{said}");
        }
        let why = platform(&app, "my_switch").unwrap_err();
        assert!(why.message.contains("`write erase`"), "{why:?}");

        for id in ["my_switch", "cisco_ios"] {
            let opened = app.rpc("profiles.get", json!({"id": id})).await.unwrap();
            assert_eq!(opened["yaml"], broken(id));
            assert_eq!(opened["origin"], "user");
            assert_eq!(opened["resolved"], Value::Null);
            assert_eq!(opened["updated_at"], 7);
        }

        let repaired = broken("my_switch").replace(", 'write erase'", "");
        let saved = app
            .rpc("profiles.save", json!({"yaml": repaired}))
            .await
            .unwrap();
        assert_eq!(saved["resolved"]["id"], "my_switch");
        app.rpc("profiles.delete", json!({"id": "cisco_ios"}))
            .await
            .unwrap();
        let list = app.rpc("profiles.list", Value::Null).await.unwrap();
        assert_eq!(list["problems"], json!([]));
        assert!(platform(&app, "my_switch").is_ok());
    }

    #[tokio::test]
    async fn user_profiles_survive_a_restart_in_dependency_order() {
        let dir = tempfile::tempdir().unwrap();
        {
            let mut builder = AppBuilder::new(AppConfig::at(dir.path())).unwrap();
            init(&mut builder);
            let app = builder.build();
            // Saved child-first alphabetically: `a_child` extends `z_parent`.
            save(
                &app,
                &testing::LAB_IOS.replace("id: test_ios", "id: z_parent"),
            )
            .unwrap();
            save(&app, "id: a_child\nextends: z_parent\nname: Child\n").unwrap();
        }
        let mut builder = AppBuilder::new(AppConfig::at(dir.path())).unwrap();
        init(&mut builder);
        let app = builder.build();
        assert_eq!(
            platform(&app, "a_child").unwrap().profile.cli.init,
            vec!["terminal length 0".to_string()]
        );
        assert!(
            problems(&app)
                .iter()
                .all(|problem| problem.origin == Origin::Builtin),
            "{:?}",
            problems(&app)
        );
    }

    #[tokio::test]
    async fn feature_crates_can_ship_profiles_that_users_override_but_cannot_delete() {
        let mut builder = AppBuilder::new(AppConfig::in_memory()).unwrap();
        init(&mut builder);
        register(
            &mut builder,
            &testing::LAB_IOS.replace("id: test_ios", "id: shipped_ios"),
        );
        let app = builder.build();
        assert_eq!(
            platform(&app, "shipped_ios").unwrap().origin,
            Origin::Builtin
        );
        assert_eq!(delete(&app, "shipped_ios").unwrap_err().code, "invalid");

        // A user override wins, survives a rebuild, and deleting it restores the shipped one.
        let custom = testing::LAB_IOS
            .replace("id: test_ios", "id: shipped_ios")
            .replace("name: Test IOS", "name: Mine");
        save(&app, &custom).unwrap();
        save(&app, testing::LAB_IOS).unwrap();
        assert_eq!(platform(&app, "shipped_ios").unwrap().profile.name, "Mine");
        let listed = list(&app).unwrap();
        assert!(
            listed
                .profiles
                .iter()
                .any(|row| row.summary.id == "shipped_ios" && row.overrides_builtin)
        );
        assert!(delete(&app, "shipped_ios").unwrap().restored_builtin);
        assert_eq!(
            platform(&app, "shipped_ios").unwrap().profile.name,
            "Test IOS"
        );
    }
}
