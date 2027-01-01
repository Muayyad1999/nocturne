//! What is answered about links: the list, one link whole, what was not
//! read, and what the features this one asks could not say.

mod common;

use common::{
    A, B, C, Net, address, change, crash_copy, master, peer, radio_type, rows, slave, with,
};
use nocturne_app::{AppError, inventory, profiles};
use nocturne_drivers::model::Facts;
use pretty_assertions::assert_eq;
use serde_json::{Value, json};
use std::time::Duration;

/// Longer than the list goes by an answer about a reach. The reads that make
/// a link here are followed by a call each, so the first answers are in.
const REACH_IS_ASKED_AGAIN: Duration = Duration::from_secs(61);

fn sentences(list: &Value) -> Vec<&str> {
    let list = list.as_array().expect("a list of sentences");
    list.iter()
        .map(|it| it.as_str().expect("a sentence"))
        .collect()
}

fn names(page: &Value) -> Vec<String> {
    rows(page)
        .iter()
        .map(|row| row["name"].as_str().expect("a name").to_string())
        .collect()
}

/// An address of its own for every radio here.
fn mac(last: u8) -> String {
    format!("4C:5E:0C:00:02:{last:02X}")
}

impl Net {
    /// A link from a master to a station outside the inventory.
    async fn link_to(&self, master_name: &str, number: u8, station: &str, extra: Value) -> String {
        let at = json!({"address": address(master_name), "transport": "ssh"});
        let extra = with(at, extra);
        let id = self.add(master_name, extra).await;
        for _ in 0..3 {
            self.read(
                &id,
                &[master("wlan1", &mac(number))],
                &[peer("wlan1", &mac(100 + number), station)],
            )
            .await;
        }
        id
    }
}

// ------------------------------------------------------------------ the list

#[tokio::test(start_paused = true)]
async fn the_list_is_in_the_order_of_names_and_its_pages_join_up() {
    let net = Net::start().await;
    for (number, name) in ["tower 10", "Tower 2", "depot", "tower 1"]
        .iter()
        .enumerate()
    {
        net.link_to(name, number as u8, "far end", json!({})).await;
    }
    let whole = net.list().await;
    assert_eq!(
        names(&whole),
        [
            "depot – far end",
            "tower 1 – far end",
            "Tower 2 – far end",
            "tower 10 – far end"
        ]
    );
    assert_eq!(whole["next_cursor"], json!(null));

    let first = net.call("radio.links", json!({"limit": 2})).await;
    assert_eq!(names(&first), names(&whole)[..2]);
    let cursor = &first["next_cursor"];
    assert!(cursor.is_string(), "{first:#}");
    let next = json!({"limit": 2, "cursor": cursor});
    let second = net.call("radio.links", next.clone()).await;
    assert_eq!(names(&second), names(&whole)[2..]);
    // The same when the row the page ended with is gone by the time the next
    // is asked for.
    let last = &rows(&first)[1]["id"];
    net.call("radio.link.delete", json!({"id": last})).await;
    let second = net.call("radio.links", next).await;
    assert_eq!(names(&second), names(&whole)[2..]);
    assert_eq!(second["next_cursor"], json!(null));
    // What is beside the rows is the same on every page.
    for beside in ["not_point_to_point", "coverage", "gaps"] {
        assert_eq!(second[beside], whole[beside], "{beside}");
    }
    let refused = net.refused("radio.links", json!({"cursor": "7"})).await;
    assert_eq!(refused.code, "invalid");
    // Outside its range the size of a page is brought into it.
    assert_eq!(
        names(&net.call("radio.links", json!({"limit": 0})).await).len(),
        1
    );
}

#[tokio::test(start_paused = true)]
async fn a_page_holds_five_hundred_links_at_most_and_the_rest_follow() {
    let dir = tempfile::tempdir().expect("a data directory");
    let net = Net::on(dir.path()).await;
    net.link_to("TOWER", 1, "far end", json!({})).await;
    let store = net.app.store();
    let stored: Vec<Value> = store.list("radio.links").expect("the links");
    // The copies are stored and not made: five hundred pairings would be the
    // slowest test here, and they are not what it is about.
    for number in 0..500 {
        let id = format!("copy-{number}");
        let named = json!({"id": id, "name": format!("copy {number}")});
        let copy = with(stored[0].clone(), named);
        store.put("radio.links", &id, &copy).expect("stored");
    }
    let left = crash_copy(dir.path());
    let again = Net::on(left.path()).await;
    let first = again.call("radio.links", json!({"limit": 9000})).await;
    assert_eq!(names(&first).len(), 500);
    let next = json!({"limit": 9000, "cursor": first["next_cursor"]});
    let second = again.call("radio.links", next).await;
    assert_eq!(names(&second), ["TOWER – far end"]);
    assert_eq!(second["next_cursor"], json!(null));
}

