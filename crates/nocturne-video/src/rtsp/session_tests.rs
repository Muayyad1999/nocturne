//! The session against the camera beside it. Time stands still while nobody
//! has anything to do, so a minute of a stream takes a moment.

use std::sync::{Arc, Mutex};

use chrono::{DateTime, TimeDelta, TimeZone, Utc};
use tokio::io::{AsyncReadExt, AsyncWriteExt, DuplexStream, duplex};
use tokio::time::sleep;

use nocturne_transport::digest::Algorithm;

use super::*;
use crate::Kind;
use crate::camera::{Camera, Coding, Fault, Guard, Large, Lock, Setup, Stream, h264};
use crate::rtsp::reader::UNDER_WAY;
use crate::testkit::{Eye, small};

const H264: Coding = Coding::H264(h264::Says::InOrder);

fn noon() -> DateTime<Utc> {
    Utc.with_ymd_and_hms(2026, 12, 25, 12, 0, 0).unwrap()
}

/// A camera with a small picture, a whole one every second.
fn stream(coding: Coding) -> Stream {
    Stream {
        coding,
        every: 25,
        ..Stream::new(small())
    }
}

fn camera(coding: Coding) -> Camera {
    Camera::new(Setup::new(stream(coding), noon()))
}

fn guarded(guard: Guard) -> Camera {
    Camera::new(Setup {
        guard: Guard {
            accounts: vec![("operator".to_owned(), "Winter 26".to_owned())],
            ..guard
        },
        ..Setup::new(stream(Coding::Jpeg), noon())
    })
}

fn connect(camera: &Camera) -> DuplexStream {
    let (near, far) = duplex(256 * 1024);
    let camera = camera.clone();
    tokio::spawn(async move { camera.serve(far, "198.51.100.7").await });
    near
}

fn ask() -> Ask {
    let (url, _) = Address::take_apart("rtsp://192.0.2.64/live/1?profile=2").unwrap();
    Ask::new(url)
}

fn with(name: &str, password: &str) -> Ask {
    Ask {
        login: Some(Login::new(name, password)),
        ..ask()
    }
}

async fn playing(camera: &Camera, ask: Ask) -> Session {
    let mut session = open(connect(camera), ask).await.unwrap();
    session.play(Play::default()).await.unwrap();
    session
}

/// The next picture, whatever sound comes before it.
async fn picture(session: &mut Session) -> Unit {
    loop {
        let unit = session.next().await.expect("the stream goes on").unwrap();
        if is_picture(unit.kind) {
            return unit;
        }
    }
}

/// How it ends, after so many pictures at most.
async fn end(session: &mut Session, most: usize) -> (usize, Option<Error>) {
    let mut pictures = 0;
    loop {
        // By the clock of the test, which costs none of ours.
        let next = tokio::time::timeout(Duration::from_secs(600), session.next());
        match next.await.expect("something happens, or it ends") {
            Some(Ok(unit)) => pictures += usize::from(is_picture(unit.kind)),
            Some(Err(error)) => {
                assert!(session.next().await.is_none(), "told once");
                return (pictures, Some(error));
            }
            None => return (pictures, None),
        }
        if pictures >= most {
            return (pictures, None);
        }
    }
}

#[tokio::test(start_paused = true)]
async fn what_the_camera_films_arrives_in_every_coding() {
    for (coding, name) in [
        (Coding::Jpeg, "jpeg"),
        (H264, "avc1.42E01E"),
        (Coding::H264(h264::Says::Nothing), "avc1.42E01E"),
        (Coding::H265, "hvc1.1.6.L93.B0"),
    ] {
        let camera = camera(coding);
        let mut session = playing(&camera, ask()).await;
        let mut eye = Eye::default();
        let mut before: Option<(u32, i64)> = None;
        for number in 0..60 {
            let unit = picture(&mut session).await;
            let painted = eye.reads(&unit).unwrap();
            assert!(painted.lab);
            assert_eq!(painted.camera, 12);
            assert_eq!(unit.description.is_some(), number == 0);
            if let Some(description) = &unit.description {
                assert_eq!((description.width, description.height), (320, 192));
                assert_eq!(description.name, name);
            }
            if let Some((number, place)) = before {
                assert_eq!(painted.number, number + 1);
                assert!((39_990..=40_010).contains(&(unit.stream_us - place)));
            } else {
                assert_eq!((unit.kind, unit.stream_us), (Kind::Key, 0));
            }
            before = Some((painted.number, unit.stream_us));
            assert_eq!(unit.gap_before, None);
            assert!(unit.behind.unwrap() < Duration::from_millis(45));
        }
        assert_eq!(camera.newest("/live/1").unwrap(), before.unwrap().0);
        session.close().await;
        assert_eq!(camera.viewers(), 0);
    }
}

#[tokio::test(start_paused = true)]
async fn an_address_is_asked_for_as_it_is_and_its_login_told_to_nobody() {
    let camera = Camera::new(Setup::new(stream(Coding::Jpeg), noon()));
    let (url, _) =
        Address::take_apart("rtsp://192.0.2.64/user=admin_password=Winter26_channel=1").unwrap();
    let ask = Ask { url, ..ask() };
    assert!(!format!("{ask:?}").contains("Winter26"));
    camera.misbehave(&[Fault::RepeatsRequest, Fault::Refuses]);
    let error = open(connect(&camera), ask).await.err().unwrap();
    assert_eq!(
        camera.asked()[1],
        "DESCRIBE /user=admin_password=Winter26_channel=1"
    );
    assert_eq!(error, Error::Refused { realm: None });
}

#[tokio::test(start_paused = true)]
async fn a_password_with_every_odd_sign_signs_in() {
    let odd = "a:b@c/d?e#f%20\"\\ \u{fc}\u{20ac};,=&'<>";
    for (counted, hash) in [
        (false, Algorithm::Md5),
        (true, Algorithm::Md5),
        (true, Algorithm::Sha256),
    ] {
        let camera = Camera::new(Setup {
            guard: Guard {
                realm: "Login to \"4F\"".to_owned(),
                accounts: vec![(odd.to_owned(), odd.to_owned())],
                hashes: vec![hash],
                counted,
                ..Guard::default()
            },
            ..Setup::new(stream(Coding::Jpeg), noon())
        });
        let mut session = playing(&camera, with(odd, odd)).await;
        picture(&mut session).await;
        assert_eq!(camera.wrong_tries(odd), 0);
    }
}

#[tokio::test(start_paused = true)]
async fn a_wrong_password_is_tried_once_and_locks_nobody() {
    let camera = guarded(Guard {
        lock: Some(Lock {
            after: 5,
            lasts: Duration::from_secs(1800),
            by_address: false,
            tells: true,
        }),
        ..Guard::default()
    });
    let wrong = || with("operator", "Winter 25");
    let error = open(connect(&camera), wrong()).await.err().unwrap();
    let realm = Some("Lab camera".to_owned());
    assert_eq!(
        error,
        Error::Refused {
            realm: realm.clone()
        }
    );
    assert_eq!(camera.wrong_tries("operator"), 1);
    // Somebody else locks it: the right password is no use then, and the
    // camera says so in another way than "wrong".
    for _ in 1..5 {
        open(connect(&camera), wrong()).await.err().unwrap();
    }
    let right = || with("operator", "Winter 26");
    let error = open(connect(&camera), right()).await.err().unwrap();
    assert_eq!(error, Error::NotAllowed);
    sleep(Duration::from_secs(1801)).await;
    open(connect(&camera), right()).await.unwrap();
    // Nobody is asked for a login he never gave.
    let error = open(connect(&camera), ask()).await.err().unwrap();
    assert_eq!(error, Error::Refused { realm });
    assert_eq!(camera.wrong_tries("operator"), 0);
}

