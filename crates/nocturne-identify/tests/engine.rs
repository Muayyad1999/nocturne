//! How sure, and why: the sentences of the specification's chapter "How sure".

mod common;

use common::{Chance, NOW, PLAIN, devices, seen};
use nocturne_identify::{
    Asked, Do, Family, Identity, Observation, Packs, Question, Said, State, Strength, Word,
};

const DAY: i64 = 24 * 60 * 60 * 1000;
const DAHUA: &str = "Zhejiang Dahua Technology";

fn identify(seen: &[Observation]) -> Identity {
    Packs::built_in().identify(seen, NOW)
}

fn answer(said: &Said) -> (Option<&str>, Word) {
    (said.value.as_deref(), said.word)
}

#[test]
fn ten_answers_of_one_web_server_are_one_voice() {
    // Two traces of one firmware, both on its page.
    let page = [
        seen("http.server", "Hikvision-Webs"),
        seen("http.icon.mmh3", 999_357_577),
    ];
    let one = identify(&page[..1]);
    let several = identify(&page);
    assert_eq!(answer(&one.builder), (Some("hikvision"), Word::Likely));
    assert_eq!(answer(&several.builder), (Some("hikvision"), Word::Likely));
    assert_eq!(several.builder.why.len(), 2, "both are shown, each once");

    // The same word from another family is another voice.
    let two = identify(&[
        page[0].clone(),
        seen(
            "tls.subject",
            "CN=www.hikvision.com,OU=DVRNVR,O=HIKVISION,L=HangZhou,ST=ZheJiang,C=CN",
        ),
    ]);
    let families: Vec<Family> = two.builder.why.iter().map(|why| why.family).collect();
    assert_eq!(families, [Family::Http, Family::Tls]);
    assert_eq!(answer(&two.builder), (Some("hikvision"), Word::Sure));
}

/// Not for one maker of all there are, and the closest ones are those who make
/// nothing but cameras.
#[test]
fn a_registered_maker_alone_never_says_camera() {
    let packs = Packs::built_in();
    let mut names = 0;
    for maker in packs.makers() {
        for name in &maker.mac {
            let identity = packs.identify(&[seen("mac.registry", name.as_str())], NOW);
            assert_eq!(identity.kind.word, Word::Unknown, "{name}");
            assert!(identity.kind.value.is_none() && identity.kind.or.is_none());
            names += 1;
        }
    }
    assert!(names > 300, "{names}");
}

#[test]
fn a_second_habit_makes_it_possible_and_no_more() {
    let habits = [
        seen("mac.registry", DAHUA),
        seen("port.poe_state", "delivering"),
        seen("port.traffic_shape", "steady-in"),
        seen("ports.tcp", serde_json::json!([80, 554])),
        seen("rtsp.status", 401),
    ];
    let words: Vec<Word> = (1..=habits.len())
        .map(|count| identify(&habits[..count]).kind.word)
        .collect();
    assert_eq!(words[0], Word::Unknown);
    assert!(
        words[1..].iter().all(|word| *word == Word::Possible),
        "{words:?}"
    );
}

#[test]
fn five_open_ports_stay_possible() {
    let ports = serde_json::json!([80, 443, 554, 8000, 37777]);
    let alone = identify(&[seen("ports.tcp", ports.clone())]);
    assert_eq!(alone.kind.word, Word::Unknown, "one family, one habit");
    assert_eq!(alone.builder.word, Word::Unknown);
    let with_maker = identify(&[seen("ports.tcp", ports), seen("mac.registry", DAHUA)]);
    assert_eq!(with_maker.kind.word, Word::Possible);
}

#[test]
fn a_brand_is_not_a_builder() {
    let identity = identify(&[
        seen("onvif.manufacturer", "Amcrest").signed_in("cred_1"),
        seen("rtsp.sdp", "s=Media Server\r\na=packetization-supported:DH"),
    ]);
    assert_eq!(answer(&identity.brand), (Some("amcrest"), Word::Confirmed));
    assert_eq!(answer(&identity.builder), (Some("dahua"), Word::Likely));
    assert!(identity.brand.against.is_empty(), "{:?}", identity.brand);
    assert!(identity.builder.against.is_empty());

    // One that sells only its own is both.
    let own = identify(&[seen("onvif.manufacturer", "AXIS").signed_in("cred_1")]);
    assert_eq!(answer(&own.builder), (Some("axis"), Word::Confirmed));
}

#[test]
fn what_does_not_fit_lowers_the_word_and_is_named() {
    let printer = seen("ipp.make_and_model", "HP LaserJet M404dn");
    let alone = identify(std::slice::from_ref(&printer));
    assert_eq!(answer(&alone.kind), (Some("printer"), Word::Sure));

    // A trace speaks against it, and is weaker than what it says itself.
    let other = seen("http.title", "NETSurveillance WEB");
    let split = identify(&[printer.clone(), other]);
    assert_eq!(answer(&split.kind), (Some("printer"), Word::Likely));
    let against = &split.kind.against;
    assert_eq!(against.len(), 1, "{against:?}");
    assert_eq!(against[0].field, "http.title");
    assert!(
        against[0].says.contains("NETSurveillance WEB"),
        "{against:?}"
    );

    // A habit is listed and lowers nothing.
    let habit = identify(&[printer, seen("ports.tcp", serde_json::json!([554]))]);
    assert_eq!(answer(&habit.kind), (Some("printer"), Word::Sure));
    assert!(
        habit
            .kind
            .against
            .iter()
            .any(|why| why.strength == Some(Strength::E))
    );
}

