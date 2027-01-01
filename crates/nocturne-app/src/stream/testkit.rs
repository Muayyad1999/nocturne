//! A device for the tests of everything that signs in: the test camera of
//! `nocturne-video` behind a real socket, with or without TLS, and with the
//! ways of devices that lock, lie, hang and repeat what they were told. It was
//! written from what makers publish; no real camera was at hand.

use std::collections::HashMap;
use std::net::SocketAddr;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::Duration;

use nocturne_transport::digest::Algorithm;
use nocturne_video::camera::picture::Scene;
use nocturne_video::camera::{
    Answer, Camera, Guard, Lock, Request, Setup, Stream, Then, Verdict, Web,
};
use parking_lot::Mutex;
use rustls::pki_types::{PrivateKeyDer, PrivatePkcs8KeyDer};
use serde_json::{Value, json};
use tokio::net::TcpListener;
use tokio::time::Instant;
use tokio_rustls::TlsAcceptor;

use super::{Lane, maker, video};
use crate::app::{App, AppBuilder, AppConfig};
use crate::error::{AppError, AppResult};
use crate::logins::{self, By, Reach, Visitor, Way};
use crate::model::Device;
use crate::testing;

pub(crate) const NAME: &str = "guard";
/// With signs that are written in another way in an address, in XML and in
/// base64.
pub(crate) const PASSWORD: &str = "S3cret&/+p ss%41";
pub(crate) const REALM: &str = "Login to 4F0A1B2C3D4E5F60";

/// What it does to a question that is signed with the right login.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Does {
    Answers,
    /// 200, and inside it says that the login is wrong (as the file of the
    /// make says it does).
    RefusesInside,
    /// 403.
    Forbids,
    /// An error page that repeats the whole question, also in base64.
    Repeats,
    /// Nothing, for ever.
    Hangs,
    /// It hangs up without a word.
    HangsUp,
}

/// One question as it arrived.
#[derive(Clone, Debug)]
pub(crate) struct Heard {
    pub signed: bool,
    pub begun: Instant,
    /// `None` while it is not answered.
    pub ended: Option<Instant>,
}

#[derive(Clone)]
pub(crate) struct Fake(Arc<Inner>);

struct Inner {
    camera: Camera,
    address: SocketAddr,
    tls: Mutex<Option<TlsAcceptor>>,
    does: Mutex<Does>,
    takes: Mutex<Duration>,
    closes: Mutex<bool>,
    says: Mutex<String>,
    /// What it tells everybody, by the path.
    open_to_all: Mutex<HashMap<&'static str, String>>,
    heard: Mutex<Vec<Heard>>,
    connections: AtomicUsize,
    open: AtomicUsize,
}

#[derive(Clone)]
pub(crate) struct Ways {
    pub tls: bool,
    pub realm: &'static str,
    pub lock_after: Option<u32>,
    pub only_basic: bool,
    pub places: usize,
}

impl Default for Ways {
    fn default() -> Ways {
        Ways {
            tls: true,
            realm: REALM,
            lock_after: None,
            only_basic: false,
            places: 32,
        }
    }
}

/// What a device of the make in the tests says of itself.
const FACTS: &str = r#"{"Response":{"ResponseURL":"/LAPI/V1.0/System/DeviceInfo","StatusCode":0,"StatusString":"Succeed","ResponseCode":0,"Data":{"DeviceName":"gate","DeviceModel":"X1","SerialNumber":"1"}}}"#;
const REFUSED: &str = r#"{"Response":{"ResponseURL":"/","StatusCode":11,"StatusString":"Invalid user","ResponseCode":1,"Data":null}}"#;

