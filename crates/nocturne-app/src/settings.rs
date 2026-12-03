//! User settings: small JSON documents, one per section.
//!
//! A module declares its section with defaults at init time
//! ([`declare`]); reads merge what the user stored over those defaults, so a
//! setting added in a later version simply appears with its default value.
//!
//! A write reads what is stored, merges its keys in and stores the result.
//! Writes are therefore made one at a time ([`set_value`], [`update`]): two
//! that both read before either stored would leave only the second, and the
//! first caller would have been told its keys were kept.

use std::collections::BTreeMap;

use parking_lot::{Mutex, RwLock};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::app::{App, AppBuilder, NoParams};
use crate::error::{AppError, AppResult};

#[derive(Default)]
pub struct SettingsState {
    defaults: RwLock<BTreeMap<String, Value>>,
    checks: RwLock<BTreeMap<String, Vec<WriteCheck>>>,
    /// Held from reading what a section holds until what was stored in it
    /// is announced. RPC handlers run on several workers at once, and the
    /// announcements go out in the order the writes were made.
    writing: Mutex<()>,
}

/// What a section's owner says about a write before anything of it is
/// stored. It is handed the patch exactly as it was sent — the keys being
/// changed, not the section — so that a value stored wrong before the check
/// existed never blocks a write that puts something else right. `Err`
/// refuses the whole write, and is what the caller is answered with.
pub type WriteCheck = fn(&Value) -> AppResult<()>;

/// Have every write to `section` checked before it is stored. Without one,
/// `set_value` stores any JSON object, and a value of the wrong kind is only
/// found when the section is next read as its type.
pub fn check_writes(builder: &mut AppBuilder, section: &str, check: WriteCheck) {
    builder
        .get::<SettingsState>()
        .checks
        .write()
        .entry(section.to_string())
        .or_default()
        .push(check);
}

/// Register a section and its default values (a JSON object).
///
/// Two modules may share a section — the change pipeline and the assistant
/// both have something to say about autonomy — so declaring is a merge, not a
/// replacement: keys a previous module declared are kept, and new ones are
/// added. Otherwise whichever module happened to start last would silently
/// decide the whole section, and settings nobody declared would read as
/// missing.
pub fn declare<T: Serialize>(builder: &mut AppBuilder, section: &str, defaults: &T) {
    let value = serde_json::to_value(defaults).unwrap_or(Value::Null);
    let state = builder.get::<SettingsState>();
    let mut defaults = state.defaults.write();
    match defaults.get_mut(section) {
        // `merge` lets the patch win; here the module already registered does,
        // so the arguments are the other way round.
        Some(existing) => *existing = merge(value, existing.clone()),
        None => {
            defaults.insert(section.to_string(), value);
        }
    }
}

/// Read a section as a typed value (stored values over defaults).
pub fn get<T: DeserializeOwned>(app: &App, section: &str) -> AppResult<T> {
    let merged = get_value(app, section)?;
    serde_json::from_value(merged).map_err(|err| {
        AppError::internal(format!(
            "settings section `{section}` cannot be read: {err}"
        ))
    })
}

pub fn get_value(app: &App, section: &str) -> AppResult<Value> {
    let state = app.state::<SettingsState>();
    let defaults = state
        .defaults
        .read()
        .get(section)
        .cloned()
        .ok_or_else(|| AppError::not_found(format!("settings section `{section}`")))?;
    let stored: Option<Value> = app.store().kv_get(&key(section))?;
    Ok(match stored {
        Some(stored) => merge(defaults, stored),
        None => defaults,
    })
}

/// Replace the given keys of a section (a partial update) and announce it.
pub fn set_value(app: &App, section: &str, patch: Value) -> AppResult<Value> {
    if !patch.is_object() {
        return Err(AppError::invalid(
            "settings are updated with a JSON object of the keys to change",
        ));
    }
    let state = app.state::<SettingsState>();
    let defaults = defaults_of(&state, section)?;
    // The patch as it was sent, before anything stored is read: a write
    // that is refused leaves nothing of itself behind.
    run_checks(&state, section, &patch)?;
    let _writing = state.writing.lock();
    let stored = stored_of(app, section)?;
    store(app, section, defaults, stored, patch)
}

