//! What a device of an unknown type shows before anybody signs in to it.
//!
//! To find out what such a device is, Nocturne signs in and asks it. To a
//! camera that is one of the few wrong logins after which it locks the account
//! for everybody. So it is looked at first, from outside and without a login:
//! its pages, its video server, its greetings, the register of its MAC address.
//! What is known to have pictures or doors and no command line is left alone
//! until a person chooses its type. A device behind a jump host is looked at
//! through the jump host, the way the sign-in goes.

use std::collections::HashMap;
use std::io;
use std::net::IpAddr;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use async_trait::async_trait;
use ipnet::IpNet;
use nocturne_identify::{Group, Identity, Kind, Observation, Packs, Question, State, Word};
use nocturne_netprobe::traces::{Dial, Direct, Duplex, Left, Look, first_look};
use nocturne_transport::JumpHosts;
use parking_lot::Mutex;
use serde_json::json;

use crate::app::App;
use crate::error::{AppError, AppResult};
use crate::model::{Device, Transport};
use crate::settings;
use crate::util::now_ms;

use super::hostkeys::StoreVerifier;
use super::{ConnectState, device_endpoint, ssh_params};

/// How long what was seen is used again. Whatever asks a device by itself does
/// it every few minutes, and the device need not be looked at each time.
const KEPT: Duration = Duration::from_secs(3_600);
/// Somebody waits for the sign-in that comes after it. Windows needs five seconds of it for the ports
/// that are closed.
const WITHIN_MS: u64 = 12_000;
/// Questions whose answer would not change whether somebody signs in.
const NOT_NEEDED: [&str; 5] = [
    "netbios",
    "smb",
    "snmp_engine",
    "reverse_name",
    "upnp_description",
];

/// What was seen of a device, and what it amounts to.
#[derive(Debug)]
pub struct Contact {
    pub seen: Vec<Observation>,
    pub identity: Identity,
    /// Why nobody could see what it is, where that was not the device's doing. A
    /// sentence for the person who is then told how the sign-in went.
    pub not_seen: Option<&'static str>,
}

const ON_THE_LIST: &str =
    "Nobody looked first at what it is: its address is among those that are never scanned.";
const JUMP_HOST_FORBIDS: &str =
    "Nobody could see first what it is: the jump host does not let all of its ports through.";
const NAME_BEHIND_A_JUMP_HOST: &str = "Nobody looked first at what it is: only the jump host knows the address of that name. Enter the address instead, and it is looked at.";

impl Contact {
    /// What its SSH server calls itself, as it said it.
    pub fn ssh_banner(&self) -> Option<&str> {
        let mut seen = self.seen.iter();
        seen.find(|seen| seen.field == "ssh.banner")?.value.as_str()
    }

    fn not_looked(why: &'static str) -> Contact {
        Contact {
            seen: Vec::new(),
            identity: Packs::built_in().identify(&[], now_ms()),
            not_seen: Some(why),
        }
    }

    /// Whether it is known to be something with pictures or doors. What is only
    /// possible does not count: a server that streams is no camera.
    fn has_no_command_line(&self) -> bool {
        let kind = &self.identity.kind;
        let mut kinds = kind.values().iter().map(|kind| Kind::from_id(kind));
        kind.word >= Word::Likely
            && kinds.all(|kind| kind.is_some_and(|kind| kind.group() == Group::PicturesAndDoors))
    }
}

/// Works the patterns by which things are known out in the background, so that
/// the first thing anybody looks at has not to wait for it. Once: the packs
/// that are built in are the same for every application of this process.
pub(super) fn get_ready() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        // No task of the runtime: one that computes holds up its end.
        let thread = std::thread::Builder::new().name("packs".to_owned());
        if let Err(err) = thread.spawn(|| Packs::built_in().compile()) {
            tracing::warn!(%err, "the patterns are worked out when they are needed");
        }
    });
}