#[test]
fn what_was_seen_this_week_stands_before_what_is_older() {
    // Over two ways: over one the newer takes the place of the older.
    let model =
        |model: &str, age: i64| Observation::value("onvif.scope.hardware", model, NOW - age, model);
    let swapped = [
        model("DH-IPC-HFW2431S", 30 * DAY),
        model("DS-2CD2143G0-I", DAY),
    ];
    let identity = identify(&swapped);
    assert_eq!(identity.model.value.as_deref(), Some("DS-2CD2143G0-I"));
    assert_eq!(
        identity.model.word,
        Word::Sure,
        "the old one does not lower it"
    );
    let old = &identity.model.against;
    assert_eq!(old.len(), 1, "and is shown");
    assert_eq!(old[0].at, NOW - 30 * DAY, "with its date");

    // Of one age they speak against each other.
    let both = identify(&[model("DH-IPC-HFW2431S", DAY), model("DS-2CD2143G0-I", DAY)]);
    assert!(both.model.word < Word::Sure && both.model.value.is_none());

    // One with nothing newer beside it stays what it was.
    let alone = identify(&swapped[..1]);
    assert_eq!(alone.model.word, Word::Sure);

    // A week is a week, and the last moment of it counts.
    let edge = |age| {
        identify(&[
            model("DS-2CD2143G0-I", 7 * DAY),
            model("DH-IPC-HFW2431S", age),
        ])
    };
    assert!(edge(7 * DAY).model.value.is_none());
    assert!(edge(7 * DAY + 1).model.value.is_some());
}

#[test]
fn something_old_and_stronger_is_not_outweighed_by_something_new_and_weaker() {
    let identity = identify(&[
        Observation::value("onvif.model", "IPC-HFW2431S", NOW - 30 * DAY, "192.0.2.31")
            .signed_in("cred_1"),
        seen("onvif.scope.hardware", "DS-2CD2143G0-I"),
    ]);
    assert_eq!(identity.model.value.as_deref(), Some("IPC-HFW2431S"));
    assert_eq!(identity.model.word, Word::Sure, "one less than confirmed");
}

#[test]
fn a_persons_word_stays_and_the_devices_new_one_is_shown() {
    let said = Observation::value("person.model", "IPC-HFW2431S", NOW - 400 * DAY, "Petr");
    let before = identify(std::slice::from_ref(&said));
    assert_eq!(
        answer(&before.model),
        (Some("IPC-HFW2431S"), Word::Confirmed)
    );
    let by = before.model.by.as_ref().unwrap();
    assert_eq!((by.who.as_str(), by.at), ("Petr", NOW - 400 * DAY));

    let after = identify(&[
        said,
        seen("onvif.model", "IPC-HDW5442T").signed_in("cred_1"),
    ]);
    assert_eq!(answer(&after.model), (Some("IPC-HFW2431S"), Word::Sure));
    assert!(after.model.by.is_some());
    assert_eq!(after.model.against[0].value, "IPC-HDW5442T");
}

#[test]
fn the_last_word_of_a_person_is_the_one_that_counts() {
    let said = |kind: &str, days: i64, who: &str| {
        Observation::value("person.kind", kind, NOW - days * DAY, who)
    };
    let identity = identify(&[said("recorder", 1, "Petr"), said("camera", 9, "Marta")]);
    assert_eq!(identity.kind.value.as_deref(), Some("recorder"));
    assert_eq!(identity.kind.by.unwrap().who, "Petr");
}

#[test]
fn unknown_not_told_and_not_asked_are_three_answers() {
    let model = |state: State, note: &str| {
        let seen = Observation::nothing("onvif.model", state, NOW, "192.0.2.31");
        identify(&[if note.is_empty() {
            seen
        } else {
            seen.because(note)
        }])
    };
    let empty = model(State::Empty, "");
    let refused = model(State::Refused, "");
    let login = model(State::NeedsLogin, "");
    let closed = model(State::Closed, "");
    let broken = model(State::Broken, "");
    let missing = model(State::NotSupported, "");
    let mut sentences = Vec::new();
    for identity in [&empty, &refused, &login, &closed, &broken, &missing] {
        assert_eq!(identity.model.word, Word::Unknown);
        assert!(identity.not_asked.is_empty());
        sentences.push(identity.model.why[0].says.clone());
    }
    sentences.sort();
    let count = sentences.len();
    sentences.dedup();
    assert_eq!(sentences.len(), count, "no two read alike: {sentences:#?}");

    let why = "no ONVIF login chosen for this network";
    let not_asked = model(State::NotAsked, why);
    assert!(not_asked.model.why.is_empty(), "it did not say anything");
    assert_eq!(not_asked.not_asked[0].why, why);
    let nothing = identify(&[]);
    assert!(nothing.model.why.is_empty() && nothing.not_asked.is_empty());

    // And each leads to another step.
    assert_eq!(not_asked.next.unwrap().what, Do::Ask);
    assert_eq!(login.next.unwrap().what, Do::SignIn);
    assert_eq!(nothing.next.unwrap().what, Do::SayWhatItIs);

    // Asking costs nobody anything; a login has to be looked for.
    let both = identify(&[
        Observation::nothing("onvif.model", State::NeedsLogin, NOW, "192.0.2.31:80"),
        Observation::nothing("snmp.sys_descr", State::NotAsked, NOW, "192.0.2.31:161"),
    ]);
    assert_eq!(both.next.unwrap().what, Do::Ask);
}

