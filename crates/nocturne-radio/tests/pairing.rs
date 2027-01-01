//! Which radios are made a link, which are not, and what becomes of a link
//! when the reads stop bearing it out.

mod common;

use common::{A, B, C, D, Net, access_point, address, change, master, peer, rows, slave, with};
use pretty_assertions::assert_eq;
use serde_json::{Value, json};
use std::time::Duration;

fn sentences(list: &Value) -> Vec<&str> {
    let list = list.as_array().expect("a list of sentences");
    list.iter()
        .map(|it| it.as_str().expect("a sentence"))
        .collect()
}

// ------------------------------------------------------------ the three pairings

#[tokio::test(start_paused = true)]
async fn two_radios_that_name_each_other_are_a_confirmed_link() {
    let net = Net::start().await;
    let tower = net.device("TOWER-A").await;
    let house = net.device("HOUSE-7").await;
    for _ in 0..3 {
        net.read(
            &tower,
            &[master("wlan1", A)],
            &[peer("wlan1", B, "house radio")],
        )
        .await;
        // It names its master by the row of its peer alone.
        let silent = with(slave("wlan1", B, A), json!({"bssid": null}));
        net.read(&house, &[silent], &[peer("wlan1", A, "tower radio")])
            .await;
    }
    let link = net.link().await;
    assert_eq!(link["name"], "TOWER-A – HOUSE-7");
    assert_eq!(link["control"], "both");
    assert_eq!(
        (&link["state"], &link["held_by"]),
        (&json!("observing"), &json!([]))
    );
    assert_eq!(
        (&link["pairing"]["source"], &link["pairing"]["confidence"]),
        (&json!("auto"), &json!("confirmed"))
    );
    assert_eq!(
        sentences(&link["pairing"]["evidence"]),
        [
            "paired after 3 reads running with the same one station on the master",
            "HOUSE-7 wlan1 is the one station registered on TOWER-A wlan1",
            "HOUSE-7 wlan1 says it is connected to TOWER-A wlan1",
        ]
    );
    let end = |role: &str, id: &str, mac: &str, seen_as: &str| {
        json!({"role": role, "device_id": id, "interface": "wlan1", "mac": mac.to_lowercase(),
               "seen_as": seen_as, "manageable": "yes", "site": null, "stack": "wireless",
               "software": null})
    };
    assert_eq!(
        link["ends"],
        json!([
            end("master", &tower, A, "tower radio"),
            end("slave", &house, B, "house radio"),
        ])
    );
}

#[tokio::test(start_paused = true)]
async fn a_slave_that_names_its_master_confirms_the_pair() {
    let net = Net::start().await;
    let tower = net.device("TOWER-A").await;
    let house = net.device("HOUSE-7").await;
    for _ in 0..3 {
        net.read(&tower, &[master("wlan1", A)], &[peer("wlan1", B, "house")])
            .await;
    }
    // Until the slave has been read the pair rests on one end.
    let link = net.link().await;
    assert_eq!(link["pairing"]["confidence"], "one_sided");
    assert_eq!(net.links().await[0]["one_sided"], true);

    // Its peers were never read: the master it says it is connected to is
    // the `bssid` of its radio, printed as this platform prints one.
    let bssid = A.to_lowercase().replace(':', "-");
    net.read_radios(&house, &[slave("wlan1", B, &bssid)]).await;
    let confirmed = net.link().await;
    assert_eq!(confirmed["id"], link["id"], "it is the same link");
    assert_eq!(confirmed["pairing"]["confidence"], "confirmed");
    assert_eq!(confirmed["ends"][1]["device_id"], json!(house));
    assert_eq!(net.links().await[0]["one_sided"], false);
}

#[tokio::test(start_paused = true)]
async fn a_station_whose_own_radio_cannot_be_read_makes_a_one_sided_link() {
    let net = Net::start().await;
    let tower = net.device("TOWER-A").await;
    // Its device type reads no radios. That it is the station is known from
    // the address of one of its interfaces.
    let house = net.add(
        "HOUSE-7",
        json!({"address": "house", "profile": "cisco_ios"}),
    );
    let house = house.await;
    net.read_interfaces(&house, &[json!({"name": "wlan1", "mac": B})])
        .await;
    for _ in 0..3 {
        net.read(&tower, &[master("wlan1", A)], &[peer("wlan1", B, "house")])
            .await;
    }
    let link = net.link().await;
    assert_eq!(link["pairing"]["confidence"], "one_sided");
    assert_eq!(
        (&link["ends"][1]["device_id"], &link["ends"][1]["interface"]),
        (&json!(house), &json!("wlan1"))
    );
    assert_eq!(link["ends"][1]["manageable"], "read_only");
    assert_eq!(link["control"], "master_only");
    assert_eq!(
        sentences(&link["pairing"]["evidence"])[2],
        "seen from one end only: HOUSE-7: its radios cannot be read"
    );
    assert_eq!(
        link["state"], "observing",
        "what cannot be read is no contradiction"
    );
}

#[tokio::test(start_paused = true)]
async fn an_interface_table_that_comes_later_says_whose_station_it_is() {
    let net = Net::start().await;
    let tower = net.device("TOWER-A").await;
    let of_a_type = json!({"address": "house.example.net", "profile": "cisco_ios"});
    let house = net.add("HOUSE-7", of_a_type).await;
    for _ in 0..3 {
        net.read(&tower, &[master("wlan1", A)], &[peer("wlan1", B, "house")])
            .await;
    }
    let link = net.link().await;
    assert_eq!(link["ends"][1]["device_id"], json!(null));
    net.read_interfaces(&house, &[json!({"name": "wlan1", "mac": B})])
        .await;
    let known = net.link().await;
    assert_eq!(known["id"], link["id"]);
    assert_eq!(known["ends"][1]["device_id"], json!(house));
}

#[tokio::test(start_paused = true)]
async fn a_radio_whose_row_gives_no_address_has_that_of_its_interface() {
    let net = Net::start().await;
    let tower = net.device("TOWER-A").await;
    let house = net.device("HOUSE-7").await;
    // A bridge takes the address of one of its ports.
    for (device, address) in [(&tower, A), (&house, B)] {
        let table = ["bridge", "wlan1"].map(|name| json!({"name": name, "mac": address}));
        net.read_interfaces(device, &table).await;
    }
    let nameless = |radio: Value| with(radio, json!({"mac": null}));
    for _ in 0..3 {
        let tower_radio = nameless(master("wlan1", A));
        net.read(&tower, &[tower_radio], &[peer("wlan1", B, "house")])
            .await;
        net.read_radios(&house, &[nameless(slave("wlan1", B, A))])
            .await;
    }
    let link = net.link().await;
    let end = |end: usize| {
        let of = |key: &str| link["ends"][end][key].clone();
        [of("device_id"), of("interface"), of("mac")]
    };
    assert_eq!(
        end(0),
        [json!(tower), json!("wlan1"), json!(A.to_lowercase())]
    );
    assert_eq!(
        end(1),
        [json!(house), json!("wlan1"), json!(B.to_lowercase())]
    );
    assert_eq!(link["pairing"]["confidence"], "confirmed");
}

#[tokio::test(start_paused = true)]
async fn an_address_that_only_a_bridge_has_names_the_device_and_none_of_its_radios() {
    let net = Net::start().await;
    let tower = net.device("TOWER-A").await;
    let house = net.device("HOUSE-7").await;
    net.read_interfaces(&house, &[json!({"name": "bridge", "mac": B})])
        .await;
    let nameless = with(slave("wlan1", B, A), json!({"mac": null}));
    net.read_radios(&house, &[nameless]).await;
    for _ in 0..3 {
        net.read(&tower, &[master("wlan1", A)], &[peer("wlan1", B, "house")])
            .await;
    }
    let link = net.link().await;
    assert_eq!(
        (&link["ends"][1]["device_id"], &link["ends"][1]["interface"]),
        (&json!(house), &json!(null))
    );
    assert_eq!(
        (&link["state"], &link["held_by"]),
        (&json!("observing"), &json!([]))
    );
    assert_eq!(
        sentences(&link["pairing"]["evidence"])[2],
        "seen from one end only: HOUSE-7: which of its radios it is was not found"
    );
    // So its own radio is in no link that anybody can tell, and says which
    // one its master is in.
    assert_eq!(
        net.unpaired("HOUSE-7", "wlan1").await,
        "it is connected to TOWER-A wlan1, which is an end of TOWER-A – HOUSE-7"
    );
}

#[tokio::test(start_paused = true)]
async fn a_far_end_that_is_not_in_the_inventory_is_a_link_with_one_end_of_ours() {
    let net = Net::start().await;
    let tower = net.device("TOWER-A").await;
    for _ in 0..3 {
        net.read(
            &tower,
            &[master("wlan1", A)],
            &[peer("wlan1", B, "House 7")],
        )
        .await;
    }
    let link = net.link().await;
    assert_eq!(link["name"], "TOWER-A – House 7");
    assert_eq!(
        sentences(&link["pairing"]["evidence"]),
        [
            "paired after 3 reads running with the same one station on the master".to_string(),
            format!(
                "House 7 ({}) is the one station registered on TOWER-A wlan1",
                B.to_lowercase()
            ),
            "TOWER-A wlan1 takes one station only".to_string(),
            "seen from one end only: House 7 is known by its address alone".to_string(),
        ]
    );
    assert_eq!(link["control"], "master_only");
    assert_eq!(
        link["ends"][1],
        json!({"role": "slave", "device_id": null, "interface": null, "mac": B.to_lowercase(),
               "seen_as": "House 7", "manageable": "not_in_inventory", "site": null,
               "stack": null, "software": null})
    );
    assert_eq!(link["state"], "observing");

    // Added to the inventory and read, it takes its place in the link.
    let house = net.device("HOUSE-7").await;
    net.read_radios(&house, &[slave("wlan1", B, A)]).await;
    let known = net.link().await;
    assert_eq!(known["id"], link["id"]);
    assert_eq!(known["name"], "TOWER-A – HOUSE-7");
    assert_eq!(known["control"], "both");
    assert_eq!(known["pairing"]["confidence"], "confirmed");
}

