//! Settings: every property of ours read, changed, sent and read back, against
//! a camera that keeps what it is told and gives it back as it got it.

mod common;

use std::collections::BTreeMap;

use chrono::TimeDelta;
use common::shelf::*;
use common::*;
use nocturne_onvif::{
    Clock, Device, Failure, Fields, NoAnswer, Op, Purpose, Step, Target, WAYS, Word, question,
    tree, xml,
};
use pretty_assertions::assert_eq;
use serde_json::{Value, json};
use xml::Element;

fn fields(value: Value) -> Fields {
    value.as_object().unwrap().clone()
}

fn one() -> Target {
    Target::channel(1)
}

async fn steps(device: &Device, name: &str, to: &Target, wanted: Value) -> Vec<Step> {
    let mut sheet = device.sheet();
    sheet
        .change(name, to, &fields(wanted))
        .await
        .unwrap_or_else(|why| panic!("{name}: {why}"));
    sheet.steps().unwrap()
}

async fn refusal(device: &Device, name: &str, to: &Target, wanted: Value) -> String {
    let mut sheet = device.sheet();
    let why = sheet.change(name, to, &fields(wanted)).await.unwrap_err();
    assert!(
        sheet.steps().unwrap().is_empty(),
        "{why}: nothing is left of it"
    );
    assert!(why.is_surely_not_done());
    why.to_string()
}

/// Where two elements differ: paths, `@` before an attribute.
fn differences(was: &Element, is: &Element, at: &str, found: &mut Vec<String>) {
    let here = |name: &str| {
        if at.is_empty() {
            name.to_owned()
        } else {
            format!("{at}/{name}")
        }
    };
    let attributes = |element: &Element| -> BTreeMap<String, String> {
        element
            .attributes()
            .map(|(n, v)| (n.to_owned(), v.to_owned()))
            .collect()
    };
    let (a, b) = (attributes(was), attributes(is));
    for name in a
        .keys()
        .chain(b.keys().filter(|name| !a.contains_key(*name)))
    {
        if a.get(name) != b.get(name) {
            found.push(here(&format!("@{name}")));
        }
    }
    let (a, b): (Vec<_>, Vec<_>) = (was.elements().collect(), is.elements().collect());
    if a.is_empty() && b.is_empty() && was.text() != is.text() {
        found.push(at.to_owned());
    }
    let names = |all: &[&Element]| all.iter().map(|e| e.name().to_owned()).collect::<Vec<_>>();
    if names(&a) != names(&b) {
        found.push(format!("{at}: {:?} became {:?}", names(&a), names(&b)));
        return;
    }
    for (a, b) in a.into_iter().zip(b) {
        assert_eq!(a.space(), b.space(), "{}", a.name());
        differences(a, b, &here(a.name()), found);
    }
}

/// The standard has no "change this one value": what is left out of the object
/// is gone. Everything a device told goes back to it, a maker's own additions
/// in between included, and only what was asked for is different.
#[tokio::test]
async fn a_whole_object_goes_back_whole() {
    let cases: &[(&str, Value, Op, &str, &[&str])] = &[
        (
            "video.main",
            json!({"kbps": 2048}),
            Op::GetVideoEncoderConfigurations2,
            "Configuration",
            &["RateControl/BitrateLimit"],
        ),
        (
            "video.main",
            json!({"fps": 12, "key_every": 25, "rate": "cbr"}),
            Op::GetVideoEncoderConfigurations2,
            "Configuration",
            &[
                "@GovLength",
                "RateControl/@ConstantBitRate",
                "RateControl/FrameRateLimit",
            ],
        ),
        (
            "video.main",
            json!({"width": 1280, "height": 720, "quality": 100}),
            Op::GetVideoEncoderConfigurations2,
            "Configuration",
            &["Resolution/Width", "Resolution/Height", "Quality"],
        ),
        (
            "picture.look",
            json!({"brightness": 20}),
            Op::GetImagingSettings,
            "ImagingSettings",
            &["Brightness"],
        ),
        (
            "picture.backlight",
            json!({"mode": "wdr", "level": 60}),
            Op::GetImagingSettings,
            "ImagingSettings",
            &["WideDynamicRange/Mode", "WideDynamicRange/Level"],
        ),
        (
            "picture.daynight",
            json!({"mode": "bw"}),
            Op::GetImagingSettings,
            "ImagingSettings",
            &["IrCutFilter"],
        ),
        (
            "picture.exposure",
            json!({"longest_ms": 20}),
            Op::GetImagingSettings,
            "ImagingSettings",
            &["Exposure/MaxExposureTime"],
        ),
        (
            "picture.turn",
            json!({"turn": "none"}),
            Op::GetVideoSourceConfigurations2,
            "Configuration",
            &["Extension/Rotate: [\"Mode\", \"Degree\"] became [\"Mode\"]"],
        ),
        (
            "name.channel",
            json!({"text": "Gate 3"}),
            Op::GetOSDs2,
            "OSD",
            &["TextString/PlainText"],
        ),
        (
            "text.clock",
            json!({"left": 0.5}),
            Op::GetOSDs2,
            "OSD",
            &["Position/Pos/@x"],
        ),
        (
            "picture.masks",
            json!({"right": 0.9}),
            Op::GetMasks,
            "Mask",
            &["Polygon/Point/@x", "Polygon/Point/@x"],
        ),
    ];
    for (name, wanted, told_by, object, expected) in cases {
        let (camera, shelf, device) = camera().await;
        let was: Vec<Element> = shelf.lock().unwrap().lists[told_by].clone();
        let steps = steps(&device, name, &one(), wanted.clone()).await;
        assert_eq!(steps.len(), 1, "{name}");
        let op = steps[0].request.op();
        device.send(&steps[0].request).await.unwrap();
        let sent = camera.got(op).remove(0).body();
        let sent = sent.child(object).unwrap();
        let mark = sent.attribute("token");
        let was = was
            .iter()
            .find(|was| was.attribute("token") == mark)
            .unwrap();
        let mut found = Vec::new();
        differences(was, sent, "", &mut found);
        assert_eq!(&found, expected, "{name} {wanted}");
    }
    // A list goes back as a list: the ports that were not changed, and the
    // second port of one of them.
    let (camera, _, device) = camera().await;
    let steps = steps(&device, "network.ports", &one(), json!({"rtsp": 8554})).await;
    device.send(&steps[0].request).await.unwrap();
    let sent = camera.got(Op::SetNetworkProtocols).remove(0).body();
    let all: Vec<(String, Vec<&str>)> = sent
        .each("NetworkProtocols")
        .map(|p| {
            (
                p.said("Name").unwrap().to_owned(),
                p.each("Port").map(Element::text).collect(),
            )
        })
        .collect();
    assert_eq!(all[0], ("HTTP".to_owned(), vec!["80", "0"]));
    assert_eq!(all[1].0, "HTTPS");
    assert_eq!(all[2], ("RTSP".to_owned(), vec!["8554"]));
}

