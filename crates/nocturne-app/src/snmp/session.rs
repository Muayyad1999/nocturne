//! Sessions on SNMP agents, behind a trait so that tests can answer for one.
//!
//! One long-lived session per device (SNMPv3 discovers the agent's engine and
//! localises its keys once, and a v2c session keeps its socket), kept in
//! [`Sessions`] and reopened when the device's credentials change. It is the
//! core that keeps them because two parts of the application talk to the same
//! agents: the monitor, every minute, and the collection of tables
//! ([`crate::snmp`]), now and then and for much longer. Both take the device's
//! session with [`SnmpState::acquire`], one request sequence at a time, so an
//! agent never has two questions of ours to answer at once.

use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::Arc;
use std::time::Duration;

use async_trait::async_trait;
use nocturne_snmp::{
    Auth, AuthParts, AuthProblem, Client, ClientConfig, Oid, Scope, SnmpError, TableWalk, Value,
    VarBind,
};
use parking_lot::RwLock;

use crate::app::App;
use crate::credentials;
use crate::error::{AppError, AppResult};
use crate::model::{Credential, Device, SnmpAccess};

/// How long one attempt at a request waits for its answer.
pub const TIMEOUT: Duration = Duration::from_secs(2);

/// One row of a walked table: the index below the column OIDs, and the value
/// of each column that had one.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TableRow {
    pub index: Vec<u32>,
    pub values: Vec<(Oid, Value)>,
}

impl TableRow {
    pub fn get(&self, column: &Oid) -> Option<&Value> {
        self.values
            .iter()
            .find(|(oid, _)| oid == column)
            .map(|(_, value)| value)
    }

    pub fn u64(&self, column: &Oid) -> Option<u64> {
        self.get(column).and_then(Value::as_u64)
    }

    pub fn text(&self, column: &Oid) -> Option<String> {
        self.get(column).and_then(Value::as_text)
    }
}

/// A conversation with one agent.
#[async_trait]
pub trait SnmpSession: Send + Sync {
    async fn get(&mut self, oids: &[Oid]) -> Result<Vec<VarBind>, String>;
    /// GET, with an object the agent does not have as an answer rather than
    /// an error: one value per OID asked, in order, `None` where there is no
    /// such object or instance. Only a failure of the request itself (a
    /// timeout, an error status other than SNMPv1's noSuchName) is an error.
    async fn get_each(&mut self, oids: &[Oid]) -> Result<Vec<Option<Value>>, String> {
        let binds = self.get(oids).await?;
        Ok(oids
            .iter()
            .map(|oid| {
                binds
                    .iter()
                    .find(|bind| bind.oid == *oid && !bind.value.is_exception())
                    .map(|bind| bind.value.clone())
            })
            .collect())
    }
    /// Walk several columns of one table and pivot by row index.
    async fn table(&mut self, columns: &[Oid], limit: usize) -> Result<Vec<TableRow>, String>;
    /// One request of a walk; `true` while there is more to ask for. For a
    /// table that may take minutes, whose reader gives the session back
    /// between two requests, and that must be told from one cut short.
    ///
    /// A stand-in that only answers [`table`](Self::table) answers this with
    /// the whole table at once.
    async fn step(&mut self, walk: &mut TableWalk) -> Result<bool, SnmpError> {
        let columns = walk.columns().to_vec();
        let rows = self
            .table(&columns, walk.limit())
            .await
            .map_err(|message| SnmpError::Io(std::io::Error::other(message)))?;
        walk.answer(rows.into_iter().map(|row| (row.index, row.values)));
        Ok(false)
    }
    /// Ask about another of the agent's instances of a MIB from here on, or
    /// about its ordinary one again.
    fn set_scope(&mut self, _scope: Option<&Scope>) {}
    /// Whether this session can ask for 64-bit counters (v2c and v3 can, v1 cannot).
    fn supports_counter64(&self) -> bool;
}

/// Opens sessions. The real one makes a [`nocturne_snmp::Client`]; a test
/// hands back whatever it wants to answer with.
#[async_trait]
pub trait SnmpTransport: Send + Sync + 'static {
    async fn open(
        &self,
        target: SocketAddr,
        auth: Auth,
        timeout: Duration,
    ) -> Result<Box<dyn SnmpSession>, String>;
}

