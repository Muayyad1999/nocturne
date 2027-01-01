//! `labs.expose`: a real TCP port bridged to a node's console, so PuTTY,
//! Ansible or a monitoring tool can reach a simulated device.
//!
//! The servers hold the console opener, never an `App`: an `App` reachable
//! from the app's own state map would keep the application alive for ever.
//! A task started with the shutdown token (and holding no `App` either) closes
//! every exposed port when the application stops.

use std::collections::HashMap;
use std::net::{IpAddr, SocketAddr};
use std::sync::{Arc, OnceLock};

use async_trait::async_trait;
use nocturne_app::model::LabRef;
use nocturne_app::util::new_id;
use nocturne_app::{App, AppError, AppResult, Router};
use nocturne_transport::Connection;
use nocturne_transport::serve::{
    ServerHandle, SessionHandler, SshServerConfig, serve_ssh, serve_telnet,
};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::console::Opener;
use crate::{api, model};

#[derive(Default)]
pub struct ExposeState {
    opener: OnceLock<Opener>,
    servers: Mutex<HashMap<String, Exposure>>,
}

struct Exposure {
    row: ExposedRow,
    handle: Option<ServerHandle>,
}

/// One exposed console, as `labs.exposed` lists it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ExposedRow {
    pub id: String,
    pub lab_id: String,
    pub lab: String,
    pub node: String,
    /// `ssh` or `telnet`.
    pub protocol: String,
    /// `127.0.0.1:34567`, what a client connects to.
    pub address: String,
    pub opened_at: i64,
    /// Whether the simulated device asks for a login of its own. The port
    /// itself lets everybody in: with `false`, whoever reaches it works on the
    /// device. `None` when the device could not be asked (it is switched off,
    /// or its lab is being reset).
    pub asks_login: Option<bool>,
}

/// Remember how to open consoles, and close every port at shutdown.
pub fn install(app: &App, opener: Opener) {
    let state = app.state::<ExposeState>();
    let _ = state.opener.set(opener);
    let token = app.shutdown_token();
    let state = state.clone();
    // Not `app.spawn`: that drops the task at shutdown, and this task's whole
    // job is what happens then. It holds no `App`, so nothing is kept alive.
    tokio::spawn(async move {
        token.cancelled().await;
        close_all(&state).await;
    });
}

async fn close_all(state: &ExposeState) {
    let handles: Vec<ServerHandle> = {
        let mut servers = state.servers.lock();
        servers
            .drain()
            .filter_map(|(_, mut exposure)| exposure.handle.take())
            .collect()
    };
    for handle in handles {
        handle.shutdown().await;
    }
}

/// Close everything exposed for one lab (it was deleted).
pub async fn close_lab(app: &App, lab_id: &str) {
    let state = app.state::<ExposeState>();
    let handles: Vec<ServerHandle> = {
        let mut servers = state.servers.lock();
        let ids: Vec<String> = servers
            .iter()
            .filter(|(_, exposure)| exposure.row.lab_id == lab_id)
            .map(|(id, _)| id.clone())
            .collect();
        ids.iter()
            .filter_map(|id| {
                servers
                    .get_mut(id)
                    .and_then(|exposure| exposure.handle.take())
            })
            .collect()
    };
    state
        .servers
        .lock()
        .retain(|_, exposure| exposure.row.lab_id != lab_id);
    for handle in handles {
        handle.shutdown().await;
    }
}

/// Whether each of these nodes of a lab asks for a login at its console, by
/// the only sure way: open it and see what it says.
fn asks_login(app: &App, lab_id: &str, nodes: &[&str]) -> Vec<Option<bool>> {
    let asked = api::read(app, lab_id, |sim| {
        Ok(nodes
            .iter()
            .map(|node| {
                let console = sim.console_open(sim.node_by_name(node)?).ok()?;
                let said = sim.console_output(console);
                sim.console_close(console);
                let said = String::from_utf8_lossy(&said).trim_end().to_string();
                Some(said.ends_with("Username:") || said.ends_with("Password:"))
            })
            .collect())
    });
    asked.unwrap_or_else(|_| vec![None; nodes.len()])
}

/// What an SSH client is told before it is asked for a user and a password.
///
/// The port takes any: a console has no login of its own, on a real device as
/// little as here, and what this server passes on is the console. Where the
/// device's configuration sets a login, the device asks for it next. A person
/// who types a password and gets in has to be told that it was not checked.
fn ssh_banner(node: &str) -> String {
    format!(
        "This is the console of {node}, a simulated device in Nocturne.\r\n\
         This port takes any user name and any password. If the device has a \
         login of its own, it asks for it next.\r\n"
    )
}

/// Opens a console for every client the little server accepts.
struct ConsoleHandler {
    opener: Opener,
    lab: LabRef,
}

#[async_trait]
impl SessionHandler for ConsoleHandler {
    async fn open(
        &self,
        _peer: SocketAddr,
        _user: Option<&str>,
        cols: u16,
        rows: u16,
    ) -> Option<Connection> {
        match self.opener.open(&self.lab, cols, rows).await {
            Ok(connection) => Some(connection),
            Err(err) => {
                tracing::warn!(%err, node = %self.lab.node, "a client could not be given a lab console");
                None
            }
        }
    }
}

#[derive(Deserialize)]
struct ExposeParams {
    lab_id: String,
    node: String,
    protocol: String,
    #[serde(default)]
    port: Option<u16>,
    #[serde(default)]
    bind: Option<String>,
}