/// What was seen of one device. Whoever looks holds it, so that two sign-ins at
/// once do not look twice at the same time.
type Place = Arc<tokio::sync::Mutex<Option<Kept>>>;

struct Kept {
    address: String,
    at: Instant,
    contact: Arc<Contact>,
}

/// What was seen, by device.
#[derive(Default)]
pub(super) struct Contacts {
    kept: Mutex<HashMap<String, Place>>,
    /// The way to a device in a test, where no device has the ports of one.
    #[cfg(test)]
    pub way: Mutex<Option<Arc<dyn Dial>>>,
}

/// Looks at a device whose type is not known, before a login is sent to it.
///
/// An error when it is known to have no command line, or when the jump host in
/// front of it cannot be signed in to: it would take the same wrong login a
/// second time. `None` when there is nothing to look at: a console, a lab, a
/// name that leads nowhere.
pub async fn before_signing_in(app: &App, device: &Device) -> AppResult<Option<Arc<Contact>>> {
    if !is_on_the_network(device) {
        return Ok(None);
    }
    let contacts = &app.state::<ConnectState>().contacts;
    let place = contacts
        .kept
        .lock()
        .entry(device.id.clone())
        .or_default()
        .clone();
    let mut kept = place.lock().await;
    let known = kept
        .as_ref()
        .filter(|kept| kept.address == device.address && kept.at.elapsed() < KEPT)
        .map(|kept| kept.contact.clone());
    let contact = match known {
        Some(contact) => contact,
        None => {
            let (contact, is_whole) = match way(app, device).await? {
                Way::Nowhere => return Ok(None),
                Way::Name => (Contact::not_looked(NAME_BEHIND_A_JUMP_HOST), false),
                Way::To(dial) => look(dial.as_ref(), true, &never_scanned(app)).await,
                Way::Behind(behind) => {
                    let (mut contact, is_whole) = look(&behind, false, &never_scanned(app)).await;
                    if behind.forbids.load(Ordering::Relaxed) {
                        contact.not_seen = Some(JUMP_HOST_FORBIDS);
                    }
                    behind.hang_up().await;
                    (contact, is_whole)
                }
            };
            let contact = Arc::new(contact);
            // A camera that was just starting is still nobody. Kept for an hour,
            // that would send it a login with every reading.
            *kept = is_whole.then(|| Kept {
                address: device.address.clone(),
                at: Instant::now(),
                contact: contact.clone(),
            });
            contact
        }
    };
    drop(kept);
    drop(place);
    // Devices that were deleted leave nothing behind for long. One that is being
    // looked at is held by somebody, and stays.
    contacts.kept.lock().retain(|_, place| {
        Arc::strong_count(place) > 1
            || place
                .try_lock()
                .is_ok_and(|kept| kept.as_ref().is_some_and(|kept| kept.at.elapsed() < KEPT))
    });
    if contact.has_no_command_line() {
        return Err(refusal(device, &contact.identity));
    }
    Ok(Some(contact))
}

pub(super) fn forget(app: &App, device_id: &str) {
    let contacts = &app.state::<ConnectState>().contacts;
    contacts.kept.lock().remove(device_id);
}

fn refusal(device: &Device, identity: &Identity) -> AppError {
    let packs = Packs::built_in();
    let kinds: Vec<&str> = identity
        .kind
        .values()
        .iter()
        .map(|kind| packs.name_of(Question::Kind, kind))
        .collect();
    let made_by = match identity.brand.value.as_deref() {
        Some(brand) => format!(" by {}", packs.name_of(Question::Brand, brand)),
        None => String::new(),
    };
    AppError::invalid(format!(
        "`{}` shows itself as a {}{made_by}, which has no command line, so no login was sent to it: \
         a few wrong ones lock such a device for everybody. If it is something else, choose its type.",
        device.name,
        kinds.join(" or a "),
    ))
    .with_details(json!({"identity": identity}))
}

