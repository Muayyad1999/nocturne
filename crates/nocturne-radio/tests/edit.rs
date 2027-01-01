//! A link as a person names, tunes and deletes it.

mod common;

use common::{A, B, C, D, Net, change, crash_copy, master, peer, slave, with};
use nocturne_app::AppError;
use nocturne_app::util::now_ms;
use pretty_assertions::assert_eq;
use serde_json::{Value, json};

fn sentences(list: &Value) -> Vec<&str> {
    let list = list.as_array().expect("a list of sentences");
    list.iter()
        .map(|it| it.as_str().expect("a sentence"))
        .collect()
}

fn at(device: &str, interface: &str) -> Value {
    json!({"device_id": device, "interface": interface})
}

/// Addresses beside those of the two radios of a link.
const GUESTS: &str = "4C:5E:0C:00:01:01";
const TWINS: &str = "4C:5E:0C:00:01:02";

// -------------------------------------------------------------- making a link

#[tokio::test(start_paused = true)]
async fn a_link_made_by_hand_is_checked_against_the_reads_and_never_rewritten() {
    let net = Net::start().await;
    let tower = net.device("TOWER-A").await;
    let house = net.device("HOUSE-7").await;
    let mut heard = net.listen();
    // Nothing of either has been read, which is what naming it is for.
    let saved = net
        .call(
            "radio.link.save",
            json!({"ends": [at(&tower, "wlan1"), at("house-7", "wlan1")]}),
        )
        .await;
    assert_eq!(saved["name"], "TOWER-A – HOUSE-7");
    assert_eq!(
        saved["ends"][1]["device_id"],
        json!(house),
        "found by its name"
    );
    assert_eq!(
        saved["ends"][0]["mac"],
        json!(null),
        "and its address is not known yet"
    );
    assert_eq!(
        (&saved["pairing"]["source"], &saved["pairing"]["confidence"]),
        (&json!("manual"), &json!("manual"))
    );
    assert_eq!(
        sentences(&saved["pairing"]["evidence"]),
        ["a person named the two ends"]
    );
    assert_eq!(
        heard.of("radio.link.changed"),
        [json!({"id": saved["id"], "change": "created"})]
    );
    let audited = net.audited("radio.link.save").await;
    assert_eq!(audited.len(), 1);
    assert_eq!(
        audited[0]["message"],
        "Created radio link `TOWER-A – HOUSE-7`"
    );
    assert_eq!(audited[0]["device_id"], json!(tower));
    assert_eq!(
        net.audited("radio.link.pair").await,
        Vec::<Value>::new(),
        "nobody but the person paired them"
    );

    // The reads bear it out: the addresses are filled in.
    net.read(&tower, &[master("wlan1", A)], &[peer("wlan1", B, "house")])
        .await;
    net.read_radios(&house, &[slave("wlan1", B, A)]).await;
    let link = net.link().await;
    assert_eq!(link["ends"][0]["mac"], json!(A.to_lowercase()));
    assert_eq!(link["state"], "observing");
    assert_eq!(net.links().await[0]["one_sided"], false);
    assert_eq!(
        link["pairing"]["confidence"], "manual",
        "a person said so all the same"
    );

    // They stop doing so: it says so, and stays what the person made it.
    for _ in 0..4 {
        net.read(&tower, &[master("wlan1", A)], &[peer("wlan1", C, "barn")])
            .await;
    }
    let held = net.link().await;
    assert_eq!(held["id"], saved["id"]);
    assert_eq!(held["state"], "held");
    assert_eq!(held["ends"], link["ends"]);

    // Nor does it go after a radio whose interface has another name now, as
    // a link that was made by itself does.
    net.read(
        &tower,
        &[master("to-house-7", A)],
        &[peer("to-house-7", B, "house")],
    )
    .await;
    let held = net.link().await;
    assert_eq!(held["ends"][0]["interface"], "wlan1");
    assert_eq!(
        sentences(&held["held_by"]),
        ["wlan1 is not among the radios TOWER-A reports"]
    );
}

#[tokio::test(start_paused = true)]
async fn a_link_with_ends_in_two_worlds_is_refused() {
    let net = Net::start().await;
    let real = net.device("TOWER-A").await;
    let lab = net.lab_device("R1", "lab-1").await;
    let other_lab = net.lab_device("R2", "lab-2").await;
    for (ends, why) in [
        (
            [&real, &lab],
            "TOWER-A is a device of the network and R1 is a device of a lab: the two radios of a \
             link are in one world",
        ),
        (
            [&lab, &real],
            "R1 is a device of a lab and TOWER-A is a device of the network: the two radios of a \
             link are in one world",
        ),
        (
            [&lab, &other_lab],
            "R1 and R2 are in two different labs: the two radios of a link are in one world",
        ),
    ] {
        let ends = json!([at(ends[0], "wlan1"), at(ends[1], "wlan1")]);
        let refused = net.refused("radio.link.save", json!({"ends": ends})).await;
        assert_eq!((refused.code, refused.message.as_str()), ("invalid", why));
    }
    assert_eq!(net.links().await, Vec::<Value>::new());
    assert_eq!(net.audited("radio.link.save").await, Vec::<Value>::new());
}

