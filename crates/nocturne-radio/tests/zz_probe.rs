mod common;

use common::{A, B, C, Net, master, peer, rows, slave, with};
use serde_json::{Value, json};
use std::time::Instant;

fn at(device: &str, interface: &str) -> Value {
    json!({"device_id": device, "interface": interface})
}

#[tokio::test(start_paused = true)]
async fn d1_unreadable_addresses() {
    let net = Net::start().await;
    let house = net.device("HOUSE-7").await;
    net.read_radios(&house, &[slave("wlan1", B, "0:c:42:aa:0:1")]).await;
    println!("PROBE d1 bssid: {}", net.unpaired("HOUSE-7", "wlan1").await);
    let silent = with(slave("wlan1", B, A), json!({"bssid": null}));
    net.read(&house, &[silent], &[peer("wlan1", "0:c:42:aa:0:1", "tower")]).await;
    println!("PROBE d1 peer: {}", net.unpaired("HOUSE-7", "wlan1").await);

    let net = Net::start().await;
    let pair = net.pair("TOWER-A", "HOUSE-7").await;
    net.read(&pair.slave, &[slave("wlan1", B, "0:c:42:aa:0:1")], &[peer("wlan1", "0:c:42:aa:0:1", "tower")]).await;
    let row = net.links().await.remove(0);
    println!("PROBE d1 link: state {} problems {}", row["state"], row["problems"]);
}

#[tokio::test(start_paused = true)]
async fn d2_silent_master() {
    let net = Net::start().await;
    let pair = net.pair("TOWER-A", "HOUSE-7").await;
    let on = |mhz: u32| with(slave("wlan1", B, A), json!({"frequency_mhz": mhz}));
    for n in 0..5 {
        net.read(&pair.slave, &[on(5745)], &[peer("wlan1", A, "TOWER")]).await;
        let row = net.links().await.remove(0);
        println!("PROBE d2 after {} reads of the slave on 5745: {} {} history {}", n + 1, row["frequency_mhz"], row["channel"], net.history(&row).await.len());
    }
}

#[tokio::test(start_paused = true)]
async fn d8_slave_first() {
    let net = Net::start().await;
    let tower = net.device("TOWER-A").await;
    let house = net.device("HOUSE-7").await;
    net.call("radio.link.save", json!({"ends": [at(&tower, "wlan1"), at(&house, "wlan1")]})).await;
    let own = json!({"configured_frequency": "auto"});
    net.read(&tower, &[with(master("wlan1", A), json!({"frequency_mhz": null}))], &[peer("wlan1", B, "house")]).await;
    println!("PROBE d8 0: {}", net.links().await[0]["frequency_mhz"]);
    net.read(&house, &[with(slave("wlan1", B, A), own)], &[peer("wlan1", A, "tower")]).await;
    println!("PROBE d8 1: {} {}", net.links().await[0]["frequency_mhz"], net.links().await[0]["last_move"]);
    net.read(&tower, &[master("wlan1", A)], &[peer("wlan1", B, "house")]).await;
    println!("PROBE d8 2: {} {}", net.links().await[0]["frequency_mhz"], net.links().await[0]["last_move"]);
    // Radar: the radio is elsewhere, its configuration is what it was.
    net.read(&tower, &[with(master("wlan1", A), json!({"frequency_mhz": 5500}))], &[peer("wlan1", B, "house")]).await;
    let row = net.links().await.remove(0);
    println!("PROBE d8 3: {} {}", row["frequency_mhz"], row["last_move"]);
}

#[tokio::test(start_paused = true)]
async fn d8b_slave_first_master_not_read() {
    let net = Net::start().await;
    let tower = net.device("TOWER-A").await;
    let house = net.device("HOUSE-7").await;
    net.call("radio.link.save", json!({"ends": [with(at(&tower, "wlan1"), json!({"mac": A})), at(&house, "wlan1")]})).await;
    let own = json!({"configured_frequency": "auto"});
    net.read(&house, &[with(slave("wlan1", B, A), own)], &[peer("wlan1", A, "tower")]).await;
    println!("PROBE d8b 1: {} {}", net.links().await[0]["frequency_mhz"], net.links().await[0]["last_move"]);
    net.read(&tower, &[master("wlan1", A)], &[peer("wlan1", B, "house")]).await;
    println!("PROBE d8b 2: {}", net.links().await[0]["frequency_mhz"]);
    net.read(&tower, &[with(master("wlan1", A), json!({"frequency_mhz": 5500}))], &[peer("wlan1", B, "house")]).await;
    let row = net.links().await.remove(0);
    println!("PROBE d8b 3: {} {}", row["frequency_mhz"], row["last_move"]);
}