impl Fake {
    pub async fn start(ways: Ways) -> Fake {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        let itself: Arc<OnceLock<Fake>> = Arc::default();
        let web: Web = {
            let itself = itself.clone();
            Arc::new(move |request| {
                let fake = itself.get().expect("it runs").clone();
                Box::pin(async move { fake.answer(request).await })
            })
        };
        let scene = Scene::new(1, "gate", 320, 192).unwrap();
        let setup = Setup {
            web: Some(web),
            places: ways.places,
            guard: Guard {
                realm: ways.realm.to_string(),
                accounts: vec![(NAME.into(), PASSWORD.into())],
                hashes: if ways.only_basic {
                    Vec::new()
                } else {
                    vec![Algorithm::Md5]
                },
                counted: true,
                basic: ways.only_basic,
                lock: ways.lock_after.map(|after| Lock {
                    after,
                    lasts: Duration::from_secs(600),
                    by_address: true,
                    tells: false,
                }),
            },
            ..Setup::new(Stream::new(scene), chrono::Utc::now())
        };
        let fake = Fake(Arc::new(Inner {
            camera: Camera::new(setup),
            address,
            tls: Mutex::new(ways.tls.then(new_certificate)),
            does: Mutex::new(Does::Answers),
            takes: Mutex::default(),
            closes: Mutex::new(false),
            says: Mutex::new(FACTS.to_string()),
            open_to_all: Mutex::default(),
            heard: Mutex::default(),
            connections: AtomicUsize::new(0),
            open: AtomicUsize::new(0),
        }));
        let _ = itself.set(fake.clone());
        let serving = fake.clone();
        tokio::spawn(async move {
            while let Ok((stream, from)) = listener.accept().await {
                let fake = serving.clone();
                tokio::spawn(async move {
                    let inner = &fake.0;
                    inner.connections.fetch_add(1, Ordering::SeqCst);
                    inner.open.fetch_add(1, Ordering::SeqCst);
                    let from = from.ip().to_string();
                    let tls = inner.tls.lock().clone();
                    match tls {
                        Some(tls) => {
                            if let Ok(stream) = tls.accept(stream).await {
                                inner.camera.serve(stream, &from).await;
                            }
                        }
                        None => inner.camera.serve(stream, &from).await,
                    }
                    inner.open.fetch_sub(1, Ordering::SeqCst);
                });
            }
        });
        fake
    }

    pub fn port(&self) -> u16 {
        self.0.address.port()
    }

    pub fn does(&self, what: Does) {
        *self.0.does.lock() = what;
    }

    /// How long it thinks about every signed question.
    pub fn takes(&self, time: Duration) {
        *self.0.takes.lock() = time;
    }

    /// An answer to this path for whoever asks.
    pub fn tells_everybody(&self, path: &'static str, body: &str) {
        self.0.open_to_all.lock().insert(path, body.to_string());
    }

    pub fn closes_after_each_answer(&self) {
        *self.0.closes.lock() = true;
    }

    /// Another answer to every question.
    pub fn says(&self, body: &str) {
        *self.0.says.lock() = body.to_string();
    }

    /// As after a reset: the same device with another certificate.
    pub fn changes_its_certificate(&self) {
        *self.0.tls.lock() = Some(new_certificate());
    }

    pub fn speaks_tls(&self) -> bool {
        self.0.tls.lock().is_some()
    }

    pub fn speaks_in_clear_from_now_on(&self) {
        *self.0.tls.lock() = None;
    }

    pub fn camera(&self) -> &Camera {
        &self.0.camera
    }

    /// Wrong tries, as the device counts them.
    pub fn wrong_tries(&self) -> u32 {
        let camera = &self.0.camera;
        camera.wrong_tries("127.0.0.1") + camera.wrong_tries(NAME)
    }

    pub fn heard(&self) -> Vec<Heard> {
        self.0.heard.lock().clone()
    }

    pub fn signed(&self) -> usize {
        self.heard().iter().filter(|one| one.signed).count()
    }

    pub fn connections(&self) -> usize {
        self.0.connections.load(Ordering::SeqCst)
    }

    pub fn open_connections(&self) -> usize {
        self.0.open.load(Ordering::SeqCst)
    }

    async fn answer(&self, request: Request) -> Answer {
        let signed = request
            .lines
            .iter()
            .any(|(name, _)| name == "authorization");
        let number = {
            let mut heard = self.0.heard.lock();
            heard.push(Heard {
                signed,
                begun: Instant::now(),
                ended: None,
            });
            heard.len() - 1
        };
        let told = self.0.open_to_all.lock().get(&*request.path).cloned();
        let asks_the_clock =
            String::from_utf8_lossy(&request.body).contains("GetSystemDateAndTime");
        let verdict = if told.is_some() || asks_the_clock {
            None
        } else {
            Some(self.0.camera.judge(&request))
        };
        let (status, lines, body) = match verdict {
            None => (200, String::new(), told.unwrap_or_else(clock)),
            Some(verdict) => match verdict {
                Verdict::Welcome => self.welcome(&request).await,
                Verdict::Refused(ways) => {
                    let lines = ways
                        .iter()
                        .map(|way| format!("WWW-Authenticate: {way}\r\n"))
                        .collect();
                    (401, lines, "<html>no</html>".to_string())
                }
                Verdict::Locked(_) => (401, String::new(), String::new()),
            },
        };
        self.0.heard.lock()[number].ended = Some(Instant::now());
        let closes = *self.0.closes.lock();
        let connection = if closes { "close" } else { "keep-alive" };
        Answer {
            bytes: format!(
                "HTTP/1.1 {status} X\r\n{lines}Connection: {connection}\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
                body.len()
            )
            .into_bytes(),
            then: if closes || status == 0 {
                Then::Close
            } else {
                Then::Stay
            },
        }
    }

