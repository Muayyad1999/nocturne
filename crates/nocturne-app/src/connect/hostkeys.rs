//! SSH host keys: which are trusted, which were refused, and what somebody
//! decides about one that was.
//!
//! A key that is not the one remembered follows every replaced or re-keyed
//! device, and it is also the one moment somebody could be standing between
//! Nocturne and the device. Which of the two it is, only a person can say. So
//! a refused key is kept ([`Refusal`]) together with what helps to tell: both
//! fingerprints, how long the old one has been known, when the new one first
//! turned up, whose address it is, and the command that prints the key on the
//! device itself. `hostkeys.refused` hands that out, and `hostkeys.trust`
//! takes the answer.
//!
//! What has to be judged stays as long as it is not: a refusal goes when its
//! key is trusted, when the host shows the old key again, or when the old key
//! is forgotten. It is not kept across a restart: the next attempt to connect
//! meets the same key again.

use std::collections::HashMap;
use std::net::Ipv6Addr;
use std::sync::Arc;

use async_trait::async_trait;
use base64::Engine;
use base64::engine::general_purpose::STANDARD as BASE64;
use md5::{Digest, Md5};
use nocturne_transport::{HostKeyVerifier, PresentedKey};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use super::{ConnectState, connection_settings};
use crate::app::{App, NoParams, Router};
use crate::error::{AppError, AppResult};
use crate::model::collections::DEVICES;
use crate::model::{Device, Transport};
use crate::store::Store;
use crate::util::now_ms;
use crate::{inventory, profiles};

const KNOWN_HOSTS: &str = "known_hosts";

/// How long a key that turned up is remembered after it was last seen, when
/// the host has shown its right one in between. Two devices on one address
/// answer in turns, and each turn would otherwise be a new finding: one more
/// entry in the audit trail every few minutes, and "first seen" always now.
const REMEMBERED_FOR: i64 = 24 * 60 * 60_000;

/// A host key Nocturne has accepted.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct KnownHost {
    pub host: String,
    pub port: u16,
    pub algorithm: String,
    /// `SHA256:…`
    pub fingerprint: String,
    /// The public key in OpenSSH format.
    pub openssh: String,
    pub first_seen: i64,
    pub last_seen: i64,
}

/// The key a host showed, in every form a device may print its own.
#[derive(Clone, Debug, PartialEq, Serialize)]
struct Presented {
    algorithm: String,
    /// `SHA256:…`
    fingerprint: String,
    /// The older fingerprint, `aa:bb:…`. Some switches print no other, and
    /// it is there to be compared with that, never to recognise a key by.
    #[serde(skip_serializing_if = "Option::is_none")]
    md5: Option<String>,
    /// `<algorithm> <base64>`: the key itself, which is all IOS prints.
    openssh: String,
}

impl From<&PresentedKey> for Presented {
    fn from(key: &PresentedKey) -> Presented {
        Presented {
            algorithm: key.algorithm.clone(),
            fingerprint: key.fingerprint.clone(),
            md5: md5_fingerprint(&key.openssh),
            openssh: key.openssh.clone(),
        }
    }
}

fn md5_fingerprint(openssh: &str) -> Option<String> {
    let blob = BASE64
        .decode(openssh.split_ascii_whitespace().nth(1)?)
        .ok()?;
    let pairs: Vec<String> = Md5::digest(blob)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    Some(pairs.join(":"))
}

/// The key that was remembered for it.
#[derive(Clone, Debug, PartialEq, Serialize)]
struct Remembered {
    algorithm: String,
    fingerprint: String,
    first_seen: i64,
}

/// A host key that did not match, or that nobody has confirmed under the
/// strict policy: what `connect.host_key_changed` and
/// `connect.host_key_unknown` announce, and the details of the error the
/// caller gets.
#[derive(Clone, Debug, PartialEq, Serialize)]
struct Mismatch {
    host: String,
    port: u16,
    /// Absent when there is nothing to compare with.
    #[serde(skip_serializing_if = "Option::is_none")]
    known: Option<Remembered>,
    presented: Presented,
    /// `true` when the connection went ahead all the same, because host key
    /// checking is switched off: there is nothing left to decide.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    accepted: bool,
}

/// A key that was refused, until somebody has decided about it.
#[derive(Clone, Debug, PartialEq, Serialize)]
struct Refusal {
    #[serde(flatten)]
    mismatch: Mismatch,
    /// When this key was first refused here, and when last. A key that turned
    /// up in the hour a switch was replaced says something else than one that
    /// turned up at night.
    since: i64,
    at: i64,
}

/// The refused keys.
#[derive(Default)]
pub(super) struct Refusals(Mutex<Book>);

#[derive(Default)]
struct Book {
    /// What waits for a decision, by [`known_host_id`].
    waiting: HashMap<String, Refusal>,
    /// When each key was first and last refused, for as long as
    /// [`REMEMBERED_FOR`].
    met: HashMap<Met, (i64, i64)>,
}

/// A key that was refused, and what it was compared with. Both, because a
/// key nobody had confirmed (strict) that turns up again where another is
/// known by then is no longer a new device but a changed key.
#[derive(PartialEq, Eq, Hash)]
struct Met {
    id: String,
    known: Option<String>,
    presented: String,
}

impl Met {
    fn of(id: &str, mismatch: &Mismatch) -> Met {
        Met {
            id: id.to_string(),
            known: mismatch.known.as_ref().map(|key| key.fingerprint.clone()),
            presented: mismatch.presented.fingerprint.clone(),
        }
    }
}