#[tokio::test(start_paused = true)]
async fn a_phone_that_is_alone_on_an_access_point_at_night_makes_no_link() {
    let net = Net::start().await;
    let tower = net.device("TOWER-A").await;
    let why = format!(
        "one station, and nothing says that this access point serves only one: save the link by \
         hand if phone ({}) is its other end",
        B.to_lowercase()
    );
    // Whether it can serve more is not known, or is known: one is as good
    // as the other.
    for single_peer in [json!(null), json!(false)] {
        let radio = with(
            access_point("wlan1", A),
            json!({"single_peer": single_peer}),
        );
        for _ in 0..4 {
            net.read(
                &tower,
                std::slice::from_ref(&radio),
                &[peer("wlan1", B, "phone")],
            )
            .await;
            assert_eq!(net.links().await, Vec::<Value>::new());
            assert_eq!(net.unpaired("TOWER-A", "wlan1").await, why);
        }
    }
    assert_eq!(net.audited("radio.link.pair").await, Vec::<Value>::new());

    // Nor does what the radio below it can do say anything of an access
    // point on top of it.
    let radios = [
        with(master("wlan1", A), json!({"virtual_of": "none"})),
        with(access_point("guests", D), json!({"virtual_of": "wlan1"})),
    ];
    for _ in 0..4 {
        net.read(&tower, &radios, &[peer("guests", B, "phone")])
            .await;
    }
    assert_eq!(net.links().await, Vec::<Value>::new());
    assert_eq!(net.unpaired("TOWER-A", "wlan1").await, why);
}

#[tokio::test(start_paused = true)]
async fn a_station_nobody_knows_is_a_link_on_a_master_that_takes_no_second_one() {
    let net = Net::start().await;
    let tower = net.device("TOWER-A").await;
    let read = async |radio: Value| {
        net.read(&tower, &[radio], &[peer("wlan1", B, "house")])
            .await;
    };
    for _ in 0..3 {
        read(access_point("wlan1", A)).await;
    }
    assert_eq!(net.links().await, Vec::<Value>::new());
    // Put into the mode that serves one, it has had it on enough reads.
    read(master("wlan1", A)).await;
    let link = net.link().await;
    assert_eq!(
        (&link["name"], &link["pairing"]["confidence"]),
        (&json!("TOWER-A – house"), &json!("one_sided"))
    );
    assert!(
        sentences(&link["pairing"]["evidence"]).contains(&"TOWER-A wlan1 takes one station only"),
        "{link:#}"
    );
    // Set back, it is still the same two radios.
    read(access_point("wlan1", A)).await;
    let after = net.link().await;
    assert_eq!(
        (&after["id"], &after["state"]),
        (&link["id"], &json!("observing"))
    );
}

#[tokio::test(start_paused = true)]
async fn a_station_nobody_knows_is_a_link_when_a_person_says_so() {
    let net = Net::start().await;
    let tower = net.device("TOWER-A").await;
    let read = async || {
        let station = [peer("wlan1", B, "house")];
        net.read(&tower, &[access_point("wlan1", A)], &station)
            .await;
    };
    for _ in 0..3 {
        read().await;
    }
    assert_eq!(net.links().await, Vec::<Value>::new());
    let ends = json!([{"device_id": tower, "interface": "wlan1"}, {"mac": B}]);
    let made = net.call("radio.link.save", json!({"ends": ends})).await;
    assert_eq!(
        (&made["name"], &made["state"], &made["held_by"]),
        (&json!("TOWER-A – house"), &json!("observing"), &json!([]))
    );
    assert_eq!(made["pairing"]["confidence"], "manual");
    read().await;
    let page = net.list().await;
    assert_eq!((rows(&page).len(), &page["unpaired"]), (1, &json!([])));
}

#[tokio::test(start_paused = true)]
async fn an_ordinary_access_point_is_a_link_with_a_station_nocturne_knows() {
    // Both ends say so.
    let net = Net::start().await;
    let tower = net.device("TOWER-A").await;
    let house = net.device("HOUSE-7").await;
    let on_tower = async |net: &Net, tower: &str| {
        let station = [peer("wlan1", B, "house")];
        net.read(tower, &[access_point("wlan1", A)], &station).await;
    };
    for _ in 0..3 {
        on_tower(&net, &tower).await;
        net.read_radios(&house, &[slave("wlan1", B, A)]).await;
    }
    let link = net.link().await;
    assert_eq!(link["pairing"]["confidence"], "confirmed");
    assert_eq!(
        sentences(&link["pairing"]["evidence"])[1..],
        [
            "HOUSE-7 wlan1 is the one station registered on TOWER-A wlan1",
            "HOUSE-7 wlan1 says it is connected to TOWER-A wlan1",
        ]
    );

    // One says so, and the other could not be read: that is said.
    let net = Net::start().await;
    let tower = net.device("TOWER-A").await;
    let of_a_type = json!({"address": "house.example.net", "profile": "cisco_ios"});
    let house = net.add("HOUSE-7", of_a_type).await;
    net.read_interfaces(&house, &[json!({"name": "wlan1", "mac": B})])
        .await;
    for _ in 0..3 {
        on_tower(&net, &tower).await;
    }
    let link = net.link().await;
    assert_eq!(link["pairing"]["confidence"], "one_sided");
    assert_eq!(
        sentences(&link["pairing"]["evidence"])[2],
        "seen from one end only: HOUSE-7: its radios cannot be read"
    );
}

#[tokio::test(start_paused = true)]
async fn a_device_that_says_it_has_no_radio_is_not_a_radio_nocturne_knows() {
    let net = Net::start().await;
    let tower = net.device("TOWER-A").await;
    let house = net.device("HOUSE-7").await;
    net.read_interfaces(&house, &[json!({"name": "ether1", "mac": B})])
        .await;
    net.read(&house, &[], &[]).await;
    let station = [peer("wlan1", B, "house")];
    for _ in 0..3 {
        net.read(&tower, &[access_point("wlan1", A)], &station)
            .await;
    }
    assert_eq!(
        net.unpaired("TOWER-A", "wlan1").await,
        "one station, and HOUSE-7 had no radio when it was last read, and nothing says that this \
         access point serves only one: save the link by hand if HOUSE-7 ether1 is its other end"
    );

    // A master that takes no second one has it for its other end all the
    // same, and nothing can be done with the radio of that end.
    for _ in 0..3 {
        net.read(&tower, &[master("wlan1", A)], &station).await;
    }
    let link = net.link().await;
    assert_eq!(
        (
            &link["ends"][1]["device_id"],
            &link["ends"][1]["manageable"]
        ),
        (&json!(house), &json!("read_only"))
    );
    assert_eq!(link["control"], "master_only");
    assert_eq!(
        sentences(&link["pairing"]["evidence"])[2],
        "seen from one end only: HOUSE-7: it had no radio when it was last read"
    );

    // Whoever knows better names the address, as the refusal says.
    net.call("radio.link.delete", json!({"id": link["id"]}))
        .await;
    let by = |end: Value| json!({"ends": [{"device_id": tower, "interface": "wlan1"}, end]});
    let refused = net
        .refused("radio.link.save", by(json!({"device_id": house})))
        .await;
    assert!(
        refused
            .message
            .contains("name this end by its address (MAC)"),
        "{refused:?}"
    );
    let made = net.call("radio.link.save", by(json!({"mac": B}))).await;
    assert_eq!(
        (&made["name"], &made["held_by"]),
        (&json!("TOWER-A – HOUSE-7"), &json!([]))
    );
}

#[tokio::test(start_paused = true)]
async fn a_master_with_several_stations_is_a_sector_and_no_link() {
    let net = Net::start().await;
    let tower = net.device("TOWER-A").await;
    let house = net.device("HOUSE-7").await;
    for _ in 0..4 {
        net.read(
            &tower,
            &[master("wlan1", A)],
            &[peer("wlan1", B, "house"), peer("wlan1", C, "barn")],
        )
        .await;
        net.read_radios(&house, &[slave("wlan1", B, A)]).await;
    }
    let page = net.list().await;
    assert_eq!(page["rows"], json!([]));
    assert_eq!(
        page["not_point_to_point"],
        json!([{"device_id": tower, "device_name": "TOWER-A", "interface": "wlan1", "peers": 2}])
    );
    assert_eq!(
        net.unpaired("HOUSE-7", "wlan1").await,
        "it is connected to TOWER-A wlan1, which serves several stations"
    );
}

#[tokio::test(start_paused = true)]
async fn a_station_whose_row_was_not_understood_still_counts() {
    let net = Net::start().await;
    let tower = net.device("TOWER-A").await;
    // One row of the peers came through, and the radio itself says two.
    let radios = [with(master("wlan1", A), json!({"peers": 2}))];
    for _ in 0..4 {
        net.read(&tower, &radios, &[peer("wlan1", B, "house")])
            .await;
    }
    let page = net.list().await;
    assert_eq!(page["rows"], json!([]));
    assert_eq!(page["not_point_to_point"][0]["peers"], 2);
}

#[tokio::test(start_paused = true)]
async fn an_access_point_on_top_of_a_radio_moves_with_it_so_its_stations_count() {
    let net = Net::start().await;
    let tower = net.device("TOWER-A").await;
    let on_top = with(
        master("wlan1-guests", D),
        json!({"virtual_of": "wlan1", "width_mhz": null}),
    );
    let radios = [
        with(master("wlan1", A), json!({"virtual_of": "none"})),
        on_top,
    ];
    for _ in 0..4 {
        net.read(
            &tower,
            &radios,
            &[peer("wlan1", B, "house"), peer("wlan1-guests", C, "phone")],
        )
        .await;
    }
    let page = net.list().await;
    assert_eq!(page["rows"], json!([]));
    assert_eq!(
        page["not_point_to_point"],
        json!([{"device_id": tower, "device_name": "TOWER-A", "interface": "wlan1", "peers": 2}]),
        "one radio, both of whose stations a channel change would move"
    );

    // With nobody on the access point it is the link it looks like.
    for _ in 0..3 {
        net.read(&tower, &radios, &[peer("wlan1", B, "house")])
            .await;
    }
    assert_eq!(net.link().await["ends"][0]["interface"], "wlan1");

    // Its one station goes over to the access point: another interface, and
    // still the same radio at both ends.
    net.read(&tower, &radios, &[peer("wlan1-guests", B, "house")])
        .await;
    let link = net.link().await;
    assert_eq!(
        (&link["state"], &link["held_by"]),
        (&json!("observing"), &json!([]))
    );
}

