//! Every channel a link has been on, and who is said to have moved it.

mod common;

use common::{A, B, C, D, Net, Pair, change, crash_copy, master, peer, rows, slave, with};
use nocturne_app::AppError;
use nocturne_app::util::now_ms;
use pretty_assertions::assert_eq;
use serde_json::{Value, json};
use std::time::Duration;

fn channel(mhz: u32, width: u32) -> Value {
    json!({"control_mhz": mhz, "width_mhz": width, "offset_mhz": 0})
}

impl Net {
    /// A read of the master alone, tuned to one frequency and set to
    /// another.
    async fn tuned(&self, pair: &Pair, mhz: u32, configured: &str) {
        let radio = json!({"frequency_mhz": mhz, "configured_frequency": configured});
        self.read_radios(&pair.master, &[with(master("wlan1", A), radio)])
            .await;
    }

    async fn latest(&self) -> Value {
        let link = self.link().await;
        self.history(&link).await.remove(0)
    }
}

/// A change that moves the master of a pair to a channel.
fn retune(id: &str, state: &str, pair: &Pair, mhz: u32, ran: (i64, i64)) -> Value {
    let intent = json!({"type": "radio_retune", "interface": "wlan1", "peer_mac": B,
                        "to": channel(mhz, 20)});
    change(id, state, &pair.master, intent, Some(ran))
}

#[tokio::test(start_paused = true)]
async fn a_history_begins_with_the_read_and_not_with_the_making_of_the_link() {
    let net = Net::start().await;
    let tower = net.device("TOWER-A").await;
    net.read_radios(&tower, &[master("wlan1", A)]).await;
    // Apart by the machine's own clock, which is what both are dated by.
    std::thread::sleep(Duration::from_millis(20));
    let ends = json!([{"device_id": tower, "interface": "wlan1"}, {"mac": B}]);
    let link = net.call("radio.link.save", json!({"ends": ends})).await;
    let first = &net.history(&link).await[0]["at"];
    assert_eq!(*first, net.detail(&link).await["ends"][0]["read_at"]);
    assert!(first.as_i64() < link["pairing"]["at"].as_i64());
}

#[tokio::test(start_paused = true)]
async fn a_history_begins_where_the_link_was_first_seen_and_gains_a_row_a_move() {
    let net = Net::start().await;
    let mut heard = net.listen();
    let pair = net.pair("TOWER-A", "HOUSE-7").await;
    let link = net.link().await;
    let read = net.detail(&link).await;
    let first = net.history(&link).await;
    assert_eq!(
        first,
        [
            json!({"at": read["ends"][0]["read_at"], "from": null, "to": channel(5180, 20),
                "from_mhz": null, "to_mhz": 5180, "by": "unknown", "change_id": null,
                "note": "the first read that shows this link's channel",
                "predicted_gain": null, "realised_gain": null, "outcome": null})
        ]
    );
    net.tuned(&pair, 5180, "5180").await;
    assert_eq!(net.history(&link).await, first, "it has not moved");

    // The radio went elsewhere while its configuration stayed: that is what
    // a radar pulse looks like.
    net.tuned(&pair, 5500, "5180").await;
    let moved = net.latest().await;
    assert_eq!(
        (&moved["from"], &moved["to"], &moved["by"], &moved["note"]),
        (
            &channel(5180, 20),
            &channel(5500, 20),
            &json!("device"),
            &json!("the radio's configuration did not change")
        )
    );
    for _ in 0..3 {
        net.list().await;
        net.tuned(&pair, 5500, "5180").await;
    }
    assert_eq!(net.history(&link).await.len(), 2, "one move is one row");
    let told = heard.of("radio.moved");
    assert_eq!(
        told.len(),
        1,
        "and is told once, the first sighting not at all"
    );
    assert_eq!(
        told[0],
        json!({"link_id": link["id"], "at": moved["at"], "from": moved["from"], "to": moved["to"],
               "from_mhz": 5180, "to_mhz": 5500, "by": "device", "change_id": null})
    );
    assert_eq!(
        net.links().await[0]["last_move"],
        moved,
        "the list has the latest"
    );
    assert_eq!(
        net.others.asked("changes.list"),
        Vec::<Value>::new(),
        "nobody was asked"
    );
}

#[tokio::test(start_paused = true)]
async fn a_channel_that_was_set_somewhere_else_is_from_outside() {
    let net = Net::start().await;
    let pair = net.pair("TOWER-A", "HOUSE-7").await;
    net.link().await;
    net.tuned(&pair, 5745, "5745").await;
    let moved = net.latest().await;
    assert_eq!(
        (&moved["by"], &moved["note"]),
        (
            &json!("outside"),
            &json!("its configuration changed, and not through Nocturne")
        )
    );

    // Set first and taken up later, as by a radio that listens for radar
    // before it goes there: what was set is still what moved it.
    net.tuned(&pair, 5745, "5500").await;
    let link = net.link().await;
    assert_eq!(net.history(&link).await.len(), 2, "it is where it was");
    net.tuned(&pair, 5500, "5500").await;
    assert_eq!(net.latest().await["by"], "outside");
}

