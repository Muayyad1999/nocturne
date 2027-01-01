use std::collections::HashMap;

use pretty_assertions::assert_eq;
use serde_json::json;
use tokio::io::{AsyncReadExt, AsyncWriteExt};

use super::testing::{Fake, keep, serve_web};
use super::*;

pub(crate) fn field<'a>(seen: &'a [Observation], name: &str) -> &'a Value {
    static NOTHING: Value = Value::Null;
    seen.iter()
        .find(|seen| seen.field == name && seen.state == State::Value)
        .map_or(&NOTHING, |seen| &seen.value)
}

fn one(seen: &[Observation]) -> (&str, State, &str) {
    let [only] = seen else {
        panic!("one observation is expected: {seen:?}")
    };
    (
        &only.field,
        only.state,
        only.note.as_deref().unwrap_or_default(),
    )
}

/// What the packs know of the fields, so that no answer lands under a name no rule can see.
fn check(seen: &[Observation]) {
    let packs = nocturne_identify::Packs::built_in();
    let known: Vec<&str> = packs.fields().collect();
    for seen in seen {
        let of_a_question = seen.field.starts_with("ask.");
        assert!(
            of_a_question || known.contains(&seen.field.as_str()),
            "{} is no field",
            seen.field
        );
        assert!(seen.login.is_none(), "nobody signed in");
    }
}

fn recorded(name: &str) -> String {
    let path = format!("{}/tests/recorded/{name}", env!("CARGO_MANIFEST_DIR"));
    std::fs::read_to_string(path).unwrap()
}

const PAGE: Trace = Trace::Page {
    port: 80,
    tls: false,
};

// ------------------------------------------------------------------ the page

#[tokio::test]
async fn a_page_tells_its_server_its_title_and_its_cookies_but_not_the_number_of_the_visit() {
    let page = "HTTP/1.1 200 OK\r\nServer: Boa/0.94.14rc21\r\n\
        Set-Cookie: JSESSIONID=8f2b61aa90cd4e3fb1; Path=/; HttpOnly\r\nSet-Cookie: lang=en\r\n\r\n\
        <html><head><TITLE>\n  WEB &amp;\n Service </TITLE></head><body>hello</body></html>";
    let fake = Fake::new().web(80, &[("/", page)]);
    let seen = trace(&fake, &PAGE, &Limits::default()).await;
    check(&seen);
    assert_eq!(field(&seen, "http.status"), &json!(200));
    assert_eq!(field(&seen, "http.server"), "Boa/0.94.14rc21");
    assert_eq!(field(&seen, "http.title"), "WEB &amp; Service");
    assert_eq!(
        field(&seen, "http.cookie"),
        &json!(["JSESSIONID=…; Path=/; HttpOnly", "lang=en"])
    );
    assert_eq!(seen[0].via, "192.0.2.10:80");
    let sent = fake.was_sent();
    assert!(
        sent[0]
            .1
            .starts_with("GET / HTTP/1.1\r\nHost: 192.0.2.10\r\n")
    );
    assert!(
        sent[0]
            .1
            .contains(&format!("User-Agent: {}\r\n", manners::NAME))
    );
}

#[tokio::test]
async fn the_number_of_a_visit_is_kept_in_no_other_place_either() {
    // A cookie that is all value, and a way on that carries the number and then leads nowhere.
    let page = "HTTP/1.1 302 Found\r\nSet-Cookie: 8f2b61aa90cd4e3fb1c2; Path=/\r\n\
        Location: http://192.0.2.10:81/login?sid=8f2b61aa90cd4e3fb1c2\r\n\r\n";
    let fake = Fake::new().web(80, &[("/", page)]);
    let seen = trace(&fake, &PAGE, &Limits::default()).await;
    let (_, state, why) = one(&seen);
    assert_eq!(state, State::Closed);
    assert!(
        why.contains("http://192.0.2.10:81/login, and there"),
        "{why}"
    );
    assert!(!why.contains("8f2b"), "{why}");

    let stays = page.replace("302 Found", "200 OK");
    let fake = Fake::new().web(80, &[("/", &stays)]);
    let seen = trace(&fake, &PAGE, &Limits::default()).await;
    assert_eq!(field(&seen, "http.cookie"), "…; Path=/");
}

