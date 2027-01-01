use pretty_assertions::assert_eq;
use serde_json::json;

use super::*;
use crate::traces::testing::Fake;
use crate::traces::tests::field;

fn packs() -> Arc<Packs> {
    Packs::built_in()
}

const REFUSES: &str = "HTTP/1.1 401 Unauthorized\r\n\
    WWW-Authenticate: Digest realm=\"Login to 1A2B3C4D5E6F\", nonce=\"1\"\r\nContent-Length: 0\r\n\r\n";

/// A camera with a page, a video server and the maker's own port. The video server's words are
/// those of a Dahua as `go2rtc` records them, like the rule that knows them.
fn camera(realm: &str) -> Fake {
    let refuses = format!(
        "RTSP/1.0 401 Unauthorized\r\nCSeq: 1\r\nWWW-Authenticate: Digest realm=\"{realm}\", nonce=\"1\"\r\n\r\n"
    );
    Fake::new()
        .web(
            80,
            &[
                ("/", "HTTP/1.1 200 OK\r\n\r\n<title>WEB SERVICE</title>"),
                ("/cgi-bin/magicBox.cgi?action=getDeviceType", REFUSES),
            ],
        )
        .serving(554, move |mut stream, _| {
            use tokio::io::{AsyncReadExt, AsyncWriteExt};
            let refuses = refuses.clone();
            async move {
                while stream
                    .read(&mut [0u8; 4096])
                    .await
                    .is_ok_and(|length| length > 0)
                {
                    let _ = stream.write_all(refuses.as_bytes()).await;
                }
            }
        })
        .mute(37777)
}

/// What was asked, without the answers: the first line of each question.
fn questions(fake: &Fake) -> Vec<String> {
    fake.was_sent()
        .iter()
        .map(|(port, text)| {
            let line = text.lines().next().unwrap_or_default();
            let words: Vec<&str> = line.split(' ').take(2).collect();
            format!("{port} {}", words.join(" "))
        })
        .collect()
}

#[tokio::test(start_paused = true)]
async fn a_camera_is_known_after_a_few_questions_and_asked_only_by_its_own_maker() {
    let packs = packs();
    let fake = camera("Login to 1A2B3C4D5E6F");
    let looked = first_look(&fake, &Look::new(&packs)).await;
    assert_eq!(looked.left, None);
    assert_eq!(field(&looked.seen, "ports.tcp"), &json!([80, 554, 37777]));
    assert_eq!(
        looked
            .seen
            .iter()
            .filter(|seen| seen.field == "ports.tcp")
            .count(),
        1,
        "the ports are one observation, however often it knocked"
    );
    let identity = packs.identify(&looked.seen, 0);
    assert_eq!(identity.builder.value.as_deref(), Some("dahua"));
    let asked = questions(&fake);
    assert!(asked.contains(&"80 GET /cgi-bin/magicBox.cgi?action=getDeviceType".to_owned()));
    assert!(
        !asked.iter().any(|question| question.contains("LAPI")
            || question.contains("ISAPI")
            || question.contains("axis-cgi")),
        "the other makers' questions are not asked: {asked:?}"
    );
    assert!(looked.connections <= manners::CONNECTIONS, "{looked:?}");
    assert!(fake.most.load(Ordering::SeqCst) <= manners::AT_ONCE);
    assert!(
        fake.was_sent()
            .iter()
            .all(|(_, text)| !text.contains("Authorization"))
    );
    assert!(
        !fake.was_sent().iter().any(|(port, _)| *port == 5060),
        "no telephone"
    );
}

#[tokio::test(start_paused = true)]
async fn something_that_serves_video_and_names_nobody_is_asked_by_every_maker_once() {
    let packs = packs();
    let fake = camera("nobody in particular");
    let looked = first_look(&fake, &Look::new(&packs)).await;
    let asked = questions(&fake);
    for path in [
        "/cgi-bin/magicBox.cgi?action=getDeviceType",
        "/LAPI/V1.0/System/DeviceBasicInfo",
        "/ISAPI/System/deviceInfo",
    ] {
        let times = asked.iter().filter(|asked| asked.contains(path)).count();
        assert!(times <= 1, "{path}: {asked:?}");
    }
    // The first of them names the maker, and then the others have nothing left to tell.
    let identity = packs.identify(&looked.seen, 0);
    assert_eq!(identity.builder.value.as_deref(), Some("dahua"));
    assert!(
        !asked.iter().any(|asked| asked.contains("ISAPI")),
        "{asked:?}"
    );
    assert!(looked.connections <= manners::CONNECTIONS);
}