    async fn welcome(&self, request: &Request) -> (u16, String, String) {
        let takes = *self.0.takes.lock();
        tokio::time::sleep(takes).await;
        let says = self.0.says.lock().clone();
        let does = *self.0.does.lock();
        match does {
            Does::Answers => (200, String::new(), says),
            Does::RefusesInside => (200, String::new(), REFUSED.to_string()),
            Does::Forbids => (403, String::new(), String::new()),
            Does::Hangs => std::future::pending().await,
            // No status line: the client hears nothing it could take for one.
            Does::HangsUp => (0, String::new(), String::new()),
            Does::Repeats => {
                use base64::Engine as _;
                let all: String = request
                    .lines
                    .iter()
                    .map(|(name, line)| format!("{name}: {}; ", String::from_utf8_lossy(line)))
                    .collect();
                let coded =
                    base64::engine::general_purpose::STANDARD.encode(format!("{NAME}:{PASSWORD}"));
                (
                    500,
                    format!("Location: /again?as={coded}\r\n"),
                    format!(
                        "could not answer {} {all} for {NAME}:{PASSWORD} ({coded}) ({})",
                        request.path,
                        PASSWORD
                            .replace('%', "%25")
                            .replace('&', "%26")
                            .replace('/', "%2F")
                            .replace('+', "%2B")
                            .replace(' ', "%20"),
                    ),
                )
            }
        }
    }
}

fn envelope(body: &str) -> String {
    format!(
        "<s:Envelope xmlns:s=\"http://www.w3.org/2003/05/soap-envelope\"><s:Body>{body}</s:Body></s:Envelope>"
    )
}

/// What it is, over the open standard.
pub(crate) fn information() -> String {
    envelope(
        "<d:GetDeviceInformationResponse xmlns:d=\"http://www.onvif.org/ver10/device/wsdl\"><d:Manufacturer>Some</d:Manufacturer><d:Model>X1</d:Model><d:FirmwareVersion>1</d:FirmwareVersion><d:SerialNumber>1</d:SerialNumber><d:HardwareId>1</d:HardwareId></d:GetDeviceInformationResponse>",
    )
}

fn clock() -> String {
    use chrono::{Datelike, Timelike};
    let now = chrono::Utc::now();
    envelope(&format!(
        "<d:GetSystemDateAndTimeResponse xmlns:d=\"http://www.onvif.org/ver10/device/wsdl\" xmlns:t=\"http://www.onvif.org/ver10/schema\"><d:SystemDateAndTime><t:DateTimeType>NTP</t:DateTimeType><t:UTCDateTime><t:Time><t:Hour>{}</t:Hour><t:Minute>{}</t:Minute><t:Second>{}</t:Second></t:Time><t:Date><t:Year>{}</t:Year><t:Month>{}</t:Month><t:Day>{}</t:Day></t:Date></t:UTCDateTime></d:SystemDateAndTime></d:GetSystemDateAndTimeResponse>",
        now.hour(),
        now.minute(),
        now.second(),
        now.year(),
        now.month(),
        now.day()
    ))
}

fn new_certificate() -> TlsAcceptor {
    let made = rcgen::generate_simple_self_signed(vec!["camera".to_string()]).unwrap();
    let key = PrivateKeyDer::from(PrivatePkcs8KeyDer::from(made.signing_key.serialize_der()));
    let config = rustls::ServerConfig::builder_with_provider(Arc::new(
        rustls::crypto::ring::default_provider(),
    ))
    .with_safe_default_protocol_versions()
    .unwrap()
    .with_no_client_auth()
    .with_single_cert(vec![made.cert.der().clone()], key)
    .unwrap();
    TlsAcceptor::from(Arc::new(config))
}