#[tokio::test]
async fn a_page_is_cut_at_its_limit_and_a_redirect_leaves_no_host() {
    // A page longer than what is read of one: the title at its front is there, the rest is not.
    let long = format!(
        "HTTP/1.0 200 OK\r\n\r\n<title>{}</title>{}",
        "N".repeat(9_000),
        "x".repeat(5_000_000)
    );
    let fake = Fake::new().web(80, &[("/", &long)]);
    let asked = web::Asked {
        port: 80,
        tls: false,
        path: "/",
        post: None,
    };
    let reply = web::get(
        &fake,
        &Limits::default(),
        &asked,
        nocturne_identify::PAGE_MAX,
    )
    .await
    .unwrap();
    assert_eq!(reply.body.len(), nocturne_identify::PAGE_MAX);
    assert!(!reply.whole);
    let seen = trace(&fake, &PAGE, &Limits::default()).await;
    let title = field(&seen, "http.title").as_str().unwrap();
    assert_eq!(title.len(), nocturne_identify::FIELD_MAX);

    for elsewhere in [
        "http://192.0.2.11/login",
        "http://127.0.0.1/",
        "http://169.254.169.254/latest/meta-data/",
        "//192.0.2.11/",
        "http://intranet.example/",
        "https://[2001:db8::1]/",
        "http://192.0.2.10:9100/",
        "http://192.0.2.10@192.0.2.11/",
        "gopher://192.0.2.10/",
    ] {
        let page = format!("HTTP/1.1 302 Found\r\nServer: here\r\nLocation: {elsewhere}\r\n\r\n");
        let fake = Fake::new().web(80, &[("/", &page)]);
        let seen = trace(&fake, &PAGE, &Limits::default()).await;
        assert_eq!(field(&seen, "http.status"), &json!(302), "{elsewhere}");
        assert!(seen[0].note.is_some(), "{elsewhere}: it says why");
        assert_eq!(fake.knocked(), [80], "{elsewhere}");
    }
}

#[tokio::test]
async fn a_redirect_on_the_device_is_followed_three_times_and_no_more() {
    let to =
        |path: &str| format!("HTTP/1.1 302 Found\r\nLocation: {path}\r\nContent-Length: 0\r\n\r\n");
    let fake = Fake::new()
        .web(80, &[("/", &to("http://192.0.2.10:8080/start"))])
        .web(
            8080,
            &[
                ("/start", &to("login.html")),
                (
                    "/login.html",
                    "HTTP/1.1 200 OK\r\n\r\n<title>Sign in</title>",
                ),
            ],
        );
    let seen = trace(&fake, &PAGE, &Limits::default()).await;
    assert_eq!(field(&seen, "http.title"), "Sign in");

    let round = Fake::new().web(80, &[("/", &to("/"))]);
    let seen = trace(&round, &PAGE, &Limits::default()).await;
    assert_eq!(field(&seen, "http.status"), &json!(302));
    assert_eq!(round.knocked().len(), 4, "the first and three more");
}

#[tokio::test]
async fn a_sign_in_question_is_read_and_never_answered() {
    // The words are the finding: this is how a Dahua names itself at the maker's own address.
    let asks = "HTTP/1.1 401 Unauthorized\r\nWWW-Authenticate: Digest \
        realm=\"Login to 1A2B3C4D5E6F\", qop=\"auth\", nonce=\"1234\", opaque=\"\"\r\n\
        Content-Length: 0\r\n\r\n";
    let packs = nocturne_identify::Packs::built_in();
    let fake = Fake::new()
        .web(
            80,
            &[
                ("/", asks),
                ("/cgi-bin/magicBox.cgi?action=getDeviceType", asks),
            ],
        )
        .greeting(23, b"\xff\xfd\x18\r\nLogin: ")
        .serving(554, {
            let answer = recorded("longse_unauthorized.txt");
            move |mut stream, sent| {
                let answer = answer.clone();
                async move {
                    let mut buffer = [0u8; 4096];
                    while let Ok(length) = stream.read(&mut buffer).await {
                        if length == 0 || stream.write_all(answer.as_bytes()).await.is_err() {
                            break;
                        }
                        sent.lock().unwrap().push((554, buffer[..length].to_vec()));
                    }
                }
            }
        });
    let limits = Limits::default();
    let seen = trace(&fake, &PAGE, &limits).await;
    assert_eq!(field(&seen, "http.realm"), "Login to 1A2B3C4D5E6F");
    let question = Trace::Web {
        port: 80,
        tls: false,
        question: packs.question("dahua_cgi").unwrap().clone().into(),
    };
    let seen = trace(&fake, &question, &limits).await;
    assert_eq!(field(&seen, "ask.dahua_cgi.status"), &json!(401));
    assert_eq!(field(&seen, "ask.dahua_cgi.realm"), "Login to 1A2B3C4D5E6F");
    assert_eq!(
        packs.identify(&seen, 0).builder.value.as_deref(),
        Some("dahua")
    );

    let seen = trace(&fake, &Trace::Greeting { port: 23 }, &limits).await;
    check(&seen);
    assert_eq!(field(&seen, "telnet.banner"), "Login: ");
    // Recorded from a Longse camera (tests/recorded/SOURCES.md).
    let seen = trace(&fake, &Trace::Video { port: 554 }, &limits).await;
    check(&seen);
    assert_eq!(field(&seen, "rtsp.status"), &json!(401));
    assert_eq!(field(&seen, "rtsp.realm"), "Surveillance Server");
    assert_eq!(field(&seen, "rtsp.server"), "Rtsp Server 1920*1080*20*2048");

    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    let sent = fake.was_sent();
    assert!(!sent.is_empty());
    for (port, text) in sent {
        assert!(!text.contains("Authorization"), "{port}: {text}");
        if port == 23 {
            // "I will not" about the option it offered, and not one letter.
            assert_eq!(text, "\u{fffd}\u{fffd}\u{18}");
        }
    }
    assert_eq!(
        fake.knocked().iter().filter(|port| **port == 80).count(),
        2,
        "each question once, and none again after the refusal"
    );
}