#[tokio::test(start_paused = true)]
async fn a_move_a_person_approved_names_its_change() {
    let net = Net::start().await;
    let pair = net.pair("TOWER-A", "HOUSE-7").await;
    net.link().await;
    let began = now_ms();
    net.others
        .change(retune("c1", "applied", &pair, 5745, (began, now_ms())));
    // Another channel change of Nocturne's on this radio, long before.
    net.others
        .change(retune("c0", "applied", &pair, 5745, (1, 2)));
    net.tuned(&pair, 5745, "5745").await;
    let moved = net.latest().await;
    assert_eq!(
        (&moved["by"], &moved["change_id"], &moved["note"]),
        (
            &json!("person"),
            &json!("c1"),
            &json!("a channel change approved in Nocturne: change c1")
        )
    );

    // One that was not confirmed: the radio went back by itself or was sent
    // back, and either way it was Nocturne's change that moved it.
    let began = now_ms();
    net.tuned(&pair, 5200, "5200").await;
    net.others.change(retune(
        "c2",
        "rolled_back",
        &pair,
        5200,
        (began, now_ms() + 50),
    ));
    net.latest().await;
    net.tuned(&pair, 5745, "5745").await;
    let back = net.latest().await;
    assert_eq!(
        (&back["by"], &back["change_id"], &back["note"]),
        (
            &json!("person"),
            &json!("c2"),
            &json!("a channel change of Nocturne's that did not stay: change c2")
        )
    );

    // One that is still at work when the read comes in: what it did there is
    // written down when it has ended.
    let mut under_way = retune("c3", "applying", &pair, 5300, (0, now_ms()));
    under_way["targets"][0]["result"] =
        json!({"state": "pending", "started_at": 0, "finished_at": null});
    net.others.change(under_way);
    net.tuned(&pair, 5300, "5300").await;
    let moved = net.latest().await;
    assert_eq!(
        (&moved["by"], &moved["change_id"]),
        (&json!("person"), &json!("c3"))
    );
}

#[tokio::test(start_paused = true)]
async fn what_does_not_decide_who_did_it_leaves_it_unknown_and_says_why() {
    let net = Net::start().await;
    let pair = net.pair("TOWER-A", "HOUSE-7").await;
    net.link().await;

    // Some other change of Nocturne's was at work on the device meanwhile.
    let lines = json!({"type": "lines", "lines": ["/interface wireless ..."]});
    let ran = Some((now_ms(), now_ms() + 50));
    net.others
        .change(change("c1", "applied", &pair.master, lines, ran));
    net.tuned(&pair, 5200, "5200").await;
    let moved = net.latest().await;
    assert_eq!(
        (&moved["by"], &moved["change_id"], &moved["note"]),
        (
            &json!("unknown"),
            &json!(null),
            &json!("another change of Nocturne's ran on this device at the time: change c1")
        )
    );

    // One of another radio of the device was, and to the very same channel.
    net.others.forget_changes();
    let mut of_the_other = retune("c2", "applied", &pair, 5220, (now_ms(), now_ms() + 50));
    of_the_other["targets"][0]["intent"]["interface"] = json!("wlan2");
    net.others.change(of_the_other);
    net.tuned(&pair, 5220, "5220").await;
    let moved = net.latest().await;
    assert_eq!(
        (&moved["by"], &moved["change_id"], &moved["note"]),
        (
            &json!("unknown"),
            &json!(null),
            &json!("another change of Nocturne's ran on this device at the time: change c2")
        )
    );

    // The change engine does not say: neither of one change whether it ran,
    // nor anything at all.
    net.others.forget_changes();
    let ran = (now_ms(), now_ms() + 50);
    net.others.change(retune("c3", "", &pair, 5260, ran));
    net.tuned(&pair, 5260, "5260").await;
    let moved = net.latest().await;
    assert_eq!(
        (&moved["by"], &moved["note"]),
        (
            &json!("unknown"),
            &json!(
                "whether Nocturne did it is not known: `changes.list` failed: a change came back \
                 without an id or a state"
            )
        )
    );
    net.others.forget_changes();
    net.others
        .fails("changes.list", AppError::internal("the database is locked"));
    net.tuned(&pair, 5745, "5745").await;
    let moved = net.latest().await;
    assert_eq!(
        (&moved["by"], &moved["note"]),
        (
            &json!("unknown"),
            &json!(
                "whether Nocturne did it is not known: `changes.list` failed: the database is locked"
            )
        )
    );
    net.others.works_again("changes.list");

    // The configured channel was not read.
    let silent = json!({"frequency_mhz": 5300, "configured_frequency": null});
    net.read_radios(&pair.master, &[with(master("wlan1", A), silent)])
        .await;
    let moved = net.latest().await;
    assert_eq!(
        (&moved["by"], &moved["note"]),
        (
            &json!("unknown"),
            &json!("its configured channel was not read before and after")
        )
    );
}

