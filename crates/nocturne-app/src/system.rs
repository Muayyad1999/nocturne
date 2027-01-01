//! Application-level RPC: what is running, and the audit trail. The vault's
//! own methods are in [`crate::vault`] and the clock's in [`crate::clock`];
//! both are registered from here.

use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::app::{App, AppBuilder, NoParams};
use crate::store::{LogEntry, LogQuery};
use crate::util::now_ms;
use crate::vault::{self, VaultState};

pub struct SystemState {
    started_at: i64,
}

#[derive(Serialize)]
pub struct AppInfo {
    pub name: &'static str,
    pub version: &'static str,
    pub started_at: i64,
    /// Where the database and key file live; `None` for an in-memory instance.
    pub data_dir: Option<String>,
    pub vault: VaultState,
    pub os: &'static str,
    pub arch: &'static str,
    pub methods: usize,
    /// Whether the caller is at the machine the engine runs on. False from
    /// `nocturne-server`, where the local shell, the serial ports and file
    /// transfer refer to a machine the person is not sitting at, so an
    /// interface can hide those rather than offer them and then fail.
    pub local_access: bool,
}

pub fn info(app: &App) -> AppInfo {
    AppInfo {
        name: "Nocturne",
        version: env!("CARGO_PKG_VERSION"),
        started_at: app.state::<SystemState>().started_at,
        data_dir: app.data_dir().map(|dir| dir.display().to_string()),
        vault: app.vault().state(),
        os: std::env::consts::OS,
        arch: std::env::consts::ARCH,
        methods: app.methods().len(),
        local_access: app.local_access(),
    }
}

/// Preferences of the application as a whole (the UI's look lives here too, so it follows the user's data).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GeneralSettings {
    /// `night`, `day` or `system`.
    pub theme: String,
    /// `compact` or `comfortable`.
    pub density: String,
    /// `24h` or `12h`.
    pub time_format: String,
    /// Desktop app: closing the window hides it to the tray; monitoring, receivers and schedules keep running.
    pub keep_running_in_tray: bool,
}

impl Default for GeneralSettings {
    fn default() -> Self {
        GeneralSettings {
            theme: "night".into(),
            density: "compact".into(),
            time_format: "24h".into(),
            keep_running_in_tray: false,
        }
    }
}

pub fn init(builder: &mut AppBuilder) {
    builder.state(SystemState {
        started_at: now_ms(),
    });
    crate::settings::declare(builder, "general", &GeneralSettings::default());
    let router = &mut builder.router;
    router.add(
        "app.info",
        |app: App, _: NoParams| async move { Ok(info(&app)) },
    );
    router.add("app.methods", |app: App, _: NoParams| async move {
        Ok(app.methods())
    });

    vault::rpc::register(router);

    // The audit trail is written by `App::audit`; this is how it is read.
    router.add("audit.list", |app: App, query: LogQuery| async move {
        let query = LogQuery {
            stream: Some("audit".into()),
            limit: Some(query.limit.unwrap_or(200).min(1000)),
            ..query
        };
        let entries: Vec<LogEntry> = app.store().log_query(&query)?;
        Ok(json!({"entries": entries}))
    });

    crate::clock::rpc::init(builder);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::AppConfig;
    use serde_json::{Value, json};

    #[tokio::test]
    async fn the_application_says_what_it_is_and_whether_its_callers_are_at_the_machine() {
        let dir = tempfile::tempdir().unwrap();
        let mut builder = AppBuilder::new(AppConfig::at(dir.path())).unwrap();
        crate::settings::init(&mut builder);
        init(&mut builder);
        let app = builder.build();
        assert_eq!(
            app.rpc("settings.get", json!({"section": "general"}))
                .await
                .unwrap()["theme"],
            "night"
        );

        let info = app.rpc("app.info", Value::Null).await.unwrap();
        assert_eq!(
            (info["name"].as_str(), info["vault"].as_str()),
            (Some("Nocturne"), Some("open"))
        );
        // An interface asks once, here, instead of probing a method that
        // needs local access and reading the refusal.
        assert_eq!(info["local_access"], json!(true));

        // And from a server it is told the truth, so it can hide the local
        // shell and the serial ports instead of offering a machine the
        // person is not sitting at.
        let mut remote = AppBuilder::new(AppConfig::in_memory().remote_users()).unwrap();
        crate::settings::init(&mut remote);
        init(&mut remote);
        let remote = remote.build();
        let info = remote.rpc("app.info", Value::Null).await.unwrap();
        assert_eq!(info["local_access"], json!(false));
        assert!(info["methods"].as_u64().unwrap() >= 7);
        assert!(
            app.rpc("app.methods", Value::Null)
                .await
                .unwrap()
                .as_array()
                .unwrap()
                .contains(&json!("vault.unlock"))
        );
    }
}