#[tokio::test(start_paused = true)]
async fn a_machine_or_a_patient_is_left_alone_after_the_first_sign() {
    let packs = packs();
    for port in CAREFUL_PORTS {
        let fake = camera("x").mute(port);
        let looked = first_look(&fake, &Look::new(&packs)).await;
        assert_eq!(looked.left, Some(Left::Careful), "{port}");
        assert!(
            fake.was_sent().is_empty(),
            "{port}: knocked at, and nothing said"
        );
        assert!(
            fake.knocked()
                .iter()
                .all(|port| CAREFUL_PORTS.contains(port)),
            "{port}: {:?}",
            fake.knocked()
        );
        let before = CAREFUL_PORTS.iter().take_while(|one| **one != port).count();
        assert!(
            fake.knocked().len() <= before + manners::AT_ONCE,
            "{port}: knocked at on though it had opened: {:?}",
            fake.knocked()
        );
    }
    // Known before: then not even that.
    let known = [Observation::value("ports.any", vec![502], 0, "a scan")];
    let fake = camera("x");
    let look = Look {
        known: &known,
        ..Look::new(&packs)
    };
    let looked = first_look(&fake, &look).await;
    assert_eq!((looked.left, looked.connections), (Some(Left::Careful), 0));
    assert!(fake.knocked().is_empty());
    // Unless a person says that it may.
    let look = Look {
        allowed: true,
        ..look
    };
    assert_eq!(first_look(&fake, &look).await.left, None);
}

#[tokio::test(start_paused = true)]
async fn what_is_never_scanned_gets_not_one_packet() {
    let packs = packs();
    let never = ["192.0.2.0/24".parse().unwrap()];
    let fake = camera("x");
    let look = Look {
        never: &never,
        ..Look::new(&packs)
    };
    let looked = first_look(&fake, &look).await;
    assert_eq!(
        looked,
        Looked {
            seen: Vec::new(),
            left: Some(Left::Never),
            connections: 0
        }
    );
    assert!(fake.knocked().is_empty() && fake.was_sent().is_empty());
}

#[tokio::test(start_paused = true)]
async fn a_device_that_breaks_off_or_gets_slower_is_left() {
    let packs = packs();
    // The pages after the ports: the first question meets a reset.
    let late = Fake::new().resets(80).resets(443).resets(22).resets(23);
    // A camera that is busy does it so fast that the question does not even get out.
    let at_once = Fake::new().resets_at_once(80).resets_at_once(443);
    let at_once = at_once.resets_at_once(554).resets_at_once(8443);
    for fake in [late, at_once] {
        let looked = first_look(&fake, &Look::new(&packs)).await;
        assert_eq!(looked.left, Some(Left::Reset));
        let knocks = CAREFUL_PORTS.len() + FIRST_PORTS.len();
        assert!(
            fake.knocked().len() <= knocks + manners::AT_ONCE,
            "{:?}",
            fake.knocked()
        );
    }

    let mut fake = camera("x");
    fake.takes_ms = |nth| if nth < 15 { 20 } else { 1_500 };
    let looked = first_look(&fake, &Look::new(&packs)).await;
    assert_eq!(looked.left, Some(Left::Slower));
    assert!(
        fake.was_sent().len() <= manners::AT_ONCE,
        "{:?}",
        questions(&fake)
    );
    assert!(!looked.seen.is_empty(), "what was seen until then is kept");

    // Slow from the first moment on is its way, and no reason to go.
    let mut fake = camera("x");
    fake.takes_ms = |_| 1_100;
    assert_eq!(first_look(&fake, &Look::new(&packs)).await.left, None);
}

#[tokio::test(start_paused = true)]
async fn a_device_that_listens_everywhere_gets_fifteen_connections_and_no_more() {
    let packs = packs();
    let mut fake = Fake::new();
    for port in FIRST_PORTS {
        fake = fake.mute(port);
    }
    let looked = first_look(&fake, &Look::new(&packs)).await;
    assert_eq!(looked.left, Some(Left::Enough));
    assert_eq!(looked.connections, manners::CONNECTIONS);
    let closed = CAREFUL_PORTS.len();
    assert_eq!(fake.knocked().len(), manners::CONNECTIONS as usize + closed);
}