pub type SharedSnmp = Arc<dyn SnmpTransport>;

// ------------------------------------------------------------------- real

/// SNMP over UDP, through `nocturne-snmp`.
#[derive(Default)]
pub struct RealSnmp;

struct ClientSession {
    client: Client,
    counter64: bool,
}

#[async_trait]
impl SnmpSession for ClientSession {
    async fn get(&mut self, oids: &[Oid]) -> Result<Vec<VarBind>, String> {
        self.client.get(oids).await.map_err(|err| err.to_string())
    }

    /// SNMPv1 has no exception values: one missing object fails the whole
    /// request with noSuchName and the error-index of the culprit. That OID
    /// is set aside as absent and the rest asked again, so one object a
    /// release does not have cannot cost the others, or the poll.
    async fn get_each(&mut self, oids: &[Oid]) -> Result<Vec<Option<Value>>, String> {
        const NO_SUCH_NAME: u32 = 2; // RFC 1157
        let mut answers: Vec<Option<Value>> = vec![None; oids.len()];
        // Positions in `oids` still to be asked for, in order.
        let mut pending: Vec<usize> = (0..oids.len()).collect();
        while !pending.is_empty() {
            let asked: Vec<Oid> = pending.iter().map(|&at| oids[at].clone()).collect();
            match self.client.get(&asked).await {
                Ok(binds) => {
                    for (&at, bind) in pending.iter().zip(binds) {
                        if bind.oid == oids[at] && !bind.value.is_exception() {
                            answers[at] = Some(bind.value);
                        }
                    }
                    break;
                }
                Err(SnmpError::Agent { status, index, .. }) if status == NO_SUCH_NAME => {
                    match (index as usize).checked_sub(1) {
                        Some(blamed) if blamed < pending.len() => {
                            pending.remove(blamed);
                        }
                        // No usable index: nothing says which one it was,
                        // so each is asked on its own.
                        _ => {
                            for &at in &pending {
                                match self.client.get(std::slice::from_ref(&oids[at])).await {
                                    Ok(binds) => {
                                        answers[at] = binds
                                            .into_iter()
                                            .find(|bind| {
                                                bind.oid == oids[at] && !bind.value.is_exception()
                                            })
                                            .map(|bind| bind.value);
                                    }
                                    Err(SnmpError::Agent { status, .. })
                                        if status == NO_SUCH_NAME => {}
                                    Err(err) => return Err(err.to_string()),
                                }
                            }
                            break;
                        }
                    }
                }
                Err(err) => return Err(err.to_string()),
            }
        }
        Ok(answers)
    }

    async fn table(&mut self, columns: &[Oid], limit: usize) -> Result<Vec<TableRow>, String> {
        let pivoted = self
            .client
            .table(columns, limit)
            .await
            .map_err(|err| err.to_string())?;
        Ok(pivoted
            .into_iter()
            .map(|(index, row)| TableRow {
                index,
                values: row.into_iter().collect(),
            })
            .collect())
    }

    async fn step(&mut self, walk: &mut TableWalk) -> Result<bool, SnmpError> {
        walk.step(&mut self.client).await
    }

    fn set_scope(&mut self, scope: Option<&Scope>) {
        self.client.set_scope(scope);
    }

    fn supports_counter64(&self) -> bool {
        self.counter64
    }
}

#[async_trait]
impl SnmpTransport for RealSnmp {
    async fn open(
        &self,
        target: SocketAddr,
        auth: Auth,
        timeout: Duration,
    ) -> Result<Box<dyn SnmpSession>, String> {
        let counter64 = !matches!(auth, Auth::V1 { .. });
        let config = ClientConfig {
            timeout,
            ..ClientConfig::new(target, auth)
        };
        let client = Client::connect(config)
            .await
            .map_err(|err| err.to_string())?;
        Ok(Box::new(ClientSession { client, counter64 }))
    }
}

// ------------------------------------------------------------------ state

