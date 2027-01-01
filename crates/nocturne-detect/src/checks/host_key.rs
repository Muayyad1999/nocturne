//! `host_key_changed`: a device presented an SSH host key that is not the
//! one remembered for it.

use serde_json::{Value, json};

use nocturne_app::model::{Device, Transport, collections};
use nocturne_app::{App, connect};

use super::compact;
use crate::DetectState;
use crate::catalogue::HOST_KEY_CHANGED;
use crate::hits;
use crate::model::{Finding, Severity};

/// How long the same key from the same host is the same finding. The
/// monitor and the backups reconnect all day, and the core announces the
/// mismatch on every attempt; one hit says it, the alert stays open, and a
/// day later it is worth saying again if it is still so.
const REPEAT_MS: i64 = 24 * 60 * 60_000;

/// What the findings of this host and port begin with, wherever they are
/// remembered. A space, because an IPv6 address has colons of its own.
fn beginning(host: &str, port: u64) -> String {
    format!("{host} {port} ")
}

/// Whether somebody has trusted this key meanwhile.
async fn trusted_since(app: &App, payload: &Value) -> bool {
    // Checking is off: the key is the trusted one because it was shown.
    if payload["accepted"] == true {
        return false;
    }
    match app.rpc("hostkeys.list", Value::Null).await {
        Ok(known) => known.as_array().into_iter().flatten().any(|known| {
            known["host"] == payload["host"]
                && known["port"] == payload["port"]
                && known["fingerprint"] == payload["presented"]["fingerprint"]
        }),
        Err(err) => {
            tracing::warn!(%err, "the trusted host keys could not be read");
            false
        }
    }
}

/// `hostkeys.changed {host, port, decided}`: once somebody has trusted a key
/// for this host, or forgotten the old one, nothing that was said about its
/// keys is open any more, and a key that is refused after that is news again.
///
/// That the host shows the right key again is not a decision. Somebody who
/// steps in between now and then looks just like it.
pub async fn decided(app: &App, payload: &Value) {
    let (Some(host), Some(port), Some(true)) = (
        payload["host"].as_str(),
        payload["port"].as_u64(),
        payload["decided"].as_bool(),
    ) else {
        return;
    };
    app.state::<DetectState>()
        .forget_sightings(&beginning(host, port));
    hits::clear(
        app,
        HOST_KEY_CHANGED,
        "Somebody decided about the host's key.",
        |hit| {
            let evidence = &hit.evidence;
            (evidence["host"] == host && evidence["port"] == port)
                .then(|| evidence["presented"]["fingerprint"].as_str())
                .flatten()
                .map(|presented| format!("{host}:{port}:{presented}"))
        },
    )
    .await;
}

/// The inventory devices a host and port belong to.
///
/// The verifier knows an address, not a device, and nothing stops two
/// devices from sharing one (a console server, a NAT). All of them are named
/// in the evidence; the hit is filed under a device only when there is
/// exactly one, because picking one of several would be a guess.
fn devices_at(app: &App, host: &str, port: u64) -> Vec<Device> {
    let devices: Vec<Device> = app.store().list(collections::DEVICES).unwrap_or_default();
    let host = connect::canonical_host(host);
    devices
        .into_iter()
        .filter(|device| device.transport == Transport::Ssh)
        .filter(|device| connect::canonical_host(&device.address) == host)
        .filter(|device| u64::from(device.port.unwrap_or(22)) == port)
        .collect()
}

/// `connect.host_key_changed {host, port, known: {algorithm, fingerprint,
/// first_seen}, presented: {algorithm, fingerprint, openssh}}`.
pub async fn check(app: &App, payload: &Value, at: i64) -> Option<Finding> {
    let host = payload["host"].as_str()?;
    let port = payload["port"].as_u64()?;
    let presented = payload["presented"]["fingerprint"].as_str()?;
    // Met just before somebody trusted it, and judged after: an alert raised
    // now would stay open, because nothing is left to decide.
    if trusted_since(app, payload).await {
        return None;
    }
    let devices = devices_at(app, host, port);
    let device = match devices.as_slice() {
        [only] => Some(only),
        _ => None,
    };
    let seen_as = format!("{}{presented}", beginning(host, port));
    if !app
        .state::<DetectState>()
        .first_sighting(&seen_as, at, REPEAT_MS)
    {
        return None;
    }

    // With checking switched off the core announces the mismatch and then
    // connects anyway, which is the worse of the two outcomes and has to be
    // said: nothing was refused.
    let policy = connect::connection_settings(app).host_key_policy;
    let went_ahead = policy == "accept";
    let who = match device {
        Some(device) => device.name.clone(),
        None => format!("{host}:{port}"),
    };
    let title = if went_ahead {
        format!(
            "{who} presented a different SSH host key, and the connection went ahead because host key checking is off"
        )
    } else {
        format!("{who} presented a different SSH host key")
    };
    Some(Finding {
        detection: HOST_KEY_CHANGED,
        at,
        device_id: device.map(|device| device.id.clone()),
        severity: Severity::Critical,
        title,
        evidence: compact(json!({
            "decided_from": "connect.host_key_changed",
            "host": host,
            "port": port,
            "known": {
                "algorithm": payload["known"]["algorithm"],
                "fingerprint": payload["known"]["fingerprint"],
                "first_seen": payload["known"]["first_seen"],
            },
            "presented": {
                "algorithm": payload["presented"]["algorithm"],
                "fingerprint": presented,
            },
            "device_ids": devices.iter().map(|device| device.id.as_str()).collect::<Vec<_>>(),
            "host_key_policy": policy,
            "connection": if went_ahead { "went_ahead" } else { "refused" },
        })),
        place: Some(format!("{host}:{port}")),
        key: format!("{host}:{port}:{presented}"),
        detail: "Decided from the SSH connection itself: the key the host presented is not the one remembered for it. Either the device was replaced or re-keyed, or something is answering in its place.".into(),
    })
}