impl Refusals {
    /// Remember a refusal. `true` when this key was not refused here before,
    /// in comparison with the same one.
    fn note(&self, id: &str, mismatch: Mismatch, now: i64) -> bool {
        let mut book = self.0.lock();
        book.met.retain(|_, (_, last)| now - *last < REMEMBERED_FOR);
        let met = Met::of(id, &mismatch);
        let earlier = book.met.get(&met).map(|(first, _)| *first);
        let waiting = book.waiting.get(id);
        let new = earlier.is_none()
            && waiting.is_none_or(|waiting| Met::of(id, &waiting.mismatch) != met);
        // The hour it first turned up stays, whatever it is compared with now.
        let since = waiting
            .filter(|waiting| waiting.mismatch.presented == mismatch.presented)
            .map(|waiting| waiting.since)
            .or(earlier)
            .unwrap_or(now);
        book.met.insert(met, (since, now));
        book.waiting.insert(
            id.to_string(),
            Refusal {
                mismatch,
                since,
                at: now,
            },
        );
        new
    }

    /// Drop a refusal that `over` says is settled. `true` when there was one.
    fn settle(&self, id: &str, over: impl FnOnce(&Refusal) -> bool) -> bool {
        let mut book = self.0.lock();
        let settled = book.waiting.get(id).is_some_and(over);
        if settled {
            book.waiting.remove(id);
        }
        settled
    }

    /// Somebody has decided about this host: a key that is refused here
    /// afterwards is news, also one that was refused before.
    fn decided(&self, id: &str) {
        self.0.lock().met.retain(|met, _| met.id != id);
    }

    fn list(&self) -> Vec<Refusal> {
        self.0.lock().waiting.values().cloned().collect()
    }
}

/// One way to write a host, however it was typed. An IPv6 address has many
/// (`2001:DB8::1`, `2001:db8:0:0::1`), and a key remembered under one of them
/// has to be the key under all: under another it would be a first contact,
/// and whatever key was shown there would be taken.
pub fn canonical_host(host: &str) -> String {
    let host = host.trim();
    match host.parse::<Ipv6Addr>() {
        Ok(address) => address.to_string(),
        Err(_) => host.to_ascii_lowercase(),
    }
}

fn known_host_id(host: &str, port: u16) -> String {
    format!("{}:{port}", canonical_host(host))
}

/// Put the keys that were remembered under another spelling of their address,
/// before there was one for all, where they are looked for. Left there, the
/// next connection would be a first contact and take any key.
pub(super) fn respell(store: &Store) -> AppResult<()> {
    for known in store.list::<KnownHost>(KNOWN_HOSTS)? {
        let id = known_host_id(&known.host, known.port);
        let before = format!("{}:{}", known.host, known.port);
        if before == id {
            continue;
        }
        // Two spellings of one host may have two keys. The one that was
        // confirmed last is the likelier; the other is asked about if it
        // turns up.
        let there: Option<KnownHost> = store.get(KNOWN_HOSTS, &id)?;
        if there.is_none_or(|there| there.last_seen < known.last_seen) {
            let host = canonical_host(&known.host);
            store.put(KNOWN_HOSTS, &id, &KnownHost { host, ..known })?;
        }
        store.delete(KNOWN_HOSTS, &before)?;
    }
    Ok(())
}

/// Say that what is trusted or refused for a host is not what it was, so that
/// a list of either and a question about it can follow. `decided` when
/// somebody trusted or forgot a key, which ends whatever was said about the
/// host; that it shows the right one again does not say who showed the other.
fn changed(app: &App, host: &str, port: u16, decided: bool) {
    app.publish(
        "hostkeys.changed",
        &json!({"host": host, "port": port, "decided": decided}),
    );
}

/// The one judge of host keys. Made anew for every connection, so that the
/// connection can say which key it was refused over ([`explain`](Self::explain)):
/// the transport hands a refusal on as a sentence.
pub(super) struct StoreVerifier {
    app: App,
    refused: Mutex<Option<Mismatch>>,
}

impl StoreVerifier {
    pub fn new(app: &App) -> Arc<StoreVerifier> {
        Arc::new(StoreVerifier {
            app: app.clone(),
            refused: Mutex::new(None),
        })
    }

    /// Attach both keys to a refusal, so that an interface can show them and
    /// offer to trust the new one without having listened for the event. The
    /// host may be a jump host on the way to the device, not the device.
    pub fn explain(&self, err: AppError) -> AppError {
        match self.refused.lock().as_ref() {
            Some(mismatch) if err.code == "host_key" => err.with_details(json!(mismatch)),
            _ => err,
        }
    }

    fn refuse(&self, id: &str, mismatch: Mismatch, topic: &str, now: i64) -> bool {
        self.app.publish(topic, &mismatch);
        *self.refused.lock() = Some(mismatch.clone());
        self.app
            .state::<ConnectState>()
            .refusals
            .note(id, mismatch, now)
    }

    /// The host shows the key it should: whatever was refused here is over.
    fn settled(&self, id: &str, host: &str, port: u16) {
        if self
            .app
            .state::<ConnectState>()
            .refusals
            .settle(id, |_| true)
        {
            changed(&self.app, host, port, false);
        }
    }
}