#[tokio::test(start_paused = true)]
async fn what_a_change_did_to_another_device_explains_nothing_here() {
    let net = Net::start().await;
    let pair = net.pair("TOWER-A", "HOUSE-7").await;
    net.link().await;
    // One change of two devices: it moved a radio of the same name on the
    // other one, to the very channel this one is on when it is next read.
    let with_this_one = |id: &str, mhz: u32, result: Value| {
        let mut both = retune(id, "applied", &pair, mhz, (now_ms(), now_ms() + 50));
        both["targets"][0]["device_id"] = json!(pair.slave);
        let lines = json!({"type": "lines", "lines": ["/ip address ..."]});
        let here =
            json!({"device_id": pair.master, "intent": lines, "plan": null, "result": result});
        both["targets"].as_array_mut().expect("targets").push(here);
        both
    };
    let left_out = json!({"state": "skipped", "started_at": 0, "finished_at": null});
    net.others.change(with_this_one("c1", 5745, left_out));
    net.tuned(&pair, 5745, "5745").await;
    let moved = net.latest().await;
    assert_eq!(
        (&moved["by"], &moved["change_id"]),
        (&json!("outside"), &json!(null)),
        "nothing of it was done here"
    );

    net.others.forget_changes();
    let done = json!({"state": "applied", "started_at": now_ms(), "finished_at": now_ms() + 50});
    net.others.change(with_this_one("c2", 5200, done));
    net.tuned(&pair, 5200, "5200").await;
    let moved = net.latest().await;
    assert_eq!(
        (&moved["by"], &moved["change_id"], &moved["note"]),
        (
            &json!("unknown"),
            &json!(null),
            &json!("another change of Nocturne's ran on this device at the time: change c2")
        )
    );
}

#[tokio::test(start_paused = true)]
async fn the_change_that_moved_a_link_is_found_among_many_or_not_denied() {
    let net = Net::start().await;
    let pair = net.pair("TOWER-A", "HOUSE-7").await;
    net.link().await;
    let thirty_others = |at: i64| {
        for n in 0..30 {
            let lines = json!({"type": "lines", "lines": ["/ip address ..."]});
            let id = format!("{at}-{n}");
            net.others
                .change(change(&id, "applied", &pair.master, lines, Some((at, at))));
        }
    };
    // It was made before all the others, and was the last to be approved.
    let at = now_ms();
    net.others
        .change(retune("c1", "applied", &pair, 5745, (at + 1, at + 1)));
    thirty_others(at);
    net.tuned(&pair, 5745, "5745").await;
    let moved = net.latest().await;
    assert_eq!(
        (&moved["by"], &moved["change_id"]),
        (&json!("person"), &json!("c1"))
    );

    // Thirty others ran before anybody looked at the read.
    let at = now_ms();
    net.others
        .change(retune("c2", "applied", &pair, 5200, (at, at)));
    let tuned = json!({"frequency_mhz": 5200, "configured_frequency": "5200"});
    net.read_unseen(
        &pair.master,
        &[with(master("wlan1", A), tuned)],
        &[peer("wlan1", B, "HOUSE")],
    );
    std::thread::sleep(Duration::from_millis(2));
    thirty_others(now_ms());
    let moved = net.latest().await;
    assert_eq!(
        (&moved["by"], &moved["note"]),
        (
            &json!("unknown"),
            &json!("more of Nocturne's changes ran on this device at the time than were looked at")
        )
    );
}

#[tokio::test(start_paused = true)]
async fn a_change_is_found_behind_a_full_page_of_later_ones() {
    let net = Net::start().await;
    let pair = net.pair("TOWER-A", "HOUSE-7").await;
    net.link().await;
    // It was made before all the others and approved today.
    let at = now_ms();
    net.others
        .change(retune("c1", "applied", &pair, 5745, (at, at)));
    for n in 0..500 {
        let lines = json!({"type": "lines", "lines": ["/ip address ..."]});
        let id = format!("later-{n}");
        net.others
            .change(change(&id, "applied", &pair.master, lines, Some((1, 2))));
    }
    net.tuned(&pair, 5745, "5745").await;
    let moved = net.latest().await;
    assert_eq!(
        (&moved["by"], &moved["change_id"]),
        (&json!("person"), &json!("c1"))
    );
}

#[tokio::test(start_paused = true)]
async fn what_is_not_known_of_one_move_is_not_passed_on_to_the_next() {
    let net = Net::start().await;
    let first = net.pair("TOWER-A", "HOUSE-7").await.master;
    let second = net.device("TOWER-B").await;
    let on = |mac: &str, mhz: u32| {
        let tuned = json!({"frequency_mhz": mhz, "configured_frequency": mhz.to_string()});
        [with(master("wlan1", mac), tuned)]
    };
    for _ in 0..3 {
        net.read(&second, &on(C, 5180), &[peer("wlan1", D, "barn")])
            .await;
    }
    // Both have moved by the time anybody looks.
    let who_moved = async |mhz: u32| {
        net.read_unseen(&first, &on(A, mhz), &[peer("wlan1", B, "HOUSE")]);
        net.read_unseen(&second, &on(C, mhz), &[peer("wlan1", D, "barn")]);
        let links = net.links().await;
        let by = |link: &Value| {
            link["last_move"]["by"]
                .as_str()
                .expect("a word")
                .to_string()
        };
        links.iter().map(by).collect::<Vec<_>>()
    };
    let locked = || AppError::internal("the database is locked");
    // Which of the two is asked about first is not said, so each fails once.
    net.others.fails(&format!("changes.list {first}"), locked());
    assert_eq!(who_moved(5745).await, ["unknown", "outside"]);
    net.others.works_again(&format!("changes.list {first}"));
    net.others
        .fails(&format!("changes.list {second}"), locked());
    assert_eq!(who_moved(5200).await, ["outside", "unknown"]);
    net.others.works_again(&format!("changes.list {second}"));

    // An engine that does not come back is waited for once.
    net.others.is_stuck("changes.list");
    let began = tokio::time::Instant::now();
    assert_eq!(who_moved(5500).await, ["unknown", "unknown"]);
    assert_eq!(began.elapsed().as_secs(), 10);
}

