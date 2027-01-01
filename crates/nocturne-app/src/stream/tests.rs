use std::net::IpAddr;
use std::sync::Arc;
use std::time::Duration;

use nocturne_onvif::Secrets;
use pretty_assertions::assert_eq;
use serde_json::json;
use tokio::time::{Instant, timeout};
use zeroize::Zeroizing;

use super::testkit::*;
use super::wire::Request;
use super::{ByteStream, Lane, http, stream};
use crate::app::App;
use crate::connect::{AskTo, ConnectState, SimConnector};
use crate::error::{AppError, AppResult};
use crate::logins::{self, By, Reach, Visitor, Way};
use crate::model::{Device, LabRef};
use crate::testing::FakeSim;

/// A camera whose login was tried once by a person.
async fn met(ways: Ways, profile: &str) -> (App, Fake, Device, String) {
    let app = app();
    let fake = Fake::start(ways).await;
    let login = credential(&app, "cameras", PASSWORD).await;
    let device = device(&app, "gate", profile, Some(&login)).await;
    let tried = by_hand(&app, &fake, &device, json!({"http": !fake.speaks_tls()}))
        .await
        .unwrap();
    assert_eq!(tried["ended"], "worked", "{tried}");
    (app, fake, device, login)
}

/// How many questions were open at the same moment.
fn at_once(heard: &[Heard]) -> usize {
    let end = |one: &Heard| one.ended.unwrap_or_else(Instant::now);
    heard
        .iter()
        .map(|one| {
            heard
                .iter()
                .filter(|other| other.begun <= one.begun && end(other) > one.begun)
                .count()
        })
        .max()
        .unwrap_or(0)
}

#[tokio::test]
async fn a_question_waits_for_the_one_before_it() {
    let (app, fake, device, login) = met(Ways::default(), "uniview_camera").await;
    fake.takes(Duration::from_millis(120));
    let before = fake.heard().len();
    let all = (0..3).map(|_| poll(&app, &fake, &device, &login));
    for said in futures::future::join_all(all).await {
        said.unwrap();
    }
    let heard = fake.heard()[before..].to_vec();
    assert_eq!(
        heard.len(),
        3,
        "the connection is kept, so nothing is asked twice"
    );
    assert_eq!(at_once(&heard), 1);
    for pair in heard.windows(2) {
        let pause = pair[1].begun - pair[0].ended.unwrap();
        assert!(pause >= Duration::from_millis(95), "{pause:?} between two");
    }
}

#[tokio::test]
async fn no_more_questions_at_once_than_its_file_allows() {
    let (app, fake, mut device, login) = met(Ways::default(), "uniview_camera").await;
    crate::profiles::save(
        &app,
        "id: quick_camera\nname: Quick camera\nkind: camera\nextends: uniview_camera\ndetect: {identity: {builder: uniview, kind: [camera]}}\nmaturity: community\napi:\n  pace: {at_once: 2, gap_ms: 0, answer_s: 10, answer_kib: 64}\n",
    )
    .unwrap();
    device.profile = "quick_camera".into();
    fake.takes(Duration::from_millis(150));
    let before = fake.heard().len();
    let all = || (0..5).map(|_| poll(&app, &fake, &device, &login));
    // While three tries are assumed, two questions and a stream at the moment
    // the password is changed could be all three.
    for said in futures::future::join_all(all()).await {
        said.unwrap();
    }
    // What is asked without a login costs nothing and waits for nothing.
    let signed = |from: usize| -> Vec<Heard> {
        let heard = fake.heard().split_off(from);
        heard.into_iter().filter(|one| one.signed).collect()
    };
    assert_eq!(at_once(&signed(before)), 1);

    let lock = logins::Lock {
        enabled: true,
        tries: Some(5),
        minutes: Some(5),
        forgets_s: None,
        read_at: 1,
    };
    logins::lock_was_read(&app, &device.id, lock).unwrap();
    let before = fake.heard().len();
    for said in futures::future::join_all(all()).await {
        said.unwrap();
    }
    assert_eq!(at_once(&signed(before)), 2);
}

