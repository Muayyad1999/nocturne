//! Which name Nocturne signs in with over SSH: the credential's, and for a
//! session it reads itself on a RouterOS device, that name with the session
//! options of the device type behind it. The far end is a real SSH server
//! that keeps the user name of everyone it let in.

use std::net::SocketAddr;

use nocturne_drivers::model::Kind;
use nocturne_transport::serve::{
    ServerHandle, SessionHandler, SshServerConfig, serve_ssh, serve_telnet,
};
use nocturne_transport::{Backend, Input, TransportKind};
use serde_json::{Value, json};

use super::*;
use crate::jobs;
use crate::store::LogQuery;
use crate::testing::builder;

const PASSWORD: &str = "Vx3-router-pass";
/// The credential's user name with the options of the shipped device type.
const WITH_OPTIONS: &str = "admin+ct511w4098h";

/// A RouterOS console. What it prints for `/system resource print` and
/// `/system identity print` was recorded from real devices (the drivers'
/// captures, whose SOURCE.md says where each came from); greeting and echo
/// are written by hand.
#[derive(Clone, Default)]
struct Router {
    signed_in: Arc<Mutex<Vec<String>>>,
    /// A router recorded whole: the directory of its captures, which answers
    /// every command it has a file for, and its prompt.
    whole: Option<(&'static str, &'static str)>,
    /// Lets in one session at a time, as a device with one line does.
    one_at_a_time: bool,
    inside: Arc<Mutex<bool>>,
    /// Somebody locks the vault of this app while a session is being ended.
    locks: Option<App>,
    /// Somebody gives every device of this app another address while it is
    /// being asked what it is.
    moves: Option<App>,
}

impl Router {
    /// What it prints for a command, as it came from the router.
    fn answer(&self, command: &str) -> Vec<u8> {
        if let Some((captures, _)) = self.whole {
            let file = format!("{}.txt", nocturne_drivers::collect::command_slug(command));
            let directory = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../nocturne-drivers/tests/profiles/mikrotik_routeros/captures")
                .join(captures);
            if let Ok(recorded) = std::fs::read(directory.join(file)) {
                return recorded;
            }
        }
        let text = match command {
            "/system resource print" => include_str!(
                "../../../nocturne-drivers/tests/profiles/mikrotik_routeros/captures/chr-x86-v7/system_resource_print.txt"
            ),
            "/system identity print" => include_str!(
                "../../../nocturne-drivers/tests/profiles/mikrotik_routeros/captures/chr-x86-v7/system_identity_print.txt"
            ),
            _ => "bad command name (line 1 column 1)",
        };
        text.into()
    }

    fn prompt(&self) -> &'static str {
        self.whole
            .map_or("[admin@core-rtr] > ", |(_, prompt)| prompt)
    }

    /// The names of everyone who got a shell, in order.
    fn signed_in(&self) -> Vec<String> {
        self.signed_in.lock().clone()
    }

    async fn serve(&self, users: &[&str]) -> ServerHandle {
        serve_ssh(
            SshServerConfig {
                users: users
                    .iter()
                    .map(|user| (user.to_string(), PASSWORD.to_string()))
                    .collect(),
                ..SshServerConfig::default()
            },
            Arc::new(self.clone()),
        )
        .await
        .expect("an SSH server")
    }
}

#[async_trait]
impl SessionHandler for Router {
    async fn open(
        &self,
        _peer: SocketAddr,
        user: Option<&str>,
        _cols: u16,
        _rows: u16,
    ) -> Option<Connection> {
        self.signed_in
            .lock()
            .push(user.unwrap_or_default().to_string());
        let info = ConnectionInfo {
            kind: Some(TransportKind::Sim),
            ..ConnectionInfo::default()
        };
        if std::mem::replace(&mut *self.inside.lock(), true) && self.one_at_a_time {
            return None;
        }
        let (connection, backend) = Connection::pair(info, 64);
        tokio::spawn(self.clone().console(backend));
        Some(connection)
    }
}