#[tokio::test(start_paused = true)]
async fn a_read_that_does_not_give_the_address_is_still_of_the_same_radio() {
    let net = Net::start().await;
    let pair = net.pair("TOWER-A", "HOUSE-7").await;
    let nameless = json!({"mac": null, "frequency_mhz": 5500, "configured_frequency": "5180"});
    net.read_radios(&pair.master, &[with(master("wlan1", A), nameless)])
        .await;
    let row = net.links().await.remove(0);
    assert_eq!(
        (&row["state"], &row["frequency_mhz"]),
        (&json!("observing"), &json!(5500))
    );
    assert_eq!(net.latest().await["to_mhz"], 5500);
}

#[tokio::test(start_paused = true)]
async fn a_link_seen_from_its_slave_alone_is_followed_while_it_is_connected() {
    let net = Net::start().await;
    let house = net.device("HOUSE-7").await;
    let ends = json!([{"mac": A, "seen_as": "tower"}, {"device_id": house, "interface": "wlan1"}]);
    net.call("radio.link.save", json!({"ends": ends})).await;
    let at = |mhz: u32| with(slave("wlan1", B, A), json!({"frequency_mhz": mhz}));
    net.read_radios(&house, &[at(5180)]).await;
    let row = net.links().await.remove(0);
    assert_eq!(
        (&row["frequency_mhz"], &row["channel"], &row["control"]),
        (&json!(5180), &json!(null), &json!("slave_only")),
        "a slave has no width of its own"
    );

    // Looking for its master it walks over other people's channels.
    for mhz in [5200, 5220, 5240] {
        let lost = with(at(mhz), json!({"bssid": "00:00:00:00:00:00"}));
        net.read_radios(&house, &[lost]).await;
        let row = net.links().await.remove(0);
        assert_eq!(
            row["frequency_mhz"],
            json!(null),
            "where the link is, is not known"
        );
    }
    assert_eq!(net.history(&row).await.len(), 1);
    net.read_radios(&house, &[at(5745)]).await;
    let moved = net.latest().await;
    assert_eq!(
        (
            &moved["from_mhz"],
            &moved["to_mhz"],
            &moved["to"],
            &moved["by"],
            &moved["note"]
        ),
        (
            &json!(5180),
            &json!(5745),
            &json!(null),
            &json!("unknown"),
            &json!("seen from the slave, which only follows its master")
        )
    );
}

#[tokio::test(start_paused = true)]
async fn nobody_is_named_for_a_move_that_only_the_slave_has_shown() {
    let net = Net::start().await;
    // Its master is a device whose radios cannot be read.
    let of_a_type = json!({"address": "core.example.net", "profile": "cisco_ios"});
    let core = net.add("CORE", of_a_type).await;
    let house = net.device("HOUSE-7").await;
    let ends = json!([
        {"device_id": core, "interface": "radio1", "mac": A},
        {"device_id": house, "interface": "wlan1"},
    ]);
    net.call("radio.link.save", json!({"ends": ends})).await;
    for mhz in [5180, 5745] {
        let on = with(slave("wlan1", B, A), json!({"frequency_mhz": mhz}));
        net.read_radios(&house, &[on]).await;
    }
    let moved = net.latest().await;
    assert_eq!(
        (&moved["from_mhz"], &moved["to_mhz"]),
        (&json!(5180), &json!(5745))
    );
    assert_eq!(
        (&moved["by"], &moved["note"]),
        (
            &json!("unknown"),
            &json!("seen from the slave, which only follows its master")
        ),
        "that a slave's configuration stayed as it was says nothing"
    );
}