#[tokio::test(start_paused = true)]
async fn a_bare_address_is_in_the_world_of_the_other_end() {
    let net = Net::start().await;
    // The real network has a radio with this address, and the lab has not.
    let real = net.device("HOUSE-7").await;
    net.read_radios(&real, &[slave("wlan1", B, A)]).await;
    let lab = net.lab_device("R1", "lab-1").await;
    let saved = net
        .call(
            "radio.link.save",
            json!({"ends": [at(&lab, "wlan1"), {"mac": B, "seen_as": "far away"}]}),
        )
        .await;
    assert_eq!(saved["name"], "R1 – far away");
    assert_eq!(saved["ends"][1]["device_id"], json!(null));
    assert_eq!(saved["ends"][1]["manageable"], "not_in_inventory");
    assert_eq!(net.links().await[0]["lab"], true);

    // In the real network the same address is that device's radio.
    let tower = net.device("TOWER-A").await;
    let saved = net
        .call(
            "radio.link.save",
            json!({"ends": [at(&tower, "wlan1"), {"mac": B, "seen_as": "far away"}]}),
        )
        .await;
    assert_eq!(saved["ends"][1]["device_id"], json!(real));
    assert_eq!(saved["ends"][1]["interface"], "wlan1");
    assert_eq!(saved["name"], "TOWER-A – HOUSE-7");
}

#[tokio::test(start_paused = true)]
async fn an_address_a_person_names_is_looked_for_on_every_interface() {
    let net = Net::start().await;
    let tower = net.device("TOWER-A").await;
    // A type of device that reads no radios, and nothing has asked for its
    // interfaces so far.
    let of_a_type = json!({"address": "cpe.example.net", "profile": "cisco_ios"});
    let house = net.add("HOUSE-7", of_a_type).await;
    net.read_interfaces(&house, &[json!({"name": "radio1", "mac": B})])
        .await;
    let ends = json!([at(&tower, "wlan1"), {"mac": B}]);
    let saved = net.call("radio.link.save", json!({"ends": ends})).await;
    let far = &saved["ends"][1];
    assert_eq!(
        (&far["device_id"], &far["interface"], &far["manageable"]),
        (&json!(house), &json!("radio1"), &json!("read_only"))
    );
    assert_eq!(saved["name"], "TOWER-A – HOUSE-7");
}

#[tokio::test(start_paused = true)]
async fn the_name_a_person_gives_a_bare_address_is_theirs() {
    let net = Net::start().await;
    let tower = net.device("TOWER-A").await;
    let ends = json!([at(&tower, "wlan1"), {"mac": B, "seen_as": "Farm house"}]);
    net.call("radio.link.save", json!({"ends": ends})).await;
    net.read(
        &tower,
        &[master("wlan1", A)],
        &[peer("wlan1", B, "MikroTik")],
    )
    .await;
    assert_eq!(net.link().await["name"], "TOWER-A – Farm house");
}