#[tokio::test]
async fn what_a_page_shows_before_it_breaks_off_is_kept() {
    let fake = Fake::new().serving(80, |mut stream, _| async move {
        let _ = stream.read(&mut [0u8; 1024]).await;
        let part =
            b"HTTP/1.1 200 OK\r\nContent-Length: 9000\r\n\r\n<title>NETSurveillance WEB</title>";
        let _ = stream.write_all(part).await;
    });
    let seen = trace(&fake, &PAGE, &Limits::default()).await;
    assert_eq!(field(&seen, "http.title"), "NETSurveillance WEB");
}

#[tokio::test]
async fn a_question_without_an_answer_says_which_kind_of_nothing_it_was() {
    let quick = Limits {
        connect_ms: 50,
        answer_ms: 50,
        ..Limits::default()
    };
    let (closed, silent, mute, broken, other) = (
        Fake::new(),
        Fake::new().silent(80),
        Fake::new().mute(80),
        Fake::new().resets(80),
        Fake::new().serving(80, |mut stream, _| async move {
            let _ = stream.write_all(b"220 mail\r\n\r\n").await;
        }),
    );
    for (fake, state) in [
        (&closed, State::Closed),
        (&silent, State::Timeout),
        (&mute, State::Timeout),
        (&broken, State::Broken),
        (&other, State::Broken),
    ] {
        let seen = trace(fake, &PAGE, &quick).await;
        let (field, was, note) = one(&seen);
        assert_eq!((field, was), ("http.status", state));
        assert!(!note.is_empty());
    }
}

// ------------------------------------------------------------------ the icon

#[test]
fn the_number_of_an_icon_is_the_one_the_open_lists_use() {
    // Made with the two programs those lists come from, Python's `codecs.encode(…, "base64")` and
    // `mmh3.hash`, over the same bytes.
    for (length, number) in [
        (1, -1_171_659_496),
        (56, -1_649_324_091),
        (57, 1_207_343_335),
        (58, -1_741_759_818),
        (1_150, -999_853_442),
    ] {
        let picture: Vec<u8> = (0..length).map(|at| (at * 37 + 11) as u8).collect();
        assert_eq!(web::icon_number(&picture), number, "{length} bytes");
    }
}

#[tokio::test]
async fn the_icon_a_page_names_is_fetched_and_a_page_in_its_place_is_none() {
    let picture = [&[0u8, 0, 1, 0, 1, 0][..], &[7; 300]].concat();
    let picture_page = [
        format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n",
            picture.len()
        )
        .into_bytes(),
        picture.clone(),
    ]
    .concat();
    let page = "HTTP/1.1 200 OK\r\n\r\n<link rel=\"stylesheet\" href=\"/a.css\">\
        <link href='img/logo.ico' type=image/x-icon rel='shortcut icon'>";
    let pages = HashMap::from([
        ("/".to_owned(), page.as_bytes().to_vec()),
        ("/img/logo.ico".to_owned(), picture_page),
    ]);
    let fake = Fake::new().pages(80, pages);
    let told = ask(&fake, &PAGE, &Limits::default()).await;
    let icon = Trace::Icon {
        port: 80,
        tls: false,
        path: "/img/logo.ico".to_owned(),
    };
    assert_eq!(told.then, std::slice::from_ref(&icon));
    let seen = trace(&fake, &icon, &Limits::default()).await;
    check(&seen);
    assert_eq!(
        field(&seen, "http.icon.mmh3"),
        &json!(web::icon_number(&picture))
    );
    assert_eq!(field(&seen, "http.icon.md5").as_str().unwrap().len(), 32);

    // Small web servers answer every address with their page, and its number would be a lie.
    let all_pages = Fake::new().web(80, &[("/favicon.ico", "HTTP/1.1 200 OK\r\n\r\n\n<HTML>")]);
    let usual = Trace::Icon {
        port: 80,
        tls: false,
        path: "/favicon.ico".to_owned(),
    };
    let seen = trace(&all_pages, &usual, &Limits::default()).await;
    assert_eq!(one(&seen).1, State::Empty);

    // An icon on another host is not fetched from there, nor from here.
    let away = "HTTP/1.1 200 OK\r\n\r\n<link rel=icon href=//192.0.2.99/i.ico>";
    let told = ask(
        &Fake::new().web(80, &[("/", away)]),
        &PAGE,
        &Limits::default(),
    )
    .await;
    assert_eq!(told.then, [usual]);
}