#[tokio::test(start_paused = true)]
async fn a_master_that_is_not_read_any_more_does_not_hide_where_its_slave_follows_it() {
    let net = Net::start().await;
    let pair = net.pair("TOWER-A", "HOUSE-7").await;
    net.tuned(&pair, 5180, "5180").await;
    let house_read = async |mhz: u32, master: &str| {
        let on = with(slave("wlan1", B, master), json!({"frequency_mhz": mhz}));
        net.read_radios(&pair.slave, &[on]).await;
        net.links().await[0]["frequency_mhz"].clone()
    };
    // While it has lost its master it walks over other people's channels,
    // however often it is read there.
    for mhz in [5300, 5320, 5300, 5320] {
        assert_eq!(house_read(mhz, "00:00:00:00:00:00").await, 5180);
    }
    // A slave that is connected is read up to twice before its master is,
    // and that one can tell who moved it.
    for _ in 0..2 {
        assert_eq!(house_read(5745, A).await, 5180);
    }
    assert_eq!(net.latest().await["to_mhz"], 5180);
    // Three times, and the master is the one that does not say any more.
    assert_eq!(house_read(5745, A).await, 5745);
    let moved = net.latest().await;
    assert_eq!(
        (
            &moved["from_mhz"],
            &moved["to_mhz"],
            &moved["by"],
            &moved["note"]
        ),
        (
            &json!(5180),
            &json!(5745),
            &json!("unknown"),
            &json!("seen from the slave, which only follows its master")
        )
    );

    // It is read again, and was there all the while: that is no other move,
    // and the next one is its own again.
    net.tuned(&pair, 5745, "5180").await;
    let link = net.link().await;
    assert_eq!(net.history(&link).await.len(), 2);
    net.tuned(&pair, 5500, "5180").await;
    let moved = net.latest().await;
    assert_eq!(
        (&moved["to_mhz"], &moved["by"]),
        (&json!(5500), &json!("device"))
    );
    // What the slave said before that does not count for the next time.
    assert_eq!(house_read(5745, A).await, 5500);
}

#[tokio::test(start_paused = true)]
async fn a_slave_whose_peers_alone_are_read_does_not_say_which_channel_it_is_on() {
    let net = Net::start().await;
    let tower = net.device("TOWER-A").await;
    let house = net.device("HOUSE-7").await;
    // Its own channel was read before its master moved. Since then it names
    // that one again and again, and says nothing of the channel.
    net.read_radios(&house, &[slave("wlan1", B, A)]).await;
    let moved = json!({"frequency_mhz": 5745, "configured_frequency": "5745"});
    net.read_radios(&tower, &[with(master("wlan1", A), moved)])
        .await;
    let named = async || {
        for _ in 0..4 {
            net.read_peers(&house, &[peer("wlan1", A, "TOWER")]).await;
        }
    };
    named().await;
    let ends = json!([
        {"device_id": tower, "interface": "wlan1"},
        {"device_id": house, "interface": "wlan1"},
    ]);
    let link = net.call("radio.link.save", json!({"ends": ends})).await;
    for _ in 0..2 {
        assert_eq!(net.links().await[0]["frequency_mhz"], 5745);
        assert_eq!(net.history(&link).await.len(), 1);
        named().await;
    }
}

#[tokio::test(start_paused = true)]
async fn a_change_of_nocturnes_explains_a_move_that_only_the_slave_has_shown() {
    let net = Net::start().await;
    let pair = net.pair("TOWER-A", "HOUSE-7").await;
    net.tuned(&pair, 5180, "5180").await;
    let ran = (now_ms(), now_ms());
    net.others.change(retune("c1", "applied", &pair, 5745, ran));
    // Its master was not read since.
    for _ in 0..3 {
        let on = with(slave("wlan1", B, A), json!({"frequency_mhz": 5745}));
        net.read_radios(&pair.slave, &[on]).await;
    }
    let moved = net.latest().await;
    assert_eq!(
        (&moved["to_mhz"], &moved["by"], &moved["change_id"]),
        (&json!(5745), &json!("person"), &json!("c1"))
    );
}

#[tokio::test(start_paused = true)]
async fn what_a_slave_is_set_to_says_nothing_about_who_moved_its_master() {
    let net = Net::start().await;
    let tower = net.device("TOWER-A").await;
    let house = net.device("HOUSE-7").await;
    let pair = Pair {
        master: tower.clone(),
        slave: house.clone(),
    };
    // The link is seen from its slave first. That one was set to something
    // else once, and follows its master all the same.
    let ends = json!([
        {"device_id": tower, "interface": "wlan1", "mac": A},
        {"device_id": house, "interface": "wlan1"},
    ]);
    net.call("radio.link.save", json!({"ends": ends})).await;
    let set = json!({"configured_frequency": "5660", "configured_width": "20/40mhz-Ce"});
    net.read_radios(&house, &[with(slave("wlan1", B, A), set)])
        .await;
    assert_eq!(net.links().await[0]["frequency_mhz"], 5180);
    net.tuned(&pair, 5180, "5180").await;
    // The master dodges a radar.
    net.tuned(&pair, 5500, "5180").await;
    let moved = net.latest().await;
    assert_eq!(
        (&moved["from_mhz"], &moved["to_mhz"], &moved["by"]),
        (&json!(5180), &json!(5500), &json!("device"))
    );
}

#[tokio::test(start_paused = true)]
async fn a_master_that_is_off_or_is_none_any_more_is_on_no_channel() {
    let net = Net::start().await;
    let pair = net.pair("TOWER-A", "HOUSE-7").await;
    net.link().await;
    for no_master in [
        json!({"enabled": false}),
        json!({"role": "slave", "mode": "station-bridge", "bssid": C}),
    ] {
        let elsewhere = json!({"frequency_mhz": 5300, "configured_frequency": "5300"});
        let radio = with(with(master("wlan1", A), elsewhere), no_master.clone());
        net.read_radios(&pair.master, &[radio]).await;
        // Its slave was read before that, and said that it was connected.
        let row = net.links().await.remove(0);
        assert_eq!(row["frequency_mhz"], json!(null), "{no_master}");
        assert_eq!(net.history(&row).await.len(), 1, "{no_master}");
    }
}