#[tokio::test(start_paused = true)]
async fn what_could_only_be_a_slip_is_refused_with_what_to_do() {
    let net = Net::start().await;
    let tower = net.device("TOWER-A").await;
    let house = net.device("HOUSE-7").await;
    let empty = net.device("SWITCH").await;
    let unread = net.device("UNREAD").await;
    net.read(&tower, &[master("wlan1", A), master("wlan2", C)], &[])
        .await;
    let guests = with(master("guests", GUESTS), json!({"virtual_of": "wlan1"}));
    net.read_radios(&house, &[slave("wlan1", B, A), guests])
        .await;
    net.read_radios(&empty, &[]).await;
    for twin in ["TWIN 1", "TWIN 2"] {
        let twin = net.device(twin).await;
        net.read_radios(&twin, &[slave("wlan1", TWINS, A)]).await;
    }
    let far = json!({"mac": D, "seen_as": "far"});
    let one = at(&tower, "wlan1");
    for (ends, code, why) in [
        (
            json!([one, at("nobody", "wlan1")]),
            "not_found",
            "device `nobody` was not found",
        ),
        (
            json!([one, {}]),
            "invalid",
            "an end is a device of the inventory with its radio interface",
        ),
        (
            json!([far, {"mac": B}]),
            "invalid",
            "name at least one end by its device and radio interface",
        ),
        (
            json!([one, {"mac": "4C:5E"}]),
            "invalid",
            "`4C:5E` is not the address (MAC) of a radio",
        ),
        (
            json!([one, {"mac": "00:00:00:00:00:00"}]),
            "invalid",
            "is not the address (MAC) of a radio",
        ),
        (
            json!([one, {"mac": D, "interface": "wlan1"}]),
            "invalid",
            "say which device `wlan1` is on",
        ),
        (
            json!([at(&tower, "wlan9"), far]),
            "invalid",
            "TOWER-A has no radio `wlan9`: it has wlan1, wlan2",
        ),
        (
            json!([{"device_id": tower}, far]),
            "invalid",
            "name the radio interface of TOWER-A: it has wlan1, wlan2",
        ),
        (
            json!([at(&empty, "wlan1"), far]),
            "invalid",
            "SWITCH had no radio when it was last read",
        ),
        (
            json!([{"device_id": empty}, far]),
            "invalid",
            "SWITCH had no radio when it was last read",
        ),
        (
            json!([{"device_id": unread}, far]),
            "invalid",
            "name the radio interface of UNREAD: its radios have not been read",
        ),
        (
            json!([one, {"mac": TWINS}]),
            "invalid",
            "is on several devices (TWIN ",
        ),
        (
            json!([with(at(&unread, "wlan1"), json!({"mac": D})), far]),
            "invalid",
            "both ends have the address 4c:5e:0c:00:00:0d: a link is between two radios",
        ),
        (
            json!([one, at(&tower, "wlan2")]),
            "invalid",
            "both ends are on TOWER-A: a link is between two devices",
        ),
        (
            json!([with(one.clone(), json!({"mac": C})), far]),
            "invalid",
            "TOWER-A wlan1 has the address",
        ),
        (
            json!([one, {"mac": A}]),
            "invalid",
            "both ends are on TOWER-A",
        ),
        (
            json!([at(&house, "wlan1"), one]),
            "invalid",
            "HOUSE-7 wlan1 is the slave and TOWER-A wlan1 the master: name the master first",
        ),
    ] {
        let refused = net.refused("radio.link.save", json!({"ends": ends})).await;
        assert_eq!(refused.code, code, "{ends}: {refused:?}");
        assert!(refused.message.contains(why), "{ends}: {}", refused.message);
    }
    for (params, why) in [
        (json!({}), "a new link needs its two ends, the master first"),
        (json!({"ends": [one]}), ""),
        (json!({"ends": [one, far], "colour": "red"}), "colour"),
        // Taken for a radio that was not named, it would be the one there is.
        (
            json!({"ends": [one, {"device_id": house, "interfce": "wlan2"}]}),
            "interfce",
        ),
        (json!({"ends": [one, {"mac": D, "name": "far"}]}), "seen_as"),
        (
            json!({"ends": [one, far], "name": "a\nb"}),
            "the name has to be one line of text",
        ),
        (
            json!({"ends": [one, far], "name": "x".repeat(121)}),
            "the name is longer than 120 characters",
        ),
        (
            json!({"ends": [one, far], "policy": {"commited_up_bps": 5}}),
            "commited_up_bps",
        ),
        (
            json!({"ends": [one, far], "policy": {"committed_up_bps": 0}}),
            "leave it empty",
        ),
        (
            json!({"ends": [one, far], "policy": {"exclude_mhz": [[5500, 5400]]}}),
            "5500 to 5400 does not",
        ),
    ] {
        let refused = net.refused("radio.link.save", params.clone()).await;
        assert_eq!(refused.code, "invalid", "{params}: {refused:?}");
        assert!(
            refused.message.contains(why),
            "{params}: {}",
            refused.message
        );
    }
    assert_eq!(
        net.links().await,
        Vec::<Value>::new(),
        "nothing of it was kept"
    );

    // Where there is only one radio it can be, it need not be named (an
    // access point on top of it is not another one), and an interface may be
    // written as its short or its long name.
    let saved = net
        .call(
            "radio.link.save",
            json!({"ends": [at(&tower, "WLAN1"), {"device_id": house}]}),
        )
        .await;
    assert_eq!(saved["ends"][0]["interface"], "wlan1");
    assert_eq!(saved["ends"][1]["interface"], "wlan1");
}

#[tokio::test(start_paused = true)]
async fn a_radio_whose_row_was_not_understood_can_be_named_all_the_same() {
    let net = Net::start().await;
    let tower = net.device("TOWER-A").await;
    // Its second radio came in a form that says less than a radio is.
    let radios = [master("wlan1", A), json!({"interface": "wlan2"})];
    net.read_radios(&tower, &radios).await;
    let house = json!({"mac": B, "seen_as": "house"});
    // Nor is the one that was understood taken for the only one there is.
    let ends = json!([{"device_id": tower}, house]);
    let refused = net.refused("radio.link.save", json!({"ends": ends})).await;
    assert_eq!(
        refused.message,
        "name the radio interface of TOWER-A: it has wlan1, 1 that could not be understood"
    );
    let ends = json!([at(&tower, "wlan2"), house]);
    let saved = net.call("radio.link.save", json!({"ends": ends})).await;
    assert_eq!(saved["ends"][0]["interface"], "wlan2");
    assert_eq!(saved["held_by"], json!([]), "it is not said to be gone");

    // A device of which nothing but that was read is not one without a radio.
    let other = net.device("TOWER-B").await;
    net.read_radios(&other, &[json!({"interface": "wlan1"})])
        .await;
    let ends = json!([at(&other, "wlan1"), {"mac": C}]);
    let saved = net.call("radio.link.save", json!({"ends": ends})).await;
    assert_eq!(
        (&saved["ends"][0]["manageable"], &saved["control"]),
        (&json!("yes"), &json!("master_only"))
    );
}