/// One change for every property there is a way for: sent, read back and found
/// to be so; and the same wanted again is nothing to send.
#[tokio::test]
async fn every_property_is_written_and_read_back() {
    let wanted = [
        ("name.device", json!({"text": "gate-3"})),
        ("name.channel", json!({"text": "Gate <3> & \"yard\" Ü"})),
        ("text.name", json!({"left": 0.25, "top": 0.75})),
        ("text.clock", json!({"enabled": false})),
        (
            "text.own",
            json!({"text": "No entry", "left": 0.5, "top": 0.5}),
        ),
        (
            "network.ipv4",
            json!({"dns1": "192.0.2.54", "dns2": "192.0.2.55"}),
        ),
        ("network.ports", json!({"http": 8080})),
        (
            "network.allow",
            json!({"enabled": true, "kind": "only", "only": ["192.0.2.0/24", "198.51.100.7"]}),
        ),
        ("network.search", json!({"enabled": false})),
        ("time.source", json!({"kind": "ntp", "server": "192.0.2.5"})),
        ("time.zone", json!({"offset_min": 330})),
        (
            "time.summer",
            json!({"enabled": true, "shift_min": 60, "from_month": 3, "from_week": "last",
            "from_day": "sun", "from_hour": 2, "to_month": 10, "to_week": "last", "to_day": "sun", "to_hour": 3}),
        ),
        ("time.now", json!({"now": "now"})),
        (
            "video.main",
            json!({"codec": "h265", "width": 1280, "height": 720, "fps": 12, "kbps": 1024,
            "rate": "cbr", "quality": 40, "key_every": 30}),
        ),
        ("video.light", json!({"kbps": 256})),
        (
            "picture.look",
            json!({"brightness": 10, "contrast": 90, "saturation": 0}),
        ),
        ("picture.sharp", json!({"sharpness": 75, "noise": 25})),
        ("picture.backlight", json!({"mode": "blc", "level": 30})),
        (
            "picture.exposure",
            json!({"mode": "auto", "shortest_ms": 1, "longest_ms": 33, "gain_max": 20}),
        ),
        ("picture.daynight", json!({"mode": "colour", "delay_s": 30})),
        ("picture.turn", json!({"turn": "flip"})),
        (
            "picture.masks",
            json!({"enabled": false, "left": 0.1, "top": 0.2, "right": 0.3, "bottom": 0.4}),
        ),
    ];
    let names: Vec<&str> = wanted.iter().map(|(name, _)| *name).collect();
    assert_eq!(
        names,
        WAYS.iter().map(|way| way.property).collect::<Vec<_>>()
    );

    for (name, wanted) in wanted {
        let (camera, _, device) = camera().await;
        let mut sheet = device.sheet();
        sheet
            .change(name, &one(), &fields(wanted.clone()))
            .await
            .unwrap_or_else(|why| panic!("{name}: {why}"));
        // What is planned shows what it will be, before anything is sent.
        let planned = sheet.read(name, &one()).await.unwrap();
        let steps = sheet.steps().unwrap();
        assert!(!steps.is_empty(), "{name}");
        assert!(
            !sheet.off(&device).await.unwrap().is_empty(),
            "{name} is not so yet"
        );
        let writes = nocturne_onvif::Way::of(name).unwrap().writes;
        for step in &steps {
            let op = step.request.op();
            assert!(
                writes.contains(&op)
                    || writes
                        .iter()
                        .any(|w| nocturne_onvif::Way::newer(*w) == Some(op)),
                "{name} is written by {op:?}, which its row does not name"
            );
            device
                .send(&step.request)
                .await
                .unwrap_or_else(|why| panic!("{name}: {why}"));
        }
        assert_eq!(sheet.off(&device).await.unwrap(), [], "{name}");
        let mut after = device.sheet();
        let is = after.read(name, &one()).await.unwrap();
        for (field, value) in wanted.as_object().unwrap() {
            if name != "time.now" {
                assert_eq!(&is.values[field], value, "{name} {field}");
                assert_eq!(&planned.values[field], value, "{name} {field} as planned");
            }
        }
        // Its fields are those of its row and no others.
        let way = nocturne_onvif::Way::of(name).unwrap();
        for field in is.values.keys() {
            assert!(
                way.fields.iter().any(|(known, _)| known == field),
                "{name} {field}"
            );
        }
        if name != "time.now" {
            let said = after.change(name, &one(), &fields(wanted)).await.unwrap();
            assert!(
                said.iter().all(|note| !note.contains("breaks off")),
                "{name}: {said:?}"
            );
            assert_eq!(after.steps().unwrap(), [], "{name}: it is so already");
        }
        camera.forget();
    }
}

#[tokio::test]
async fn a_field_the_device_did_not_tell_is_never_written() {
    let (_, shelf, device) = camera().await;
    *shelf.lock().unwrap().only(Op::GetImagingSettings) = recorded_all(
        "bosch_autodome_imaging",
        Op::GetImagingSettings,
        "ImagingSettings",
    )
    .remove(0);
    let mut sheet = device.sheet();
    let is = sheet.read("picture.sharp", &one()).await.unwrap();
    assert_eq!(is.values, fields(json!({})));
    let why = refusal(&device, "picture.sharp", &one(), json!({"sharpness": 50})).await;
    assert!(why.contains("does not tell it"), "{why}");
    let (_, _, device) = camera().await;
    // Words nobody knows, and numbers that are none.
    for (name, wanted, words) in [
        ("picture.look", json!({"gamma": 1}), "has no place for this"),
        ("record.keep", json!({"days": 1}), "has no place for this"),
        ("picture.look", json!({"brightness": 101}), "from 0 to 100"),
        ("picture.look", json!({"brightness": "50"}), "from 0 to 100"),
        (
            "picture.daynight",
            json!({"mode": "by_input"}),
            "is none of",
        ),
        (
            "video.main",
            json!({"width": 1919}),
            "1919x1080 is not offered: 1920x1080, 1280x720",
        ),
        ("video.main", json!({"fps": 24}), "24 is not offered"),
        (
            "video.main",
            json!({"codec": "h266"}),
            "is none of h264, h265",
        ),
        ("video.main", json!({"kbps": null}), "always has a limit"),
        (
            "network.ports",
            json!({"http": 554}),
            "is the port of RTSP already",
        ),
        (
            "name.device",
            json!({"text": "Gate 3"}),
            "letters, digits and hyphens",
        ),
        ("name.device", json!({"text": "gate-"}), "begins or ends"),
        ("name.device", json!({"text": "gate..3"}), "begins or ends"),
        ("name.device", json!({"text": ""}), "cannot be empty"),
        (
            "name.device",
            json!({"text": "g".repeat(64)}),
            "longer than 63 signs",
        ),
        (
            "picture.exposure",
            json!({"shortest_ms": 20, "longest_ms": 5}),
            "longer than the longest",
        ),
        (
            "picture.exposure",
            json!({"shortest_ms": 41}),
            "can be 0.03 to 40",
        ),
        (
            "name.channel",
            json!({"text": " Gate"}),
            "begins or ends with a space",
        ),
        (
            "time.source",
            json!({"server": "10.0.0.300"}),
            "no address and no name",
        ),
        ("picture.turn", json!({"turn": "right"}), "is none of"),
        (
            "picture.masks",
            json!({"left": 0.9, "right": 0.1}),
            "must be more than left",
        ),
    ] {
        let why = refusal(&device, name, &one(), wanted).await;
        assert!(why.contains(words), "{name}: {why}");
    }
    let why = refusal(
        &device,
        "picture.look",
        &Target::channel(2),
        json!({"brightness": 1}),
    )
    .await;
    assert!(why.contains('2'), "{why}");
}

/// A word of XML for a number that is none. Upright is a statement, and "no
/// pictures a second" another.
#[tokio::test]
async fn a_number_that_is_none_says_nothing() {
    let (_, shelf, device) = camera().await;
    {
        let mut shelf = shelf.lock().unwrap();
        let picture = shelf.only(Op::GetVideoSourceConfigurations2);
        let degree = picture.at_mut("Extension/Rotate/Degree").unwrap();
        degree.set_text("NaN");
        let stream = shelf.only(Op::GetVideoEncoderConfigurations2);
        let rate = stream.at_mut("RateControl/FrameRateLimit").unwrap();
        rate.set_text("NaN");
        let brightness = shelf.only(Op::GetImagingSettings);
        brightness.at_mut("Brightness").unwrap().set_text("INF");
    }
    for (name, field) in [
        ("picture.turn", "turn"),
        ("video.main", "fps"),
        ("picture.look", "brightness"),
    ] {
        let found = device.sheet().read(name, &one()).await.unwrap();
        assert!(!found.values.contains_key(field), "{name}: {found:?}");
    }
}