/// How sessions are opened, and the open ones. Registered by the core.
pub struct SnmpState {
    transport: RwLock<SharedSnmp>,
    /// [`TIMEOUT`], unless a test has less time than that.
    timeout: RwLock<Duration>,
    sessions: Sessions,
    /// Held by whoever is reading a device's tables, so that two reads of one
    /// device follow each other instead of asking it everything twice at once.
    turns: parking_lot::Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>,
}

impl Default for SnmpState {
    fn default() -> SnmpState {
        SnmpState {
            transport: RwLock::new(Arc::new(RealSnmp)),
            timeout: RwLock::new(TIMEOUT),
            sessions: Sessions::default(),
            turns: parking_lot::Mutex::default(),
        }
    }
}

impl SnmpState {
    /// Open sessions some other way from here on: how a test plays the agents.
    pub fn set_transport(&self, transport: SharedSnmp) {
        *self.transport.write() = transport;
    }

    /// How long an attempt at a request for the application's own reads waits.
    pub fn timeout(&self) -> Duration {
        *self.timeout.read()
    }

    pub fn set_timeout(&self, timeout: Duration) {
        *self.timeout.write() = timeout;
    }

    /// Take a device's session, opening one if it has none or if the
    /// credentials it was opened with have changed. Others wait until the
    /// lease is dropped.
    pub async fn acquire(
        &self,
        device_id: &str,
        target: &Target,
        timeout: Duration,
    ) -> Result<Lease, String> {
        let transport = self.transport.read().clone();
        self.sessions
            .acquire(&transport, device_id, target, timeout)
            .await
    }

    /// Wait for one's turn to read a device's tables, and keep it.
    pub async fn turn(&self, device_id: &str) -> tokio::sync::OwnedMutexGuard<()> {
        let turn = self
            .turns
            .lock()
            .entry(device_id.to_string())
            .or_default()
            .clone();
        turn.lock_owned().await
    }

    /// Drop what is held for a device that is no longer in the inventory.
    pub fn forget(&self, device_id: &str) {
        self.sessions.forget(device_id);
        self.turns.lock().remove(device_id);
    }
}

// --------------------------------------------------------------- sessions

/// The open sessions, one per device.
#[derive(Default)]
struct Sessions {
    open: parking_lot::Mutex<HashMap<String, Arc<tokio::sync::Mutex<Entry>>>>,
}

struct Entry {
    /// What the session was opened for; a change reopens it.
    fingerprint: String,
    session: Option<Box<dyn SnmpSession>>,
}

impl Sessions {
    fn slot(&self, device_id: &str) -> Arc<tokio::sync::Mutex<Entry>> {
        self.open
            .lock()
            .entry(device_id.to_string())
            .or_insert_with(|| {
                Arc::new(tokio::sync::Mutex::new(Entry {
                    fingerprint: String::new(),
                    session: None,
                }))
            })
            .clone()
    }

    /// Drop a device's session (it is reopened when it is next wanted).
    fn forget(&self, device_id: &str) {
        self.open.lock().remove(device_id);
    }

    async fn acquire(
        &self,
        transport: &SharedSnmp,
        device_id: &str,
        target: &Target,
        timeout: Duration,
    ) -> Result<Lease, String> {
        let mut guard = self.slot(device_id).lock_owned().await;
        if guard.fingerprint != target.fingerprint {
            guard.session = None;
            guard.fingerprint = target.fingerprint.clone();
        }
        if guard.session.is_none() {
            guard.session = Some(
                transport
                    .open(target.address, target.auth.clone(), timeout)
                    .await?,
            );
        }
        Ok(Lease { guard })
    }
}

/// Everything needed to reach a device's agent, worked out from the device
/// and its credential. `Auth`'s own `Debug` masks communities and
/// passphrases, so printing a target cannot leak one.
#[derive(Debug)]
pub struct Target {
    pub address: SocketAddr,
    pub auth: Auth,
    /// Identifies the settings above, so a changed credential reopens the session.
    pub fingerprint: String,
}

/// The credential a device's agent is asked with.
fn credential_of(device: &Device) -> Option<&str> {
    let own = device.monitor.snmp_credential_id.as_deref();
    own.or(device.credential_id.as_deref())
}