/// The address of a camera can pass to another one. The login of the first is
/// not given to it, and a wrong try is not counted there.
#[tokio::test(start_paused = true)]
async fn a_login_for_one_camera_is_not_given_to_another() {
    let camera = guarded(Guard::default());
    let only_for = |realm: &str| Ask {
        login: Some(Login::new("operator", "Winter 26").only_for(realm)),
        ..ask()
    };
    let error = open(connect(&camera), only_for("The one before")).await;
    let realm = Some("Lab camera".to_owned());
    assert_eq!(error.err().unwrap(), Error::OtherRealm { realm });
    assert_eq!(camera.wrong_tries("operator"), 0);
    let session = open(connect(&camera), only_for("Lab camera"))
        .await
        .unwrap();
    assert_eq!(session.realm().as_deref(), Some("Lab camera"));
    let open_to_all = self::camera(H264);
    let session = open(connect(&open_to_all), ask()).await.unwrap();
    assert_eq!(session.realm(), None);
}

#[tokio::test(start_paused = true)]
async fn a_password_in_the_open_needs_a_yes() {
    let camera = guarded(Guard {
        hashes: Vec::new(),
        basic: true,
        ..Guard::default()
    });
    let error = open(connect(&camera), with("operator", "Winter 26")).await;
    assert!(matches!(error.err().unwrap(), Error::OnlyBasic { .. }));
    assert_eq!(camera.wrong_tries("operator"), 0);
    let allowed = Ask {
        basic: Basic::Allowed,
        ..with("operator", "Winter 26")
    };
    picture(&mut playing(&camera, allowed).await).await;
}

#[tokio::test(start_paused = true)]
async fn a_challenge_that_is_used_up_costs_a_second_question_and_no_login() {
    let camera = guarded(Guard::default());
    camera.misbehave(&[Fault::UsedUpNonce]);
    let mut session = playing(&camera, with("operator", "Winter 26")).await;
    for _ in 0..25 * 100 {
        picture(&mut session).await;
    }
    assert_eq!(camera.wrong_tries("operator"), 0);
    session.close().await;
    assert_eq!(camera.viewers(), 0);
}

/// A camera of a few lines: every nonce is good for one request, also for the
/// first question, nobody is told that it is the nonce, and the track is found
/// at the second address only.
async fn stingy(mut io: DuplexStream, realm: &'static str) -> Vec<String> {
    let (mut heard, mut nonces, mut used) = (Vec::new(), 0, true);
    let mut text = String::new();
    loop {
        let Some((request, rest)) = text.split_once("\r\n\r\n") else {
            let mut some = [0; 4096];
            match io.read(&mut some).await {
                Ok(length) if length > 0 => {
                    text.push_str(std::str::from_utf8(&some[..length]).unwrap());
                }
                _ => return heard,
            }
            continue;
        };
        let number = request.split("CSeq: ").nth(1).unwrap().lines().next();
        let number = number.unwrap().to_owned();
        let first = request.lines().next().unwrap().to_owned();
        let signed = request.contains(&format!("nonce=\"n{nonces}\""));
        text = rest.to_owned();
        let (code, lines) = if !signed || used {
            (nonces, used) = (nonces + 1, false);
            let line = format!("WWW-Authenticate: Digest realm=\"{realm}\", nonce=\"n{nonces}\"");
            ("401 Unauthorized", format!("{line}\r\n\r\n"))
        } else {
            used = true;
            let description = "m=video 0 RTP/AVP 26\r\na=control:track1\r\n";
            if first.starts_with("DESCRIBE") {
                let length = description.len();
                let lines = format!("Content-Length: {length}\r\n\r\n{description}");
                ("200 OK", lines)
            } else if first.contains("/live/1/track1") {
                ("404 Not Found", "\r\n".to_owned())
            } else {
                let lines = "Transport: RTP/AVP/TCP;interleaved=0-1\r\nSession: 7\r\n\r\n";
                ("200 OK", lines.to_owned())
            }
        };
        heard.push(format!(
            "{} {}",
            &code[..3],
            first.split(' ').next().unwrap()
        ));
        let answer = format!("RTSP/1.0 {code}\r\nCSeq: {number}\r\n{lines}");
        if io.write_all(answer.as_bytes()).await.is_err() {
            return heard;
        }
    }
}

#[tokio::test(start_paused = true)]
async fn who_was_let_in_and_found_nothing_there_was_let_in() {
    let (near, far) = duplex(64 * 1024);
    let camera = tokio::spawn(stingy(far, "Yard"));
    let (url, _) = Address::take_apart("rtsp://192.0.2.64/live/1").unwrap();
    let ask = Ask {
        url,
        ..with("operator", "Winter 26")
    };
    let session = open(near, ask).await.unwrap();
    drop(session);
    let heard = camera.await.unwrap();
    let expected = ["OPTIONS", "DESCRIBE", "SETUP", "SETUP"];
    let expected: Vec<String> = expected
        .iter()
        .zip(["200", "200", "404", "200"])
        .flat_map(|(verb, code)| [format!("401 {verb}"), format!("{code} {verb}")])
        .collect();
    assert_eq!(heard[..8], expected);
}

#[tokio::test(start_paused = true)]
async fn what_a_camera_calls_itself_is_shown_clean_and_without_our_login() {
    let (url, _) =
        Address::take_apart("rtsp://192.0.2.64/user=operator_password=Winter26_x=1").unwrap();
    for (realm, shown) in [
        ("Yard\u{202e}etag\t 4", Some("Yardetag 4")),
        ("no Winter26", None),
        ("no Win\u{200b}ter26", None),
    ] {
        let (near, far) = duplex(64 * 1024);
        tokio::spawn(stingy(far, realm));
        let ask = Ask {
            url: url.clone(),
            ..ask()
        };
        let realm = shown.map(str::to_owned);
        let error = open(near, ask).await.err();
        assert_eq!(error, Some(Error::Refused { realm }));
    }
}

/// By hand, for ours reads whatever it is told.
#[tokio::test(start_paused = true)]
async fn what_is_said_to_a_camera_that_takes_nothing_is_not_kept() {
    let camera = Camera::new(Setup::new(
        Stream {
            talk: true,
            ..stream(Coding::Jpeg)
        },
        noon(),
    ));
    let closed = Arc::new(Mutex::new(false));
    let (mut inner, outer) = duplex(512);
    let mut wire = connect(&camera);
    let shut = closed.clone();
    tokio::spawn(async move {
        let (mut down, mut up) = (vec![0; 512], vec![0; 512]);
        loop {
            let open = !*shut.lock().unwrap();
            tokio::select! {
                got = wire.read(&mut down) => match got {
                    Ok(length) if length > 0 => inner.write_all(&down[..length]).await.unwrap(),
                    _ => return,
                },
                got = inner.read(&mut up), if open => match got {
                    Ok(length) if length > 0 => wire.write_all(&up[..length]).await.unwrap(),
                    _ => return,
                },
            }
        }
    });
    let speaking = Ask {
        talk: true,
        ..ask()
    };
    let mut session = open(outer, speaking).await.unwrap();
    session.play(Play::default()).await.unwrap();
    *closed.lock().unwrap() = true;
    for _ in 0..25 * 25 {
        session.say(&[1000; 320]).unwrap();
        picture(&mut session).await;
    }
    let waiting = session.link.out.len();
    assert!(
        (MAX_OUT..MAX_OUT + 1024).contains(&waiting),
        "{waiting} bytes wait"
    );
}

