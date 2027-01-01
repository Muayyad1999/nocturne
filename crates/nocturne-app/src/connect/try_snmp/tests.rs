//! `devices.test` against agents that really answer over UDP: the engine's own
//! on loopback, and net-snmp's where it is installed.

use std::collections::BTreeMap;
use std::net::UdpSocket;

use nocturne_snmp::{Agent, Oid, Value as Snmp, oids};
use serde_json::{Value, json};

use super::super::tests::ssh_server;
use crate::app::App;
use crate::testing::{Lab, builder, lab};

const COMMUNITY: &str = "campusread";
/// How a managed PoE switch describes itself. Written from the maker's
/// documents, not recorded from a device.
const POE_SWITCH: &str = "ONV-H3108PLS-I Managed Industrial PoE Switch, firmware V1.0.4";
/// The first line a Catalyst 2960 answers `sysDescr` with.
const CATALYST: &str = "Cisco IOS Software, C2960 Software (C2960-LANBASEK9-M), Version 15.0(2)SE11, RELEASE SOFTWARE (fc3)";

/// An agent on a port of its own, answering for as long as the test runs.
struct Switch {
    agent: Agent,
    port: u16,
    _running: tokio::task::JoinHandle<()>,
}

async fn switch(view: BTreeMap<Oid, Snmp>) -> Switch {
    let agent = Agent::bind("127.0.0.1:0".parse().unwrap(), COMMUNITY)
        .await
        .expect("the agent binds");
    agent.set_view(view);
    let port = agent.local_addr().port();
    let running = tokio::spawn({
        let agent = agent.clone();
        async move {
            let _ = agent.run().await;
        }
    });
    Switch {
        agent,
        port,
        _running: running,
    }
}

fn oid(text: &str) -> Oid {
    text.parse().unwrap()
}

fn text(value: &str) -> Snmp {
    Snmp::OctetString(value.as_bytes().to_vec())
}

/// Nothing but what an agent says about itself.
fn system(name: &str, description: &str) -> BTreeMap<Oid, Snmp> {
    BTreeMap::from([
        (oid(oids::SYS_NAME), text(name)),
        (oid(oids::SYS_DESCR), text(description)),
        // The enterprise number of a maker no built-in device type knows.
        (
            oid(oids::SYS_OBJECT_ID),
            Snmp::Oid(oid("1.3.6.1.4.1.32473.1")),
        ),
    ])
}

/// [`system`] and a port.
fn with_ports(name: &str, description: &str) -> BTreeMap<Oid, Snmp> {
    let mut view = system(name, description);
    view.insert(oid(oids::IF_DESCR).child(1), text("Port 1"));
    view
}

/// A UDP port nobody listens on.
fn nobody() -> u16 {
    let socket = UdpSocket::bind("127.0.0.1:0").unwrap();
    socket.local_addr().unwrap().port()
}

/// A port that never answers and knows whether anything was sent to it.
struct Ear(UdpSocket);

impl Ear {
    fn new() -> Ear {
        let socket = UdpSocket::bind("127.0.0.1:0").unwrap();
        socket.set_nonblocking(true).unwrap();
        Ear(socket)
    }

    fn port(&self) -> u16 {
        self.0.local_addr().unwrap().port()
    }

    fn heard(&self) -> bool {
        // As large as a question can be: Windows calls a cut-off datagram an
        // error, which would look like silence.
        self.0.recv(&mut [0; 65_535]).is_ok()
    }
}

async fn credential(app: &App, mut params: Value) -> String {
    params["name"] = params
        .get("name")
        .cloned()
        .unwrap_or_else(|| json!("Switches over SNMP"));
    app.rpc("credentials.create", params).await.unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string()
}

async fn community(app: &App) -> String {
    credential(
        app,
        json!({"snmp_version": "v2c", "snmp_community": COMMUNITY}),
    )
    .await
}

/// A device that is only monitored, asked over SNMP with `login` at `port`.
async fn monitored(app: &App, name: &str, login: Option<&str>, port: u16) -> String {
    let device = app
        .rpc(
            "devices.create",
            json!({"name": name, "address": "127.0.0.1", "transport": "none",
                   "monitor": {"snmp": true, "snmp_credential_id": login, "snmp_port": port}}),
        )
        .await
        .unwrap();
    device["id"].as_str().unwrap().to_string()
}

async fn test(app: &App, id: &str) -> Value {
    app.rpc("devices.test", json!({"id": id})).await.unwrap()
}