#[tokio::test(start_paused = true)]
async fn the_list_can_be_narrowed_to_a_place_a_device_and_a_state() {
    let net = Net::start().await;
    let north = net
        .link_to("NORTH", 1, "farm", json!({"site": "North hill"}))
        .await;
    let south = net
        .link_to("SOUTH", 2, "mill", json!({"site": "South hill"}))
        .await;
    // Its station is a device of the other place.
    let barn = net
        .add(
            "BARN",
            json!({"address": "barn", "transport": "ssh", "site": "North hill"}),
        )
        .await;
    net.read_radios(&barn, &[slave("wlan1", &mac(102), &mac(2))])
        .await;
    let two = [
        peer("wlan1", &mac(101), "farm"),
        peer("wlan1", &mac(103), "shed"),
    ];
    net.read_peers(&north, &two).await;

    let both = vec!["NORTH – farm".to_string(), "SOUTH – BARN".to_string()];
    let asked = async |params: Value| names(&net.call("radio.links", params).await);
    assert_eq!(asked(json!({})).await, both);
    assert_eq!(asked(json!({"site": "", "device_id": ""})).await, both);
    assert_eq!(
        asked(json!({"site": "north HILL"})).await,
        both,
        "either end is there"
    );
    assert_eq!(asked(json!({"site": "South hill"})).await, both[1..]);
    assert_eq!(asked(json!({"site": "West hill"})).await, both[..0]);
    assert_eq!(asked(json!({"device_id": north})).await, both[..1]);
    assert_eq!(
        asked(json!({"device_id": "BARN"})).await,
        both[1..],
        "by its name"
    );
    assert_eq!(asked(json!({"control": "both"})).await, both[1..]);
    assert_eq!(asked(json!({"control": "none"})).await, both[..0]);
    assert_eq!(asked(json!({"state": "held"})).await, both[..1]);
    assert_eq!(asked(json!({"state": "observing"})).await, both[1..]);
    assert_eq!(asked(json!({"problem_only": true})).await, both[..1]);

    // What is beside the rows is narrowed to the same devices.
    let page = net.call("radio.links", json!({"device_id": south})).await;
    assert_eq!(page["not_point_to_point"], json!([]));
    assert_eq!(
        page["coverage"]["devices"].as_array().map(Vec::len),
        Some(1)
    );
    let page = net.call("radio.links", json!({"site": "North hill"})).await;
    assert_eq!(page["not_point_to_point"][0]["device_id"], json!(north));

    let refused = net
        .refused("radio.links", json!({"device_id": "WEST"}))
        .await;
    assert_eq!(refused.code, "not_found");
    let refused = net.refused("radio.links", json!({"state": "lost"})).await;
    assert_eq!(refused.code, "invalid");
}

#[tokio::test(start_paused = true)]
async fn a_row_holds_what_each_end_hears_by_its_own_account_or_the_others() {
    let net = Net::start().await;
    let pair = net.pair("TOWER-A", "HOUSE-7").await;
    let heard = json!({"signal_dbm": -58, "remote_signal_dbm": -63, "snr_db": 41,
                       "tx_quality_pct": 92.0, "quality_kind": "ccq"});
    let of_house = with(peer("wlan1", B, "HOUSE"), heard);
    net.read(&pair.master, &[master("wlan1", A)], &[of_house])
        .await;
    // Another figure of another platform, where 0 is good: not a quality.
    let of_tower = with(
        peer("wlan1", A, "TOWER"),
        json!({"signal_dbm": null, "tx_quality_pct": 2.0, "quality_kind": "per"}),
    );
    net.read(&pair.slave, &[slave("wlan1", B, A)], &[of_tower])
        .await;

    let row = &net.links().await[0];
    let detail = net.detail(row).await;
    assert_eq!(
        row["master"],
        json!({"device_id": pair.master, "device_name": "TOWER-A", "interface": "wlan1",
               "mac": A.to_lowercase(), "seen_as": "TOWER", "manageable": "yes",
               "reach": "unknown", "signal_dbm": -58, "snr_db": 41, "quality_pct": 92.0,
               "read_at": detail["ends"][0]["peers_read_at"]})
    );
    assert_eq!(
        (&row["slave"]["signal_dbm"], &row["slave"]["quality_pct"]),
        (&json!(-63), &json!(null)),
        "the master is told how it is heard"
    );
    assert_eq!(
        row["slave"]["read_at"], row["master"]["read_at"],
        "and that was read when the master was"
    );
    assert_eq!(
        row["channel"],
        json!({"control_mhz": 5180, "width_mhz": 20, "offset_mhz": 0})
    );
    assert_eq!(row["frequency_mhz"], 5180);
    assert_eq!(row["unverified"], false);
    assert_eq!(row["lab"], false);

    // The page of one link shows the same two reads whole.
    let [tower, house] = [&detail["ends"][0], &detail["ends"][1]];
    assert_eq!(tower["radio"]["configured_width"], "20mhz");
    assert_eq!(tower["peer"]["signal_dbm"], -58);
    assert_eq!(house["peer"]["tx_quality_pct"], 2.0);
    assert_eq!(house["end"]["role"], "slave");
    assert_eq!(house["read_error"], json!(null));
    assert!(
        house["read_at"].as_i64() > tower["read_at"].as_i64(),
        "{detail:#}"
    );
}

#[tokio::test(start_paused = true)]
async fn what_an_end_hears_of_somebody_else_is_not_the_links() {
    let net = Net::start().await;
    let pair = net.pair("TOWER-A", "HOUSE-7").await;
    // The slave's own account is of no use here: it hears nobody.
    net.read(&pair.slave, &[slave("wlan1", B, A)], &[]).await;
    let barn = with(peer("wlan1", C, "barn"), json!({"signal_dbm": -40}));
    let house = with(peer("wlan1", B, "HOUSE"), json!({"signal_dbm": -58}));
    net.read_peers(&pair.master, &[barn.clone(), house]).await;
    let row = net.links().await.remove(0);
    assert_eq!(row["master"]["signal_dbm"], -58);
    net.read_peers(&pair.master, &[barn]).await;
    let row = net.links().await.remove(0);
    assert_eq!(row["master"]["signal_dbm"], json!(null));
    let tower = &net.detail(&row).await["ends"][0];
    assert_eq!(tower["peer"], json!(null));
    assert_eq!(
        row["master"]["read_at"], tower["peers_read_at"],
        "that it does not hear it was read then"
    );
}