#[tokio::test(start_paused = true)]
async fn what_one_end_said_before_the_other_was_heard_is_not_where_the_link_is() {
    let net = Net::start().await;
    let pair = net.pair("TOWER-A", "HOUSE-7").await;
    net.link().await;
    // The master moved after its slave was read, and has left since.
    net.tuned(&pair, 5745, "5745").await;
    net.call("devices.delete", json!({"ids": [pair.master]}))
        .await;
    let row = net.links().await.remove(0);
    assert_eq!(row["frequency_mhz"], json!(null), "the slave's 5180 is old");
    assert_eq!(net.history(&row).await.len(), 2, "and no way back");
    let on = |mhz: u32| with(slave("wlan1", B, A), json!({"frequency_mhz": mhz}));
    net.read_radios(&pair.slave, &[on(5300)]).await;
    assert_eq!(net.links().await[0]["frequency_mhz"], 5300);
    assert_eq!(net.latest().await["to_mhz"], 5300);

    // The other way round: a person says which device the master is, and that
    // was read before the slave was. It does not give its address, so nobody
    // knew.
    let net = Net::start().await;
    let tower = net.device("TOWER-A").await;
    let house = net.device("HOUSE-7").await;
    let nameless = json!({"mac": null, "frequency_mhz": 5745});
    net.read_radios(&tower, &[with(master("wlan1", A), nameless)])
        .await;
    let slave_end = json!({"device_id": house, "interface": "wlan1"});
    let ends = json!([{"mac": A}, slave_end]);
    let made = net.call("radio.link.save", json!({"ends": ends})).await;
    net.read_radios(&house, &[on(5180)]).await;
    let ends = json!([{"device_id": tower, "interface": "wlan1", "mac": A}, slave_end]);
    let named = json!({"id": made["id"], "ends": ends});
    net.call("radio.link.save", named).await;
    let row = net.links().await.remove(0);
    assert_eq!(row["master"]["device_id"], json!(tower));
    assert_eq!(row["frequency_mhz"], 5180);
    assert_eq!(net.history(&row).await.len(), 1);
}

#[tokio::test(start_paused = true)]
async fn another_width_is_a_move_and_one_that_was_not_read_is_not() {
    let net = Net::start().await;
    let pair = net.pair("TOWER-A", "HOUSE-7").await;
    let link = net.link().await;
    let wide = async |width: Value, configured: Value| {
        let radio = json!({"width_mhz": width, "configured_width": configured});
        net.read_radios(&pair.master, &[with(master("wlan1", A), radio)])
            .await;
    };
    wide(json!(null), json!(null)).await;
    assert_eq!(net.history(&link).await.len(), 1);
    // Set, and taken up a read later.
    wide(json!(20), json!("20/40mhz-ce")).await;
    assert_eq!(net.history(&link).await.len(), 1);
    wide(json!(40), json!("20/40mhz-ce")).await;
    let moved = net.latest().await;
    assert_eq!(
        (&moved["from"], &moved["to"], &moved["by"]),
        (&channel(5180, 20), &channel(5180, 40), &json!("outside"))
    );

    // Nor does it keep a frequency that moved while the configured one
    // stayed from having moved by itself.
    let radar = json!({"frequency_mhz": 5500, "width_mhz": null, "configured_width": null});
    net.read_radios(&pair.master, &[with(master("wlan1", A), radar)])
        .await;
    assert_eq!(net.latest().await["by"], "device");
}

#[tokio::test(start_paused = true)]
async fn a_history_is_given_in_pages_newest_first() {
    let net = Net::start().await;
    let pair = net.pair("TOWER-A", "HOUSE-7").await;
    let link = net.link().await;
    for mhz in [5200, 5220, 5240, 5260] {
        net.tuned(&pair, mhz, "auto").await;
        net.list().await;
    }
    let mhz = |page: &Value| -> Vec<i64> {
        let rows = page["rows"].as_array().expect("rows").iter();
        rows.map(|row| row["to_mhz"].as_i64().expect("MHz"))
            .collect()
    };
    let ask = async |params: Value| {
        let params = with(params, json!({"link_id": link["id"]}));
        net.call("radio.history", params).await
    };
    let whole = ask(json!({})).await;
    assert_eq!(mhz(&whole), [5260, 5240, 5220, 5200, 5180]);
    assert_eq!(whole["next_cursor"], json!(null));
    let first = ask(json!({"limit": 3})).await;
    assert_eq!(mhz(&first), [5260, 5240, 5220]);
    let second = ask(json!({"limit": 3, "cursor": first["next_cursor"]})).await;
    assert_eq!(mhz(&second), [5200, 5180]);
    assert_eq!(second["next_cursor"], json!(null));
    assert_eq!(mhz(&ask(json!({"limit": 0})).await), [5260]);
    let refused = net
        .refused("radio.history", json!({"link_id": "nowhere"}))
        .await;
    assert_eq!(refused.code, "not_found");
}