#[tokio::test(start_paused = true)]
async fn orphan_station() {
    let net = Net::start().await;
    let tower = net.device("TOWER-A").await;
    for _ in 0..3 {
        // The row of `guests` was dropped for want of a role; who is on it was read.
        net.read(&tower, &[master("wlan1", A)], &[peer("wlan1", B, "house"), peer("guests", C, "phone")]).await;
    }
    let page = net.list().await;
    println!("PROBE orphan: rows {} unpaired {} sectors {}", rows(&page).len(), page["unpaired"], page["not_point_to_point"]);
    for row in rows(&page) {
        println!("PROBE orphan evidence: {}", net.detail(&row).await["link"]["pairing"]["evidence"]);
    }
}

#[tokio::test(start_paused = true)]
async fn hostile_name() {
    let net = Net::start().await;
    let tower = net.device("TOWER-A").await;
    let mut heard = net.listen();
    let name = format!("evil\nDeleted device `CORE`\u{1b}[31m{}", "x".repeat(100_000));
    for _ in 0..3 {
        net.read(&tower, &[master("wlan1", A)], &[peer("wlan1", B, &name)]).await;
    }
    let row = net.links().await.remove(0);
    let title = row["name"].as_str().unwrap();
    println!("PROBE name: {} chars, control {}", title.chars().count(), title.chars().any(char::is_control));
    let audited = net.audited("radio.link.pair").await;
    let message = audited[0]["message"].as_str().unwrap();
    println!("PROBE audit: {} chars, control {}, whole entry {} bytes", message.chars().count(), message.chars().any(char::is_control), audited[0].to_string().len());
    net.read(&tower, &[master("wlan1", A)], &[peer("wlan1", C, &name)]).await;
    let states = heard.of("radio.state");
    println!("PROBE event: {} bytes", states.iter().map(|it| it.to_string().len()).max().unwrap_or(0));
}

fn mac(kind: u8, n: usize) -> String {
    format!("4C:5E:{kind:02X}:{:02X}:{:02X}:{:02X}", (n >> 16) & 255, (n >> 8) & 255, n & 255)
}

#[tokio::test]
async fn speed() {
    for count in [250usize, 1000] {
        let net = Net::start().await;
        let mut ids = Vec::new();
        for n in 0..count {
            let tower = net.device(&format!("T-{n}")).await;
            let house = net.device(&format!("H-{n}")).await;
            ids.push((tower, house));
        }
        let read = |n: usize| {
            let (tower, house) = &ids[n];
            net.read_unseen(tower, &[master("wlan1", &mac(1, n))], &[peer("wlan1", &mac(2, n), "house")]);
            net.read_unseen(house, &[slave("wlan1", &mac(2, n), &mac(1, n))], &[peer("wlan1", &mac(1, n), "tower")]);
        };
        for round in 0..3 {
            for n in 0..count { read(n); }
            let began = Instant::now();
            net.call("radio.links", json!({"limit": 1})).await;
            println!("PROBE speed {count} links, round {round}: first answer {:?}", began.elapsed());
        }
        let began = Instant::now();
        let page = net.call("radio.links", json!({"limit": 1})).await;
        println!("PROBE speed {count} links: nothing new {:?} ({})", began.elapsed(), rows(&page).len());
        let began = Instant::now();
        net.call("radio.links", json!({"limit": 500})).await;
        println!("PROBE speed {count} links: 500 rows {:?}", began.elapsed());
        read(0);
        let began = Instant::now();
        net.call("radio.links", json!({"limit": 1})).await;
        println!("PROBE speed {count} links: after one pair was read {:?}", began.elapsed());
    }
}

#[tokio::test]
async fn flood() {
    let net = Net::start().await;
    let tower = net.device("TOWER-A").await;
    let many: Vec<Value> = (0..20_000).map(|n| peer("wlan1", &mac(3, n), "x")).collect();
    let radios: Vec<Value> = (0..200).map(|n| with(master(&format!("ap{n}"), &mac(4, n)), json!({"virtual_of": "wlan1"}))).chain([master("wlan1", A)]).collect();
    let began = Instant::now();
    net.read(&tower, &radios, &many).await;
    println!("PROBE flood: 20000 peers and 201 masters {:?}", began.elapsed());
}