impl Router {
    /// The console, from the greeting until somebody quits.
    async fn console(self, mut backend: Backend) {
        let say = |text: Vec<u8>| backend.output.send(Output::Data(text.into()));
        let prompt = self.prompt();
        let _ = say(format!("\r\n  MikroTik RouterOS 7.15.1\r\n\r\n{prompt}").into_bytes()).await;
        let mut line = String::new();
        while let Some(input) = backend.input.recv().await {
            let bytes = match input {
                Input::Data(bytes) => bytes,
                Input::Close => break,
                _ => continue,
            };
            for byte in bytes.iter().copied() {
                // Only a carriage return is Enter. A line feed stays in
                // the line, which is then no command the router knows.
                if byte != b'\r' {
                    line.push(byte as char);
                    continue;
                }
                let command = std::mem::take(&mut line);
                if command == "quit" {
                    if let Some(app) = &self.locks {
                        app.rpc("vault.lock", Value::Null).await.unwrap();
                    }
                    tokio::time::sleep(Duration::from_millis(50)).await;
                    *self.inside.lock() = false;
                    let _ = backend.output.send(Output::Closed { reason: None }).await;
                    return;
                }
                if let Some(app) = &self.moves
                    && command == "/system resource print"
                {
                    let devices = app.rpc("devices.list", json!({})).await.unwrap();
                    let id = &devices.as_array().unwrap()[0]["id"];
                    app.rpc("devices.update", json!({"id": id, "address": "localhost"}))
                        .await
                        .unwrap();
                }
                let answer = self.answer(command.trim());
                let mut text = format!("{command}\r\n").into_bytes();
                for line in answer.split(|byte| *byte == b'\n') {
                    text.extend_from_slice(line.strip_suffix(b"\r").unwrap_or(line));
                    text.extend_from_slice(b"\r\n");
                }
                text.extend_from_slice(format!("\r\n{prompt}").as_bytes());
                let _ = say(text).await;
            }
        }
        // Whoever goes without a word is missed a while later.
        tokio::time::sleep(Duration::from_secs(1)).await;
        *self.inside.lock() = false;
    }
}

/// An app with one credential, `username` and [`PASSWORD`].
async fn app_as(username: &str) -> (App, String) {
    let app = builder().build();
    let credential = app
        .rpc(
            "credentials.create",
            json!({"name": "routers", "username": username, "password": PASSWORD}),
        )
        .await
        .unwrap();
    (app, credential["id"].as_str().unwrap().to_string())
}

/// Put what listens at `server` in the inventory.
async fn device(app: &App, credential: &str, server: &ServerHandle, extra: Value) -> String {
    let port = server.local_addr().port();
    let mut device = json!({
        "name": format!("router-{port}"), "address": "127.0.0.1", "port": port,
        "credential_id": credential, "profile": "mikrotik_routeros",
    });
    for (key, value) in extra.as_object().unwrap() {
        device[key] = value.clone();
    }
    let created = app.rpc("devices.create", device).await.unwrap();
    created["id"].as_str().unwrap().to_string()
}

/// Everything the audit trail and the other logs say, as one text.
fn logged(app: &App) -> String {
    let entries = app
        .store()
        .log_query(&LogQuery {
            limit: Some(500),
            ..LogQuery::default()
        })
        .unwrap();
    serde_json::to_string(&entries).unwrap()
}

/// The code and the message of a login that must fail.
async fn refused(app: &App, id: &str) -> (String, String) {
    let test = app.rpc("devices.test", json!({"id": id})).await.unwrap();
    assert_eq!(
        (test["ok"].as_bool(), test["failed_at"].as_str()),
        (Some(false), Some("connect")),
        "{test}"
    );
    let text = |key: &str| test["error"][key].as_str().unwrap().to_string();
    (text("code"), text("message"))
}

#[tokio::test]
async fn a_collection_signs_in_to_routeros_with_the_session_options() {
    let router = Router::default();
    // Only the name with the options is let in: nothing else would work.
    let server = router.serve(&[WITH_OPTIONS]).await;
    let (app, credential) = app_as("admin").await;
    let id = device(&app, &credential, &server, json!({})).await;

    let started = app
        .rpc("collect.run", json!({"id": id, "kinds": ["facts"]}))
        .await
        .unwrap();
    jobs::wait(&app, started["job_id"].as_str().unwrap())
        .await
        .unwrap();

    let facts = crate::collect::latest(&app, &id, Kind::Facts)
        .unwrap()
        .expect("the facts were read");
    assert!(
        serde_json::to_string(&facts).unwrap().contains("RouterOS"),
        "{facts:?}"
    );
    assert_eq!(router.signed_in(), [WITH_OPTIONS]);

    // A read by hand goes the same way.
    app.rpc(
        "devices.exec",
        json!({"id": id, "command": "/system identity print"}),
    )
    .await
    .unwrap();
    assert_eq!(router.signed_in(), [WITH_OPTIONS, WITH_OPTIONS]);

    // The options are between Nocturne and the SSH server; no record of the
    // work, and no credential, takes them for part of the user's name.
    assert!(!logged(&app).contains("+ct"), "{}", logged(&app));
    let credentials = app.rpc("credentials.list", Value::Null).await.unwrap();
    assert_eq!(credentials[0]["username"], "admin", "{credentials}");
}

