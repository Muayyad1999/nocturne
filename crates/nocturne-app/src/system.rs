//! Application-level RPC: what is running, and the audit trail. The vault's
//! own methods are in [`crate::vault`], and registered from here.

use nocturne_identify::Packs;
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

/// Something that somebody else made and that ships inside this program.
#[derive(Serialize)]
pub struct Component {
    pub id: String,
    /// What it is and what was taken of it, in words a person reads.
    pub what: String,
    /// The short name of its licence: `BSD-2-Clause`.
    pub licence: String,
    pub link: Option<String>,
    /// The licence itself, word for word.
    pub text: &'static str,
}

/// What ships in the engine under the licence of others. Whoever takes data
/// from a project promises to pass its licence on, and a licence nobody can
/// open was not passed on. What the interface itself is made of it adds.
fn licences() -> Vec<Component> {
    let packs = Packs::built_in();
    let learnt = packs.sources().iter().filter_map(|source| {
        Some(Component {
            id: source.id.clone(),
            what: source.what.clone(),
            licence: source.licence.clone()?,
            link: source.link.clone(),
            text: packs.licence_text(&source.id)?,
        })
    });
    let templates = Component {
        id: "ntc_templates".into(),
        what: "the templates of ntc-templates, which read what devices print".into(),
        licence: "Apache-2.0".into(),
        link: Some("https://github.com/networktocode/ntc-templates".into()),
        text: include_str!("../../nocturne-textfsm/templates/LICENSE"),
    };
    std::iter::once(templates).chain(learnt).collect()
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

    router.add("system.licences", |_: App, _: NoParams| async move {
        Ok(json!({"components": licences()}))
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

    #[tokio::test]
    async fn everything_taken_from_others_is_shown_with_its_licence() {
        let app = crate::testing::builder().build();
        let answer = app.rpc("system.licences", Value::Null).await.unwrap();
        let shown = answer["components"].as_array().unwrap();
        let packs = Packs::built_in();
        let taken = packs.sources().iter().filter(|one| one.licence.is_some());
        for id in taken.map(|one| one.id.as_str()).chain(["ntc_templates"]) {
            let one = shown.iter().find(|one| one["id"] == id);
            let one = one.unwrap_or_else(|| panic!("{id} is not shown"));
            assert!(one["text"].as_str().unwrap().contains("opyright"), "{id}");
            assert!(one["link"].as_str().unwrap().starts_with("https://"));
        }
        // What is only known, or was published by the maker, has none.
        assert!(!shown.iter().any(|one| one["id"] == "known"));
    }
}