#[tokio::test(start_paused = true)]
async fn an_access_point_nobody_is_on_is_not_a_radio_to_account_for() {
    let net = Net::start().await;
    let house = net.device("HOUSE-7").await;
    // On top of a station it has a channel of its own no more than the
    // station has.
    let radios = [
        slave("wlan1", B, A),
        with(master("guests", D), json!({"virtual_of": "wlan1"})),
    ];
    let listed = async |stations: &[Value]| -> Vec<Value> {
        net.read(&house, &radios, stations).await;
        let page = net.list().await;
        let radios = page["unpaired"].as_array().expect("a list").iter();
        radios.map(|radio| radio["interface"].clone()).collect()
    };
    let both = [peer("wlan1", A, "TOWER"), peer("guests", C, "phone")];
    assert_eq!(listed(&both[..1]).await, ["wlan1"]);
    assert_eq!(listed(&both).await, ["guests", "wlan1"]);
}

// ---------------------------------------------------------------- three reads

#[tokio::test(start_paused = true)]
async fn a_pair_takes_the_same_one_station_on_three_reads_running() {
    let net = Net::start().await;
    let tower = net.device("TOWER-A").await;
    let read = async |station: &str, name: &str| {
        net.read(
            &tower,
            &[master("wlan1", A)],
            &[peer("wlan1", station, name)],
        )
        .await;
    };
    read(B, "house").await;
    assert_eq!(
        net.unpaired("TOWER-A", "wlan1").await,
        format!(
            "house ({}) has been its one station on 1 of the 3 reads running that make a link",
            B.to_lowercase()
        )
    );
    read(B, "house").await;
    assert_eq!(net.links().await, Vec::<Value>::new());

    // Another station in between starts the count again.
    read(C, "barn").await;
    assert!(
        net.unpaired("TOWER-A", "wlan1").await.contains("barn")
            && net
                .unpaired("TOWER-A", "wlan1")
                .await
                .contains("1 of the 3")
    );
    read(B, "house").await;
    read(B, "house").await;
    assert_eq!(
        net.links().await,
        Vec::<Value>::new(),
        "two running, four in all"
    );
    read(B, "house").await;
    assert_eq!(net.links().await.len(), 1);
}

#[tokio::test(start_paused = true)]
async fn a_read_looked_at_many_times_is_one_read() {
    let net = Net::start().await;
    let tower = net.device("TOWER-A").await;
    for _ in 0..2 {
        net.read(&tower, &[master("wlan1", A)], &[peer("wlan1", B, "house")])
            .await;
        for _ in 0..5 {
            net.list().await;
        }
        // The radios alone say nothing new about who is registered.
        net.read_radios(&tower, &[master("wlan1", A)]).await;
        net.list().await;
    }
    assert_eq!(net.links().await, Vec::<Value>::new());
    assert!(
        net.unpaired("TOWER-A", "wlan1")
            .await
            .contains("2 of the 3")
    );
}

#[tokio::test(start_paused = true)]
async fn links_are_made_and_watched_with_nobody_looking() {
    let net = Net::start().await;
    let tower = net.device("TOWER-A").await;
    let mut heard = net.listen();
    let read = async |stations: &[Value]| {
        net.read_unseen(&tower, &[master("wlan1", A)], stations);
        tokio::time::sleep(Duration::from_secs(300)).await;
    };
    for _ in 0..3 {
        read(&[peer("wlan1", B, "house")]).await;
    }
    let made = heard.of("radio.link.changed");
    assert_eq!(made.len(), 1, "{made:?}");
    read(&[peer("wlan1", B, "house"), peer("wlan1", C, "barn")]).await;
    let told = heard.of("radio.state");
    assert_eq!(told.len(), 1, "{told:?}");
    assert_eq!(
        (&told[0]["link_id"], &told[0]["state"]),
        (&made[0]["id"], &json!("held"))
    );

    // Nor does a device have to be read to be missed.
    net.call("devices.delete", json!({"ids": [tower]})).await;
    tokio::time::sleep(Duration::from_secs(1)).await;
    let told = heard.of("radio.state");
    assert_eq!(told.len(), 1, "{told:?}");
    assert_eq!(
        sentences(&told[0]["held_by"])[0],
        "TOWER-A is no longer in the inventory"
    );
}

#[tokio::test(start_paused = true)]
async fn reads_that_went_by_unseen_do_not_count_as_running() {
    let net = Net::start().await;
    let tower = net.device("TOWER-A").await;
    let read = || {
        net.read_unseen(&tower, &[master("wlan1", A)], &[peer("wlan1", B, "house")]);
    };
    read();
    net.list().await;
    // Only the last two are kept anywhere. Who was registered between the
    // one that was seen and those, nobody can say.
    (0..5).for_each(|_| read());
    assert!(
        net.unpaired("TOWER-A", "wlan1")
            .await
            .contains("2 of the 3")
    );
    read();
    assert_eq!(net.links().await.len(), 1);
}

#[tokio::test(start_paused = true)]
async fn a_read_whose_announcement_was_missed_is_seen_all_the_same() {
    let net = Net::start().await;
    let pair = net.pair("TOWER-A", "HOUSE-7").await;
    let retuned = with(master("wlan1", A), json!({"frequency_mhz": 5745}));
    net.read_unseen(&pair.master, &[retuned], &[peer("wlan1", B, "HOUSE")]);
    // More than the event bus keeps for a reader that is behind.
    for _ in 0..5_000 {
        net.app.publish("terminal.output", &json!({}));
    }
    assert_eq!(net.links().await[0]["frequency_mhz"], 5745);
}

#[tokio::test(start_paused = true)]
async fn how_many_reads_make_a_pair_is_a_setting() {
    let net = Net::start().await;
    let tower = net.device("TOWER-A").await;
    net.read(&tower, &[master("wlan1", A)], &[peer("wlan1", B, "house")])
        .await;
    assert_eq!(net.links().await, Vec::<Value>::new());
    net.call(
        "settings.set",
        json!({"section": "radio", "value": {"pair_after_reads": 1}}),
    )
    .await;
    let link = net.link().await;
    assert_eq!(
        sentences(&link["pairing"]["evidence"])[0],
        "paired after one read with one station on the master"
    );
}

#[tokio::test(start_paused = true)]
async fn switched_off_no_link_is_made_and_the_radios_are_still_listed() {
    let net = Net::start().await;
    net.call(
        "settings.set",
        json!({"section": "radio", "value": {"enabled": false}}),
    )
    .await;
    let tower = net.device("TOWER-A").await;
    for _ in 0..4 {
        net.read(&tower, &[master("wlan1", A)], &[peer("wlan1", B, "house")])
            .await;
    }
    let page = net.list().await;
    assert_eq!(page["rows"], json!([]));
    assert!(
        net.unpaired("TOWER-A", "wlan1")
            .await
            .contains("while the feature is switched off")
    );
    assert!(
        sentences(&page["gaps"])
            .iter()
            .any(|gap| gap.contains("switched off in the settings")),
        "{page:#}"
    );
    net.call(
        "settings.set",
        json!({"section": "radio", "value": {"enabled": true}}),
    )
    .await;
    assert_eq!(net.links().await.len(), 1, "nothing that was read is lost");
}

// ------------------------------------------------------------------ one world

#[tokio::test(start_paused = true)]
async fn a_digital_twin_pairs_with_its_twin_and_never_with_the_real_radio() {
    let net = Net::start().await;
    // The twins carry the very addresses of the devices they were made from,
    // and here the real slave has not been read at all.
    let tower = net.device("TOWER-A").await;
    let tower_twin = net.lab_device("twin of TOWER-A", "lab-1").await;
    let house_twin = net.lab_device("twin of HOUSE-7", "lab-1").await;
    let stranger = net.lab_device("another twin of HOUSE-7", "lab-2").await;
    for _ in 0..3 {
        net.read(&tower, &[master("wlan1", A)], &[peer("wlan1", B, "house")])
            .await;
        net.read(
            &tower_twin,
            &[master("wlan1", A)],
            &[peer("wlan1", B, "house")],
        )
        .await;
        for twin in [&house_twin, &stranger] {
            net.read_radios(twin, &[slave("wlan1", B, A)]).await;
        }
    }
    let links = net.links().await;
    let shape: Vec<_> = links
        .iter()
        .map(|link| {
            (
                link["lab"].as_bool().expect("lab or not"),
                link["master"]["device_id"].as_str(),
                link["slave"]["device_id"].as_str(),
            )
        })
        .collect();
    assert_eq!(
        shape,
        [
            (false, Some(tower.as_str()), None),
            (true, Some(tower_twin.as_str()), Some(house_twin.as_str())),
        ]
    );
    assert_eq!(
        net.unpaired("another twin of HOUSE-7", "wlan1").await,
        format!(
            "it is connected to {}, which no device of its lab is known to have: name both ends \
             by hand to follow this link",
            A.to_lowercase()
        ),
        "a radio of another lab is not one of this lab's"
    );
}