#[tokio::test(start_paused = true)]
async fn a_radio_that_was_named_before_it_was_read_is_found_however_it_was_written() {
    let net = Net::start().await;
    let tower = net.device("TOWER-A").await;
    let ends = json!([at(&tower, "WLAN 1"), {"mac": B, "seen_as": "house"}]);
    let saved = net.call("radio.link.save", json!({"ends": ends})).await;
    assert_eq!(
        saved["ends"][0]["interface"], "WLAN 1",
        "there is nothing to look it up in"
    );
    let station = [peer("wlan1", B, "house")];
    net.read(&tower, &[master("wlan1", A)], &station).await;
    let link = net.link().await;
    assert_eq!(
        (&link["ends"][0]["interface"], &link["ends"][0]["mac"]),
        (&json!("wlan1"), &json!(A.to_lowercase()))
    );
    assert_eq!(
        (&link["state"], &link["pairing"]["source"]),
        (&json!("observing"), &json!("manual"))
    );
    assert_eq!(net.list().await["unpaired"], json!([]));

    // Named by several links, it is a radio of the one that has it as the
    // device writes it, and of no other.
    let net = Net::start().await;
    let tower = net.device("TOWER-A").await;
    for (interface, far) in [("WLAN1", C), ("wlan1", B), ("Wlan1", D)] {
        let ends = json!([at(&tower, interface), {"mac": far}]);
        net.call("radio.link.save", json!({"ends": ends})).await;
    }
    net.read(&tower, &[master("wlan1", A)], &station).await;
    let mut said: Vec<String> = net
        .links()
        .await
        .iter()
        .map(|row| format!("{} {}", row["master"]["interface"], row["held_by"]))
        .collect();
    said.sort();
    assert_eq!(
        said,
        [
            r#""WLAN1" ["WLAN1 is not among the radios TOWER-A reports"]"#,
            r#""Wlan1" ["Wlan1 is not among the radios TOWER-A reports"]"#,
            r#""wlan1" []"#,
        ]
    );
}

#[tokio::test(start_paused = true)]
async fn a_radio_is_an_end_of_one_link() {
    let net = Net::start().await;
    let pair = net.pair("TOWER-A", "HOUSE-7").await;
    let barn = net.device("BARN").await;
    let refused = net
        .refused(
            "radio.link.save",
            json!({"ends": [at(&pair.master, "wlan1"), at(&barn, "wlan1")]}),
        )
        .await;
    assert_eq!(refused.code, "conflict");
    assert_eq!(
        refused.message,
        "TOWER-A wlan1 is an end of the link TOWER-A – HOUSE-7: delete that one first"
    );
    // By its address as well.
    let refused = net
        .refused(
            "radio.link.save",
            json!({"ends": [at(&barn, "wlan1"), {"mac": B}]}),
        )
        .await;
    assert_eq!(refused.code, "conflict");
}

// -------------------------------------------------------------- tuning a link

#[tokio::test(start_paused = true)]
async fn what_several_people_do_at_once_is_done_one_after_the_other() {
    let net = Net::start().await;
    let tower = net.device("TOWER-A").await;
    let at_once = async |asked: Vec<Value>| {
        let asked = asked.into_iter().map(|params| {
            let app = net.app.clone();
            tokio::spawn(async move { app.rpc("radio.link.save", params).await })
        });
        let mut refused = Vec::new();
        for answer in asked.collect::<Vec<_>>() {
            let answer = answer.await.expect("it ends");
            refused.push(answer.err().map(|err| err.code));
        }
        refused
    };
    // One radio, and everybody has another far end for it.
    let mut named = Vec::new();
    for number in 1..=4 {
        let house = net.device(&format!("HOUSE-{number}")).await;
        named.push(json!({"ends": [at(&tower, "wlan1"), at(&house, "wlan1")]}));
    }
    let conflict = Some("conflict");
    assert_eq!(at_once(named).await, [None, conflict, conflict, conflict]);
    assert_eq!(net.links().await.len(), 1);

    // One link, and nobody undoes what another one sets.
    let id = net.link().await["id"].clone();
    let edits = vec![
        json!({"id": id, "name": "to the houses"}),
        json!({"id": id, "sync_group": "hill"}),
        json!({"id": id, "policy": {"evaluate": false}}),
    ];
    assert_eq!(at_once(edits).await, [None, None, None]);
    let link = net.link().await;
    assert_eq!(
        (
            &link["name"],
            &link["sync_group"],
            &link["policy"]["evaluate"]
        ),
        (&json!("to the houses"), &json!("hill"), &json!(false))
    );
}