/// The device type kept for a device that nobody chose one for.
async fn recognised_as(app: &App, id: &str) -> Value {
    app.rpc("devices.get", json!({"id": id})).await.unwrap()["state"]["detected_profile"].clone()
}

fn message(error: &Value) -> &str {
    error["message"].as_str().unwrap_or_default()
}

async fn bench() -> Lab {
    lab(builder(), &["R1"]).await
}

#[tokio::test]
async fn a_device_that_is_only_monitored_can_be_given_a_community() {
    let bench = bench().await;
    let app = &bench.app;
    let switch = switch(with_ports("PoE-SW-05", POE_SWITCH)).await;
    let login = community(app).await;
    let id = monitored(app, "PoE-SW-05", Some(&login), switch.port).await;

    let answer = test(app, &id).await;
    assert_eq!(answer["ok"], true, "{answer}");
    assert_eq!(answer["failed_at"], Value::Null);
    assert_eq!(answer["snmp"]["ok"], true);
    assert_eq!(answer["snmp"]["sys_name"], "PoE-SW-05");
    assert_eq!(answer["snmp"]["sys_descr"], POE_SWITCH);
    assert_eq!(answer["snmp"]["warnings"], json!([]));
    assert_eq!(answer["snmp"]["error"], Value::Null);
    assert!(answer["snmp"]["elapsed_ms"].is_u64());
    // Nothing built in knows this maker, and nothing is made up for it.
    assert_eq!(answer["snmp"]["detection"], Value::Null);
}

#[tokio::test]
async fn the_check_asks_snmp_too_and_says_the_name_it_answered() {
    let bench = bench().await;
    let app = &bench.app;
    let server = ssh_server("127.0.0.1:0".parse().unwrap(), bench.fake("R1")).await;
    let switch = switch(with_ports("AS1", CATALYST)).await;
    // The login of the command line holds the community as well, so nothing
    // has to be chosen for SNMP.
    app.rpc(
        "credentials.update",
        json!({"id": bench.credential_id, "snmp_version": "v2c", "snmp_community": COMMUNITY}),
    )
    .await
    .unwrap();
    let device = app
        .rpc(
            "devices.create",
            json!({"name": "both", "address": "127.0.0.1", "port": server.local_addr().port(),
                   "profile": "test_ios", "credential_id": bench.credential_id,
                   "monitor": {"snmp": true, "snmp_port": switch.port}}),
        )
        .await
        .unwrap();
    let id = device["id"].as_str().unwrap();

    let answer = test(app, id).await;
    assert_eq!(
        (answer["ok"].as_bool(), answer["hostname"].as_str()),
        (Some(true), Some("R1")),
        "{answer}"
    );
    assert_eq!(
        (
            answer["snmp"]["ok"].as_bool(),
            answer["snmp"]["sys_name"].as_str()
        ),
        (Some(true), Some("AS1"))
    );

    // Switched off, it is not asked and nothing is said about it.
    app.rpc(
        "devices.update",
        json!({"id": id, "monitor": {"snmp": false, "snmp_port": switch.port}}),
    )
    .await
    .unwrap();
    let answer = test(app, id).await;
    assert_eq!(answer["ok"], true);
    assert_eq!(answer["snmp"], Value::Null);
}

#[tokio::test]
async fn a_login_that_fails_does_not_hide_that_snmp_answers() {
    let bench = bench().await;
    let app = &bench.app;
    let switch = switch(with_ports("AS1", CATALYST)).await;
    let login = community(app).await;
    // Nobody listens for SSH there.
    let closed = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let device = app
        .rpc(
            "devices.create",
            json!({"name": "half", "address": "127.0.0.1", "port": closed,
                   "credential_id": bench.credential_id,
                   "monitor": {"snmp": true, "snmp_credential_id": login, "snmp_port": switch.port}}),
        )
        .await
        .unwrap();
    let id = device["id"].as_str().unwrap();

    let answer = test(app, id).await;
    assert_eq!(
        (answer["ok"].as_bool(), answer["failed_at"].as_str()),
        (Some(false), Some("connect")),
        "{answer}"
    );
    assert_eq!(answer["snmp"]["sys_name"], "AS1");
    assert_eq!(answer["snmp"]["detection"]["profile_id"], "cisco_ios");
    // The login will say what the device is, by asking the device. A type
    // kept from here would stop it from asking.
    assert_eq!(recognised_as(app, id).await, Value::Null);
}