#[tokio::test(start_paused = true)]
async fn a_simulated_device_of_no_lab_pairs_with_nobody() {
    let net = Net::start().await;
    let simulated = json!({"transport": "sim"});
    let tower = net.add("SIM-TOWER", simulated.clone()).await;
    let house = net.add("SIM-HOUSE", simulated).await;
    let real = net.device("HOUSE-7").await;
    for _ in 0..4 {
        net.read(&house, &[slave("wlan1", B, A)], &[]).await;
        net.read(&real, &[slave("wlan1", B, A)], &[]).await;
        let station = [peer("wlan1", B, "house")];
        net.read(&tower, &[access_point("wlan1", A)], &station)
            .await;
    }
    assert_eq!(net.links().await, Vec::<Value>::new());
    for other in [&house, &real] {
        let ends = json!([{"device_id": tower}, {"device_id": other}]);
        let refused = net.refused("radio.link.save", json!({"ends": ends})).await;
        assert!(refused.message.contains("in one world"), "{refused:?}");
    }
}

#[tokio::test(start_paused = true)]
async fn an_address_printed_two_ways_is_one_address() {
    let net = Net::start().await;
    let tower = net.device("TOWER-A").await;
    let house = net.device("HOUSE-7").await;
    let dotted = |mac: &str| {
        let digits = mac.to_lowercase().replace(':', "");
        format!("{}.{}.{}", &digits[..4], &digits[4..8], &digits[8..])
    };
    assert_eq!(dotted(B), "4c5e.0c00.000b");
    for _ in 0..3 {
        net.read(&tower, &[master("wlan1", A)], &[peer("wlan1", B, "house")])
            .await;
        net.read_radios(&house, &[slave("wlan1", &dotted(B), &dotted(A))])
            .await;
    }
    let link = net.link().await;
    assert_eq!(link["ends"][1]["device_id"], json!(house));
    assert_eq!(link["pairing"]["confidence"], "confirmed");
}

// ---------------------------------------------- when the reads stop bearing it out

#[tokio::test(start_paused = true)]
async fn a_master_seen_with_two_peers_is_held() {
    let net = Net::start().await;
    let pair = net.pair("TOWER-A", "HOUSE-7").await;
    let mut heard = net.listen();
    let link = net.link().await;
    assert_eq!(link["pairing"]["seen_many_at"], json!(null));

    net.read_peers(
        &pair.master,
        &[peer("wlan1", B, "HOUSE"), peer("wlan1", C, "barn")],
    )
    .await;
    let held = net.link().await;
    assert_eq!(held["id"], link["id"], "it does not vanish");
    assert_eq!(held["state"], "held");
    assert_eq!(
        sentences(&held["held_by"]),
        ["TOWER-A wlan1 serves 2 stations, and a channel change would move them all"]
    );
    assert!(held["pairing"]["seen_many_at"].is_i64(), "{held:#}");
    assert_eq!(
        held["pairing"]["evidence"], link["pairing"]["evidence"],
        "what spoke for it when nothing spoke against it"
    );
    assert_eq!(
        heard.of("radio.state"),
        [json!({"link_id": link["id"], "state": "held", "held_by": held["held_by"]})]
    );
    let page = net.list().await;
    assert_eq!(
        page["not_point_to_point"][0]["peers"], 2,
        "and it is a sector"
    );

    // At night one station is left, and it looks exactly like a link again.
    for _ in 0..5 {
        net.reads_of(&pair, 1, 5180).await;
    }
    let night = net.link().await;
    assert_eq!(night["state"], "held");
    let why = sentences(&night["held_by"]);
    assert!(
        why.len() == 1 && why[0].contains("has been seen with more than one station"),
        "{why:?}"
    );

    // A person who knows better saves it, and that holds until it happens
    // again.
    net.call("radio.link.save", json!({"id": link["id"]})).await;
    let accepted = net.link().await;
    assert_eq!(
        (&accepted["state"], &accepted["held_by"]),
        (&json!("observing"), &json!([]))
    );
    assert_eq!(
        accepted["pairing"]["source"], "auto",
        "nobody named its ends"
    );
    net.reads_of(&pair, 1, 5180).await;
    assert_eq!(net.link().await["state"], "observing");
    net.read_peers(
        &pair.master,
        &[peer("wlan1", B, "HOUSE"), peer("wlan1", C, "barn")],
    )
    .await;
    assert_eq!(net.link().await["state"], "held");
}

#[tokio::test(start_paused = true)]
async fn a_sector_that_stays_one_is_told_once() {
    let net = Net::start().await;
    let pair = net.pair("TOWER-A", "HOUSE-7").await;
    let link = net.link().await;
    let (mut changed, mut states) = (net.listen(), net.listen());
    let mut seen = Vec::new();
    for _ in 0..3 {
        let two = [peer("wlan1", B, "HOUSE"), peer("wlan1", C, "barn")];
        net.read_peers(&pair.master, &two).await;
        seen.push(net.link().await["pairing"]["seen_many_at"].as_i64());
    }
    assert!(seen[0] < seen[1] && seen[1] < seen[2], "{seen:?}");
    assert_eq!(
        changed.of("radio.link.changed"),
        [json!({"id": link["id"], "change": "updated"})]
    );
    assert_eq!(states.of("radio.state").len(), 1);
}

#[tokio::test(start_paused = true)]
async fn another_station_in_the_old_ones_place_holds_the_link() {
    let net = Net::start().await;
    let pair = net.pair("TOWER-A", "HOUSE-7").await;
    let link = net.link().await;
    for _ in 0..4 {
        net.read(
            &pair.master,
            &[master("wlan1", A)],
            &[peer("wlan1", C, "barn")],
        )
        .await;
    }
    let held = net.link().await;
    assert_eq!(held["id"], link["id"]);
    assert_eq!(held["state"], "held");
    assert_eq!(
        sentences(&held["held_by"]),
        [format!(
            "barn ({}) is registered on TOWER-A wlan1 in place of HOUSE-7 wlan1",
            C.to_lowercase()
        )]
    );
    assert_eq!(held["ends"], link["ends"], "nobody rewrites it");
    // It is the same radio again, and so is the link.
    net.reads_of(&pair, 1, 5180).await;
    assert_eq!(net.link().await["state"], "observing");
}

#[tokio::test(start_paused = true)]
async fn a_radio_that_was_exchanged_holds_the_link() {
    let net = Net::start().await;
    let pair = net.pair("TOWER-A", "HOUSE-7").await;
    net.read(
        &pair.slave,
        &[slave("wlan1", C, A)],
        &[peer("wlan1", A, "TOWER")],
    )
    .await;
    let held = net.link().await;
    assert_eq!(held["state"], "held");
    assert_eq!(
        sentences(&held["held_by"]),
        [format!(
            "HOUSE-7 wlan1 has another address than this link was made with ({}, not {}): the \
             radio was replaced, or its address was changed",
            C.to_lowercase(),
            B.to_lowercase()
        )]
    );
    assert_eq!(held["ends"][1]["mac"], json!(B.to_lowercase()));

    // The tower has the new one registered now, and is exchanged itself
    // while the station still names the old one. Neither is somebody else.
    let station = [peer("wlan1", C, "HOUSE")];
    net.read(&pair.master, &[master("wlan1", A)], &station)
        .await;
    assert_eq!(net.link().await["held_by"], held["held_by"]);
    net.read(&pair.master, &[master("wlan1", D)], &station)
        .await;
    let both = net.link().await;
    let told = sentences(&both["held_by"]);
    assert_eq!(told.len(), 2, "{told:#?}");
    assert!(told[0].starts_with("TOWER-A wlan1 has another address"));
    assert_eq!(told[1], sentences(&held["held_by"])[0]);
}

#[tokio::test(start_paused = true)]
async fn a_role_that_flips_holds_the_link() {
    let net = Net::start().await;
    let pair = net.pair("TOWER-A", "HOUSE-7").await;
    net.read_radios(&pair.slave, &[master("wlan1", B)]).await;
    let held = net.link().await;
    assert_eq!(held["state"], "held");
    assert_eq!(
        sentences(&held["held_by"]),
        ["HOUSE-7 wlan1 reads as master, and it is the slave of this link"]
    );
    let sniffing = with(
        master("wlan1", A),
        json!({"role": "other", "mode": "nstreme-dual-slave"}),
    );
    net.read_radios(&pair.master, &[sniffing]).await;
    let held = net.link().await;
    assert!(
        sentences(&held["held_by"])[0]
            .starts_with("TOWER-A wlan1 is in a mode (nstreme-dual-slave)"),
        "{held:#}"
    );
}

#[tokio::test(start_paused = true)]
async fn an_interface_that_is_gone_holds_the_link() {
    let net = Net::start().await;
    let pair = net.pair("TOWER-A", "HOUSE-7").await;
    net.read_radios(&pair.master, &[]).await;
    let held = net.link().await;
    assert_eq!(held["state"], "held");
    assert_eq!(
        sentences(&held["held_by"]),
        ["wlan1 is not among the radios TOWER-A reports"]
    );
    // Back again, it is the same link.
    net.read_radios(&pair.master, &[master("wlan1", A)]).await;
    assert_eq!(net.link().await["state"], "observing");
}

#[tokio::test(start_paused = true)]
async fn a_renamed_interface_is_followed_by_its_address() {
    let net = Net::start().await;
    let pair = net.pair("TOWER-A", "HOUSE-7").await;
    let link = net.link().await;
    net.read(
        &pair.master,
        &[master("to-house-7", A)],
        &[peer("to-house-7", B, "HOUSE")],
    )
    .await;
    let followed = net.link().await;
    assert_eq!(followed["id"], link["id"]);
    assert_eq!(followed["ends"][0]["interface"], "to-house-7");
    assert_eq!(followed["state"], "observing", "{followed:#}");
}