/// Whether it is somewhere on a real network at all, and reached the way its
/// connection method allows: nothing goes over Telnet through a jump host.
fn is_on_the_network(device: &Device) -> bool {
    device.network().is_none()
        && match device.transport {
            Transport::Ssh => true,
            Transport::Telnet => device.jump_device_id.is_none(),
            _ => false,
        }
}

/// How a device is reached to look at it.
enum Way {
    To(Arc<dyn Dial>),
    Behind(Behind),
    /// A name, and the jump host is the one who knows its address.
    Name,
    Nowhere,
}

async fn way(app: &App, device: &Device) -> AppResult<Way> {
    #[cfg(test)]
    if let Some(way) = app.state::<ConnectState>().contacts.way.lock().clone() {
        return Ok(match &device.jump_device_id {
            Some(_) => Way::Behind(Behind::new(way, None)),
            None => Way::To(way),
        });
    }
    let address = device.address.parse::<IpAddr>().ok();
    if device.jump_device_id.is_some() {
        let Some(address) = address else {
            return Ok(Way::Name);
        };
        let params = ssh_params(app, device_endpoint(app, device)?, "", (80, 24), true)?;
        let verifier = StoreVerifier::new(app);
        let hosts = JumpHosts::connect(&params, verifier.clone())
            .await
            .map_err(|err| verifier.explain(err.into()))?;
        return Ok(hosts.map_or(Way::Nowhere, |hosts| {
            let hosts = Arc::new(hosts);
            let through = Through {
                hosts: hosts.clone(),
                address,
            };
            Way::Behind(Behind::new(Arc::new(through), Some(hosts)))
        }));
    }
    let address = match address {
        Some(address) => Some(address),
        // A name that leads nowhere is told by the connection that follows.
        None => tokio::net::lookup_host((device.address.as_str(), 0))
            .await
            .ok()
            .and_then(|mut all| all.next())
            .map(|found| found.ip()),
    };
    // `::ffff:10.1.2.3` is 10.1.2.3, and every rule about that address is meant.
    Ok(address.map_or(Way::Nowhere, |address| {
        Way::To(Arc::new(Chosen(Direct(address.to_canonical()))))
    }))
}

/// The addresses a person wrote down never to be scanned. The list is Discovery's;
/// where that is not built in there is none.
fn never_scanned(app: &App) -> Vec<IpNet> {
    let discovery = settings::get_value(app, "discovery").unwrap_or_default();
    let entries = discovery["never_scan"].as_array();
    entries
        .into_iter()
        .flatten()
        .filter_map(|entry| entry.as_str())
        .flat_map(|entry| entry.split(|c: char| c == ',' || c == ';' || c.is_whitespace()))
        .filter_map(|one| {
            let one = one.trim();
            one.parse()
                .or_else(|_| one.parse::<IpAddr>().map(IpNet::from))
                .ok()
        })
        .collect()
}

/// What is seen from outside, and whether that is all there is to see: nobody
/// answered, it broke off, or the time was up, and the next time may show more.
async fn look(way: &dyn Dial, is_near: bool, never: &[IpNet]) -> (Contact, bool) {
    let packs = Packs::built_in();
    let off = NOT_NEEDED.map(str::to_owned);
    let looked = first_look(
        way,
        &Look {
            off: &off,
            never,
            within_ms: WITHIN_MS,
            ..Look::new(&packs)
        },
    )
    .await;
    let is_there = looked
        .seen
        .iter()
        .any(|seen| seen.field == "ports.tcp" && matches!(seen.state, State::Value | State::Empty));
    let is_whole = is_there && matches!(looked.left, None | Some(Left::Enough | Left::Careful));
    let mut seen = looked.seen;
    // Behind a jump host the same address may be another device than here.
    if is_near {
        seen.extend(registered(way.address()).await);
    }
    let identity = packs.identify(&seen, now_ms());
    let not_seen = (looked.left == Some(Left::Never)).then_some(ON_THE_LIST);
    let contact = Contact {
        seen,
        identity,
        not_seen,
    };
    (contact, is_whole)
}