#[tokio::test(start_paused = true)]
async fn a_link_whose_devices_have_all_left_is_there_until_somebody_deletes_it() {
    let net = Net::start().await;
    let pair = net.pair("TOWER-A", "HOUSE-7").await;
    net.call("devices.delete", json!({"ids": [pair.master, pair.slave]}))
        .await;
    let row = net.links().await.remove(0);
    assert_eq!(
        (&row["name"], &row["control"]),
        (&json!("TOWER-A – HOUSE-7"), &json!("none"))
    );
    assert_eq!(
        sentences(&row["held_by"]),
        [
            "TOWER-A is no longer in the inventory",
            "HOUSE-7 is no longer in the inventory"
        ]
    );
    let detail = net.detail(&row).await;
    assert_eq!(
        sentences(&detail["reach"][1]["not_seen"]),
        ["HOUSE-7 is no longer in the inventory"]
    );
    let of_a_site = net.call("radio.links", json!({"site": "North hill"})).await;
    assert_eq!(of_a_site["rows"], json!([]), "it is at no place any more");
    net.call("radio.link.delete", json!({"id": row["id"]}))
        .await;
    assert_eq!(net.links().await, Vec::<Value>::new());
}

#[tokio::test(start_paused = true)]
async fn a_channel_that_was_not_read_whole_is_not_filled_in() {
    let net = Net::start().await;
    let tower = net.device("TOWER-A").await;
    let radios = [with(master("wlan1", A), json!({"offset_mhz": null}))];
    for _ in 0..3 {
        net.read(&tower, &radios, &[peer("wlan1", B, "house")])
            .await;
    }
    let row = &net.links().await[0];
    assert_eq!(row["channel"], json!(null));
    assert_eq!(row["frequency_mhz"], 5180, "that much is known");
}

#[tokio::test(start_paused = true)]
async fn a_link_names_its_radios_where_a_device_has_several() {
    let net = Net::start().await;
    let tower = net.device("TOWER-A").await;
    for _ in 0..3 {
        net.read(
            &tower,
            &[master("wlan1", A), master("wlan2", C)],
            &[peer("wlan1", B, "farm"), peer("wlan2", &mac(9), "mill")],
        )
        .await;
    }
    assert_eq!(
        names(&net.list().await),
        ["TOWER-A wlan1 – farm", "TOWER-A wlan2 – mill"]
    );
}

// ------------------------------------------------------------------ coverage

#[tokio::test(start_paused = true)]
async fn an_end_has_the_site_and_the_software_its_device_has_now() {
    let net = Net::start().await;
    let pair = net.pair("TOWER-A", "HOUSE-7").await;
    let master_end = async || {
        let link = net.link().await;
        let of = |key: &str| link["ends"][0][key].clone();
        [of("site"), of("software"), of("stack")]
    };
    assert_eq!(
        master_end().await,
        [json!(null), json!(null), json!("wireless")]
    );
    let runs = |version: &str| {
        inventory::update_state(&net.app, &pair.master, |state| {
            state.facts = Some(Facts {
                os_version: version.to_string(),
                ..Facts::default()
            });
        })
        .expect("a device");
    };
    runs("7.14.3");
    let moved = json!({"id": pair.master, "site": "North hill"});
    net.call("devices.update", moved).await;
    let [site, software, _] = master_end().await;
    assert_eq!((site, software), (json!("North hill"), json!("7.14.3")));
    runs("7.16");
    assert_eq!(master_end().await[1], "7.16");
}

#[tokio::test(start_paused = true)]
async fn the_coverage_tells_no_radio_from_not_read_and_from_not_supported() {
    let net = Net::start().await;
    let ap = net.device("1-ap").await;
    let router = net.device("2-router").await;
    let new = net.device("3-new").await;
    let switch = net
        .add("4-switch", json!({"address": "sw", "profile": "cisco_ios"}))
        .await;
    let camera = net
        .add("5-camera", json!({"address": "cam", "transport": "none"}))
        .await;
    let unknown = net
        .add("6-unknown", json!({"address": "what", "profile": ""}))
        .await;
    net.read_radios(&ap, &[master("wlan1", A)]).await;
    net.read_radios(&router, &[]).await;

    let page = net.list().await;
    let covered: Vec<(&str, &str, bool, &Value)> = page["coverage"]["devices"]
        .as_array()
        .expect("devices")
        .iter()
        .map(|entry| {
            (
                entry["device_id"].as_str().expect("an id"),
                entry["state"].as_str().expect("a state"),
                entry["at"].is_i64(),
                &entry["error"],
            )
        })
        .collect();
    let untold = json!("what kind of device it is has not been found out yet");
    assert_eq!(
        covered,
        [
            (ap.as_str(), "ok", true, &Value::Null),
            (router.as_str(), "no_radio", true, &Value::Null),
            (new.as_str(), "never", false, &Value::Null),
            (switch.as_str(), "unsupported", false, &Value::Null),
            (camera.as_str(), "unsupported", false, &Value::Null),
            (unknown.as_str(), "never", false, &untold),
        ],
        "in the order of their names"
    );
}

#[tokio::test(start_paused = true)]
async fn a_device_type_that_learns_to_read_radios_counts_from_then_on() {
    let net = Net::start().await;
    let of_the_type = json!({"address": "ap.example.net", "profile": "cisco_ios"});
    net.add("AP", of_the_type).await;
    let state = async || net.list().await["coverage"]["devices"][0]["state"].clone();
    assert_eq!(state().await, "unsupported");
    let taught = radio_type().replace("id: test_radio", "id: cisco_ios");
    profiles::save(&net.app, &taught).expect("the device type loads");
    assert_eq!(state().await, "never");
}