// ----------------------------------------------------------- the certificate

fn certificate() -> (rcgen::Certificate, rcgen::KeyPair) {
    let key = rcgen::KeyPair::generate().unwrap();
    let mut params =
        rcgen::CertificateParams::new(vec!["cam.example".into(), "192.0.2.10".into()]).unwrap();
    params.distinguished_name = rcgen::DistinguishedName::new();
    for (kind, value) in [
        (rcgen::DnType::CountryName, "CN"),
        (rcgen::DnType::OrganizationName, "Example, Ltd"),
        (rcgen::DnType::CommonName, "General Web"),
    ] {
        params.distinguished_name.push(kind, value);
    }
    params.not_after = rcgen::date_time_ymd(2035, 1, 2);
    (params.self_signed(&key).unwrap(), key)
}

fn encrypted(fake: Fake, port: u16, pages: &[(&str, &str)]) -> Fake {
    let (certificate, key) = certificate();
    let chain = vec![certificate.der().clone()];
    let key = rustls::pki_types::PrivatePkcs8KeyDer::from(key.serialize_der()).into();
    let config = rustls::ServerConfig::builder_with_provider(
        rustls::crypto::ring::default_provider().into(),
    )
    .with_safe_default_protocol_versions()
    .unwrap()
    .with_no_client_auth()
    .with_single_cert(chain, key)
    .unwrap();
    let acceptor = tokio_rustls::TlsAcceptor::from(std::sync::Arc::new(config));
    let pages: HashMap<String, Vec<u8>> = pages
        .iter()
        .map(|(path, page)| ((*path).to_owned(), page.as_bytes().to_vec()))
        .collect();
    fake.serving(port, move |stream, sent| {
        let (acceptor, pages) = (acceptor.clone(), pages.clone());
        async move {
            if let Ok(stream) = acceptor.accept(stream).await {
                serve_web(stream, port, pages, sent).await;
            }
        }
    })
}

#[tokio::test]
async fn a_certificate_tells_who_it_is_for_the_nearest_name_first() {
    let fake = encrypted(
        Fake::new(),
        443,
        &[("/", "HTTP/1.1 200 OK\r\n\r\n<title>WEB SERVICE</title>")],
    );
    let seen = trace(&fake, &Trace::Certificate { port: 443 }, &Limits::default()).await;
    check(&seen);
    assert_eq!(field(&seen, "tls.version"), "TLS 1.3");
    assert_eq!(
        field(&seen, "tls.subject"),
        r"CN=General Web,O=Example\, Ltd,C=CN"
    );
    assert_eq!(field(&seen, "tls.issuer"), field(&seen, "tls.subject"));
    assert_eq!(
        field(&seen, "tls.names"),
        &json!(["cam.example", "192.0.2.10"])
    );
    assert_eq!(field(&seen, "tls.not_after"), "2035-01-02T00:00:00Z");
    assert_eq!(field(&seen, "tls.sha256").as_str().unwrap().len(), 64);
    assert_eq!(fake.knocked(), [443], "one handshake was enough");

    let page = Trace::Page {
        port: 443,
        tls: true,
    };
    let seen = trace(&fake, &page, &Limits::default()).await;
    assert_eq!(field(&seen, "http.title"), "WEB SERVICE");
}

/// A server of ten years ago as it is on the wire: it refuses everything newer than it is, and
/// shows its certificate in clear to whoever speaks as it does.
fn old_server(version: u16) -> Fake {
    let (certificate, _) = certificate();
    let leaf = certificate.der().to_vec();
    Fake::new().serving(443, move |mut stream, sent| {
        let leaf = leaf.clone();
        async move {
            let mut front = [0u8; 5];
            if stream.read_exact(&mut front).await.is_err() {
                return;
            }
            let length = usize::from(u16::from_be_bytes([front[3], front[4]]));
            let mut hello = vec![0; length];
            stream.read_exact(&mut hello).await.unwrap();
            // The cipher it knows: RSA with AES-128 and SHA-1.
            let speaks = hello.windows(2).any(|pair| pair == [0x00, 0x2f]);
            sent.lock().unwrap().push((443, hello));
            if !speaks {
                let _ = stream.write_all(&[21, 3, 1, 0, 2, 2, 40]).await;
                return;
            }
            let piece = |kind: u8, body: &[u8]| {
                let length = (body.len() as u32).to_be_bytes();
                [&[kind], &length[1..], body].concat()
            };
            let [high, low] = version.to_be_bytes();
            let hello = [&[high, low][..], &[9; 32], &[0, 0, 0x2f, 0]].concat();
            let length = (leaf.len() as u32).to_be_bytes();
            let list = [&length[1..], &leaf].concat();
            let length = (list.len() as u32).to_be_bytes();
            let chain = [&length[1..], &list].concat();
            let all = [piece(2, &hello), piece(11, &chain), piece(14, &[])].concat();
            // The messages lie across the records wherever they end.
            for part in all.chunks(100) {
                let length = (part.len() as u16).to_be_bytes();
                let record = [&[22, high, low][..], &length, part].concat();
                if stream.write_all(&record).await.is_err() {
                    return;
                }
            }
            keep(&mut stream, 443, &sent).await;
        }
    })
}