/// Shapes and turns this program has no words for. They are told as what they
/// are and not changed: what is not understood could not be put back.
#[tokio::test]
async fn what_has_no_word_here_is_said_and_left_alone() {
    let (_, shelf, device) = camera().await;
    {
        let mut shelf = shelf.lock().unwrap();
        // All four corners and a dent in the side between two of them.
        let polygon = shelf.only(Op::GetMasks).at_mut("Polygon").unwrap();
        let first = polygon.elements().next().unwrap().clone();
        polygon.remove("Point");
        for (x, y) in [
            ("0.5", "0.5"),
            ("1", "0.5"),
            ("0.8", "0.2"),
            ("1", "0"),
            ("0.5", "0"),
        ] {
            let mut point = first.clone();
            point.set_attribute("x", x);
            point.set_attribute("y", y);
            polygon.push(point);
        }
        let picture = shelf.only(Op::GetVideoSourceConfigurations2);
        let mode = picture.at_mut("Extension/Rotate/Mode").unwrap();
        mode.set_text("AUTO");
    }
    for (name, field, wanted) in [
        ("picture.masks", "left", json!({"left": 0.1})),
        ("picture.turn", "turn", json!({"turn": "none"})),
    ] {
        let found = device.sheet().read(name, &one()).await.unwrap();
        assert!(!found.values.contains_key(field), "{name}: {found:?}");
        assert_eq!(found.notes.len(), 1, "{name}: {found:?}");
        refusal(&device, name, &one(), wanted).await;
    }
}

/// Our 0 to 100 on a scale that goes to 255 loses nothing that was not asked
/// to change: 50 wanted where 50 is, is nothing to send.
#[tokio::test]
async fn a_number_that_says_the_same_keeps_the_devices_digits() {
    let (_, _, device) = camera().await;
    let mut sheet = device.sheet();
    let look = sheet.read("picture.look", &one()).await.unwrap();
    assert_eq!(look.values["brightness"], 50);
    sheet
        .change(
            "picture.look",
            &one(),
            &fields(json!({"brightness": 50, "saturation": 7})),
        )
        .await
        .unwrap();
    let steps = sheet.steps().unwrap();
    let shown = steps[0].request.shown();
    assert!(shown.contains(">128.00</tt:Brightness>"), "{shown}");
    assert!(shown.contains(">7</tt:ColorSaturation>"), "{shown}");
}

/// Two hundred metres of cable and a ladder hang on this order.
#[tokio::test]
async fn gateway_and_address_go_out_in_the_order_that_keeps_the_way_open() {
    // The new gateway lies in the network the camera is in now: gateway first,
    // proven by reading before the address is sent.
    let (camera, _, device) = camera().await;
    let wanted = json!({"address": "192.0.2.15", "gateway": "192.0.2.2", "dns1": "192.0.2.54"});
    let plan = steps(&device, "network.ipv4", &one(), wanted).await;
    let ops: Vec<Op> = plan.iter().map(|step| step.request.op()).collect();
    assert_eq!(
        ops,
        [
            Op::SetDNS,
            Op::SetNetworkDefaultGateway,
            Op::SetNetworkInterfaces
        ]
    );
    assert!(plan.iter().all(|step| step.at.is_none()));
    let proof = plan[1].first.as_ref().unwrap();
    let off = device.off(proof).await.unwrap();
    assert_eq!(
        (off[0].field.as_str(), &off[0].found),
        ("gateway", &Some(json!("192.0.2.1")))
    );
    device.send(&plan[1].request).await.unwrap();
    assert_eq!(device.off(proof).await.unwrap(), []);
    device.send(&plan[2].request).await.unwrap();
    let sent = camera.got(Op::SetNetworkInterfaces).remove(0).body();
    let sent = sent.child("NetworkInterface").unwrap();
    // Nothing of the rest of the object, which could switch the link or IPv6.
    let parts: Vec<&str> = sent.elements().map(Element::name).collect();
    assert_eq!(parts, ["IPv4"]);
    assert_eq!(sent.said("IPv4/Manual/Address"), Some("192.0.2.15"));

    // Another network: the address first, and the gateway from there.
    let (camera, _, device) = self::camera().await;
    camera.from("192.0.2.200");
    let wanted = json!({"address": "198.51.100.15", "prefix": 24, "gateway": "198.51.100.1"});
    // From here nobody could send the second one any more.
    let why = refusal(&device, "network.ipv4", &one(), wanted.clone()).await;
    assert!(
        why.contains("only from a computer in the network of 198.51.100.15/24"),
        "{why}"
    );
    camera.from("198.51.100.7");
    let plan = steps(&device, "network.ipv4", &one(), wanted).await;
    let ops: Vec<Op> = plan.iter().map(|step| step.request.op()).collect();
    assert_eq!(
        ops,
        [Op::SetNetworkInterfaces, Op::SetNetworkDefaultGateway]
    );
    assert!(plan.iter().all(|step| step.first.is_none()));
    assert_eq!(plan[0].at, None);
    assert_eq!(plan[1].at.as_deref(), Some("198.51.100.15"));
}

/// Where there is no way back to it the plan says so, or is not made.
#[tokio::test]
async fn without_a_gateway_only_its_own_network_reaches_it() {
    let (camera, shelf, device) = camera().await;
    camera.from("192.0.2.200");
    let away = json!({"address": "198.51.100.15", "gateway": null});
    let why = refusal(&device, "network.ipv4", &one(), away).await;
    assert!(why.contains("in the network of 198.51.100.15/24"), "{why}");
    let ours = json!({"address": "192.0.2.200"});
    let why = refusal(&device, "network.ipv4", &one(), ours).await;
    assert!(why.contains("is the address of this computer"), "{why}");
    // One that had none is set up as it is, and it is said what that means.
    *shelf.lock().unwrap().only(Op::GetNetworkDefaultGateway) = element("<tt:NetworkGateway/>");
    for (address, notes) in [("198.51.100.15", 1), ("192.0.2.15", 0)] {
        let wanted = fields(json!({"address": address}));
        let mut sheet = device.sheet();
        let said = sheet.change("network.ipv4", &one(), &wanted).await;
        let said = said.unwrap();
        assert_eq!(said.len(), notes, "{said:?}");
        assert!(said.iter().all(|note| note.contains("It has no gateway")));
    }
}

/// Every one of them was there before, and every one is there again: what came
/// from a DHCP server is not typed in by us when it is put back.
#[tokio::test]
async fn what_a_dhcp_server_gave_can_be_put_back() {
    let by_dhcp = |name: &str, entry: &str, what: &str| {
        element(&format!(
            "<tt:{name}><tt:FromDHCP>true</tt:FromDHCP><tt:{entry}><tt:Type>IPv4</tt:Type>\
             <tt:IPv4Address>{what}</tt:IPv4Address></tt:{entry}></tt:{name}>"
        ))
    };
    let (camera, shelf, device) = camera().await;
    {
        let mut shelf = shelf.lock().unwrap();
        let interface = shelf.only(Op::GetNetworkInterfaces);
        interface
            .at_mut("IPv4/Config/DHCP")
            .unwrap()
            .set_text("true");
        *shelf.only(Op::GetDNS) = by_dhcp("DNSInformation", "DNSFromDHCP", "192.0.2.53");
        *shelf.only(Op::GetNTP) = by_dhcp("NTPInformation", "NTPFromDHCP", "192.0.2.123");
        shelf
            .only(Op::GetSystemDateAndTime)
            .at_mut("DateTimeType")
            .unwrap()
            .set_text("NTP");
    }
    for (name, wanted, op) in [
        ("network.ipv4", json!({"dns1": "192.0.2.99"}), Op::SetDNS),
        ("time.source", json!({"server": "192.0.2.99"}), Op::SetNTP),
    ] {
        let was = device.sheet().read(name, &one()).await.unwrap();
        let field = wanted.as_object().unwrap().keys().next().unwrap().clone();
        assert_eq!(was.values[&field], Value::Null, "{name}");
        assert!(
            was.notes
                .iter()
                .any(|note| note.contains("by DHCP: 192.0.2."))
        );
        for (values, manual) in [(wanted, 1), (json!({&field: null}), 0)] {
            let mut sheet = device.sheet();
            sheet.change(name, &one(), &fields(values)).await.unwrap();
            let plan = sheet.steps().unwrap();
            assert_eq!(plan.len(), 1, "{name}");
            device.send(&plan[0].request).await.unwrap();
            let sent = camera.got(op).pop().unwrap().body();
            let by_dhcp = if manual == 0 { "true" } else { "false" };
            assert_eq!(sent.said("FromDHCP"), Some(by_dhcp), "{name}");
            let typed = sent.elements().filter(|e| e.name().ends_with("Manual"));
            assert_eq!(typed.count(), manual, "{name}");
            assert_eq!(sheet.off(&device).await.unwrap(), [], "{name}");
        }
    }
}

