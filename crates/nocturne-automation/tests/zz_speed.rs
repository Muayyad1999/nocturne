mod common;
use nocturne_automation::db;
use nocturne_automation::model::*;
use serde_json::json;
use std::time::Instant;

fn config(mb: usize, seed: usize) -> String {
    let mut out = String::new();
    let mut i = seed;
    while out.len() < mb * 1_000_000 {
        out.push_str(&format!("interface GigabitEthernet{}/0/{}\n description user port {}\n switchport access vlan {}\n switchport mode access\n spanning-tree portfast\n ip address 10.{}.{}.1 255.255.255.0\n!\n", i % 9, i % 48, i, i % 4000, i % 200, i % 250));
        if i % 50 == 0 { out.push_str(&format!("username op{} privilege 15 secret 9 $9$abc{}defghijk\nsnmp-server community Comm-{}-x RO\n", i, i, i % 700)); }
        i += 1;
    }
    out
}
fn iface(mb: usize) -> String {
    let mut out = String::new(); let mut i = 0;
    while out.len() < mb * 1_000_000 { out.push_str(&format!("GigabitEthernet1/0/{i} is up, line protocol is up (connected)\n  Hardware is Gigabit Ethernet, address is 00aa.bbcc.{:04x} (bia 00aa.bbcc.{:04x})\n  5 minute input rate {i} bits/sec, 12 packets/sec\n     {i} packets input, 123456 bytes, 0 no buffer\n", i%65536, i%65536)); i += 1; }
    out
}

#[tokio::test(flavor = "multi_thread")]
async fn speed() {
    let names: Vec<String> = (0..50).map(|i| format!("SW{i}")).collect();
    let names: Vec<&str> = names.iter().map(String::as_str).collect();
    let lab = common::lab(&names).await;
    for id in lab.ids() { lab.app.rpc("devices.update", json!({"id": id, "profile": "cisco_ios"})).await.unwrap(); }
    let one = |id: String, text: String| DeviceResult { device_id: id, name: "x".into(), outputs: vec![CommandResult { command: "show run".into(), output: text, ..Default::default() }], ..Default::default() };
    let ids = lab.ids();
    let many: Vec<DeviceResult> = ids.iter().enumerate().map(|(n, id)| { let mut t = config(1, n*1000); t.truncate(100_000); one(id.clone(), t) }).collect();
    let small: Vec<DeviceResult> = ids.iter().enumerate().map(|(n, id)| { let mut t = config(1, n*1000); t.truncate(4_000); one(id.clone(), t) }).collect();
    for (what, results) in [("one config 5MB", vec![one(ids[0].clone(), config(5, 1))]), ("one iface 5MB", vec![one(ids[0].clone(), iface(5))]), ("50 x 100KB", many), ("50 x 4KB", small)] {
        let run = Run { id: what.into(), ..Default::default() };
        db::save_run(&lab.app, &run).unwrap(); db::save_results(&lab.app, what, &results).unwrap();
        for round in 0..3 {
            let t = Instant::now();
            let old = json!({"run": db::get_run(&lab.app, what).unwrap(), "results": db::results(&lab.app, what).unwrap()});
            let s = serde_json::to_string(&old).unwrap();
            let before = t.elapsed();
            let t = Instant::now();
            let new = lab.app.rpc("runner.get", json!({"run_id": what})).await.unwrap();
            let s2 = serde_json::to_string(&new).unwrap();
            let after = t.elapsed();
            let t = Instant::now();
            lab.app.rpc("runner.runs", json!({})).await.unwrap();
            println!("SPEED {what} round {round}: before {before:?} after {after:?} hidden {} len {} {} runs {:?}", new["hidden"], s.len(), s2.len(), t.elapsed());
        }
    }
}