#[tokio::test(start_paused = true)]
async fn a_second_answer_is_not_taken_for_the_first() {
    let camera = guarded(Guard::default());
    camera.misbehave(&[Fault::AnswersTwice]);
    let mut session = playing(&camera, with("operator", "Winter 26")).await;
    let mut eye = Eye::default();
    for _ in 0..25 * 70 {
        eye.reads(&picture(&mut session).await).unwrap();
    }
    assert_eq!(camera.wrong_tries("operator"), 0);
    assert_eq!(session.counts().packets_lost, 0);
}

#[tokio::test(start_paused = true)]
async fn a_keep_alive_refused_is_tried_another_way() {
    let alive = |camera: &Camera, verb: &str| {
        let asked = camera.asked();
        let behind = asked
            .iter()
            .position(|line| line.starts_with("PLAY"))
            .unwrap();
        asked[behind..]
            .iter()
            .filter(|line| line.starts_with(verb))
            .count()
    };
    let seen = async |camera: &Camera| {
        let mut session = playing(camera, ask()).await;
        for _ in 0..25 * 200 {
            picture(&mut session).await;
        }
    };
    let good = camera(Coding::Jpeg);
    seen(&good).await;
    assert_eq!(
        alive(&good, "GET_PARAMETER"),
        6,
        "twice in its sixty seconds"
    );
    assert_eq!(alive(&good, "OPTIONS"), 0);

    let other = camera(Coding::Jpeg);
    other.misbehave(&[Fault::RefusesKeepAlive]);
    seen(&other).await;
    assert_eq!(
        alive(&other, "GET_PARAMETER"),
        1,
        "asked once and never again"
    );
    assert!(alive(&other, "OPTIONS") >= 6);
}

/// The password is changed while somebody watches. Whoever goes on offering
/// the old one in every way there is locks the account for everybody.
#[tokio::test(start_paused = true)]
async fn a_password_that_is_no_longer_right_is_not_offered_in_other_ways() {
    let camera = guarded(Guard::default());
    let mut session = playing(&camera, with("operator", "Winter 26")).await;
    camera.misbehave(&[Fault::Refuses]);
    for _ in 0..25 * 100 {
        picture(&mut session).await;
    }
    // Once with the nonce it had, and once with the one it was given then.
    assert_eq!(camera.wrong_tries("operator"), 2);
    let asked = camera.asked();
    let options = asked.iter().filter(|line| line.starts_with("OPTIONS"));
    assert_eq!(options.count(), 1, "before the login, and not again");
}

/// The same of a camera that leaves the number of the request out when it
/// refuses.
#[tokio::test(start_paused = true)]
async fn a_refusal_without_a_number_is_a_refusal_of_the_password_too() {
    let camera = guarded(Guard::default());
    let mut session = playing(&camera, with("operator", "Winter 26")).await;
    session.still_here();
    let refused = b"RTSP/1.0 401 Unauthorized\r\n\
        WWW-Authenticate: Digest realm=\"Lab camera\", nonce=\"another\"\r\n\r\n";
    let sent = |session: &mut Session| {
        let out = session.link.out.split();
        String::from_utf8_lossy(&out).into_owned()
    };
    assert!(sent(&mut session).contains("GET_PARAMETER"));
    let super::super::message::Read::Whole(answer, ..) = Message::read(refused) else {
        panic!("no answer");
    };
    session.stray(&answer);
    assert!(sent(&mut session).contains("nonce=\"another\""));
    session.stray(&answer);
    assert_eq!(
        (sent(&mut session), session.alive.way),
        (String::new(), None)
    );
}

#[tokio::test(start_paused = true)]
async fn sound_nobody_asked_for_is_not_set_up() {
    let camera = Camera::new(Setup::new(
        Stream {
            sound: true,
            metadata: true,
            ..stream(Coding::Jpeg)
        },
        noon(),
    ));
    let setups = |camera: &Camera| {
        let asked = camera.asked();
        asked
            .iter()
            .filter(|line| line.starts_with("SETUP"))
            .count()
    };
    let mut session = playing(&camera, ask()).await;
    let states: Vec<_> = session
        .tracks()
        .iter()
        .map(|t| (t.media, t.state.clone()))
        .collect();
    assert_eq!(
        states,
        [
            (Media::Video, TrackState::Running),
            (Media::Sound, TrackState::NotAsked),
            (Media::Metadata, TrackState::NotAsked),
        ]
    );
    for _ in 0..50 {
        let unit = session.next().await.unwrap().unwrap();
        assert!(is_picture(unit.kind));
    }
    assert_eq!(setups(&camera), 1);

    let everything = Ask {
        tracks: Tracks {
            video: true,
            sound: true,
            metadata: true,
        },
        ..ask()
    };
    let mut session = playing(&camera, everything).await;
    assert_eq!(setups(&camera), 4);
    let (mut samples, mut documents, mut pictures) = (0, 0, 0);
    while pictures < 50 {
        let unit = session.next().await.unwrap().unwrap();
        match unit.kind {
            Kind::Sound => {
                let place = unit.stream_us;
                assert!((place - samples * 125).abs() <= 125, "{place}, {samples}");
                samples += unit.body.len() as i64;
            }
            Kind::Metadata => {
                documents += 1;
                assert!(unit.body.starts_with(b"<?xml"));
                assert!(unit.body.ends_with(b"</tt:MetadataStream>"));
            }
            _ => pictures += 1,
        }
    }
    assert_eq!(documents, 2);
    assert!((15_000..=16_000).contains(&samples));
}

/// Passes everything on, and stands still when it is told to.
fn hose(mut from: DuplexStream, closed: Arc<Mutex<bool>>) -> DuplexStream {
    let (near, mut far) = duplex(1024);
    tokio::spawn(async move {
        let (mut down, mut up) = (vec![0; 512], vec![0; 512]);
        loop {
            let open = !*closed.lock().unwrap();
            tokio::select! {
                got = from.read(&mut down), if open => match got {
                    Ok(length) if length > 0 => far.write_all(&down[..length]).await.unwrap(),
                    _ => return,
                },
                got = far.read(&mut up) => match got {
                    Ok(length) if length > 0 => from.write_all(&up[..length]).await.unwrap(),
                    _ => return,
                },
                () = sleep(Duration::from_millis(1)) => {}
            }
        }
    });
    near
}