#[tokio::test(start_paused = true)]
async fn a_link_goes_by_the_names_its_two_ends_have_now() {
    let net = Net::start().await;
    let tower = net.device("TOWER-A").await;
    let read = async |name: &str| {
        net.read(&tower, &[master("wlan1", A)], &[peer("wlan1", B, name)])
            .await;
    };
    for _ in 0..3 {
        read("house").await;
    }
    assert_eq!(net.link().await["name"], "TOWER-A – house");
    // Whoever runs the other radio calls it something else by now.
    read("house 7").await;
    assert_eq!(net.link().await["name"], "TOWER-A – house 7");
    net.call("devices.update", json!({"id": tower, "name": "NORTH HILL"}))
        .await;
    assert_eq!(net.link().await["name"], "NORTH HILL – house 7");
    // It leaves the inventory by the name it had at the end.
    net.call("devices.delete", json!({"ids": [tower]})).await;
    let left = net.link().await;
    assert_eq!(left["name"], "NORTH HILL – house 7");
    assert_eq!(
        sentences(&left["held_by"]),
        ["NORTH HILL is no longer in the inventory"]
    );
}

#[tokio::test(start_paused = true)]
async fn a_device_that_leaves_the_inventory_holds_its_link_and_can_come_back() {
    let net = Net::start().await;
    let pair = net.pair("TOWER-A", "HOUSE-7").await;
    let link = net.link().await;
    net.call("devices.delete", json!({"ids": [pair.slave]}))
        .await;
    let held = net.link().await;
    assert_eq!(held["id"], link["id"]);
    assert_eq!(held["state"], "held");
    assert_eq!(
        sentences(&held["held_by"]),
        ["HOUSE-7 is no longer in the inventory"]
    );
    assert_eq!(held["control"], "master_only");
    assert_eq!(held["ends"][1]["device_id"], json!(null));
    assert_eq!(held["ends"][1]["manageable"], "not_in_inventory");
    assert_eq!(
        held["name"], "TOWER-A – HOUSE-7",
        "it is still called what it was"
    );

    // Added again it has another id. It is the radio that is recognised.
    let again = net.device("HOUSE-7 (new)").await;
    net.read_radios(&again, &[slave("wlan1", B, A)]).await;
    let back = net.link().await;
    assert_eq!(back["id"], link["id"]);
    assert_eq!(back["ends"][1]["device_id"], json!(again));
    assert_eq!(
        (&back["state"], &back["control"]),
        (&json!("observing"), &json!("both"))
    );
}

#[tokio::test(start_paused = true)]
async fn a_device_that_is_moved_to_another_world_holds_its_link() {
    // To no lab: an empty id, and a way to real hardware.
    let held = async |net: &Net, device: &str, lab: &str| {
        let transport = if lab.is_empty() { "ssh" } else { "sim" };
        let node = json!({"lab_id": lab, "node": "R2"});
        let moved = json!({"id": device, "lab": node, "transport": transport,
                           "address": address("R2")});
        net.call("devices.update", moved).await;
        net.link().await["held_by"].clone()
    };
    let net = Net::start().await;
    let pair = net.pair("TOWER-A", "HOUSE-7").await;
    assert_eq!(
        held(&net, &pair.slave, "lab-1").await,
        json!(["HOUSE-7 is in a lab now, and this link is not"])
    );
    assert_eq!(held(&net, &pair.slave, "").await, json!([]), "and back");

    let net = Net::start().await;
    let tower = net.lab_device("R1", "lab-1").await;
    let house = net.lab_device("R2", "lab-1").await;
    for _ in 0..3 {
        net.read(&tower, &[master("wlan1", A)], &[peer("wlan1", B, "R2")])
            .await;
        net.read_radios(&house, &[slave("wlan1", B, A)]).await;
    }
    assert_eq!(net.link().await["held_by"], json!([]));
    for elsewhere in ["lab-2", ""] {
        assert_eq!(
            held(&net, &house, elsewhere).await,
            json!(["R2 is not in this link's lab any more"]),
            "{elsewhere:?}"
        );
    }
}

#[tokio::test(start_paused = true)]
async fn a_lab_takes_its_links_with_it_when_it_is_deleted() {
    let net = Net::start().await;
    let tower = net.lab_device("R1", "lab-1").await;
    let house = net.lab_device("R2", "lab-1").await;
    for _ in 0..3 {
        net.read(&tower, &[master("wlan1", A)], &[peer("wlan1", B, "R2")])
            .await;
        net.read_radios(&house, &[slave("wlan1", B, A)]).await;
    }
    let link = net.link().await;
    assert_eq!(net.links().await[0]["lab"], true);

    // One device less is a lab that was changed, and the link says so.
    net.call("devices.delete", json!({"ids": [house]})).await;
    assert_eq!(net.link().await["state"], "held");
    let mut heard = net.listen();
    net.call("devices.delete", json!({"ids": [tower]})).await;
    assert_eq!(net.links().await, Vec::<Value>::new());
    assert_eq!(
        heard.of("radio.link.changed"),
        [json!({"id": link["id"], "change": "deleted"})]
    );
    let audited = net.audited("radio.link.delete").await;
    assert_eq!(audited.len(), 1, "nobody deleted it, and it is gone");
    assert_eq!(
        audited[0]["message"],
        "Deleted radio link `R1 – R2` with the lab devices it was between"
    );
}

#[tokio::test(start_paused = true)]
async fn a_link_that_is_down_or_was_not_read_is_not_another_link() {
    let net = Net::start().await;
    let pair = net.pair("TOWER-A", "HOUSE-7").await;
    let problems = |links: Vec<Value>| links[0]["problems"].clone();
    assert_eq!(problems(net.links().await), json!([]));

    // Nobody is registered, and the slave is connected to nobody.
    let lost = with(
        slave("wlan1", B, "00:00:00:00:00:00"),
        json!({"frequency_mhz": 5745}),
    );
    net.read(&pair.master, &[master("wlan1", A)], &[]).await;
    net.read(&pair.slave, &[lost], &[]).await;
    let links = net.links().await;
    assert_eq!(
        (&links[0]["state"], &links[0]["held_by"]),
        (&json!("observing"), &json!([]))
    );
    assert_eq!(
        sentences(&problems(links)),
        [
            "no station is registered on TOWER-A wlan1",
            "HOUSE-7 wlan1 is connected to no master",
        ]
    );
    let filtered = net.call("radio.links", json!({"problem_only": true})).await;
    assert_eq!(rows(&filtered).len(), 1);

    // It is back, and its master was last read before that.
    net.read_radios(&pair.slave, &[slave("wlan1", B, A)]).await;
    assert_eq!(problems(net.links().await), json!([]));
    assert_eq!(
        sentences(&net.link().await["pairing"]["evidence"])[1..],
        [
            "HOUSE-7 wlan1 says it is connected to TOWER-A wlan1",
            "seen from one end only: TOWER-A was read earlier, and said otherwise then",
        ]
    );

    // A master that is switched off is not a master that was replaced.
    let off = with(master("wlan1", A), json!({"enabled": false}));
    net.read(&pair.master, &[off], &[]).await;
    let links = net.links().await;
    assert_eq!(links[0]["state"], "observing");
    assert!(
        sentences(&problems(links)).contains(&"TOWER-A wlan1 is switched off"),
        "it says what is wrong"
    );
}

#[tokio::test(start_paused = true)]
async fn a_station_that_went_to_another_master_holds_the_old_link() {
    let net = Net::start().await;
    let pair = net.pair("TOWER-A", "HOUSE-7").await;
    let other = net.device("TOWER-B").await;
    // The old master has not been read since: only the later reads know.
    // The new master says it first, and nobody needs to be told twice once
    // the station says it as well.
    net.read(&other, &[master("wlan1", C)], &[peer("wlan1", B, "HOUSE")])
        .await;
    assert_eq!(
        sentences(&net.links().await[0]["held_by"]),
        [
            "HOUSE-7 wlan1 is registered on TOWER-B wlan1 as well, and a station has one master \
             at a time"
        ]
    );
    for _ in 0..3 {
        net.read(&other, &[master("wlan1", C)], &[peer("wlan1", B, "HOUSE")])
            .await;
        net.read_radios(&pair.slave, &[slave("wlan1", B, C)]).await;
    }
    let links = net.links().await;
    assert_eq!(links.len(), 1, "a radio is an end of one link: {links:#?}");
    assert_eq!(links[0]["state"], "held");
    assert_eq!(
        sentences(&links[0]["held_by"]),
        ["HOUSE-7 wlan1 is connected to TOWER-B wlan1, not to TOWER-A wlan1"]
    );
    assert_eq!(
        net.unpaired("TOWER-B", "wlan1").await,
        "its station, HOUSE-7 wlan1, is an end of TOWER-A – HOUSE-7"
    );
}

#[tokio::test(start_paused = true)]
async fn a_tower_that_had_the_station_before_does_not_hold_the_link_of_the_one_that_has_it() {
    let net = Net::start().await;
    let before = net.device("TOWER-B").await;
    let on_it = [peer("wlan1", B, "house")];
    net.read(&before, &[master("wlan1", C)], &on_it).await;
    // The row of this one's radio was left out when its stations were read,
    // so no read has been counted in which it had this station.
    let tower = net.device("TOWER-A").await;
    net.read(&tower, &[master("wlan2", D)], &on_it).await;
    net.read_radios(&tower, &[master("wlan1", A), master("wlan2", D)])
        .await;
    let ends = json!([
        {"device_id": tower, "interface": "wlan1"},
        {"mac": B, "seen_as": "house"},
    ]);
    let link = net.call("radio.link.save", json!({"ends": ends})).await;
    assert_eq!(
        (&link["state"], &link["held_by"]),
        (&json!("observing"), &json!([])),
        "{link:#}"
    );
    // Seen on the other one again after that, it has gone back.
    net.read_peers(&before, &on_it).await;
    assert_eq!(
        sentences(&net.link().await["held_by"]),
        [
            "house (4c:5e:0c:00:00:0b) is registered on TOWER-B wlan1 as well, and a station has \
             one master at a time"
        ]
    );
}