/// A list of name servers goes back whole, like everything else.
#[tokio::test]
async fn a_third_name_server_and_one_of_ipv6_stay() {
    let (camera, shelf, device) = camera().await;
    let server = |kind: &str, address: &str| {
        format!(
            "<tt:DNSManual><tt:Type>{kind}</tt:Type><tt:{kind}Address>{address}</tt:{kind}Address>\
             </tt:DNSManual>"
        )
    };
    *shelf.lock().unwrap().only(Op::GetDNS) = element(&format!(
        "<tt:DNSInformation><tt:FromDHCP>false</tt:FromDHCP>{}{}{}</tt:DNSInformation>",
        server("IPv4", "192.0.2.53"),
        server("IPv6", "2001:db8::53"),
        server("IPv4", "192.0.2.55"),
    ));
    let told = |asked: Asked| -> Vec<String> {
        let all = asked.body();
        all.each("DNSManual")
            .map(|e| {
                let kind = e.said("Type").unwrap();
                e.said(&format!("{kind}Address")).unwrap().to_owned()
            })
            .collect()
    };
    for (wanted, expected) in [
        (
            json!({"dns1": "192.0.2.54"}),
            vec!["192.0.2.54", "2001:db8::53", "192.0.2.55"],
        ),
        (
            json!({"dns2": "2001:db8::54"}),
            vec!["192.0.2.54", "2001:db8::54", "192.0.2.55"],
        ),
    ] {
        let mut sheet = device.sheet();
        let wanted = fields(wanted);
        sheet.change("network.ipv4", &one(), &wanted).await.unwrap();
        device
            .send(&sheet.steps().unwrap()[0].request)
            .await
            .unwrap();
        assert_eq!(told(camera.got(Op::SetDNS).pop().unwrap()), expected);
        assert_eq!(sheet.off(&device).await.unwrap(), []);
    }
    *shelf.lock().unwrap().only(Op::GetDNS) =
        element("<tt:DNSInformation><tt:FromDHCP>false</tt:FromDHCP></tt:DNSInformation>");
    let second = json!({"dns2": "192.0.2.54"});
    let why = refusal(&device, "network.ipv4", &one(), second).await;
    assert!(why.contains("dns1: is needed"), "{why}");
}

/// Reached by its name, one of its addresses may be known all the same. The
/// wrong interface is another address on another wire.
#[tokio::test]
async fn of_several_interfaces_the_one_we_came_by_is_meant() {
    let (_, shelf, _) = camera().await;
    let first = shelf.lock().unwrap().lists[&Op::GetNetworkInterfaces][0].clone();
    let mut second = first.clone();
    second.set_attribute("token", "eth1");
    second.at_mut("Info/Name").unwrap().set_text("eth1");
    second
        .at_mut("IPv4/Config/Manual/Address")
        .unwrap()
        .set_text("10.9.9.9");
    for (also, address, notes) in [
        (vec!["192.0.2.14"], "192.0.2.14", 0),
        (vec![], "10.9.9.9", 1),
    ] {
        let mut reached = nocturne_onvif::Reached::new(false, "gate.example", 80);
        reached.also = also.into_iter().map(str::to_owned).collect();
        let camera = Camera::at(Login::Open, reached);
        let services = String::from_utf8(recorded("services")).unwrap();
        let services = services.replace("192.0.2.14", "gate.example");
        camera.says(Op::GetServices, services.into_bytes());
        let mut shelf = Shelf::new();
        shelf.lists.insert(
            Op::GetNetworkInterfaces,
            vec![first.clone(), second.clone()],
        );
        camera.script(move |asked| shelf.answer(asked));
        let device = Device::meet(camera.clone()).await;
        let mut sheet = device.sheet();
        let found = sheet.read("network.ipv4", &one()).await.unwrap();
        assert_eq!(found.values["address"], address);
        assert_eq!(found.notes.len(), notes, "{:?}", found.notes);
        let wanted = fields(json!({"dhcp": true}));
        let said = sheet.change("network.ipv4", &one(), &wanted).await.unwrap();
        let guessed = said.iter().filter(|note| note.contains("gate.example"));
        assert_eq!(guessed.count(), notes, "{said:?}");
    }
}

/// What was one change for a person is three requests, and after the first of
/// them the camera may be somewhere else.
#[tokio::test]
async fn no_step_cuts_off_the_one_after_it() {
    // Who may talk to it goes out while it still listens at the old port.
    let (_, _, device) = camera().await;
    let mut sheet = device.sheet();
    let ports = fields(json!({"http": 8080}));
    let notes = sheet.change("network.ports", &one(), &ports).await.unwrap();
    assert!(notes[0].contains("at the new port only"), "{notes:?}");
    let allow = fields(json!({"enabled": true, "kind": "only", "only": ["192.0.2.0/24"]}));
    sheet.change("network.allow", &one(), &allow).await.unwrap();
    let ops: Vec<Op> = sheet
        .steps()
        .unwrap()
        .iter()
        .map(|step| step.request.op())
        .collect();
    assert_eq!(ops, [Op::SetIPAddressFilter, Op::SetNetworkProtocols]);

    // A new port and a new address are two changes, whichever comes first.
    let address = fields(json!({"address": "192.0.2.15"}));
    let why = sheet.change("network.ipv4", &one(), &address).await;
    let why = why.unwrap_err().to_string();
    assert!(why.contains("One after the other"), "{why}");
    assert_eq!(sheet.steps().unwrap().len(), 2, "what was there stays");
    let mut sheet = device.sheet();
    sheet
        .change("network.ipv4", &one(), &address)
        .await
        .unwrap();
    let why = sheet.change("network.ports", &one(), &ports).await;
    assert!(why.unwrap_err().to_string().contains("One after the other"));
    // The port of the film is no door of ours.
    let film = fields(json!({"rtsp": 8554}));
    let notes = sheet.change("network.ports", &one(), &film).await.unwrap();
    assert_eq!(notes, Vec::<String>::new());
    assert_eq!(sheet.steps().unwrap().len(), 2);

    // The gateway is what carries the next request to a camera that stands
    // behind a router.
    for wanted in [
        json!({"gateway": null}),
        json!({"gateway": null, "address": "192.0.2.15"}),
    ] {
        let (camera, _, device) = self::camera().await;
        camera.from("198.51.100.7");
        let why = refusal(&device, "network.ipv4", &one(), wanted.clone()).await;
        assert!(why.contains("is the way to this computer"), "{why}");
        camera.from("192.0.2.200");
        assert!(
            !steps(&device, "network.ipv4", &one(), wanted)
                .await
                .is_empty()
        );
    }
}