#[tokio::test(start_paused = true)]
async fn a_long_list_of_ports_is_cut_and_what_was_left_out_is_named() {
    let packs = packs();
    let ports: Vec<u16> = (3_000..3_060).collect();
    let look = Look {
        ports: &ports,
        ..Look::new(&packs)
    };
    let fake = Fake::new().mute(3_001).mute(3_050);
    let looked = first_look(&fake, &look).await;
    assert_eq!(fake.knocked().len(), manners::KNOCKS as usize);
    assert_eq!(looked.left, Some(Left::Enough));
    let found = looked.seen.iter().find(|seen| seen.field == "ports.tcp");
    let found = found.unwrap();
    assert_eq!(found.value, json!([3_001]));
    let note = found.note.as_deref().unwrap();
    assert!(
        note.contains("not asked: 3025, ") && note.ends_with("3059"),
        "{note}"
    );
}

#[tokio::test(start_paused = true)]
async fn a_silent_address_is_given_up_after_a_few_knocks() {
    let packs = packs();
    let mut fake = Fake::new();
    for port in FIRST_PORTS.into_iter().chain(CAREFUL_PORTS) {
        fake = fake.silent(port);
    }
    let began = Instant::now();
    let looked = first_look(&fake, &Look::new(&packs)).await;
    assert!(fake.knocked().len() < 20, "{:?}", fake.knocked());
    assert!(began.elapsed() < Duration::from_millis(manners::LOOK_MS));
    let ports = looked
        .seen
        .iter()
        .find(|seen| seen.field == "ports.tcp")
        .unwrap();
    assert_eq!(
        ports.state,
        State::Timeout,
        "nobody knows, which is not the same as closed"
    );
}

#[tokio::test(start_paused = true)]
async fn what_was_seen_before_the_time_was_up_is_kept() {
    let packs = packs();
    let look = Look {
        within_ms: 3_000,
        ..Look::new(&packs)
    };
    // It answers its ports and lets every question hang.
    let fake = Fake::new().mute(80).mute(554).mute(22);
    let began = Instant::now();
    let looked = first_look(&fake, &look).await;
    assert_eq!(looked.left, Some(Left::Time));
    assert!(began.elapsed() <= Duration::from_millis(3_100));
    assert_eq!(field(&looked.seen, "ports.tcp"), &json!([80, 554, 22]));
}

#[tokio::test(start_paused = true)]
async fn a_question_that_is_switched_off_is_not_asked() {
    let packs = packs();
    let off = [
        "video".to_owned(),
        "snmp_engine".to_owned(),
        "dahua_cgi".to_owned(),
    ];
    let fake = camera("Login to 1A2B3C4D5E6F");
    let look = Look {
        off: &off,
        ..Look::new(&packs)
    };
    first_look(&fake, &look).await;
    let asked = fake.was_sent();
    assert!(asked.iter().any(|(port, _)| *port == 80));
    assert!(
        !asked.iter().any(|(port, _)| matches!(port, 554 | 161)),
        "{:?}",
        questions(&fake)
    );
    assert!(
        !questions(&fake)
            .iter()
            .any(|asked| asked.contains("magicBox"))
    );
}

#[tokio::test(start_paused = true)]
async fn a_telephone_is_greeted_as_one_when_something_says_that_it_is() {
    let packs = packs();
    let known = [Observation::value(
        "lldp.capabilities",
        vec!["telephone"],
        0,
        "the switch",
    )];
    let phone = || {
        Fake::new().udp(5060, |_| {
            vec![b"SIP/2.0 200 OK\r\nUser-Agent: Yealink SIP-T46S 66.85.0.5\r\n\r\n".to_vec()]
        })
    };
    let fake = phone();
    let looked = first_look(
        &fake,
        &Look {
            known: &known,
            ..Look::new(&packs)
        },
    )
    .await;
    assert_eq!(
        field(&looked.seen, "sip.user_agent"),
        "Yealink SIP-T46S 66.85.0.5"
    );
    let fake = phone();
    first_look(&fake, &Look::new(&packs)).await;
    assert!(
        !fake.was_sent().iter().any(|(port, _)| *port == 5060),
        "nothing says so"
    );
}

#[tokio::test(start_paused = true)]
async fn devices_behind_one_port_share_its_pace() {
    let packs = packs();
    let pace = Arc::new(Pace::new(manners::BEHIND_ONE_PORT));
    let look = Look {
        paces: vec![pace],
        ..Look::new(&packs)
    };
    let (one, two) = (camera("x"), camera("x"));
    let began = Instant::now();
    futures::future::join(first_look(&one, &look), first_look(&two, &look)).await;
    let connections = (one.knocked().len() + two.knocked().len()) as u32;
    let least = Duration::from_secs(1) * (connections - 1) / manners::BEHIND_ONE_PORT;
    assert!(
        began.elapsed() >= least,
        "{:?} for {connections}",
        began.elapsed()
    );
}