/// Who its MAC address is registered to. This computer knows the address by
/// now when the device is in its own network, and never when it is not.
async fn registered(address: IpAddr) -> Option<Observation> {
    let address = address.to_string();
    let all = nocturne_netprobe::local::neighbours().await;
    let mac = &all.iter().find(|one| one.address == address)?.mac;
    let vendor = nocturne_tools::mac::vendor(mac)?;
    let via = "the neighbours of this computer";
    Some(Observation::value("mac.registry", vendor, now_ms(), via))
}

/// A device behind a jump host: the jump host opens the connections, and only
/// those of TCP.
struct Behind {
    dial: Arc<dyn Dial>,
    /// The jump host did not let something through.
    forbids: AtomicBool,
    hosts: Option<Arc<JumpHosts>>,
}

impl Behind {
    fn new(dial: Arc<dyn Dial>, hosts: Option<Arc<JumpHosts>>) -> Behind {
        Behind {
            dial,
            forbids: AtomicBool::new(false),
            hosts,
        }
    }

    async fn hang_up(self) {
        drop(self.dial);
        if let Some(hosts) = self.hosts.and_then(Arc::into_inner) {
            hosts.close().await;
        }
    }
}

#[async_trait]
impl Dial for Behind {
    async fn tcp(&self, port: u16) -> io::Result<Box<dyn Duplex>> {
        let opened = self.dial.tcp(port).await;
        if let Err(error) = &opened
            && error.kind() == io::ErrorKind::PermissionDenied
        {
            self.forbids.store(true, Ordering::Relaxed);
        }
        opened
    }

    async fn udp(&self, _: u16, _: &[u8], _: u64) -> io::Result<Vec<Vec<u8>>> {
        Err(io::Error::new(
            io::ErrorKind::Unsupported,
            "a jump host passes on no single datagram",
        ))
    }

    fn address(&self) -> IpAddr {
        self.dial.address()
    }
}

/// The ports of a device as the last jump host reaches them.
struct Through {
    hosts: Arc<JumpHosts>,
    address: IpAddr,
}

#[async_trait]
impl Dial for Through {
    async fn tcp(&self, port: u16) -> io::Result<Box<dyn Duplex>> {
        let stream = self.hosts.tcp(&self.address.to_string(), port).await?;
        Ok(Box::new(stream))
    }

    async fn udp(&self, _: u16, _: &[u8], _: u64) -> io::Result<Vec<Vec<u8>>> {
        Err(io::ErrorKind::Unsupported.into())
    }

    fn address(&self) -> IpAddr {
        self.address
    }
}

/// A device a person entered and wants to sign in to. Its address was chosen,
/// so it may be asked wherever it is; what nobody chose may not.
struct Chosen(Direct);

#[async_trait]
impl Dial for Chosen {
    async fn tcp(&self, port: u16) -> io::Result<Box<dyn Duplex>> {
        self.0.tcp(port).await
    }

    async fn udp(&self, port: u16, bytes: &[u8], hear_ms: u64) -> io::Result<Vec<Vec<u8>>> {
        self.0.udp(port, bytes, hear_ms).await
    }