#[tokio::test]
async fn a_raw_session_and_sftp_sign_in_with_the_plain_name() {
    let router = Router::default();
    let server = router.serve(&["admin"]).await;
    let (app, credential) = app_as("admin").await;
    let id = device(&app, &credential, &server, json!({})).await;
    let device = inventory::find(&app, &id).unwrap();

    open(&app, &device, &OpenOptions::default())
        .await
        .unwrap()
        .close()
        .await;
    assert_eq!(router.signed_in(), ["admin"]);
    // What SFTP builds its own connection from.
    assert_eq!(device_endpoint(&app, &device).unwrap().username, "admin");
}

#[tokio::test]
async fn a_device_is_identified_with_the_plain_name_and_read_with_the_options() {
    let router = Router::default();
    let server = router.serve(&["admin", WITH_OPTIONS]).await;
    let (app, credential) = app_as("admin").await;
    let id = device(&app, &credential, &server, json!({"profile": ""})).await;

    // The session handed on is the second one: what the first would have
    // listed is broken at 80 columns. Known from then on, one is enough.
    for (detected, names) in [
        (true, vec!["admin", WITH_OPTIONS]),
        (false, vec!["admin", WITH_OPTIONS, WITH_OPTIONS]),
    ] {
        let mut session = cli(&app, &id, CliOptions::default()).await.unwrap();
        assert_eq!(session.platform.profile.id, "mikrotik_routeros");
        assert_eq!(session.detected, detected);
        assert_eq!(session.detection.is_some(), detected);
        let identity = session.read("/system identity print").await.unwrap();
        assert!(identity.output.contains("name:"), "{}", identity.output);
        session.close().await;
        assert_eq!(router.signed_in(), names);
    }
}

/// The type Nocturne found for the device by itself, as a screen is told.
async fn found_type(app: &App, id: &str) -> Value {
    let device = app.rpc("devices.get", json!({"id": id})).await.unwrap();
    device["state"]["detected_profile"].clone()
}

#[tokio::test]
async fn a_device_at_another_address_is_asked_again_what_it_is() {
    let router = Router::default();
    let server = router.serve(&["admin", WITH_OPTIONS]).await;
    let (app, credential) = app_as("admin").await;
    let id = device(&app, &credential, &server, json!({"profile": ""})).await;
    let tested = app.rpc("devices.test", json!({"id": id})).await.unwrap();
    assert_eq!(tested["ok"], true, "{tested}");
    assert_eq!(found_type(&app, &id).await, "mikrotik_routeros");

    // Another name, and the same address sent along by the form: nothing moved.
    let named = json!({"id": id, "name": "core", "address": "127.0.0.1"});
    app.rpc("devices.update", named).await.unwrap();
    assert_eq!(found_type(&app, &id).await, "mikrotik_routeros");

    let moved = json!({"id": id, "address": "localhost"});
    let answer = app.rpc("devices.update", moved).await.unwrap();
    assert_eq!(answer["state"]["detected_profile"], Value::Null);
    assert_eq!(found_type(&app, &id).await, Value::Null);

    // What a person set is not Nocturne's to take back.
    let set = json!({"id": id, "profile": "mikrotik_routeros"});
    app.rpc("devices.update", set).await.unwrap();
    let back = json!({"id": id, "address": "127.0.0.1"});
    let answer = app.rpc("devices.update", back).await.unwrap();
    assert_eq!(answer["profile"], "mikrotik_routeros");
}

#[tokio::test]
async fn what_stood_at_the_old_address_is_not_remembered_for_the_new_one() {
    let (app, credential) = app_as("admin").await;
    let router = Router {
        moves: Some(app.clone()),
        ..Router::default()
    };
    let server = router.serve(&["admin", WITH_OPTIONS]).await;
    let id = device(&app, &credential, &server, json!({"profile": ""})).await;
    let session = cli(&app, &id, CliOptions::default()).await.unwrap();
    assert!(session.detected);
    session.close().await;
    assert_eq!(found_type(&app, &id).await, Value::Null);
}

