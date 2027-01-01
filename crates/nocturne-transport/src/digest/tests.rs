//! The answers were worked out a second time with Python's `hashlib`, those of
//! the standards' own examples are the ones printed there.

use super::*;

/// The nonces of the example in RFC 7616, 3.9.1.
const NONCE: &str = "7ypf/xlj9XXwfDPEoM4URrv/xwf94BcCAzFZH4GiTo0v";
const OURS: &str = "f2/wE4q74E6zIJEtWaHKaf5wv/H5QzzpXusqGemxURZJ";

/// A name and a password made of the signs that go wrong: quotes, the
/// backslash, colons, percent signs, spaces at the end, other alphabets.
const ODD_NAME: &str = "a \"quoted\" \\ name: ü€ %41 ";
const ODD_PASSWORD: &str = "\"\\ :@/?#%&=+;,'`~!$^*()[]{}<>| äöü ₪ 密码";

fn door(name: &str, password: &str) -> SignIn {
    SignIn::new(Some(Login::new(name, password)), Basic::Never)
}

/// Signs a request with a nonce of ours that is known, and gives the line as
/// text.
fn signed(door: &mut SignIn, method: &str, uri: &str, ours: &str) -> String {
    let line = door
        .sign_with(method, uri, || ours.to_owned())
        .expect("a signature")
        .expect("a challenge to answer");
    String::from_utf8(line.as_bytes().to_vec()).expect("text")
}

fn parameter(line: &str, name: &str) -> Option<String> {
    let read = challenges([line]);
    assert_eq!(read.len(), 1, "{line}");
    read[0]
        .parameter(name)
        .map(|value| String::from_utf8(value.to_vec()).expect("text"))
}

/// What a device does with an answer: works the response out from the
/// password it knows and from what stands in the line, and compares.
fn a_device_takes(line: &[u8], method: &str, uri: &str, name: &str, password: &str) -> bool {
    let read = challenges([line]);
    let answer = &read[0];
    let get = |name: &str| answer.parameter(name).unwrap_or_default();
    let (algorithm, session) =
        Algorithm::named(answer.parameter("algorithm").unwrap_or(b"MD5")).expect("an algorithm");
    let mut key = algorithm.hash(&[name.as_bytes(), get("realm"), password.as_bytes()]);
    if session {
        key = algorithm.hash(&[key.as_bytes(), get("nonce"), get("cnonce")]);
    }
    let request = algorithm.hash(&[method.as_bytes(), uri.as_bytes()]);
    let expected = if answer.parameter("qop").is_some() {
        algorithm.hash(&[
            key.as_bytes(),
            get("nonce"),
            get("nc"),
            get("cnonce"),
            get("qop"),
            request.as_bytes(),
        ])
    } else {
        algorithm.hash(&[key.as_bytes(), get("nonce"), request.as_bytes()])
    };
    get("username") == name.as_bytes()
        && get("uri") == uri.as_bytes()
        && get("response") == expected.as_bytes()
}