#[tokio::test(start_paused = true)]
async fn silence_is_told_as_silence_and_does_not_spoil_the_login() {
    let bench = bench().await;
    let app = &bench.app;
    let login = community(app).await;
    let port = nobody();
    let id = monitored(app, "quiet", Some(&login), port).await;

    let answer = test(app, &id).await;
    assert_eq!(
        (answer["ok"].as_bool(), answer["failed_at"].as_str()),
        (Some(false), Some("snmp")),
        "{answer}"
    );
    assert_eq!(answer["snmp"]["error"]["code"], "timeout");
    let said = message(&answer["snmp"]["error"]);
    assert!(
        said.contains(&format!("127.0.0.1:{port}")) && said.contains("another community"),
        "{said}"
    );
    assert!(said.contains("version 1 only"), "an old switch: {said}");
    assert_eq!(answer["error"], answer["snmp"]["error"]);

    // Version 3 does refuse a login, so there silence cannot be about one.
    let v3 = credential(
        app,
        json!({"name": "v3", "snmp_version": "v3", "snmp_user": "nocturne"}),
    )
    .await;
    app.rpc(
        "devices.update",
        json!({"id": id, "monitor": {"snmp": true, "snmp_credential_id": v3, "snmp_port": port}}),
    )
    .await
    .unwrap();
    let answer = test(app, &id).await;
    assert_eq!(answer["snmp"]["error"]["code"], "timeout");
    let said = message(&answer["snmp"]["error"]);
    assert!(!said.contains("expect another"), "{said}");
    assert!(!said.contains("jump host"), "{said}");

    // The login goes through a jump host and SNMP does not, which is the first
    // thing to think of when only one of the two is answered.
    let gate = app
        .rpc(
            "devices.create",
            json!({"name": "gate", "address": "127.0.0.1", "port": 1}),
        )
        .await
        .unwrap();
    app.rpc(
        "devices.update",
        json!({"id": id, "transport": "ssh", "port": 1, "jump_device_id": gate["id"]}),
    )
    .await
    .unwrap();
    let answer = test(app, &id).await;
    let said = message(&answer["snmp"]["error"]);
    assert!(said.contains("not through the jump host"), "{said}");
}

#[tokio::test]
async fn an_agent_that_expects_another_community_is_not_called_reachable() {
    let bench = bench().await;
    let app = &bench.app;
    let switch = switch(with_ports("AS1", CATALYST)).await;
    let wrong = credential(
        app,
        json!({"snmp_version": "v2c", "snmp_community": "Qz9NotTheOne"}),
    )
    .await;
    let id = monitored(app, "AS1", Some(&wrong), switch.port).await;
    let answer = test(app, &id).await;
    assert_eq!(answer["ok"], false, "{answer}");
    assert_eq!(answer["snmp"]["error"]["code"], "timeout");
    assert_eq!(answer["snmp"]["sys_name"], Value::Null);
    assert!(!answer.to_string().contains("Qz9NotTheOne"), "{answer}");

    // With the right one it answers at once: nothing of the refusal is kept.
    app.rpc(
        "credentials.update",
        json!({"id": wrong, "snmp_community": COMMUNITY}),
    )
    .await
    .unwrap();
    let answer = test(app, &id).await;
    assert_eq!(answer["snmp"]["sys_name"], "AS1", "{answer}");
}