#[tokio::test]
async fn a_stream_never_waits_for_a_question() {
    let (app, fake, device, login) = met(Ways::default(), "uniview_camera").await;
    fake.does(Does::Hangs);
    let question = {
        let (app, fake, device, login) = (app.clone(), fake.clone(), device.clone(), login.clone());
        tokio::spawn(async move { poll(&app, &fake, &device, &login).await.map(|_| ()) })
    };
    until(|| {
        fake.heard()
            .last()
            .is_some_and(|one| one.signed && one.ended.is_none())
    })
    .await;
    let session = timeout(
        Duration::from_secs(3),
        watch(&app, &fake, &device, &login, By::Itself),
    )
    .await
    .expect("the stream opens beside the question that hangs")
    .unwrap();
    assert_eq!(session.tracks().len(), 1);
    question.abort();
}

#[tokio::test]
async fn a_stop_is_sent_while_a_question_hangs() {
    let (app, fake, device, login) = met(Ways::default(), "uniview_camera").await;
    fake.does(Does::Hangs);
    let question = {
        let (app, fake, device, login) = (app.clone(), fake.clone(), device.clone(), login.clone());
        tokio::spawn(async move { poll(&app, &fake, &device, &login).await.map(|_| ()) })
    };
    until(|| {
        fake.heard()
            .last()
            .is_some_and(|one| one.signed && one.ended.is_none())
    })
    .await;
    fake.does(Does::Answers);
    // The lane is taken, and so is the place of the only try that is open.
    timeout(
        Duration::from_secs(3),
        ask(&app, &fake, &device, &login, By::Using, Lane::Now),
    )
    .await
    .expect("a stop waits for nobody")
    .unwrap();
    question.abort();
}

#[tokio::test]
async fn a_recorder_gives_sixteen_streams_while_it_is_asked() {
    let (app, fake, device, login) = met(Ways::default(), "uniview_recorder").await;
    let make = logins::make_of(&app, &device);
    let open = || {
        stream(
            &app,
            &device,
            make.as_ref(),
            fake.port(),
            true,
            Lane::Stream,
        )
    };
    let mut streams = Vec::new();
    for _ in 0..16 {
        streams.push(open().await.unwrap());
    }
    timeout(Duration::from_secs(3), poll(&app, &fake, &device, &login))
        .await
        .expect("the question goes beside them")
        .unwrap();
    let full = open().await.unwrap_err();
    assert_eq!((full.code, reason(&full)), ("conflict", "full"));
    streams.pop();
    open()
        .await
        .expect("the place of one that ended is free again");
}

#[tokio::test]
async fn the_last_stream_of_a_camera_is_left_for_its_recorder() {
    let (app, fake, device, _) = met(Ways::default(), "uniview_camera").await;
    let make = logins::make_of(&app, &device);
    let most = make.as_ref().unwrap().limits.streams.unwrap();
    let mut streams = Vec::new();
    for _ in 1..most {
        let open = stream(
            &app,
            &device,
            make.as_ref(),
            fake.port(),
            true,
            Lane::Stream,
        );
        streams.push(open.await.unwrap());
    }
    let one_more = stream(
        &app,
        &device,
        make.as_ref(),
        fake.port(),
        true,
        Lane::Stream,
    );
    assert_eq!(reason(&one_more.await.unwrap_err()), "full");
}

/// A camera has a few connections in all, and the next one to want one is the
/// recorder.
#[tokio::test]
async fn a_connection_nobody_uses_is_closed_after_five_seconds() {
    let (app, fake, device, login) = met(Ways::default(), "uniview_camera").await;
    poll(&app, &fake, &device, &login).await.unwrap();
    assert_eq!(fake.connections(), 1, "the one before was used again");
    assert_eq!(fake.open_connections(), 1);
    until(|| fake.open_connections() == 0).await;
}

/// Some hang up after each answer, with or without saying so.
#[tokio::test]
async fn a_device_that_hangs_up_after_each_answer_is_asked_over_a_new_connection() {
    let (app, fake, device, login) = met(Ways::default(), "uniview_camera").await;
    fake.closes_after_each_answer();
    for _ in 0..3 {
        poll(&app, &fake, &device, &login).await.unwrap();
    }
    assert_eq!(fake.wrong_tries(), 0);
    assert!(fake.connections() > 3);
}