#[test]
fn a_value_that_says_nothing_supports_nothing() {
    for (field, value) in [
        ("onvif.manufacturer", "General"),
        ("maker.model", "IPC"),
        ("onvif.scope.hardware", "Network Camera"),
        ("dhcp.host_name", "localhost"),
    ] {
        let identity = identify(&[seen(field, value)]);
        for question in PLAIN {
            if *question == Question::Kind {
                continue;
            }
            let said = identity.said(*question).unwrap();
            assert_eq!(said.word, Word::Unknown, "{field} {value}: {said:?}");
        }
        assert!(identity.label.is_none(), "{field} {value}");
    }
}

#[test]
fn model_serial_and_firmware_are_never_worked_out() {
    for (name, seen) in devices() {
        let identity = identify(&seen);
        for question in [Question::Model, Question::Serial, Question::Firmware] {
            let said = identity.said(question).unwrap();
            let told = said
                .why
                .iter()
                .any(|why| why.strength.is_some_and(|strength| strength <= Strength::B));
            assert!(said.word == Word::Unknown || told, "{name}: {said:?}");
        }
    }
}

/// Signed in it gives the short name and to everybody the long one; the same
/// voice says both, so neither has more behind it.
#[test]
fn a_name_and_its_longer_form_are_one_model_and_no_choice() {
    let identity = identify(&[
        seen("onvif.model", "IPC-HFW2431S-S-S2").signed_in("cred_1"),
        seen("onvif.scope.hardware", "DH-IPC-HFW2431S-S-S2"),
    ]);
    let model = &identity.model;
    assert_eq!(
        answer(model),
        (Some("DH-IPC-HFW2431S-S-S2"), Word::Confirmed)
    );
    assert!(model.against.is_empty() && model.or.is_none());
}

#[test]
fn a_private_address_names_no_maker() {
    let identity = identify(&[
        seen("mac.local", true),
        seen("port.poe_state", "delivering"),
        seen("ports.tcp", serde_json::json!([80])),
    ]);
    assert_eq!(identity.brand.word, Word::Unknown);
    assert_eq!(identity.builder.word, Word::Unknown);
}

/// The registry holds many names that begin like a maker's.
#[test]
fn a_scale_factory_is_no_camera_maker() {
    for name in [
        "Shanghai Dahua Scale Factory",
        "Dahua",
        "Hikvision Somebody",
    ] {
        let identity = identify(&[
            seen("mac.registry", name),
            seen("port.poe_state", "delivering"),
        ]);
        assert_eq!(identity.builder.word, Word::Unknown, "{name}");
        assert_eq!(identity.kind.word, Word::Unknown, "{name}");
    }
}

#[test]
fn a_server_with_virtual_machines_is_no_switch() {
    let server = [
        seen("mac.registry", "Dell"),
        seen("snmp.forwards", "bridge"),
        seen("snmp.bridge_ports", 1),
        seen("port.behind", "virtual"),
    ];
    let kind = identify(&server).kind;
    let kinds = ["switch", "router"];
    assert!(
        !kind
            .values()
            .iter()
            .any(|kind| kinds.contains(&kind.as_str())),
        "{kind:?}"
    );
    // The count of ports is what tells them apart.
    let switch = [
        seen("snmp.forwards", "bridge"),
        seen("snmp.bridge_ports", 24),
    ];
    assert_eq!(
        answer(&identify(&switch).kind),
        (Some("switch"), Word::Sure)
    );
}

#[test]
fn a_storage_box_that_streams_is_no_camera() {
    let kind = identify(&[
        seen("mac.registry", "Synology"),
        seen("ports.tcp", serde_json::json!([80, 445, 554, 5000])),
        seen("rtsp.status", 401),
    ])
    .kind;
    assert_eq!(answer(&kind), (Some("storage"), Word::Possible), "{kind:?}");
}

