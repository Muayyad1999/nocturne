//! The vault over RPC: what it is, unlocking and locking it, and the master
//! password.
//!
//! Two rules run through all of it. What somebody typed into a password field
//! appears nowhere — not in an error, a log line, an event or the audit trail,
//! right or wrong: a wrong password is very often the right one for something
//! else. And every password that is tried takes a turn ([`super::attempts`])
//! and is recorded when it was wrong, whichever method it came through.

use serde_json::{Map, Value, json};
use zeroize::Zeroizing;

use super::attempts::Turn;
use super::{MIN_PASSWORD, Vault, VaultState, VaultStatus, is_wrong_password, too_short};
use crate::app::{App, NoParams, Router};
use crate::error::{AppError, AppResult};

pub(crate) fn register(router: &mut Router) {
    router.add("vault.state", |app: App, _: NoParams| async move {
        Ok(app.vault().status())
    });
    router.add("vault.unlock", |app: App, params: Value| async move {
        unlock(&app, params).await
    });
    router.add("vault.lock", |app: App, _: NoParams| async move {
        match app.vault().lock() {
            VaultState::Open => {
                return Err(AppError::invalid(
                    "set a master password first; without one there is nothing to lock",
                ));
            }
            // Pressed twice, or on two screens: it is what was asked for.
            VaultState::Locked => {}
            VaultState::Unlocked => {
                app.audit(
                    "vault.lock",
                    None,
                    "Locked the credential vault",
                    Value::Null,
                );
                app.publish("vault.changed", &app.vault().status());
            }
        }
        Ok(app.vault().status())
    });
    router.add("vault.set_password", |app: App, params: Value| async move {
        set_password(&app, params).await
    });
}

// ---------------------------------------------------------------- parameters

/// A refusal that names the parameter it is about in `details.field`, so that
/// a form can show it beside that field.
fn refused(field: &'static str, message: impl Into<String>) -> AppError {
    AppError::invalid(message).with_details(json!({ "field": field }))
}

/// The parameters of `method`, which takes the ones in `known` and no other.
///
/// Read by hand instead of derived, for two reasons. What serde says about a
/// parameter it cannot use quotes it ("invalid type: integer `12345678`"),
/// and these are passwords. And a name that is not known is refused rather
/// than ignored: `{"current": …, "nwe": …}` used to read as "no new password",
/// which took the old one away.
fn named(method: &str, known: &[&str], params: Value) -> AppResult<Map<String, Value>> {
    let takes = || {
        let names: Vec<String> = known.iter().map(|name| format!("`{name}`")).collect();
        names.join(", ")
    };
    let Value::Object(given) = params else {
        return Err(AppError::invalid(format!(
            "`{method}` takes an object with {}",
            takes()
        )));
    };
    // The name is not repeated either: what stands where a name belongs may
    // be the password itself.
    if given.keys().any(|name| !known.contains(&name.as_str())) {
        return Err(AppError::invalid(format!(
            "`{method}` takes {} and nothing else, and something else was sent; nothing was done",
            takes()
        )));
    }
    Ok(given)
}

/// The password given as `field`; `null` is the same as leaving it out.
fn password(
    given: &mut Map<String, Value>,
    field: &'static str,
) -> AppResult<Option<Zeroizing<String>>> {
    match given.remove(field) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(text)) => Ok(Some(Zeroizing::new(text))),
        Some(_) => Err(refused(field, format!("`{field}` has to be text"))),
    }
}

/// What `vault.set_password` was asked to do.
enum Change {
    To(Zeroizing<String>),
    Remove,
}

