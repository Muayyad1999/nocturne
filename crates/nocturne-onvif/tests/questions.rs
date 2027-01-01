//! Every question, to the byte.

use chrono::{TimeZone, Utc};
use nocturne_onvif::{
    Args, Class, Fill, Op, Purpose, Request, Token, Unasked, question, read_lasting, xml,
};
use pretty_assertions::assert_eq;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use zeroize::Zeroizing;

const TT: &str = "xmlns:tt=\"http://www.onvif.org/ver10/schema\"";

/// One honest set of values for everything an operation takes.
fn example(op: Op) -> Args {
    let mut args = BTreeMap::new();
    for field in op.fields() {
        args.insert(field.name.to_owned(), value(op, field.name, field.words));
    }
    if op == Op::Move {
        // The standard takes one of the three ways.
        args.retain(|name, _| name == "source" || name == "speed");
    }
    Args::from(args)
}

fn value(op: Op, name: &str, words: &[(&str, &str)]) -> Value {
    if let Some((word, _)) = words.first() {
        return json!(word);
    }
    let object = |inside: &str| json!(inside.replace("<X", &format!("<X {TT}")));
    match name {
        "password" => json!({ "secret": "new password" }),
        "now" => json!({ "clock": 0 }),
        "domains" => json!(["campus.example"]),
        "recordings" => json!(["SD_DISK_1"]),
        "ipv4" => json!(["192.0.2.1"]),
        "ipv6" => json!(["2001:db8::1"]),
        "servers" if op == Op::SetDNS => json!([object(
            "<X><tt:Type>IPv4</tt:Type><tt:IPv4Address>192.0.2.53</tt:IPv4Address></X>"
        )]),
        "servers" => json!([object(
            "<X><tt:Type>DNS</tt:Type><tt:DNSname>time.campus.example</tt:DNSname></X>"
        )]),
        "protocols" => object(
            "<X><tt:Name>RTSP</tt:Name><tt:Enabled>true</tt:Enabled><tt:Port>554</tt:Port></X>",
        ),
        "filter" => object(
            "<X><tt:Type>Allow</tt:Type><tt:IPv4Address><tt:Address>192.0.2.0</tt:Address>\
             <tt:PrefixLength>24</tt:PrefixLength></tt:IPv4Address></X>",
        ),
        "settings" if op == Op::SetNetworkInterfaces => object(
            "<X><tt:IPv4><tt:Enabled>true</tt:Enabled><tt:Manual><tt:Address>192.0.2.15</tt:Address>\
             <tt:PrefixLength>24</tt:PrefixLength></tt:Manual><tt:DHCP>false</tt:DHCP></tt:IPv4></X>",
        ),
        "settings" => object("<X><tt:Brightness>50</tt:Brightness></X>"),
        "configuration" if op.class() == Class::Change => object(match op {
            Op::SetVideoSourceConfiguration | Op::SetVideoSourceConfiguration2 => {
                "<X token=\"pic_1\"><tt:Name>picture</tt:Name><tt:UseCount>2</tt:UseCount>\
                 <tt:SourceToken>lens_1</tt:SourceToken>\
                 <tt:Bounds x=\"0\" y=\"0\" width=\"1920\" height=\"1080\"/></X>"
            }
            Op::SetVideoEncoderConfiguration2 => {
                "<X token=\"enc_1\" GovLength=\"50\"><tt:Name>main</tt:Name>\
                 <tt:UseCount>1</tt:UseCount><tt:Encoding>H265</tt:Encoding><tt:Resolution>\
                 <tt:Width>1920</tt:Width><tt:Height>1080</tt:Height></tt:Resolution>\
                 <tt:Quality>5</tt:Quality></X>"
            }
            _ => {
                "<X token=\"enc_1\"><tt:Name>main</tt:Name><tt:UseCount>1</tt:UseCount>\
                 <tt:Encoding>JPEG</tt:Encoding><tt:Resolution><tt:Width>640</tt:Width>\
                 <tt:Height>480</tt:Height></tt:Resolution><tt:Quality>5</tt:Quality>\
                 <tt:Multicast><tt:Address><tt:Type>IPv4</tt:Type></tt:Address><tt:Port>0</tt:Port>\
                 <tt:TTL>1</tt:TTL><tt:AutoStart>false</tt:AutoStart></tt:Multicast>\
                 <tt:SessionTimeout>PT60S</tt:SessionTimeout></X>"
            }
        }),
        "osd" if !matches!(op, Op::DeleteOSD | Op::DeleteOSD2 | Op::GetOSDs2) => object(
            "<X token=\"osd_1\"><tt:VideoSourceConfigurationToken>pic_1</tt:VideoSourceConfigurationToken>\
             <tt:Type>Text</tt:Type><tt:Position><tt:Type>UpperLeft</tt:Type></tt:Position>\
             <tt:TextString><tt:Type>Plain</tt:Type><tt:PlainText>Gate 3</tt:PlainText></tt:TextString></X>",
        ),
        "mask" if matches!(op, Op::SetMask | Op::CreateMask) => json!(
            "<X xmlns:tt=\"http://www.onvif.org/ver10/schema\" \
             xmlns:tr2=\"http://www.onvif.org/ver20/media/wsdl\" token=\"mask_1\">\
             <tr2:ConfigurationToken>pic_1</tr2:ConfigurationToken><tr2:Polygon>\
             <tt:Point x=\"-1\" y=\"1\"/><tt:Point x=\"0\" y=\"1\"/><tt:Point x=\"0\" y=\"0\"/>\
             </tr2:Polygon><tr2:Type>Color</tr2:Type><tr2:Enabled>true</tr2:Enabled></X>"
        ),
        "space" => json!("http://www.onvif.org/ver10/tptz/PanTiltSpaces/PositionGenericSpace"),
        "zoom_space" => json!("http://www.onvif.org/ver10/tptz/ZoomSpaces/PositionGenericSpace"),
        "topics" => json!("tns1:VideoSource//.|tns1:RuleEngine//."),
        "from" => json!("2026-12-25T09:30:00Z"),
        "to" => json!("2026-12-25T10:30:00Z"),
        "pan" | "x" | "speed" | "to_" => json!(0.5),
        "tilt" | "y" => json!(-0.25),
        "zoom" => json!(1),
        "for_s" => json!(2),
        "lasts_s" => json!(120),
        "wait_s" | "kept_s" => json!(10),
        "least" => json!(1),
        "most" => json!(100),
        "dhcp" | "summer" | "with_capabilities" | "enabled" | "on" | "turning" | "zooming"
        | "with_state" => json!(true),
        "zone" => json!("CET-1CEST,M3.5.0,M10.5.0/3"),
        "user" => json!("guard"),
        "text" => json!("cam-3"),
        "name" => json!("Gate"),
        _ => json!(format!("{name}_1")),
    }
}