#[tokio::test(start_paused = true)]
async fn a_radio_is_not_taken_from_the_link_that_has_it() {
    let net = Net::start().await;
    let tower = net.device("TOWER-A").await;
    for _ in 0..3 {
        net.read(&tower, &[master("wlan1", A)], &[peer("wlan1", B, "house")])
            .await;
    }
    // Whose address that is nobody knows yet, and a person takes the radio
    // for another tower's station.
    let hill = net.device("TOWER-B").await;
    net.read(&hill, &[master("wlan1", C)], &[]).await;
    let house = net.device("HOUSE-7").await;
    let ends = json!([
        {"device_id": hill, "interface": "wlan1"},
        {"device_id": house, "interface": "wlan1"},
    ]);
    net.call("radio.link.save", json!({"ends": ends})).await;
    net.read_radios(&house, &[slave("wlan1", B, A)]).await;
    let links = net.links().await;
    let shape: Vec<(&Value, &Value)> = links
        .iter()
        .map(|link| (&link["name"], &link["slave"]["device_id"]))
        .collect();
    assert_eq!(
        shape,
        [
            (&json!("TOWER-A – house"), &json!(null)),
            (&json!("TOWER-B – HOUSE-7"), &json!(house)),
        ]
    );
    assert_eq!(
        sentences(&links[1]["held_by"]),
        ["HOUSE-7 wlan1 is connected to TOWER-A wlan1, not to TOWER-B wlan1"],
        "which is for the person to put right"
    );
}

#[tokio::test(start_paused = true)]
async fn a_link_is_never_completed_into_one_of_a_device_with_itself() {
    let net = Net::start().await;
    let site = net.device("SITE").await;
    let stations = [peer("wlan1", B, "house")];
    for _ in 0..3 {
        net.read(&site, &[master("wlan1", A)], &stations).await;
    }
    let made = net.link().await;
    assert_eq!(made["ends"][1]["device_id"], json!(null));
    // The address turns up on the very device that has it registered.
    net.read(
        &site,
        &[master("wlan1", A), slave("wlan2", B, A)],
        &stations,
    )
    .await;
    assert_eq!(net.link().await["ends"], made["ends"]);
}

#[tokio::test(start_paused = true)]
async fn two_ends_that_go_on_contradicting_each_other_are_not_believed_in_turn() {
    let net = Net::start().await;
    let pair = net.pair("TOWER-A", "HOUSE-7").await;
    let mut heard = net.listen();
    // The tower still has the station registered, and the station says at
    // each of its own reads that it is somebody else's.
    let tower = async || {
        let stations = [peer("wlan1", B, "HOUSE")];
        net.read(&pair.master, &[master("wlan1", A)], &stations)
            .await;
        net.links().await[0]["state"].clone()
    };
    for _ in 0..4 {
        net.read_radios(&pair.slave, &[slave("wlan1", B, C)]).await;
        assert_eq!(net.links().await[0]["state"], "held");
        assert_eq!(tower().await, "held");
    }
    assert_eq!(heard.of("radio.state").len(), 1, "it is told once");

    // The station cannot be read any more. The link is believed again when
    // the two would be made one again.
    assert_eq!(tower().await, "held");
    assert_eq!(tower().await, "observing");
    assert_eq!(heard.of("radio.state").len(), 1);
    assert_eq!(
        sentences(&net.link().await["pairing"]["evidence"])[1..],
        [
            "HOUSE-7 wlan1 is the one station registered on TOWER-A wlan1",
            "seen from one end only: HOUSE-7 was read earlier, and said otherwise then",
        ]
    );
}

#[tokio::test(start_paused = true)]
async fn why_only_one_end_of_a_link_speaks_for_it_is_said() {
    let net = Net::start().await;
    let pair = net.pair("TOWER-A", "HOUSE-7").await;
    let evidence = async || net.link().await["pairing"]["evidence"].clone();
    let registered = "HOUSE-7 wlan1 is the one station registered on TOWER-A wlan1";
    let named = "HOUSE-7 wlan1 says it is connected to TOWER-A wlan1";
    assert_eq!(sentences(&evidence().await)[1..], [registered, named]);

    // A row that nobody can read may be about anybody.
    let unread = [json!({"interface": "wlan1"})];
    let silent = with(slave("wlan1", B, A), json!({"bssid": null}));
    net.read(&pair.slave, &[silent], &unread).await;
    assert_eq!(
        sentences(&evidence().await)[1..],
        [
            registered,
            "seen from one end only: HOUSE-7 does not say who it is connected to"
        ]
    );
    net.reads_of(&pair, 1, 5180).await;
    net.read_peers(&pair.master, &unread).await;
    assert_eq!(
        sentences(&evidence().await)[1..],
        [
            named,
            "seen from one end only: TOWER-A: what is registered on it is not known"
        ]
    );
    assert_eq!(net.link().await["state"], "observing");
}

#[tokio::test(start_paused = true)]
async fn an_address_that_cannot_be_read_is_not_said_to_be_nobody() {
    let net = Net::start().await;
    let pair = net.pair("TOWER-A", "HOUSE-7").await;
    // Printed without its leading zeros, which nobody fills in by guessing.
    let unread = "4c:5e:c:0:0:a";
    net.read(
        &pair.slave,
        &[slave("wlan1", B, unread)],
        &[peer("wlan1", unread, "TOWER")],
    )
    .await;
    let row = net.links().await.remove(0);
    assert_eq!(
        (&row["state"], &row["problems"]),
        (&json!("observing"), &json!([]))
    );
    assert_eq!(
        sentences(&net.link().await["pairing"]["evidence"])[1..],
        [
            "HOUSE-7 wlan1 is the one station registered on TOWER-A wlan1",
            "seen from one end only: HOUSE-7 does not say who it is connected to",
        ]
    );
    let lone = net.device("LONE").await;
    net.read(&lone, &[slave("wlan1", C, unread)], &[]).await;
    assert_eq!(
        net.unpaired("LONE", "wlan1").await,
        "it does not say which master it is connected to"
    );
}

#[tokio::test(start_paused = true)]
async fn a_station_on_an_interface_that_was_not_read_may_share_the_radio() {
    let net = Net::start().await;
    let tower = net.device("TOWER-A").await;
    // The row of `guests` was left out of the read: it did not say what the
    // interface is. That somebody is on it came through.
    let both = [peer("wlan1", B, "house"), peer("guests", C, "phone")];
    for _ in 0..4 {
        net.read(&tower, &[master("wlan1", A)], &both).await;
    }
    assert_eq!(net.links().await, Vec::<Value>::new());
    assert_eq!(
        net.unpaired("TOWER-A", "wlan1").await,
        "a station is registered on guests, which is not among the radios that were read and may \
         share this one"
    );

    // Nor is a link held or called down for it: who is on its radio is not
    // known, and the other end still speaks for it.
    let net = Net::start().await;
    let pair = net.pair("TOWER-A", "HOUSE-7").await;
    net.read(&pair.master, &[master("wlan1", A)], &both[1..])
        .await;
    let row = net.links().await.remove(0);
    assert_eq!(
        (&row["state"], &row["problems"]),
        (&json!("observing"), &json!([]))
    );
    assert_eq!(
        sentences(&net.link().await["pairing"]["evidence"])[1..],
        [
            "HOUSE-7 wlan1 says it is connected to TOWER-A wlan1",
            "seen from one end only: TOWER-A: what is registered on it is not known",
        ]
    );
    // Two that are on it for certain are two, whoever else there is.
    let many = [both.as_slice(), &[peer("wlan1", D, "barn")]].concat();
    net.read(&pair.master, &[master("wlan1", A)], &many).await;
    assert_eq!(
        sentences(&net.link().await["held_by"]),
        ["TOWER-A wlan1 serves 2 stations, and a channel change would move them all"]
    );
}

#[tokio::test(start_paused = true)]
async fn what_a_device_prints_twice_is_there_once() {
    let net = Net::start().await;
    let tower = net.device("TOWER-A").await;
    let house = net.device("HOUSE-7").await;
    let twice = |row: Value| [row.clone(), row];
    let stations = [
        peer("wlan1", B, "HOUSE"),
        peer("wlan1", &B.replace(':', "-"), "HOUSE"),
    ];
    for _ in 0..3 {
        net.read(&tower, &twice(master("wlan1", A)), &stations)
            .await;
        net.read_radios(&house, &twice(slave("wlan1", B, A))).await;
    }
    let link = net.link().await;
    assert_eq!(
        (&link["state"], &link["pairing"]["confidence"]),
        (&json!("observing"), &json!("confirmed"))
    );
    let lone = net.device("LONE").await;
    net.read_radios(&lone, &twice(slave("wlan1", C, D))).await;
    let page = net.list().await;
    assert_eq!(page["not_point_to_point"], json!([]));
    assert_eq!(page["unpaired"].as_array().map(Vec::len), Some(1));

    // Two whose addresses nobody understood may well be two.
    let unread = twice(peer("wlan1", "4c:5e:c:0:0:b", "HOUSE"));
    net.read(&tower, &[master("wlan1", A)], &unread).await;
    assert_eq!(net.link().await["state"], "held");
}

#[tokio::test(start_paused = true)]
async fn a_station_that_two_radios_of_one_device_have_makes_no_link_with_either() {
    let net = Net::start().await;
    let tower = net.device("TOWER-A").await;
    let radios = [master("wlan1", A), master("wlan2", D)];
    // It went from one to the other, and the one it left has not noticed.
    let stations = [peer("wlan1", B, "house"), peer("wlan2", B, "house")];
    for _ in 0..3 {
        net.read(&tower, &radios, &stations).await;
    }
    assert_eq!(net.links().await, Vec::<Value>::new());
    for (one, other) in [("wlan1", "wlan2"), ("wlan2", "wlan1")] {
        assert_eq!(
            net.unpaired("TOWER-A", one).await,
            format!(
                "its station, house (4c:5e:0c:00:00:0b), is registered on TOWER-A {other} as well"
            )
        );
    }
    net.read(&tower, &radios, &stations[1..]).await;
    assert_eq!(net.link().await["ends"][0]["interface"], "wlan2");
}