#[tokio::test(start_paused = true)]
async fn what_is_not_given_stays_as_it_is_and_null_takes_it_away() {
    let net = Net::start().await;
    let pair = net.pair("TOWER-A", "HOUSE-7").await;
    let made = net.link().await;
    let id = &made["id"];
    let save = async |params: Value| {
        let params = with(params, json!({"id": id}));
        net.call("radio.link.save", params).await
    };
    let policy = json!({"committed_down_bps": 80_000_000, "exclude_mhz": [[5250, 5330]]});
    let mut heard = net.listen();
    let saved =
        save(json!({"name": " North  hill ", "sync_group": "mast", "policy": policy})).await;
    assert_eq!(
        heard.of("radio.link.changed"),
        [json!({"id": id, "change": "updated"})]
    );
    assert_eq!(saved["name"], "North  hill");
    assert_eq!(saved["sync_group"], "mast");
    let whole = json!({"committed_down_bps": 80_000_000, "committed_up_bps": null,
                       "exclude_mhz": [[5250, 5330]], "evaluate": true});
    assert_eq!(saved["policy"], whole);
    assert_eq!(
        saved["pairing"], made["pairing"],
        "nobody named its ends again"
    );
    assert_eq!(saved["created_at"], made["created_at"]);
    assert!(saved["updated_at"].as_i64() > made["updated_at"].as_i64());

    let saved = save(json!({"policy": {"committed_up_bps": 20_000_000}})).await;
    assert_eq!(
        saved["policy"],
        with(whole, json!({"committed_up_bps": 20_000_000})),
        "one key does not reset the others"
    );
    assert_eq!(
        (&saved["name"], &saved["sync_group"]),
        (&json!("North  hill"), &json!("mast"))
    );

    let saved = save(json!({"name": null, "sync_group": "",
        "policy": {"committed_down_bps": null, "exclude_mhz": [], "evaluate": false}}))
    .await;
    assert_eq!(
        saved["name"], "TOWER-A – HOUSE-7",
        "it goes by its ends again"
    );
    assert_eq!(saved["sync_group"], json!(null));
    assert_eq!(
        saved["policy"],
        json!({"committed_down_bps": null, "committed_up_bps": 20_000_000, "exclude_mhz": [],
               "evaluate": false})
    );
    // The reads go on, and none of it is lost.
    let mut heard = net.listen();
    net.reads_of(&pair, 2, 5180).await;
    assert_eq!(net.link().await, saved);
    assert_eq!(
        heard.of("radio.link.changed"),
        Vec::<Value>::new(),
        "nor is anything new"
    );
    assert_eq!(net.audited("radio.link.save").await.len(), 3);
    for none in [json!([]), json!(null)] {
        for given in [json!([[5250, 5330]]), none] {
            let kept = if given.is_null() {
                json!([])
            } else {
                given.clone()
            };
            let saved = save(json!({"policy": {"exclude_mhz": given}})).await;
            assert_eq!(saved["policy"]["exclude_mhz"], kept);
        }
    }
    let refused = net
        .refused("radio.link.save", json!({"id": "nowhere", "name": "x"}))
        .await;
    assert_eq!(refused.code, "not_found");
}

#[tokio::test(start_paused = true)]
async fn naming_other_ends_makes_it_a_persons_link_and_keeps_its_past() {
    let net = Net::start().await;
    let pair = net.pair("TOWER-A", "HOUSE-7").await;
    let made = net.link().await;
    let past = net.history(&made).await;
    assert_eq!(past.len(), 1);

    // The same two radios named again: still what the reads made it.
    let same = json!([at(&pair.master, "wlan1"), at(&pair.slave, "wlan1")]);
    let saved = net
        .call("radio.link.save", json!({"id": made["id"], "ends": same}))
        .await;
    assert_eq!(saved["pairing"], made["pairing"]);

    // The radio at the house was exchanged for one that is not known yet.
    let ends = json!([at(&pair.master, "wlan1"), {"mac": C, "seen_as": "new house"}]);
    let saved = net
        .call("radio.link.save", json!({"id": made["id"], "ends": ends}))
        .await;
    assert_eq!(saved["id"], made["id"]);
    assert_eq!(saved["pairing"]["source"], "manual");
    assert_eq!(saved["ends"][1]["seen_as"], "new house");
    assert!(saved["pairing"]["at"].as_i64() > made["pairing"]["at"].as_i64());
    assert_eq!(
        saved["held_by"],
        json!([
            "HOUSE-7 wlan1 is registered on TOWER-A wlan1 in place of new house (4c:5e:0c:00:00:0c)"
        ]),
        "the last read still has the old one"
    );
    // Its master was read before all of this, and the link is between these
    // two since now.
    let history = net.history(&made).await;
    assert_eq!(history[1..], past[..], "what it was on is still known");
    assert_eq!(history[0]["at"], saved["pairing"]["at"]);
    assert_eq!(history[0]["from_mhz"], json!(null), "and no move");
    assert_eq!(net.links().await[0]["last_move"], history[0]);
    let audited = net.audited("radio.link.save").await;
    assert_eq!(
        (
            &audited[0]["body"]["ends_changed"],
            &audited[1]["body"]["ends_changed"]
        ),
        (&json!(false), &json!(true))
    );
}