#[tokio::test(start_paused = true)]
async fn a_picture_that_falls_behind_says_by_how_much() {
    let camera = camera(H264);
    let closed = Arc::new(Mutex::new(false));
    let io = hose(connect(&camera), closed.clone());
    let mut session = open(io, ask()).await.unwrap();
    session.play(Play::default()).await.unwrap();
    let mut eye = Eye::default();
    for _ in 0..25 * 20 {
        let unit = picture(&mut session).await;
        let painted = eye.reads(&unit).unwrap();
        let newest = camera.newest("/").unwrap();
        let shown = i64::from(newest - painted.number) * 40;
        let said = unit.behind.unwrap().as_millis() as i64;
        assert!(
            (said - shown).abs() <= 60,
            "{said} ms said, {shown} ms seen"
        );
    }
    *closed.lock().unwrap() = true;
    tokio::spawn(async move {
        sleep(Duration::from_millis(1400)).await;
        *closed.lock().unwrap() = false;
    });
    let mut most = 0;
    for _ in 0..25 * 20 {
        let unit = picture(&mut session).await;
        let painted = eye.reads(&unit).unwrap();
        let shown = i64::from(camera.newest("/").unwrap() - painted.number) * 40;
        let said = unit.behind.unwrap().as_millis() as i64;
        assert!(
            (said - shown).abs() <= 60,
            "{said} ms said, {shown} ms seen"
        );
        // And the moment at which it was filmed says the same.
        let filmed = unit.filmed.expect("known after three reports");
        let clock = (camera.clock() - filmed).num_milliseconds();
        assert!(
            (said - clock).abs() <= 60,
            "{said} ms said, {clock} ms by its clock"
        );
        most = most.max(said);
    }
    assert!((1300..=1450).contains(&most), "{most}");
}

#[tokio::test(start_paused = true)]
async fn a_camera_that_cannot_serve_says_why() {
    let cases = [
        (Fault::Full, Error::Full),
        (Fault::Silent, Error::Silent),
        (
            Fault::SendsElsewhere,
            Error::Elsewhere {
                ours: "192.0.2.64:554".to_owned(),
                named: "198.51.100.9:554".to_owned(),
            },
        ),
    ];
    for (fault, expected) in cases {
        let camera = camera(Coding::Jpeg);
        camera.misbehave(&[fault]);
        let error = open(connect(&camera), ask()).await.err().unwrap();
        assert_eq!(error, expected);
    }
    // One that falls silent, and one that breaks off in the middle.
    let camera = camera(H264);
    let mut session = playing(&camera, ask()).await;
    assert_eq!(end(&mut session, 30).await, (30, None));
    let fell = Instant::now();
    camera.misbehave(&[Fault::Silent]);
    let (_, error) = end(&mut session, 30).await;
    assert_eq!(error, Some(Error::Silent));
    assert!(fell.elapsed() >= QUIET && fell.elapsed() < QUIET + Duration::from_secs(1));

    camera.misbehave(&[Fault::Closes]);
    let mut session = playing(&camera, ask()).await;
    assert_eq!(end(&mut session, 30).await, (0, Some(Error::Closed)));
}

#[tokio::test(start_paused = true)]
async fn a_camera_that_sends_beside_the_connection_is_told_from_a_silent_one() {
    let camera = camera(Coding::Jpeg);
    camera.misbehave(&[Fault::NamesPorts]);
    let mut session = playing(&camera, ask()).await;
    picture(&mut session).await;
    camera.misbehave(&[Fault::SendsBeside]);
    let mut session = playing(&camera, ask()).await;
    let (_, error) = end(&mut session, 1).await;
    let Some(Error::NotOffered(why)) = error else {
        panic!("{error:?}");
    };
    assert!(why.contains("UDP"), "{why}");
}

#[tokio::test(start_paused = true)]
async fn lost_packets_cost_pictures_and_never_show_a_broken_one() {
    for coding in [H264, Coding::H265] {
        let camera = camera(coding);
        camera.misbehave(&[Fault::Rubbish, Fault::Loses(397)]);
        let mut session = playing(&camera, ask()).await;
        let mut eye = Eye::default();
        let (mut before, mut gaps) = (None, 0);
        for _ in 0..300 {
            let unit = picture(&mut session).await;
            // Panics on a picture that leans on one that is missing.
            let painted = eye.reads(&unit).unwrap();
            if unit.gap_before.is_some() {
                assert_eq!(unit.kind, Kind::Key);
                gaps += 1;
            } else if let Some(before) = before {
                assert_eq!(painted.number, before + 1);
            }
            before = Some(painted.number);
        }
        let counts = session.counts();
        assert!(gaps > 1 && counts.packets_lost >= gaps, "{counts:?}");
        assert!(
            counts.pictures_dropped > 0 && counts.garbled > 0,
            "{counts:?}"
        );
    }
}

#[tokio::test(start_paused = true)]
async fn nothing_is_shown_before_a_whole_picture_and_nobody_waits_for_ever() {
    let camera = camera(H264);
    camera.misbehave(&[Fault::StartsBetween]);
    let mut session = playing(&camera, ask()).await;
    let begun = Instant::now();
    let first = picture(&mut session).await;
    assert_eq!(first.kind, Kind::Key);
    assert!(begun.elapsed() > Duration::from_millis(200));
    // The time of a stream begins with what comes out of it.
    assert_eq!(first.stream_us, 0);

    camera.misbehave(&[Fault::RarelyWhole]);
    let mut session = playing(&camera, ask()).await;
    let mut whole = 0;
    for _ in 0..25 * 31 {
        whole += usize::from(picture(&mut session).await.kind == Kind::Key);
    }
    assert_eq!(whole, 4);

    camera.misbehave(&[Fault::NeverWhole]);
    let mut session = playing(&camera, ask()).await;
    let begun = Instant::now();
    let (pictures, error) = end(&mut session, 1).await;
    assert_eq!(pictures, 0);
    assert!(matches!(error, Some(Error::NotOffered(_))), "{error:?}");
    assert!(begun.elapsed() < WHOLE + Duration::from_secs(1));
}

#[tokio::test(start_paused = true)]
async fn another_size_in_the_middle_brings_another_description() {
    for coding in [Coding::Jpeg, H264, Coding::H265] {
        let camera = camera(coding);
        let mut session = playing(&camera, ask()).await;
        let mut eye = Eye::default();
        let mut epochs = Vec::new();
        for number in 0..90 {
            match number {
                30 => camera.resize(Some((352, 288))),
                60 => camera.resize(None),
                _ => {}
            }
            let unit = picture(&mut session).await;
            let shown = eye.sees(&unit);
            if let Some(d) = &unit.description {
                assert_eq!(unit.kind, Kind::Key);
                epochs.push((d.epoch, d.width, d.height));
            }
            let (_, width, height) = *epochs.last().unwrap();
            assert_eq!((shown.width, shown.height), (width, height));
        }
        assert_eq!(epochs, [(1, 320, 192), (2, 352, 288), (3, 320, 192)]);
    }
}

