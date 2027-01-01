//! The name the change pipeline signs in with on a device type that takes
//! session options behind the user name.

mod common;

use std::sync::Arc;

use common::*;
use nocturne_app::testing::FakeDevice;
use nocturne_transport::Connection;
use nocturne_transport::serve::{SessionHandler, SshServerConfig, serve_ssh};
use parking_lot::Mutex;
use serde_json::json;

const WITH_OPTIONS: &str = "admin+ct511w4098h";

/// The fake switch behind an SSH server that keeps who signed in.
struct Door {
    fake: FakeDevice,
    names: Arc<Mutex<Vec<String>>>,
}

#[async_trait::async_trait]
impl SessionHandler for Door {
    async fn open(
        &self,
        _peer: std::net::SocketAddr,
        user: Option<&str>,
        _cols: u16,
        _rows: u16,
    ) -> Option<Connection> {
        self.names.lock().push(user.unwrap_or_default().to_string());
        Some(self.fake.connection())
    }
}

#[tokio::test]
async fn a_change_signs_in_with_the_session_options_and_is_recorded_without_them() {
    // The suffix is the shipped RouterOS profile's, so this follows it.
    let (registry, _) = nocturne_drivers::profile::Registry::builtin();
    let suffix = &registry
        .get("mikrotik_routeros")
        .expect("the RouterOS profile")
        .profile
        .cli
        .login
        .username_suffix;
    let profile = styled_profile("test_routeros_login", "routeros", "mikrotik_routeros").replace(
        "  enable: {}\n",
        &format!("  enable: {{}}\n  login: {{username_suffix: '{suffix}'}}\n"),
    );
    assert!(profile.contains("username_suffix"), "{profile}");
    let lab = lab_with(&["R1"], &[profile]).await;
    let app = &lab.app;
    load(
        &lab,
        "R1",
        "/interface bridge add name=bridge\n/ip address add address=10.0.0.2/24 interface=bridge\n",
    );

    let names = Arc::new(Mutex::new(Vec::new()));
    let server = serve_ssh(
        SshServerConfig {
            // Nobody else is let in, so a step that signed in otherwise fails.
            users: vec![(WITH_OPTIONS.into(), "pw".into())],
            ..SshServerConfig::default()
        },
        Arc::new(Door {
            fake: lab.fake("R1").clone(),
            names: names.clone(),
        }),
    )
    .await
    .expect("an SSH server");
    let device = app
        .rpc(
            "devices.create",
            json!({
                "name": "edge-rtr", "address": "127.0.0.1", "port": server.local_addr().port(),
                "profile": "test_routeros_login", "credential_id": lab.credential_id,
            }),
        )
        .await
        .expect("the router");

    let change = planned(
        app,
        device["id"].as_str().expect("id"),
        json!({"type": "lines", "lines": ["/ip dns static add name=printer.lab address=10.0.0.40"]}),
        json!({"guard_minutes": 0, "verify": {"config": false, "neighbors": false, "interfaces": false}}),
    )
    .await;
    let read = names.lock().len();
    assert!(read > 0, "planning reads the device");
    let applied = apply(app, &change).await;
    assert_eq!(target_state(&applied), "applied", "{applied:#}");
    assert!(lab.fake("R1").running_config().contains("printer.lab"));

    let names = names.lock().clone();
    assert!(names.len() > read, "applying signs in again: {names:?}");
    assert!(names.iter().all(|name| name == WITH_OPTIONS), "{names:?}");

    // The record of the change and the audit trail know a user, not options.
    let trail = audit(app);
    assert!(!trail.is_empty());
    assert!(
        trail.iter().all(|(_, message)| !message.contains("+ct")),
        "{trail:?}"
    );
    assert!(!applied.to_string().contains("+ct"), "{applied:#}");
    server.shutdown().await;
}