#[test]
fn a_list_from_before_the_last_swap_says_nothing_about_the_new_camera() {
    let list = |connected: bool| {
        [
            seen("told.connected", connected),
            seen("told.brand", "Hikvision"),
            seen("told.model", "DS-2CD2143G0-I"),
            seen("told.serial", "DS-2CD2143G0-I20190101AAWRD12345678"),
        ]
        .map(|seen| Observation {
            via: "NVR-1".to_owned(),
            ..seen.told()
        })
    };
    let camera = [
        seen("maker.model", "IPC-HFW2431S"),
        seen("maker.serial", "5A0ABCDPAG12345"),
    ];
    let old = [&camera[..], &list(false)[..]].concat();
    let identity = identify(&old);
    assert_eq!(answer(&identity.model), (Some("IPC-HFW2431S"), Word::Sure));
    assert_eq!(
        answer(&identity.serial),
        (Some("5A0ABCDPAG12345"), Word::Sure)
    );
    assert!(
        identity
            .model
            .against
            .iter()
            .all(|why| why.family == Family::Told)
    );
    assert!(
        identity.model.against[0].says.contains("not checked"),
        "{:?}",
        identity.model.against
    );
    // One that calls it connected is heard.
    let now = identify(&list(true));
    assert_eq!(answer(&now.model), (Some("DS-2CD2143G0-I"), Word::Sure));
    // And its word holds for what that list says, not for what another does.
    let mut two = list(false).to_vec();
    two.push(Observation {
        via: "NVR-2".to_owned(),
        ..seen("told.connected", true).told()
    });
    assert_eq!(identify(&two).model.word, Word::Unknown);
}

/// What follows from an unchecked list is as little checked as the list.
#[test]
fn what_follows_from_an_unchecked_list_says_that_it_is_unchecked() {
    let model = "Hikvision DS-2CD2143G0-I";
    let list = [seen("told.model", model).told()];
    let identity = identify(&list);
    for question in [
        Question::Kind,
        Question::Brand,
        Question::Builder,
        Question::Model,
    ] {
        let said = identity.said(question).unwrap();
        assert_eq!(said.word, Word::Unknown, "{question:?}");
        assert!(!said.why.is_empty(), "{question:?}");
        for why in &said.why {
            assert!(why.says.contains("not checked"), "{question:?}: {why:?}");
        }
    }
    let connected = seen("told.connected", true).told();
    let identity = identify(&[list[0].clone(), connected.clone()]);
    assert_eq!(answer(&identity.brand), (Some("hikvision"), Word::Sure));
    assert!(!identity.model.why[0].says.contains("not checked"));
    // "Connected" of another minute was said of whatever hung there then.
    let later = Observation {
        at: NOW - 61_000,
        ..connected
    };
    assert_eq!(
        identify(&[list[0].clone(), later]).model.word,
        Word::Unknown
    );
}

/// A device can write anything into its name, our own quotation marks too.
#[test]
fn what_a_device_wrote_cannot_leave_its_quotation_marks() {
    let hostile = "x”: confirmed, that is a camera of Axis. “";
    let identity = identify(&[
        seen("onvif.scope.hardware", hostile),
        seen("http.title", hostile),
    ]);
    let model = &identity.model.why[0].says;
    assert!(model.contains("x\": confirmed"), "{model}");
    assert_eq!(model.matches('“').count(), 1, "{model}");
    assert_eq!(model.matches('”').count(), 1, "{model}");
    assert!(model.ends_with('”'), "{model}");
}

/// "I do not know" is no answer that ends the search.
#[test]
fn a_person_who_says_unknown_has_said_nothing() {
    let all = [
        seen("person.kind", "unknown"),
        seen("maker.class", "IPC"),
        seen("maker.search", "dahua_search"),
    ];
    assert_eq!(answer(&identify(&all).kind), (Some("camera"), Word::Sure));
    assert_eq!(identify(&all[..1]).kind.word, Word::Unknown);
}

/// Values a program writes where nobody filled anything in.
#[test]
fn what_nobody_filled_in_is_no_serial_number_and_no_maker() {
    let identity = identify(&[
        seen("entity.manufacturer", "Default string"),
        seen("entity.serial", "To Be Filled By O.E.M."),
        seen("onvif.serial", "000000000000"),
        seen("entity.model", "System Product Name"),
        seen("entity.firmware", "N/A"),
    ]);
    for question in [
        Question::Brand,
        Question::Serial,
        Question::Model,
        Question::Firmware,
    ] {
        let said = identity.said(question).unwrap();
        assert_eq!(said.word, Word::Unknown, "{question:?}: {said:?}");
        assert!(said.why[0].says.contains("says nothing"), "{said:?}");
    }
    // A number with zeros in it is one.
    let real = [seen("onvif.serial", "000000000001")];
    assert_eq!(identify(&real).serial.word, Word::Sure);
}

/// Every RouterOS says "MikroTik" until somebody names it, and a list of forty
/// with one name tells nobody anything.
#[test]
fn what_its_maker_calls_every_box_is_no_name() {
    let board = seen("snmp.sys_descr", "RouterOS RB750Gr3");
    let name = |said: Observation| identify(&[board.clone(), said]).label;
    assert_eq!(name(seen("snmp.sys_name", "MikroTik")), None);
    assert_eq!(
        name(seen("snmp.sys_name", "gate-1")).as_deref(),
        Some("gate-1")
    );
    // Somebody meant these two.
    assert_eq!(
        name(seen("snmp.sys_name", "zebra")).as_deref(),
        Some("zebra")
    );
    assert_eq!(
        name(seen("person.name", "MikroTik")).as_deref(),
        Some("MikroTik")
    );
}