/// The gateway it names may be the one of the DHCP server, which is gone with
/// it. Nobody is told by the camera, and from another network it is dead.
#[tokio::test]
async fn a_camera_that_leaves_dhcp_keeps_its_gateway() {
    let (camera, shelf, device) = camera().await;
    shelf
        .lock()
        .unwrap()
        .only(Op::GetNetworkInterfaces)
        .at_mut("IPv4/Config/DHCP")
        .unwrap()
        .set_text("true");
    *shelf.lock().unwrap().only(Op::GetDNS) = element(
        "<tt:DNSInformation><tt:FromDHCP>true</tt:FromDHCP><tt:DNSFromDHCP><tt:Type>IPv4</tt:Type>\
         <tt:IPv4Address>192.0.2.53</tt:IPv4Address></tt:DNSFromDHCP></tt:DNSInformation>",
    );
    let mut sheet = device.sheet();
    let wanted = fields(json!({"dhcp": false, "address": "192.0.2.15", "prefix": 24}));
    let notes = sheet.change("network.ipv4", &one(), &wanted).await.unwrap();
    assert!(
        notes.iter().any(|note| note.contains("Name them too")),
        "{notes:?}"
    );
    let plan = sheet.steps().unwrap();
    let ops: Vec<Op> = plan.iter().map(|step| step.request.op()).collect();
    assert_eq!(
        ops,
        [Op::SetNetworkDefaultGateway, Op::SetNetworkInterfaces]
    );
    device.send(&plan[0].request).await.unwrap();
    let sent = camera.got(Op::SetNetworkDefaultGateway).remove(0).body();
    assert_eq!(sent.said("IPv4Address"), Some("192.0.2.1"));
    let proof = plan[0].first.as_ref().unwrap();
    assert_eq!(device.off(proof).await.unwrap(), []);
}

/// A gateway that never worked is no reason to refuse another name server.
#[tokio::test]
async fn what_was_wrong_before_is_in_nobodys_way() {
    let (_, shelf, device) = camera().await;
    shelf
        .lock()
        .unwrap()
        .only(Op::GetNetworkDefaultGateway)
        .at_mut("IPv4Address")
        .unwrap()
        .set_text("10.9.9.1");
    let plan = steps(
        &device,
        "network.ipv4",
        &one(),
        json!({"dns1": "192.0.2.54"}),
    )
    .await;
    assert_eq!(plan[0].request.op(), Op::SetDNS);
    assert_eq!(plan.len(), 1);
}

#[tokio::test]
async fn an_address_that_cannot_work_is_refused_before_it_is_sent() {
    let (_, _, device) = camera().await;
    for (wanted, words) in [
        (
            json!({"address": "192.0.2.255"}),
            "the network itself or its broadcast",
        ),
        (
            json!({"address": "192.0.2.0"}),
            "the network itself or its broadcast",
        ),
        (
            json!({"address": "0.0.0.0"}),
            "no address a device could have",
        ),
        (
            json!({"address": "224.0.0.1"}),
            "no address a device could have",
        ),
        (
            json!({"address": "192.0.2.15", "prefix": 31}),
            "from 1 to 30",
        ),
        (
            json!({"gateway": "198.51.100.1"}),
            "does not lie in the network of 192.0.2.14/24",
        ),
        (
            json!({"address": "198.51.100.15"}),
            "does not lie in the network of 198.51.100.15/24",
        ),
        (
            json!({"gateway": "192.0.2.14"}),
            "is the address of the device itself",
        ),
        (
            json!({"dhcp": true, "address": "192.0.2.15"}),
            "comes from the DHCP server",
        ),
    ] {
        let why = refusal(&device, "network.ipv4", &one(), wanted.clone()).await;
        assert!(why.contains(words), "{wanted}: {why}");
    }
}

#[tokio::test]
async fn a_list_of_who_may_talk_to_it_never_shuts_this_computer_out() {
    let (camera, _, device) = camera().await;
    camera.from("192.0.2.200");
    for wanted in [
        json!({"enabled": true, "kind": "only", "only": ["198.51.100.0/24"]}),
        json!({"enabled": true, "kind": "never", "never": ["192.0.2.0/24"]}),
    ] {
        let why = refusal(&device, "network.allow", &one(), wanted).await;
        assert!(why.contains("would shut out this computer"), "{why}");
    }
    let wanted = json!({"enabled": true, "kind": "only", "only": ["192.0.2.0/24"]});
    let plan = steps(&device, "network.allow", &one(), wanted).await;
    device.send(&plan[0].request).await.unwrap();
    // While it is off there is no list to keep, and no word for what it does.
    for wanted in [
        json!({"enabled": false, "kind": "only"}),
        json!({"enabled": false, "never": ["192.0.2.9"]}),
    ] {
        let why = refusal(&device, "network.allow", &one(), wanted).await;
        assert!(why.contains("means nothing while it is off"), "{why}");
    }
    // Off is a list that holds nobody back.
    let plan = steps(&device, "network.allow", &one(), json!({"enabled": false})).await;
    device.send(&plan[0].request).await.unwrap();
    let sent = camera.got(Op::SetIPAddressFilter).remove(1).body();
    let filter = sent.child("IPAddressFilter").unwrap();
    assert_eq!(filter.said("Type"), Some("Deny"));
    assert!(filter.child("IPv4Address").is_none());
}

/// An empty list under the word for "only these": it was off, and after a
/// change and back it is off again, whichever word the device has there then.
#[tokio::test]
async fn a_list_that_was_off_can_be_put_back() {
    let (camera, shelf, device) = camera().await;
    camera.from("192.0.2.200");
    *shelf.lock().unwrap().only(Op::GetIPAddressFilter) =
        element("<tt:IPAddressFilter><tt:Type>Allow</tt:Type></tt:IPAddressFilter>");
    let was = device.sheet().read("network.allow", &one()).await.unwrap();
    let off = json!({"enabled": false, "kind": null, "only": [], "never": []});
    assert_eq!(was.values, fields(off));
    let why = refusal(&device, "network.allow", &one(), json!({"enabled": true})).await;
    assert!(why.contains("kind: is needed"), "{why}");
    let on = json!({"enabled": true, "kind": "only", "only": ["192.0.2.0/24"]});
    for wanted in [fields(on), was.values] {
        let mut sheet = device.sheet();
        sheet
            .change("network.allow", &one(), &wanted)
            .await
            .unwrap();
        device
            .send(&sheet.steps().unwrap()[0].request)
            .await
            .unwrap();
        assert_eq!(sheet.off(&device).await.unwrap(), []);
    }
}

/// On without a rule, as a camera of a few years ago has it: switched off for
/// a try, it can be as it was.
#[tokio::test]
async fn summer_time_without_a_rule_can_be_put_back() {
    let (_, shelf, device) = camera().await;
    shelf
        .lock()
        .unwrap()
        .only(Op::GetSystemDateAndTime)
        .at_mut("DaylightSavings")
        .unwrap()
        .set_text("true");
    let was = device.sheet().read("time.summer", &one()).await.unwrap();
    assert_eq!(
        (&was.values["enabled"], &was.values["from_month"]),
        (&json!(true), &Value::Null)
    );
    for wanted in [fields(json!({"enabled": false})), was.values] {
        let mut sheet = device.sheet();
        sheet.change("time.summer", &one(), &wanted).await.unwrap();
        device
            .send(&sheet.steps().unwrap()[0].request)
            .await
            .unwrap();
        assert_eq!(sheet.off(&device).await.unwrap(), []);
    }
    // Whoever switches it on without a word about the rule forgot it.
    let (_, _, device) = self::camera().await;
    let why = refusal(&device, "time.summer", &one(), json!({"enabled": true})).await;
    assert!(why.contains("from_month: is needed"), "{why}");
}