fn change(mut given: Map<String, Value>) -> AppResult<(Option<Zeroizing<String>>, Change)> {
    // An empty field is one nobody has filled in, not a guess.
    let current = password(&mut given, "current")?.filter(|current| !current.is_empty());
    let new = password(&mut given, "new")?;
    let remove = match given.remove("remove") {
        None | Some(Value::Null) => false,
        Some(Value::Bool(remove)) => remove,
        Some(_) => return Err(refused("remove", "`remove` has to be `true` or `false`")),
    };
    let change = match (new, remove) {
        (Some(_), true) => {
            return Err(refused(
                "remove",
                "`new` sets a master password and `remove` takes it away: say one of them, not both",
            ));
        }
        (None, true) => Change::Remove,
        (Some(new), false) if new.is_empty() => {
            return Err(refused(
                "new",
                "the new master password is empty; to take the master password away, say `remove: true`",
            ));
        }
        (Some(new), false) if new.chars().count() < MIN_PASSWORD => return Err(too_short()),
        (Some(new), false) => Change::To(new),
        (None, false) => {
            return Err(refused(
                "new",
                "say what to do: `new` sets or changes the master password, `remove: true` takes it away",
            ));
        }
    };
    Ok((current, change))
}

// ------------------------------------------------------------------- methods

async fn unlock(app: &App, params: Value) -> AppResult<VaultStatus> {
    let mut given = named("vault.unlock", &["password"], params)?;
    let password = password(&mut given, "password")?
        .filter(|password| !password.is_empty())
        .ok_or_else(|| refused("password", "enter the master password"))?;
    attempt(
        app,
        "vault.unlock",
        move |vault| vault.unlock(&password),
        |_, _| {},
    )
    .await
}

async fn set_password(app: &App, params: Value) -> AppResult<VaultStatus> {
    let given = named("vault.set_password", &["current", "new", "remove"], params)?;
    let (current, change) = change(given)?;
    let sets = matches!(change, Change::To(_));
    attempt(
        app,
        "vault.set_password",
        move |vault| {
            let new = match &change {
                Change::To(new) => Some(new.as_str()),
                Change::Remove => None,
            };
            vault.set_password(current.as_ref().map(|current| current.as_str()), new)
        },
        move |app, before| {
            // What happened, for whoever reads the trail by machine: the
            // sentence says "set" for a first password and a new one alike.
            let (change, sentence) = match (before, sets) {
                (VaultState::Open, true) => ("set", "Set the master password"),
                (VaultState::Open, false) => (
                    "unchanged",
                    "Asked to remove the master password, and there was none",
                ),
                (_, true) => ("changed", "Set the master password"),
                (_, false) => ("removed", "Removed the master password"),
            };
            app.audit(
                "vault.set_password",
                None,
                sentence,
                json!({ "change": change }),
            );
        },
    )
    .await
}

/// Take a turn, and let `check` try the password it holds. `check` answers
/// with the state the vault was in until then, and `done` records what the
/// right password was for, given that state.
///
/// The check and everything that has to be said about it run on a task of
/// their own. The caller may be gone by then — a browser is closed, a request
/// times out — and would leave behind an open vault nobody was told about, or
/// a wrong password nobody recorded.
async fn attempt(
    app: &App,
    method: &'static str,
    check: impl FnOnce(&Vault) -> AppResult<VaultState> + Send + 'static,
    done: impl FnOnce(&App, VaultState) + Send + 'static,
) -> AppResult<VaultStatus> {
    let mut turn = app.vault().attempts().turn().await?;
    let app = app.clone();
    let finished = tokio::spawn(async move {
        let vault = app.vault().clone();
        // The key derivation keeps a processor busy for a while, which is no
        // work for a thread that everything else is waiting for.
        let checked = tokio::task::spawn_blocking(move || check(&vault))
            .await
            .map_err(|_| could_not_check())?;
        let before = match checked {
            Ok(before) => before,
            Err(err) if !is_wrong_password(&err) => return Err(err),
            Err(err) => return Err(wrong(&app, method, &mut turn, err)),
        };
        turn.right();
        if before == VaultState::Locked {
            app.audit(
                "vault.unlock",
                None,
                "Unlocked the credential vault",
                json!({ "method": method }),
            );
        }
        done(&app, before);
        // What it is now, which somebody may have changed again since.
        let status = app.vault().status();
        app.publish("vault.changed", &status);
        Ok(status)
    });
    finished.await.map_err(|_| could_not_check())?
}

