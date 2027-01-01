//! Answers: recorded ones first, then every way one can be wrong.

mod common;

use std::time::Instant;

use common::*;
use nocturne_onvif::{Address, Kind, Op, Reached, Secrets, Zone, answer, tree, xml};
use pretty_assertions::assert_eq;
use serde_json::json;
use xml::{Element, Unreadable};

fn said(name: &str, op: Op) -> serde_json::Value {
    answer(op, &recorded(name)).unwrap_or_else(|why| panic!("{name}: {why}"))
}

/// Writes a tree with one namespace for everything and the prefixes of our
/// choice, which is what half of the devices do anyway.
fn rewritten(element: &Element, prefix: &str, space: &str, outermost: bool) -> String {
    let colon = if prefix.is_empty() { "" } else { ":" };
    let mut out = format!("<{prefix}{colon}{}", element.name());
    if outermost {
        out.push_str(&format!(" xmlns{colon}{prefix}=\"{space}\""));
    }
    let escaped = |text: &str| {
        text.replace('&', "&amp;")
            .replace('<', "&lt;")
            .replace('"', "&quot;")
    };
    for (name, value) in element.attributes() {
        out.push_str(&format!(
            " {name}='{}'",
            escaped(value).replace('\'', "&#39;")
        ));
    }
    out.push('>');
    if element.elements().next().is_none() {
        out.push_str(&escaped(element.text()));
    }
    for child in element.elements() {
        out.push_str("\n\t");
        out.push_str(&rewritten(child, prefix, space, false));
    }
    out.push_str(&format!("</{prefix}{colon}{}>", element.name()));
    out
}

#[test]
fn an_answer_under_other_prefixes_reads_the_same() {
    for (name, op) in RECORDED {
        let as_it_was = said(name, *op);
        let envelope = xml::read(&recorded(name)).unwrap();
        for (prefix, space) in [
            ("SOAP-ENV", "http://www.w3.org/2003/05/soap-envelope"),
            ("ns1", "http://www.onvif.org/ver99/whatever/wsdl"),
            ("", "http://schemas.xmlsoap.org/soap/envelope/"),
        ] {
            let other = rewritten(&envelope, prefix, space, true);
            assert_eq!(answer(*op, other.as_bytes()).unwrap(), as_it_was, "{name}");
        }
        // And what we write ourselves says what we read.
        let ours = xml::write(&envelope);
        assert_eq!(answer(*op, ours.as_bytes()).unwrap(), as_it_was, "{name}");
    }
}

#[test]
fn recorded_answers_come_out_in_our_words() {
    assert_eq!(
        said("axis_p3818_information", Op::GetDeviceInformation),
        json!({
            "maker": "AXIS", "model": "P3818-PVE", "serial": "A0A00AA00A00",
            "os_version": "11.9.60", "hardware": "7DB"
        })
    );
    assert_eq!(
        said("protocols", Op::GetNetworkProtocols),
        json!({ "http": 80, "https": 443, "rtsp": 554 })
    );
    assert_eq!(
        said("ntp", Op::GetNTP),
        json!({
            "server": "time.windows.com", "servers": ["time.windows.com"],
            "from_dhcp": false, "given": []
        })
    );
    let status = said("bosch_autodome_status", Op::GetPtzStatus);
    assert_eq!(status["stands"], true);
    assert_eq!(status["place"]["y"], -0.844);
    // A dome that does not say where it points has no place, not the middle.
    let status = said("reolink_trackmix_status", Op::GetPtzStatus);
    assert_eq!(status, json!({ "stands": true }));
    let presets = said("bosch_autodome_presets", Op::GetPresets);
    assert_eq!(presets[1]["name"], "tabletopzoom54");
    assert_eq!(
        said("recording_summary", Op::GetRecordingSummary),
        json!({ "from": "1970-01-01T00:00:00Z", "to": "2024-12-13T08:08:49Z", "recordings": 8 })
    );
    let recordings = said("recordings", Op::GetRecordingSearchResults);
    assert_eq!(recordings[0]["token"], "OnvifRecordingToken_1");
    assert_eq!(recordings[0]["tracks"][0]["kind"], "video");
}