#[tokio::test(start_paused = true)]
async fn a_clock_that_jumps_changes_what_is_said_and_not_what_is_shown() {
    let camera = camera(Coding::Jpeg);
    camera.set_clock_off(TimeDelta::minutes(-47));
    let mut session = playing(&camera, ask()).await;
    let mut eye = Eye::default();
    let mut last = -1;
    for second in 0..60 {
        if second == 20 {
            camera.set_clock_off(TimeDelta::minutes(61));
        }
        for _ in 0..25 {
            let unit = picture(&mut session).await;
            assert!(unit.stream_us > last, "the line runs on");
            last = unit.stream_us;
            let painted = eye.reads(&unit).unwrap().clock.and_utc();
            // While three reports are awaited after the jump, the old clock
            // goes on.
            if let Some(filmed) = unit.filmed.filter(|_| !(20..40).contains(&second)) {
                assert!((filmed - painted).num_milliseconds().abs() <= 1100);
            }
        }
    }
    let unit = picture(&mut session).await;
    let filmed = unit.filmed.unwrap();
    assert!((filmed - camera.clock()).num_milliseconds().abs() < 100);
    assert!((58_000_000..61_000_000).contains(&last), "{last}");
}

fn recorder(zone: i32) -> Camera {
    let at = |seconds: i64| noon() + TimeDelta::seconds(seconds);
    Camera::new(Setup {
        zone,
        recorded: vec![(at(-3600), at(-3590)), (at(-3530), at(-3520))],
        ..Setup::new(stream(H264), noon())
    })
}

fn film() -> Ask {
    Ask {
        manners: Manners {
            onvif_replay: true,
            ..Manners::default()
        },
        ..ask()
    }
}

fn from(seconds: i64) -> Play {
    Play {
        from: From::Clock {
            start: noon() + TimeDelta::seconds(seconds),
            end: None,
        },
        rate_control: Some(false),
        ..Play::default()
    }
}

#[tokio::test(start_paused = true)]
async fn a_film_with_a_hole_says_when_each_picture_was_filmed() {
    // The clock in the picture is two hours ahead; the moment is not.
    let camera = recorder(7200);
    let mut session = open(connect(&camera), film()).await.unwrap();
    session.play(from(-3595)).await.unwrap();
    let begun = Instant::now();
    let mut eye = Eye::default();
    let mut film = Vec::new();
    while let Some(unit) = session.next().await {
        let unit = unit.unwrap();
        let painted = eye.reads(&unit).unwrap().clock.and_utc();
        let filmed = unit.filmed.unwrap();
        assert!((0..1000).contains(&(filmed + TimeDelta::hours(2) - painted).num_milliseconds()));
        assert_eq!(unit.behind, None, "a film is behind nothing");
        film.push((unit.stream_us, (filmed - noon()).num_milliseconds()));
    }
    assert_eq!(film.len(), 5 * 25 + 10 * 25);
    assert_eq!((film[0].1, film[125].1), (-3_595_000, -3_530_000));
    assert!(
        begun.elapsed() < Duration::from_secs(3),
        "as fast as it can"
    );
    // What comes behind the hole follows at once.
    for pair in film.windows(2) {
        let step = pair[1].0 - pair[0].0;
        assert!((39_000..=41_000).contains(&step), "{pair:?}");
    }
    // It is over, and another play can follow: backwards, whole pictures.
    let back = Play {
        scale: Some(-1.0),
        frames: Frames::Whole,
        ..from(-3525)
    };
    session.play(back).await.unwrap();
    let mut seconds = Vec::new();
    while let Some(unit) = session.next().await {
        let unit = unit.unwrap();
        assert_eq!(unit.kind, Kind::Key);
        seconds.push((unit.filmed.unwrap() - noon()).num_seconds());
    }
    let expected: Vec<i64> = (-3530..=-3525).rev().chain((-3600..-3590).rev()).collect();
    assert_eq!(seconds, expected);
    // Nothing was filmed there.
    let error = session.play(from(-100)).await.err().unwrap();
    assert!(matches!(error, Error::NotOffered(_)));
    session.play(from(-3530)).await.unwrap();
    picture(&mut session).await;
}

#[tokio::test(start_paused = true)]
async fn a_jump_leaves_behind_what_was_under_way_and_a_pause_keeps_the_place() {
    let camera = recorder(0);
    let mut session = open(connect(&camera), film()).await.unwrap();
    session.play(from(-3600)).await.unwrap();
    let mut eye = Eye::default();
    let mut last = 0;
    for _ in 0..30 {
        let unit = picture(&mut session).await;
        eye.reads(&unit).unwrap();
        last = unit.stream_us;
    }
    let there = Play {
        at_once: true,
        ..from(-3525)
    };
    session.play(there).await.unwrap();
    let unit = picture(&mut session).await;
    assert_eq!((unit.filmed.unwrap() - noon()).num_seconds(), -3525);
    assert_eq!(unit.kind, Kind::Key);
    assert!(unit.stream_us >= last);

    session.pause().await.unwrap();
    while tokio::time::timeout(Duration::from_secs(300), session.next())
        .await
        .is_ok()
    {}
    assert_eq!(camera.viewers(), 1, "five minutes of a pause");
    session.play(from(-3522)).await.unwrap();
    let unit = picture(&mut session).await;
    assert_eq!((unit.filmed.unwrap() - noon()).num_seconds(), -3522);
}

/// After 255 other requests the lowest byte of the number is the same again.
#[tokio::test(start_paused = true)]
async fn a_jump_whose_number_looks_like_the_one_before_is_seen_all_the_same() {
    for more in [255, 254] {
        let camera = recorder(0);
        let mut session = open(connect(&camera), film()).await.unwrap();
        session.play(from(-3600)).await.unwrap();
        picture(&mut session).await;
        session.number += more;
        session.play(from(-3525)).await.unwrap();
        let unit = picture(&mut session).await;
        assert_eq!((unit.filmed.unwrap() - noon()).num_seconds(), -3525);
    }
}

/// A recorder can have pictures of the old place under way when it answers
/// that it plays from the new one.
#[tokio::test(start_paused = true)]
async fn what_was_asked_for_before_the_jump_is_known_by_its_number() {
    let announced = Announcement::read(b"m=audio 0 RTP/AVP 8\n").unwrap();
    let section = &announced.sections[0];
    let format = &section.formats[0];
    let unpacker = Unpacker::new(section, format).unwrap();
    let mut reader = Reader::new(0, (0, 1), section, format, unpacker);
    let (mut line, mut out) = (Line::new(false), VecDeque::new());
    let mut packet = |reader: &mut Reader, number: u8, asked_by: u8| {
        let mut bytes = vec![0x90, 8, 0, number, 0, 0, number, 0, 1, 1, 1, 1];
        bytes.extend_from_slice(&[0xab, 0xac, 0, 3]);
        bytes.extend_from_slice(&rtp::ntp(noon()).to_be_bytes());
        bytes.extend_from_slice(&[0x80, asked_by, 0, 0, number, number]);
        let packet = Packet::read(&bytes).unwrap();
        let read = reader.packet(&packet, Instant::now(), &mut line, &mut out);
        read.unwrap();
        out.drain(..).map(|unit| unit.body[0]).collect::<Vec<u8>>()
    };
    assert_eq!(packet(&mut reader, 1, 4), [1]);
    reader.jump(4);
    assert_eq!(packet(&mut reader, 2, 4), []);
    assert_eq!(packet(&mut reader, 9, 5), [9]);
    // From there on the number may be anything.
    assert_eq!(packet(&mut reader, 10, 4), [10]);
    // A recorder that writes the same number for ever is believed after a
    // while: nothing would be seen of it otherwise, and nobody told why.
    reader.jump(4);
    assert_eq!(packet(&mut reader, 11, 4), []);
    tokio::time::advance(UNDER_WAY).await;
    assert_eq!(packet(&mut reader, 12, 4), [12]);
}