#[tokio::test(start_paused = true)]
async fn what_was_seen_of_two_radios_is_not_said_of_two_others_in_their_place() {
    let net = Net::start().await;
    let pair = net.pair("TOWER-A", "HOUSE-7").await;
    let two = [peer("wlan1", B, "HOUSE"), peer("wlan1", C, "barn")];
    net.read_peers(&pair.master, &two).await;
    net.reads_of(&pair, 1, 5180).await;
    let made = net.link().await;
    assert!(made["pairing"]["seen_many_at"].is_i64(), "{made:#}");
    assert_eq!(net.links().await[0]["one_sided"], false);

    // The link is between two other radios from now on.
    let hill = net.device("TOWER-B").await;
    let tuned = json!({"frequency_mhz": 5745, "configured_frequency": "5745"});
    net.read_radios(&hill, &[with(master("wlan1", C), tuned)])
        .await;
    let mut heard = net.listen();
    let ends = json!([at(&hill, "wlan1"), {"mac": D, "seen_as": "mill"}]);
    let saved = net
        .call("radio.link.save", json!({"id": made["id"], "ends": ends}))
        .await;
    assert_eq!(saved["name"], "TOWER-B – mill");
    assert_eq!(saved["pairing"]["seen_many_at"], json!(null));
    let links = net.links().await;
    let row = links.iter().find(|row| row["id"] == made["id"]);
    let row = row.expect("the link");
    assert_eq!(row["one_sided"], true, "the mill has not been read");
    let first = &net.history(&made).await[0];
    assert_eq!(
        (&first["from_mhz"], &first["to_mhz"], &first["note"]),
        (
            &json!(null),
            &json!(5745),
            &json!("the first read that shows this link's channel")
        )
    );
    assert_eq!(heard.of("radio.moved"), Vec::<Value>::new());
}

#[tokio::test(start_paused = true)]
async fn a_person_can_say_where_the_same_radio_is_and_what_it_is_called() {
    let net = Net::start().await;
    let tower = net.device("TOWER-A").await;
    let registered = [peer("wlan1", B, "MikroTik")];
    for _ in 0..3 {
        net.read(&tower, &[master("wlan1", A)], &registered).await;
    }
    let made = net.link().await;
    assert_eq!(made["name"], "TOWER-A – MikroTik");
    let save = async |far: Value| {
        let ends = json!([at(&tower, "wlan1"), far]);
        let saved = net
            .call("radio.link.save", json!({"id": made["id"], "ends": ends}))
            .await;
        for kept in ["source", "confidence", "at"] {
            let (is, was) = (&saved["pairing"][kept], &made["pairing"][kept]);
            assert_eq!(is, was, "{kept}: these are the same two radios");
        }
        saved
    };

    // What to call an address, and to go by the radio's own name again.
    save(json!({"mac": B, "seen_as": "Farm house"})).await;
    net.read_peers(&tower, &registered).await;
    assert_eq!(net.link().await["name"], "TOWER-A – Farm house");
    let saved = save(json!({"mac": B})).await;
    assert_eq!(saved["name"], "TOWER-A – MikroTik");

    // The device it is on, which nothing has read yet.
    let house = net.device("HOUSE-7").await;
    let on_house = with(at(&house, "wlan1"), json!({"mac": B}));
    let saved = save(on_house).await;
    assert_eq!(saved["name"], "TOWER-A – HOUSE-7");
    assert_eq!(saved["control"], "both");
    assert_eq!(
        (
            &saved["ends"][1]["device_id"],
            &saved["ends"][1]["interface"]
        ),
        (&json!(house), &json!("wlan1"))
    );
    // What is not said again stays known: nothing else has its address.
    let saved = save(at(&house, "wlan1")).await;
    assert_eq!(saved["ends"][1]["mac"], json!(B.to_lowercase()));

    // And that it is on none any more, which ends the hold.
    net.call("devices.delete", json!({"ids": [house]})).await;
    assert_eq!(net.link().await["state"], "held");
    let saved = save(json!({"mac": B})).await;
    assert_eq!(saved["state"], "observing", "{saved:#}");
    assert_eq!(saved["ends"][1]["manageable"], "not_in_inventory");
    assert_eq!(saved["ends"][1]["interface"], json!(null));
    assert_eq!(saved["name"], "TOWER-A – MikroTik");
}