#[tokio::test]
async fn a_device_that_refuses_the_options_after_it_was_identified_says_so_and_stays_known() {
    let router = Router::default();
    let server = router.serve(&["admin"]).await;
    let (app, credential) = app_as("admin").await;
    let id = device(&app, &credential, &server, json!({"profile": ""})).await;

    // Not the first session after all: its listings may be broken, and nobody
    // would be told.
    let refused = cli(&app, &id, CliOptions::default()).await.err().unwrap();
    assert_eq!(refused.code, "auth");
    assert!(refused.message.contains(WITH_OPTIONS), "{refused:?}");
    let known = inventory::state_of(&app, &id).unwrap().detected_profile;
    assert_eq!(known.as_deref(), Some("mikrotik_routeros"));
}

#[tokio::test]
async fn a_device_that_lets_in_one_at_a_time_is_left_before_it_is_entered_again() {
    let router = Router {
        one_at_a_time: true,
        ..Router::default()
    };
    let server = router.serve(&["admin", WITH_OPTIONS]).await;
    let (app, credential) = app_as("admin").await;
    let id = device(&app, &credential, &server, json!({"profile": ""})).await;
    let mut session = cli(&app, &id, CliOptions::default()).await.unwrap();
    session.read("/system identity print").await.unwrap();
    session.close().await;
    assert_eq!(router.signed_in(), ["admin", WITH_OPTIONS]);
}

#[tokio::test]
async fn a_vault_locked_between_the_two_logins_is_what_the_error_says() {
    let (app, credential) = app_as("admin").await;
    app.rpc("vault.set_password", json!({"new": "correct horse"}))
        .await
        .unwrap();
    let router = Router {
        locks: Some(app.clone()),
        ..Router::default()
    };
    let server = router.serve(&["admin", WITH_OPTIONS]).await;
    let id = device(&app, &credential, &server, json!({"profile": ""})).await;

    let err = cli(&app, &id, CliOptions::default()).await.err().unwrap();
    assert!(err.message.contains("vault is locked"), "{err:?}");
    assert_eq!(router.signed_in(), ["admin"]);
    // Nothing is left half done: the next session is an ordinary one.
    let known = inventory::state_of(&app, &id).unwrap().detected_profile;
    assert_eq!(known.as_deref(), Some("mikrotik_routeros"));
}

#[tokio::test]
async fn a_name_with_its_own_options_is_signed_in_once_to_be_identified() {
    let router = Router::default();
    let server = router.serve(&["admin+ct511w"]).await;
    let (app, credential) = app_as("admin+ct511w").await;
    let id = device(&app, &credential, &server, json!({"profile": ""})).await;
    let session = cli(&app, &id, CliOptions::default()).await.unwrap();
    assert!(session.detected);
    session.close().await;
    assert_eq!(router.signed_in(), ["admin+ct511w"]);
}

#[tokio::test]
async fn a_name_with_its_own_options_is_sent_as_it_stands() {
    let router = Router::default();
    let server = router.serve(&["admin+ct80w"]).await;
    let (app, credential) = app_as("admin+ct80w").await;
    let id = device(&app, &credential, &server, json!({})).await;
    cli(&app, &id, CliOptions::default())
        .await
        .unwrap()
        .close()
        .await;
    assert_eq!(router.signed_in(), ["admin+ct80w"]);

    // Refused, there is no second name to explain.
    let stranger = router.serve(&["somebody"]).await;
    let id = device(&app, &credential, &stranger, json!({})).await;
    let (code, message) = refused(&app, &id).await;
    assert_eq!(code, "auth");
    assert!(!message.contains("The name Nocturne gave"), "{message}");
}

#[tokio::test]
async fn a_refused_login_says_which_name_was_sent_and_is_not_tried_again() {
    // Not a RouterOS at all: it knows `admin`, and would let a second try in.
    let router = Router::default();
    let server = router.serve(&["admin"]).await;
    let (app, credential) = app_as("admin").await;
    let id = device(&app, &credential, &server, json!({})).await;

    let (code, message) = refused(&app, &id).await;
    assert_eq!(code, "auth");
    for part in [
        "The name Nocturne gave was `admin+ct511w4098h`",
        "user name `admin` ",
        "MikroTik RouterOS",
        "not tried again",
    ] {
        assert!(message.contains(part), "{part}: {message}");
    }
    assert!(!message.contains(PASSWORD), "{message}");
    assert_eq!(
        router.signed_in(),
        [""; 0],
        "a second try with the plain name"
    );
}