/// Decide what to change from what a section holds, and store that change
/// with no other write to the section in between.
///
/// `decide` is handed the section as [`get_value`] reads it and returns the
/// keys to change, or `None` to change nothing — then nothing is stored or
/// announced. Whatever it concludes from what it was handed (that a switch
/// moved, so the move belongs in the audit trail) is therefore still true
/// of what is stored when this returns. The section's checks
/// ([`check_writes`]) judge the patch it decides on. Every settings write
/// waits while it runs: it must be quick, and must not write settings.
pub fn update(
    app: &App,
    section: &str,
    decide: impl FnOnce(&Value) -> AppResult<Option<Value>>,
) -> AppResult<Value> {
    let state = app.state::<SettingsState>();
    let defaults = defaults_of(&state, section)?;
    let _writing = state.writing.lock();
    let stored = stored_of(app, section)?;
    let current = merge(defaults.clone(), stored.clone());
    let Some(patch) = decide(&current)? else {
        return Ok(current);
    };
    if !patch.is_object() {
        return Err(AppError::internal(format!(
            "a change to the settings section `{section}` was not an object of the keys to change"
        )));
    }
    run_checks(&state, section, &patch)?;
    store(app, section, defaults, stored, patch)
}

fn defaults_of(state: &SettingsState, section: &str) -> AppResult<Value> {
    state
        .defaults
        .read()
        .get(section)
        .cloned()
        .ok_or_else(|| AppError::not_found(format!("settings section `{section}`")))
}

fn run_checks(state: &SettingsState, section: &str, patch: &Value) -> AppResult<()> {
    let checks = state
        .checks
        .read()
        .get(section)
        .cloned()
        .unwrap_or_default();
    for check in checks {
        check(patch)?;
    }
    Ok(())
}

fn stored_of(app: &App, section: &str) -> AppResult<Value> {
    Ok(app
        .store()
        .kv_get(&key(section))?
        .unwrap_or_else(|| Value::Object(Default::default())))
}

/// Store `patch` over what was read as `stored`, and announce the section
/// as it now reads. Called with `writing` held.
fn store(
    app: &App,
    section: &str,
    defaults: Value,
    stored: Value,
    patch: Value,
) -> AppResult<Value> {
    let stored = merge(stored, patch);
    app.store().kv_set(&key(section), &stored)?;
    let merged = merge(defaults, stored);
    app.publish(
        "settings.changed",
        &serde_json::json!({"section": section, "value": merged}),
    );
    Ok(merged)
}

fn key(section: &str) -> String {
    format!("settings.{section}")
}

/// Objects merge key by key; anything else is replaced by the patch.
fn merge(base: Value, patch: Value) -> Value {
    match (base, patch) {
        (Value::Object(mut base), Value::Object(patch)) => {
            for (key, value) in patch {
                let merged = match base.remove(&key) {
                    Some(existing) => merge(existing, value),
                    None => value,
                };
                base.insert(key, merged);
            }
            Value::Object(base)
        }
        (_, patch) => patch,
    }
}

#[derive(Deserialize)]
struct SectionParams {
    section: String,
}

#[derive(Deserialize)]
struct SetParams {
    section: String,
    value: Value,
}