#[tokio::test]
async fn what_is_missing_is_named_at_the_field_it_is_missing_from() {
    let bench = bench().await;
    let app = &bench.app;
    let field = |answer: &Value| {
        answer["snmp"]["error"]["details"]["field"]
            .as_str()
            .unwrap_or_default()
            .to_string()
    };

    // SNMP switched on and no login at all.
    let id = monitored(app, "PoE-SW-05", None, 161).await;
    let answer = test(app, &id).await;
    assert_eq!(answer["snmp"]["error"]["code"], "invalid", "{answer}");
    assert_eq!(field(&answer), "monitor.snmp_credential_id");
    assert!(message(&answer["error"]).contains("no login to ask it with"));

    // The login of the command line, which holds no community.
    app.rpc(
        "devices.update",
        json!({"id": id, "credential_id": bench.credential_id}),
    )
    .await
    .unwrap();
    let answer = test(app, &id).await;
    assert_eq!(field(&answer), "monitor.snmp_credential_id");
    assert!(
        message(&answer["error"]).contains("`lab` holds neither an SNMP community"),
        "{answer}"
    );

    // A passphrase that was never given.
    let half = credential(
        app,
        json!({"name": "half", "snmp_version": "v3", "snmp_user": "nocturne", "snmp_auth_protocol": "sha256"}),
    )
    .await;
    app.rpc(
        "devices.update",
        json!({"id": id, "monitor": {"snmp": true, "snmp_credential_id": half}}),
    )
    .await
    .unwrap();
    let answer = test(app, &id).await;
    assert_eq!(field(&answer), "monitor.snmp_credential_id");
    assert!(
        message(&answer["error"]).contains("authentication password"),
        "{answer}"
    );

    // A name where monitoring needs an address: to look it up here would
    // promise readings that never come.
    let login = community(app).await;
    app.rpc(
        "devices.update",
        json!({"id": id, "address": "poe-sw-05.campus.example", "monitor": {"snmp": true, "snmp_credential_id": login}}),
    )
    .await
    .unwrap();
    let answer = test(app, &id).await;
    assert_eq!(field(&answer), "address");
    assert!(
        message(&answer["error"]).contains("poe-sw-05.campus.example"),
        "{answer}"
    );

    // Nobody can be asked who has no address.
    let nowhere = app
        .rpc(
            "devices.create",
            json!({"name": "ATTIC", "transport": "none", "monitor": {"snmp": true, "snmp_credential_id": login}}),
        )
        .await
        .unwrap();
    let answer = test(app, nowhere["id"].as_str().unwrap()).await;
    assert_eq!(
        (
            answer["ok"].as_bool(),
            &answer["snmp"],
            &answer["failed_at"]
        ),
        (Some(false), &Value::Null, &Value::Null)
    );
    assert!(message(&answer["error"]).contains("no address"), "{answer}");

    // And with SNMP off there is nothing to log in to at all.
    app.rpc(
        "devices.update",
        json!({"id": id, "monitor": {"snmp": false}}),
    )
    .await
    .unwrap();
    let answer = test(app, &id).await;
    assert_eq!(
        (answer["ok"].as_bool(), &answer["snmp"]),
        (Some(false), &Value::Null)
    );
    assert!(message(&answer["error"]).contains("ping it"), "{answer}");
}

#[tokio::test]
async fn a_locked_vault_is_not_told_as_a_refusal_by_the_device() {
    let bench = bench().await;
    let app = &bench.app;
    let switch = Ear::new();
    let login = community(app).await;
    let id = monitored(app, "AS1", Some(&login), switch.port()).await;
    app.rpc("vault.set_password", json!({"new": "master password"}))
        .await
        .unwrap();
    app.rpc("vault.lock", json!({})).await.unwrap();

    let answer = test(app, &id).await;
    assert_eq!(answer["ok"], false, "{answer}");
    let error = &answer["snmp"]["error"];
    assert!(message(error).contains("vault is locked"), "{answer}");
    // A refusal by the device names the login; this names the lock, which the
    // interface offers to open.
    assert_eq!(
        error["details"],
        json!({"reason": "vault_locked"}),
        "{answer}"
    );
    assert!(!switch.heard(), "nothing can be asked without the login");
}

#[tokio::test]
async fn an_agent_without_a_name_has_answered_all_the_same() {
    let bench = bench().await;
    let app = &bench.app;
    let mut view = with_ports("", "Smart Switch");
    view.remove(&oid(oids::SYS_NAME));
    view.remove(&oid(oids::SYS_OBJECT_ID));
    let switch = switch(view).await;
    // SNMPv1 answers a question about three things, one of which it does not
    // have, with an error and nothing else.
    for version in ["v1", "v2c"] {
        let login = credential(
            app,
            json!({"name": version, "snmp_version": version, "snmp_community": COMMUNITY}),
        )
        .await;
        let id = monitored(
            app,
            &format!("nameless-{version}"),
            Some(&login),
            switch.port,
        )
        .await;
        let answer = test(app, &id).await;
        assert_eq!(answer["snmp"]["ok"], true, "{version}: {answer}");
        assert_eq!(answer["snmp"]["sys_name"], Value::Null, "{version}");
        assert_eq!(answer["snmp"]["sys_descr"], "Smart Switch", "{version}");
        assert_eq!(answer["snmp"]["warnings"], json!([]), "{version}");
    }
}