/// The film is ten seconds long and arrives in none; what is live after it
/// must not wait until ten seconds have passed.
#[tokio::test(start_paused = true)]
async fn what_is_live_after_a_film_is_seen_at_once() {
    let at = |seconds: i64| noon() + TimeDelta::seconds(seconds);
    let heard = Stream {
        sound: true,
        ..stream(H264)
    };
    let camera = Camera::new(Setup {
        recorded: vec![(at(-3530), at(-3520))],
        ..Setup::new(heard, noon())
    });
    let mut all = film();
    all.tracks.sound = true;
    let mut session = open(connect(&camera), all).await.unwrap();
    session.play(from(-3530)).await.unwrap();
    let mut last = 0;
    while let Some(unit) = session.next().await {
        last = unit.unwrap().stream_us;
    }
    assert_eq!(last / 1_000_000, 9);
    session.play(Play::default()).await.unwrap();
    let asked = Instant::now();
    let (mut seen, mut sounds) = (0, 0);
    while seen < 50 || sounds < 50 {
        let unit = session.next().await.unwrap().unwrap();
        let most = if seen + sounds == 0 { 200 } else { 5000 };
        assert!(asked.elapsed() < Duration::from_millis(most));
        assert!(unit.behind.is_some());
        let passed = last + asked.elapsed().as_micros() as i64;
        let off = (unit.stream_us - passed).abs();
        assert!(off < 200_000, "{:?} is off by {off} us", unit.kind);
        if unit.kind == Kind::Sound {
            sounds += 1;
        } else {
            seen += 1;
        }
    }
}

/// Back and forth between a film and now, and the camera sets its clock in
/// between: nothing is left out, and nothing waits for a time that is not.
#[tokio::test(start_paused = true)]
async fn what_is_live_runs_with_our_clock_however_often_one_comes_back_to_it() {
    let announced = Announcement::read(b"m=audio 0 RTP/AVP 0\n").unwrap();
    let section = &announced.sections[0];
    let format = &section.formats[0];
    let unpacker = Unpacker::new(section, format).unwrap();
    let mut reader = Reader::new(0, (0, 1), section, format, unpacker);
    let (mut line, mut out) = (Line::new(true), VecDeque::new());
    let (mut number, mut clock, mut last) = (0_u16, 0_u32, 0);
    for round in 0..120_u32 {
        let live = round % 3 != 1;
        if round > 0 {
            reader.jump(0);
            line.jump(live);
        }
        let mut began = None;
        for second in 0..20_i64 {
            if second == 10 {
                // Back or ahead, by half a minute and by hours.
                clock = clock
                    .wrapping_add([30, 60, 3600, 0x8000_0000 / 8000][round as usize % 4] * 8000);
                clock = clock.wrapping_sub(round % 2 * 9000 * 8000);
            }
            (number, clock) = (number.wrapping_add(1), clock.wrapping_add(8000));
            let bytes = crate::testkit::packet(0, number, clock, &[1]);
            let packet = Packet::read(&bytes).unwrap();
            let read = reader.packet(&packet, Instant::now(), &mut line, &mut out);
            read.unwrap();
            let unit = out.pop_back().expect("nothing is left out");
            assert!(unit.stream_us >= last, "round {round}, {second}");
            last = unit.stream_us;
            if live {
                let began = *began.get_or_insert(last);
                let off = last - began - second * 1_000_000;
                assert!(off.abs() < 100_000, "round {round}, {second}: {off}");
                assert!(unit.behind.unwrap() < Duration::from_millis(100));
                tokio::time::advance(Duration::from_secs(1)).await;
            }
        }
    }
}

/// A film of ten seconds had one track, and what is live after it has two: they
/// have to be in step all the same.
#[tokio::test(start_paused = true)]
async fn a_track_that_was_not_in_the_film_is_in_step_with_the_one_that_was() {
    let announced = Announcement::read(b"m=audio 0 RTP/AVP 0\n").unwrap();
    let section = &announced.sections[0];
    let format = &section.formats[0];
    let mut readers = [0, 1].map(|track| {
        let unpacker = Unpacker::new(section, format).unwrap();
        Reader::new(track, (2 * track, 2 * track + 1), section, format, unpacker)
    });
    let (mut line, mut out) = (Line::new(false), VecDeque::new());
    let mut takes = |reader: &mut Reader, line: &mut Line, second: u16| {
        let bytes = crate::testkit::packet(0, second, u32::from(second) * 8000, &[1]);
        let packet = Packet::read(&bytes).unwrap();
        let read = reader.packet(&packet, Instant::now(), line, &mut out);
        read.unwrap();
        out.pop_back().unwrap().stream_us
    };
    for second in 0..=10 {
        takes(&mut readers[0], &mut line, second);
    }
    line.jump(true);
    for second in 0..3 {
        let places = [0, 1].map(|track: usize| {
            let reader = &mut readers[track];
            if second == 0 {
                reader.jump(1);
            }
            takes(reader, &mut line, second)
        });
        assert_eq!(places, [10_000_000 + i64::from(second) * 1_000_000; 2]);
        tokio::time::advance(Duration::from_secs(1)).await;
    }
}

/// A camera that changes over to the other coding it offered: what comes then
/// is told how it is coded, however much earlier than its time it arrives.
#[tokio::test(start_paused = true)]
async fn another_coding_begins_with_its_description_whenever_it_comes() {
    let announced = Announcement::read(b"m=audio 0 RTP/AVP 0 8\n").unwrap();
    let section = &announced.sections[0];
    let format = &section.formats[0];
    let unpacker = Unpacker::new(section, format).unwrap();
    let mut reader = Reader::new(0, (0, 1), section, format, unpacker);
    let (mut line, mut out) = (Line::new(true), VecDeque::new());
    // The first was late; the others follow closer than their time says.
    for (number, kind) in [(0, 0), (1, 0), (2, 0), (3, 8), (4, 8)] {
        let bytes = crate::testkit::packet(kind, number, u32::from(number) * 8000, &[1]);
        let packet = Packet::read(&bytes).unwrap();
        let read = reader.packet(&packet, Instant::now(), &mut line, &mut out);
        read.unwrap();
        tokio::time::advance(Duration::from_millis(300)).await;
    }
    let described: Vec<_> = out
        .iter()
        .map(|unit| unit.description.as_ref().map(|d| (d.epoch, d.codec)))
        .collect();
    let (ulaw, alaw) = (Some((1, crate::Codec::Ulaw)), Some((2, crate::Codec::Alaw)));
    assert_eq!(described, [ulaw, None, None, alaw, None]);
    assert!(out.iter().is_sorted_by_key(|unit| unit.stream_us));
}

/// A jump into a hole is refused, and the film from before goes on arriving.
#[tokio::test(start_paused = true)]
async fn a_refused_jump_does_not_mix_the_old_film_into_the_next() {
    let camera = recorder(0);
    let mut session = open(connect(&camera), film()).await.unwrap();
    let paced = |seconds| Play {
        rate_control: None,
        ..from(seconds)
    };
    session.play(paced(-3600)).await.unwrap();
    for _ in 0..30 {
        picture(&mut session).await;
    }
    for _ in 0..2 {
        assert!(session.play(paced(-100)).await.is_err());
        assert!(session.next().await.is_none(), "nothing plays");
        tokio::time::sleep(Duration::from_secs(1)).await;
    }
    session.play(paced(-3525)).await.unwrap();
    for number in 0..25 {
        let filmed = picture(&mut session).await.filmed.unwrap() - noon();
        assert_eq!(filmed.num_milliseconds(), -3_525_000 + number * 40);
    }
}