#[derive(Deserialize)]
struct UnexposeParams {
    id: String,
}

async fn expose(app: &App, params: ExposeParams) -> AppResult<ExposedRow> {
    let record = model::load(app, &params.lab_id)?;
    let protocol = params.protocol.to_lowercase();
    if protocol != "ssh" && protocol != "telnet" {
        return Err(AppError::invalid(format!(
            "`{}` is not a protocol to expose a console on; use `ssh` or `telnet`",
            params.protocol
        )));
    }
    // The node must exist; starting the lab is left to the first client.
    let node_exists = record
        .spec
        .nodes
        .iter()
        .any(|node| node.name == params.node.trim());
    if !node_exists {
        return Err(AppError::not_found(format!(
            "node `{}` in lab `{}`",
            params.node,
            record.name()
        )));
    }
    if crate::devices::node_profile(
        &record
            .spec
            .nodes
            .iter()
            .find(|node| node.name == params.node.trim())
            .map(|node| node.model.clone())
            .unwrap_or_default(),
    )
    .is_none()
    {
        return Err(AppError::invalid(format!(
            "`{}` has no command line, so there is no console to expose",
            params.node
        )));
    }

    let settings = model::settings(app);
    let bind = params.bind.unwrap_or(settings.expose_bind);
    let address: IpAddr = bind.trim().parse().map_err(|_| {
        AppError::invalid(format!(
            "`{bind}` is not an IP address to listen on; use 127.0.0.1 or 0.0.0.0"
        ))
    })?;
    if !address.is_loopback() {
        app.require_local_access("exposing a lab console to the network")?;
    }
    let socket = SocketAddr::new(address, params.port.unwrap_or(0));

    let opener = app
        .state::<ExposeState>()
        .opener
        .get()
        .cloned()
        .ok_or_else(|| AppError::unavailable("the lab simulator is not available"))?;
    let handler = Arc::new(ConsoleHandler {
        opener,
        lab: LabRef {
            lab_id: record.id.clone(),
            node: params.node.trim().to_string(),
        },
    });
    let handle = match protocol.as_str() {
        "ssh" => serve_ssh(
            SshServerConfig {
                bind: socket,
                // A lab console has no login of its own: the simulated device
                // asks for one if its configuration says so.
                users: Vec::new(),
                host_key: None,
                banner: Some(ssh_banner(params.node.trim())),
            },
            handler,
        )
        .await
        .map_err(AppError::from)?,
        _ => serve_telnet(socket, handler)
            .await
            .map_err(AppError::from)?,
    };

    let row = ExposedRow {
        id: new_id(),
        lab_id: record.id.clone(),
        lab: record.name().to_string(),
        node: params.node.trim().to_string(),
        protocol: protocol.clone(),
        address: handle.local_addr().to_string(),
        opened_at: nocturne_app::util::now_ms(),
        asks_login: asks_login(app, &record.id, &[params.node.trim()])
            .pop()
            .flatten(),
    };
    app.state::<ExposeState>().servers.lock().insert(
        row.id.clone(),
        Exposure {
            row: row.clone(),
            handle: Some(handle),
        },
    );
    app.audit(
        "labs.expose",
        None,
        format!(
            "Exposed the console of `{}/{}` over {protocol} on {}",
            record.name(),
            row.node,
            row.address
        ),
        json!({"lab_id": record.id, "node": row.node, "address": row.address}),
    );
    Ok(row)
}

pub fn init(router: &mut Router) {
    router.add("labs.expose", |app: App, params: ExposeParams| async move {
        expose(&app, params).await
    });
    router.add(
        "labs.exposed",
        |app: App, _: nocturne_app::NoParams| async move {
            let mut rows: Vec<ExposedRow> = app
                .state::<ExposeState>()
                .servers
                .lock()
                .values()
                .map(|exposure| exposure.row.clone())
                .collect();
            rows.sort_by_key(|row| row.opened_at);
            // Asked again: a login may have been configured since.
            let mut by_lab: HashMap<String, Vec<usize>> = HashMap::new();
            for (at, row) in rows.iter().enumerate() {
                by_lab.entry(row.lab_id.clone()).or_default().push(at);
            }
            for (lab_id, at) in by_lab {
                let nodes: Vec<&str> = at.iter().map(|&at| rows[at].node.as_str()).collect();
                let asked = asks_login(&app, &lab_id, &nodes);
                for (at, asks) in at.into_iter().zip(asked) {
                    rows[at].asks_login = asks;
                }
            }
            Ok(rows)
        },
    );
    router.add(
        "labs.unexpose",
        |app: App, params: UnexposeParams| async move {
            let exposure = app.state::<ExposeState>().servers.lock().remove(&params.id);
            let Some(mut exposure) = exposure else {
                return Err(AppError::not_found(format!(
                    "exposed console `{}`",
                    params.id
                )));
            };
            if let Some(handle) = exposure.handle.take() {
                handle.shutdown().await;
            }
            app.audit(
                "labs.unexpose",
                None,
                format!(
                    "Stopped serving the console of `{}/{}` on {}",
                    exposure.row.lab, exposure.row.node, exposure.row.address
                ),
                json!({"lab_id": exposure.row.lab_id, "node": exposure.row.node}),
            );
            Ok(json!({"closed": true}))
        },
    );
}