#[tokio::test(start_paused = true)]
async fn a_type_that_was_found_counts_only_where_nobody_chose_one() {
    let net = Net::start().await;
    let chosen = net.device("1-chosen").await;
    let of_no_type = json!({"address": "2.example.net", "profile": ""});
    let found = net.add("2-found", of_no_type).await;
    let states = async |detected: &str| {
        for device in [&chosen, &found] {
            inventory::update_state(&net.app, device, |state| {
                state.detected_profile = Some(detected.to_string());
            })
            .expect("a device");
        }
        let covered = net.list().await["coverage"]["devices"].clone();
        [0, 1].map(|device| covered[device]["state"].clone())
    };
    assert_eq!(states("cisco_ios").await, ["never", "unsupported"]);
    assert_eq!(states("test_radio").await, ["never", "never"]);
}

#[tokio::test(start_paused = true)]
async fn the_monitors_word_on_a_device_counts_where_it_is_the_later() {
    let net = Net::start().await;
    let [read_since, failed, held, not_watched, put_in, taken_out] = [
        net.device("1").await,
        net.device("2").await,
        net.device("3").await,
        net.device("4").await,
        net.device("5").await,
        net.device("6").await,
    ];
    for device in [
        &failed,
        &held,
        &not_watched,
        &read_since,
        &put_in,
        &taken_out,
    ] {
        net.read_radios(device, &[master("wlan1", A)]).await;
    }
    let entry = |device: &str, state: &str, at: Value, error: Value| json!({"device_id": device, "state": state, "at": at, "unverified": true, "error": error});
    let later = nocturne_app::util::now_ms() + 60_000;
    net.others.monitored(
        vec![],
        vec![
            entry(&read_since, "failed", json!(1), json!("an old story")),
            entry(&failed, "failed", json!(later), json!("no answer")),
            entry(
                &held,
                "held",
                Value::Null,
                json!("a channel change is running"),
            ),
            entry(&not_watched, "never", Value::Null, Value::Null),
            // It had no radio when the monitor last looked, and has one now;
            // and the other way round.
            entry(&put_in, "no_radio", json!(1), Value::Null),
            entry(&taken_out, "no_radio", json!(later), Value::Null),
        ],
    );
    let page = net.list().await;
    let states: Vec<(&str, &Value, &Value)> = page["coverage"]["devices"]
        .as_array()
        .expect("devices")
        .iter()
        .map(|it| {
            (
                it["state"].as_str().expect("a state"),
                &it["error"],
                &it["unverified"],
            )
        })
        .collect();
    assert_eq!(
        states,
        [
            ("ok", &Value::Null, &json!(false)),
            ("failed", &json!("no answer"), &json!(true)),
            ("held", &json!("a channel change is running"), &json!(true)),
            ("ok", &Value::Null, &json!(false)),
            ("ok", &Value::Null, &json!(false)),
            ("no_radio", &Value::Null, &json!(true)),
        ]
    );
    assert!(
        page["coverage"]["devices"][2]["at"].is_i64(),
        "a radio that is held still shows its last read, and when that was"
    );
}

#[tokio::test(start_paused = true)]
async fn what_an_unverified_device_type_read_says_so_everywhere() {
    use nocturne_app::collect::Stored;
    use nocturne_drivers::model::Kind;
    let net = Net::start().await;
    let pair = net.pair("TOWER-A", "HOUSE-7").await;
    assert_eq!(net.links().await[0]["unverified"], false);
    // As the core stores it for a device type that lists this read as one
    // that has met no real device.
    let read = |device: &str, kind: Kind, rows: Vec<Value>, unverified: bool| {
        let stored = Stored {
            device_id: device.to_string(),
            kind,
            collected_at: nocturne_app::util::now_ms(),
            source: "cli".into(),
            rows,
            unverified,
        };
        put_and_announce(&net, kind.as_str(), device, &json!(stored));
    };
    // Who is registered can be such a read as well as the radios can.
    let mark = |page: &Value| page["rows"][0]["unverified"].clone();
    let registered = vec![peer("wlan1", B, "HOUSE")];
    read(&pair.master, Kind::RadioPeers, registered.clone(), true);
    assert_eq!(mark(&net.list().await), true);
    read(&pair.master, Kind::RadioPeers, registered, false);
    assert_eq!(mark(&net.list().await), false);
    read(&pair.master, Kind::Radio, vec![master("wlan1", A)], true);
    let page = net.list().await;
    assert_eq!(page["rows"][0]["unverified"], true);
    let marked: Vec<&Value> = page["coverage"]["devices"]
        .as_array()
        .expect("devices")
        .iter()
        .map(|entry| &entry["unverified"])
        .collect();
    assert_eq!(marked, [false, true], "HOUSE-7 and TOWER-A");
    let detail = net.detail(&page["rows"][0]).await;
    assert_eq!(
        (
            &detail["ends"][0]["unverified"],
            &detail["ends"][1]["unverified"]
        ),
        (&json!(true), &json!(false))
    );
}

