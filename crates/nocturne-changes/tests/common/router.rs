//! A MikroTik router to try changes on: a console behind a connection, with
//! the prompt, the export and the refusals of the real thing, and a
//! configuration that what is typed changes item by item.
//!
//! What a line does to the items is carried out by the same code that predicts
//! it (`nocturne_drivers::routeros`), so nothing here proves that code right:
//! `nocturne-drivers/tests/routeros_real.rs` does, and `real_router.rs` beside
//! this takes the whole way to a real router. What is tried on this one is
//! what the change pipeline makes of it.

use std::sync::Arc;

use async_trait::async_trait;
use nocturne_app::connect::{ConnectState, SimConnector};
use nocturne_app::model::LabRef;
use nocturne_app::{App, AppError, AppResult};
use nocturne_drivers::routeros::{Config, read};
use nocturne_transport::{Backend, Connection, ConnectionInfo, Input, Output, TransportKind};
use parking_lot::Mutex;
use serde_json::json;

#[derive(Default)]
pub struct State {
    name: String,
    pub config: Config,
    /// Every line that was typed, reads included.
    pub seen: Vec<String>,
    /// A line with any of these in it is refused.
    pub reject: Vec<String>,
}

#[derive(Clone)]
pub struct Router(Arc<Mutex<State>>);

impl Router {
    pub fn with<T>(&self, work: impl FnOnce(&mut State) -> T) -> T {
        work(&mut self.0.lock())
    }

    pub fn export(&self) -> String {
        self.with(|state| state.config.lines().join("\n") + "\n")
    }

    pub fn load(&self, export: &str) {
        self.with(|state| state.config = Config::read(export));
    }

    /// What was typed that is not a read.
    pub fn sent(&self) -> Vec<String> {
        self.with(|state| {
            state
                .seen
                .iter()
                .filter(|line| !line.ends_with("print") && !line.starts_with("/export"))
                .cloned()
                .collect()
        })
    }

    fn answer(&self, typed: &str) -> String {
        self.with(|state| {
            state.seen.push(typed.to_string());
            match typed {
                "/export terse" => format!(
                    "# 2027-01-01 12:00:00 by RouterOS 7.16.2\n# software id = \n#\n{}\n",
                    state.config.lines().join("\n")
                ),
                "/system identity print" => format!("  name: {}\n", state.name),
                "/system resource print" => "                   uptime: 1h2m3s\n                  version: 7.16.2 (stable)\n             architecture-name: x86_64\n               board-name: CHR QEMU Standard PC\n                 platform: MikroTik\n".into(),
                _ if typed.ends_with(" print detail") || typed.ends_with(" print") => String::new(),
                _ if state.reject.iter().any(|bad| typed.contains(bad.as_str())) => {
                    "failure: not allowed here\n".into()
                }
                _ => {
                    for line in read::read(typed) {
                        if let Err(why) = state.config.apply(&line) {
                            return format!("failure: {why}\n");
                        }
                    }
                    String::new()
                }
            }
        })
    }

    async fn serve(self, mut backend: Backend) {
        let prompt = format!("[admin@{}] > ", self.with(|state| state.name.clone()));
        let output = backend.output.clone();
        let send = |text: String| {
            let output = output.clone();
            async move {
                let _ = output
                    .send(Output::Data(text.replace('\n', "\r\n").into_bytes().into()))
                    .await;
            }
        };
        send(format!("\n{prompt}")).await;
        let mut line: Vec<u8> = Vec::new();
        while let Some(input) = backend.input.recv().await {
            let bytes = match input {
                Input::Data(bytes) => bytes,
                Input::Close => break,
                _ => continue,
            };
            for byte in bytes.iter().copied() {
                if byte != b'\r' {
                    line.push(byte);
                    continue;
                }
                let typed = String::from_utf8_lossy(&std::mem::take(&mut line))
                    .trim()
                    .to_string();
                if typed == "quit" {
                    let _ = backend.output.send(Output::Closed { reason: None }).await;
                    return;
                }
                let answer = if typed.is_empty() {
                    String::new()
                } else {
                    self.answer(&typed)
                };
                send(format!("{typed}\n{answer}{prompt}")).await;
            }
        }
    }
}

struct Console(Router);

#[async_trait]
impl SimConnector for Console {
    async fn open(&self, _: &App, lab: &LabRef, _: u16, _: u16) -> AppResult<Connection> {
        let name = self.0.with(|state| state.name.clone());
        if lab.node != name {
            return Err(AppError::not_found(format!("lab node `{}`", lab.node)));
        }
        let (connection, backend) = Connection::pair(
            ConnectionInfo {
                kind: Some(TransportKind::Sim),
                peer: format!("lab:{name}"),
                ..ConnectionInfo::default()
            },
            256,
        );
        tokio::spawn(self.0.clone().serve(backend));
        Ok(connection)
    }
}

/// An app with one MikroTik router, of the device type that ships, and the
/// router's id in it.
pub async fn router(name: &str, export: &str) -> (App, String, Router) {
    let lab = super::lab(&["unused"]).await;
    let router = Router(Arc::new(Mutex::new(State {
        name: name.into(),
        config: Config::read(export),
        ..State::default()
    })));
    lab.app
        .state::<ConnectState>()
        .set_sim_connector(Arc::new(Console(router.clone())));
    let device = lab
        .app
        .rpc(
            "devices.create",
            json!({"name": name, "profile": "mikrotik_routeros", "credential_id": lab.credential_id,
                "address": "192.168.88.1", "lab": {"lab_id": "testlab", "node": name}}),
        )
        .await
        .expect("the router is in the inventory");
    let id = device["id"].as_str().expect("an id").to_string();
    (lab.app.clone(), id, router)
}