#[tokio::test]
async fn encryption_too_old_for_us_is_an_answer() {
    for (version, name) in [
        (0x0300, "SSL 3.0"),
        (0x0301, "TLS 1.0"),
        (0x0303, "TLS 1.2"),
    ] {
        let fake = old_server(version);
        let seen = trace(&fake, &Trace::Certificate { port: 443 }, &Limits::default()).await;
        check(&seen);
        assert_eq!(field(&seen, "tls.version"), name);
        assert!(
            seen[0].note.is_some(),
            "a person is told what is wrong with it"
        );
        assert_eq!(
            field(&seen, "tls.subject"),
            r"CN=General Web,O=Example\, Ltd,C=CN"
        );
        assert_eq!(fake.knocked(), [443, 443]);
        tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        assert_eq!(
            fake.was_sent().len(),
            2,
            "two greetings and nothing after them"
        );
    }
    // Something that speaks no TLS at all is not called old.
    let ssh = Fake::new().greeting(443, b"SSH-2.0-dropbear\r\n");
    let seen = trace(&ssh, &Trace::Certificate { port: 443 }, &Limits::default()).await;
    assert_eq!(one(&seen).1, State::Broken);
}

// ------------------------------------------------------------- the greetings

#[tokio::test]
async fn a_greeting_is_taken_for_what_it_is_and_not_for_its_port() {
    let fake = Fake::new()
        .greeting(22, b"SSH-2.0-dropbear_2019.78\r\n\x00\x00\x01\x94")
        .greeting(21, b"220-Welcome\r\n220 (vsFTPd 2.3.4)\r\n")
        .greeting(
            2222,
            b"\xff\xfb\x01\xff\xfb\x03\xff\xfd\x1f\r\nMikroTik v6.49\r\nLogin: ",
        )
        .greeting(2121, b"SSH-2.0-OpenSSH_9.6\r\n")
        .greeting(23, b"\xff\xfd\x18")
        .mute(2323);
    let quick = Limits {
        answer_ms: 300,
        ..Limits::default()
    };
    let hear = async |port| trace(&fake, &Trace::Greeting { port }, &quick).await;
    for (port, name, said) in [
        (22, "ssh.banner", "SSH-2.0-dropbear_2019.78"),
        (21, "ftp.banner", "Welcome\n(vsFTPd 2.3.4)"),
        (2222, "telnet.banner", "MikroTik v6.49\r\nLogin: "),
        (2121, "ssh.banner", "SSH-2.0-OpenSSH_9.6"),
    ] {
        let seen = hear(port).await;
        check(&seen);
        assert_eq!(field(&seen, name), said, "{port}");
    }
    let seen = hear(23).await;
    assert_eq!(one(&seen).1, State::Broken, "options and no word");
    let seen = hear(2323).await;
    assert_eq!(one(&seen).1, State::Timeout);
}

// --------------------------------------------------------------- the cameras

fn rtsp(describe: &str) -> Fake {
    let (options, describe) = (recorded("dahua_options.txt"), recorded(describe));
    Fake::new().serving(554, move |mut stream, sent| {
        let (options, describe) = (options.clone(), describe.clone());
        async move {
            let mut buffer = [0u8; 4096];
            while let Ok(length) = stream.read(&mut buffer).await {
                if length == 0 {
                    break;
                }
                let asked = buffer[..length].to_vec();
                let answer = if asked.starts_with(b"OPTIONS") {
                    &options
                } else {
                    &describe
                };
                sent.lock().unwrap().push((554, asked));
                let _ = stream.write_all(answer.as_bytes()).await;
            }
        }
    })
}

#[tokio::test]
async fn a_camera_that_shows_its_video_to_everybody_is_recognised_by_what_it_describes() {
    // Recorded from a Dahua and a Hikvision camera (tests/recorded/SOURCES.md).
    let packs = nocturne_identify::Packs::built_in();
    for (file, session, builder) in [
        (
            "dahua_describe_h264_aac_onvif.txt",
            "s=Media Server\n",
            "dahua",
        ),
        // The name of its session is a habit others have as well: a hint and no answer.
        ("hikvision_describe.txt", "s=Media Presentation\n", ""),
    ] {
        let fake = rtsp(file);
        let seen = trace(&fake, &Trace::Video { port: 554 }, &Limits::default()).await;
        check(&seen);
        assert_eq!(field(&seen, "rtsp.status"), &json!(200));
        let sdp = field(&seen, "rtsp.sdp").as_str().unwrap();
        assert!(sdp.starts_with("v=0\n") && sdp.contains(session), "{sdp}");
        let builders = packs.identify(&seen, 0).builder;
        assert_eq!(builders.values().join(" "), builder);
        let sent = fake.was_sent();
        assert_eq!(sent.len(), 2);
        assert!(
            sent[1]
                .1
                .starts_with("DESCRIBE rtsp://192.0.2.10:554/ RTSP/1.0\r\n")
        );
    }
}