#[tokio::test]
async fn https_never_falls_back_to_http_by_itself() {
    let app = app();
    let fake = Fake::start(Ways {
        tls: false,
        ..Ways::default()
    })
    .await;
    let login = credential(&app, "cameras", PASSWORD).await;
    let device = device(&app, "gate", "uniview_camera", Some(&login)).await;

    let err = by_hand(&app, &fake, &device, json!({})).await.unwrap_err();
    assert_eq!(reason(&err), "no_https", "{err:?}");
    assert_eq!(fake.heard().len(), 0, "nothing was asked in clear");

    // A person says so, and from then on it is known.
    let tried = by_hand(&app, &fake, &device, json!({"http": true}))
        .await
        .unwrap();
    assert_eq!(
        (&tried["ended"], &tried["reached"]["tls"]),
        (&json!("worked"), &json!(false))
    );
    let again = app
        .rpc("logins.try", json!({"device_id": device.id}))
        .await
        .unwrap();
    assert_eq!(again["reached"], tried["reached"]);
}

/// A camera of ten years ago is not broken, and what HTTP means instead is said
/// before anybody presses the button.
#[tokio::test]
async fn a_device_with_tls_of_its_time_is_not_called_broken() {
    use tokio::io::AsyncWriteExt;
    let app = app();
    let login = credential(&app, "cameras", PASSWORD).await;
    let device = device(&app, "gate", "uniview_camera", Some(&login)).await;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let old = tokio::spawn(async move {
        loop {
            let (mut io, _) = listener.accept().await.unwrap();
            // "Not this version of the protocol."
            io.write_all(&[21, 3, 1, 0, 2, 2, 70]).await.unwrap();
            // Until the other side has read it and goes.
            let _ = tokio::io::copy(&mut io, &mut tokio::io::sink()).await;
        }
    });
    let params = json!({"device_id": device.id, "port": port});
    let err = app.rpc("logins.try", params).await.unwrap_err();
    old.abort();
    assert_eq!((err.code, reason(&err)), ("tls", "no_https"));
    assert_eq!(
        err.message,
        format!(
            "`gate` answers over HTTPS on port {port}, and only with encryption that is too old: \
             TLS 1.0 or 1.1, or ciphers of that time, which can be broken and which Nocturne does not speak. \
             Nothing is wrong with the device; newer firmware often brings newer TLS. Nothing was sent. \
             It can be asked over HTTP instead: the password stays hidden there, and everything else can be read on the way"
        )
    );
}

/// The one that was reached over HTTPS is not asked in clear because its
/// encrypted port is silent today: that is what somebody in between would do.
#[tokio::test]
async fn a_device_known_over_https_is_not_asked_in_clear_when_that_is_silent() {
    let (app, fake, device, login) = met(Ways::default(), "uniview_camera").await;
    fake.speaks_in_clear_from_now_on();
    until(|| fake.open_connections() == 0).await;
    let before = fake.heard().len();
    let asked = app.rpc("logins.try", json!({"device_id": device.id})).await;
    assert!(asked.is_err(), "{asked:?}");
    assert_eq!(fake.heard().len(), before);
    drop(login);
}

#[tokio::test]
async fn a_password_in_clear_needs_a_yes_for_this_device() {
    let app = app();
    let ways = Ways {
        only_basic: true,
        ..Ways::default()
    };
    let (fake, other) = (Fake::start(ways.clone()).await, Fake::start(ways).await);
    let login = credential(&app, "cameras", PASSWORD).await;
    let gate = device(&app, "gate", "uniview_camera", Some(&login)).await;
    let yard = device(&app, "yard", "uniview_camera", Some(&login)).await;

    for device in [&gate, &yard] {
        let err = by_hand(&app, &fake, device, json!({})).await.unwrap_err();
        assert_eq!((err.code, reason(&err)), ("forbidden", "only_basic"));
    }
    assert_eq!(fake.signed(), 0, "also inside TLS the password stays here");

    app.rpc("logins.allow", json!({"device_id": gate.id, "basic": true}))
        .await
        .unwrap();
    let tried = by_hand(&app, &fake, &gate, json!({})).await.unwrap();
    assert_eq!(tried["ended"], "worked");
    // The yes was for that one.
    let err = by_hand(&app, &other, &yard, json!({})).await.unwrap_err();
    assert_eq!(reason(&err), "only_basic");

    app.rpc(
        "logins.allow",
        json!({"device_id": gate.id, "basic": false}),
    )
    .await
    .unwrap();
    let before = fake.signed();
    let err = by_hand(&app, &fake, &gate, json!({})).await.unwrap_err();
    assert_eq!((reason(&err), fake.signed()), ("only_basic", before));
}