    fn address(&self) -> IpAddr {
        self.0.address()
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::AtomicUsize;

    use serde_json::Value;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    use super::super::tests::ssh_server;
    use super::*;
    use crate::testing::{Lab, builder, lab};

    /// What a device answers at a port, whatever it is asked.
    struct Shows {
        ports: Vec<(u16, &'static str)>,
        looked_at: AtomicUsize,
        /// What a jump host in front of it lets through.
        only: Option<u16>,
        /// It is starting: nothing of it answers yet.
        is_down: AtomicBool,
    }

    #[async_trait]
    impl Dial for Shows {
        async fn tcp(&self, port: u16) -> io::Result<Box<dyn Duplex>> {
            self.looked_at.fetch_add(1, Ordering::SeqCst);
            if self.is_down.load(Ordering::SeqCst) {
                return Err(io::ErrorKind::TimedOut.into());
            }
            if self.only.is_some_and(|only| only != port) {
                return Err(io::ErrorKind::PermissionDenied.into());
            }
            let mut ports = self.ports.iter().copied();
            let Some((_, answer)) = ports.find(|(open, _)| *open == port) else {
                return Err(io::ErrorKind::ConnectionRefused.into());
            };
            let (mut device, ours) = tokio::io::duplex(65_536);
            tokio::spawn(async move {
                let mut asked = [0; 4_096];
                if answer.starts_with("SSH-") || matches!(device.read(&mut asked).await, Ok(1..)) {
                    let _ = device.write_all(answer.as_bytes()).await;
                }
            });
            Ok(Box::new(ours))
        }

        async fn udp(&self, _: u16, _: &[u8], _: u64) -> io::Result<Vec<Vec<u8>>> {
            Err(io::ErrorKind::ConnectionRefused.into())
        }

        fn address(&self) -> IpAddr {
            "192.0.2.77".parse().unwrap()
        }
    }

    const CAMERA_PAGE: &str =
        "HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n<title>WEB SERVICE</title>";
    const CAMERA_VIDEO: &str = "RTSP/1.0 401 Unauthorized\r\nCSeq: 1\r\nWWW-Authenticate: Digest realm=\"Login to 1A2B3C4D5E6F\", nonce=\"1\"\r\n\r\n";

    fn shows(lab: &Lab, ports: &[(u16, &'static str)]) -> Arc<Shows> {
        shows_only(lab, ports, None)
    }

    fn shows_only(lab: &Lab, ports: &[(u16, &'static str)], only: Option<u16>) -> Arc<Shows> {
        let shows = Arc::new(Shows {
            ports: ports.to_vec(),
            only,
            looked_at: AtomicUsize::new(0),
            is_down: AtomicBool::new(false),
        });
        let contacts = &lab.app.state::<ConnectState>().contacts;
        *contacts.way.lock() = Some(shows.clone());
        shows
    }

    async fn of_no_type(lab: &Lab, port: u16) -> String {
        let device = json!({"name": "GATE-3", "address": "127.0.0.1", "port": port, "credential_id": lab.credential_id});
        let made = lab.app.rpc("devices.create", device).await.unwrap();
        made["id"].as_str().unwrap().to_owned()
    }

    async fn test(lab: &Lab, id: &str) -> Value {
        let answer = lab.app.rpc("devices.test", json!({"id": id})).await;
        answer.unwrap()
    }

    #[tokio::test]
    async fn no_login_is_sent_to_a_thing_known_to_be_a_camera() {
        let lab = lab(builder(), &[]).await;
        shows(&lab, &[(80, CAMERA_PAGE), (554, CAMERA_VIDEO)]);
        let port = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let id = of_no_type(&lab, port.local_addr().unwrap().port()).await;

        let answer = test(&lab, &id).await;
        assert_eq!(answer["ok"], false);
        assert_eq!(answer["failed_at"], "connect");
        let said = answer["error"]["message"].as_str().unwrap();
        assert!(said.contains("camera"), "{said}");
        assert!(said.contains("choose its type"), "{said}");
        assert!(answer["error"]["details"]["identity"]["kind"]["why"][0].is_object());
        // Nor by whatever reads devices by itself.
        let read = lab
            .app
            .rpc("devices.exec", json!({"id": id, "command": "show clock"}));
        assert_eq!(read.await.unwrap_err().code, "invalid");
        let nobody = tokio::time::timeout(Duration::from_millis(200), port.accept()).await;
        assert!(nobody.is_err(), "somebody came to sign in");

        // A person who knows better is believed.
        let chosen = json!({"id": id, "profile": "test_ios"});
        lab.app.rpc("devices.update", chosen).await.unwrap();
        let app = lab.app.clone();
        let asked = tokio::spawn(async move { app.rpc("devices.test", json!({"id": id})).await });
        let came = tokio::time::timeout(Duration::from_secs(10), port.accept()).await;
        assert!(came.is_ok(), "nobody came although the type was chosen");
        asked.abort();
    }

    #[tokio::test]
    async fn what_is_no_camera_is_signed_in_to_and_looked_at_once_an_hour() {
        let lab = lab(builder(), &["R1"]).await;
        let server = ssh_server("127.0.0.1:0".parse().unwrap(), lab.fake("R1")).await;
        let router = shows(&lab, &[(22, "SSH-2.0-Cisco-1.25\r\n")]);
        let id = of_no_type(&lab, server.local_addr().port()).await;

        let answer = test(&lab, &id).await;
        assert_eq!(answer["ok"], true, "{answer}");
        let looked_at = router.looked_at.load(Ordering::SeqCst);
        assert!(looked_at > 0);

        let device = crate::inventory::find(&lab.app, &id).unwrap();
        let contact = before_signing_in(&lab.app, &device).await.unwrap().unwrap();
        assert_eq!(contact.ssh_banner(), Some("SSH-2.0-Cisco-1.25"));
        assert_eq!(router.looked_at.load(Ordering::SeqCst), looked_at);

        // Another address is another device.
        let moved = Device {
            address: "127.0.0.2".into(),
            ..device
        };
        before_signing_in(&lab.app, &moved).await.unwrap();
        assert!(router.looked_at.load(Ordering::SeqCst) > looked_at);
        server.shutdown().await;
    }

    #[tokio::test]
    async fn a_camera_that_was_starting_is_looked_at_again_before_the_next_login() {
        let lab = lab(builder(), &[]).await;
        let camera = shows(&lab, &[(80, CAMERA_PAGE), (554, CAMERA_VIDEO)]);
        let id = of_no_type(&lab, 22).await;
        let device = crate::inventory::find(&lab.app, &id).unwrap();

        camera.is_down.store(true, Ordering::SeqCst);
        let nobody = before_signing_in(&lab.app, &device).await.unwrap().unwrap();
        assert_eq!(nobody.identity.kind.word, Word::Unknown);

        camera.is_down.store(false, Ordering::SeqCst);
        let refused = before_signing_in(&lab.app, &device).await.unwrap_err();
        assert!(refused.message.contains("camera"), "{refused:?}");
    }

    #[tokio::test]
    async fn two_sign_ins_at_once_look_once() {
        let lab = lab(builder(), &[]).await;
        let router = shows(&lab, &[(22, "SSH-2.0-Cisco-1.25\r\n")]);
        let id = of_no_type(&lab, 22).await;
        let device = crate::inventory::find(&lab.app, &id).unwrap();
        before_signing_in(&lab.app, &device).await.unwrap();
        let once = router.looked_at.swap(0, Ordering::SeqCst);

        forget(&lab.app, &id);
        let (one, two) = tokio::join!(
            before_signing_in(&lab.app, &device),
            before_signing_in(&lab.app, &device)
        );
        assert!(one.is_ok() && two.is_ok());
        assert_eq!(router.looked_at.load(Ordering::SeqCst), once);
    }

    #[tokio::test]
    async fn what_is_never_scanned_is_not_looked_at_either() {
        let mut builder = builder();
        let never = json!({"never_scan": ["10.0.0.0/8, 192.0.2.77"]});
        settings::declare(&mut builder, "discovery", &never);
        let lab = lab(builder, &[]).await;
        let camera = shows(&lab, &[(80, CAMERA_PAGE), (554, CAMERA_VIDEO)]);
        let id = of_no_type(&lab, 22).await;
        let device = crate::inventory::find(&lab.app, &id).unwrap();
        let contact = before_signing_in(&lab.app, &device).await.unwrap();
        assert_eq!(contact.unwrap().not_seen, Some(ON_THE_LIST));
        assert_eq!(camera.looked_at.load(Ordering::SeqCst), 0);
    }

    #[tokio::test]
    async fn what_was_seen_before_its_address_went_onto_the_list_stays_known() {
        let mut builder = builder();
        settings::declare(&mut builder, "discovery", &json!({"never_scan": []}));
        let lab = lab(builder, &[]).await;
        let camera = shows(&lab, &[(80, CAMERA_PAGE), (554, CAMERA_VIDEO)]);
        let id = of_no_type(&lab, 22).await;
        let device = crate::inventory::find(&lab.app, &id).unwrap();
        before_signing_in(&lab.app, &device).await.unwrap_err();

        let never = json!({"section": "discovery", "value": {"never_scan": ["192.0.2.0/24"]}});
        lab.app.rpc("settings.set", never).await.unwrap();
        camera.looked_at.store(0, Ordering::SeqCst);
        before_signing_in(&lab.app, &device).await.unwrap_err();
        assert_eq!(camera.looked_at.load(Ordering::SeqCst), 0);
        // And nobody looks again when that hour is over.
        forget(&lab.app, &id);
        before_signing_in(&lab.app, &device).await.unwrap();
        assert_eq!(camera.looked_at.load(Ordering::SeqCst), 0);
    }

    async fn behind_a_jump_host(lab: &Lab, address: &str, jump_port: u16) -> String {
        let jump = json!({"name": "BASTION", "address": "127.0.0.1", "port": jump_port, "credential_id": lab.credential_id});
        let jump = lab.app.rpc("devices.create", jump).await.unwrap();
        let device = json!({"name": "GATE-4", "address": address, "jump_device_id": jump["id"], "credential_id": lab.credential_id});
        let made = lab.app.rpc("devices.create", device).await.unwrap();
        made["id"].as_str().unwrap().to_owned()
    }

    #[tokio::test]
    async fn a_camera_behind_a_jump_host_gets_no_login_either() {
        let lab = lab(builder(), &[]).await;
        shows(&lab, &[(80, CAMERA_PAGE), (554, CAMERA_VIDEO)]);
        let id = behind_a_jump_host(&lab, "192.0.2.77", 9).await;
        let answer = test(&lab, &id).await;
        let said = answer["error"]["message"].as_str().unwrap();
        assert!(said.contains("no login was sent to it"), "{said}");
    }

    #[tokio::test]
    async fn a_jump_host_that_lets_only_the_sign_in_through_is_named() {
        let lab = lab(builder(), &[]).await;
        let camera = [
            (22, "SSH-2.0-x\r\n"),
            (80, CAMERA_PAGE),
            (554, CAMERA_VIDEO),
        ];
        let camera = shows_only(&lab, &camera, Some(22));
        let id = behind_a_jump_host(&lab, "192.0.2.77", 9).await;
        let device = crate::inventory::find(&lab.app, &id).unwrap();
        let contact = before_signing_in(&lab.app, &device).await.unwrap().unwrap();
        assert_eq!(contact.not_seen, Some(JUMP_HOST_FORBIDS));
        // That will not be different in a minute.
        let once = camera.looked_at.load(Ordering::SeqCst);
        before_signing_in(&lab.app, &device).await.unwrap();
        assert_eq!(camera.looked_at.load(Ordering::SeqCst), once);
    }

    #[tokio::test]
    async fn who_could_not_look_first_says_so_beside_what_became_of_the_sign_in() {
        // A real jump host, and one that lets nothing through.
        let lab = lab(builder(), &["R1"]).await;
        let server = ssh_server("127.0.0.1:0".parse().unwrap(), lab.fake("R1")).await;
        let port = server.local_addr().port();
        let id = behind_a_jump_host(&lab, "127.0.0.1", port).await;
        let answer = test(&lab, &id).await;
        assert_eq!(answer["ok"], false);
        let said = answer["error"]["message"].as_str().unwrap();
        assert!(said.contains("does not allow forwarding"), "{said}");
        assert_eq!(answer["warnings"], json!([JUMP_HOST_FORBIDS]));

        server.shutdown().await;
    }

    #[tokio::test]
    async fn a_jump_host_that_takes_no_login_is_asked_once_and_not_twice() {
        let lab = lab(builder(), &[]).await;
        let jump = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = jump.local_addr().unwrap().port();
        let id = behind_a_jump_host(&lab, "192.0.2.77", port).await;
        let came = Arc::new(AtomicUsize::new(0));
        let count = came.clone();
        let bastion = tokio::spawn(async move {
            while let Ok((visitor, _)) = jump.accept().await {
                count.fetch_add(1, Ordering::SeqCst);
                drop(visitor);
            }
        });
        let answer = test(&lab, &id).await;
        assert_eq!(answer["failed_at"], "connect");
        let said = answer["error"]["message"].as_str().unwrap();
        assert!(said.contains("jump host"), "{said}");
        assert_eq!(came.load(Ordering::SeqCst), 1);
        bastion.abort();
    }

    #[tokio::test]
    async fn a_name_only_the_jump_host_knows_is_not_looked_up_here() {
        let lab = lab(builder(), &["R1"]).await;
        let server = ssh_server("127.0.0.1:0".parse().unwrap(), lab.fake("R1")).await;
        let port = server.local_addr().port();
        let id = behind_a_jump_host(&lab, "gate-4.plant.example", port).await;
        let answer = test(&lab, &id).await;
        assert_eq!(answer["warnings"], json!([NAME_BEHIND_A_JUMP_HOST]));
        server.shutdown().await;
    }

    #[tokio::test]
    async fn video_alone_makes_no_camera_of_a_server() {
        let lab = lab(builder(), &["R1"]).await;
        let server = ssh_server("127.0.0.1:0".parse().unwrap(), lab.fake("R1")).await;
        // It serves video, and something listens where recorders do as well:
        // possible, and no more than that.
        shows(
            &lab,
            &[
                (22, "SSH-2.0-OpenSSH_9.6\r\n"),
                (
                    554,
                    "RTSP/1.0 200 OK\r\nCSeq: 1\r\nServer: GStreamer RTSP server\r\n\r\n",
                ),
                (34567, ""),
            ],
        );
        let id = of_no_type(&lab, server.local_addr().port()).await;
        assert_eq!(test(&lab, &id).await["ok"], true);
        let device = crate::inventory::find(&lab.app, &id).unwrap();
        let contact = before_signing_in(&lab.app, &device).await.unwrap().unwrap();
        let kind = &contact.identity.kind;
        assert!(
            kind.values().iter().any(|kind| kind == "camera"),
            "{kind:?}"
        );
        assert_eq!(kind.word, Word::Possible);
        server.shutdown().await;
    }

    #[tokio::test]
    async fn a_device_in_a_lab_is_not_looked_for_on_the_real_network() {
        let lab = lab(builder(), &["R1"]).await;
        let device = crate::inventory::find(&lab.app, &lab.id("R1")).unwrap();
        for device in [
            Device {
                transport: Transport::Ssh,
                address: "127.0.0.1".into(),
                ..device.clone()
            },
            Device {
                transport: Transport::Serial,
                lab: None,
                address: "COM3".into(),
                ..device.clone()
            },
            // Nobody gets through a jump host with Telnet, and the sign-in says so.
            Device {
                transport: Transport::Telnet,
                lab: None,
                address: "127.0.0.1".into(),
                jump_device_id: Some("j".into()),
                ..device
            },
        ] {
            assert!(
                before_signing_in(&lab.app, &device)
                    .await
                    .unwrap()
                    .is_none()
            );
        }
    }

    #[tokio::test]
    async fn the_patterns_are_worked_out_when_the_application_starts() {
        let _app = builder().build();
        let started = Instant::now();
        while !Packs::built_in().is_compiled() {
            assert!(
                started.elapsed() < Duration::from_secs(60),
                "nobody does it"
            );
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    }
}