#[tokio::test(start_paused = true)]
async fn a_row_that_does_not_fit_the_model_leaves_the_count_unknown() {
    let net = Net::start().await;
    let tower = net.device("TOWER-A").await;
    // Stored by a version whose rows said something else.
    let broken = json!({"interface": "wlan1", "station": "4C5E0C00000C"});
    for _ in 0..4 {
        net.read(
            &tower,
            &[master("wlan1", A)],
            &[peer("wlan1", B, "house"), broken.clone()],
        )
        .await;
    }
    assert_eq!(net.links().await, Vec::<Value>::new(), "one of how many?");
    assert_eq!(
        net.unpaired("TOWER-A", "wlan1").await,
        "what is registered on it could not be read whole"
    );
    net.read_radios(&tower, &[json!({"interface": "wlan1"})])
        .await;
    let covered = async || net.list().await["coverage"]["devices"][0].clone();
    let entry = covered().await;
    assert_eq!(
        entry["state"], "failed",
        "a radio that was not understood is not no radio"
    );
    assert_eq!(
        entry["error"],
        "1 of the 1 radios it reported came in a form that could not be understood"
    );
    // The monitor finds none in the very same read, and then in a later one.
    let at = entry["at"].as_i64().expect("when it was read");
    let none = |at: i64| json!({"device_id": tower, "state": "no_radio", "at": at, "unverified": false, "error": null});
    net.others.monitored(vec![], vec![none(at)]);
    assert_eq!(covered().await, entry);
    net.others.monitored(vec![], vec![none(at + 1)]);
    assert_eq!(covered().await["state"], "no_radio");
}

#[tokio::test(start_paused = true)]
async fn a_radio_that_was_not_understood_this_time_is_not_said_to_be_gone() {
    let net = Net::start().await;
    let pair = net.pair("TOWER-A", "HOUSE-7").await;
    net.read_radios(&pair.master, &[json!({"interface": "wlan1"})])
        .await;
    let page = net.list().await;
    let row = &page["rows"][0];
    assert_eq!(
        (&row["state"], &row["held_by"]),
        (&json!("observing"), &json!([]))
    );
    assert_eq!(
        page["coverage"]["devices"][1]["state"], "failed",
        "TOWER-A, whose read said nothing"
    );
}

/// Put something into the store as the latest read of a device, and announce
/// it as the core does.
fn put_and_announce(net: &Net, kind: &str, device: &str, document: &Value) {
    let store = net.app.store();
    store
        .put(&format!("collected.{kind}"), device, document)
        .expect("stored");
    net.app.publish(
        "collect.updated",
        &json!({"device_id": device, "kinds": [kind], "at": 1, "source": "test"}),
    );
}

/// Two devices in the order the feature goes through them, whichever ids they
/// were given.
async fn two_devices(net: &Net, extra: Value) -> [String; 2] {
    let mut ids = Vec::new();
    for name in ["ONE", "TWO"] {
        let at = json!({"address": address(name), "transport": "ssh"});
        ids.push(net.add(name, with(at, extra.clone())).await);
    }
    ids.sort();
    ids.try_into().expect("two of them")
}

#[tokio::test(start_paused = true)]
async fn what_is_wrong_with_one_devices_reads_hides_no_other_and_is_made_up_for() {
    let net = Net::start().await;
    let [broken, other] = two_devices(&net, json!({})).await;
    // What is stored of the first of them is no read.
    net.read_unseen(&broken, &[master("wlan1", A)], &[]);
    let stored = |id: &str| -> Value {
        let found = net.app.store().get("collected.radio", id);
        found.expect("it is read").expect("it is there")
    };
    let whole = stored(&broken);
    let spoilt = json!({"device_id": broken});
    put_and_announce(&net, "radio", &broken, &spoilt);
    net.read_unseen(&other, &[master("wlan1", B)], &[]);
    let shown = |page: &Value| -> Vec<Value> {
        let radios = page["unpaired"].as_array().expect("a list").iter();
        radios.map(|radio| radio["device_id"].clone()).collect()
    };
    let page = net.list().await;
    assert_eq!(shown(&page), [json!(other)]);
    let gaps = sentences(&page["gaps"]);
    assert!(
        gaps.len() == 1
            && gaps[0].starts_with(
                "some radios are shown as they were read before, or are missing: `collect.get` \
                 failed: "
            ),
        "{gaps:?}"
    );
    // It is there again, and nobody announces that.
    let store = net.app.store();
    store
        .put("collected.radio", &broken, &whole)
        .expect("stored");
    let page = net.list().await;
    assert_eq!(shown(&page).len(), 2);
    assert_eq!(page["gaps"], json!([]));
}

#[tokio::test(start_paused = true)]
async fn an_interface_table_that_cannot_be_had_hides_no_other_and_is_made_up_for() {
    let net = Net::start().await;
    let tower = net.device("TOWER-A").await;
    let of_a_type = json!({"profile": "cisco_ios"});
    let [broken, house] = two_devices(&net, of_a_type).await;
    let table = json!([{"name": "radio1", "mac": B}]);
    net.read_interfaces(&house, table.as_array().expect("rows"))
        .await;
    let spoilt = json!({"device_id": broken});
    put_and_announce(&net, "interfaces", &broken, &spoilt);
    for _ in 0..3 {
        net.read(&tower, &[master("wlan1", A)], &[peer("wlan1", B, "house")])
            .await;
    }
    let page = net.list().await;
    assert_eq!(page["rows"][0]["slave"]["device_id"], json!(house));
    let gaps = sentences(&page["gaps"]);
    assert!(
        gaps.len() == 1
            && gaps[0]
                .starts_with("whose some addresses are may not be known: `collect.get` failed: "),
        "{gaps:?}"
    );
    let store = net.app.store();
    store
        .delete("collected.interfaces", &broken)
        .expect("deleted");
    assert_eq!(net.list().await["gaps"], json!([]));
}