/// Has asking this device's agent to wait for the master password?
pub fn waits_for_the_vault(app: &App, device: &Device) -> bool {
    credential_of(device).is_some_and(|id| credentials::behind_the_lock(app, id))
}

/// Resolve the address, version and secrets of a device's SNMP agent.
///
/// The error says exactly what is missing, because "SNMP failed" is useless
/// to the person who has to fix it.
pub fn target(app: &App, device: &Device) -> AppResult<Target> {
    let credential_id = credential_of(device)
        .map(str::to_string)
        .ok_or_else(|| {
            AppError::invalid(format!(
                "`{}` has SNMP monitoring switched on but no credential; assign one with an SNMP community or v3 user",
                device.name
            ))
        })?;
    let stored: Credential = app.store().require(
        crate::model::collections::CREDENTIALS,
        &credential_id,
        "credential",
    )?;
    let resolved = credentials::resolve(app, &credential_id)?;
    let access = &stored.snmp;
    let auth = build_auth(&device.name, access, &resolved)?;

    let port = device.monitor.snmp_port.unwrap_or(161);
    let address = resolve_address(&device.address, port).ok_or_else(|| {
        AppError::invalid(format!(
            "`{}` has the address `{}`, which is not an IP address SNMP can be sent to",
            device.name, device.address
        ))
    })?;
    // Never a secret, nor anything made from one: that the community or a
    // passphrase is another says the moment the credential was last saved.
    // Without it a session would go on with the old community for as long as
    // the device took both.
    let fingerprint = format!(
        "{address}|{}|{}|{}|{}|{credential_id}|{}",
        access.version, access.user, access.auth_protocol, access.priv_protocol, stored.updated_at
    );
    Ok(Target {
        address,
        auth,
        fingerprint,
    })
}

fn build_auth(
    device: &str,
    access: &SnmpAccess,
    resolved: &credentials::Resolved,
) -> AppResult<Auth> {
    // The rules — which protocol names exist, and that SNMPv3 privacy without
    // authentication is not a mode the protocol has — belong to SNMP, so they
    // live in the engine. What belongs here is naming the credential that is
    // wrong, so a person knows which one to go and fix.
    let community = resolved.snmp_community.as_ref().map(|s| s.to_string());
    let auth_password = resolved.snmp_auth_password.as_ref().map(|s| s.to_string());
    let priv_password = resolved.snmp_priv_password.as_ref().map(|s| s.to_string());
    Auth::from_parts(AuthParts {
        version: &access.version,
        user: &access.user,
        auth_protocol: &access.auth_protocol,
        priv_protocol: &access.priv_protocol,
        community: community.as_deref(),
        auth_password: auth_password.as_deref(),
        priv_password: priv_password.as_deref(),
        context_name: "",
    })
    .map_err(|problem| match problem {
        AuthProblem::UnknownVersion(_) => AppError::invalid(format!("`{device}`: {problem}")),
        AuthProblem::PrivacyWithoutAuthentication => {
            AppError::invalid(format!("the credential of `{device}`: {problem}"))
        }
        other => AppError::unauthorized(format!("the credential of `{device}`: {other}")),
    })
}

/// `10.0.0.1` / `[2001:db8::1]` / a bare IPv6 literal with a port.
fn resolve_address(address: &str, port: u16) -> Option<SocketAddr> {
    let address = address.trim();
    if let Ok(socket) = address.parse::<SocketAddr>() {
        return Some(socket);
    }
    if let Ok(ip) = address.parse::<std::net::IpAddr>() {
        return Some(SocketAddr::new(ip, port));
    }
    // A host name: resolving it here would block the poller, so names are
    // resolved by the standard library on a blocking-free path only when they
    // are literal. Anything else is reported rather than guessed at.
    None
}

/// Exclusive use of a device's session for as long as it is held.
pub struct Lease {
    guard: tokio::sync::OwnedMutexGuard<Entry>,
}

impl Drop for Lease {
    /// Whoever takes the session next asks the agent's ordinary view, also when
    /// this lease was dropped in the middle of a request (a cancelled job).
    fn drop(&mut self) {
        if let Some(session) = &mut self.guard.session {
            session.set_scope(None);
        }
    }
}