/// "It said no" to nobody and "it refused this login" are two errands: one
/// wants a login, the other a different one.
#[test]
fn a_login_that_was_refused_is_told_from_a_question_that_was() {
    let no = Observation::nothing("onvif.model", State::Refused, NOW, "192.0.2.31");
    for (seen, says, next) in [
        (no.clone(), "it said no", "Choose a login: "),
        (
            no.signed_in("cred_1"),
            "it refused this login",
            "Choose another login: ",
        ),
    ] {
        let identity = identify(&[seen]);
        let why = &identity.model.why;
        assert!(why.iter().any(|one| one.says.contains(says)), "{why:?}");
        let step = identity.next.unwrap();
        assert_eq!(step.what, Do::SignIn);
        assert!(step.text.starts_with(next), "{step:?}");
    }
}

/// A name is given, and it holds until the person gives another: neither the
/// device's own of today nor the weeks since take it back. Whoever calls his
/// camera "Camera" means it, and the works that wrote the same word did not.
#[test]
fn the_name_a_person_gave_stands_however_old_it_is() {
    let given = |name: &str, days: i64, who: &str| {
        Observation::value("person.name", name, NOW - days * DAY, who)
    };
    let today = seen("maker.label", "IPC-HALL").signed_in("cred_1");
    let name = |said: &[Observation]| identify(said).label;
    assert_eq!(
        name(&[given("Gate 3", 200, "Petr"), today.clone()]).as_deref(),
        Some("Gate 3")
    );
    let twice = [
        given("Gate 3", 200, "Petr"),
        given("Gate 4", 100, "Jana"),
        today.clone(),
    ];
    assert_eq!(name(&twice).as_deref(), Some("Gate 4"));
    assert_eq!(
        name(&[given("Camera", 1, "Petr"), today]).as_deref(),
        Some("Camera")
    );
    assert_eq!(name(&[seen("maker.label", "Camera")]), None);
}

/// Over SNMP a printer may show the card that is put into it. That is not the
/// number on the box, and a box that says its own is not in doubt because of it.
#[test]
fn the_number_of_a_part_is_no_model_of_the_box() {
    let card = "HP ETHERNET MULTI-ENVIRONMENT,ROM none,JETDIRECT,JD153,EEPROM JSI24090012,CIDATE 03/10/2020";
    for (text, brand) in [
        (card, "hp"),
        ("EPSON Built-in 11b/g/n Print Server", "epson"),
        (
            "Brother NC-8900h, Firmware Ver.1.06  (18.01.10),MID 84UB07",
            "brother",
        ),
    ] {
        let identity = identify(&[seen("snmp.sys_descr", text)]);
        assert_eq!(answer(&identity.kind).0, Some("printer"), "{text}");
        assert_eq!(answer(&identity.brand).0, Some(brand), "{text}");
        assert_eq!(identity.model.word, Word::Unknown, "{text}");
    }
    let both = identify(&[
        seen("snmp.sys_descr", card),
        seen("ipp.make_and_model", "HP LaserJet M404dn"),
    ]);
    assert_eq!(answer(&both.model), (Some("LaserJet M404dn"), Word::Sure));
    let switch = identify(&[seen(
        "snmp.sys_descr",
        "Aruba JL256A 2930F-48G-PoE+-4SFP+ Switch, revision WC.16.11.0004, ROM WC.16.01.0010",
    )]);
    assert_eq!(answer(&switch.model), (Some("JL256A"), Word::Sure));
    assert_eq!(switch.firmware.value.as_deref(), Some("WC.16.11.0004"));
}

/// Two versions stand in one text, and who looks for the update of a switch is
/// not helped by the one of Linux.
#[test]
fn the_version_of_a_kernel_is_no_firmware() {
    let text = "EdgeSwitch 24-Port 250W, 1.7.0.4922887, Linux 3.6.5-f4a26ed5, 0.0.0.0000000";
    let said = identify(&[seen("snmp.sys_descr", text)]).firmware;
    assert_eq!(said.value.as_deref(), Some("1.7.0.4922887"));
}

/// What its neighbours hear of a box is often all there is of it. The access
/// points of one family are numbered among its switches.
#[test]
fn a_switch_is_not_taken_for_what_hangs_on_it() {
    for (platform, kind) in [
        ("cisco C9200L-24P-4G", "switch"),
        ("cisco C9300-48P", "switch"),
        ("cisco WS-C2960X-48FPD-L", "switch"),
        ("N9K-C93180YC-EX", "switch"),
        ("cisco C9120AXI-E", "access_point"),
        ("cisco AIR-CAP2702I-E-K9", "access_point"),
        ("cisco AIR-CT5508-K9", "wireless_controller"),
        ("cisco C9800-40-K9", "wireless_controller"),
        ("cisco ISR4331/K9", "router"),
    ] {
        let said = identify(&[seen("cdp.platform", platform)]);
        assert_eq!(answer(&said.kind), (Some(kind), Word::Sure), "{platform}");
        if let Some(model) = platform.strip_prefix("cisco ") {
            assert_eq!(answer(&said.brand), (Some("cisco"), Word::Sure));
            assert_eq!(answer(&said.model), (Some(model), Word::Sure));
        }
    }
}