#[tokio::test(start_paused = true)]
async fn what_could_not_be_stored_has_not_happened() {
    let net = Net::start().await;
    net.pair("TOWER-A", "HOUSE-7").await;
    let other = net.device("TOWER-B").await;
    net.read(&other, &[master("wlan1", C)], &[peer("wlan1", D, "barn")])
        .await;
    let before = net.list().await;
    let database = |statement: &str| {
        let done = net.app.store().with(|conn| conn.execute_batch(statement));
        done.expect(statement);
    };
    database(
        "CREATE TRIGGER full BEFORE INSERT ON docs WHEN NEW.collection = 'radio.links'
         BEGIN SELECT RAISE(ABORT, 'the disk is full'); END",
    );
    let mut heard = net.listen();
    let new = json!({"ends": [at(&other, "wlan1"), {"mac": D, "seen_as": "barn"}]});
    let edited = json!({"id": before["rows"][0]["id"], "name": "north"});
    for params in [&new, &edited] {
        net.refused("radio.link.save", params.clone()).await;
        assert_eq!(net.list().await, before, "{params}");
    }
    assert_eq!(heard.of("radio.link.changed"), Vec::<Value>::new());
    assert_eq!(net.audited("radio.link.save").await, Vec::<Value>::new());
    let histories = net.app.store().with(|conn| {
        let of_links =
            "SELECT COUNT(DISTINCT collection) FROM docs WHERE collection LIKE 'radio.moves.%'";
        conn.query_row(of_links, [], |row| row.get::<_, i64>(0))
    });
    assert_eq!(
        histories.expect("counted"),
        1,
        "a link that is not there has no history"
    );

    // With room again both can be said again.
    database("DROP TRIGGER full");
    for params in [new, edited] {
        net.call("radio.link.save", params).await;
    }
    assert_eq!(net.links().await.len(), 2);
}

// -------------------------------------------------------------- deleting a link

#[tokio::test(start_paused = true)]
async fn a_link_is_not_deleted_while_a_change_of_it_is_applying() {
    let net = Net::start().await;
    let pair = net.pair("TOWER-A", "HOUSE-7").await;
    let link = net.link().await;
    let id = json!({"id": link["id"]});
    let retune = |interface: &str| {
        json!({"type": "radio_retune", "interface": interface, "peer_mac": B,
               "to": {"control_mhz": 5745, "width_mhz": 20, "offset_mhz": 0}})
    };
    let applying =
        |id: &str, intent: Value, device: &str| change(id, "applying", device, intent, None);
    let leftover = json!({"type": "radio_guard_remove", "name": "nocturne-guard-1"});
    for (intent, device) in [
        (retune("wlan1"), &pair.master),
        (retune("wlan1"), &pair.slave),
        // It names the device and no radio, so it may be this one.
        (leftover, &pair.slave),
    ] {
        net.others.forget_changes();
        net.others.change(applying("c1", intent, device));
        let refused = net.refused("radio.link.delete", id.clone()).await;
        assert_eq!(refused.code, "conflict", "{refused:?}");
        assert!(refused.message.contains("change c1"), "{refused:?}");
    }
    // Whether one is running cannot be told: then it is not deleted either.
    net.others
        .fails("changes.list", AppError::internal("the database is locked"));
    let refused = net.refused("radio.link.delete", id.clone()).await;
    assert_eq!(refused.code, "unavailable", "{refused:?}");
    net.others.works_again("changes.list");
    assert_eq!(net.links().await.len(), 1);

    // Another radio of the device, another kind of change, one that is over:
    // none of them is a change of this link.
    net.others.forget_changes();
    net.others
        .change(applying("c1", retune("wlan2"), &pair.master));
    let lines = json!({"type": "lines", "lines": ["/system identity set name=x"]});
    net.others.change(applying("c2", lines, &pair.master));
    net.others.change(change(
        "c3",
        "applied",
        &pair.master,
        retune("wlan1"),
        Some((1, 2)),
    ));
    let mut heard = net.listen();
    net.call("radio.link.delete", id.clone()).await;
    assert_eq!(net.links().await, Vec::<Value>::new());
    assert_eq!(
        heard.of("radio.link.changed"),
        [json!({"id": link["id"], "change": "deleted"})]
    );
    let audited = net.audited("radio.link.delete").await;
    assert_eq!(audited.len(), 1);
    assert_eq!(
        audited[0]["message"],
        "Deleted radio link `TOWER-A – HOUSE-7`"
    );
    for (method, params) in [
        ("radio.link.delete", id.clone()),
        ("radio.link.get", id),
        ("radio.history", json!({"link_id": link["id"]})),
    ] {
        assert_eq!(
            net.refused(method, params).await.code,
            "not_found",
            "{method}"
        );
    }
}