/// A name in a code of the maker's own comes out with a mark for every sign
/// that could not be read. Sent back with the rest it would be those marks.
#[tokio::test]
async fn a_name_nobody_can_read_is_not_written_over() {
    let camera = Camera::new(Login::Open);
    let mut shelf = Shelf::new();
    shelf
        .only(Op::GetVideoEncoderConfigurations2)
        .at_mut("Name")
        .unwrap()
        .set_text("CODE");
    let texts = shelf.lists.get_mut(&Op::GetOSDs2).unwrap();
    texts[1]
        .at_mut("TextString/PlainText")
        .unwrap()
        .set_text("CODE");
    camera.script(move |asked| {
        let (status, body) = shelf.answer(asked)?.unwrap();
        // Two signs of GBK, which are no letters in the code everybody uses.
        let text = String::from_utf8(body).unwrap();
        let pieces: Vec<&[u8]> = text.split("CODE").map(str::as_bytes).collect();
        Some(Ok((status, pieces.join(&b"\xb4\xf3\xc3\xc5"[..]))))
    });
    let device = Device::meet(camera.clone()).await;
    for (name, wanted) in [
        ("video.main", json!({"kbps": 2048})),
        ("text.name", json!({"left": 0.5})),
    ] {
        let mut sheet = device.sheet();
        assert!(!sheet.read(name, &one()).await.unwrap().values.is_empty());
        let why = refusal(&device, name, &one(), wanted).await;
        assert!(why.contains("would not go back as it was"), "{name}: {why}");
    }
    // The other stream has a name of its own, and a new text is what is wanted.
    for (name, wanted) in [
        ("video.light", json!({"kbps": 256})),
        ("name.channel", json!({"text": "Gate"})),
    ] {
        assert_eq!(steps(&device, name, &one(), wanted).await.len(), 1);
    }
}

/// Only what was asked for: another strength is no reason to turn the switch
/// beside it, and two times that were odd before are in nobody's way.
#[tokio::test]
async fn one_number_of_the_picture_leaves_its_neighbours_alone() {
    let (camera, shelf, device) = camera().await;
    {
        let mut shelf = shelf.lock().unwrap();
        let is = shelf.only(Op::GetImagingSettings);
        for (at, text) in [
            ("WideDynamicRange/Mode", "ON"),
            ("BacklightCompensation/Mode", "ON"),
            ("Exposure/MinExposureTime", "50000"),
        ] {
            is.at_mut(at).unwrap().set_text(text);
        }
    }
    for (name, wanted, changed) in [
        (
            "picture.backlight",
            json!({"level": 60}),
            "WideDynamicRange/Level",
        ),
        (
            "picture.exposure",
            json!({"gain_max": 30}),
            "Exposure/MaxGain",
        ),
    ] {
        let was = shelf.lock().unwrap().only(Op::GetImagingSettings).clone();
        let plan = steps(&device, name, &one(), wanted).await;
        device.send(&plan[0].request).await.unwrap();
        let sent = camera.got(Op::SetImagingSettings).pop().unwrap().body();
        let mut found = Vec::new();
        differences(&was, sent.child("ImagingSettings").unwrap(), "", &mut found);
        assert_eq!(found, [changed], "{name}");
    }
}

/// Zone and clock are one object. Whoever changes the zone did not ask for the
/// clock to be set, and a camera that is seven minutes ahead stays that.
#[tokio::test]
async fn a_new_zone_does_not_set_the_clock() {
    let (camera, shelf, device) = camera().await;
    let plan = steps(&device, "time.zone", &one(), json!({"offset_min": 120})).await;
    camera.wait(std::time::Duration::from_secs(600));
    device.send(&plan[0].request).await.unwrap();
    let off = shelf.lock().unwrap().clock_off;
    assert!(
        (off - TimeDelta::minutes(7)).abs() <= TimeDelta::seconds(1),
        "{off}"
    );
    assert_eq!(
        shelf
            .lock()
            .unwrap()
            .only(Op::GetSystemDateAndTime)
            .said("TimeZone/TZ"),
        Some("UTC-2")
    );
    // Set by this computer's clock, it is right at the moment of sending.
    let plan = steps(&device, "time.now", &one(), json!({"now": "now"})).await;
    camera.wait(std::time::Duration::from_secs(600));
    device.send(&plan[0].request).await.unwrap();
    let off = shelf.lock().unwrap().clock_off;
    assert!(off.abs() <= TimeDelta::seconds(1), "{off}");
    let clock = device
        .ask(
            Op::GetSystemDateAndTime,
            nocturne_onvif::Args::none(),
            Purpose::Read,
        )
        .await;
    let now = nocturne_onvif::Call::now(&*camera);
    assert!(Clock::read(&clock.unwrap(), now, now).unwrap().off_ms.abs() <= 1500);

    // One that follows a server is not set by hand.
    shelf
        .lock()
        .unwrap()
        .only(Op::GetSystemDateAndTime)
        .at_mut("DateTimeType")
        .unwrap()
        .set_text("NTP");
    let why = refusal(&device, "time.now", &one(), json!({"now": "now"})).await;
    assert!(why.contains("is set by its time server"), "{why}");
}

/// The two notes we make on our own copy have names a device can write too.
#[tokio::test]
async fn a_device_cannot_have_its_clock_set_by_what_it_says() {
    for (name, value) in [("set", "now"), ("off_ms", "9223372036854775807")] {
        let (_, shelf, device) = camera().await;
        shelf
            .lock()
            .unwrap()
            .only(Op::GetSystemDateAndTime)
            .set_attribute(name, value);
        let plan = steps(&device, "time.zone", &one(), json!({"offset_min": 120})).await;
        device.send(&plan[0].request).await.unwrap();
        let off = shelf.lock().unwrap().clock_off - TimeDelta::minutes(7);
        assert!(off.abs() <= TimeDelta::seconds(1), "{name}: {off}");
    }
    // One whose time cannot be read, and that says so much beside it.
    let (camera, _, device) = camera().await;
    camera.script(|asked| {
        (asked.op == Op::GetSystemDateAndTime).then(|| {
            Ok((
                200,
                message(
                    "<tds:GetSystemDateAndTimeResponse>\
                     <tds:SystemDateAndTime off_ms=\"9223372036854775807\"/>\
                     </tds:GetSystemDateAndTimeResponse>",
                ),
            ))
        })
    });
    let found = device.sheet().read("time.now", &one()).await.unwrap();
    assert_eq!(found.values["now"], Value::Null);
}

/// A person who tries one number and then another gets the second, and is not
/// told afterwards that the first is missing.
#[tokio::test]
async fn of_what_was_wanted_twice_the_last_word_counts() {
    let (_, _, device) = camera().await;
    let mut sheet = device.sheet();
    let text = |text: &str| json!({"text": text, "left": 0.5, "top": 0.5});
    for (name, to, wanted) in [
        (
            "picture.look",
            one(),
            json!({"brightness": 10, "contrast": 20}),
        ),
        ("picture.look", one(), json!({"brightness": 90})),
        ("time.zone", one(), json!({"offset_min": 120})),
        ("time.zone", Target::channel(2), json!({"offset_min": 180})),
        ("text.own", one(), text("First")),
        ("text.own", one(), json!({"text": "Second"})),
        ("text.own", one().slot(1), text("No more")),
        ("text.own", one().slot(1), json!({"enabled": false})),
    ] {
        sheet.change(name, &to, &fields(wanted)).await.unwrap();
    }
    let before = sheet.off(&device).await.unwrap();
    let missing: Vec<(&str, &Value)> = before
        .iter()
        .filter(|off| off.property != "text.own")
        .map(|off| (off.field.as_str(), &off.wanted))
        .collect();
    assert_eq!(
        missing,
        [
            ("contrast", &json!(20)),
            ("brightness", &json!(90)),
            ("offset_min", &json!(180)),
        ]
    );
    for step in sheet.steps().unwrap() {
        device.send(&step.request).await.unwrap();
    }
    assert_eq!(sheet.off(&device).await.unwrap(), []);
}