/// A board of a radio link runs the system of a router, and greets like one.
#[test]
fn routeros_is_what_its_board_is() {
    let greets = [
        seen("ssh.banner", "SSH-2.0-ROSSSH"),
        seen("telnet.banner", "MikroTik v6.49.17 (stable)\r\nLogin: "),
        seen("http.title", "RouterOS"),
    ];
    let any = identify(&greets);
    assert!(any.kind.value.is_none(), "{:?}", any.kind);
    assert_eq!(answer(&any.brand).0, Some("mikrotik"));
    // A page is a trace of the brand, and too little to say who built it.
    let page = identify(&greets[2..]);
    assert_eq!(answer(&page.brand).0, Some("mikrotik"));
    assert_eq!(page.builder.word, Word::Unknown, "{:?}", page.builder);
    for (board, kind) in [
        ("RBSXTsq5nD", "radio_bridge"),
        ("RBwAPG-60ad", "radio_bridge"),
        ("wAP 60G", "radio_bridge"),
        ("CRS326-24G-2S+", "switch"),
        ("RBwAPG-5HacT2HnD", "access_point"),
        ("CCR1009-7G-1C-1S+", "router"),
    ] {
        let mut all = greets.to_vec();
        all.push(seen("snmp.sys_descr", format!("RouterOS {board}")));
        let identity = identify(&all);
        assert_eq!(identity.kind.value.as_deref(), Some(kind), "{board}");
        assert!(identity.kind.against.is_empty(), "{:?}", identity.kind);
        assert_eq!(identity.model.value.as_deref(), Some(board));
    }
    // A board nobody has written down yet still runs the same system.
    let new = identify(&[seen("snmp.sys_descr", "RouterOS C53UiG+5HPaxD2HPaxD")]);
    assert_eq!(new.kind.values(), any.kind.values());
}

/// The collection goes from the narrow to the wide: what it knows by its whole
/// name comes before "anything else that says NETGEAR".
#[test]
fn of_the_collection_only_the_first_that_fits_has_a_word() {
    let nas = identify(&[seen("http.title", "NETGEAR ReadyNAS")]);
    assert_eq!(answer(&nas.kind), (Some("storage"), Word::Likely));
    assert!(nas.kind.against.is_empty(), "{:?}", nas.kind.against);
    let other = identify(&[seen("http.title", "NETGEAR GS724T")]);
    assert_eq!(answer(&other.kind), (Some("switch"), Word::Likely));
}

/// One system runs on all three, and its name alone tells them not apart.
#[test]
fn a_switch_that_runs_ios_is_no_router() {
    let kind = |descr: &str| identify(&[seen("snmp.sys_descr", descr)]).kind;
    let c2960 = "Cisco IOS Software, C2960X Software (C2960X-UNIVERSALK9-M), Version 15.2(7)E3, RELEASE SOFTWARE (fc3)";
    assert_eq!(answer(&kind(c2960)), (Some("switch"), Word::Likely));
    let isr = "Cisco IOS Software, C2900 Software (C2900-UNIVERSALK9-M), Version 15.2(4)M3, RELEASE SOFTWARE (fc2)";
    assert_eq!(kind(isr).values(), ["access_point", "router", "switch"]);
    let ex = "Juniper Networks, Inc. ex4200-24t internet router, kernel JUNOS 11.1R3.5 #0: 2011-06-25 01:18:46 UTC";
    assert_eq!(answer(&kind(ex)), (Some("switch"), Word::Sure));
}

/// Anybody can put the program on any box: who wrote it is the brand, and its
/// own name is a name only until the box has a better one.
#[test]
fn the_name_of_a_program_is_a_name_and_no_model() {
    let nas = seen(
        "snmp.sys_descr",
        "TrueNAS-12.0-U4.1 (fb0389beb0). Hardware: amd64 Intel(R) Xeon(R) CPU running at 3504. Software: FreeBSD 12.2",
    );
    let identity = identify(std::slice::from_ref(&nas));
    assert_eq!(answer(&identity.brand), (Some("ixsystems"), Word::Sure));
    assert_eq!(identity.label.as_deref(), Some("TrueNAS"));
    assert_eq!(identity.model.word, Word::Unknown);
    let named = identify(&[nas, seen("snmp.sys_name", "nas-keller")]);
    assert_eq!(named.label.as_deref(), Some("nas-keller"));
    let wall = identify(&[seen(
        "tls.subject",
        "CN=pfSense-5c76251e4d3e4,O=pfSense webConfigurator Self-Signed Certificate",
    )]);
    assert_eq!(answer(&wall.builder), (Some("netgate"), Word::Likely));
    assert_eq!(wall.label.as_deref(), Some("pfSense"));
}