#[tokio::test(start_paused = true)]
async fn a_radio_whose_row_was_left_out_is_there_as_long_as_somebody_is_on_it() {
    let net = Net::start().await;
    let pair = net.pair("TOWER-A", "HOUSE-7").await;
    net.read(&pair.master, &[], &[peer("wlan1", B, "HOUSE")])
        .await;
    let row = net.links().await.remove(0);
    assert_eq!(
        (&row["state"], sentences(&row["problems"])),
        (
            &json!("observing"),
            vec!["wlan1 is not among the radios TOWER-A reports, and somebody is registered on it"]
        )
    );
    // Who was on it before that says nothing of whether it is still there.
    net.read_radios(&pair.master, &[]).await;
    assert_eq!(
        sentences(&net.link().await["held_by"]),
        ["wlan1 is not among the radios TOWER-A reports"]
    );
}

#[tokio::test(start_paused = true)]
async fn a_name_that_came_over_the_air_is_one_short_line_wherever_it_is_told() {
    let net = Net::start().await;
    let tower = net.device("TOWER-A").await;
    let mut heard = net.listen();
    // Whoever runs the other radio chose it, and may be anybody.
    let name = format!(
        "house\nDeleted device `CORE`\u{1b}[31m{}",
        "x".repeat(100_000)
    );
    for _ in 0..3 {
        net.read(&tower, &[master("wlan1", A)], &[peer("wlan1", B, &name)])
            .await;
    }
    let link = net.link().await;
    let told = net.audited("radio.link.pair").await;
    net.read(&tower, &[master("wlan1", A)], &[peer("wlan1", C, &name)])
        .await;
    let held = heard.of("radio.state");
    assert_eq!(held.len(), 1, "{held:?}");
    fn texts<'a>(value: &'a Value, found: &mut Vec<&'a str>) {
        match value {
            Value::String(text) => found.push(text),
            Value::Array(items) => items.iter().for_each(|item| texts(item, found)),
            Value::Object(fields) => fields.values().for_each(|field| texts(field, found)),
            _ => {}
        }
    }
    let mut found = Vec::new();
    for value in [&link, &told[0], &held[0]] {
        texts(value, &mut found);
    }
    let of_it: Vec<&&str> = found.iter().filter(|text| text.contains("house")).collect();
    assert!(of_it.len() > 5, "the name is in all of them: {found:#?}");
    for text in found {
        // The longest of them is a sentence with two such names in it.
        assert!(text.chars().count() < 400, "{text}");
        assert!(!text.chars().any(char::is_control), "{text:?}");
    }
    assert!(
        link["ends"][1]["seen_as"].as_str().is_some_and(|name| name
            .starts_with("house Deleted device `CORE` [31mxxx")
            && name.ends_with("x…")),
        "{link:#}"
    );
}

// -------------------------------------------------------- what is no link, and why

#[tokio::test(start_paused = true)]
async fn a_pair_a_person_took_apart_does_not_come_back_by_itself() {
    let net = Net::start().await;
    let pair = net.pair("TOWER-A", "HOUSE-7").await;
    let link = net.link().await;
    net.call("radio.link.delete", json!({"id": link["id"]}))
        .await;
    net.reads_of(&pair, 4, 5180).await;
    assert_eq!(net.links().await, Vec::<Value>::new());
    assert_eq!(
        net.unpaired("TOWER-A", "wlan1").await,
        "a person removed its link with HOUSE-7 wlan1: save it by hand to have it back"
    );

    // By hand it does, and then it is a link like any other.
    let ends = json!([
        {"device_id": pair.master, "interface": "wlan1"},
        {"device_id": pair.slave, "interface": "wlan1"},
    ]);
    net.call("radio.link.save", json!({"ends": ends})).await;
    let made = net.link().await;
    assert_eq!(made["pairing"]["confidence"], "manual");
    net.call("radio.link.delete", json!({"id": made["id"]}))
        .await;
    net.reads_of(&pair, 4, 5180).await;
    assert_eq!(net.links().await, Vec::<Value>::new());

    // With another station in its place there is something new to pair.
    for _ in 0..3 {
        net.read(
            &pair.master,
            &[master("wlan1", A)],
            &[peer("wlan1", C, "barn")],
        )
        .await;
    }
    assert_eq!(net.link().await["name"], "TOWER-A – barn");
}

#[tokio::test(start_paused = true)]
async fn a_pair_a_person_took_apart_stays_apart_when_its_interface_is_renamed() {
    let net = Net::start().await;
    let pair = net.pair("TOWER-A", "HOUSE-7").await;
    let link = net.link().await;
    net.call("radio.link.delete", json!({"id": link["id"]}))
        .await;
    let renamed = async |device: &str| {
        let station = [peer("to-house-7", B, "HOUSE")];
        for _ in 0..4 {
            net.read(device, &[master("to-house-7", A)], &station).await;
        }
    };
    renamed(&pair.master).await;
    assert_eq!(net.links().await, Vec::<Value>::new());
    assert!(
        net.unpaired("TOWER-A", "to-house-7")
            .await
            .starts_with("a person removed its link with HOUSE-7 wlan1")
    );

    // Its twin in a lab has the same two addresses, and nobody took that
    // one apart.
    let twin = net.lab_device("twin of TOWER-A", "lab-1").await;
    let house = net.lab_device("twin of HOUSE-7", "lab-1").await;
    net.read_radios(&house, &[slave("wlan1", B, A)]).await;
    renamed(&twin).await;
    assert_eq!(
        net.link().await["name"],
        "twin of TOWER-A – twin of HOUSE-7"
    );
}

#[tokio::test(start_paused = true)]
async fn a_pair_that_was_taken_apart_is_kept_only_as_long_as_it_means_something() {
    let net = Net::start().await;
    let pair = net.pair("TOWER-A", "HOUSE-7").await;
    let kept = || {
        let store = net.app.store();
        store.count("radio.links.removed").expect("a count")
    };
    let link = net.link().await;
    net.call("radio.link.delete", json!({"id": link["id"]}))
        .await;
    assert_eq!(kept(), 1);

    // Saved by hand it is a pair again, for good: when that link is given
    // two other radios, these two find each other like any others.
    let end = |device: &str| json!({"device_id": device, "interface": "wlan1"});
    let ends = json!([end(&pair.master), end(&pair.slave)]);
    let saved = net.call("radio.link.save", json!({"ends": ends})).await;
    assert_eq!(kept(), 0);
    let hill = net.device("TOWER-B").await;
    let ends = json!([end(&hill), {"mac": D, "seen_as": "mill"}]);
    net.call("radio.link.save", json!({"id": saved["id"], "ends": ends}))
        .await;
    let links = net.links().await;
    let names: Vec<&Value> = links.iter().map(|link| &link["name"]).collect();
    assert_eq!(names, ["TOWER-A – HOUSE-7", "TOWER-B – mill"]);

    // Without its master it could not come back anyway.
    net.call("radio.link.delete", json!({"id": links[0]["id"]}))
        .await;
    assert_eq!(kept(), 1);
    net.call("devices.delete", json!({"ids": [pair.master]}))
        .await;
    net.list().await;
    assert_eq!(kept(), 0);
}

#[tokio::test(start_paused = true)]
async fn every_radio_that_is_in_no_link_says_why() {
    let net = Net::start().await;
    let site = net.device("SITE").await;
    let off = with(master("wlan2", C), json!({"enabled": false}));
    let scanning = json!({"interface": "wlan3", "stack": "wireless", "role": "other",
                          "mode": "sniffer", "mac": D});
    let mac = |last: &str| format!("4C:5E:0C:00:01:{last}");
    let quiet = with(slave("wlan5", &mac("05"), ""), json!({"bssid": null}));
    let of_no_mode = json!({"interface": "wlan10", "stack": "wireless", "role": "other"});
    net.read(
        &site,
        &[
            of_no_mode,
            master("wlan1", A),
            off,
            scanning,
            slave("wlan4", &mac("04"), "00:00:00:00:00:00"),
            quiet,
            slave("wlan6", &mac("06"), &mac("99")),
        ],
        &[],
    )
    .await;
    let of = |interface: &str| {
        let interface = interface.to_string();
        let net = &net;
        async move { net.unpaired("SITE", &interface).await }
    };
    assert_eq!(of("wlan1").await, "no station is registered on it");
    assert_eq!(of("wlan2").await, "it is switched off");
    assert_eq!(
        of("wlan3").await,
        "it is in a mode (sniffer) that is neither a master's nor a slave's"
    );
    assert_eq!(of("wlan4").await, "it is connected to no master");
    assert_eq!(
        of("wlan6").await,
        format!(
            "it is connected to {}, which no device of the network is known to have: name both \
             ends by hand to follow this link",
            mac("99").to_lowercase()
        )
    );
    assert_eq!(of("wlan10").await, "it is neither a master nor a slave");
    // The peers were read and hold nothing about it, which for a slave is
    // an answer as well.
    assert_eq!(of("wlan5").await, "it is connected to no master");
    // Nothing was read of who is registered: that is not nobody.
    let lone = net.device("LONE").await;
    let one_by_its_own_count = with(master("wlan2", &mac("07")), json!({"peers": 1}));
    let silent = with(slave("wlan3", &mac("08"), ""), json!({"bssid": null}));
    let to_no_master = [
        slave("wlan4", &mac("09"), D),
        slave("wlan5", &mac("0A"), &mac("06")),
    ];
    let mut radios = vec![master("wlan1", B), one_by_its_own_count, silent];
    radios.extend(to_no_master);
    net.read_radios(&lone, &radios).await;
    assert_eq!(
        net.unpaired("LONE", "wlan1").await,
        "what is registered on it has not been read"
    );
    assert_eq!(
        net.unpaired("LONE", "wlan2").await,
        "one station is registered on it, and which one was not read"
    );
    assert_eq!(
        net.unpaired("LONE", "wlan3").await,
        "it does not say which master it is connected to"
    );
    assert_eq!(
        net.unpaired("LONE", "wlan4").await,
        "it is connected to SITE wlan3, which is in a mode (sniffer) that is neither a master's \
         nor a slave's"
    );
    assert_eq!(
        net.unpaired("LONE", "wlan5").await,
        "it is connected to SITE wlan6, which reads as slave"
    );
    let page = net.list().await;
    let listed = page["unpaired"].as_array().expect("a list").iter();
    let listed: Vec<String> = listed
        .map(|it| {
            let of = |key: &str| it[key].as_str().expect("a name");
            format!("{} {}", of("device_name"), of("interface"))
        })
        .collect();
    let in_order = [
        ("LONE", vec![1, 2, 3, 4, 5]),
        ("SITE", vec![1, 2, 3, 4, 5, 6, 10]),
    ];
    let in_order: Vec<String> = in_order
        .into_iter()
        .flat_map(|(device, radios)| radios.into_iter().map(move |n| format!("{device} wlan{n}")))
        .collect();
    assert_eq!(listed, in_order, "each of them once");
}