/// Everything this program would write into its log.
#[derive(Clone, Default)]
struct Log(Arc<parking_lot::Mutex<Vec<u8>>>);

impl std::io::Write for Log {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.lock().extend_from_slice(bytes);
        Ok(bytes.len())
    }

    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[tokio::test]
async fn what_a_device_repeats_of_our_secret_is_taken_out() {
    let log = Log::default();
    let _written = tracing::subscriber::set_default(
        tracing_subscriber::fmt()
            .with_max_level(tracing::Level::TRACE)
            .with_writer({
                let log = log.clone();
                move || log.clone()
            })
            .finish(),
    );
    let (app, fake, device, login) = met(Ways::default(), "uniview_camera").await;
    let mut events = app.subscribe();
    fake.does(Does::Repeats);
    let said = poll(&app, &fake, &device, &login).await.unwrap();
    let tried = by_hand(&app, &fake, &device, json!({})).await.unwrap();
    assert_eq!(tried["ended"], "unclear", "{tried}");

    let mut everything = format!("{:?} {tried}", said.heard.why);
    assert!(everything.contains("could not answer"), "{everything}");
    while let Ok(event) = events.try_recv() {
        everything += &event.payload.to_string();
    }
    let log = String::from_utf8(log.0.lock().clone()).unwrap();
    // It is the log of these very questions.
    assert!(log.contains("uniview_camera/who"), "{log}");
    assert!(
        !log.contains("/LAPI"),
        "the line of a request stands in it: {log}"
    );
    everything += &log;
    let coded = {
        use base64::Engine as _;
        base64::engine::general_purpose::STANDARD.encode(format!("{NAME}:{PASSWORD}"))
    };
    for secret in [PASSWORD, "S3cret%26%2F%2Bp%20ss%2541", &coded] {
        assert!(!everything.contains(secret), "{secret} in {everything}");
    }
    // Nor the answer to the challenge, which can be tried against a list of
    // passwords at leisure.
    assert!(
        !everything.contains("response=\"") || everything.contains("response=\"***"),
        "{everything}"
    );
}

/// What is shown of an answer is cut short, and could hide that a secret stood
/// further on in it: here the whole answer is looked at, as the next reader of
/// it gets it.
#[tokio::test]
async fn a_whole_answer_is_handed_on_without_our_secrets() {
    let (app, fake, device, login) = met(Ways::default(), "uniview_camera").await;
    fake.does(Does::Repeats);
    let make = logins::make_of(&app, &device);
    let login = logins::from_vault(&app, &login, Way::Web.list(make.as_deref())).unwrap();
    let visitor = Visitor {
        device,
        make,
        way: Way::Web,
        by: By::Itself,
        lane: Lane::Question,
        this_one: false,
    };
    let question = http::Ask {
        request: Request {
            name: "who".into(),
            verb: "GET",
            line: Zeroizing::new("/who?key=Another-0ne".into()),
            kind: None,
            body: Zeroizing::default(),
            say_empty: false,
        },
        login: Some(login),
        open: false,
        inside: None,
        patience: Duration::from_secs(5),
        most: 64 * 1024,
        secrets: Secrets::none().with("Another-0ne"),
        judge: Arc::new(|_| http::Verdict::Unclear),
        reach: Some(Reach {
            tls: fake.speaks_tls(),
            port: fake.port(),
        }),
    };
    let Ok(answered) = http::ask(&app, &visitor, question).await else {
        panic!("it answered");
    };
    assert!(answered.signed);
    let body = String::from_utf8(answered.reply.body).unwrap();
    let location = answered.reply.location.unwrap();
    assert!(body.contains("could not answer"), "{body}");
    assert!(location.starts_with("/again?as="), "{location}");
    let coded = {
        use base64::Engine as _;
        base64::engine::general_purpose::STANDARD.encode(format!("{NAME}:{PASSWORD}"))
    };
    for said in [&body, &location] {
        for secret in [
            PASSWORD,
            "S3cret%26%2F%2Bp%20ss%2541",
            &coded,
            "Another-0ne",
        ] {
            assert!(!said.contains(secret), "{secret} in {said}");
        }
    }
    assert!(body.contains("response=\"***"), "{body}");
}

