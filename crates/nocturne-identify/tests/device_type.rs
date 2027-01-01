//! Which device type is chosen for what was found.

mod common;

use common::{NOW, seen};
use nocturne_identify::device_type::{Choice, MeantFor, Speaks, choose};
use nocturne_identify::{Kind, Observation, Packs};

/// Device types as their files will say it.
fn types() -> Vec<(&'static str, MeantFor)> {
    let builder = |builder: &str, kind| MeantFor {
        builder: Some(builder.to_owned()),
        speaks: None,
        kind,
    };
    let speaks = |speaks, kind| MeantFor {
        builder: None,
        speaks: Some(speaks),
        kind,
    };
    vec![
        ("dahua_recorder", builder("dahua", vec![Kind::Recorder])),
        ("dahua_camera", builder("dahua", vec![Kind::Camera])),
        ("onvif_camera", speaks(Speaks::Onvif, vec![Kind::Camera])),
        ("rtsp_camera", speaks(Speaks::Rtsp, vec![Kind::Camera])),
    ]
}

fn chosen(seen: &[Observation]) -> Choice {
    let packs = Packs::built_in();
    let identity = packs.identify(seen, NOW);
    let types = types();
    let given = types.iter().map(|(id, meant)| (*id, meant));
    let choice = choose(&packs, &identity, seen, given.clone());
    let turned = choose(&packs, &identity, seen, given.rev());
    assert_eq!(choice, turned, "the order of the files changes nothing");
    choice
}

fn offered(choice: &Choice) -> Vec<&str> {
    choice
        .offered
        .iter()
        .map(|offer| offer.id.as_str())
        .collect()
}

/// The stream of a Dahua box that asks for a login: a camera or a recorder,
/// and nothing tells which.
fn stream() -> Vec<Observation> {
    vec![
        seen("mac.registry", "Zhejiang Dahua Technology"),
        seen("ports.tcp", serde_json::json!([80, 554, 37777])),
        seen("rtsp.status", 401),
        seen("rtsp.realm", "Login to 4K0ABCDPAJ12345"),
    ]
}

#[test]
fn a_set_of_kinds_chooses_no_device_type() {
    let choice = chosen(&stream());
    assert_eq!(choice.chosen, None);
    assert_eq!(offered(&choice), ["dahua_camera", "dahua_recorder"]);
    for offer in &choice.offered {
        assert_eq!(offer.why.len(), 2, "what it is and who built it: {offer:?}");
        assert!(
            offer.why[0].contains("camera or recorder, likely"),
            "{offer:?}"
        );
        assert!(
            offer.why[1].starts_with("built by Dahua, sure"),
            "{offer:?}"
        );
    }
    let open = choice.open.unwrap();
    assert_eq!(open, "it is a camera or a recorder; signing in tells which");
}

#[test]
fn the_first_signed_in_reading_or_a_person_decides() {
    let signed_in = seen("maker.class", "NVR").signed_in("cred_1");
    let person = Observation::value("person.kind", "recorder", NOW, "Petr");
    for decides in [signed_in, person] {
        let mut all = stream();
        all.push(decides);
        let choice = chosen(&all);
        assert_eq!(choice.chosen.as_deref(), Some("dahua_recorder"));
        assert_eq!(offered(&choice), ["dahua_recorder"]);
        assert_eq!(choice.open, None);
    }
}

#[test]
fn one_that_knows_the_firmware_stands_before_one_that_knows_the_protocol() {
    let mut camera = stream();
    camera.push(seen("onvif.answers", true));
    camera.push(seen("onvif.scope.hardware", "DH-IPC-HFW2431S"));
    assert_eq!(chosen(&camera).chosen.as_deref(), Some("dahua_camera"));

    // Another make: what it speaks is all there is to go by.
    let nobodys = [
        seen("onvif.scope.hardware", "IPC-X1"),
        seen("onvif.types", "NetworkVideoTransmitter"),
        seen("onvif.answers", true),
        seen("person.kind", "camera"),
    ];
    assert_eq!(chosen(&nobodys).chosen.as_deref(), Some("onvif_camera"));
}

/// There is a file for one of the two that may have built it. That it is the
/// only file is no reason to take it.
#[test]
fn one_of_two_builders_is_not_chosen_because_the_other_has_no_file() {
    let packs = Packs::built_in();
    let all = [
        seen("person.kind", "camera"),
        seen("rtsp.sdp", "s=Media Server\na=packetization-supported:DH"),
    ];
    let mut identity = packs.identify(&all, NOW);
    let types = types();
    let given = || types.iter().map(|(id, meant)| (*id, meant));
    let one = choose(&packs, &identity, &all, given());
    assert_eq!(one.chosen.as_deref(), Some("dahua_camera"));
    identity.builder.value = None;
    identity.builder.or = Some(vec!["dahua".to_owned(), "hikvision".to_owned()]);
    let two = choose(&packs, &identity, &all, given());
    assert_eq!(two.chosen, None);
    assert_eq!(offered(&two), ["dahua_camera"]);
    assert!(two.open.unwrap().contains("Dahua or Hikvision"));
}

#[test]
fn two_that_fit_equally_are_offered_and_none_is_chosen() {
    let camera = [
        seen("person.kind", "camera"),
        seen("onvif.answers", true),
        seen("rtsp.status", 401),
    ];
    let choice = chosen(&camera);
    assert_eq!(choice.chosen, None);
    assert_eq!(offered(&choice), ["onvif_camera", "rtsp_camera"]);
}

#[test]
fn what_was_asked_and_does_not_speak_it_is_not_offered_it() {
    let camera = [seen("person.kind", "camera"), seen("onvif.answers", false)];
    let choice = chosen(&camera);
    assert!(choice.offered.is_empty());
    assert_eq!(
        choice.open.as_deref(),
        Some("no device type is made for it")
    );
}

/// Port 80 says no and port 8080 says yes, and which was asked last is chance.
#[test]
fn what_speaks_it_on_one_port_is_offered_it_whatever_the_others_say() {
    let on = |port: &str, answers: bool, ago: i64| {
        Observation::value(
            "onvif.answers",
            answers,
            NOW - ago,
            &format!("192.0.2.31:{port}"),
        )
    };
    let camera = seen("onvif.scope.hardware", "M1065-LW");
    for (offers, answers) in [
        (true, [on("8080", true, 1000), on("80", false, 0)]),
        (true, [on("80", false, 0), on("8080", true, 1000)]),
        (false, [on("8080", true, 1000), on("8080", false, 0)]),
        // Two answers of one moment: the same whoever comes first.
        (true, [on("80", false, 0), on("80", true, 0)]),
        (true, [on("80", true, 0), on("80", false, 0)]),
    ] {
        let person = seen("person.kind", "camera");
        let all = [&answers[..], &[camera.clone(), person]].concat();
        let choice = chosen(&all);
        let found = offered(&choice).contains(&"onvif_camera");
        assert_eq!(found, offers, "{answers:?}: {choice:?}");
    }
}

#[test]
fn signs_are_no_reason_to_choose() {
    let signs = [
        seen("mac.registry", "Zhejiang Dahua Technology"),
        seen("port.poe_state", "delivering"),
    ];
    let choice = chosen(&signs);
    assert!(choice.offered.is_empty(), "{choice:?}");
    assert_eq!(
        choice.open.as_deref(),
        Some("it is not clear yet what it is")
    );
}