/// The same router behind Telnet, where the console itself asks who is there.
/// It keeps what was typed at its questions. Written by hand.
#[derive(Clone, Default)]
struct TelnetRouter {
    lets_in: bool,
    typed: Arc<Mutex<Vec<String>>>,
}

#[async_trait]
impl SessionHandler for TelnetRouter {
    async fn open(
        &self,
        _peer: SocketAddr,
        _user: Option<&str>,
        _cols: u16,
        _rows: u16,
    ) -> Option<Connection> {
        let (connection, mut backend) = Connection::pair(ConnectionInfo::default(), 64);
        let (typed, lets_in) = (self.typed.clone(), self.lets_in);
        tokio::spawn(async move {
            let mut say = "\r\nLogin: ".to_string();
            let mut line = String::new();
            loop {
                let data = Output::Data(std::mem::take(&mut say).into_bytes().into());
                let _ = backend.output.send(data).await;
                let Some(Input::Data(bytes)) = backend.input.recv().await else {
                    return;
                };
                for byte in bytes.iter().copied() {
                    if byte != b'\r' {
                        line.push(byte as char);
                        continue;
                    }
                    typed.lock().push(std::mem::take(&mut line));
                    if typed.lock().len() % 2 == 1 {
                        say.push_str("\r\nPassword: ");
                    } else if lets_in {
                        return Router::default().console(backend).await;
                    } else {
                        say.push_str(
                            "\r\nLogin failed, incorrect username or password\r\n\r\nLogin: ",
                        );
                    }
                }
            }
        });
        Some(connection)
    }
}

#[tokio::test]
async fn a_device_identified_over_telnet_is_read_with_the_options_too() {
    let router = TelnetRouter {
        lets_in: true,
        ..TelnetRouter::default()
    };
    let server = serve_telnet("127.0.0.1:0".parse().unwrap(), Arc::new(router.clone()))
        .await
        .unwrap();
    let (app, credential) = app_as("admin").await;
    let extra = json!({"transport": "telnet", "profile": ""});
    let id = device(&app, &credential, &server, extra).await;

    let mut session = cli(&app, &id, CliOptions::default()).await.unwrap();
    assert!(session.detected);
    let identity = session.read("/system identity print").await.unwrap();
    assert!(identity.output.contains("name:"), "{}", identity.output);
    session.close().await;
    assert_eq!(
        *router.typed.lock(),
        ["admin", PASSWORD, WITH_OPTIONS, PASSWORD]
    );
}

#[tokio::test]
async fn a_login_refused_over_telnet_says_which_name_was_typed() {
    let router = TelnetRouter::default();
    let server = serve_telnet("127.0.0.1:0".parse().unwrap(), Arc::new(router.clone()))
        .await
        .unwrap();
    let (app, credential) = app_as("admin").await;
    let id = device(&app, &credential, &server, json!({"transport": "telnet"})).await;

    let err = cli(&app, &id, CliOptions::default()).await.err().unwrap();
    assert_eq!(*router.typed.lock(), [WITH_OPTIONS, PASSWORD], "typed once");
    for part in [
        "incorrect username or password",
        "The name Nocturne gave was `admin+ct511w4098h`",
        "user name `admin` ",
    ] {
        assert!(err.message.contains(part), "{part}: {}", err.message);
    }
    assert!(!err.message.contains(".."), "{}", err.message);
    assert!(!err.message.contains(PASSWORD), "{}", err.message);
}

#[tokio::test]
async fn only_a_line_that_can_be_opened_twice_is_signed_in_to_again() {
    let app = builder().build();
    let type_of = |id: &str| profiles::platform(&app, id).unwrap();
    let router = type_of("mikrotik_routeros");
    for (transport, again) in [
        (Transport::Ssh, true),
        (Transport::Telnet, true),
        // The port is held until the far end lets go of it.
        (Transport::Serial, false),
        // A lab console is as wide as whoever opens it says, options or not.
        (Transport::Sim, false),
    ] {
        assert_eq!(
            signs_in_again(transport, &router, "admin"),
            again,
            "{transport:?}"
        );
    }
    assert!(!signs_in_again(
        Transport::Ssh,
        &type_of("cisco_ios"),
        "admin"
    ));
}