fn fill(name: &str) -> Option<Zeroizing<String>> {
    (name == "new password").then(|| Zeroizing::new("a<b&c\"d".to_owned()))
}

fn bytes(request: &Request) -> String {
    let body = request
        .bytes(&Fill {
            secret: &fill,
            now: Utc.with_ymd_and_hms(2026, 12, 25, 9, 30, 5).unwrap(),
            message: [0x11; 16],
        })
        .unwrap();
    String::from_utf8(body.as_bytes().to_vec()).unwrap()
}

/// `questions.txt` has, for every operation there is, its name, the line that
/// goes with it over HTTP, and the bytes. They were held against the schemas
/// the standard publishes; `RECORD=1` writes the file anew, after which that
/// has to be done again.
#[test]
fn every_question_is_the_bytes_the_standard_writes() {
    let mut all = String::new();
    for op in Op::all() {
        let request = question(op, &example(op), Purpose::Read, None)
            .or_else(|_| question(op, &example(op), Purpose::Use, None))
            .or_else(|_| question(op, &example(op), Purpose::Change, None))
            .unwrap_or_else(|why| panic!("{op:?}: {why}"));
        all.push_str(&format!(
            "{op:?}\n{}\n{}\n\n",
            request.content_type(),
            bytes(&request)
        ));
    }
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/questions.txt");
    if std::env::var_os("RECORD").is_some() {
        std::fs::write(path, &all).unwrap();
    }
    let known = std::fs::read_to_string(path).unwrap().replace("\r\n", "\n");
    for (known, now) in known.split("\n\n").zip(all.split("\n\n")) {
        assert_eq!(known, now);
    }
    assert_eq!(known.len(), all.len());
}