#[tokio::test(start_paused = true)]
async fn the_oldest_moves_go_when_there_are_more_than_a_thousand() {
    let net = Net::start().await;
    let pair = net.pair("TOWER-A", "HOUSE-7").await;
    let link = net.link().await;
    let collection = format!("radio.moves.{}", link["id"].as_str().expect("an id"));
    let store = net.app.store();
    // Before the first row of the link's own.
    let id = |number: u32| format!("-{number:012}");
    for number in 0..1_000 {
        let row = json!({"id": id(number), "at": number, "to_mhz": 5180, "by": "device"});
        store.put(&collection, &id(number), &row).expect("stored");
    }
    // One was there already, and this is one more.
    net.tuned(&pair, 5500, "5180").await;
    assert_eq!(store.count(&collection).expect("counted"), 1_000);
    let mut page = net
        .call(
            "radio.history",
            json!({"link_id": link["id"], "limit": 500}),
        )
        .await;
    assert_eq!(rows(&page)[0]["to_mhz"], 5500);
    page = net
        .call(
            "radio.history",
            json!({"link_id": link["id"], "limit": 500, "cursor": page["next_cursor"]}),
        )
        .await;
    assert_eq!(page["next_cursor"], json!(null));
    assert_eq!(
        rows(&page).last().expect("a row")["at"],
        2,
        "0 and 1 are gone"
    );
}

#[tokio::test(start_paused = true)]
async fn a_stored_move_this_version_cannot_read_is_said_and_stops_nothing() {
    let net = Net::start().await;
    let pair = net.pair("TOWER-A", "HOUSE-7").await;
    let link = net.link().await;
    let collection = format!("radio.moves.{}", link["id"].as_str().expect("an id"));
    let row = json!({"id": "0-from-the-future", "to_mhz": "north"});
    net.app
        .store()
        .put(&collection, "0-from-the-future", &row)
        .expect("stored");
    net.tuned(&pair, 5500, "5180").await;
    assert_eq!(net.links().await[0]["last_move"]["to_mhz"], 5500);
    let latest = net
        .call("radio.history", json!({"link_id": link["id"], "limit": 2}))
        .await;
    assert_eq!(rows(&latest).len(), 2, "those it can read");
    let refused = net
        .refused("radio.history", json!({"link_id": link["id"]}))
        .await;
    assert!(
        refused
            .message
            .contains("`0-from-the-future` cannot be read"),
        "{refused:?}"
    );
    net.call("radio.link.delete", json!({"id": link["id"]}))
        .await;
    assert_eq!(net.app.store().count(&collection).expect("counted"), 0);
}

#[tokio::test]
async fn a_move_while_nocturne_was_closed_is_found_when_it_starts() {
    let dir = tempfile::tempdir().expect("a data directory");
    let net = Net::on(dir.path()).await;
    let pair = net.pair("TOWER-A", "HOUSE-7").await;
    let link = net.link().await;
    let left = crash_copy(dir.path());
    let again = Net::on(left.path()).await;
    // The first read of the new start is on another channel.
    again.tuned(&pair, 5500, "5180").await;
    let rows = again.history(&link).await;
    assert_eq!(rows.len(), 2);
    assert_eq!(
        (&rows[0]["from_mhz"], &rows[0]["to_mhz"], &rows[0]["by"]),
        (&json!(5180), &json!(5500), &json!("device"))
    );
    again
        .read_peers(&pair.master, &[peer("wlan1", B, "HOUSE")])
        .await;
    assert_eq!(again.history(&link).await.len(), 2);
}

#[tokio::test(start_paused = true)]
async fn who_moved_a_link_is_in_the_list_after_a_restart_as_well() {
    let dir = tempfile::tempdir().expect("a data directory");
    let net = Net::on(dir.path()).await;
    let pair = net.pair("TOWER-A", "HOUSE-7").await;
    net.tuned(&pair, 5500, "5180").await;
    let moved = net.links().await[0]["last_move"].clone();
    assert_eq!(
        (&moved["to_mhz"], &moved["by"]),
        (&json!(5500), &json!("device"))
    );
    let left = crash_copy(dir.path());
    let again = Net::on(left.path()).await;
    assert_eq!(again.links().await[0]["last_move"], moved);
}

#[tokio::test(start_paused = true)]
async fn a_move_that_is_found_again_after_a_stop_is_listed_once() {
    let dir = tempfile::tempdir().expect("a data directory");
    let net = Net::on(dir.path()).await;
    let pair = net.pair("TOWER-A", "HOUSE-7").await;
    let link = net.link().await;
    let id = link["id"].as_str().expect("an id");
    let store = net.app.store();
    let before = store.get::<Value>("radio.links", id).expect("it is read");
    let before = before.expect("it is stored");
    net.tuned(&pair, 5500, "5180").await;
    // It is written down, and Nocturne stops before the link remembers it.
    store.put("radio.links", id, &before).expect("stored");
    let left = crash_copy(dir.path());
    let again = Net::on(left.path()).await;
    let rows = again.history(&link).await;
    let way: Vec<_> = rows
        .iter()
        .map(|row| (&row["to_mhz"], &row["by"]))
        .collect();
    assert_eq!(
        way,
        [
            (&json!(5500), &json!("device")),
            (&json!(5180), &json!("unknown")),
        ]
    );
    assert_eq!(again.links().await[0]["last_move"], rows[0]);
}