pub fn init(builder: &mut AppBuilder) {
    builder.state(SettingsState::default());
    builder.router.add(
        "settings.get",
        |app: App, params: SectionParams| async move { get_value(&app, &params.section) },
    );
    builder
        .router
        .add("settings.set", |app: App, params: SetParams| async move {
            set_value(&app, &params.section, params.value)
        });
    builder
        .router
        .add("settings.all", |app: App, _: NoParams| async move {
            let sections: Vec<String> = app
                .state::<SettingsState>()
                .defaults
                .read()
                .keys()
                .cloned()
                .collect();
            let mut all = serde_json::Map::new();
            for section in sections {
                all.insert(section.clone(), get_value(&app, &section)?);
            }
            Ok(Value::Object(all))
        });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::AppConfig;
    use serde_json::json;

    #[derive(Serialize, Deserialize, Debug, PartialEq)]
    struct General {
        theme: String,
        density: String,
        nested: Nested,
    }

    #[derive(Serialize, Deserialize, Debug, PartialEq)]
    struct Nested {
        a: u32,
        b: u32,
    }

    #[tokio::test]
    async fn two_modules_can_declare_one_section() {
        let mut builder = AppBuilder::new(AppConfig::in_memory()).unwrap();
        init(&mut builder);
        // What one module knows about the section...
        declare(&mut builder, "shared", &json!({"autonomy": "draft"}));
        // ...and what another knows, including its own view of a shared key.
        declare(
            &mut builder,
            "shared",
            &json!({"autonomy": "lab", "max_steps": 40}),
        );
        let app = builder.build();

        let value = get_value(&app, "shared").unwrap();
        assert_eq!(
            value["max_steps"], 40,
            "the later module's own keys are there"
        );
        assert_eq!(
            value["autonomy"], "draft",
            "a key already declared is not overwritten"
        );
    }

    #[tokio::test]
    async fn a_section_can_refuse_a_write_and_then_nothing_of_it_is_stored() {
        let mut builder = AppBuilder::new(AppConfig::in_memory()).unwrap();
        init(&mut builder);
        declare(
            &mut builder,
            "general",
            &json!({"theme": "night", "retries": 3}),
        );
        check_writes(&mut builder, "general", |patch| {
            match patch.get("retries") {
                Some(retries) if !retries.is_u64() => {
                    Err(AppError::invalid("`retries` must be a whole number")
                        .with_details(json!({"key": "retries"})))
                }
                _ => Ok(()),
            }
        });
        let app = builder.build();
        let mut events = app.subscribe();

        let refused = app
            .rpc(
                "settings.set",
                json!({"section": "general", "value": {"theme": "day", "retries": 2.5}}),
            )
            .await
            .unwrap_err();
        assert_eq!(refused.code, "invalid");
        assert_eq!(refused.details, Some(json!({"key": "retries"})));
        assert_eq!(
            get_value(&app, "general").unwrap(),
            json!({"theme": "night", "retries": 3}),
            "neither key of the refused write"
        );
        assert!(
            events.try_recv().is_err(),
            "nothing changed, so nothing is announced"
        );

        app.rpc(
            "settings.set",
            json!({"section": "general", "value": {"retries": 5}}),
        )
        .await
        .unwrap();
        assert_eq!(get_value(&app, "general").unwrap()["retries"], 5);
    }

    #[tokio::test]
    async fn an_update_is_decided_from_what_is_stored_and_judged_like_any_write() {
        let mut builder = AppBuilder::new(AppConfig::in_memory()).unwrap();
        init(&mut builder);
        declare(&mut builder, "general", &json!({"items": [], "retries": 3}));
        check_writes(&mut builder, "general", |patch| {
            match patch.get("retries") {
                Some(retries) if !retries.is_u64() => {
                    Err(AppError::invalid("`retries` must be a whole number"))
                }
                _ => Ok(()),
            }
        });
        let app = builder.build();
        let mut events = app.subscribe();

        // Nothing to change: nothing stored, nothing announced.
        let unchanged = update(&app, "general", |current| {
            assert_eq!(current["retries"], 3, "handed the section as it reads");
            Ok(None)
        })
        .unwrap();
        assert_eq!(unchanged, json!({"items": [], "retries": 3}));
        assert!(events.try_recv().is_err());

        // A change worked out from what is there.
        let appended = update(&app, "general", |current| {
            let mut items = current["items"].as_array().cloned().unwrap_or_default();
            items.push(json!("a"));
            Ok(Some(json!({ "items": items })))
        })
        .unwrap();
        assert_eq!(appended, json!({"items": ["a"], "retries": 3}));
        assert_eq!(events.try_recv().unwrap().topic, "settings.changed");

        // The section's checks judge what was decided, and neither their
        // refusal nor the decider's own leaves anything behind.
        let refused = update(&app, "general", |_| Ok(Some(json!({"retries": 2.5}))));
        assert_eq!(refused.unwrap_err().code, "invalid");
        let declined = update(&app, "general", |_| Err(AppError::conflict("not now")));
        assert_eq!(declined.unwrap_err().code, "conflict");
        assert_eq!(
            get_value(&app, "general").unwrap(),
            json!({"items": ["a"], "retries": 3})
        );
        assert!(events.try_recv().is_err());
    }

    #[tokio::test(flavor = "multi_thread", worker_threads = 4)]
    async fn writes_to_one_section_at_the_same_moment_are_all_kept() {
        const WRITERS: usize = 8;
        let mut builder = AppBuilder::new(AppConfig::in_memory()).unwrap();
        init(&mut builder);
        declare(&mut builder, "labs", &json!({}));
        let app = builder.build();

        // Each trial is eight callers released at once, each with a key of
        // its own: a script, or a field that commits on blur while a click
        // in the same section sends another write.
        for trial in 0..40 {
            let start = std::sync::Arc::new(tokio::sync::Barrier::new(WRITERS));
            let writers: Vec<_> = (0..WRITERS)
                .map(|writer| {
                    let (app, start) = (app.clone(), start.clone());
                    let key = format!("t{trial}w{writer}");
                    tokio::spawn(async move {
                        let mut patch = serde_json::Map::new();
                        patch.insert(key.clone(), json!(writer));
                        start.wait().await;
                        let answer = app
                            .rpc("settings.set", json!({"section": "labs", "value": patch}))
                            .await
                            .unwrap();
                        (key, answer)
                    })
                })
                .collect();
            let mut keys = Vec::new();
            for writer in writers {
                let (key, answer) = writer.await.unwrap();
                assert!(answer.get(&key).is_some(), "{key} in {answer}");
                keys.push(key);
            }
            let stored = get_value(&app, "labs").unwrap();
            for key in keys {
                assert!(
                    stored.get(&key).is_some(),
                    "trial {trial}: the caller was told `{key}` was stored, and it is gone: {stored}"
                );
            }
        }
    }

    #[tokio::test]
    async fn stored_values_overlay_defaults() {
        let mut builder = AppBuilder::new(AppConfig::in_memory()).unwrap();
        init(&mut builder);
        declare(
            &mut builder,
            "general",
            &General {
                theme: "night".into(),
                density: "compact".into(),
                nested: Nested { a: 1, b: 2 },
            },
        );
        let app = builder.build();

        let general: General = get(&app, "general").unwrap();
        assert_eq!(general.theme, "night");

        let mut events = app.subscribe();
        let updated = app
            .rpc(
                "settings.set",
                json!({"section": "general", "value": {"theme": "day", "nested": {"b": 9}}}),
            )
            .await
            .unwrap();
        assert_eq!(
            updated,
            json!({"theme": "day", "density": "compact", "nested": {"a": 1, "b": 9}})
        );
        assert_eq!(events.recv().await.unwrap().topic, "settings.changed");
        assert_eq!(
            get::<General>(&app, "general").unwrap().nested,
            Nested { a: 1, b: 9 }
        );

        assert_eq!(
            app.rpc("settings.get", json!({"section": "nope"}))
                .await
                .unwrap_err()
                .code,
            "not_found"
        );
        assert_eq!(
            app.rpc("settings.set", json!({"section": "general", "value": 3}))
                .await
                .unwrap_err()
                .code,
            "invalid"
        );
        assert!(app.rpc("settings.all", Value::Null).await.unwrap()["general"].is_object());
    }
}