/// Another codec has limits of its own, and what is kept has to fit them too:
/// the camera would refuse all of it, or bend it without a word.
#[tokio::test]
async fn another_codec_is_refused_with_numbers_it_does_not_take() {
    let (_, shelf, device) = camera().await;
    for options in shelf
        .lock()
        .unwrap()
        .lists
        .get_mut(&Op::GetVideoEncoderConfigurationOptions2)
        .unwrap()
    {
        if options.said("Encoding") == Some("H265") {
            options.set_attribute("GovLengthRange", "1 40");
            options.at_mut("BitrateRange/Max").unwrap().set_text("2048");
        }
    }
    for (wanted, field) in [
        (json!({"codec": "h265", "key_every": 40}), "kbps: 4096"),
        (json!({"codec": "h265", "kbps": 2048}), "key_every: 50"),
    ] {
        let why = refusal(&device, "video.main", &one(), wanted).await;
        assert!(why.contains(field), "{why}");
    }
    let wanted = json!({"codec": "h265", "kbps": 2048, "key_every": 40});
    assert_eq!(steps(&device, "video.main", &one(), wanted).await.len(), 1);
}

/// Lists: made, found again by the mark the device chose, and taken away.
#[tokio::test]
async fn lines_and_masks_are_made_and_taken_away() {
    let (camera, shelf, device) = camera().await;
    let mut sheet = device.sheet();
    for (slot, text) in [(0, "First"), (1, "Second")] {
        let wanted = json!({"text": text, "left": 0.5, "top": 0.1});
        sheet
            .change("text.own", &one().slot(slot), &fields(wanted))
            .await
            .unwrap();
        let wanted = json!({"enabled": true, "left": 0.0, "top": 0.0, "right": 0.1, "bottom": 0.1});
        sheet
            .change("picture.masks", &one().slot(slot + 1), &fields(wanted))
            .await
            .unwrap();
    }
    for step in sheet.steps().unwrap() {
        device.send(&step.request).await.unwrap();
    }
    assert_eq!(sheet.off(&device).await.unwrap(), []);
    // A new one looks like those that are there.
    let made = camera.got(Op::CreateOSD2).remove(0).body();
    assert_eq!(made.said("OSD/TextString/FontSize"), Some("32"));
    assert_eq!(
        camera
            .got(Op::CreateMask)
            .remove(0)
            .body()
            .said("Mask/Type"),
        Some("Pixelated")
    );

    let mut sheet = device.sheet();
    let second = sheet.read("text.own", &one().slot(1)).await.unwrap();
    assert_eq!(
        (&second.values["text"], second.slots),
        (&json!("Second"), Some(2))
    );
    let mark = second.mark.unwrap();
    // The first one goes; the second is meant by its mark all the same.
    sheet
        .change("text.own", &one(), &fields(json!({"enabled": false})))
        .await
        .unwrap();
    let to = one().mark(&mark);
    sheet
        .change("text.own", &to, &fields(json!({"text": "Third"})))
        .await
        .unwrap();
    for step in sheet.steps().unwrap() {
        device.send(&step.request).await.unwrap();
    }
    assert_eq!(sheet.off(&device).await.unwrap(), []);
    let texts: Vec<String> = shelf.lock().unwrap().lists[&Op::GetOSDs2]
        .iter()
        .filter_map(|osd| osd.said("TextString/PlainText").map(str::to_owned))
        .collect();
    assert_eq!(texts, ["Camera 01", "Third"]);

    // There is room for one clock, and it is there.
    let (_, shelf, device) = self::camera().await;
    let limits = device.sheet().limits("text.own", &one()).await.unwrap();
    assert_eq!(limits["slots"]["max"], 9);
    let mut full = shelf.lock().unwrap().lists[&Op::GetOSDs2].clone();
    for n in 0..12 {
        let mut more = full[1].clone();
        more.set_attribute("token", format!("t{n}"));
        full.push(more);
    }
    shelf.lock().unwrap().lists.insert(Op::GetOSDs2, full);
    let wanted = json!({"text": "x", "left": 0, "top": 0});
    let why = refusal(&device, "text.own", &one().slot(20), wanted).await;
    assert!(why.contains("has no room"), "{why}");
}

/// Older cameras have the older media service only, and are written by it.
#[tokio::test]
async fn what_the_older_service_told_is_written_by_the_older_service() {
    let camera = Camera::at(
        Login::Open,
        nocturne_onvif::Reached::new(false, "192.168.2.236", 8000),
    );
    camera.with(|state| state.answers.remove(&Op::GetServices));
    camera.says(
        Op::GetCapabilities,
        recorded("reolink_trackmix_capabilities"),
    );
    camera.says(Op::GetProfiles, recorded("reolink_trackmix_profiles"));
    camera.says(Op::GetVideoSources, message(
        "<trt:GetVideoSourcesResponse><trt:VideoSources token=\"000\"><tt:Framerate>25</tt:Framerate>\
         <tt:Resolution><tt:Width>3840</tt:Width><tt:Height>2160</tt:Height></tt:Resolution>\
         </trt:VideoSources></trt:GetVideoSourcesResponse>",
    ));
    // The settings as the recorded profiles hold them.
    let profiles = tree(Op::GetProfiles, &recorded("reolink_trackmix_profiles")).unwrap();
    let all: String = profiles
        .each("Profiles")
        .map(|p| {
            xml::write(&renamed(
                p.child("VideoEncoderConfiguration").unwrap(),
                "Configurations",
            ))
        })
        .collect();
    camera.says(Op::GetVideoEncoderConfigurations, message(&format!(
        "<trt:GetVideoEncoderConfigurationsResponse>{all}</trt:GetVideoEncoderConfigurationsResponse>"
    )));
    camera.says(
        Op::SetVideoEncoderConfiguration,
        message("<trt:SetVideoEncoderConfigurationResponse/>"),
    );
    let device = Device::meet(camera.clone()).await;
    let plan = steps(
        &device,
        "video.light",
        &one(),
        json!({"kbps": 512, "key_every": 40}),
    )
    .await;
    assert_eq!(plan[0].request.op(), Op::SetVideoEncoderConfiguration);
    device.send(&plan[0].request).await.unwrap();
    let sent = camera
        .got(Op::SetVideoEncoderConfiguration)
        .remove(0)
        .body();
    let was = profiles
        .each("Profiles")
        .nth(1)
        .unwrap()
        .child("VideoEncoderConfiguration")
        .unwrap();
    let mut found = Vec::new();
    differences(was, sent.child("Configuration").unwrap(), "", &mut found);
    assert_eq!(found, ["RateControl/BitrateLimit", "H264/GovLength"]);
    assert_eq!(
        sent.child("Configuration").unwrap().attribute("token"),
        Some("001")
    );
    assert_eq!(sent.said("ForcePersistence"), Some("true"));

    // It has whole numbers where the newer one may have others.
    let why = refusal(&device, "video.light", &one(), json!({"fps": 12.5})).await;
    assert!(why.contains("must be a whole number"), "{why}");

    // One that puts the newer codec into the older service has its own part
    // for it there, and is written where it was read.
    let of_h265 = all
        .replace(">H264</", ">H265</")
        .replace("tt:H264>", "tt:H265>");
    assert_ne!(of_h265, all);
    camera.says(Op::GetVideoEncoderConfigurations, message(&format!(
        "<trt:GetVideoEncoderConfigurationsResponse>{of_h265}</trt:GetVideoEncoderConfigurationsResponse>"
    )));
    camera.forget();
    let plan = steps(&device, "video.light", &one(), json!({"key_every": 40})).await;
    device.send(&plan[0].request).await.unwrap();
    let sent = camera.got(Op::SetVideoEncoderConfiguration).remove(0);
    assert_eq!(sent.body().said("Configuration/H265/GovLength"), Some("40"));
}

/// A question that got no answer is not "there is nothing to set".
#[tokio::test]
async fn silence_is_no_reading_and_no_refusal() {
    let (camera, _, device) = camera().await;
    camera.script(|_| Some(Err(NoAnswer::Timeout)));
    for way in WAYS {
        let why = device.sheet().read(way.property, &one()).await.unwrap_err();
        assert_eq!(why.word(), Word::Timeout, "{}", way.property);
    }
    // One of three parts is missing: the rest is told, and that one is named.
    let (camera, shelf, device) = self::camera().await;
    shelf
        .lock()
        .unwrap()
        .lists
        .remove(&Op::GetNetworkDefaultGateway);
    let found = device.sheet().read("network.ipv4", &one()).await.unwrap();
    assert!(!found.values.contains_key("gateway"));
    assert_eq!(found.values["address"], "192.0.2.14");
    assert!(
        found
            .notes
            .iter()
            .any(|note| note.starts_with("Its gateway: ")),
        "{:?}",
        found.notes
    );
    let why = refusal(
        &device,
        "network.ipv4",
        &one(),
        json!({"gateway": "192.0.2.2"}),
    )
    .await;
    assert!(why.contains("does not have this"), "{why}");
    drop(camera);
}