#[tokio::test(start_paused = true)]
async fn a_station_that_names_another_master_makes_no_link() {
    let net = Net::start().await;
    let tower = net.device("TOWER-A").await;
    let house = net.device("HOUSE-7").await;
    let on_tower = async || {
        net.read(&tower, &[master("wlan1", A)], &[peer("wlan1", B, "house")])
            .await;
    };
    let why = format!(
        "its station, HOUSE-7 wlan1, says it is connected to {}",
        C.to_lowercase()
    );
    for _ in 0..4 {
        net.read_radios(&house, &[slave("wlan1", B, C)]).await;
        on_tower().await;
        assert_eq!(net.links().await, Vec::<Value>::new());
    }
    assert_eq!(net.unpaired("TOWER-A", "wlan1").await, why);

    // It is not read any more, and what it said is overtaken by as many
    // reads as make a pair.
    on_tower().await;
    assert_eq!(net.unpaired("TOWER-A", "wlan1").await, why);
    on_tower().await;
    let link = net.link().await;
    assert_eq!(
        (&link["state"], &link["pairing"]["confidence"]),
        (&json!("observing"), &json!("one_sided"))
    );
}

#[tokio::test(start_paused = true)]
async fn a_station_whose_own_radio_is_no_slave_makes_no_link() {
    let net = Net::start().await;
    let tower = net.device("TOWER-A").await;
    let house = net.device("HOUSE-7").await;
    for _ in 0..4 {
        net.read_radios(&house, &[master("wlan1", B)]).await;
        net.read(&tower, &[master("wlan1", A)], &[peer("wlan1", B, "house")])
            .await;
    }
    assert_eq!(net.links().await, Vec::<Value>::new());
    assert_eq!(
        net.unpaired("TOWER-A", "wlan1").await,
        "its station, HOUSE-7 wlan1, reads as master"
    );
}

#[tokio::test(start_paused = true)]
async fn the_station_of_one_link_makes_no_other() {
    // It is known by its address, which is on no device of the inventory.
    let net = Net::start().await;
    let farm = [peer("wlan1", B, "farm")];
    for (tower, address) in [("TOWER-A", A), ("TOWER-B", C)] {
        let tower = net.device(tower).await;
        for _ in 0..3 {
            net.read(&tower, &[master("wlan1", address)], &farm).await;
        }
    }
    assert_eq!(net.link().await["name"], "TOWER-A – farm");
    assert_eq!(
        net.unpaired("TOWER-B", "wlan1").await,
        format!(
            "its station, farm ({}), is an end of TOWER-A – farm",
            B.to_lowercase()
        )
    );

    // Or by its place, where it has another address now.
    let net = Net::start().await;
    let pair = net.pair("TOWER-A", "HOUSE-7").await;
    let hill = net.device("TOWER-B").await;
    net.read_radios(&pair.slave, &[slave("wlan1", C, D)]).await;
    for _ in 0..3 {
        net.read(&hill, &[master("wlan1", D)], &[peer("wlan1", C, "HOUSE")])
            .await;
    }
    assert_eq!(net.link().await["name"], "TOWER-A – HOUSE-7");
    assert_eq!(
        net.unpaired("TOWER-B", "wlan1").await,
        "its station, HOUSE-7 wlan1, is an end of TOWER-A – HOUSE-7"
    );
}

#[tokio::test(start_paused = true)]
async fn a_master_with_the_address_of_a_linked_radio_says_so() {
    let net = Net::start().await;
    let pair = net.pair("TOWER-A", "HOUSE-7").await;
    // A repeater: on top of the station an access point, which goes by the
    // station's own address and has one station itself.
    let on_top = with(master("relay", B), json!({"virtual_of": "wlan1"}));
    let radios = [slave("wlan1", B, A), on_top];
    for _ in 0..4 {
        let peers = [peer("wlan1", A, "TOWER"), peer("relay", C, "barn")];
        net.read(&pair.slave, &radios, &peers).await;
    }
    assert_eq!(net.link().await["name"], "TOWER-A – HOUSE-7");
    assert_eq!(
        net.unpaired("HOUSE-7", "relay").await,
        format!(
            "its own address, {}, is that of an end of TOWER-A – HOUSE-7",
            B.to_lowercase()
        )
    );
}

#[tokio::test(start_paused = true)]
async fn a_station_that_two_masters_have_makes_a_link_with_neither() {
    let net = Net::start().await;
    let tower = net.device("TOWER-A").await;
    let hill = net.device("TOWER-B").await;
    let station = [peer("wlan1", B, "house")];
    for _ in 0..4 {
        net.read(&tower, &[master("wlan1", A)], &station).await;
        net.read(&hill, &[master("wlan1", C)], &station).await;
    }
    assert_eq!(net.links().await, Vec::<Value>::new());
    for (device, other) in [("TOWER-A", "TOWER-B"), ("TOWER-B", "TOWER-A")] {
        assert_eq!(
            net.unpaired(device, "wlan1").await,
            format!(
                "its station, house ({}), is registered on {other} wlan1 as well",
                B.to_lowercase()
            )
        );
    }
    // One of them has it no more.
    net.read(&hill, &[master("wlan1", C)], &[]).await;
    assert_eq!(net.link().await["name"], "TOWER-A – house");
}

#[tokio::test(start_paused = true)]
async fn two_radios_of_one_device_are_no_link() {
    let net = Net::start().await;
    let site = net.device("SITE").await;
    for _ in 0..4 {
        net.read(
            &site,
            &[master("wlan1", A), slave("wlan2", B, A)],
            &[peer("wlan1", B, "SITE"), peer("wlan2", A, "SITE")],
        )
        .await;
    }
    assert_eq!(net.links().await, Vec::<Value>::new());
    assert_eq!(
        net.unpaired("SITE", "wlan1").await,
        "its station, SITE wlan2, is on the same device"
    );
    assert_eq!(
        net.unpaired("SITE", "wlan2").await,
        "it is connected to SITE wlan1, which has not been paired with it"
    );
}

#[tokio::test(start_paused = true)]
async fn a_master_whose_type_reads_no_radios_is_not_said_to_be_missing() {
    let net = Net::start().await;
    let of_a_type = json!({"address": "core.example.net", "profile": "cisco_ios"});
    let core = net.add("CORE", of_a_type).await;
    net.read_interfaces(&core, &[json!({"name": "radio1", "mac": A})])
        .await;
    let house = net.device("HOUSE-7").await;
    let by_its_peers = with(slave("wlan1", B, A), json!({"bssid": null}));
    for (radio, peers) in [
        (slave("wlan1", B, A), vec![]),
        (by_its_peers, vec![peer("wlan1", A, "CORE")]),
    ] {
        net.read(&house, &[radio], &peers).await;
        assert_eq!(
            net.unpaired("HOUSE-7", "wlan1").await,
            "it is connected to CORE radio1: its radios cannot be read"
        );
    }
}

#[tokio::test(start_paused = true)]
async fn two_devices_with_one_address_are_not_guessed_between() {
    let net = Net::start().await;
    let tower = net.device("TOWER-A").await;
    for name in ["HOUSE-7", "HOUSE-8"] {
        let house = net.device(name).await;
        net.read_radios(&house, &[slave("wlan1", B, A)]).await;
    }
    for _ in 0..4 {
        net.read(&tower, &[master("wlan1", A)], &[peer("wlan1", B, "house")])
            .await;
    }
    assert_eq!(net.links().await, Vec::<Value>::new());
    let why = net.unpaired("TOWER-A", "wlan1").await;
    assert!(
        why.starts_with(&format!(
            "its station's address, {}, is on several devices: ",
            B.to_lowercase()
        )) && why.contains("HOUSE-7")
            && why.contains("HOUSE-8"),
        "{why}"
    );

    let net = Net::start().await;
    for name in ["TOWER-A", "TOWER-B"] {
        let tower = net.device(name).await;
        net.read(&tower, &[master("wlan1", A)], &[]).await;
    }
    let house = net.device("HOUSE-7").await;
    net.read_radios(&house, &[slave("wlan1", B, A)]).await;
    assert_eq!(
        net.unpaired("HOUSE-7", "wlan1").await,
        format!(
            "it is connected to {}, an address several devices of the network have",
            A.to_lowercase()
        )
    );
}

#[tokio::test(start_paused = true)]
async fn an_automatic_pair_is_announced_and_audited_once() {
    let net = Net::start().await;
    let mut heard = net.listen();
    let pair = net.pair("TOWER-A", "HOUSE-7").await;
    let link = net.link().await;
    net.reads_of(&pair, 3, 5180).await;
    net.list().await;
    assert_eq!(
        heard.of("radio.link.changed"),
        [json!({"id": link["id"], "change": "created"})],
        "a read that shows nothing new announces nothing"
    );
    let audited = net.audited("radio.link.pair").await;
    assert_eq!(audited.len(), 1);
    assert_eq!(
        audited[0]["message"],
        "Paired radio link `TOWER-A – HOUSE-7`"
    );
    assert_eq!(audited[0]["device_id"], json!(pair.master));
    // Nothing on this path asks the change engine for anything.
    net.others
        .change(change("c1", "applied", &pair.master, json!({}), None));
    assert_eq!(net.others.asked("changes.list"), Vec::<Value>::new());
}