pub(crate) fn app() -> App {
    testing::builder().build()
}

/// The same data directory again, as after a restart.
pub(crate) fn app_at(path: &std::path::Path) -> App {
    let mut builder = AppBuilder::new(AppConfig::at(path)).unwrap();
    crate::init(&mut builder);
    builder.build()
}

pub(crate) async fn credential(app: &App, name: &str, password: &str) -> String {
    let made = app
        .rpc(
            "credentials.create",
            json!({"name": name, "username": NAME, "password": password}),
        )
        .await
        .unwrap();
    made["id"].as_str().unwrap().to_string()
}

/// A camera of a shipped make at this address, with this login.
pub(crate) async fn device(
    app: &App,
    name: &str,
    profile: &str,
    credential: Option<&str>,
) -> Device {
    let made = app
        .rpc(
            "devices.create",
            json!({"name": name, "address": "127.0.0.1", "profile": profile, "credential_id": credential, "transport": "none"}),
        )
        .await
        .unwrap();
    crate::inventory::get(app, made["id"].as_str().unwrap()).unwrap()
}

/// `logins.try`, as a person does it.
pub(crate) async fn by_hand(
    app: &App,
    fake: &Fake,
    device: &Device,
    more: Value,
) -> AppResult<Value> {
    let mut params = json!({"device_id": device.id, "port": fake.port()});
    let all = params.as_object_mut().unwrap();
    for (name, value) in more.as_object().unwrap() {
        all.insert(name.clone(), value.clone());
    }
    app.rpc("logins.try", params).await
}

pub(crate) fn reason(err: &AppError) -> &str {
    err.details
        .as_ref()
        .and_then(|details| details["reason"].as_str())
        .unwrap_or_default()
}

/// What the program asks by itself, or for a person who is using the device:
/// the first question of its make, with a login out of the vault.
pub(crate) async fn ask(
    app: &App,
    fake: &Fake,
    device: &Device,
    credential: &str,
    by: By,
    lane: Lane,
) -> Result<maker::Said, AppError> {
    let make = logins::make_of(app, device).expect("it is of a make");
    let login = logins::from_vault(app, credential, Way::Web.list(Some(&make)))?;
    let visitor = Visitor {
        device: device.clone(),
        make: Some(make.clone()),
        way: Way::Web,
        by,
        lane,
        this_one: false,
    };
    let question = maker::first_question(&make).expect("its make says what to ask first");
    let reach = Reach {
        tls: fake.speaks_tls(),
        port: fake.port(),
    };
    maker::read(app, &visitor, &make, Some(login), &question, Some(reach))
        .await
        .map_err(|failed| failed.explain(&visitor))
}

/// The same by itself, as a poller does.
pub(crate) async fn poll(
    app: &App,
    fake: &Fake,
    device: &Device,
    credential: &str,
) -> Result<maker::Said, AppError> {
    ask(app, fake, device, credential, By::Itself, Lane::Question).await
}

pub(crate) async fn watch(
    app: &App,
    fake: &Fake,
    device: &Device,
    credential: &str,
    by: By,
) -> AppResult<nocturne_video::Session> {
    let make = logins::make_of(app, device);
    let login = logins::from_vault(app, credential, Way::Rtsp.list(make.as_deref()))?;
    let visitor = Visitor {
        device: device.clone(),
        make,
        way: Way::Rtsp,
        by,
        lane: Lane::Stream,
        this_one: false,
    };
    let reach = Reach {
        tls: fake.speaks_tls(),
        port: fake.port(),
    };
    let (session, _) = video::open(app, &visitor, Some(&login), reach, "/media/video1").await?;
    Ok(session)
}

/// Waits for something the other side does in its own time.
pub(crate) async fn until(mut done: impl FnMut() -> bool) {
    let started = Instant::now();
    while !done() {
        assert!(started.elapsed() < Duration::from_secs(20), "it never came");
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

/// What is known of the login of a device, the row of its own accounts.
pub(crate) async fn state_of(app: &App, device: &Device) -> Value {
    let rows = app
        .rpc("logins.state", json!({"device_ids": [device.id]}))
        .await
        .unwrap();
    rows.as_array()
        .unwrap()
        .iter()
        .find(|row| row["list"] == "device" && !row["credential_id"].is_null())
        .cloned()
        .unwrap_or(Value::Null)
}