// ---------------------------------------------------------------- a restart

#[tokio::test]
async fn links_what_was_set_and_what_was_taken_apart_outlive_the_process() {
    let dir = tempfile::tempdir().expect("a data directory");
    let net = Net::on(dir.path()).await;
    let pair = net.pair("TOWER-A", "HOUSE-7").await;
    let link = net.link().await;
    net.call(
        "radio.link.save",
        json!({"id": link["id"], "name": "north", "sync_group": "mast"}),
    )
    .await;
    // A second pair, taken apart by a person.
    let other = net.device("TOWER-B").await;
    for _ in 0..3 {
        net.read(&other, &[master("wlan1", C)], &[peer("wlan1", D, "barn")])
            .await;
    }
    let made = net.links().await;
    assert_eq!(made.len(), 2);
    let second = made
        .iter()
        .find(|link| link["name"] != "north")
        .expect("it");
    net.call("radio.link.delete", json!({"id": second["id"]}))
        .await;
    let before = (net.link().await, net.history(&link).await);

    let left = crash_copy(dir.path());
    let again = Net::on(left.path()).await;
    let mut heard = again.listen();
    let page = again.list().await;
    assert_eq!((again.link().await, again.history(&link).await), before);
    assert_eq!(page["gaps"], json!([]));
    assert_eq!(
        heard.of("radio.link.changed"),
        Vec::<Value>::new(),
        "nothing is new"
    );

    // What was taken apart does not come back, and what is there goes on.
    for _ in 0..4 {
        again
            .read(&other, &[master("wlan1", C)], &[peer("wlan1", D, "barn")])
            .await;
    }
    again.reads_of(&pair, 1, 5180).await;
    assert_eq!(again.link().await["name"], "north");
}

#[tokio::test(start_paused = true)]
async fn a_link_a_person_accepts_is_accepted_by_a_clock_that_was_put_back_as_well() {
    let dir = tempfile::tempdir().expect("a data directory");
    let net = Net::on(dir.path()).await;
    net.pair("TOWER-A", "HOUSE-7").await;
    let link = net.link().await;
    let id = link["id"].as_str().expect("an id");
    // Its master was seen with several stations while the clock was an hour
    // ahead of the right time, which it shows again.
    let store = net.app.store();
    let kept: Value = store.require("radio.links", id, "the link").expect("it");
    let ahead = json!({"seen_many_at": now_ms() + 3_600_000});
    store
        .put("radio.links", id, &with(kept, ahead))
        .expect("stored");
    let left = crash_copy(dir.path());
    let again = Net::on(left.path()).await;
    assert_eq!(again.link().await["state"], "held");
    let saved = again.call("radio.link.save", json!({"id": id})).await;
    assert_eq!(
        (&saved["state"], &saved["held_by"]),
        (&json!("observing"), &json!([]))
    );
}

#[tokio::test]
async fn a_pair_is_not_made_sooner_for_a_restart() {
    let dir = tempfile::tempdir().expect("a data directory");
    let net = Net::on(dir.path()).await;
    let tower = net.device("TOWER-A").await;
    let read = async |net: &Net| {
        net.read(&tower, &[master("wlan1", A)], &[peer("wlan1", B, "house")])
            .await;
    };
    read(&net).await;
    let left = crash_copy(dir.path());
    let again = Net::on(left.path()).await;
    assert_eq!(again.links().await, Vec::<Value>::new());
    read(&again).await;
    assert!(
        again
            .unpaired("TOWER-A", "wlan1")
            .await
            .contains("2 of the 3")
    );
    read(&again).await;
    assert_eq!(again.links().await.len(), 1);
}

#[tokio::test(start_paused = true)]
async fn what_is_stored_and_cannot_be_read_by_this_version_is_counted_and_hides_nothing_else() {
    let dir = tempfile::tempdir().expect("a data directory");
    let net = Net::on(dir.path()).await;
    net.pair("TOWER-A", "HOUSE-7").await;
    assert_eq!(net.links().await.len(), 1);
    for (collection, document) in [
        ("radio.links", json!({"id": "from-the-future", "ends": 3})),
        (
            "radio.links.removed",
            json!({"id": "from-the-future", "master": "TOWER-B"}),
        ),
    ] {
        let store = net.app.store();
        store
            .put(collection, "from-the-future", &document)
            .expect("stored");
    }
    let left = crash_copy(dir.path());
    let again = Net::on(left.path()).await;
    let page = again.list().await;
    assert_eq!(page["rows"].as_array().map(Vec::len), Some(1));
    assert_eq!(
        sentences(&page["gaps"]),
        [
            "one stored link cannot be read by this version of Nocturne and is not shown",
            "one pair a person took apart cannot be read by this version of Nocturne and may be \
             made again",
        ]
    );
}