/// Sounds of one byte each, sent before the answer to `PLAY`: their bytes are
/// few, and what each costs beside them is not.
#[tokio::test(start_paused = true)]
async fn a_flood_before_an_answer_does_not_fill_the_memory() {
    let (near, mut far) = duplex(64 * 1024);
    tokio::spawn(async move {
        let mut some = [0; 4096];
        for number in 1..=4 {
            let _ = far.read(&mut some).await.unwrap();
            let more = match number {
                2 => "Content-Length: 21\r\n\r\nm=audio 0 RTP/AVP 8\r\n",
                3 => "Transport: RTP/AVP/TCP;interleaved=0-1\r\nSession: 7\r\n\r\n",
                _ => "\r\n",
            };
            if number == 4 {
                for sent in 0..100_000_u32 {
                    let mut bytes = vec![b'$', 0, 0, 13];
                    bytes.extend_from_slice(&crate::testkit::packet(8, sent as u16, sent, &[1]));
                    far.write_all(&bytes).await.unwrap();
                }
            }
            let answer = format!("RTSP/1.0 200 OK\r\nCSeq: {number}\r\n{more}");
            far.write_all(answer.as_bytes()).await.unwrap();
        }
        std::future::pending::<()>().await;
    });
    let tracks = Tracks {
        video: false,
        sound: true,
        metadata: false,
    };
    let mut session = open(near, Ask { tracks, ..ask() }).await.unwrap();
    session.play(Play::default()).await.unwrap();
    let kept = session.ready.len();
    assert!((60_000..=MAX_HELD / 256 + 1).contains(&kept), "{kept}");
    for _ in 0..kept {
        session.next().await.unwrap().unwrap();
    }
    assert_eq!(session.held, 0);
}

#[tokio::test(start_paused = true)]
async fn a_recorder_that_does_not_play_this_way_says_so() {
    let camera = camera(H264);
    let error = open(connect(&camera), film()).await.err().unwrap();
    assert!(matches!(error, Error::NotOffered(_)), "{error:?}");
}

#[tokio::test(start_paused = true)]
async fn what_is_said_arrives_at_its_own_pace_and_only_where_one_can_speak() {
    let speaking = || Ask {
        talk: true,
        ..ask()
    };
    let mute = camera(Coding::Jpeg);
    let error = open(connect(&mute), speaking()).await.err().unwrap();
    assert!(matches!(error, Error::NotOffered(_)));
    // And who did not ask for it does not speak into nothing.
    let mut silent = playing(&mute, ask()).await;
    assert!(matches!(silent.say(&[0; 160]), Err(Error::NotOffered(_))));

    let camera = Camera::new(Setup::new(
        Stream {
            talk: true,
            sound: true,
            ..stream(Coding::Jpeg)
        },
        noon(),
    ));
    let mut session = playing(&camera, speaking()).await;
    let said: Vec<i16> = (0..4000_i32)
        .map(|n| (n * 7 % 20_000 - 10_000) as i16)
        .collect();
    session.say(&said).unwrap();
    let begun = Instant::now();
    while camera.heard().len() < 4000 {
        picture(&mut session).await;
    }
    assert!((440..600).contains(&begun.elapsed().as_millis()));
    for (said, heard) in said.iter().zip(camera.heard()) {
        let off = (i32::from(*said) - i32::from(heard)).abs();
        assert!(
            off <= i32::from(*said).abs() / 16 + 16,
            "{said} came as {heard}"
        );
    }
}

#[tokio::test(start_paused = true)]
async fn whoever_goes_gives_his_place_back() {
    let camera = Camera::new(Setup {
        places: 1,
        ..Setup::new(stream(Coding::Jpeg), noon())
    });
    for _ in 0..3 {
        let mut session = playing(&camera, ask()).await;
        picture(&mut session).await;
        assert_eq!(open(connect(&camera), ask()).await.err(), Some(Error::Full));
        // Without a word of goodbye, as a program that is ended.
        drop(session);
        sleep(Duration::from_millis(1)).await;
        assert_eq!(camera.viewers(), 0);
    }
    assert!(
        camera
            .asked()
            .iter()
            .any(|line| line.starts_with("TEARDOWN"))
    );
}

#[tokio::test(start_paused = true)]
async fn a_camera_whose_picture_is_gone_sends_a_filler_that_says_nothing() {
    let camera = camera(H264);
    camera.misbehave(&[Fault::Filler]);
    let mut session = playing(&camera, ask()).await;
    let mut eye = Eye::default();
    for _ in 0..30 {
        assert_eq!(eye.reads(&picture(&mut session).await), None);
    }
}

#[tokio::test(start_paused = true)]
async fn a_megabyte_that_is_no_rtsp_closes_the_connection() {
    let camera = camera(Coding::Jpeg);
    camera.misbehave(&[Fault::TooLarge(Large::Nonsense)]);
    let mut session = playing(&camera, ask()).await;
    let (_, error) = end(&mut session, 1).await;
    let Some(Error::Garbled { lost }) = error else {
        panic!("{error:?}");
    };
    assert!((1_000_000..1_100_000).contains(&lost), "{lost}");
}

#[tokio::test(start_paused = true)]
async fn a_picture_above_the_limit_is_refused_before_anything_opens_it() {
    for (coding, size) in [
        (Coding::Jpeg, (20_000, 20_000)),
        (H264, (8192, 8192)),
        (Coding::H265, (8192, 8192)),
    ] {
        let camera = camera(coding);
        let mut session = playing(&camera, ask()).await;
        assert_eq!(end(&mut session, 5).await, (5, None));
        camera.misbehave(&[Fault::TooLarge(Large::Points)]);
        let (_, error) = end(&mut session, 100).await;
        let (width, height) = size;
        // RFC 2435 has no room for more than 2040 points: what a JPEG claims
        // stands in the head of ONVIF's extension.
        assert_eq!(error, Some(Error::TooLarge { width, height }));
    }
}

#[tokio::test(start_paused = true)]
async fn each_limit_is_met_by_a_camera_that_breaks_it() {
    let longer = || {
        Err(Error::NotOffered(
            "the camera's answer is longer than any a camera gives".to_owned(),
        ))
    };
    for (coding, points) in [(Coding::Jpeg, 20_000), (H264, 8192), (Coding::H265, 8192)] {
        for large in Large::ALL {
            let camera = camera(coding);
            camera.misbehave(&[Fault::TooLarge(large)]);
            let outcome = match open(connect(&camera), ask()).await {
                Err(error) => Err(error),
                Ok(mut session) => {
                    assert!(session.tracks().len() <= 16);
                    session.play(Play::default()).await.unwrap();
                    let (pictures, error) = end(&mut session, 50).await;
                    error.map_or(Ok((pictures, session.counts().pictures_dropped)), Err)
                }
            };
            let expected = match large {
                // Refused before it is kept.
                Large::Head | Large::Lines | Large::Description => longer(),
                // What is beyond the limit is left out, and the rest is good.
                Large::Address | Large::Tracks => Ok((50, 0)),
                // In JPEG every picture stands by itself; else those that lean
                // on the one left out go with it.
                Large::Picture if coding == Coding::Jpeg => Ok((50, 2)),
                Large::Picture => Ok((50, 50)),
                Large::Points => Err(Error::TooLarge {
                    width: points,
                    height: points,
                }),
                Large::Nonsense => match outcome {
                    Err(Error::Garbled { .. }) => continue,
                    other => panic!("{other:?}"),
                },
            };
            assert_eq!(outcome, expected, "{coding:?} {large:?}");
        }
    }
}

