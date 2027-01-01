//! Which name a person's own session signs in with on a device type that has
//! login options: the credential's, as it is. The options turn colours off
//! and fix the width, which is what a program wants and a person does not.

mod common;

use std::net::SocketAddr;
use std::sync::Arc;

use common::{SECRET, credential, open_device, session_id};
use nocturne_transport::serve::{SessionHandler, SshServerConfig, serve_ssh};
use nocturne_transport::{Connection, ConnectionInfo};
use parking_lot::Mutex;
use serde_json::json;

/// Opens a silent console and keeps the name of whoever asked for it.
#[derive(Default)]
struct Doorman {
    names: Mutex<Vec<String>>,
    consoles: Mutex<Vec<nocturne_transport::Backend>>,
}

#[async_trait::async_trait]
impl SessionHandler for Doorman {
    async fn open(
        &self,
        _peer: SocketAddr,
        user: Option<&str>,
        _cols: u16,
        _rows: u16,
    ) -> Option<Connection> {
        self.names.lock().push(user.unwrap_or_default().to_string());
        let (connection, backend) = Connection::pair(ConnectionInfo::default(), 16);
        self.consoles.lock().push(backend);
        Some(connection)
    }
}

#[tokio::test]
async fn a_terminal_on_a_routeros_device_signs_in_with_the_plain_name() {
    let doorman = Arc::new(Doorman::default());
    let server = serve_ssh(
        SshServerConfig {
            users: vec![("admin".into(), SECRET.into())],
            ..SshServerConfig::default()
        },
        doorman.clone(),
    )
    .await
    .expect("an SSH server");
    let app = common::builder().build();
    let credential = credential(&app, "routers", "admin", SECRET).await;
    let device = app
        .rpc(
            "devices.create",
            json!({
                "name": "core-rtr", "address": "127.0.0.1", "port": server.local_addr().port(),
                "profile": "mikrotik_routeros", "credential_id": credential,
            }),
        )
        .await
        .expect("device");
    let id = device["id"].as_str().expect("id");

    let opened = open_device(&app, id).await.expect("the terminal opens");
    assert_eq!(*doorman.names.lock(), ["admin"]);
    app.rpc("terminal.close", json!({"session_id": session_id(&opened)}))
        .await
        .expect("close");

    // This server has no SFTP, and says so only to somebody it let in.
    let refused = app
        .rpc("sftp.open", json!({"device_id": id}))
        .await
        .expect_err("no SFTP here");
    assert_ne!(refused.code, "auth", "{}", refused.message);
    server.shutdown().await;
}