#[test]
fn an_operation_of_another_class_is_refused_where_it_is_written() {
    let mut refused = 0;
    for op in Op::all() {
        for purpose in [Purpose::Read, Purpose::Use, Purpose::Change] {
            let asked = question(op, &example(op), purpose, None);
            let allowed = match purpose {
                Purpose::Read => op.class() == Class::Read,
                Purpose::Use => matches!(op.class(), Class::Read | Class::Use),
                Purpose::Change => op.class() != Class::Use,
            };
            match asked {
                Ok(_) => assert!(allowed, "{op:?} for {purpose}"),
                Err(why) => {
                    assert!(!allowed, "{op:?} for {purpose}: {why}");
                    assert!(matches!(why, Unasked::WrongDoor { .. }), "{why}");
                    refused += 1;
                }
            }
        }
    }
    assert!(refused > 50, "{refused}");
    let why = question(
        Op::SetSystemFactoryDefault,
        &Args::none(),
        Purpose::Use,
        None,
    );
    assert_eq!(
        why.unwrap_err().to_string(),
        "SetSystemFactoryDefault is a request of the class \"dangerous\", which use does not allow"
    );
}

/// Every operation that writes changes something by its name as well, and the
/// other way round: a table of classes is easily wrong in one line.
#[test]
fn no_operation_that_changes_anything_passes_for_a_read() {
    for op in Op::all() {
        let name = format!("{op:?}");
        let writes = ["Set", "Create", "Delete", "Remove", "Start", "System"]
            .iter()
            .any(|verb| name.starts_with(verb));
        let moves = ["Move", "Stop", "Goto", "ContinuousMove", "AbsoluteMove"]
            .iter()
            .any(|verb| name.starts_with(verb));
        if writes || moves {
            assert_ne!(op.class(), Class::Read, "{op:?}");
        } else {
            assert_eq!(op.class(), Class::Read, "{op:?}");
        }
    }
    assert_eq!(Op::SetSystemFactoryDefault.class(), Class::Dangerous);
    assert_eq!(Op::StartFirmwareUpgrade.class(), Class::Dangerous);
    assert_eq!(Op::SystemReboot.class(), Class::Disruptive);
}

#[test]
fn every_change_names_the_question_that_reads_it_back() {
    for op in Op::all().filter(|op| op.class() == Class::Change) {
        let back = op.reads_back().unwrap_or_else(|| panic!("{op:?}"));
        assert_eq!(back.class(), Class::Read, "{op:?}");
        assert_eq!(
            back.service(),
            op.service(),
            "{op:?} is read where it is written"
        );
    }
}

/// The operations a device type's file may name, as "Operations of the
/// standard" in the specification has them.
#[test]
fn a_file_may_name_what_the_specification_lists_and_nothing_else() {
    let mut listed: Vec<&str> = Op::listed().map(Op::name).collect();
    listed.sort_unstable();
    let mut known: Vec<&str> = "
        GetServices GetDeviceInformation GetSystemDateAndTime GetHostname GetNetworkInterfaces
        GetNetworkDefaultGateway GetNetworkProtocols GetDNS GetNTP GetDiscoveryMode
        GetIPAddressFilter GetUsers GetProfiles GetVideoSources GetVideoSourceConfigurations
        GetVideoEncoderConfigurations GetVideoEncoderConfigurationOptions GetOSDs GetMasks
        GetImagingSettings GetPresets GetStreamUri GetSnapshotUri GetReplayUri PullPoint
        FindRecordings
        ContinuousMove Stop GotoPreset Move SetRelayOutputState SetSynchronizationPoint
        SetHostname SetOSD SetDNS SetNetworkDefaultGateway SetNetworkInterfaces
        SetNetworkProtocols SetIPAddressFilter SetDiscoveryMode SetNTP SetSystemDateAndTime
        SetVideoEncoderConfiguration SetImagingSettings SetVideoSourceConfiguration SetMask
        SetUser CreateUsers DeleteUsers SetPreset RemovePreset
        SystemReboot SetSystemFactoryDefault StartFirmwareUpgrade"
        .split_whitespace()
        .collect();
    known.sort_unstable();
    assert_eq!(listed, known);
    for name in known {
        assert_eq!(Op::from_name(name).map(Op::name), Some(name));
    }
    assert_eq!(Op::from_name("GetSystemLog"), None);
}