#[tokio::test(start_paused = true)]
async fn a_device_that_sends_without_end_is_cut_off() {
    let packs = packs();
    let fake = Fake::new().serving(80, |mut stream, _| async move {
        use tokio::io::AsyncWriteExt;
        let _ = stream.write_all(b"HTTP/1.1 200 OK\r\n\r\n").await;
        while stream.write_all(&[b'x'; 4096]).await.is_ok() {}
    });
    let look = Look {
        limits: Limits {
            bytes: 32 * 1024,
            ..Limits::default()
        },
        ..Look::new(&packs)
    };
    let looked = first_look(&fake, &look).await;
    assert_eq!(looked.left, Some(Left::Enough));
}

/// What MikroTik's Cloud Hosted Router answered on 1 January 2027, versions 7.16.2 and 6.49.17, asked
/// by `examples/who_is_there.rs`. The one of version 6 was still making its keys: its SSH port took
/// the connection and said nothing.
#[tokio::test(start_paused = true)]
async fn a_router_is_known_by_its_greetings_and_no_question_for_cameras_is_sent_to_it() {
    let packs = packs();
    for (title, ftp, ssh) in [
        (
            "RouterOS",
            "220 MikroTik FTP server (MikroTik 7.16.2) ready\r\n",
            Some("SSH-2.0-ROSSSH\r\n"),
        ),
        (
            "RouterOS router configuration page",
            "220 MikroTik FTP server (MikroTik 6.49.17) ready\r\n",
            None,
        ),
    ] {
        let page = format!("HTTP/1.1 200 OK\r\n\r\n<title>{title}</title>");
        let fake = Fake::new()
            .web(80, &[("/", &page)])
            .greeting(21, ftp.as_bytes())
            .greeting(23, b"Login: ")
            .mute(8291);
        let fake = match ssh {
            Some(banner) => fake.greeting(22, banner.as_bytes()),
            None => fake.mute(22),
        };
        let looked = first_look(&fake, &Look::new(&packs)).await;
        assert_eq!(looked.left, None, "{looked:?}");
        assert_eq!(field(&looked.seen, "http.title"), title);
        let identity = packs.identify(&looked.seen, 0);
        assert_eq!(identity.brand.value.as_deref(), Some("mikrotik"));
        assert!(identity.kind.values().contains(&"router".to_owned()));
        let asked = questions(&fake);
        assert!(
            asked.iter().all(|question| !question.starts_with("80 ")
                || question == "80 "
                || question == "80 GET /"
                || question == "80 GET /favicon.ico"),
            "{asked:?}"
        );
    }
}

/// Windows asks a closed port four times more before it says so, which takes two seconds (seen on
/// its build machines, 1 January 2027).
#[tokio::test(start_paused = true)]
async fn a_computer_that_is_slow_to_call_a_port_closed_sees_the_same() {
    let packs = packs();
    let mut slow = camera("x");
    slow.refuses_ms = 2_010;
    let began = Instant::now();
    let looked = first_look(&slow, &Look::new(&packs)).await;
    let slowly = began.elapsed();
    assert_eq!(looked.left, None);
    let began = Instant::now();
    let quick = first_look(&camera("x"), &Look::new(&packs)).await;
    let more = slowly - began.elapsed();
    assert!(more < Duration::from_secs(5), "{more:?} longer");
    let (slowly, quickly) = (
        packs.identify(&looked.seen, 0),
        packs.identify(&quick.seen, 0),
    );
    assert_eq!(slowly.kind.values(), quickly.kind.values());
    assert_eq!(slowly.kind.word, quickly.kind.word);
    assert_eq!(slowly.builder.value, quickly.builder.value);

    // The first ports of all are closed, and the one that is open comes late.
    let mut late = Fake::new().greeting(21, b"220 ready\r\n");
    late.refuses_ms = 2_010;
    let looked = first_look(&late, &Look::new(&packs)).await;
    assert_eq!(field(&looked.seen, "ftp.banner"), "ready");

    // None is open, and somebody is there all the same.
    let mut closed = Fake::new();
    closed.refuses_ms = 2_010;
    let looked = first_look(&closed, &Look::new(&packs)).await;
    let ports = looked.seen.iter().find(|seen| seen.field == "ports.tcp");
    assert_eq!(ports.unwrap().state, State::Empty);
    assert_eq!(looked.left, None, "in time");
}