/// What was approved is what is sent: the text a plan is bound to is the same
/// whenever it is written, and holds every value.
#[tokio::test]
async fn a_plan_is_the_same_text_until_something_in_it_changes() {
    let shown = |plan: Vec<Step>| plan.iter().map(|s| s.request.shown()).collect::<Vec<_>>();
    let wanted = json!({"offset_min": 120});
    let (camera, _, device) = camera().await;
    let first = shown(steps(&device, "time.zone", &one(), wanted.clone()).await);
    camera.wait(std::time::Duration::from_secs(3600));
    let second = shown(steps(&device, "time.zone", &one(), wanted).await);
    assert_eq!(first, second);
    let other = shown(steps(&device, "time.zone", &one(), json!({"offset_min": 60 * 3})).await);
    assert_ne!(first, other);
    // And the question itself is refused where it does not belong.
    let wrong = question(
        Op::SetOSD,
        &nocturne_onvif::Args::none(),
        Purpose::Use,
        None,
    );
    assert!(matches!(
        Failure::from(wrong.unwrap_err()),
        Failure::Unasked(_)
    ));
}

/// A device that marks its channel name is believed. One that does not has
/// several lines, and which of them is the name only a person knows.
#[tokio::test]
async fn which_line_is_the_name_is_marked_or_said_by_a_person() {
    let (camera, shelf, device) = camera().await;
    let name = device.sheet().read("name.channel", &one()).await.unwrap();
    assert_eq!(
        (&name.values["text"], name.notes.len()),
        (&json!("Camera 01"), 0)
    );

    for osd in shelf.lock().unwrap().lists.get_mut(&Op::GetOSDs2).unwrap() {
        osd.at_mut("TextString").unwrap().remove("Extension");
    }
    let mut more = shelf.lock().unwrap().lists[&Op::GetOSDs2][1].clone();
    more.set_attribute("token", "another");
    more.at_mut("TextString/PlainText")
        .unwrap()
        .set_text("No entry");
    shelf
        .lock()
        .unwrap()
        .lists
        .get_mut(&Op::GetOSDs2)
        .unwrap()
        .push(more);
    let guess = device.sheet().read("name.channel", &one()).await.unwrap();
    assert_eq!(guess.values["text"], "Camera 01");
    assert!(!guess.notes.is_empty(), "a guess is said to be one");

    let mut sheet = device.sheet();
    sheet.name_is(1, 1);
    assert_eq!(
        sheet.read("name.channel", &one()).await.unwrap().values["text"],
        "No entry"
    );
    sheet
        .change("name.channel", &one(), &fields(json!({"text": "Gate"})))
        .await
        .unwrap();
    for step in sheet.steps().unwrap() {
        device.send(&step.request).await.unwrap();
    }
    assert_eq!(
        camera.got(Op::SetOSD2)[0]
            .body()
            .child("OSD")
            .unwrap()
            .attribute("token"),
        Some("another")
    );
    assert_eq!(sheet.off(&device).await.unwrap(), []);
}

/// A word the device leaves out is not filled in by us: the whole object goes
/// back, and it would go back with our guess in it.
#[tokio::test]
async fn a_clock_that_says_half_of_itself_is_not_written() {
    for (gone, words) in [
        ("DateTimeType", "where it has its time from"),
        ("DaylightSavings", "whether it is summer time"),
    ] {
        let (_, shelf, device) = camera().await;
        shelf
            .lock()
            .unwrap()
            .only(Op::GetSystemDateAndTime)
            .remove(gone);
        for (name, wanted) in [
            ("time.zone", json!({"offset_min": 120})),
            ("time.now", json!({"now": "now"})),
        ] {
            let why = refusal(&device, name, &one(), wanted).await;
            assert!(why.contains(words), "{name}: {why}");
        }
        // What is so already needs no request.
        let same = steps(&device, "time.zone", &one(), json!({"offset_min": 60})).await;
        assert_eq!(same, []);
    }
}

/// Nothing and odd numbers included: what was read is what a change is taken
/// back to.
#[tokio::test]
async fn whatever_was_told_may_be_wanted() {
    let (_, shelf, device) = camera().await;
    {
        let mut shelf = shelf.lock().unwrap();
        shelf.only(Op::GetHostname).remove("Name");
        shelf.only(Op::GetNetworkProtocols).remove("Port");
        shelf.only(Op::GetIPAddressFilter).remove("Type");
        // None of it is on the device's own lists of what it takes.
        let encoder = shelf.only(Op::GetVideoEncoderConfigurations2);
        for (at, text) in [
            ("RateControl/BitrateLimit", "20000"),
            ("RateControl/FrameRateLimit", "24"),
            ("Resolution/Height", "1088"),
        ] {
            encoder.at_mut(at).unwrap().set_text(text);
        }
        encoder.set_attribute("GovLength", "400");
        let picture = shelf.only(Op::GetImagingSettings);
        picture
            .at_mut("Exposure/MinExposureTime")
            .unwrap()
            .set_text("10");
    }
    let names = [
        "name.device",
        "network.ports",
        "network.allow",
        "video.main",
        "picture.exposure",
    ];
    for name in names {
        let was = device.sheet().read(name, &one()).await.unwrap();
        let mut sheet = device.sheet();
        sheet
            .change(name, &one(), &was.values)
            .await
            .unwrap_or_else(|why| panic!("{name}: {why}"));
        assert_eq!(sheet.steps().unwrap(), [], "{name}");
    }
    let nothing = device.sheet().read("name.device", &one()).await.unwrap();
    assert_eq!(nothing.values["text"], Value::Null);
}

/// The same address in another hand is no reason to tell somebody that the
/// change did not work, and have it taken back.
#[tokio::test]
async fn an_address_in_another_spelling_is_the_same_address() {
    let (camera, _, device) = camera().await;
    camera.from("192.0.2.200");
    for (name, wanted) in [
        ("network.ipv4", json!({"dns1": "2001:DB8:0:0::53"})),
        (
            "network.allow",
            json!({"enabled": true, "kind": "only", "only": ["192.0.2.200/32", "198.51.100.7"]}),
        ),
    ] {
        let mut sheet = device.sheet();
        let wanted = fields(wanted);
        sheet.change(name, &one(), &wanted).await.unwrap();
        for step in sheet.steps().unwrap() {
            device.send(&step.request).await.unwrap();
        }
        assert_eq!(sheet.off(&device).await.unwrap(), [], "{name}");
    }
    // And another one is another one.
    let proof = nocturne_onvif::Proof {
        property: "network.allow".to_owned(),
        fields: fields(json!({"only": ["192.0.2.200/31", "198.51.100.7"]})),
    };
    assert_eq!(device.off(&proof).await.unwrap().len(), 1);
}

/// From the next network over, everything we send goes through the gateway we
/// are about to change.
#[tokio::test]
async fn a_new_gateway_that_carries_our_own_questions_is_said() {
    let wanted = fields(json!({"gateway": "192.0.2.254"}));
    for (from, said) in [("198.51.100.7", true), ("192.0.2.200", false)] {
        let (camera, _, device) = camera().await;
        camera.from(from);
        let mut sheet = device.sheet();
        let notes = sheet.change("network.ipv4", &one(), &wanted).await.unwrap();
        let is_said = notes.iter().any(|n| n.contains("it is lost from here"));
        assert_eq!(is_said, said, "{from}: {notes:?}");
    }
}