#[tokio::test]
async fn what_an_agent_says_of_itself_has_an_end_and_its_name_is_one_line() {
    let bench = bench().await;
    let app = &bench.app;
    let endless = "x".repeat(20_000);
    let switch = switch(with_ports(&endless, &endless)).await;
    let login = community(app).await;
    let id = monitored(app, "talker", Some(&login), switch.port).await;
    let answer = test(app, &id).await;
    assert_eq!(answer["snmp"]["ok"], true, "{}", answer["snmp"]["error"]);
    for said in ["sys_name", "sys_descr"] {
        assert_eq!(answer["snmp"][said].as_str().unwrap().len(), 255, "{said}");
    }

    // Its name is offered as the name of the device, and that is one line.
    let descr = "Smart Switch\r\nFirmware 1.0";
    switch.agent.set_view(with_ports(" PoE\r\nSW  05\n", descr));
    let answer = test(app, &id).await;
    assert_eq!(answer["snmp"]["sys_name"], "PoE SW 05", "{answer}");
    assert_eq!(answer["snmp"]["sys_descr"], descr);
}

#[tokio::test]
async fn an_agent_that_tells_its_name_and_nothing_else_is_not_called_fine() {
    let bench = bench().await;
    let app = &bench.app;
    let switch = switch(system("PoE-SW-07", POE_SWITCH)).await;
    for version in ["v1", "v2c"] {
        let login = credential(
            app,
            json!({"name": version, "snmp_version": version, "snmp_community": COMMUNITY}),
        )
        .await;
        let id = monitored(app, &format!("shy-{version}"), Some(&login), switch.port).await;
        let answer = test(app, &id).await;
        assert_eq!(answer["snmp"]["sys_name"], "PoE-SW-07", "{answer}");
        let warnings = answer["snmp"]["warnings"].as_array().unwrap();
        assert_eq!(warnings.len(), 1, "{version}: {answer}");
        assert!(
            warnings[0].as_str().unwrap().contains("none of its ports"),
            "{version}: {answer}"
        );
    }
    // Objects of other kinds do not make up for the ports.
    let mut view = system("PoE-SW-07", POE_SWITCH);
    view.insert(oid(oids::IF_NAME).child(1), text("Port 1"));
    switch.agent.set_view(view);
    let id = app
        .rpc("devices.get", json!({"id": "shy-v2c"}))
        .await
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_string();
    let answer = test(app, &id).await;
    assert_eq!(answer["snmp"]["warnings"].as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn what_a_description_says_is_kept_for_a_device_nobody_logs_in_to() {
    let bench = bench().await;
    let app = &bench.app;
    let switch = switch(with_ports("AS1", CATALYST)).await;
    let login = community(app).await;
    let id = monitored(app, "AS1", Some(&login), switch.port).await;
    assert_eq!(recognised_as(app, &id).await, Value::Null);

    let answer = test(app, &id).await;
    let detection = &answer["snmp"]["detection"];
    assert_eq!(detection["profile_id"], "cisco_ios", "{answer}");
    assert_eq!(detection["method"], "snmp");
    assert!(
        detection["evidence"].as_str().unwrap().contains("C2960"),
        "{answer}"
    );
    assert_eq!(recognised_as(app, &id).await, "cisco_ios");
    let device = app.rpc("devices.get", json!({"id": id})).await.unwrap();
    assert_eq!(
        device["profile"], "",
        "the device's own setting is left alone"
    );

    // A type somebody chose needs no second opinion beside it.
    let id = monitored(app, "chosen", Some(&login), switch.port).await;
    app.rpc("devices.update", json!({"id": id, "profile": "linux"}))
        .await
        .unwrap();
    let answer = test(app, &id).await;
    assert_eq!(answer["snmp"]["detection"]["profile_id"], "cisco_ios");
    assert_eq!(recognised_as(app, &id).await, Value::Null);
}

#[tokio::test]
async fn a_simulated_device_is_never_asked_over_the_real_network() {
    let bench = bench().await;
    let app = &bench.app;
    let somebody_else = Ear::new();
    let login = community(app).await;
    // An address inside the simulation is anybody's outside of it.
    app.rpc(
        "devices.update",
        json!({"id": bench.id("R1"), "address": "127.0.0.1",
               "monitor": {"snmp": true, "snmp_credential_id": login, "snmp_port": somebody_else.port()}}),
    )
    .await
    .unwrap();
    let answer = test(app, &bench.id("R1")).await;
    assert_eq!(answer["ok"], true, "{answer}");
    assert_eq!(answer["hostname"], "R1");
    assert_eq!(answer["snmp"], Value::Null);
    assert!(!somebody_else.heard());
}

// ------------------------------------------------------- net-snmp's agent

/// A private `snmpd` on a loopback port of its own, stopped when dropped. It
/// reads and writes nothing outside its scratch directory.
#[cfg(target_os = "linux")]
struct Snmpd {
    child: std::process::Child,
    port: u16,
    _dir: tempfile::TempDir,
}

#[cfg(target_os = "linux")]
impl Drop for Snmpd {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[cfg(target_os = "linux")]
fn snmpd() -> Option<Snmpd> {
    let program = std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
        .chain(["/usr/sbin", "/usr/local/sbin"].map(std::path::PathBuf::from))
        .map(|dir| dir.join("snmpd"))
        .find(|candidate| candidate.is_file());
    let Some(program) = program else {
        eprintln!("net-snmp's snmpd is not installed: skipping this test");
        return None;
    };
    let dir = tempfile::tempdir().unwrap();
    let port = nobody();
    let conf = dir.path().join("snmpd.conf");
    std::fs::write(
        &conf,
        format!(
            "agentaddress udp:127.0.0.1:{port}\n\
             rocommunity {COMMUNITY} 127.0.0.1\n\
             createUser nocturne SHA auth-passphrase AES priv-passphrase\n\
             rouser nocturne authpriv\n\
             sysName PoE-SW-05\n\
             sysDescr {POE_SWITCH}\n"
        ),
    )
    .unwrap();
    let child = std::process::Command::new(program)
        // This file and nothing else, in the foreground, so that the handle
        // is the agent itself.
        .args(["-C", "-c"])
        .arg(&conf)
        .args(["-f", "-Lo"])
        .env("SNMP_PERSISTENT_DIR", dir.path().join("persist"))
        .env("SNMPCONFPATH", dir.path().join("conf"))
        .env("HOME", dir.path())
        .env("MIBS", "")
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .ok()?;
    Some(Snmpd {
        child,
        port,
        _dir: dir,
    })
}

/// The one agent here that nobody of this project wrote, with the three
/// versions of the protocol and the ways version 3 refuses.
#[cfg(target_os = "linux")]
#[tokio::test]
async fn net_snmps_agent_is_understood_in_every_version() {
    let Some(snmpd) = snmpd() else { return };
    let bench = bench().await;
    let app = &bench.app;
    let v3 = |name: &str, user: &str, passphrase: &str| {
        json!({"name": name, "snmp_version": "v3", "snmp_user": user,
               "snmp_auth_protocol": "sha1", "snmp_auth_password": passphrase,
               "snmp_priv_protocol": "aes128", "snmp_priv_password": "priv-passphrase"})
    };
    let mut answers = Vec::new();
    let mut unread = v3("unread", "nocturne", "auth-passphrase");
    unread["snmp_priv_password"] = json!("priv-passphrasf");
    for login in [
        json!({"name": "v1", "snmp_version": "v1", "snmp_community": COMMUNITY}),
        json!({"name": "v2c", "snmp_version": "v2c", "snmp_community": COMMUNITY}),
        v3("v3", "nocturne", "auth-passphrase"),
        v3("stranger", "somebody", "auth-passphrase"),
        v3("mistyped", "nocturne", "auth-passphrasf"),
        unread,
    ] {
        let name = login["name"].as_str().unwrap().to_string();
        let login = credential(app, login).await;
        let id = monitored(app, &name, Some(&login), snmpd.port).await;
        let mut answer = test(app, &id).await;
        // It may still be starting when it is asked first.
        for _ in 0..20 {
            if answers.is_empty() && answer["snmp"]["error"]["code"] == "timeout" {
                answer = test(app, &id).await;
            }
        }
        answers.push(answer["snmp"].clone());
    }
    for answer in &answers[..3] {
        assert_eq!(answer["ok"], true, "{answer}");
        assert_eq!(answer["sys_name"], "PoE-SW-05");
        assert_eq!(answer["sys_descr"], POE_SWITCH);
        assert_eq!(
            answer["warnings"],
            json!([]),
            "it serves this machine's ports"
        );
    }
    // To a question made with another privacy passphrase this agent says
    // nothing at all. The client finds out why, and it is told as a refusal.
    let refusals = ["unknown user", "wrong digest", "privacy passphrase"];
    assert_eq!(answers[3..].len(), refusals.len());
    for (answer, why) in answers[3..].iter().zip(refusals) {
        assert_eq!(answer["error"]["code"], "unauthorized", "{answer}");
        assert_eq!(
            answer["error"]["details"]["field"],
            "monitor.snmp_credential_id"
        );
        assert!(message(&answer["error"]).contains(why), "{answer}");
        for secret in ["auth-passphras", "priv-passphras"] {
            assert!(!answer.to_string().contains(secret), "{answer}");
        }
    }
}