#[tokio::test]
async fn a_connection_into_a_lab_without_a_lab_says_not_in_this_build() {
    let app = app();
    let in_a_lab = Device {
        id: "sim".into(),
        name: "sim camera".into(),
        address: "10.0.0.7".into(),
        lab: Some(LabRef {
            lab_id: "lab".into(),
            node: "cam".into(),
        }),
        ..Device::default()
    };
    let open = || stream(&app, &in_a_lab, None, 80, false, Lane::Question);
    // No lab in the build at all, and one that knows command lines only.
    for connector in [None, Some(FakeSim { devices: vec![] })] {
        if let Some(connector) = connector {
            app.state::<ConnectState>()
                .set_sim_connector(Arc::new(connector));
        }
        let err = open().await.unwrap_err();
        assert!(err.message.contains("not in this build"), "{err:?}");
    }
    let questions = FakeSim { devices: vec![] };
    let err = questions
        .ask(&app, "lab", AskTo::Everybody, 3702, b"?", 1)
        .await
        .unwrap_err();
    assert!(err.message.contains("not in this build"));
}

/// What the lab will hand in: bytes of a device that is nowhere on a network.
struct OneCamera(Fake);

#[async_trait::async_trait]
impl SimConnector for OneCamera {
    async fn open(
        &self,
        _: &App,
        _: &LabRef,
        _: u16,
        _: u16,
    ) -> AppResult<nocturne_transport::Connection> {
        Err(AppError::not_found("a console"))
    }

    async fn stream(
        &self,
        _: &App,
        lab_id: &str,
        to: IpAddr,
        port: u16,
        tls: bool,
    ) -> AppResult<ByteStream> {
        assert_eq!((lab_id, to.to_string().as_str()), ("lab", "10.0.0.7"));
        assert_eq!((port, tls), (self.0.port(), true));
        let io = tokio::net::TcpStream::connect(("127.0.0.1", port)).await;
        Ok(ByteStream::over(io.unwrap()))
    }
}

/// It goes through the same door: the certificate of the simulated device is
/// judged, its login counted.
#[tokio::test]
async fn a_device_in_a_lab_is_signed_in_to_like_any_other() {
    let app = app();
    let fake = Fake::start(Ways::default()).await;
    app.state::<ConnectState>()
        .set_sim_connector(Arc::new(OneCamera(fake.clone())));
    let login = credential(&app, "cameras", PASSWORD).await;
    let made = app
        .rpc(
            "devices.create",
            json!({"name": "sim", "address": "10.0.0.7", "profile": "uniview_camera", "credential_id": login, "lab": {"lab_id": "lab", "node": "cam"}}),
        )
        .await
        .unwrap();
    let device = crate::inventory::get(&app, made["id"].as_str().unwrap()).unwrap();
    let tried = by_hand(&app, &fake, &device, json!({})).await.unwrap();
    assert_eq!(tried["ended"], "worked");
    assert!(tried["certificate"]["sha256"].is_string(), "{tried}");
    fake.changes_its_certificate();
    until(|| fake.open_connections() == 0).await;
    let err = by_hand(&app, &fake, &device, json!({})).await.unwrap_err();
    assert_eq!(err.code, "certificate");
}

/// A jump host as OpenSSH is one: it lets people in by password and connects
/// where they ask it to.
mod jump {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use russh::server::{self, Auth, ChannelOpenHandle, Msg, Server as _, Session};
    use russh::{Channel, ChannelOpenFailure};

    #[derive(Clone, Default)]
    pub struct Jump {
        pub asked: Arc<AtomicUsize>,
    }