#[tokio::test(start_paused = true)]
async fn a_login_that_hangs_at_the_console_is_not_explained_as_a_refused_name() {
    // It takes the name and the password and then says nothing more.
    let (app, credential) = app_as("admin").await;
    let id = app
        .rpc(
            "devices.create",
            json!({
                "name": "mute", "address": "127.0.0.1", "transport": "sim",
                "credential_id": credential, "profile": "mikrotik_routeros",
                "lab": {"lab_id": "l", "node": "mute"},
            }),
        )
        .await
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    app.state::<ConnectState>()
        .set_sim_connector(Arc::new(Mute));
    let err = cli(&app, &id, CliOptions::default()).await.err().unwrap();
    assert!(
        err.message.contains("check that the device type is right"),
        "{}",
        err.message
    );
    assert!(
        !err.message.contains("The name Nocturne gave"),
        "{}",
        err.message
    );
}

/// A console that asks who is there and has nothing to say to the answer.
struct Mute;

#[async_trait]
impl SimConnector for Mute {
    async fn open(&self, _: &App, _: &LabRef, _: u16, _: u16) -> AppResult<Connection> {
        let (connection, mut backend) = Connection::pair(ConnectionInfo::default(), 64);
        tokio::spawn(async move {
            let data = Output::Data(b"\r\nLogin: ".to_vec().into());
            let _ = backend.output.send(data).await;
            while let Some(input) = backend.input.recv().await {
                if matches!(input, Input::Close) {
                    return;
                }
            }
        });
        Ok(connection)
    }
}

#[tokio::test]
async fn a_device_whose_type_does_not_exist_is_not_said_to_have_answered() {
    let router = Router::default();
    let server = router.serve(&["admin", WITH_OPTIONS]).await;
    let (app, credential) = app_as("admin").await;
    let id = device(&app, &credential, &server, json!({"profile": "mikrotic"})).await;
    // The screen turns the stage `login` into "The device answered". Nobody
    // asked it: without its type there is no name to sign in with.
    let (code, message) = refused(&app, &id).await;
    assert_eq!(code, "not_found");
    assert!(message.contains("`mikrotic`"), "{message}");
    assert_eq!(router.signed_in(), [""; 0]);
}

#[tokio::test]
async fn a_device_that_was_not_reached_is_not_explained_as_a_refused_login() {
    let (app, credential) = app_as("admin").await;
    let server = Router::default().serve(&[WITH_OPTIONS]).await;
    let id = device(&app, &credential, &server, json!({})).await;
    server.shutdown().await;
    let (code, message) = refused(&app, &id).await;
    assert_ne!(code, "auth", "{message}");
    assert!(
        !message.contains("+ct") && !message.contains("not tried again"),
        "{message}"
    );
}

#[tokio::test]
async fn a_jump_host_is_signed_in_to_with_the_plain_name() {
    let (app, credential) = app_as("admin").await;
    let router = Router::default();
    let target = router.serve(&[WITH_OPTIONS]).await;

    // This server takes `admin` and then refuses to forward, so getting past
    // the login is what shows which name the hop was given.
    let hop = router.serve(&["admin"]).await;
    let hop_id = device(&app, &credential, &hop, json!({})).await;
    let id = device(
        &app,
        &credential,
        &target,
        json!({"jump_device_id": hop_id}),
    )
    .await;
    let (code, message) = refused(&app, &id).await;
    assert_ne!(code, "auth", "{message}");
    let chain = jump_chain(&app, Some(&hop_id), "admin@target").unwrap();
    assert_eq!(chain[0].username, "admin");

    // A hop that refuses the login is not explained with the target's name.
    let closed = router.serve(&["somebody"]).await;
    let closed_id = device(&app, &credential, &closed, json!({})).await;
    app.rpc(
        "devices.update",
        json!({"id": id, "jump_device_id": closed_id}),
    )
    .await
    .unwrap();
    let (code, message) = refused(&app, &id).await;
    assert_eq!(code, "auth");
    assert!(message.contains("jump host"), "{message}");
    assert!(!message.contains("+ct"), "{message}");

    // And the chain's own complaints name the target's user as it is.
    let mut lost = inventory::find(&app, &id).unwrap();
    lost.jump_device_id = Some("gone".into());
    let platform = profiles::platform(&app, "mikrotik_routeros").unwrap();
    let err = open_as(&app, &lost, &OpenOptions::default(), Some(&platform))
        .await
        .map(|_| ())
        .expect_err("no such jump host");
    assert!(
        err.message.contains("`gone`") && err.message.contains("admin@127.0.0.1"),
        "{}",
        err.message
    );
}