/// Record a wrong password, and say how long the next one will wait.
fn wrong(app: &App, method: &str, turn: &mut Turn, err: AppError) -> AppError {
    let wait = turn.wrong();
    app.audit(
        "vault.wrong_password",
        None,
        "Refused a wrong password for the credential vault",
        json!({ "method": method }),
    );
    match (wait.as_millis() as u64, err.details.clone()) {
        (wait @ 1.., Some(mut details)) => {
            // For the dialog, which can then say why the next answer takes
            // longer instead of just taking longer.
            details["retry_in_ms"] = json!(wait);
            err.with_details(details)
        }
        _ => err,
    }
}

/// The check itself broke. Without the reason, which nobody has written with
/// a password in mind.
fn could_not_check() -> AppError {
    AppError::internal("the master password could not be checked")
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;
    use crate::app::{AppBuilder, AppConfig};

    /// An application on a directory, which is returned so that it outlives
    /// the application, and one that keeps everything in memory.
    fn app_on_disk() -> (tempfile::TempDir, App) {
        let dir = tempfile::tempdir().unwrap();
        let app = app(AppConfig::at(dir.path()));
        (dir, app)
    }

    fn app(config: AppConfig) -> App {
        let mut builder = AppBuilder::new(config).unwrap();
        crate::settings::init(&mut builder);
        crate::system::init(&mut builder);
        builder.build()
    }

    async fn call(app: &App, method: &str, params: Value) -> AppResult<Value> {
        app.rpc(method, params).await
    }

    async fn state(app: &App) -> String {
        let status = call(app, "vault.state", Value::Null).await.unwrap();
        status["state"].as_str().unwrap().to_string()
    }

    async fn locked_with(app: &App, password: &str) {
        call(app, "vault.set_password", json!({ "new": password }))
            .await
            .unwrap();
        call(app, "vault.lock", Value::Null).await.unwrap();
        assert_eq!(state(app).await, "locked");
    }

    /// The audit entries of one action, oldest first.
    async fn audited(app: &App, action: &str) -> Vec<Value> {
        let audit = call(app, "audit.list", json!({ "text": action }))
            .await
            .unwrap();
        let mut entries: Vec<Value> = audit["entries"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|entry| entry["source"] == action)
            .cloned()
            .collect();
        entries.reverse();
        entries
    }

    #[tokio::test]
    async fn a_master_password_locks_the_vault_and_opens_it_again() {
        for app in [app(AppConfig::in_memory()), app_on_disk().1] {
            // Nothing to lock until there is one.
            let refused = call(&app, "vault.lock", Value::Null).await.unwrap_err();
            assert_eq!(refused.code, "invalid");

            let set = call(&app, "vault.set_password", json!({"new": "correct horse"}))
                .await
                .unwrap();
            assert_eq!(set["state"], "unlocked");
            app.vault().put("a", "secret").unwrap();
            assert_eq!(
                call(&app, "vault.lock", Value::Null).await.unwrap()["state"],
                "locked"
            );
            let refused = app.vault().get("a").unwrap_err();
            assert_eq!(refused.code, "unauthorized");
            assert!(refused.is_vault_locked(), "{refused:?}");

            let wrong = call(&app, "vault.unlock", json!({"password": "wrong horse"}))
                .await
                .unwrap_err();
            assert_eq!(wrong.code, "unauthorized");
            assert_eq!(wrong.message, "that is not the master password");
            assert!(!wrong.is_vault_locked(), "a password was tried");
            assert_eq!(state(&app).await, "locked");

            let unlocked = call(&app, "vault.unlock", json!({"password": "correct horse"}))
                .await
                .unwrap();
            assert_eq!(unlocked["state"], "unlocked");
            assert_eq!(app.vault().get("a").unwrap().unwrap().as_str(), "secret");
        }
    }

    #[tokio::test]
    async fn the_state_says_since_when_and_one_locking_is_told_from_the_next() {
        let app = app(AppConfig::in_memory());
        let mut events = app.subscribe();
        call(&app, "vault.set_password", json!({"new": "correct horse"}))
            .await
            .unwrap();
        let mut since = Vec::new();
        for _ in 0..2 {
            tokio::time::sleep(Duration::from_millis(3)).await;
            let locked = call(&app, "vault.lock", Value::Null).await.unwrap();
            since.push(locked["since"].as_i64().unwrap());
            // Pressed again, it is still the same locking.
            tokio::time::sleep(Duration::from_millis(3)).await;
            assert_eq!(call(&app, "vault.lock", Value::Null).await.unwrap(), locked);
            assert_eq!(
                call(&app, "vault.state", Value::Null).await.unwrap(),
                locked
            );
            call(&app, "vault.unlock", json!({"password": "correct horse"}))
                .await
                .unwrap();
        }
        assert!(since[0] < since[1], "{since:?}");
        assert_eq!(audited(&app, "vault.lock").await.len(), 2);

        let mut said = Vec::new();
        while let Ok(event) = events.try_recv() {
            if event.topic == "vault.changed" {
                said.push(event.payload["state"].as_str().unwrap().to_string());
                assert!(event.payload["since"].is_i64(), "{event:?}");
            }
        }
        assert_eq!(
            said,
            ["unlocked", "locked", "unlocked", "locked", "unlocked"]
        );
    }

    #[tokio::test]
    async fn what_waits_for_the_vault_goes_on_when_it_is_opened() {
        let app = app(AppConfig::in_memory());
        // Usable: nobody waits.
        app.vault().opened().await;
        locked_with(&app, "correct horse").await;

        let waiting = {
            let app = app.clone();
            tokio::spawn(async move { app.vault().opened().await })
        };
        call(&app, "vault.unlock", json!({"password": "wrong horse"}))
            .await
            .unwrap_err();
        tokio::time::sleep(Duration::from_millis(20)).await;
        assert!(!waiting.is_finished(), "a wrong password opens nothing");
        call(&app, "vault.unlock", json!({"password": "correct horse"}))
            .await
            .unwrap();
        tokio::time::timeout(Duration::from_secs(5), waiting)
            .await
            .expect("it goes on")
            .unwrap();
    }

    #[tokio::test]
    async fn a_misspelled_parameter_does_not_take_the_password_away() {
        let (_dir, app) = app_on_disk();
        call(&app, "vault.set_password", json!({"new": "correct horse"}))
            .await
            .unwrap();
        for params in [
            json!({"current": "correct horse", "nwe": "battery staple"}),
            json!({"current": "correct horse", "New": "battery staple"}),
            json!({"current": "correct horse", "new_password": "battery staple"}),
            json!({"current": "correct horse", "remove": true, "force": true}),
            // Nothing said about what to do is not a removal either.
            json!({"current": "correct horse"}),
            json!({"current": "correct horse", "new": null}),
            json!({"current": "correct horse", "remove": false}),
            json!({}),
        ] {
            let refused = call(&app, "vault.set_password", params.clone())
                .await
                .unwrap_err();
            assert_eq!(refused.code, "invalid", "{params}: {refused}");
            assert_eq!(state(&app).await, "unlocked", "{params}");
        }
        // And it is still the one it was.
        call(&app, "vault.lock", Value::Null).await.unwrap();
        call(&app, "vault.unlock", json!({"password": "correct horse"}))
            .await
            .unwrap();
    }

    #[tokio::test]
    async fn taking_the_master_password_away_has_to_be_said_and_a_refusal_names_its_field() {
        let app = app(AppConfig::in_memory());
        call(&app, "vault.set_password", json!({"new": "correct horse"}))
            .await
            .unwrap();
        for (params, field) in [
            (json!({"current": "correct horse", "new": ""}), "new"),
            (json!({"current": "correct horse", "new": "short"}), "new"),
            (json!({"current": "correct horse"}), "new"),
            (
                json!({"current": "correct horse", "new": "battery staple", "remove": true}),
                "remove",
            ),
            (
                json!({"current": "correct horse", "remove": "yes"}),
                "remove",
            ),
            // Asked of the right field, with nothing in the one that proves it.
            (json!({"remove": true}), "current"),
            (json!({"current": "", "new": "battery staple"}), "current"),
        ] {
            let refused = call(&app, "vault.set_password", params.clone())
                .await
                .unwrap_err();
            assert_eq!(refused.code, "invalid", "{params}");
            assert_eq!(refused.details.unwrap()["field"], field, "{params}");
        }
        assert_eq!(state(&app).await, "unlocked");
        assert!(audited(&app, "vault.wrong_password").await.is_empty());

        let removed = call(
            &app,
            "vault.set_password",
            json!({"current": "correct horse", "remove": true}),
        )
        .await
        .unwrap();
        assert_eq!(removed["state"], "open");
    }

    #[tokio::test]
    async fn the_password_can_be_changed_on_a_locked_vault_by_who_knows_it() {
        let (_dir, app) = app_on_disk();
        app.vault().put("a", "secret").unwrap();
        locked_with(&app, "correct horse").await;

        // Who does not know it learns nothing and is recorded.
        for params in [
            json!({"current": "a wrong guess", "new": "battery staple"}),
            json!({"current": "a wrong guess", "remove": true}),
        ] {
            let refused = call(&app, "vault.set_password", params).await.unwrap_err();
            assert_eq!(refused.code, "unauthorized");
        }
        assert_eq!(state(&app).await, "locked");
        let wrong = audited(&app, "vault.wrong_password").await;
        assert_eq!(wrong.len(), 2, "{wrong:#?}");
        assert_eq!(wrong[0]["body"], json!({"method": "vault.set_password"}));

        // Who does changes it, and need not type the new one again to go on.
        let changed = call(
            &app,
            "vault.set_password",
            json!({"current": "correct horse", "new": "battery staple"}),
        )
        .await
        .unwrap();
        assert_eq!(changed["state"], "unlocked");
        assert_eq!(app.vault().get("a").unwrap().unwrap().as_str(), "secret");
        assert_eq!(
            audited(&app, "vault.unlock").await[0]["body"],
            json!({"method": "vault.set_password"})
        );

        call(&app, "vault.lock", Value::Null).await.unwrap();
        call(&app, "vault.unlock", json!({"password": "correct horse"}))
            .await
            .expect_err("the old one is gone");
        let removed = call(
            &app,
            "vault.set_password",
            json!({"current": "battery staple", "remove": true}),
        )
        .await
        .unwrap();
        assert_eq!(removed["state"], "open");
        assert_eq!(app.vault().get("a").unwrap().unwrap().as_str(), "secret");
    }

    /// Who has forgotten the master password and has a copy of `vault.key` from
    /// before it was set puts that back, with the question on the screen.
    #[tokio::test]
    async fn a_key_file_from_before_the_master_password_opens_the_locked_vault() {
        let (dir, app) = app_on_disk();
        let key_file = dir.path().join("vault.key");
        let before = std::fs::read(&key_file).unwrap();
        app.vault().put("a", "secret").unwrap();
        locked_with(&app, "correct horse").await;
        let mut events = app.subscribe();

        std::fs::write(&key_file, before).unwrap();
        let opened = call(&app, "vault.unlock", json!({"password": "whatever it was"}))
            .await
            .unwrap();
        assert_eq!(opened["state"], "open", "as the next start would find it");
        assert_eq!(app.vault().get("a").unwrap().unwrap().as_str(), "secret");
        assert_eq!(audited(&app, "vault.unlock").await.len(), 1);
        let told = std::iter::from_fn(|| events.try_recv().ok())
            .find(|event| event.topic == "vault.changed")
            .expect("every window is told");
        assert_eq!(told.payload, opened);
    }

    /// The check takes long enough for somebody else to press "Lock now".
    #[tokio::test(flavor = "multi_thread")]
    async fn a_vault_locked_while_its_password_is_changed_is_not_opened_unrecorded() {
        let app = app(AppConfig::in_memory());
        call(&app, "vault.set_password", json!({"new": "correct horse"}))
            .await
            .unwrap();
        let changing = {
            let app = app.clone();
            tokio::spawn(async move {
                call(
                    &app,
                    "vault.set_password",
                    json!({"current": "correct horse", "new": "battery staple"}),
                )
                .await
            })
        };
        // Two key derivations; this is well before the end of the second.
        tokio::time::sleep(Duration::from_millis(5)).await;
        call(&app, "vault.lock", Value::Null).await.unwrap();
        changing.await.unwrap().unwrap();

        // Whichever of the two came last, the trail says how the vault came
        // to be what it is.
        let now = state(&app).await;
        let lockings = audited(&app, "vault.lock").await.len();
        let openings = audited(&app, "vault.unlock").await.len();
        assert_eq!(lockings, 1);
        assert_eq!(openings, usize::from(now == "unlocked"), "{now}");
    }

    #[tokio::test]
    async fn a_wrong_vault_password_is_audited_and_what_was_tried_is_not() {
        let (_dir, app) = app_on_disk();
        locked_with(&app, "correct horse").await;

        for guess in ["hunter2-guess", "another-guess-9"] {
            let refused = call(&app, "vault.unlock", json!({ "password": guess }))
                .await
                .unwrap_err();
            assert_eq!(refused.code, "unauthorized");
        }
        let wrong = audited(&app, "vault.wrong_password").await;
        assert_eq!(wrong.len(), 2, "{wrong:#?}");
        assert_eq!(wrong[0]["body"], json!({"method": "vault.unlock"}));
        assert_eq!(
            wrong[0]["message"],
            "Refused a wrong password for the credential vault"
        );

        // The right one is recorded as what it is.
        call(&app, "vault.unlock", json!({"password": "correct horse"}))
            .await
            .unwrap();
        assert_eq!(audited(&app, "vault.wrong_password").await.len(), 2);
        let unlocked = audited(&app, "vault.unlock").await;
        assert_eq!(unlocked.len(), 1);
        assert_eq!(unlocked[0]["message"], "Unlocked the credential vault");

        // Changing the password tries the current one too, open or not.
        let refused = call(
            &app,
            "vault.set_password",
            json!({"current": "third-guess-77", "new": "something else"}),
        )
        .await
        .unwrap_err();
        assert_eq!(refused.code, "unauthorized");
        let wrong = audited(&app, "vault.wrong_password").await;
        assert_eq!(wrong.len(), 3, "{wrong:#?}");
        assert_eq!(wrong[2]["body"], json!({"method": "vault.set_password"}));

        // Leaving the current password out is a mistake, not a guess.
        call(&app, "vault.set_password", json!({"new": "something else"}))
            .await
            .unwrap_err();
        call(&app, "vault.unlock", json!({"password": ""}))
            .await
            .unwrap_err();
        assert_eq!(audited(&app, "vault.wrong_password").await.len(), 3);

        // Nothing that was tried is anywhere in the trail.
        let everything = call(&app, "audit.list", Value::Null)
            .await
            .unwrap()
            .to_string();
        for tried in [
            "hunter2-guess",
            "another-guess-9",
            "third-guess-77",
            "correct horse",
            "something else",
        ] {
            assert!(!everything.contains(tried), "{tried} is in {everything}");
        }
    }

    #[tokio::test]
    async fn a_password_is_not_repeated_even_to_say_that_it_cannot_be_one() {
        let app = app(AppConfig::in_memory());
        locked_with(&app, "correct horse").await;
        let mut events = app.subscribe();
        for (method, params) in [
            // A field that sends numbers as numbers, a password in a list, a
            // password where a name belongs, and one with nothing around it.
            ("vault.unlock", json!({"password": 48151623})),
            ("vault.unlock", json!({"password": ["48151623"]})),
            ("vault.unlock", json!({"48151623": true})),
            ("vault.unlock", json!("48151623")),
            ("vault.unlock", json!(48151623)),
            ("vault.unlock", json!({"password": "48151623"})),
            (
                "vault.set_password",
                json!({"current": 48151623, "new": "battery staple"}),
            ),
            (
                "vault.set_password",
                json!({"current": "correct horse", "new": 48151623}),
            ),
            (
                "vault.set_password",
                json!({"current": "correct horse", "remove": "48151623"}),
            ),
            (
                "vault.set_password",
                json!({"current": "correct horse", "48151623": "new"}),
            ),
        ] {
            let refused = call(&app, method, params.clone()).await.unwrap_err();
            let said = format!("{refused} {refused:?}");
            assert!(!said.contains("48151623"), "{params}: {said}");
            assert!(!said.contains("correct horse"), "{params}: {said}");
        }
        while let Ok(event) = events.try_recv() {
            assert!(!format!("{event:?}").contains("48151623"), "{event:?}");
        }
        assert_eq!(state(&app).await, "locked");
    }

    #[tokio::test(start_paused = true)]
    async fn wrong_passwords_slow_the_next_one_down_whichever_method_they_came_through() {
        let app = app(AppConfig::in_memory());
        locked_with(&app, "correct horse").await;
        let started = tokio::time::Instant::now();
        let mut waits = Vec::new();
        for n in 0..5 {
            let (method, params) = if n % 2 == 0 {
                ("vault.unlock", json!({"password": "a wrong guess"}))
            } else {
                (
                    "vault.set_password",
                    json!({"current": "a wrong guess", "remove": true}),
                )
            };
            let refused = call(&app, method, params).await.unwrap_err();
            waits.push(refused.details.unwrap()["retry_in_ms"].as_u64());
        }
        assert_eq!(
            waits,
            [None, None, Some(1_000), Some(2_000), Some(4_000)],
            "each answer says how long the next one will take"
        );
        assert_eq!(started.elapsed().as_secs(), 3);

        // The right one waits its turn too, and is then taken.
        call(&app, "vault.unlock", json!({"password": "correct horse"}))
            .await
            .unwrap();
        assert_eq!(started.elapsed().as_secs(), 7);
    }

    #[tokio::test]
    async fn a_try_is_finished_and_recorded_although_its_caller_has_gone() {
        let app = app(AppConfig::in_memory());
        locked_with(&app, "correct horse").await;
        let mut events = app.subscribe();
        for (password, recorded_as) in [
            ("a wrong guess", "vault.wrong_password"),
            ("correct horse", "vault.unlock"),
        ] {
            // Sent, and then the browser is closed before it is answered.
            let gone = tokio::time::timeout(
                Duration::from_nanos(1),
                app.rpc("vault.unlock", json!({ "password": password })),
            )
            .await;
            assert!(gone.is_err(), "it was answered before the caller could go");
            tokio::time::timeout(Duration::from_secs(20), async {
                while audited(&app, recorded_as).await.is_empty() {
                    tokio::time::sleep(Duration::from_millis(10)).await;
                }
            })
            .await
            .unwrap_or_else(|_| panic!("{recorded_as} was never recorded"));
        }
        assert_eq!(state(&app).await, "unlocked");
        tokio::time::timeout(Duration::from_secs(5), async {
            while events.recv().await.unwrap().topic != "vault.changed" {}
        })
        .await
        .expect("whoever shows it was told");
    }

    #[tokio::test]
    async fn the_audit_entry_says_whether_the_master_password_was_set_changed_or_removed() {
        let (_dir, app) = app_on_disk();
        for params in [
            json!({"new": "correct horse"}),
            json!({"current": "correct horse", "new": "battery staple"}),
            json!({"current": "battery staple", "remove": true}),
            // There is none left to remove: recorded, but not as a removal.
            json!({"remove": true}),
        ] {
            call(&app, "vault.set_password", params).await.unwrap();
        }
        let entries = audited(&app, "vault.set_password").await;
        let changes: Vec<(&str, &str)> = entries
            .iter()
            .map(|entry| {
                (
                    entry["body"]["change"].as_str().unwrap(),
                    entry["message"].as_str().unwrap(),
                )
            })
            .collect();
        assert_eq!(
            changes,
            [
                ("set", "Set the master password"),
                ("changed", "Set the master password"),
                ("removed", "Removed the master password"),
                (
                    "unchanged",
                    "Asked to remove the master password, and there was none"
                ),
            ]
        );
    }
}