#[tokio::test(start_paused = true)]
async fn without_the_inventory_no_device_is_said_to_be_gone() {
    let net = Net::start().await;
    // One record that cannot be read, and none can be listed.
    let spoil = || {
        let store = net.app.store();
        let device = json!({"id": "broken", "name": 5});
        store.put("devices", "broken", &device).expect("stored");
        net.app.publish("devices.changed", &json!({}));
    };
    let repair = || {
        let store = net.app.store();
        store.delete("devices", "broken").expect("deleted");
    };
    spoil();
    let refused = net.refused("radio.links", json!({})).await;
    assert_eq!(refused.code, "unavailable", "there is nothing to show yet");
    assert!(refused.message.starts_with("`devices.list` failed: "));
    repair();
    net.pair("TOWER-A", "HOUSE-7").await;
    let before = net.list().await;
    assert_eq!(before["gaps"], json!([]));

    spoil();
    let page = net.list().await;
    assert_eq!(page["rows"], before["rows"]);
    let gaps = sentences(&page["gaps"]);
    assert!(
        gaps.len() == 1
            && gaps[0]
                .starts_with("the devices are shown as they were before: `devices.list` failed: "),
        "{gaps:?}"
    );
    repair();
    assert_eq!(net.list().await, before);
}

// ------------------------------------------------------------- what others say

#[tokio::test(start_paused = true)]
async fn how_an_end_is_reached_is_the_change_engines_word() {
    let net = Net::start().await;
    let pair = net.pair("TOWER-A", "HOUSE-7").await;
    let through = json!({"reach": "through_link", "via": "HOUSE-7", "as_of": 77,
                         "evidence": ["HOUSE-7 has the address of TOWER-A on wlan1"],
                         "not_seen": ["the route table of TOWER-A"],
                         "last_test": {"change_id": "c9", "at": 70, "passed": false, "seen": "nothing"}});
    net.others.reach(&pair.master, "wlan1", through.clone());
    net.others.reach(
        &pair.slave,
        "wlan1",
        json!({"reach": "direct", "evidence": [], "not_seen": [], "as_of": 78}),
    );
    tokio::time::sleep(REACH_IS_ASKED_AGAIN).await;
    let row = &net.links().await[0];
    assert_eq!(row["master"]["reach"], "through_link");
    assert_eq!(row["slave"]["reach"], "direct");
    let detail = net.detail(row).await;
    assert_eq!(detail["reach"][0], through);
    assert_eq!(detail["reach"][1]["as_of"], 78);

    // The list goes by an answer for a minute, a link's own page never does.
    let asked = net.others.asked("changes.reach").len();
    net.others.reach(
        &pair.master,
        "wlan1",
        json!({"reach": "direct", "evidence": [], "not_seen": [], "as_of": 79}),
    );
    net.others.reach(
        &pair.slave,
        "wlan1",
        json!({"reach": "behind_link", "evidence": [], "not_seen": [], "as_of": 80}),
    );
    let row = &net.links().await[0];
    assert_eq!(row["master"]["reach"], "through_link");
    assert_eq!(net.others.asked("changes.reach").len(), asked);
    tokio::time::sleep(REACH_IS_ASKED_AGAIN).await;
    let row = &net.links().await[0];
    assert_eq!(row["master"]["reach"], "direct");
    assert_eq!(row["slave"]["reach"], "behind_link");

    // What the page has just been told the list says as well.
    net.others.reach(
        &pair.slave,
        "wlan1",
        json!({"reach": "direct", "evidence": [], "not_seen": [], "as_of": 81}),
    );
    net.detail(row).await;
    assert_eq!(net.links().await[0]["slave"]["reach"], "direct");
}

#[tokio::test(start_paused = true)]
async fn a_method_another_feature_lacks_is_reported_not_assumed() {
    let net = Net::alone().await;
    let pair = net.pair("TOWER-A", "HOUSE-7").await;
    let page = net.list().await;
    let row = &page["rows"][0];
    assert_eq!(row["state"], "observing", "links do not depend on it");
    assert_eq!(
        (&row["master"]["reach"], &row["slave"]["reach"]),
        (&json!("unknown"), &json!("unknown"))
    );
    assert_eq!(
        sentences(&page["gaps"]),
        [
            "why a radio was not read lately may be missing: this version of Nocturne does not read radios by itself",
            "how the devices are reached is not known: this version of Nocturne does not work out how a device is reached",
        ]
    );

    let detail = net.detail(row).await;
    assert_eq!(detail["proofs"], json!([]));
    assert_eq!(
        sentences(&detail["gaps"]),
        [
            "what the monitor knows of these radios is missing: this version of Nocturne does not read radios by itself",
            "what has been tested and moved on these radios is not known: this version of Nocturne keeps no record of that",
        ]
    );
    for end in 0..2 {
        assert_eq!(detail["reach"][end]["reach"], "unknown");
        assert_eq!(
            sentences(&detail["reach"][end]["not_seen"]),
            ["this version of Nocturne does not work out how a device is reached"]
        );
    }
    let untold = "cannot be told: this version of Nocturne keeps no record of that";
    assert_eq!(
        detail["ladder"],
        json!([
            {"rung": 0, "done": true, "missing": null},
            {"rung": 1, "done": false, "missing": untold},
            {"rung": 2, "done": false, "missing": untold},
            {"rung": 3, "done": false, "missing": untold},
        ])
    );

    // A move is explained by what is known, and a link can be deleted:
    // without a change engine there is no change that could be running.
    net.reads_of(&pair, 1, 5745).await;
    let moved = &net.history(row).await[0];
    assert_eq!(moved["by"], "outside", "{moved}");
    net.call("radio.link.delete", json!({"id": row["id"]}))
        .await;
}