#[test]
fn a_zone_and_its_summer_time_are_read_in_every_writing() {
    let clock = |name: &str| said(name, Op::GetSystemDateAndTime);
    // The standard's own writing.
    let axis = clock("axis_p3818_clock");
    assert_eq!(
        (&axis["offset_min"], &axis["shift_min"]),
        (&json!(-300), &json!(60))
    );
    assert_eq!(axis["now"], "2026-01-13T18:40:31Z");
    // A short form with the rules of the hour left out, and a mark at the
    // beginning of the file.
    let bom = clock("clock_bom");
    assert_eq!(
        (&bom["offset_min"], &bom["from_week"]),
        (&json!(0), &json!("last"))
    );
    // One maker's own, with the sign of the zone written out.
    let reolink = clock("reolink_trackmix_clock");
    assert_eq!(reolink["offset_min"], -300);
    assert_eq!(reolink["to_week"], "first");
    // No rule at all: then it is not known, whatever the switch says.
    let bosch = clock("bosch_autodome_clock");
    assert_eq!(
        (&bosch["offset_min"], &bosch["from_month"]),
        (&json!(-300), &json!(null))
    );
    // Half an hour of summer, and half an hour in the zone.
    let half = Zone::read("LHST-10:30LHDT-11,M10.1.0,M4.1.0").unwrap();
    assert_eq!(half.offset_min, 630);
    assert_eq!(half.summer.unwrap().shift_min, 30);
}