#[tokio::test]
async fn a_camera_tells_everybody_the_time() {
    // Recorded from an Axis P3818-PVE (crates/nocturne-onvif/tests/recorded/SOURCES.md): 13 January
    // 2026, 18:40:31.
    let body = include_str!("../../../nocturne-onvif/tests/recorded/axis_p3818_clock.xml");
    let page = format!(
        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n{body}",
        body.len()
    );
    let fake = Fake::new().web(80, &[("/onvif/device_service", &page)]);
    let clock = Trace::OnvifClock { port: 80 };
    let seen = trace(&fake, &clock, &Limits::default()).await;
    check(&seen);
    assert_eq!(field(&seen, "onvif.answers"), &json!(true));
    assert_eq!(field(&seen, "onvif.clock"), "2026-01-13T18:40:31Z");
    let note = seen[1].note.as_deref().unwrap();
    assert!(note.ends_with("behind this computer"), "{note}");
    let sent = fake.was_sent();
    assert!(sent[0].1.contains("GetSystemDateAndTime"), "{}", sent[0].1);
    assert!(!sent[0].1.contains("Security"), "no name, no password");

    let none = Fake::new().web(80, &[]);
    let seen = trace(&none, &clock, &Limits::default()).await;
    assert_eq!(one(&seen).0, "onvif.clock");
    assert_eq!(one(&seen).1, State::NotSupported);
}

// ------------------------------------------------- printers, telephones, more

fn ipp(values: &[(u8, &str, &str)]) -> Vec<u8> {
    let mut out = vec![1, 1, 0, 0, 0, 0, 0, 1, 4];
    for (tag, name, value) in values {
        out.push(*tag);
        for text in [name, value] {
            out.extend((text.len() as u16).to_be_bytes());
            out.extend(text.as_bytes());
        }
    }
    out.push(3);
    out
}

#[tokio::test]
async fn nothing_is_ever_sent_to_a_printers_raw_port() {
    let mut fake = Fake::new();
    for port in manners::PRINTS_WHAT_ARRIVES {
        fake = fake.mute(port);
    }
    let limits = Limits::default();
    for port in manners::PRINTS_WHAT_ARRIVES {
        for what in [
            Trace::Page { port, tls: false },
            Trace::Page { port, tls: true },
            Trace::Certificate { port },
            Trace::Greeting { port },
            Trace::Video { port },
            Trace::OnvifClock { port },
            Trace::Description {
                port,
                path: "/".into(),
            },
            Trace::Ports(vec![port]),
        ] {
            let seen = trace(&fake, &what, &limits).await;
            assert!(
                seen.iter().all(|seen| seen.state == State::NotAsked),
                "{what:?}: {seen:?}"
            );
        }
    }
    assert!(fake.knocked().is_empty(), "not even a connection");

    // The printer tells what it is over the printing protocol (RFC 8011), from the standard's own
    // form of an answer.
    let answer = ipp(&[
        (0x47, "attributes-charset", "utf-8"),
        (0x41, "printer-make-and-model", "HP LaserJet 600 M602"),
        (0x42, "printer-name", "HP600"),
        (0x35, "printer-location", "\0\u{2}en\0\u{7}Floor 2"),
    ]);
    let page = [
        format!(
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n",
            answer.len()
        )
        .into_bytes(),
        answer,
    ]
    .concat();
    let printer = Fake::new().pages(631, HashMap::from([("/ipp/print".into(), page)]));
    let seen = trace(&printer, &Trace::Printer, &limits).await;
    check(&seen);
    assert_eq!(field(&seen, "ipp.make_and_model"), "HP LaserJet 600 M602");
    assert_eq!(field(&seen, "ipp.name"), "HP600");
    assert_eq!(field(&seen, "ipp.location"), "Floor 2");
    let sent = printer.was_sent();
    // Get-Printer-Attributes, and nothing that prints (0x0002) or changes.
    let body = sent[0].1.split("\r\n\r\n").nth(1).unwrap();
    assert!(body.starts_with("\u{1}\u{1}\0\u{b}"), "{body:?}");
}