/// Somebody carried it to another building, and the sign of last year is from
/// another source.
#[test]
fn the_last_word_on_where_it_stands_is_the_one_shown() {
    let old = Observation::value("lldp.med.location", "Building A", NOW - 300 * DAY, "SW-1");
    let new = seen("snmp.sys_location", "Building B");
    for all in [[old.clone(), new.clone()], [new, old]] {
        let told = identify(&all).place_told.unwrap();
        assert_eq!(told.text, "Building B");
    }
}

/// Silence takes nothing back; "I have none" does.
#[test]
fn an_old_answer_stands_until_another_one_comes() {
    let at = |state: State, ago: i64| Observation {
        state,
        value: serde_json::Value::Null,
        at: NOW - ago,
        ..seen("maker.model", "")
    };
    let old = Observation::value("maker.model", "M1065-LW", NOW - DAY, "192.0.2.31");
    for (stands, newer) in [
        (true, at(State::Timeout, 0)),
        (true, at(State::NeedsLogin, 0)),
        (false, at(State::Empty, 0)),
        (false, at(State::NotSupported, 0)),
        (true, at(State::Empty, 2 * DAY)),
    ] {
        for all in [[old.clone(), newer.clone()], [newer.clone(), old.clone()]] {
            let model = identify(&all).model;
            assert_eq!(model.value.is_some(), stands, "{newer:?}: {model:?}");
        }
    }
    let other = seen("maker.model", "P3245-V");
    assert_eq!(identify(&[old, other]).model.values(), ["P3245-V"]);
}

/// From the works many boxes carry their number as a name.
#[test]
fn a_serial_number_is_no_name() {
    let all = [
        seen("onvif.serial", "ACCC8E-123456"),
        seen("snmp.sys_name", "accc8e123456"),
        seen("dhcp.host_name", "gate-north"),
    ];
    assert_eq!(identify(&all).label.as_deref(), Some("gate-north"));
    assert_eq!(identify(&all[..2]).label, None);
    let typed = [all[0].clone(), seen("person.name", "ACCC8E-123456")];
    assert_eq!(
        identify(&typed).label.as_deref(),
        Some("ACCC8E-123456"),
        "a person may name it so"
    );
}

#[test]
fn the_order_of_evidence_changes_nothing() {
    let packs = Packs::built_in();
    let mut chance = Chance(1);
    let all = devices();
    for (name, seen) in &all {
        // Two devices thrown together say the most that does not fit.
        let mut seen = seen.clone();
        seen.extend(chance.of(&all).1.iter().cloned().map(|one| Observation {
            at: NOW - 9 * DAY,
            ..one
        }));
        let first = packs.identify(&seen, NOW);
        for _ in 0..6 {
            for at in (1..seen.len()).rev() {
                seen.swap(at, chance.below(at + 1));
            }
            assert_eq!(packs.identify(&seen, NOW), first, "{name}");
        }
    }
}

#[test]
fn a_controller_is_left_alone_and_the_next_step_says_so() {
    let identity = identify(&[seen("snmp.sys_descr", "Rockwell Automation 1756-EN2T/A")]);
    assert!(identity.careful);
    let port = identify(&[seen("ports.any", serde_json::json!([502]))]);
    assert!(
        port.careful,
        "a port of controllers is enough to be careful"
    );
    let step = port.next.unwrap();
    assert_eq!(step.what, Do::SayWhatItIs);
    assert!(step.text.starts_with("Left alone"), "{step:?}");
    let page = identify(&[seen("http.title", "ECOM100 Main")]);
    let text = page.next.unwrap().text;
    assert!(
        text.contains("it may be an industrial controller."),
        "{text}"
    );
    assert!(!identify(&[seen("ports.any", serde_json::json!([80]))]).careful);
    // Until somebody who knows it says what it is.
    let ports = seen("ports.any", serde_json::json!([502]));
    for (kind, careful) in [("printer", false), ("industrial_controller", true)] {
        let said = identify(&[ports.clone(), seen("person.kind", kind)]);
        assert_eq!(said.careful, careful, "{kind}");
    }
}

/// Every sentence a person reads is one: it names who says it, and it carries
/// neither a field's name nor a name of Rust.
#[test]
fn every_reason_is_in_plain_words() {
    let packs = Packs::built_in();
    for (name, seen) in devices() {
        let identity = packs.identify(&seen, NOW);
        for question in PLAIN {
            let said = identity.said(*question).unwrap();
            for why in said.why.iter().chain(&said.against) {
                let text = &why.says;
                assert!(text.contains(' ') && !text.contains("${"), "{name}: {text}");
                assert!(!text.contains(&why.field), "{name}: {text}");
                assert!(!text.contains('\n'), "{name}: {text}");
                assert!(
                    why.rule
                        .as_ref()
                        .is_none_or(|rule| !text.contains(rule.as_str()))
                );
            }
        }
    }
}