#[async_trait]
impl HostKeyVerifier for StoreVerifier {
    async fn verify(&self, host: &str, port: u16, key: &PresentedKey) -> Result<(), String> {
        let app = &self.app;
        let policy = connection_settings(app).host_key_policy;
        // From here on it has its one spelling, in what is announced and in
        // the error as well: an interface puts a refusal, the question about
        // it and the decision together by the name of the host.
        let host = &canonical_host(host);
        let id = known_host_id(host, port);
        let known: Option<KnownHost> = app
            .store()
            .get(KNOWN_HOSTS, &id)
            .map_err(|err| err.message)?;
        let now = now_ms();
        let remember = |first_seen: i64| {
            let record = KnownHost {
                host: host.clone(),
                port,
                algorithm: key.algorithm.clone(),
                fingerprint: key.fingerprint.clone(),
                openssh: key.openssh.clone(),
                first_seen,
                last_seen: now,
            };
            app.store()
                .put(KNOWN_HOSTS, &id, &record)
                .map_err(|err| err.message)
        };
        let mismatch = |known: Option<&KnownHost>, accepted: bool| Mismatch {
            host: host.to_string(),
            port,
            known: known.map(|known| Remembered {
                algorithm: known.algorithm.clone(),
                fingerprint: known.fingerprint.clone(),
                first_seen: known.first_seen,
            }),
            presented: key.into(),
            accepted,
        };
        match known {
            Some(known) if known.fingerprint == key.fingerprint => {
                // Refresh "last seen" at most once an hour: this runs on every connection.
                if now - known.last_seen > 3_600_000 {
                    remember(known.first_seen)?;
                }
                self.settled(&id, host, port);
                Ok(())
            }
            Some(known) if policy == "accept" => {
                tracing::warn!(
                    host,
                    port,
                    "host key changed; accepted because host key checking is off"
                );
                // Said, because that a key changed is worth knowing, but not
                // kept as refused: nothing was, and nothing is left to decide.
                app.publish("connect.host_key_changed", &mismatch(Some(&known), true));
                remember(now)?;
                self.settled(&id, host, port);
                Ok(())
            }
            Some(known) => {
                let mismatch = mismatch(Some(&known), false);
                let details = json!(mismatch);
                let first = self.refuse(&id, mismatch, "connect.host_key_changed", now);
                // A poll meets the same key every minute. Written down each
                // time, it would bury the audit trail; `hostkeys.refused`
                // says since when and when last.
                if first {
                    app.audit(
                        "connect.host_key_changed",
                        None,
                        format!("Refused to connect to {host}:{port}: its SSH host key changed"),
                        details,
                    );
                }
                Err(format!(
                    "the SSH host key of {host}:{port} has changed (was {} {}, now {} {}). \
                     If the device was replaced or re-keyed, trust the new key under Settings → Security → Refused host keys and connect again; \
                     if not, someone may be intercepting the connection.",
                    known.algorithm, known.fingerprint, key.algorithm, key.fingerprint
                ))
            }
            None if policy == "strict" => {
                self.refuse(&id, mismatch(None, false), "connect.host_key_unknown", now);
                Err(format!(
                    "{host}:{port} presented an SSH host key Nocturne has not seen ({} {}), and the host key policy is strict. \
                     Verify the fingerprint and trust it under Settings → Security → Refused host keys.",
                    key.algorithm, key.fingerprint
                ))
            }
            None => {
                if policy != "accept" {
                    remember(now)?;
                }
                self.settled(&id, host, port);
                Ok(())
            }
        }
    }
}

// ----------------------------------------------------------------------- rpc

/// A device that is reached at the address a key was refused at.
#[derive(Debug, Serialize)]
struct Owner {
    id: String,
    name: String,
    /// The command that prints the key on the device itself, where its type
    /// names one. For a person to type there; Nocturne does not send it.
    #[serde(skip_serializing_if = "Option::is_none")]
    command: Option<String>,
}

#[derive(Debug, Serialize)]
struct Refused {
    #[serde(flatten)]
    refusal: Refusal,
    /// More than one where devices share an address (a console server), none
    /// where a session was opened to an address no device has.
    devices: Vec<Owner>,
}

/// The inventory devices that are reached over SSH, by [`known_host_id`].
fn by_endpoint(devices: &[Device]) -> HashMap<String, Vec<&Device>> {
    let mut endpoints: HashMap<String, Vec<&Device>> = HashMap::new();
    for device in devices {
        if device.transport == Transport::Ssh
            && let Ok(port) = u16::try_from(device.port.unwrap_or(22))
        {
            endpoints
                .entry(known_host_id(&device.address, port))
                .or_default()
                .push(device);
        }
    }
    endpoints
}

fn owners(app: &App, devices: &[&Device]) -> Vec<Owner> {
    let mut owners: Vec<Owner> = devices
        .iter()
        .map(|device| Owner {
            id: device.id.clone(),
            name: device.name.clone(),
            command: key_command(app, device),
        })
        .collect();
    owners.sort_by_key(|owner| owner.name.to_lowercase());
    owners
}

/// `operations.host_key` of the device's type, given or found out.
fn key_command(app: &App, device: &Device) -> Option<String> {
    let profile = if device.profile.is_empty() {
        inventory::state_of(app, &device.id)
            .ok()?
            .detected_profile?
    } else {
        device.profile.clone()
    };
    profiles::registry(app)
        .get(&profile)?
        .profile
        .operations
        .host_key
        .clone()
}

fn refused(app: &App) -> AppResult<Vec<Refused>> {
    let devices: Vec<Device> = app.store().list(DEVICES)?;
    // Looked up, not searched for: under the strict policy every device of a
    // large network can wait here at once.
    let endpoints = by_endpoint(&devices);
    let mut refusals = app.state::<ConnectState>().refusals.list();
    // The newest first: it is most likely the one somebody has come for.
    refusals.sort_by(|a, b| {
        (b.since, &a.mismatch.host, a.mismatch.port).cmp(&(
            a.since,
            &b.mismatch.host,
            b.mismatch.port,
        ))
    });
    Ok(refusals
        .into_iter()
        .map(|refusal| {
            let id = known_host_id(&refusal.mismatch.host, refusal.mismatch.port);
            Refused {
                devices: endpoints
                    .get(&id)
                    .map(|devices| owners(app, devices))
                    .unwrap_or_default(),
                refusal,
            }
        })
        .collect())
}