#[tokio::test]
async fn a_telephone_is_asked_and_never_called() {
    let fake = Fake::new().udp(5060, |_| {
        vec![
            b"SIP/2.0 401 Unauthorized\r\nUser-Agent: Yealink SIP-T46S 66.85.0.5\r\n\
              Server: none\r\nWWW-Authenticate: Digest realm=\"pbx\"\r\n\r\n"
                .to_vec(),
        ]
    });
    let seen = trace(&fake, &Trace::Telephone, &Limits::default()).await;
    check(&seen);
    assert_eq!(field(&seen, "sip.user_agent"), "Yealink SIP-T46S 66.85.0.5");
    assert_eq!(field(&seen, "sip.server"), "none");
    let sent = fake.was_sent();
    assert_eq!(
        sent.len(),
        1,
        "asked once, and no second time after the refusal"
    );
    let question = &sent[0].1;
    assert!(question.starts_with("OPTIONS sip:192.0.2.10:5060 SIP/2.0\r\n"));
    for word in ["INVITE", "REGISTER", "MESSAGE", "Authorization"] {
        assert!(!question.contains(word), "{question}");
    }
    assert!(
        question.contains("anonymous.invalid"),
        "nobody's name is told"
    );
    assert!(fake.knocked().is_empty());
}

#[tokio::test]
async fn file_sharing_is_greeted_and_not_entered() {
    let fake = Fake::new().serving(445, |mut stream, sent| async move {
        let length = stream.read_u32().await.unwrap() as usize;
        let mut asked = vec![0; length];
        stream.read_exact(&mut asked).await.unwrap();
        sent.lock().unwrap().push((445, asked));
        // By the form of MS-SMB2 2.2.4: version 3.1.1 and the number of the computer.
        let mut answer = vec![0u8; 64 + 65];
        answer[..4].copy_from_slice(b"\xfeSMB");
        answer[4] = 64;
        answer[64] = 65;
        answer[68..70].copy_from_slice(&0x0311u16.to_le_bytes());
        answer[72..88].copy_from_slice(&(0u8..16).collect::<Vec<_>>());
        stream.write_u32(answer.len() as u32).await.unwrap();
        stream.write_all(&answer).await.unwrap();
        keep(&mut stream, 445, &sent).await;
    });
    let seen = trace(&fake, &Trace::Smb, &Limits::default()).await;
    check(&seen);
    assert_eq!(field(&seen, "smb.dialect"), "SMB 3.1.1");
    assert_eq!(
        field(&seen, "smb.guid"),
        "03020100-0504-0706-0809-0a0b0c0d0e0f"
    );
    tokio::time::sleep(std::time::Duration::from_millis(20)).await;
    assert_eq!(
        fake.was_sent().len(),
        1,
        "the login that follows is not begun"
    );
}

#[tokio::test]
async fn open_closed_and_silent_ports_are_three_things() {
    let quick = Limits {
        connect_ms: 30,
        ..Limits::default()
    };
    let fake = Fake::new().mute(80).silent(443).mute(9100);
    let seen = trace(&fake, &Trace::Ports(vec![80, 443, 554, 9100]), &quick).await;
    check(&seen);
    assert_eq!(field(&seen, "ports.tcp"), &json!([80]));
    assert_eq!(field(&seen, "ports.any"), &json!([80]));
    assert_eq!(
        seen[0].note.as_deref(),
        Some("closed: 554; no answer: 443; not asked: 9100")
    );
    let closed = trace(&Fake::new(), &Trace::Ports(vec![80]), &quick).await;
    assert_eq!(
        closed[0].state,
        State::Empty,
        "it is there, and nothing is open"
    );
    let silent = trace(&Fake::new().silent(80), &Trace::Ports(vec![80]), &quick).await;
    assert_eq!(silent[0].state, State::Timeout, "nobody knows");
}

/// Windows needs two seconds to call a port closed. Nobody waits that long once another port has
/// answered, and then nobody may say that there was no answer.
#[tokio::test(start_paused = true)]
async fn a_port_that_was_not_waited_for_is_not_called_silent() {
    let mut fake = Fake::new().mute(80);
    fake.refuses_ms = 2_010;
    let seen = trace(&fake, &Trace::Ports(vec![80, 443]), &Limits::default()).await;
    assert_eq!(seen[0].note.as_deref(), Some("closed or no answer: 443"));
}

#[tokio::test]
async fn a_public_address_is_not_asked_even_when_somebody_hands_it_in() {
    let google = Direct("8.8.8.8".parse().unwrap());
    let seen = trace(&google, &PAGE, &Limits::default()).await;
    let (_, state, why) = one(&seen);
    assert_eq!(state, State::NotAsked);
    assert!(why.contains("public"), "{why}");
}