impl Lease {
    pub fn session(&mut self) -> &mut dyn SnmpSession {
        self.guard
            .session
            .as_mut()
            .expect("a lease always holds an open session")
            .as_mut()
    }

    /// Throw the session away; the next poll opens a fresh one. Called after
    /// anything that suggests the agent or the credentials moved on.
    pub fn discard(&mut self) {
        self.guard.session = None;
    }
}

/// Resolve a name from `nocturne_snmp::oids` once, loudly if it is wrong.
pub fn oid(constant: &str) -> Oid {
    constant
        .parse()
        .expect("the OID constants of nocturne-snmp parse")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::MonitorSpec;
    use crate::testing::snmp::{Mib, Network, collect, device};
    use nocturne_snmp::oids::{SYS_CONTACT, SYS_DESCR, SYS_LOCATION, SYS_NAME};
    use serde_json::json;

    fn access(version: &str) -> SnmpAccess {
        SnmpAccess {
            version: version.into(),
            ..SnmpAccess::default()
        }
    }

    #[test]
    fn literal_addresses_resolve_and_names_are_refused_rather_than_guessed() {
        assert_eq!(
            resolve_address("10.0.0.1", 161),
            Some("10.0.0.1:161".parse().unwrap())
        );
        assert_eq!(
            resolve_address("127.0.0.1:1161", 161),
            Some("127.0.0.1:1161".parse().unwrap())
        );
        assert_eq!(
            resolve_address("2001:db8::1", 161),
            Some("[2001:db8::1]:161".parse().unwrap())
        );
        assert_eq!(resolve_address("switch.example", 161), None);
    }

    #[test]
    fn building_v3_authentication_says_what_is_missing() {
        let empty = credentials::Resolved::default();
        let error = build_auth(
            "SW1",
            &SnmpAccess {
                version: "v3".into(),
                user: "noc".into(),
                auth_protocol: "sha256".into(),
                ..SnmpAccess::default()
            },
            &empty,
        )
        .unwrap_err();
        assert_eq!(error.code, "unauthorized");
        assert!(error.message.contains("authentication password"), "{error}");

        let error = build_auth("SW1", &access("v3"), &empty).unwrap_err();
        assert!(error.message.contains("no user name"), "{error}");

        let error = build_auth("SW1", &access("v2c"), &empty).unwrap_err();
        assert!(error.message.contains("no SNMP community"), "{error}");

        let error = build_auth("SW1", &access("v9"), &empty).unwrap_err();
        assert!(error.message.contains("not an SNMP version"), "{error}");
    }

    #[test]
    fn noauthnopriv_v3_needs_no_secrets() {
        let auth = build_auth(
            "SW1",
            &SnmpAccess {
                version: "v3".into(),
                user: "noc".into(),
                ..SnmpAccess::default()
            },
            &credentials::Resolved::default(),
        )
        .unwrap();
        assert!(matches!(
            auth,
            Auth::V3 {
                auth: None,
                privacy: None,
                ..
            }
        ));
    }

    #[tokio::test]
    async fn a_device_without_a_credential_says_so() {
        let builder = crate::testing::builder();
        let app = builder.build();
        let device = Device {
            name: "SW9".into(),
            address: "10.0.0.9".into(),
            monitor: MonitorSpec {
                snmp: true,
                ..MonitorSpec::default()
            },
            ..Device::default()
        };
        let error = target(&app, &device).unwrap_err();
        assert_eq!(error.code, "invalid");
        assert!(error.message.contains("no credential"), "{error}");
    }

    #[tokio::test]
    async fn the_fingerprint_changes_with_the_credential_but_holds_no_secret() {
        let lab = crate::testing::lab(crate::testing::builder(), &["SW1"]).await;
        lab.app
            .rpc(
                "credentials.update",
                json!({"id": lab.credential_id, "snmp_version": "v2c", "snmp_community": "s3cret"}),
            )
            .await
            .unwrap();
        let mut device = crate::inventory::get(&lab.app, &lab.id("SW1")).unwrap();
        device.address = "10.0.0.5".into();
        device.monitor.snmp = true;
        let target = target(&lab.app, &device).unwrap();
        assert!(
            !target.fingerprint.contains("s3cret"),
            "{}",
            target.fingerprint
        );
        assert!(target.fingerprint.contains("10.0.0.5:161"));
        assert!(matches!(target.auth, Auth::V2c { .. }));
    }

    #[tokio::test]
    async fn a_new_community_is_asked_with_although_the_old_one_still_works() {
        let app = crate::testing::builder().build();
        let network = Network::of(&app);
        let host = network.host("10.0.0.2", &Mib::named("old", "")).await;
        host.show_as("the-new-one", &Mib::named("new", ""));
        let id = device(&app, "SW1", "10.0.0.2", json!({"profile": "generic"})).await;
        let known = crate::inventory::get(&app, &id).unwrap();
        let name = async || {
            let target = target(&app, &known).unwrap();
            let state = app.state::<SnmpState>();
            let mut lease = state.acquire(&id, &target, TIMEOUT).await.unwrap();
            let said = lease.session().get_each(&[oid(SYS_NAME)]).await.unwrap();
            said[0].as_ref().and_then(Value::as_text)
        };
        assert_eq!(name().await.as_deref(), Some("old"));
        // A credential is not saved twice in the same millisecond by a person.
        tokio::time::sleep(Duration::from_millis(5)).await;
        app.rpc(
            "credentials.update",
            json!({"id": known.monitor.snmp_credential_id, "snmp_community": "the-new-one"}),
        )
        .await
        .unwrap();
        assert_eq!(name().await.as_deref(), Some("new"));
    }

    #[tokio::test]
    async fn over_snmpv1_an_object_the_agent_lacks_costs_only_itself() {
        let app = crate::testing::builder().build();
        let network = Network::of(&app);
        let mut mib = Mib::named("SW1", "Synthetic switch");
        mib.without(SYS_LOCATION).without(SYS_CONTACT);
        let _host = network.host("10.0.0.2", &mib).await;
        let auth = Auth::V1 {
            community: crate::testing::snmp::COMMUNITY.into(),
        };
        let address = "10.0.0.2:161".parse().unwrap();
        let mut session = network.open(address, auth, TIMEOUT).await.unwrap();
        // SNMPv1 refuses the whole request and names one culprit at a time.
        let wanted = [SYS_LOCATION, SYS_NAME, SYS_CONTACT, SYS_DESCR].map(oid);
        let said = session.get_each(&wanted).await.unwrap();
        let said: Vec<_> = said
            .iter()
            .map(|value| value.as_ref().and_then(Value::as_text))
            .collect();
        let has = |text: &str| Some(text.to_string());
        assert_eq!(said, [None, has("SW1"), None, has("Synthetic switch")]);
    }

    #[tokio::test]
    async fn a_device_deleted_while_it_is_read_is_asked_nothing_more_and_leaves_no_session() {
        let app = crate::testing::builder().build();
        let network = Network::of(&app);
        let mut mib = Mib::named("SW1", "Synthetic switch");
        mib.port(1, "Gi0/1", "GigabitEthernet0/1");
        for host in 0..2_000u32 {
            let [_, _, high, low] = host.to_be_bytes();
            mib.arp(1, &format!("10.1.{high}.{low}"), "3c:ef:8c:10:20:30");
        }
        let host = network.host("10.0.0.2", &mib).await;
        host.line.delay(Duration::from_millis(20));
        let id = device(&app, "SW1", "10.0.0.2", json!({"profile": "generic"})).await;
        let reading = collect(&app, &id, json!(["arp"]));
        let deleting = async {
            tokio::time::sleep(Duration::from_millis(300)).await;
            app.rpc("devices.delete", json!({"ids": [id]}))
                .await
                .unwrap();
            // What the monitor does when it hears of it.
            app.state::<SnmpState>().forget(&id);
            host.line.asked()
        };
        let (outcome, asked) = tokio::join!(reading, deleting);
        assert_eq!(outcome["collected"], json!([]), "{outcome}");
        assert!(asked > 5, "it was well under way: {asked}");
        let after = host.line.asked() - asked;
        assert!(after < 3, "asked {after} times more");
        assert!(app.state::<SnmpState>().sessions.open.lock().is_empty());
    }
}