#[test]
fn what_no_row_names_is_refused() {
    let args = Args::none().with("text", "x").with("Name", "y");
    assert_eq!(
        question(Op::SetHostname, &args, Purpose::Change, None).unwrap_err(),
        Unasked::Unknown {
            op: Op::SetHostname,
            what: "Name".into()
        }
    );
    // A constant has no name that could be used to write something else there.
    let args = Args::none().with("profile", "a").with("", "RTP-Multicast");
    assert!(question(Op::GetStreamUri, &args, Purpose::Read, None).is_err());
    let missing = question(Op::SetHostname, &Args::none(), Purpose::Change, None);
    assert_eq!(
        missing.unwrap_err().to_string(),
        "SetHostname cannot be asked without \"text\""
    );
}

#[test]
fn every_odd_sign_goes_through_every_text_field() {
    let odd = "a<b>&amp;\"c\" 'd' ]]> Ü \u{1F4F7} \u{202E} é \\ /../ =cmd {secret:x} \u{a0}end";
    let mut tried = 0;
    for op in Op::all() {
        let known = example(op);
        for field in op.fields().filter(|field| field.words.is_empty()) {
            let asked = [Purpose::Read, Purpose::Use, Purpose::Change]
                .into_iter()
                .find_map(|purpose| {
                    let args = known.clone().with(field.name, odd);
                    question(op, &args, purpose, None).ok()
                });
            // What is not a text says so and does not write it anywhere.
            let Some(request) = asked else { continue };
            let sent = bytes(&request);
            let envelope = xml::read(sent.as_bytes()).unwrap();
            let mut found = Vec::new();
            texts(&envelope, &mut found);
            assert!(
                found.iter().any(|text| text == odd),
                "{op:?} {}: {sent}",
                field.name
            );
            tried += 1;
        }
    }
    assert!(tried >= 50, "only {tried} text fields were tried");

    // What XML cannot carry is refused and not dropped: a name that comes out
    // another one than was approved is a wrong name.
    for bad in ["a\0b", "a\u{1b}b", "a\u{ffff}b"] {
        let args = Args::none().with("text", bad);
        let why = question(Op::SetHostname, &args, Purpose::Change, None).unwrap_err();
        assert!(matches!(why, Unasked::Refused { .. }), "{why}");
    }
    let long = "x".repeat(nocturne_onvif::MAX_ARGUMENT + 1);
    let args = Args::none().with("text", long);
    assert!(question(Op::SetHostname, &args, Purpose::Change, None).is_err());
}

fn texts(element: &xml::Element, into: &mut Vec<String>) {
    into.push(element.text().to_owned());
    into.extend(element.attributes().map(|(_, value)| value.to_owned()));
    for child in element.elements() {
        texts(child, into);
    }
}

#[test]
fn a_secret_goes_out_escaped_and_is_shown_by_its_name_only() {
    let args = Args::none()
        .with("user", "guard")
        .secret("password", "new password")
        .with("level", "operator");
    let request = question(Op::SetUser, &args, Purpose::Change, None).unwrap();
    assert_eq!(request.secrets().collect::<Vec<_>>(), ["new password"]);
    for text in [request.shown(), format!("{request:?}")] {
        assert!(text.contains("{secret:new password}"), "{text}");
        assert!(!text.contains("a<b") && !text.contains("a&lt;b"), "{text}");
    }
    assert!(
        bytes(&request).contains("<tt:Password>a&lt;b&amp;c"),
        "{}",
        bytes(&request)
    );
    assert!(!format!("{:?}", request).contains("a<b&c"));

    // Given by itself it is refused, without being repeated.
    let args = Args::none()
        .with("user", "guard")
        .with("password", "hunter2")
        .with("level", "user");
    let why = question(Op::SetUser, &args, Purpose::Change, None).unwrap_err();
    assert!(!why.to_string().contains("hunter2"), "{why}");

    // One that is not there, and one the device would cut, do not go out.
    let sent = |args: Args| {
        question(Op::SetUser, &args, Purpose::Change, None)
            .unwrap()
            .bytes(&Fill {
                secret: &fill,
                now: Utc::now(),
                message: [0; 16],
            })
            .map(drop)
    };
    let args = Args::none().with("user", "guard").with("level", "user");
    assert_eq!(
        sent(args.clone().secret("password", "another")).unwrap_err(),
        Unasked::NoSecret("another".into())
    );
    let why = sent(args.clone().secret_of("password", "new password", 6)).unwrap_err();
    assert!(why.to_string().contains("longer than the 6 signs"), "{why}");
    assert!(sent(args.secret_of("password", "new password", 7)).is_ok());
}