#[tokio::test]
async fn over_real_sockets_a_page_comes_and_a_closed_port_is_closed() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    let server = tokio::spawn(async move {
        let (stream, _) = listener.accept().await.unwrap();
        let pages = HashMap::from([(
            "/".to_owned(),
            b"HTTP/1.1 200 OK\r\n\r\n<title>here</title>".to_vec(),
        )]);
        serve_web(stream, port, pages, Default::default()).await;
    });
    let here = Direct("127.0.0.1".parse().unwrap());
    let page = Trace::Page { port, tls: false };
    let seen = trace(&here, &page, &Limits::default()).await;
    assert_eq!(field(&seen, "http.title"), "here");
    server.await.unwrap();
    let seen = trace(&here, &page, &Limits::default()).await;
    assert_eq!(one(&seen).1, State::Closed);

    let answering = tokio::net::UdpSocket::bind("127.0.0.1:0").await.unwrap();
    let port = answering.local_addr().unwrap().port();
    let server = tokio::spawn(async move {
        let mut buffer = [0u8; 64];
        let (length, from) = answering.recv_from(&mut buffer).await.unwrap();
        for _ in 0..2 {
            answering.send_to(&buffer[..length], from).await.unwrap();
        }
    });
    let answers = here.udp(port, b"hello", 2_000).await.unwrap();
    assert_eq!(answers, [b"hello".to_vec(), b"hello".to_vec()]);
    server.await.unwrap();
}

// ------------------------------------------------------------------ any bytes

/// The same numbers every time: a failure is one that comes back.
pub(crate) struct Dice(pub u64);

impl Dice {
    pub fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    pub fn below(&mut self, end: usize) -> usize {
        (self.next() % end.max(1) as u64) as usize
    }

    /// This text with a few bytes changed, left out, doubled, or cut off.
    pub fn spoil(&mut self, bytes: &[u8]) -> Vec<u8> {
        let mut out = bytes.to_vec();
        for _ in 0..=self.below(6) {
            if out.is_empty() {
                out.push(self.next() as u8);
            }
            let at = self.below(out.len());
            match self.below(6) {
                0 => out[at] = self.next() as u8,
                1 => out[at] = [0, 0xff, 0x7f, 0x80, b'<', b'"'][self.below(6)],
                2 => {
                    out.remove(at);
                }
                3 => out.truncate(at),
                4 => {
                    let to = at + self.below(out.len() - at).min(64);
                    let part = out[at..to].to_vec();
                    out.extend(part);
                }
                _ => out.insert(at, self.next() as u8),
            }
        }
        out
    }
}

#[tokio::test]
async fn no_answer_however_broken_stops_a_reader() {
    let began = std::time::Instant::now();
    let mut dice = Dice(0x2027_0101);
    let (leaf, _) = certificate();
    let printer = ipp(&[
        (0x41, "printer-make-and-model", "HP LaserJet 600 M602"),
        (0x36, "printer-name", "\0\u{2}en\0\u{7}Floor 2"),
    ]);
    let chain = {
        let leaf = leaf.der().to_vec();
        let length = (leaf.len() as u32).to_be_bytes();
        let list = [&length[1..], &leaf].concat();
        let length = (list.len() as u32).to_be_bytes();
        let whole = [&length[1..], &list].concat();
        let length = (whole.len() as u32).to_be_bytes();
        let message = [&[11], &length[1..], &whole].concat();
        let length = (message.len() as u16).to_be_bytes();
        [&[22, 3, 1][..], &length, &message].concat()
    };
    let mut share = vec![0u8; 130];
    share[..4].copy_from_slice(b"\xfeSMB");
    share[68..70].copy_from_slice(&0x0311u16.to_le_bytes());
    let sip = b"SIP/2.0 200 OK\r\nUser-Agent: x\r\nServer: y\r\n\r\n";
    let page = b"HTTP/1.1 302 Found\r\nLocation: /a\r\nSet-Cookie: a=b; c\r\n\
        WWW-Authenticate: Digest realm=\"a\\\"b\"\r\n\r\n<title>a</title><link rel=icon href=/i>";
    let sdp = recorded("dahua_describe_h264_aac_onvif.txt").into_bytes();
    let quick = Limits {
        answer_ms: 20,
        ..Limits::default()
    };
    let mut rounds = 0;
    while began.elapsed() < std::time::Duration::from_secs(3) {
        rounds += 1;
        paper::read(&dice.spoil(&printer), 0, "");
        let _ = windows::read(&dice.spoil(&share), 0, "");
        let _ = telephone::read(&dice.spoil(sip), 0, "");
        let mut old = certificate::OldWords::default();
        old.feed(&dice.spoil(&chain));
        let _ = old.read();
        let _ = certificate::say(String::new(), &dice.spoil(leaf.der()), None, 0, "");
        if rounds % 50 == 0 {
            for (port, answer, what) in [
                (80, &page[..], PAGE),
                (554, &sdp[..], Trace::Video { port: 554 }),
                (
                    23,
                    &b"\xff\xfd\x18\xff\xfa\x18\x01\xff\xf0\r\nLogin: "[..],
                    Trace::Greeting { port: 23 },
                ),
                (80, &page[..], Trace::OnvifClock { port: 80 }),
            ] {
                let answer = dice.spoil(answer);
                let fake = Fake::new().serving(port, move |mut stream, _| {
                    let answer = answer.clone();
                    async move {
                        let _ = stream.write_all(&answer).await;
                    }
                });
                assert!(!trace(&fake, &what, &quick).await.is_empty());
            }
        }
    }
    assert!(rounds > 500, "{rounds}");
}