#[tokio::test(start_paused = true)]
async fn a_neighbour_that_fails_costs_its_own_answer_and_no_other() {
    let net = Net::start().await;
    let pair = net.pair("TOWER-A", "HOUSE-7").await;
    let broken = || AppError::internal("the database is locked");
    net.others.fails("changes.reach", broken());
    net.others.fails("monitor.radio", broken());
    net.others.fails("changes.proofs", broken());
    tokio::time::sleep(REACH_IS_ASKED_AGAIN).await;
    let page = net.list().await;
    assert_eq!(page["rows"][0]["state"], "observing");
    assert_eq!(page["rows"][0]["master"]["signal_dbm"], -61);
    assert_eq!(
        sentences(&page["gaps"]),
        [
            "why a radio was not read lately may be missing: `monitor.radio` failed: the database is locked",
            "how TOWER-A and 1 more are reached is not known: `changes.reach` failed: the database is locked",
        ]
    );
    let detail = net.detail(&page["rows"][0]).await;
    assert_eq!(detail["ends"][0]["radio"]["interface"], "wlan1");
    assert_eq!(
        detail["ladder"][2]["missing"],
        "cannot be told: `changes.proofs` failed: the database is locked"
    );

    // It fails for one of the two devices, and the other is asked about all
    // the same.
    net.others.works_again("changes.reach");
    net.others.works_again("monitor.radio");
    let of_the_house = format!("changes.reach {}", pair.slave);
    net.others.fails(&of_the_house, broken());
    net.others.reach(
        &pair.master,
        "wlan1",
        json!({"reach": "direct", "evidence": [], "not_seen": [], "as_of": 1}),
    );
    let page = net.list().await;
    let row = &page["rows"][0];
    assert_eq!(
        (&row["master"]["reach"], &row["slave"]["reach"]),
        (&json!("direct"), &json!("unknown"))
    );
    assert_eq!(
        sentences(&page["gaps"]),
        ["how HOUSE-7 is reached is not known: `changes.reach` failed: the database is locked"]
    );
}

#[tokio::test(start_paused = true)]
async fn a_neighbour_that_never_answers_is_waited_for_once() {
    let net = Net::start().await;
    for number in 0..5 {
        net.link_to(&format!("TOWER-{number}"), number, "far", json!({}))
            .await;
    }
    net.others.is_stuck("changes.reach");
    tokio::time::sleep(REACH_IS_ASKED_AGAIN).await;
    let began = tokio::time::Instant::now();
    let page = net.list().await;
    assert_eq!(rows(&page).len(), 5);
    assert_eq!(began.elapsed().as_secs(), 10, "one wait for five links");
    assert_eq!(
        sentences(&page["gaps"]),
        [
            "how the devices are reached is not known: `changes.reach` failed: no answer within 10 seconds"
        ]
    );
}

#[tokio::test(start_paused = true)]
async fn while_one_answer_waits_for_a_neighbour_others_are_given() {
    let net = Net::start().await;
    net.pair("TOWER-A", "HOUSE-7").await;
    let row = net.links().await.remove(0);
    let waits = |method: &'static str, params: Value| {
        let app = net.app.clone();
        tokio::spawn(async move { app.rpc(method, params).await })
    };
    let nobody_else_waits = async |name: &str| {
        tokio::time::sleep(Duration::from_secs(1)).await;
        let began = tokio::time::Instant::now();
        net.call("radio.link.save", json!({"id": row["id"], "name": name}))
            .await;
        assert_eq!(net.history(&row).await.len(), 1);
        assert_eq!(began.elapsed(), Duration::ZERO);
    };
    net.others.is_stuck("changes.proofs");
    let page = waits("radio.link.get", json!({"id": row["id"]}));
    nobody_else_waits("to the house").await;
    assert_eq!(net.links().await.len(), 1, "nor does the list");
    let page = page.await.expect("it ends").expect("it is answered");
    assert_eq!(
        page["ladder"][3]["missing"],
        "cannot be told: `changes.proofs` failed: no answer within 10 seconds"
    );

    net.others.is_stuck("monitor.radio");
    let list = waits("radio.links", json!({}));
    nobody_else_waits("to the barn").await;
    let list = list.await.expect("it ends").expect("it is answered");
    assert_eq!(
        sentences(&list["gaps"]),
        [
            "why a radio was not read lately may be missing: `monitor.radio` failed: no answer \
             within 10 seconds"
        ]
    );
}