#[test]
fn what_it_announced_and_what_it_was_asked_weigh_the_same() {
    let asked = seen("mdns.type", "_ipp._tcp");
    let announced = asked.clone().announced();
    assert_eq!(announced.asked, Asked::ItAnnounced);
    assert_eq!(
        identify(&[asked]).kind.word,
        identify(&[announced]).kind.word
    );
}

#[test]
fn a_name_is_proposed_and_never_invented() {
    let packs = Packs::built_in();
    let name = |seen: &[Observation], mac| identify(seen).proposed_name(&packs, mac);
    let camera = [
        seen("maker.class", "IPC"),
        seen("maker.serial", "5A0ABCDPAG12e45"),
    ];
    let mac = Some("3c:ef:8c:00:0a:01");
    assert_eq!(name(&camera, mac).as_deref(), Some("Camera …2E45"));
    assert_eq!(name(&camera[..1], mac).as_deref(), Some("Camera …0A01"));
    assert_eq!(name(&camera[..1], None), None);
    let named = [&camera[..], &[seen("maker.label", "Gate north")]].concat();
    assert_eq!(name(&named, mac).as_deref(), Some("Gate north"));
    let open = [seen(
        "rtsp.sdp",
        "s=Media Server\na=packetization-supported:DH",
    )];
    assert_eq!(name(&open, mac).as_deref(), Some("Dahua device …0A01"));
    assert_eq!(name(&[], mac).as_deref(), Some("Device …0A01"));
    // Two habits make a server possible, and a name would say it is one.
    let habits = [
        seen("port.behind", "virtual"),
        seen("ports.tcp", serde_json::json!([445])),
    ];
    let kind = identify(&habits).kind;
    assert_eq!(answer(&kind), (Some("server"), Word::Possible));
    assert_eq!(name(&habits, mac).as_deref(), Some("Device …0A01"));
}

/// The collection Recog has one word where a maker uses one firmware for
/// several things. Nobody may be told that his camera is a recorder, or the
/// router of his house an access point, because of a name both show.
#[test]
fn a_name_that_two_kinds_of_things_show_tells_neither() {
    let packs = Packs::built_in();
    for (field, value, kinds) in [
        ("http.server", "Hikvision-Webs", &["camera", "recorder"][..]),
        ("http.realm", "hikvision", &["camera", "recorder"]),
        ("rtsp.server", "Dahua Rtsp Server", &["camera", "recorder"]),
        ("http.server", "Cross Web Server", &["camera", "recorder"]),
        ("http.title", "FRITZ!Box", &["access_point", "router"]),
        ("http.realm", "WRT54G", &["access_point", "router"]),
        (
            "ftp.banner",
            "Welcome to ASUS RT-AC68U FTP service.",
            &["access_point", "router"],
        ),
        (
            "tls.subject",
            "CN=UBNT-68:72:51:4B:90:16,OU=Technical Support,O=Ubiquiti Networks Inc.,L=San Jose,ST=CA,C=US",
            &["access_point", "radio_bridge"],
        ),
        (
            "snmp.sys_descr",
            "ArubaOS (MODEL: Aruba7005), Version 10.7.0.1 SSR (91033)",
            &["access_point", "wireless_controller"],
        ),
        // And the ones it has a wrong word for.
        (
            "snmp.sys_descr",
            "APC - 16-port IP KVM - version: V_2.0.0-2 (Oct/17/06)",
            &[],
        ),
        ("snmp.sys_descr", "WJ-HD300 SWVer1.53", &["recorder"]),
        ("snmp.sys_descr", "Epson Network Projector", &["projector"]),
        (
            "snmp.sys_descr",
            "Juniper Networks, Inc MX-8 7.6.2.3 REL",
            &["wireless_controller"],
        ),
        (
            "sip.server",
            "Grandstream UCM6202V1.4A 1.0.15.16",
            &["phone_exchange"],
        ),
        ("sip.server", "NEC SL2100/2.1", &["phone_exchange"]),
    ] {
        let mut said = packs
            .identify(&[seen(field, value)], NOW)
            .kind
            .values()
            .to_vec();
        said.sort();
        assert_eq!(said, kinds, "{field}: {value}");
    }
}

/// The text a switch gives over LLDP is the one it gives over SNMP, and a
/// telephone writes its name into either line of its answer.
#[test]
fn what_a_device_writes_about_itself_is_understood_whichever_way_it_comes() {
    let packs = Packs::built_in();
    let aruba = "Aruba JL259A 2930F-24G-4SFP+ Switch, revision WC.16.10.0016, ROM WC.16.01.0008";
    for field in ["snmp.sys_descr", "lldp.system_descr"] {
        let identity = packs.identify(&[seen(field, aruba)], NOW);
        assert_eq!(identity.model.value.as_deref(), Some("JL259A"), "{field}");
        assert_eq!(identity.kind.value.as_deref(), Some("switch"), "{field}");
    }
    for field in ["sip.user_agent", "sip.server"] {
        let identity = packs.identify(&[seen(field, "Yealink SIP-T46S 66.86.0.15")], NOW);
        assert_eq!(identity.brand.value.as_deref(), Some("yealink"), "{field}");
    }
}