#[tokio::test(start_paused = true)]
async fn the_camera_that_ships_sends_jpeg_and_nothing_else() {
    let (width, height) = (640, 360);
    let scene = crate::camera::picture::Scene::new(12, "Gate 3", width, height).unwrap();
    let plain = Stream::new(scene);
    assert_eq!(plain.coding, Coding::Jpeg);
    let camera = Camera::new(Setup::new(plain, noon()));
    let mut session = playing(&camera, ask()).await;
    let mut eye = Eye::default();
    for _ in 0..30 {
        let unit = picture(&mut session).await;
        assert!(eye.reads(&unit).unwrap().lab);
        if let Some(description) = &unit.description {
            assert_eq!(description.codec, crate::Codec::Jpeg);
        }
    }
}

/// Where a manifest switches the writers of H.264 and H.265 on for more than
/// its tests: the numbers of the lines. A dependency can stand in one line, in
/// several, or as a section of its own, and a feature can name another crate's.
fn switches(manifest: &str) -> Vec<usize> {
    let (mut tests, mut ours, mut found) = (false, false, Vec::new());
    for (line, number) in manifest.lines().zip(1..) {
        let line = line.split('#').next().unwrap_or_default();
        if line.starts_with('[') {
            tests = line.contains("dev-dependencies");
            ours = line.contains("nocturne-video");
        } else if let Some((name, _)) = line.split_once('=') {
            // In a section of ours every line is of it.
            ours = line.contains("nocturne-video") || ours && !name.contains("nocturne-");
        }
        let all = line.contains("nocturne-video/") || line.contains("nocturne-video?/");
        if !tests && ours && line.contains("testing\"") || !tests && all && line.contains("testing")
        {
            found.push(number);
        }
    }
    found
}

#[test]
fn no_manifest_of_the_product_switches_the_other_writers_on() {
    for (manifest, lines) in [
        (
            "[dependencies]\nnocturne-video = { workspace = true, features = [\"camera\"] }",
            0,
        ),
        (
            "[dependencies]\nnocturne-video = { path = \"x\", features = [\"camera\", \"testing\"] }",
            1,
        ),
        (
            "[dependencies.nocturne-video]\nworkspace = true\nfeatures = [\"testing\"]",
            1,
        ),
        (
            "[dependencies]\nnocturne-video = { features = [\n  \"testing\",\n] }",
            1,
        ),
        ("[features]\nlab = [\"nocturne-video/testing\"]", 1),
        (
            "[dev-dependencies]\nnocturne-video = { workspace = true, features = [\"testing\"] }",
            0,
        ),
        (
            "[dependencies]\nnocturne-video = \"1\"\nnocturne-app = { features = [\"testing\"] }",
            0,
        ),
    ] {
        assert_eq!(switches(manifest).len(), lines, "{manifest}");
    }
    let crates = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    let mut manifests: Vec<_> = std::fs::read_dir(&crates)
        .unwrap()
        .map(|folder| folder.unwrap().path().join("Cargo.toml"))
        .collect();
    manifests.push(crates.join("../Cargo.toml"));
    manifests.push(crates.join("../apps/desktop/src-tauri/Cargo.toml"));
    let mut read = 0;
    for manifest in manifests {
        let Ok(text) = std::fs::read_to_string(&manifest) else {
            continue;
        };
        read += 1;
        assert_eq!(switches(&text), [0; 0], "{}", manifest.display());
    }
    assert!(read > 20, "{read} manifests");
}

/// By hand, for no viewer of ours asks like this.
#[tokio::test(start_paused = true)]
async fn a_viewer_who_asks_and_never_reads_is_not_read_any_more() {
    let camera = camera(Coding::Jpeg);
    let (mut near, far) = duplex(64 * 1024);
    let served = tokio::spawn(async move { camera.serve(far, "198.51.100.7").await });
    let asked = b"OPTIONS rtsp://192.0.2.64/ RTSP/1.0\r\nCSeq: 1\r\n\r\n".repeat(1000);
    let mut sent = 0;
    while let Ok(Ok(())) =
        tokio::time::timeout(Duration::from_secs(5), near.write_all(&asked)).await
    {
        sent += asked.len();
        assert!(sent < 32 << 20, "the camera keeps every answer");
    }
    // And is given up after a while.
    served.await.unwrap();
}

#[tokio::test(start_paused = true)]
async fn a_viewer_can_want_whole_pictures_any_time_apart() {
    let camera = Camera::new(Setup {
        recorded: vec![(
            noon() - TimeDelta::seconds(20),
            noon() - TimeDelta::seconds(10),
        )],
        ..Setup::new(stream(Coding::Jpeg), noon())
    });
    let asked = Ask {
        manners: Manners {
            onvif_replay: true,
            ..Manners::default()
        },
        ..ask()
    };
    let mut session = open(connect(&camera), asked).await.unwrap();
    let play = Play {
        from: From::Clock {
            start: noon() - TimeDelta::seconds(20),
            end: None,
        },
        frames: Frames::WholeEvery(u32::MAX),
        ..Play::default()
    };
    session.play(play).await.unwrap();
    assert_eq!(end(&mut session, 10).await, (1, None));
    // What our own viewer cannot say.
    let (mut near, far) = duplex(64 * 1024);
    let served = tokio::spawn(async move { camera.serve(far, "198.51.100.7").await });
    let asked = "DESCRIBE rtsp://192.0.2.64/ RTSP/1.0\r\nCSeq: 1\r\n\r\n\
         SETUP rtsp://192.0.2.64/trackID=0 RTSP/1.0\r\nCSeq: 2\r\n\
         Transport: RTP/AVP/TCP;unicast;interleaved=0-1\r\n\r\n";
    near.write_all(asked.as_bytes()).await.unwrap();
    let mut answers = Vec::new();
    let session = loop {
        let mut some = [0; 4096];
        let length = near.read(&mut some).await.unwrap();
        answers.extend_from_slice(&some[..length]);
        let text = String::from_utf8_lossy(&answers);
        if let Some((_, rest)) = text.split_once("Session: ") {
            break rest.split(';').next().unwrap().to_owned();
        }
    };
    let asked = format!(
        "PLAY rtsp://192.0.2.64/ RTSP/1.0\r\nCSeq: 3\r\nSession: {session}\r\n\
         Require: onvif-replay\r\nRange: clock=20261225T115940Z-\r\n\
         Frames: intra/{}\r\n\r\n",
        i64::MAX
    );
    near.write_all(asked.as_bytes()).await.unwrap();
    drop(near);
    served.await.unwrap();
}