/// The example of the username token profile's own kind, recomputed by hand
/// with another program: nonce, time and password, in this order.
#[test]
fn a_token_is_the_digest_the_standard_describes() {
    use base64::Engine;
    use base64::engine::general_purpose::STANDARD;
    let created = Utc.with_ymd_and_hms(2010, 9, 16, 7, 50, 45).unwrap();
    // The values of the standard's programmer's guide.
    let nonce = STANDARD.decode("LKqI6G/AikKCQrN0zqZFlg==").unwrap();
    let token = Token::with_nonce("user", "userpassword", created, &nonce);
    let request = question(Op::GetUsers, &Args::none(), Purpose::Read, Some(&token)).unwrap();
    let sent = bytes(&request);
    assert!(sent.contains(">tuOSpGlFlIXsozq4HFNeeGeFLEI=<"), "{sent}");
    assert!(sent.contains(">2010-09-16T07:50:45Z<"), "{sent}");
    assert!(!format!("{token:?}").contains("tuOSpGlFlIXsozq4HFNeeGeFLEI"));
    // Two uses of one login are two different messages.
    let twice: Vec<String> = (0..2)
        .map(|_| {
            let token = Token::new("user", "userpassword", created);
            bytes(&question(Op::GetUsers, &Args::none(), Purpose::Read, Some(&token)).unwrap())
        })
        .collect();
    assert_ne!(twice[0], twice[1]);
}

/// It comes out of a plan that was stored, or out of a camera's own words.
#[test]
fn a_clock_that_is_off_by_more_than_there_is_time_is_no_end() {
    for off_ms in [i64::MAX, i64::MIN, i64::MAX / 2, 9_000_000_000_000_000] {
        let args = Args::none()
            .with("kind", "manual")
            .with("summer", false)
            .clock("now", off_ms);
        let request = question(Op::SetSystemDateAndTime, &args, Purpose::Change, None).unwrap();
        assert!(bytes(&request).contains("<tt:Year>2026</tt:Year>"));
    }
}

/// The clock of a plan is a place, not a moment: the same plan reads the same
/// tomorrow, and its bytes hold the second they are sent in.
#[test]
fn a_time_that_is_set_is_the_time_of_sending() {
    let args = Args::none()
        .with("kind", "manual")
        .with("summer", false)
        .clock("now", 0);
    let request = question(Op::SetSystemDateAndTime, &args, Purpose::Change, None).unwrap();
    assert!(request.shown().contains("{clock}"), "{}", request.shown());
    let sent = xml::read(bytes(&request).as_bytes()).unwrap();
    let moment = sent.at("Body/SetSystemDateAndTime/UTCDateTime").unwrap();
    assert_eq!(moment.said("Time/Hour"), Some("9"));
    assert_eq!(moment.said("Time/Second"), Some("5"));
    assert_eq!(moment.said("Date/Day"), Some("25"));
}

/// The standard leaves it out as it likes, and then a dome whose line broke
/// turns until somebody comes.
#[test]
fn a_move_always_carries_its_end() {
    let args = Args::none().with("profile", "p").with("pan", 0.5);
    assert_eq!(
        question(Op::ContinuousMove, &args, Purpose::Use, None).unwrap_err(),
        Unasked::Missing {
            op: Op::ContinuousMove,
            what: "for_s"
        }
    );
    for bad in [0.0, -1.0, 100_000.0] {
        let args = args.clone().with("for_s", bad);
        assert!(
            question(Op::ContinuousMove, &args, Purpose::Use, None).is_err(),
            "{bad}"
        );
    }
    // A number far out stays one, and never becomes the word for no number.
    let far = args.clone().with("for_s", 1.5).with("tilt", 1e305);
    let far = question(Op::ContinuousMove, &far, Purpose::Use, None).unwrap();
    assert!(!far.shown().contains("inf"), "{far:?}");
    let request = question(
        Op::ContinuousMove,
        &args.with("for_s", 1.5),
        Purpose::Use,
        None,
    )
    .unwrap();
    let sent = xml::read(bytes(&request).as_bytes()).unwrap();
    let end = sent.said("Body/ContinuousMove/Timeout").unwrap();
    assert_eq!(read_lasting(end).unwrap().as_millis(), 1500);
}