#[test]
fn what_an_encoder_takes_is_said_for_each_codec() {
    let one = said("encoder_options", Op::GetVideoEncoderConfigurationOptions);
    let codecs: Vec<_> = one["codecs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| &c["codec"])
        .collect();
    assert_eq!(codecs, ["h264", "mjpeg"]);
    let two = said("encoder_options2", Op::GetVideoEncoderConfigurationOptions2);
    assert_eq!(two["codecs"][1]["codec"], "h265");
    assert_eq!(
        two["codecs"][1]["kbps"],
        json!({ "min": 32.0, "max": 16384.0 })
    );
    assert_eq!(
        two["codecs"][0]["fps"]["only"].as_array().unwrap().len(),
        12
    );
}

#[test]
fn a_faults_own_reason_survives() {
    let fault = |name: &str, op: Op| tree(op, &recorded(name)).unwrap_err();

    let full = fault("osd_full", Op::CreateOSD);
    assert_eq!(full.kind, Kind::Refused);
    assert_eq!(full.code, "Action/MaxOSDs");
    assert!(full.is("MaxOSDs"));
    assert_eq!(full.said, "The maximum number of supported OSDs.");
    assert_eq!(
        full.to_string(),
        "the device refused: \"The maximum number of supported OSDs.\" (Action/MaxOSDs)"
    );
    // Where the detail says more than the reason, both are kept.
    let refused = fault("osd_refused", Op::SetOSD);
    assert_eq!(
        refused.said,
        "the parameter value is illegal: token is null"
    );
    assert_eq!(refused.code, "InvalidArgVal/InvalidParameter");

    let missing = fault("not_implemented", Op::GetNTP);
    assert_eq!(missing.kind, Kind::NotSupported);
    assert_eq!(missing.said, "This optional method is not implemented");
    assert_eq!(
        fault("replay_unknown", Op::GetReplayUri).kind,
        Kind::Refused
    );
    // The older form of a message, in which the code stands in the detail.
    let old = fault("fault11", Op::GetUsers);
    assert_eq!(
        (old.kind, old.code.as_str()),
        (Kind::NeedsLogin, "NotAuthorized")
    );
    assert!(
        old.said.starts_with("Sender not authorized"),
        "{}",
        old.said
    );

    // A device that has a reason and no code for it.
    let bare = common::message(
        "<s:Fault><s:Code><s:Value>s:Sender</s:Value></s:Code><s:Reason>\
         <s:Text xml:lang=\"en\">Authentication failed</s:Text></s:Reason></s:Fault>",
    );
    let fault = tree(Op::GetUsers, &bare).unwrap_err();
    assert_eq!(fault.kind, Kind::NeedsLogin);

    // A page of words is cut, a reason in several languages is the English one.
    let long = "x".repeat(5000);
    let fault = tree(Op::GetUsers, &common::fault("Action", &long)).unwrap_err();
    assert!(fault.said.chars().count() <= 201);
}

#[test]
fn something_else_than_an_answer_says_what_it_is() {
    let why = |body: &[u8]| tree(Op::GetUsers, body).unwrap_err().to_string();
    for (body, words) in [
        (&b""[..], "the answer is empty"),
        (b"  \r\n ", "the answer is empty"),
        (
            b"SSH-2.0-dropbear\r\n",
            "it begins with \"SSH-2.0-dropbear\"",
        ),
        (b"<html><body>Login</body></html>", "a web page came back"),
        (b"<!DOCTYPE html><html><p>x</html>", "a web page came back"),
        (b"<a><b></b></a>", "it is a \"a\" and not a message"),
        (b"<Envelope><Body/></Envelope>", "the message is empty"),
        (
            b"<Envelope><Body><GetNTPResponse/></Body></Envelope>",
            "it is a \"GetNTPResponse\" and not a \"GetUsersResponse\"",
        ),
        (
            b"<Envelope><Body><GetUsersResponse>",
            "breaks off in the middle",
        ),
        (b"<Envelope><Body></Wrong></Envelope>", "is not XML"),
    ] {
        let said = why(body);
        assert!(said.contains(words), "{said}");
        assert!(said.starts_with("the answer cannot be used"), "{said}");
    }
}

/// The namespace all services end in belongs to none of them: a device that
/// lists it would get every question about itself there.
#[test]
fn a_namespace_that_names_no_service_is_none() {
    use nocturne_onvif::Service;
    for (space, service) in [
        ("http://www.onvif.org/ver10/wsdl", None),
        ("http://www.onvif.org/ver10/", None),
        (
            "http://www.onvif.org/ver10/device/wsdl",
            Some(Service::Device),
        ),
        ("http://www.onvif.org/ver10/PTZ/wsdl/", Some(Service::Ptz)),
        ("http://www.onvif.org/ver30/media/wsdl", None),
    ] {
        assert_eq!(Service::of(space), service, "{space}");
    }
}

#[test]
fn a_document_type_is_refused() {
    let bomb = b"<?xml version=\"1.0\"?><!DOCTYPE lolz [<!ENTITY lol \"lol\">\
        <!ENTITY lol2 \"&lol;&lol;&lol;&lol;\">]><Envelope><Body>&lol2;</Body></Envelope>";
    assert_eq!(xml::read(bomb).unwrap_err(), Unreadable::DocumentType);
    let file = b"<!DOCTYPE a [<!ENTITY x SYSTEM \"file:///etc/passwd\">]><a>&x;</a>";
    assert_eq!(xml::read(file).unwrap_err(), Unreadable::DocumentType);
    // Without a document type an entity nobody declared is text, as it stands.
    let read = xml::read(b"<a>&x;&amp;&#65;</a>").unwrap();
    assert_eq!(read.text(), "&x;&A");
}

#[test]
fn deep_wide_and_endless_documents_are_refused() {
    let deep =
        |levels: usize| format!("{}{}", "<a>".repeat(levels), "</a>".repeat(levels)).into_bytes();
    assert!(xml::read(&deep(xml::MAX_DEPTH)).is_ok());
    assert_eq!(
        xml::read(&deep(xml::MAX_DEPTH + 1)).unwrap_err(),
        Unreadable::TooDeep
    );
    // So deep that following it down would end the program.
    assert_eq!(
        xml::read(&"<a>".repeat(1_000_000).into_bytes()).unwrap_err(),
        Unreadable::TooDeep
    );

    let wide = |elements: usize| format!("<a>{}</a>", "<b/>".repeat(elements)).into_bytes();
    assert!(xml::read(&wide(xml::MAX_ELEMENTS - 1)).is_ok());
    assert_eq!(
        xml::read(&wide(xml::MAX_ELEMENTS)).unwrap_err(),
        Unreadable::TooMany
    );

    let long = |signs: usize| format!("<a>{}</a>", "x".repeat(signs)).into_bytes();
    assert!(xml::read(&long(xml::MAX_TEXT)).is_ok());
    assert_eq!(
        xml::read(&long(xml::MAX_TEXT + 1)).unwrap_err(),
        Unreadable::TextTooLong
    );
    let attribute = format!("<a b=\"{}\"/>", "x".repeat(xml::MAX_TEXT + 1));
    assert_eq!(
        xml::read(attribute.as_bytes()).unwrap_err(),
        Unreadable::TextTooLong
    );
    // One text in many pieces is one text.
    let pieces = format!("<a>{}</a>", "x<![CDATA[y]]>".repeat(xml::MAX_TEXT));
    assert_eq!(
        xml::read(pieces.as_bytes()).unwrap_err(),
        Unreadable::TextTooLong
    );

    let big = vec![b' '; xml::MAX_BYTES + 1];
    assert_eq!(xml::read(&big).unwrap_err(), Unreadable::TooLong);

    // Many attributes and many prefixes: looked up one by one in each other
    // they would take minutes.
    let many: String = (0..100_000).map(|n| format!(" a{n}=\"\"")).collect();
    let begun = Instant::now();
    assert!(xml::read(format!("<a{many}/>").as_bytes()).is_err());
    let prefixes: String = (0..400).map(|n| format!(" xmlns:p{n}=\"u{n}\"")).collect();
    let inside = "<p1:b/>".repeat(xml::MAX_ELEMENTS / 2);
    assert!(xml::read(format!("<a{prefixes}>{inside}</a>").as_bytes()).is_ok());
    assert!(begun.elapsed().as_secs() < 20, "{:?}", begun.elapsed());
}

#[test]
fn a_service_address_that_leads_elsewhere_is_refused() {
    let reached = Reached::new(false, "192.0.2.14", 8080);
    let own = |text: &str| Address::read(text).unwrap().is_own(&reached);
    // Its own, in the spellings that have been seen.
    for address in [
        "http://192.0.2.14/onvif/device_service",
        "http://192.0.2.14:80:80/onvif/device_service",
        "http://0.0.0.0/onvif",
        "http://127.0.0.1/onvif",
        "http://localhost/onvif",
        "http://[::ffff:192.0.2.14]/onvif",
        "HTTP://192.0.2.14",
    ] {
        assert!(own(address), "{address}");
    }
    for address in [
        "http://192.0.2.15/onvif",
        "http://192.0.2.14@203.0.113.9/onvif",
        "http://192.0.2.14.evil.example/onvif",
        "http://192.0.2.141/onvif",
        "http://[2001:db8::1]/onvif",
        "http://169.254.169.254/latest",
    ] {
        assert!(!own(address), "{address}");
    }
    let mut reached = Reached::new(false, "cam-3.campus.example", 80);
    reached.also = vec!["192.0.2.14".to_owned()];
    assert!(
        Address::read("http://192.0.2.14/a")
            .unwrap()
            .is_own(&reached)
    );
    assert!(
        Address::read("http://CAM-3.campus.example./a")
            .unwrap()
            .is_own(&reached)
    );
}

#[test]
fn an_address_never_shows_a_login() {
    let address = |text: &str| Address::read(text).unwrap();
    let with_login = address("rtsp://admin:se/cr@et@192.0.2.14:554/live?a=1#x");
    assert!(with_login.had_login());
    assert_eq!(with_login.host(), "192.0.2.14");
    assert_eq!(with_login.open(), "rtsp://192.0.2.14/live?a=1");
    assert!(!with_login.is_secret());

    for (text, shown) in [
        (
            "rtsp://h/cam?user=admin&password=hunter2&channel=1",
            "rtsp://h/cam?user=admin&password=***&channel=1",
        ),
        (
            "rtsp://h/user=admin_password=hunter2_channel=1",
            "rtsp://h/user=admin_password=***_channel=1",
        ),
        (
            "http://h/admin:hunter2/still.jpg",
            "http://h/admin:***/still.jpg",
        ),
        (
            "http://h/still?authToken=hunter2",
            "http://h/still?authToken=***",
        ),
        (
            "http://h/still?usr=admin&pw=hunter2",
            "http://h/still?usr=admin&pw=***",
        ),
    ] {
        let address = address(text);
        assert!(address.is_secret(), "{text}");
        assert_eq!(address.to_string(), shown);
        assert!(!format!("{address:?}").contains("hunter2"));
        assert!(!serde_json::to_string(&address).unwrap().contains("hunter2"));
        assert!(
            address.path().contains("hunter2"),
            "it has to work, all the same"
        );
    }
    // Our own password without a name beside it is known by what it is.
    let address = address("rtsp://h/live/hunter2/1").knowing(&secrets(&["hunter2"]));
    assert_eq!(address.to_string(), "rtsp://h/live/***/1");
    for text in [
        "",
        "h/x",
        "http://",
        "http://h h/",
        "http://h/\r\nX: y",
        "file:///etc/passwd",
    ] {
        let address = Address::read(text);
        assert!(
            address.is_none_or(|a| !a.path().contains(['\r', '\n'])),
            "{text}"
        );
    }
}

/// An answer that repeats our request holds our password in every spelling.
#[test]
fn a_secret_in_what_a_device_says_is_starred_out() {
    let ours = secrets(&["p&ss/w0rd"]);
    for text in [
        "p&ss/w0rd",
        "p%26ss%2Fw0rd",
        "p%26ss/w0rd",
        "%70%26ss%2fw0rd",
        "p&amp;ss/w0rd",
        "p&#38;ss&#x2f;w0rd",
        "p&ss\\/w0rd",
        "p\\u0026ss/w0rd",
        "cCZzcy93MHJk",
        "%70&amp;ss\\/w0rd",
    ] {
        let clean = ours.out_of(&format!("before {text} after"));
        assert!(!clean.contains(text), "{clean}");
        assert!(
            clean.starts_with("before ") && clean.ends_with(" after"),
            "{clean}"
        );
        assert!(ours.are_in(text));
    }
    // One that begins like another, and signs of several bytes around it.
    let ours = secrets(&["Schlüssel", "Schlüssel 2"]);
    assert_eq!(
        ours.out_of("äSchl%C3%BCssel+2ä %C3 & \\ %"),
        "ä***ä %C3 & \\ %"
    );
    assert!(!ours.are_in("Schloss"));
}

/// A setting goes back to its device whole, so whatever is read has to be
/// something that can be written: a name that is none would make the whole
/// request unreadable.
#[test]
fn what_is_read_can_be_written_again() {
    for wrong in [
        "<a b;c=\"1\"/>",
        "<a 1b=\"1\" c=\"2\"/>",
        "<a xmlns:=\"urn:x\" type=\":word\"/>",
        "<a xmlns:p=\"urn:x\" p:b:c=\"1\" type=\"p:word\"/>",
    ] {
        let read = xml::read(wrong.as_bytes()).unwrap_or_else(|why| panic!("{wrong}: {why}"));
        let written = xml::write(&read);
        let again = xml::read(written.as_bytes())
            .unwrap_or_else(|why| panic!("{wrong} became {written}: {why}"));
        assert_eq!(xml::write(&again), written);
        assert!(
            !written.contains("xmlns:=") && !written.contains("b;c") && !written.contains("1b="),
            "{written}"
        );
    }
    // A maker's own, which means nothing to us and something to the device.
    let own =
        "<a xmlns:v=\"urn:a-maker\" v:own=\"1\" plain=\"2\"><v:Deep v:own=\"3\">x</v:Deep></a>";
    let again = xml::read(xml::write(&xml::read(own.as_bytes()).unwrap()).as_bytes()).unwrap();
    assert_eq!(
        (again.attribute("own"), again.attribute("plain")),
        (Some("1"), Some("2"))
    );
    let deep = again.child("Deep").unwrap();
    assert_eq!(
        (deep.space(), deep.attribute("own"), deep.text()),
        ("urn:a-maker", Some("3"), "x")
    );
    for wrong in ["<a<b/>", "<1a/>", "<a:/>", "<:a/>"] {
        assert_eq!(
            xml::read(wrong.as_bytes()).unwrap_err(),
            Unreadable::NotXml,
            "{wrong}"
        );
    }
}

#[test]
fn the_secrets_of_two_questions_are_both_taken_out() {
    let (first, second) = (Secrets::none().with("one"), Secrets::none().with("two"));
    let both = first.and(&second);
    assert_eq!(both.out_of("one and two"), "*** and ***");
    assert_eq!(first.out_of("one and two"), "*** and two");
    assert!(Secrets::none().and(&Secrets::none()).is_empty());
}