// Both are strict: a misspelled `port` would otherwise be the usual one, and
// the decision would be about another host.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct HostParams {
    host: String,
    #[serde(default = "default_ssh_port")]
    port: u16,
}

fn default_ssh_port() -> u16 {
    22
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct TrustParams {
    host: String,
    #[serde(default = "default_ssh_port")]
    port: u16,
    algorithm: String,
    fingerprint: String,
    #[serde(default)]
    openssh: String,
}

/// Remember exactly the key that was judged. If the host has shown another one
/// since, that one is still refused, and has to be judged as well.
fn trust(app: &App, params: TrustParams) -> AppResult<KnownHost> {
    if params.host.trim().is_empty() {
        return Err(AppError::invalid("say which host the key belongs to")
            .with_details(json!({"field": "host"})));
    }
    if !params.fingerprint.starts_with("SHA256:") {
        return Err(
            AppError::invalid("the fingerprint must be in the `SHA256:…` form")
                .with_details(json!({"field": "fingerprint"})),
        );
    }
    let id = known_host_id(&params.host, params.port);
    let before: Option<KnownHost> = app.store().get(KNOWN_HOSTS, &id)?;
    let now = now_ms();
    let record = KnownHost {
        host: canonical_host(&params.host),
        port: params.port,
        algorithm: params.algorithm,
        fingerprint: params.fingerprint,
        openssh: params.openssh,
        first_seen: now,
        last_seen: now,
    };
    app.store().put(KNOWN_HOSTS, &id, &record)?;
    let connect = app.state::<ConnectState>();
    connect.refusals.settle(&id, |refusal| {
        refusal.mismatch.presented.fingerprint == record.fingerprint
    });
    connect.refusals.decided(&id);
    let devices: Vec<Device> = app.store().list(DEVICES)?;
    let endpoints = by_endpoint(&devices);
    app.audit(
        "hostkeys.trust",
        // Filed under the device when it can only be the one.
        match endpoints.get(&id).map(Vec::as_slice) {
            Some([only]) => Some(only.id.as_str()),
            _ => None,
        },
        format!(
            "Trusted SSH host key {} for {}:{}",
            record.fingerprint, record.host, record.port
        ),
        json!({
            "host": record.host,
            "port": record.port,
            "algorithm": record.algorithm,
            "fingerprint": record.fingerprint,
            "replaced": before
                .map(|before| before.fingerprint)
                .filter(|before| *before != record.fingerprint),
        }),
    );
    changed(app, &record.host, record.port, true);
    Ok(record)
}

/// Forget a host's key. What was refused in comparison with it goes too: the
/// next connection is a first contact, and the policy says what becomes of it.
fn forget(app: &App, params: HostParams) -> AppResult<bool> {
    let id = known_host_id(&params.host, params.port);
    let removed = app.store().delete(KNOWN_HOSTS, &id)?;
    let connect = app.state::<ConnectState>();
    let settled = connect
        .refusals
        .settle(&id, |refusal| refusal.mismatch.known.is_some());
    connect.refusals.decided(&id);
    if removed {
        app.audit(
            "hostkeys.forget",
            None,
            format!("Forgot the SSH host key of {}:{}", params.host, params.port),
            Value::Null,
        );
    }
    if removed || settled {
        changed(app, &canonical_host(&params.host), params.port, true);
    }
    Ok(removed)
}

pub(super) fn register(router: &mut Router) {
    router.add("hostkeys.list", |app: App, _: NoParams| async move {
        let mut hosts: Vec<KnownHost> = app.store().list(KNOWN_HOSTS)?;
        hosts.sort_by(|a, b| (&a.host, a.port).cmp(&(&b.host, b.port)));
        Ok(hosts)
    });
    router.add("hostkeys.refused", |app: App, _: NoParams| async move {
        refused(&app)
    });
    router.add(
        "hostkeys.forget",
        |app: App, params: HostParams| async move { Ok(json!({"removed": forget(&app, params)?})) },
    );
    router.add(
        "hostkeys.trust",
        |app: App, params: TrustParams| async move { trust(&app, params) },
    );
}

#[cfg(test)]
mod tests {
    use super::super::tests::ssh_server;
    use super::super::{CliOptions, cli};
    use super::*;
    use crate::app::{AppBuilder, AppConfig};
    use crate::testing::{self, Lab, lab};

    const HOST: &str = "192.0.2.10";

    /// An application with one SSH device at [`HOST`], of the lab's profile
    /// with a host key command in it.
    async fn with_device() -> (Lab, String) {
        let lab = lab(testing::builder(), &["R1"]).await;
        profiles::save(
            &lab.app,
            "id: keyed\nextends: test_ios\noperations: {host_key: show ip ssh}\n",
        )
        .unwrap();
        let id = device(
            &lab.app,
            json!({"name": "EDGE-1", "address": HOST, "profile": "keyed"}),
        )
        .await;
        (lab, id)
    }

    async fn device(app: &App, params: Value) -> String {
        let device = app.rpc("devices.create", params).await.unwrap();
        device["id"].as_str().unwrap().to_string()
    }

    /// A key like one a server shows, told from others by `seed`.
    fn key(seed: &str) -> PresentedKey {
        PresentedKey {
            algorithm: "ssh-ed25519".into(),
            fingerprint: format!("SHA256:{seed}"),
            openssh: format!("ssh-ed25519 {}", BASE64.encode(seed)),
        }
    }

    /// The host shows `key`, the way the transport asks about it: with a
    /// judge of its own for the connection.
    async fn shows(app: &App, host: &str, key: &PresentedKey) -> Result<(), String> {
        super::super::verifier(app).verify(host, 22, key).await
    }

    async fn refused(app: &App) -> Vec<Value> {
        let refused = app.rpc("hostkeys.refused", Value::Null).await.unwrap();
        refused.as_array().unwrap().clone()
    }

    async fn trust(app: &App, host: &str, key: &PresentedKey) -> Value {
        app.rpc(
            "hostkeys.trust",
            json!({
                "host": host, "port": 22, "algorithm": key.algorithm,
                "fingerprint": key.fingerprint, "openssh": key.openssh,
            }),
        )
        .await
        .unwrap()
    }

    async fn policy(app: &App, policy: &str) {
        app.rpc(
            "settings.set",
            json!({"section": "connections", "value": {"host_key_policy": policy}}),
        )
        .await
        .unwrap();
    }

    async fn audited(app: &App, action: &str) -> Vec<Value> {
        let audit = app
            .rpc("audit.list", json!({ "text": action }))
            .await
            .unwrap();
        let mut entries: Vec<Value> = audit["entries"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|entry| entry["source"] == action)
            .cloned()
            .collect();
        entries.reverse();
        entries
    }

    #[test]
    fn the_older_fingerprint_is_the_one_a_device_prints() {
        // A key made by `ssh-keygen -t ed25519`, and what `ssh-keygen -E md5
        // -lf` said about it.
        let openssh =
            "ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIM7q/jmkgz76eXeq8eupPGaSgAE0fnzcvFEp153QhXhz";
        assert_eq!(
            md5_fingerprint(openssh).as_deref(),
            Some("43:91:80:e6:6b:1f:e3:48:5a:19:e7:b3:67:57:39:41")
        );
        // A key that could not be read back has none, rather than one of
        // nothing at all.
        assert_eq!(md5_fingerprint(""), None);
        assert_eq!(md5_fingerprint("ssh-ed25519 not/base64!"), None);
    }

    #[tokio::test]
    async fn a_changed_key_is_refused_until_it_is_trusted() {
        let (lab, id) = with_device().await;
        let app = &lab.app;
        shows(app, HOST, &key("old")).await.unwrap();
        let known = app.rpc("hostkeys.list", Value::Null).await.unwrap();
        assert!(refused(app).await.is_empty());

        let said = shows(app, HOST, &key("new")).await.unwrap_err();
        assert!(said.contains("has changed"), "{said}");
        let listed = refused(app).await;
        assert_eq!(listed.len(), 1, "{listed:#?}");
        let refusal = &listed[0];
        assert_eq!(refusal["host"], HOST);
        assert_eq!(refusal["port"], 22);
        assert_eq!(
            refusal["known"],
            json!({
                "algorithm": "ssh-ed25519",
                "fingerprint": "SHA256:old",
                "first_seen": known[0]["first_seen"],
            }),
            "what it was, and since when it had been that"
        );
        assert_eq!(refusal["presented"]["fingerprint"], "SHA256:new");
        assert_eq!(refusal["presented"]["openssh"], key("new").openssh);
        assert!(refusal["presented"]["md5"].is_string(), "{refusal}");
        assert!(refusal["at"].as_i64().unwrap() > 0);
        assert_eq!(
            refusal["devices"],
            json!([{"id": id, "name": "EDGE-1", "command": "show ip ssh"}]),
            "whose address it is, and how to read the key on the device itself"
        );
        assert_eq!(refusal.get("accepted"), None);

        // Asking about it, and trying again, changes nothing.
        shows(app, HOST, &key("new")).await.unwrap_err();
        assert_eq!(refused(app).await.len(), 1);

        let mut events = app.subscribe();
        trust(app, HOST, &key("new")).await;
        assert!(refused(app).await.is_empty(), "it is decided");
        shows(app, HOST, &key("new")).await.unwrap();
        let told = std::iter::from_fn(|| events.try_recv().ok())
            .find(|event| event.topic == "hostkeys.changed")
            .expect("whoever shows the refusal, or waits for the device, is told");
        assert_eq!(
            told.payload,
            json!({"host": HOST, "port": 22, "decided": true})
        );
        let trusted = audited(app, "hostkeys.trust").await;
        assert_eq!(trusted.len(), 1);
        assert_eq!(trusted[0]["device_id"], id.as_str());
        assert_eq!(trusted[0]["body"]["replaced"], "SHA256:old");
        assert_eq!(trusted[0]["body"]["fingerprint"], "SHA256:new");

        // The old one is what is refused now.
        shows(app, HOST, &key("old")).await.unwrap_err();
    }

    #[tokio::test]
    async fn under_strict_a_new_device_can_be_accepted() {
        let (lab, id) = with_device().await;
        let app = &lab.app;
        policy(app, "strict").await;
        let mut events = app.subscribe();
        let said = shows(app, HOST, &key("first")).await.unwrap_err();
        assert!(said.contains("strict"), "{said}");

        let listed = refused(app).await;
        assert_eq!(listed.len(), 1, "{listed:#?}");
        assert_eq!(listed[0].get("known"), None, "there is nothing to compare");
        assert_eq!(listed[0]["devices"][0]["id"], id.as_str());
        let announced = std::iter::from_fn(|| events.try_recv().ok())
            .find(|event| event.topic == "connect.host_key_unknown")
            .expect("it is announced");
        assert_eq!(announced.payload["presented"], listed[0]["presented"]);

        trust(app, HOST, &key("first")).await;
        shows(app, HOST, &key("first")).await.unwrap();
        assert!(refused(app).await.is_empty());
        assert_eq!(
            audited(app, "hostkeys.trust").await[0]["body"]["replaced"],
            Value::Null
        );
    }

    #[tokio::test]
    async fn a_poll_that_meets_the_same_key_again_and_again_leaves_one_refusal() {
        let (lab, _) = with_device().await;
        let app = &lab.app;
        shows(app, HOST, &key("old")).await.unwrap();
        for _ in 0..5 {
            shows(app, HOST, &key("new")).await.unwrap_err();
            tokio::time::sleep(std::time::Duration::from_millis(2)).await;
        }
        let listed = refused(app).await;
        assert_eq!(listed.len(), 1);
        assert!(
            listed[0]["since"].as_i64() < listed[0]["at"].as_i64(),
            "since when, and when last: {listed:#?}"
        );
        // Every minute of a night in the audit trail would be 700 entries
        // about one thing.
        assert_eq!(audited(app, "connect.host_key_changed").await.len(), 1);

        // Another key is another matter.
        let since = listed[0]["since"].clone();
        shows(app, HOST, &key("newer")).await.unwrap_err();
        let listed = refused(app).await;
        assert_eq!(listed.len(), 1, "one for each host: {listed:#?}");
        assert_eq!(listed[0]["presented"]["fingerprint"], "SHA256:newer");
        assert!(listed[0]["since"].as_i64() > since.as_i64());
        assert_eq!(audited(app, "connect.host_key_changed").await.len(), 2);
    }

    /// Two devices that were given one address, or somebody who steps in only
    /// now and then: the right key is shown in between.
    #[tokio::test]
    async fn a_wrong_key_that_comes_and_goes_is_one_finding_and_keeps_its_first_hour() {
        let (lab, _) = with_device().await;
        let app = &lab.app;
        shows(app, HOST, &key("old")).await.unwrap();
        let mut since = Vec::new();
        for _ in 0..4 {
            shows(app, HOST, &key("other")).await.unwrap_err();
            since.push(refused(app).await[0]["since"].as_i64().unwrap());
            shows(app, HOST, &key("old")).await.unwrap();
            assert!(refused(app).await.is_empty());
            tokio::time::sleep(std::time::Duration::from_millis(2)).await;
        }
        assert!(since.iter().all(|at| *at == since[0]), "{since:?}");
        assert_eq!(audited(app, "connect.host_key_changed").await.len(), 1);

        // Once somebody has decided about it, its return is news.
        trust(app, HOST, &key("other")).await;
        trust(app, HOST, &key("old")).await;
        tokio::time::sleep(std::time::Duration::from_millis(2)).await;
        shows(app, HOST, &key("other")).await.unwrap_err();
        assert!(refused(app).await[0]["since"].as_i64().unwrap() > since[0]);
        assert_eq!(audited(app, "connect.host_key_changed").await.len(), 2);

        // So it is once the host was forgotten, and met again as it was.
        app.rpc("hostkeys.forget", json!({"host": HOST}))
            .await
            .unwrap();
        shows(app, HOST, &key("old")).await.unwrap();
        shows(app, HOST, &key("other")).await.unwrap_err();
        assert_eq!(audited(app, "connect.host_key_changed").await.len(), 3);
    }

    #[tokio::test]
    async fn a_key_nobody_confirmed_is_a_changed_key_once_another_is_known() {
        let (lab, _) = with_device().await;
        let app = &lab.app;
        policy(app, "strict").await;
        shows(app, HOST, &key("stranger")).await.unwrap_err();
        assert!(audited(app, "connect.host_key_changed").await.is_empty());
        // The device itself is met for the first time under another policy.
        policy(app, "tofu").await;
        shows(app, HOST, &key("right")).await.unwrap();
        shows(app, HOST, &key("stranger")).await.unwrap_err();
        assert_eq!(audited(app, "connect.host_key_changed").await.len(), 1);

        // And by hand, while the stranger is still to be judged.
        trust(app, HOST, &key("made again")).await;
        shows(app, HOST, &key("stranger")).await.unwrap_err();
        assert_eq!(audited(app, "connect.host_key_changed").await.len(), 2);
        assert_eq!(
            refused(app).await[0]["known"]["fingerprint"],
            "SHA256:made again"
        );
    }

    #[test]
    fn a_key_that_has_not_turned_up_for_a_day_is_news_when_it_does() {
        let refusals = Refusals::default();
        let mismatch = Mismatch {
            host: HOST.into(),
            port: 22,
            known: None,
            presented: (&key("other")).into(),
            accepted: false,
        };
        let comes_and_goes = |now| {
            let new = refusals.note("h:22", mismatch.clone(), now);
            refusals.settle("h:22", |_| true);
            new
        };
        assert!(comes_and_goes(0));
        assert!(!comes_and_goes(REMEMBERED_FOR - 1));
        assert!(comes_and_goes(2 * REMEMBERED_FOR), "a day and more later");
        // While it waits to be judged it is never news, however seldom the
        // host is asked.
        refusals.note("h:22", mismatch.clone(), 3 * REMEMBERED_FOR);
        assert!(!refusals.note("h:22", mismatch.clone(), 9 * REMEMBERED_FOR));
    }

    #[tokio::test]
    async fn a_key_is_known_however_its_ipv6_address_is_written() {
        let (lab, _) = with_device().await;
        let app = &lab.app;
        for (name, address) in [("V6-1", "2001:DB8:0:0::10"), ("V6-2", "2001:db8::1")] {
            device(app, json!({"name": name, "address": address})).await;
        }
        shows(app, "2001:db8::10", &key("right")).await.unwrap();
        // A first contact would take any key.
        for written in ["2001:DB8::10", "2001:0db8:0:0:0:0:0:10", " 2001:db8:0::10 "] {
            shows(app, written, &key("wrong")).await.unwrap_err();
            shows(app, written, &key("right")).await.unwrap();
        }
        shows(app, "2001:db8:0::10", &key("wrong"))
            .await
            .unwrap_err();
        let listed = refused(app).await;
        assert_eq!(listed.len(), 1, "{listed:#?}");
        assert_eq!(listed[0]["devices"].as_array().unwrap().len(), 1);
        assert_eq!(listed[0]["devices"][0]["name"], "V6-1");

        // The interface finds the question by the host of the failure, and
        // puts it away by that of the decision.
        let mut events = app.subscribe();
        shows(app, "2001:DB8:0:0::10", &key("wrong"))
            .await
            .unwrap_err();
        assert_eq!(refused(app).await[0]["host"], "2001:db8::10");
        trust(app, "2001:0DB8::10", &key("wrong")).await;
        shows(app, "2001:db8::10", &key("wrong")).await.unwrap();
        assert!(refused(app).await.is_empty());
        app.rpc("hostkeys.forget", json!({"host": "2001:DB8::0:10"}))
            .await
            .unwrap();
        let told: Vec<(String, Value)> = std::iter::from_fn(|| events.try_recv().ok())
            .filter(|event| event.topic.contains("host"))
            .map(|event| (event.topic, event.payload["host"].clone()))
            .collect();
        let one = json!("2001:db8::10");
        assert_eq!(
            told,
            [
                ("connect.host_key_changed".to_string(), one.clone()),
                ("hostkeys.changed".to_string(), one.clone()),
                ("hostkeys.changed".to_string(), one),
            ]
        );
        shows(app, "2001:DB8::10", &key("wrong")).await.unwrap();
        let known = app.rpc("hostkeys.list", Value::Null).await.unwrap();
        assert_eq!(known.as_array().unwrap().len(), 1, "{known:#}");
        assert_eq!(known[0]["host"], "2001:db8::10");
    }

    #[test]
    fn a_key_remembered_under_another_spelling_is_still_the_one_it_has_to_be() {
        let mut builder = AppBuilder::new(AppConfig::in_memory()).unwrap();
        let store = builder.store().clone();
        let known = |host: &str, fingerprint: &str, last_seen| KnownHost {
            host: host.into(),
            port: 22,
            fingerprint: fingerprint.into(),
            last_seen,
            ..KnownHost::default()
        };
        for known in [
            known("2001:db8:0::1", "SHA256:one", 5),
            known("2001:db8:0::2", "SHA256:earlier", 5),
            known("2001:db8::2", "SHA256:later", 9),
            known("2001:db8:0::3", "SHA256:later", 9),
            known("2001:db8::3", "SHA256:earlier", 5),
            known("sw1.example.net", "SHA256:name", 5),
        ] {
            let id = format!("{}:{}", known.host, known.port);
            store.put(KNOWN_HOSTS, &id, &known).unwrap();
        }
        crate::init(&mut builder);
        // Every start looks; the second has nothing to do.
        for _ in 0..2 {
            let mut listed: Vec<KnownHost> = store.list(KNOWN_HOSTS).unwrap();
            listed.sort_by(|a, b| a.host.cmp(&b.host));
            let listed: Vec<(&str, &str)> = listed
                .iter()
                .map(|known| (known.host.as_str(), known.fingerprint.as_str()))
                .collect();
            assert_eq!(
                listed,
                [
                    ("2001:db8::1", "SHA256:one"),
                    ("2001:db8::2", "SHA256:later"),
                    ("2001:db8::3", "SHA256:later"),
                    ("sw1.example.net", "SHA256:name"),
                ]
            );
            let found: Option<KnownHost> = store.get(KNOWN_HOSTS, "2001:db8::1:22").unwrap();
            assert_eq!(found.unwrap().fingerprint, "SHA256:one");
            respell(&store).unwrap();
        }
    }

    #[tokio::test]
    async fn trusting_one_key_does_not_trust_another_shown_since_it_was_judged() {
        let (lab, _) = with_device().await;
        let app = &lab.app;
        shows(app, HOST, &key("old")).await.unwrap();
        shows(app, HOST, &key("new")).await.unwrap_err();
        // While somebody compares it with the device's, yet another turns up.
        shows(app, HOST, &key("third")).await.unwrap_err();
        trust(app, HOST, &key("new")).await;

        let listed = refused(app).await;
        assert_eq!(listed.len(), 1, "the third is still to be judged");
        assert_eq!(listed[0]["presented"]["fingerprint"], "SHA256:third");
        shows(app, HOST, &key("third")).await.unwrap_err();
        assert_eq!(
            refused(app).await[0]["known"]["fingerprint"],
            "SHA256:new",
            "and is compared with the one trusted"
        );
    }

    #[tokio::test]
    async fn a_refusal_is_over_when_the_host_shows_its_old_key_again_or_is_forgotten() {
        let (lab, _) = with_device().await;
        let app = &lab.app;
        shows(app, HOST, &key("old")).await.unwrap();
        shows(app, HOST, &key("new")).await.unwrap_err();
        let mut events = app.subscribe();
        shows(app, HOST, &key("old")).await.unwrap();
        assert!(refused(app).await.is_empty(), "the right device is back");
        assert!(
            std::iter::from_fn(|| events.try_recv().ok())
                .any(|event| event.topic == "hostkeys.changed")
        );

        shows(app, HOST, &key("new")).await.unwrap_err();
        app.rpc("hostkeys.forget", json!({"host": HOST, "port": 22}))
            .await
            .unwrap();
        assert!(
            refused(app).await.is_empty(),
            "there is nothing left it differs from"
        );
        shows(app, HOST, &key("new")).await.unwrap();
    }

    #[tokio::test]
    async fn with_checking_off_a_changed_key_is_announced_and_leaves_nothing_to_decide() {
        let (lab, _) = with_device().await;
        let app = &lab.app;
        shows(app, HOST, &key("old")).await.unwrap();
        shows(app, HOST, &key("new")).await.unwrap_err();
        policy(app, "accept").await;
        let mut events = app.subscribe();
        shows(app, HOST, &key("new")).await.unwrap();
        let announced = std::iter::from_fn(|| events.try_recv().ok())
            .find(|event| event.topic == "connect.host_key_changed")
            .expect("that a key changed is worth knowing all the same");
        assert_eq!(announced.payload["accepted"], true);
        assert!(refused(app).await.is_empty());
    }

    #[tokio::test]
    async fn a_refusal_names_every_device_at_the_address_and_only_those() {
        let (lab, id) = with_device().await;
        let app = &lab.app;
        let twin = device(app, json!({"name": "CORE-1", "address": HOST})).await;
        // The same address is another host behind another port, and nothing
        // on Telnet has a key.
        device(
            app,
            json!({"name": "OTHER-PORT", "address": HOST, "port": 2222}),
        )
        .await;
        device(
            app,
            json!({"name": "OLD-1", "address": HOST, "transport": "telnet"}),
        )
        .await;
        policy(app, "strict").await;
        shows(app, HOST, &key("first")).await.unwrap_err();
        shows(app, "198.51.100.7", &key("elsewhere"))
            .await
            .unwrap_err();

        let listed = refused(app).await;
        let of = |host: &str| {
            listed
                .iter()
                .find(|refusal| refusal["host"] == host)
                .unwrap()["devices"]
                .clone()
        };
        assert_eq!(
            of(HOST),
            json!([
                // Nobody has said what this one is, so no command is named.
                {"id": twin, "name": "CORE-1"},
                {"id": id, "name": "EDGE-1", "command": "show ip ssh"},
            ])
        );
        assert_eq!(of("198.51.100.7"), json!([]), "a session to an address");
    }

    #[tokio::test]
    async fn a_refusal_that_cannot_be_right_is_answered_with_its_field() {
        let (lab, _) = with_device().await;
        for (params, field) in [
            (
                json!({"host": " ", "algorithm": "ssh-rsa", "fingerprint": "SHA256:x"}),
                "host",
            ),
            (
                json!({"host": HOST, "algorithm": "ssh-rsa", "fingerprint": "aa:bb"}),
                "fingerprint",
            ),
        ] {
            let refused = lab.app.rpc("hostkeys.trust", params).await.unwrap_err();
            assert_eq!(refused.code, "invalid");
            assert_eq!(refused.details.unwrap()["field"], field);
        }
    }

    #[tokio::test]
    async fn a_misspelled_port_does_not_decide_about_the_usual_one() {
        let (lab, _) = with_device().await;
        let app = &lab.app;
        shows(app, HOST, &key("old")).await.unwrap();
        shows(app, HOST, &key("new")).await.unwrap_err();
        for (method, params) in [
            (
                "hostkeys.trust",
                json!({"host": HOST, "prot": 2222, "algorithm": "ssh-ed25519", "fingerprint": "SHA256:new"}),
            ),
            ("hostkeys.forget", json!({"host": HOST, "prot": 2222})),
        ] {
            let said = app.rpc(method, params).await.unwrap_err();
            assert_eq!(said.code, "invalid", "{method}");
            assert!(said.message.contains("prot"), "{said}");
        }
        assert_eq!(refused(app).await.len(), 1, "it is still to be judged");
        shows(app, HOST, &key("old")).await.unwrap();
    }

    /// The key that is refused on the way to a device may be its jump host's.
    /// Shown as the device's, the wrong one of two would be judged.
    #[tokio::test]
    async fn a_refused_jump_host_is_explained_with_its_own_keys() {
        let (lab, _) = with_device().await;
        let app = &lab.app;
        let server = ssh_server("127.0.0.1:0".parse().unwrap(), lab.fake("R1")).await;
        let port = server.local_addr().port();
        let jump = device(
            app,
            json!({
                "name": "JUMP-1", "address": "127.0.0.1", "port": port,
                "credential_id": lab.credential_id,
            }),
        )
        .await;
        let behind = device(
            app,
            json!({
                "name": "BEHIND-1", "address": "198.51.100.9", "profile": "test_ios",
                "credential_id": lab.credential_id, "jump_device_id": jump,
            }),
        )
        .await;
        app.rpc(
            "hostkeys.trust",
            json!({
                "host": "127.0.0.1", "port": port, "algorithm": "ssh-ed25519",
                "fingerprint": "SHA256:what-it-was", "openssh": "",
            }),
        )
        .await
        .unwrap();

        let err = cli(app, &behind, CliOptions::default())
            .await
            .expect_err("the jump host is not the one it was");
        assert_eq!(err.code, "host_key", "{err:?}");
        let details = err.details.expect("both keys");
        assert_eq!(details["host"], "127.0.0.1");
        assert_eq!(details["port"], port);
        assert_eq!(details["known"]["fingerprint"], "SHA256:what-it-was");
        let listed = refused(app).await;
        assert_eq!(listed[0]["devices"][0]["name"], "JUMP-1", "{listed:#?}");
        server.shutdown().await;
    }
}