/// Two routers recorded whole (CHR, 1 January 2027), read over SSH the way a
/// person has it done: what they listed is what is stored, with the letters
/// of its names, and a list one of them does not have is no failure.
#[tokio::test]
async fn a_real_router_is_read_whole_over_ssh() {
    for (captures, prompt, leases, unplaced) in [
        (
            "chr-7.16.2",
            "[admin@Kuliyya-\\D9\\83\\D9\\84\\D9\\8A\\D8\\A9] > ",
            14,
            // The address of an interface whose name cannot be read back.
            Some("address=10.50.0.1/24 network=10.50.0.0 interface=v,lan=5 x"),
        ),
        (
            "chr-6.49.17",
            "[admin@Kuliyya-\\D9\\83\\D9\\84\\D9\\8A\\D8\\A9] > ",
            13,
            None,
        ),
    ] {
        let router = Router {
            whole: Some((captures, prompt)),
            ..Router::default()
        };
        let server = router.serve(&[WITH_OPTIONS]).await;
        let (app, credential) = app_as("admin").await;
        let id = device(&app, &credential, &server, json!({})).await;

        let test = app.rpc("devices.test", json!({"id": id})).await.unwrap();
        assert_eq!(
            (&test["ok"], &test["hostname"]),
            (&json!(true), &json!("Kuliyya-\u{643}\u{644}\u{64a}\u{629}")),
            "{test}"
        );

        let kinds = [
            "routes",
            "leases",
            "address_pools",
            "interfaces",
            "inventory",
        ];
        let started = app
            .rpc("collect.run", json!({"id": id, "kinds": kinds}))
            .await
            .unwrap();
        let job = jobs::wait(&app, started["job_id"].as_str().unwrap())
            .await
            .unwrap();
        let outcome = job.result.unwrap()["devices"][0].clone();
        // A virtual machine has no board to list. Everything else it has.
        let (boards, problems): (Vec<&Value>, Vec<&Value>) = outcome["problems"]
            .as_array()
            .unwrap()
            .iter()
            .partition(|problem| problem["kind"] == "inventory");
        assert_eq!(boards.len(), 1, "{captures}: {outcome}");
        assert_eq!(boards[0]["code"], "unsupported");
        assert_eq!(
            problems.len(),
            usize::from(unplaced.is_some()),
            "{captures}: {outcome}"
        );
        if let Some(said) = unplaced {
            let message = problems[0]["message"].as_str().unwrap();
            assert!(message.contains(said), "{message}");
        }

        let rows = async |kind: &str| {
            let found = app
                .rpc("collect.get", json!({"id": id, "kind": kind}))
                .await
                .unwrap();
            found["rows"].as_array().unwrap().clone()
        };
        let found = rows("leases").await;
        assert_eq!(found.len(), leases, "{captures}");
        assert!(
            found
                .iter()
                .any(|lease| lease["name"] == "\u{637}\u{627}\u{644}\u{628}-2"
                    && lease["state"] == "active"
                    && lease["interface"] == "ether1"),
            "{captures}: {found:?}"
        );
        assert_eq!(rows("address_pools").await.len(), 3, "{captures}");
        // A name the console cut inside a letter reaches the store whole.
        let found = rows("interfaces").await;
        let letters = found
            .iter()
            .find(|interface| interface["name"] == "d-letters")
            .unwrap_or_else(|| panic!("d-letters in {captures}"));
        assert_eq!(letters["description"], "\u{637}".repeat(700), "{captures}");
        let found = rows("routes").await;
        let off = found
            .iter()
            .find(|route| route["prefix"] == "172.19.0.0/16")
            .unwrap_or_else(|| panic!("the route that is off, in {captures}"));
        assert_eq!(
            (&off["disabled"], &off["active"], &off["next_hop"]),
            (&json!(true), &json!(false), &json!("10.40.0.98")),
            "{captures}"
        );
    }
}