/// What Nocturne leaves behind on a machine whose clock was an hour ahead
/// until this instant: all that is stored of the one link is dated by it.
fn an_hour_ahead(dir: &std::path::Path, net: &Net, link: &Value) -> tempfile::TempDir {
    let hour = 3_600_000;
    let later = |at: &Value| json!(at.as_i64().expect("a time") + hour);
    let store = net.app.store();
    let id = link["id"].as_str().expect("an id");
    let mut kept: Value = store.require("radio.links", id, "the link").expect("it");
    for at in ["since", "last"] {
        kept["on"][at] = later(&kept["on"][at]);
    }
    kept["last_move"]["at"] = later(&kept["last_move"]["at"]);
    store.put("radio.links", id, &kept).expect("stored");
    let moves = format!("radio.moves.{id}");
    for mut row in store.list::<Value>(&moves).expect("its history") {
        row["at"] = later(&row["at"]);
        let id = row["id"].as_str().expect("an id").to_string();
        store.put(&moves, &id, &row).expect("stored");
    }
    crash_copy(dir)
}

#[tokio::test(start_paused = true)]
async fn what_was_seen_last_is_listed_first_by_a_clock_that_was_put_back_as_well() {
    let dir = tempfile::tempdir().expect("a data directory");
    let net = Net::on(dir.path()).await;
    let pair = net.pair("TOWER-A", "HOUSE-7").await;
    net.tuned(&pair, 5500, "5180").await;
    let link = net.link().await;
    let left = an_hour_ahead(dir.path(), &net, &link);
    let again = Net::on(left.path()).await;
    // Seen where it was by the clock as it is now, and then moved.
    again.tuned(&pair, 5500, "5180").await;
    let began = now_ms();
    let own = retune("c1", "applied", &pair, 5745, (began, now_ms()));
    again.others.change(own);
    again.tuned(&pair, 5745, "5745").await;

    let rows = again.history(&link).await;
    let way: Vec<_> = rows.iter().map(|row| &row["to_mhz"]).collect();
    assert_eq!(way, [&json!(5745), &json!(5500), &json!(5180)]);
    let read_at = &again.detail(&link).await["ends"][0]["read_at"];
    assert_eq!(rows[0]["at"], *read_at, "the time is that of the read");
    assert!(rows[0]["at"].as_i64() < rows[1]["at"].as_i64());
    assert_eq!(again.links().await[0]["last_move"], rows[0]);
    assert_eq!(
        (&rows[0]["by"], &rows[0]["change_id"]),
        (&json!("person"), &json!("c1")),
        "a change by the clock as it is now is not overlooked"
    );
    // The pages go by the same order.
    let page = json!({"link_id": link["id"], "limit": 1});
    let first = again.call("radio.history", page.clone()).await;
    let next = with(page, json!({"cursor": first["next_cursor"]}));
    let second = again.call("radio.history", next).await;
    assert_eq!(second["rows"][0], rows[1]);
}

#[tokio::test(start_paused = true)]
async fn nobody_is_named_for_a_move_while_the_clock_was_put_back() {
    let dir = tempfile::tempdir().expect("a data directory");
    let net = Net::on(dir.path()).await;
    let pair = net.pair("TOWER-A", "HOUSE-7").await;
    let link = net.link().await;
    let set = json!({"frequency_mhz": 5745, "configured_frequency": "5745"});
    let radios = [with(master("wlan1", A), set)];
    net.read_unseen(&pair.master, &radios, &[peer("wlan1", B, "HOUSE")]);
    let left = an_hour_ahead(dir.path(), &net, &link);
    let again = Net::on(left.path()).await;
    let moved = again.latest().await;
    assert_eq!(
        (&moved["to_mhz"], &moved["by"], &moved["note"]),
        (
            &json!(5745),
            &json!("unknown"),
            &json!("the clock of this machine was put back between the two reads that show it")
        )
    );
}

#[tokio::test(start_paused = true)]
async fn a_move_nobody_had_explained_when_nocturne_stopped_says_so() {
    let dir = tempfile::tempdir().expect("a data directory");
    let net = Net::on(dir.path()).await;
    let pair = net.pair("TOWER-A", "HOUSE-7").await;
    let link = net.link().await;
    net.others.is_stuck("changes.list");
    let elsewhere = json!({"frequency_mhz": 5745, "configured_frequency": "5745"});
    net.read_unseen(
        &pair.master,
        &[with(master("wlan1", A), elsewhere)],
        &[peer("wlan1", B, "HOUSE")],
    );
    let asked = net.app.rpc("radio.links", json!({}));
    let asked = tokio::time::timeout(Duration::from_secs(1), asked).await;
    assert!(asked.is_err(), "it waits for the change engine");

    let left = crash_copy(dir.path());
    let again = Net::on(left.path()).await;
    let rows = again.history(&link).await;
    assert_eq!(rows.len(), 2);
    assert_eq!(
        (&rows[0]["from_mhz"], &rows[0]["to_mhz"]),
        (&json!(5180), &json!(5745))
    );
    assert_eq!(
        (&rows[0]["by"], &rows[0]["note"]),
        (
            &json!("unknown"),
            &json!("Nocturne stopped before it had worked out who moved it")
        )
    );
}