#[tokio::test(start_paused = true)]
async fn a_link_shows_what_was_tested_on_its_radios_and_what_a_figure_is_missing_for() {
    let net = Net::start().await;
    let pair = net.pair("TOWER-A", "HOUSE-7").await;
    let proof = |id: &str, device: &str, kind: &str, valid: bool| {
        json!({"id": id, "kind": kind, "device_id": device, "interface": "wlan1", "at": 5,
               "valid": valid, "invalid_because": if valid { Value::Null } else { json!("it runs other software now") },
               "stages": {"frame": true, "real_line": true}})
    };
    net.others.proof(proof("p1", &pair.master, "guard", false));
    net.others.proof(proof("p2", &pair.slave, "survey", true));
    net.others
        .proof(proof("p3", "somebody else's", "retune", true));
    let coverage = json!({"device_id": pair.slave, "state": "held", "at": null, "unverified": false,
                          "error": "the change `to 5745` is running"});
    net.others.monitored(
        vec![
            json!({"device_id": pair.master, "interface": "wlan1", "not_available": ["snr"]}),
            json!({"device_id": pair.master, "interface": "wlan2", "not_available": ["all"]}),
        ],
        vec![coverage],
    );
    let detail = net.detail(&net.links().await[0]).await;
    assert_eq!(detail["gaps"], json!([]));
    let kept: Vec<&Value> = detail["proofs"]
        .as_array()
        .expect("proofs")
        .iter()
        .map(|proof| &proof["id"])
        .collect();
    assert_eq!(kept, ["p1", "p2"], "its own two radios'");
    assert_eq!(
        detail["ladder"],
        json!([
            {"rung": 0, "done": true, "missing": null},
            {"rung": 1, "done": true, "missing": null},
            {"rung": 2, "done": false, "missing": "the revert test on TOWER-A wlan1 no longer counts: it runs other software now"},
            {"rung": 3, "done": false, "missing": "the revert has to be tested on TOWER-A wlan1 first"},
        ])
    );
    // A test that holds, made while the tower had a cable of its own.
    let tested = with(
        proof("p4", &pair.master, "guard", true),
        json!({"reach": "direct"}),
    );
    net.others.proof(tested);
    for (reach, done) in [
        ("direct", true),
        ("through_link", false),
        ("unknown", false),
    ] {
        let now = json!({"reach": reach, "evidence": [], "not_seen": [], "as_of": 1});
        net.others.reach(&pair.master, "wlan1", now);
        let detail = net.detail(&net.links().await[0]).await;
        assert_eq!(detail["ladder"][2]["done"], done, "{reach}: {detail:#}");
    }

    let [tower, house] = [&detail["ends"][0], &detail["ends"][1]];
    assert_eq!(tower["not_available"], json!(["snr"]));
    assert_eq!(house["not_available"], json!([]));
    assert_eq!(house["read_error"], "the change `to 5745` is running");
    assert_eq!(tower["read_error"], json!(null));

    // One that does not say why is still not a read that worked.
    let without_a_word = |device: &str, state: &str| json!({"device_id": device, "state": state, "at": null, "unverified": false, "error": null});
    net.others.monitored(
        vec![],
        vec![
            without_a_word(&pair.master, "failed"),
            without_a_word(&pair.slave, "held"),
        ],
    );
    let detail = net.detail(&net.links().await[0]).await;
    let errors = [0, 1].map(|end| detail["ends"][end]["read_error"].clone());
    assert_eq!(
        errors,
        [
            json!("it does not say what went wrong"),
            json!("a radio change is being applied")
        ]
    );
}

#[tokio::test(start_paused = true)]
async fn an_end_that_nobody_can_be_asked_about_says_so() {
    let net = Net::start().await;
    net.link_to("TOWER-A", 1, "House 7", json!({})).await;
    let detail = net.detail(&net.links().await[0]).await;
    let far = &detail["ends"][1];
    assert_eq!((&far["radio"], &far["peer"]), (&json!(null), &json!(null)));
    assert_eq!(detail["ladder"][0]["done"], true, "one end has been read");
    assert_eq!(detail["reach"][1]["reach"], "unknown");
    assert_eq!(
        sentences(&detail["reach"][1]["not_seen"]),
        ["House 7 is known by its address alone"]
    );
    assert_eq!(
        net.others.asked("changes.proofs").len(),
        1,
        "one end is known"
    );
    let refused = net
        .refused("radio.link.get", json!({"id": "nowhere"}))
        .await;
    assert_eq!(refused.code, "not_found");
}

#[tokio::test(start_paused = true)]
async fn a_master_whose_radio_is_not_known_is_not_said_to_be_missing() {
    let net = Net::start().await;
    let tower = net.device("TOWER-A").await;
    let house = net.device("HOUSE-7").await;
    net.read_radios(&house, &[slave("wlan1", B, A)]).await;
    // On two interfaces of the tower, and its radios have not been read.
    let of_the_tower = ["bridge", "vlan10"].map(|name| json!({"name": name, "mac": A}));
    net.read_interfaces(&tower, &of_the_tower).await;
    let ends = json!([{"mac": A}, {"device_id": house, "interface": "wlan1"}]);
    let made = net.call("radio.link.save", json!({"ends": ends})).await;
    assert_eq!(made["ends"][0]["device_id"], json!(tower), "{made:#}");
    assert_eq!(made["ends"][0]["interface"], json!(null));

    let detail = net.detail(&made).await;
    let untold = "which of the radios of TOWER-A it is, is not known";
    assert_eq!(sentences(&detail["reach"][0]["not_seen"]), [untold]);
    assert_eq!(
        detail["ladder"][3]["missing"],
        format!("{untold}, and only the master can move a link")
    );
}

#[tokio::test(start_paused = true)]
async fn a_device_that_does_not_answer_is_said_and_holds_nothing() {
    let net = Net::start().await;
    let pair = net.pair("TOWER-A", "HOUSE-7").await;
    // As the monitor's checks leave it.
    inventory::update_state(&net.app, &pair.slave, |state| {
        state.reachable = Some(false);
    })
    .expect("a device");
    let row = net.links().await.remove(0);
    assert_eq!(row["state"], "observing");
    assert_eq!(row["control"], "master_only");
    assert_eq!(row["slave"]["manageable"], "unreachable");
    assert_eq!(sentences(&row["problems"]), ["HOUSE-7 does not answer"]);
    let with_one = net.call("radio.links", json!({"problem_only": true})).await;
    assert_eq!(rows(&with_one).len(), 1, "and is something to look at");
    // A change on the engine's side is not this link's business here.
    net.others
        .change(change("c1", "applied", &pair.master, json!({}), None));
    assert_eq!(net.links().await[0]["state"], "observing");
}