#[test]
fn the_examples_of_the_standards_come_out_as_printed() {
    let of_7616 = |algorithm: &str| {
        format!(
            "Digest realm=\"http-auth@example.org\", qop=\"auth, auth-int\", \
             algorithm={algorithm}, nonce=\"{NONCE}\", \
             opaque=\"FQhe/qaU925kfnzjCev0ciny7QMkPqMAFRtzCUYo5tdS\""
        )
    };
    for (algorithm, expected) in [
        ("MD5", "8ca523f5e9506fed4657c9700eebdbec"),
        (
            "SHA-256",
            "753927fa0e85d155564e2e272a28d1802ca10daf4496794697cf8db5856cb6c1",
        ),
    ] {
        let mut door = door("Mufasa", "Circle of Life");
        door.refused([of_7616(algorithm)]).unwrap();
        let line = signed(&mut door, "GET", "/dir/index.html", OURS);
        assert_eq!(parameter(&line, "response").as_deref(), Some(expected));
        assert_eq!(parameter(&line, "algorithm").as_deref(), Some(algorithm));
        assert_eq!(
            parameter(&line, "opaque").as_deref(),
            Some("FQhe/qaU925kfnzjCev0ciny7QMkPqMAFRtzCUYo5tdS")
        );
        // RFC 7616, 3.4: these three without quotes, everything else with.
        assert!(line.contains(&format!("algorithm={algorithm}")), "{line}");
        assert!(line.contains("nc=00000001, qop=auth"), "{line}");
    }

    // RFC 2617, 3.5, and the same without `qop`, which is RFC 2069.
    let mut door = door("Mufasa", "Circle Of Life");
    door.refused([r#"Digest realm="testrealm@host.com", qop="auth,auth-int",
        nonce="dcd98b7102dd2f0e8b11d0f600bfb0c093", opaque="5ccc069c403ebaf9f0171e9517f40e41""#])
        .unwrap();
    let line = signed(&mut door, "GET", "/dir/index.html", "0a4f113b");
    assert_eq!(
        parameter(&line, "response").as_deref(),
        Some("6629fae49393a05397450978507c4ef1")
    );
}

/// The answer most cameras ask for on RTSP: no quality of protection, no
/// algorithm. What they did not name is not sent to them either.
#[test]
fn a_challenge_without_quality_or_algorithm_gets_the_short_answer() {
    let mut door = door("Mufasa", "CircleOfLife");
    door.refused([
        r#"Digest realm="testrealm@host.com", nonce="dcd98b7102dd2f0e8b11d0f600bfb0c093""#,
    ])
    .unwrap();
    assert_eq!(
        signed(&mut door, "GET", "/dir/index.html", OURS),
        "Digest username=\"Mufasa\", realm=\"testrealm@host.com\", \
         nonce=\"dcd98b7102dd2f0e8b11d0f600bfb0c093\", uri=\"/dir/index.html\", \
         response=\"1949323746fe6a43ef61f9606e7febea\""
    );
}

#[test]
fn a_session_key_is_made_with_the_first_nonce_and_kept() {
    for (algorithm, second) in [
        ("MD5-sess", "6914b51e16f9459d9abc967ad41c4599"),
        (
            "SHA-256-sess",
            "6bb0010aa4bdf46422a798c509ea32e256f27bd37de5cc3bdf8ed51e1d77d650",
        ),
    ] {
        let mut door = door("Mufasa", "Circle of Life");
        door.refused([format!(
            "Digest realm=\"http-auth@example.org\", qop=auth, algorithm={algorithm}, \
             nonce=\"{NONCE}\""
        )])
        .unwrap();
        let first = signed(&mut door, "GET", "/dir/index.html", OURS);
        assert_eq!(parameter(&first, "nc").as_deref(), Some("00000001"));
        // Whoever reads the standard as "the nonce of the first answer" and
        // whoever reads it as "the nonce of this answer" finds the same one.
        let line = signed(&mut door, "GET", "/dir/index.html", "another");
        assert_eq!(parameter(&line, "cnonce").as_deref(), Some(OURS));
        assert_eq!(parameter(&line, "nc").as_deref(), Some("00000002"));
        assert_eq!(parameter(&line, "response").as_deref(), Some(second));
    }
    // Without a quality of protection our nonce would never reach the device.
    let mut door = door("Mufasa", "Circle of Life");
    assert_eq!(
        door.refused(["Digest realm=\"r\", algorithm=MD5-sess, nonce=\"n\""]),
        Err(Refusal::Unknown {
            offered: "Digest".to_owned()
        })
    );
}

#[test]
fn a_name_and_a_password_with_every_odd_sign_are_signed_as_they_are() {
    let uri = "rtsp://192.0.2.7:554/cam/realmonitor?channel=1&subtype=0";
    for (rest, expected) in [
        ("", "1314a7329af7a17a1b6853905f798abd"),
        (
            ", algorithm=SHA-256, qop=\"auth\"",
            "b4cb4b04153a8d550da5cc0e1d93a516584187b1f3b158febf60cf295a1da785",
        ),
    ] {
        let mut door = door(ODD_NAME, ODD_PASSWORD);
        door.refused([format!(
            r#"Digest realm="Login to \"4K\\00\"", nonce="abc"{rest}"#
        )])
        .unwrap();
        let line = signed(&mut door, "DESCRIBE", uri, "c0");
        assert_eq!(parameter(&line, "response").as_deref(), Some(expected));
        assert_eq!(parameter(&line, "username").as_deref(), Some(ODD_NAME));
        assert!(
            line.starts_with(
                r#"Digest username="a \"quoted\" \\ name: ü€ %41 ", realm="Login to \"4K\\00\"""#
            ),
            "{line}"
        );
        assert!(a_device_takes(
            line.as_bytes(),
            "DESCRIBE",
            uri,
            ODD_NAME,
            ODD_PASSWORD
        ));
        assert!(!a_device_takes(
            line.as_bytes(),
            "DESCRIBE",
            uri,
            ODD_NAME,
            ODD_PASSWORD.trim_end_matches('码')
        ));
    }
}

/// A realm somebody wrote in Latin-1. Read as text and written again it would
/// be another one, the answer wrong, and the account locked after a few.
#[test]
fn a_realm_in_another_character_set_comes_back_byte_for_byte() {
    let mut door = door("admin", "x");
    door.refused([&b"Digest realm=\"\xdcberwachung\", nonce=\"abc\""[..]])
        .unwrap();
    let line = door.sign("OPTIONS", "*").unwrap().unwrap();
    let expected: &[u8] = b"Digest username=\"admin\", realm=\"\xdcberwachung\", nonce=\"abc\", \
        uri=\"*\", response=\"d2856c6ef83fe535d5a3a2fbbd8f2670\"";
    assert_eq!(line.as_bytes(), expected);
}

#[test]
fn a_device_that_wants_the_name_hashed_gets_it_hashed() {
    let mut door = door("Jäsøn Doe", "Secret, or not?");
    door.refused([format!(
        "Digest realm=\"api@example.org\", qop=\"auth\", algorithm=SHA-256, \
         nonce=\"{NONCE}\", charset=UTF-8, userhash=true"
    )])
    .unwrap();
    let line = signed(&mut door, "GET", "/doe.json", OURS);
    assert_eq!(
        parameter(&line, "username").as_deref(),
        Some("5a1a8a47df5c298551b9b42ba9b05835174a5bd7d511ff7fe9191d8e946fc4e7")
    );
    assert_eq!(parameter(&line, "userhash").as_deref(), Some("true"));
    assert_eq!(
        parameter(&line, "response").as_deref(),
        Some("913169fa139e6b865c402c5ac02b894a9f4bc5ad37d6d41075fce92e6d237929")
    );
}

#[test]
fn the_strongest_offer_is_taken_however_the_offers_are_written() {
    let one_line = r#"Basic realm="b", Digest realm="weak", nonce="1", algorithm=MD5, Digest realm="strong", nonce="2", algorithm=SHA-256, NTLM"#;
    let lines = [
        r#"Digest realm="strong", nonce="2", algorithm=SHA-256"#,
        r#"Digest realm="weak", nonce="1", algorithm=MD5"#,
        r#"Basic realm="b""#,
    ];
    let untidy = [
        "digest REALM = weak ,, nonce = 1 , ALGORITHM = md5",
        "DIGEST realm=strong , nonce=2, algorithm=\"sha-256\" ,",
    ];
    let odd_first = [
        r#"Digest realm="x", nonce="0", algorithm=SHA-512-256"#,
        r#"Negotiate YIIC5a=="#,
        r#"Digest realm="strong", nonce="2", algorithm=SHA-256-sess, qop="auth-int, auth""#,
        r#"Digest realm="also strong", nonce="3", algorithm=MD5"#,
    ];
    for offer in [&[one_line][..], &lines, &untidy, &odd_first] {
        let mut door = door("admin", "x");
        door.refused(offer).unwrap();
        let line = signed(&mut door, "GET", "/", "c");
        assert_eq!(
            parameter(&line, "realm").as_deref(),
            Some("strong"),
            "{offer:?}"
        );
        assert_eq!(parameter(&line, "nonce").as_deref(), Some("2"));
    }
}

#[test]
fn a_refused_login_is_never_sent_a_second_time() {
    let ask = |nonce: &str| format!("Digest realm=\"cam\", nonce=\"{nonce}\"");
    let refused = Err(Refusal::Refused {
        realm: "cam".to_owned(),
    });
    let mut door = door("admin", "wrong");
    door.refused([ask("1")]).unwrap();
    signed(&mut door, "DESCRIBE", "rtsp://c/", "c");
    // A fresh nonce, as every refusal brings one, and no word that the old one
    // was used up: it is the login.
    assert_eq!(door.refused([ask("2")]), refused);
    // From here on nothing is signed, however often the device asks.
    assert!(matches!(
        door.sign("DESCRIBE", "rtsp://c/"),
        Err(Refusal::Refused { .. })
    ));
    assert_eq!(door.refused([format!("{}, stale=true", ask("3"))]), refused);
    assert!(door.sign("DESCRIBE", "rtsp://c/").is_err());
}

#[test]
fn a_used_up_nonce_is_answered_once_more_and_not_for_ever() {
    let ask =
        |nonce: &str| format!("Digest realm=\"cam\", nonce=\"{nonce}\", stale=TRUE, qop=auth");
    let mut door = door("admin", "x");
    door.refused(["Digest realm=\"cam\", nonce=\"1\", qop=auth"])
        .unwrap();
    signed(&mut door, "DESCRIBE", "rtsp://c/", "c");
    door.refused([ask("2")]).unwrap();
    let line = signed(&mut door, "DESCRIBE", "rtsp://c/", "c");
    assert_eq!(parameter(&line, "nonce").as_deref(), Some("2"));
    // The count belongs to the nonce.
    assert_eq!(parameter(&line, "nc").as_deref(), Some("00000001"));
    assert!(door.refused([ask("3")]).is_err());

    // A device that says "used up" and hands out the same nonce again is not
    // believed.
    let mut door = self::door("admin", "x");
    door.refused([ask("1")]).unwrap();
    signed(&mut door, "DESCRIBE", "rtsp://c/", "c");
    assert!(door.refused([ask("1")]).is_err());
}

/// Cameras whose nonces run out in the middle of a stream seldom say
/// `stale=true`. The login was good a moment ago, so it is not the login.
#[test]
fn a_login_that_was_taken_is_signed_once_more_with_a_new_nonce() {
    let ask = |realm: &str, nonce: &str| format!("Digest realm=\"{realm}\", nonce=\"{nonce}\"");
    let taken = || {
        let mut door = door("admin", "x");
        door.refused([ask("cam", "1")]).unwrap();
        signed(&mut door, "DESCRIBE", "rtsp://c/", "c");
        door.accepted();
        door
    };
    let mut door = taken();
    for nonce in ["2", "3", "4"] {
        signed(&mut door, "OPTIONS", "*", "c");
        door.refused([ask("cam", nonce)]).unwrap();
        signed(&mut door, "OPTIONS", "*", "c");
        door.accepted();
    }

    // The password was changed meanwhile: one more answer, not two.
    let mut door = taken();
    signed(&mut door, "OPTIONS", "*", "c");
    door.refused([ask("cam", "2")]).unwrap();
    signed(&mut door, "OPTIONS", "*", "c");
    assert!(door.refused([ask("cam", "3")]).is_err());

    // Another device answers at this address now. It gets no answer that was
    // worked out for the first one.
    let mut door = taken();
    signed(&mut door, "OPTIONS", "*", "c");
    assert_eq!(
        door.refused([ask("another cam", "2")]),
        Err(Refusal::Refused {
            realm: "cam".to_owned()
        })
    );

    // The same nonce again: this login may not do this.
    let mut door = taken();
    signed(&mut door, "TEARDOWN", "*", "c");
    assert!(door.refused([ask("cam", "1")]).is_err());
}

#[test]
fn a_readable_password_is_sent_only_where_it_was_allowed() {
    let only = r#"Basic realm="Old camera""#;
    let mut door = door("admin", "x");
    assert_eq!(
        door.refused([only]),
        Err(Refusal::OnlyBasic {
            realm: "Old camera".to_owned()
        })
    );
    assert!(door.sign("GET", "/").is_err());

    let login = Login::new("admin", "pass: wörd ");
    let mut door = SignIn::new(Some(login.clone()), Basic::Allowed);
    door.refused([only]).unwrap();
    let line = door.sign("GET", "/").unwrap().unwrap();
    assert_eq!(line.as_bytes(), b"Basic YWRtaW46cGFzczogd8O2cmQg");
    // Refused there, it is refused.
    assert!(door.refused([only]).is_err());

    // Where a digest is offered beside it the password is not sent, allowed
    // or not, and not after a refusal either.
    let mut door = SignIn::new(Some(login), Basic::Allowed);
    door.refused([only, r#"Digest realm="Old camera", nonce="1""#])
        .unwrap();
    assert!(signed(&mut door, "GET", "/", "c").starts_with("Digest "));
    assert!(door.refused([only]).is_err());
    assert!(door.sign("GET", "/").is_err());
}

#[test]
fn what_cannot_be_answered_is_said_with_its_name() {
    let unknown = |offered: &str| {
        Err(Refusal::Unknown {
            offered: offered.to_owned(),
        })
    };
    for (offer, says) in [
        (&["NTLM", "Negotiate"][..], "NTLM, Negotiate"),
        (
            &["Digest realm=\"r\", nonce=\"n\", qop=\"auth-int\""],
            "Digest",
        ),
        (
            &["Digest realm=\"r\", nonce=\"n\", algorithm=SHA-512-256"],
            "Digest",
        ),
        (&["Digest realm=\"r\""], "Digest"),
        (&[], "it names none"),
    ] {
        assert_eq!(
            door("admin", "x").refused(offer),
            unknown(says),
            "{offer:?}"
        );
    }
    let mut nobody = SignIn::new(None, Basic::Never);
    assert!(nobody.sign("DESCRIBE", "rtsp://c/").unwrap().is_none());
    assert_eq!(
        nobody.refused(["Digest realm=\"Login to 1A2B\", nonce=\"n\""]),
        Err(Refusal::NoLogin {
            realm: "Login to 1A2B".to_owned()
        })
    );
}

#[test]
fn neither_name_nor_realm_can_write_a_line_of_its_own() {
    let mut door = door("admin\r\nX-Evil: 1", "x");
    door.refused(["Digest realm=\"r\", nonce=\"n\""]).unwrap();
    assert!(matches!(door.sign("GET", "/"), Err(Refusal::Unsendable)));

    let mut door = self::door("admin", "x");
    door.refused([
        "Digest realm=\"r\r\nX-Evil: 1\", nonce=\"n\0n\", opaque=\"\u{7f}\", algorithm=\"\r\nMD5\"",
    ])
    .unwrap();
    let line = signed(&mut door, "GET", "/", "c");
    assert!(!line.contains(char::is_control), "{line:?}");
    let told = door
        .refused(["Digest realm=\"r\", nonce=\"m\""])
        .unwrap_err();
    assert!(!told.to_string().contains(char::is_control), "{told}");
}

#[test]
fn nothing_that_can_be_printed_shows_the_password() {
    // Long enough that no hash or nonce holds it by chance.
    let password = "correct horse battery staple";
    let mut seen = String::new();
    let mut look = |what: &dyn std::fmt::Debug| seen.push_str(&format!("{what:?}\n{what:#?}\n"));
    let login = Login::new("admin", password);
    look(&login);
    assert_eq!(format!("{login:?}"), "Login");
    for basic in [Basic::Never, Basic::Allowed] {
        for offer in [
            "Digest realm=\"r\", nonce=\"n\"",
            "Basic realm=\"r\"",
            "NTLM",
        ] {
            let mut door = SignIn::new(Some(login.clone()), basic);
            look(&door);
            look(&door.refused([offer]));
            look(&door.sign("GET", "/"));
            look(&door);
            if let Err(refusal) = door.refused([offer]) {
                look(&refusal);
                look(&refusal.to_string());
            }
            look(&door);
        }
    }
    assert!(seen.contains("Authorization"), "nothing was signed: {seen}");
    for spelled in [
        password.to_owned(),
        BASE64.encode(format!("admin:{password}")),
        Algorithm::Md5.hash(&[b"admin", b"r", password.as_bytes()]),
    ] {
        assert!(!seen.contains(&spelled), "{spelled} in {seen}");
    }
}

/// The same twenty thousand broken challenges in every run.
#[test]
fn broken_and_hostile_challenges_do_no_harm() {
    let mut state = 0x5349_474e_u64;
    let mut random = move |below: usize| {
        state ^= state >> 12;
        state ^= state << 25;
        state ^= state >> 27;
        (state.wrapping_mul(0x2545_f491_4f6c_dd1d) >> 33) as usize % below
    };
    let real: [&[u8]; 5] = [
        br#"Digest realm="Login to 4K02A5BPAZ", qop="auth", nonce="1677721600", opaque="e2f1""#,
        br#"Digest realm="IP Camera(C1234)", nonce="3a:b", stale="FALSE", algorithm="MD5", Basic realm="x""#,
        br#"Digest realm="a\"b\\", nonce="", Digest realm="c", nonce="d", algorithm=SHA-256-sess, qop="auth""#,
        br#"Basic realm="", Negotiate YIIC==, NTLM"#,
        b"Digest qop=\"auth\xff\", nonce=\"\xc3\x28\", userhash=true",
    ];
    let signs = b"\"\\,= \t\r\n\0;:\xff\x7fDigest";
    for _ in 0..20_000 {
        let mut line = real[random(real.len())].to_vec();
        for _ in 0..random(6) {
            let at = random(line.len() + 1);
            match random(5) {
                0 => line.truncate(at),
                1 => line.insert(at, signs[random(signs.len())]),
                2 if at < line.len() => line[at] = signs[random(signs.len())],
                3 if at < line.len() => {
                    line.remove(at);
                }
                _ => line.extend_from_within(at..),
            }
        }
        let read = challenges([&line]);
        assert!(read.len() <= 16);
        let mut door = SignIn::new(Some(Login::new(ODD_NAME, "x")), Basic::Allowed);
        for _ in 0..4 {
            match door.refused([&line]) {
                Ok(()) => {
                    // The name has a colon, which Basic cannot carry.
                    let Ok(Some(signed)) = door.sign("GET", "/") else {
                        continue;
                    };
                    let bytes = signed.as_bytes();
                    assert!(!bytes.iter().any(u8::is_ascii_control), "{line:?}");
                    // Everything the device wrote may need a backslash.
                    assert!(bytes.len() <= 2 * line.len() + 400, "{line:?}");
                }
                Err(refusal) => {
                    let told = refusal.to_string();
                    assert!(!told.contains(char::is_control), "{told:?}");
                    assert!(told.chars().count() < 2_200, "{told:?}");
                }
            }
        }
    }
}

#[test]
fn a_device_that_never_stops_asking_is_read_up_to_a_limit() {
    let endless = "Digest realm=\"r\", nonce=\"n\", ".repeat(100_000);
    assert!(challenges([&endless]).len() <= 16);
    let many = vec!["Basic realm=\"r\""; 10_000];
    assert!(challenges(many).len() <= 16);
    let mut wide = "Digest nonce=\"n\"".to_owned();
    for index in 0..500 {
        wide.push_str(&format!(", p{index}=1"));
    }
    wide.push_str(", realm=\"late\"");
    let read = challenges([&wide]);
    assert_eq!(read[0].parameter("nonce"), Some(&b"n"[..]));
    assert_eq!(read[0].parameter("realm"), None);
    let long = format!("Digest realm=\"{}\", nonce=\"n\"", "r".repeat(1_000_000));
    assert!(challenges([&long])[0].realm().chars().count() <= 121);
}

#[test]
fn a_login_that_belongs_to_one_realm_is_given_to_no_other() {
    let login = Login::new("admin", "secret").only_for("Login to 1A2B");
    let mut door = SignIn::new(Some(login.clone()), Basic::Allowed);
    for stranger in [
        r#"Digest realm="Login to 9F9F", nonce="1""#,
        r#"Basic realm="Login to 9F9F""#,
    ] {
        let mut other = SignIn::new(Some(login.clone()), Basic::Allowed);
        assert_eq!(
            other.refused([stranger]),
            Err(Refusal::OtherRealm {
                realm: "Login to 9F9F".to_owned()
            })
        );
        assert!(other.sign("GET", "/").is_err());
    }
    assert!(!login.was_used(), "nothing was made of it");

    door.refused([r#"Digest realm="Login to 1A2B", nonce="1""#])
        .unwrap();
    assert!(door.sign("GET", "/").unwrap().is_some());
    // It was sent, so a no to it is a no, by whatever name.
    assert!(matches!(
        door.refused([r#"Digest realm="Login to 9F9F", nonce="2""#]),
        Err(Refusal::Refused { .. })
    ));
}

#[test]
fn a_login_says_whether_any_copy_of_it_was_used() {
    let login = Login::new("admin", "secret");
    let mut door = SignIn::new(Some(login.clone()), Basic::Never);
    assert!(door.sign("GET", "/").unwrap().is_none());
    assert!(door.refused([r#"Basic realm="x""#]).is_err());
    assert!(!login.was_used(), "nothing but a refused offer so far");
    let mut door = SignIn::new(Some(login.clone()), Basic::Never);
    door.refused([r#"Digest realm="x", nonce="1""#]).unwrap();
    assert!(!login.was_used(), "asked, and not answered yet");
    door.sign("GET", "/").unwrap();
    assert!(login.was_used());
}

/// Some say "used up" to a wrong password as well, and count it.
#[test]
fn a_login_for_one_answer_is_not_talked_into_a_second_one() {
    let ask = |nonce: &str| format!("Digest realm=\"cam\", nonce=\"{nonce}\", stale=true");
    let login = Login::new("admin", "x");
    let mut door = SignIn::new(Some(login.clone()), Basic::Never);
    for nonce in ["1", "2"] {
        door.refused([ask(nonce)]).unwrap();
        door.sign("GET", "/").unwrap();
    }
    assert!(door.refused([ask("3")]).is_err());
    assert_eq!(login.refusals(), 2, "it may have counted both");

    let login = login.unused().once();
    assert_eq!((login.refusals(), login.was_used()), (0, false));
    let mut door = SignIn::new(Some(login.clone()), Basic::Never);
    door.refused([ask("1")]).unwrap();
    door.sign("GET", "/").unwrap();
    assert!(door.refused([ask("2")]).is_err());
    assert_eq!(login.refusals(), 1);

    // Once it was taken, a nonce that runs out is one that ran out.
    let mut door = SignIn::new(Some(login.unused().once()), Basic::Never);
    door.refused([ask("1")]).unwrap();
    door.sign("GET", "/").unwrap();
    door.accepted();
    door.sign("GET", "/").unwrap();
    door.refused([ask("2")]).unwrap();
}

#[test]
fn a_device_is_known_by_what_it_asked_under() {
    let mut door = door("admin", "x");
    assert_eq!(door.realm(), None);
    door.refused(["Digest realm=\"Login to 1A2B\", nonce=\"1\""])
        .unwrap();
    assert_eq!(door.realm().as_deref(), Some("Login to 1A2B"));
}