    impl server::Server for Jump {
        type Handler = Jump;
        fn new_client(&mut self, _: Option<std::net::SocketAddr>) -> Jump {
            self.clone()
        }
    }

    impl server::Handler for Jump {
        type Error = russh::Error;

        async fn auth_password(
            &mut self,
            user: &str,
            password: &str,
        ) -> Result<Auth, russh::Error> {
            Ok(if (user, password) == ("op", "hop") {
                Auth::Accept
            } else {
                Auth::reject()
            })
        }

        async fn channel_open_direct_tcpip(
            &mut self,
            channel: Channel<Msg>,
            host: &str,
            port: u32,
            _: &str,
            _: u32,
            reply: ChannelOpenHandle,
            _: &mut Session,
        ) -> Result<(), russh::Error> {
            self.asked.fetch_add(1, Ordering::SeqCst);
            let to = (host.to_string(), u16::try_from(port).unwrap());
            tokio::spawn(async move {
                match tokio::net::TcpStream::connect(to).await {
                    Ok(mut target) => {
                        reply.accept().await;
                        let mut tunnel = channel.into_stream();
                        let _ = tokio::io::copy_bidirectional(&mut tunnel, &mut target).await;
                    }
                    Err(_) => reply.reject(ChannelOpenFailure::ConnectFailed).await,
                }
            });
            Ok(())
        }
    }

    impl Jump {
        pub async fn start(&self) -> u16 {
            let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
            let port = listener.local_addr().unwrap().port();
            let key = russh::keys::PrivateKey::random(
                &mut russh::keys::key::safe_rng(),
                russh::keys::Algorithm::Ed25519,
            )
            .unwrap();
            let config = Arc::new(server::Config {
                keys: vec![key],
                ..server::Config::default()
            });
            let mut itself = self.clone();
            tokio::spawn(async move { itself.run_on_socket(config, &listener).await });
            port
        }
    }
}

#[tokio::test]
async fn a_stream_goes_through_the_jump_host_of_its_device() {
    let app = app();
    let fake = Fake::start(Ways::default()).await;
    let jump = jump::Jump::default();
    let port = jump.start().await;
    let hop = app
        .rpc(
            "credentials.create",
            json!({"name": "jump", "username": "op", "password": "hop"}),
        )
        .await
        .unwrap();
    let host = app
        .rpc(
            "devices.create",
            json!({"name": "bastion", "address": "127.0.0.1", "port": port, "profile": "linux", "credential_id": hop["id"]}),
        )
        .await
        .unwrap();
    let login = credential(&app, "cameras", PASSWORD).await;
    let made = app
        .rpc(
            "devices.create",
            json!({"name": "gate", "address": "localhost", "profile": "uniview_camera", "credential_id": login, "transport": "none", "jump_device_id": host["id"]}),
        )
        .await
        .unwrap();
    let device = crate::inventory::get(&app, made["id"].as_str().unwrap()).unwrap();

    let tried = by_hand(&app, &fake, &device, json!({})).await.unwrap();
    assert_eq!(tried["ended"], "worked", "{tried}");
    let through = |jump: &jump::Jump| jump.asked.load(std::sync::atomic::Ordering::SeqCst);
    let questions = through(&jump);
    assert!(questions >= 1, "the question went through it");
    let session = watch(&app, &fake, &device, &login, By::Itself)
        .await
        .unwrap();
    assert_eq!(through(&jump), questions + 1);
    session.close().await;

    // A jump host that refuses us says nothing about the camera behind it.
    app.rpc(
        "credentials.update",
        json!({"id": hop["id"], "password": "wrong"}),
    )
    .await
    .unwrap();
    until(|| fake.open_connections() == 0).await;
    let err = by_hand(&app, &fake, &device, json!({})).await.unwrap_err();
    assert_eq!(reason(&err), "jump_host", "{err:?}");
    assert_eq!(fake.wrong_tries(), 0);
    let state = app
        .rpc("logins.state", json!({"device_ids": [device.id]}))
        .await
        .unwrap();
    assert_eq!(
        (&state[0]["word"], &state[0]["tries"]),
        (&json!("worked"), &json!(0))
    );
}
