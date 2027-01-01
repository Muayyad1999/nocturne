mod common;
use common::*;
use nocturne_drivers::hier::{self, ConfigTree, Syntax};
use serde_json::{Value, json};

#[tokio::test]
async fn probe() {
    let Ok(path) = std::env::var("PROBE") else { return };
    let cases: Vec<Value> = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let lab = lab(&["SW1"]).await;
    let id = lab.id("SW1");
    for case in cases {
        let config = case["config"].as_str().unwrap().to_string();
        load(&lab, "SW1", &config);
        if case["apply"].is_null() {
            lab.fake("SW1").with(|state| {
                state.outputs.insert("show running-config".into(), config.clone())
            });
        }
        if let Some(profile) = case["profile"].as_str() {
            lab.app.rpc("devices.update", json!({"id": id, "profile": profile})).await.unwrap();
        }
        else { lab.app.rpc("devices.update", json!({"id": id, "profile": VERIFIED_PROFILE})).await.unwrap(); }
        let intent = if case["lines"].is_array() {
            json!({"type": "lines", "lines": case["lines"]})
        } else {
            json!({"type": "intended", "exact": case["exact"].as_bool().unwrap_or(false), "config": case["intended"]})
        };
        println!("=================== {} {}", case["name"], case["lines"]);
        let start = std::time::Instant::now();
        match lab.app.rpc("changes.preview", json!({"device_id": id, "intent": intent})).await {
            Ok(plan) => {
                for key in ["commands", "rollback", "written", "warnings", "risk", "protected_hits", "guard"] {
                    if case["brief"].is_null() || key == "commands" { println!("  {key}: {}", plan[key]); }
                }
                if case["diff"].is_string() { println!("{:#}", plan["diff"]); }
            }
            Err(e) => println!("  ERROR {} {}\n  {}", e.code, e.message, e.details.map(|d| d.to_string()).unwrap_or_default()),
        }
        if start.elapsed().as_millis() > 1500 { println!("  TOOK {:?}", start.elapsed()); }
    }
}


/// Every line by itself behind `open` (and `exit`): which are refused, and which are unknown.
#[tokio::test]
async fn sweep() {
    let Ok(path) = std::env::var("SWEEP") else { return };
    let cases: Vec<Value> = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    let lab = lab(&["SW1"]).await;
    let id = lab.id("SW1");
    for case in cases {
        let config = case["config"].as_str().unwrap().to_string();
        load(&lab, "SW1", &config);
        lab.fake("SW1").with(|state| state.outputs.insert("show running-config".into(), config.clone()));
        let profile = case["profile"].as_str().unwrap_or(VERIFIED_PROFILE);
        lab.app.rpc("devices.update", json!({"id": id, "profile": profile})).await.unwrap();
        for line in case["lines"].as_array().unwrap() {
            let mut lines: Vec<Value> = case["open"].as_array().cloned().unwrap_or_default();
            lines.push(line.clone());
            let intent = json!({"type": "lines", "lines": lines});
            match lab.app.rpc("changes.preview", json!({"device_id": id, "intent": intent})).await {
                Ok(plan) => if case["all"].is_boolean() || plan["written"] != json!([]) {
                    println!("{} | {line} | {} | {}", case["open"], plan["commands"], plan["risk"]["reasons"]);
                },
                Err(e) => println!("{} | {line} | ERROR {}", case["open"], e.message),
            }
        }
    }
}

struct Rng(u64);
impl Rng {
    fn below(&mut self, limit: u64) -> u64 {
        let mut x = self.0;
        x ^= x >> 12; x ^= x << 25; x ^= x >> 27;
        self.0 = x;
        (x.wrapping_mul(0x2545_f491_4f6c_dd1d) >> 8) % limit.max(1)
    }
    fn chance(&mut self, p: u64) -> bool { self.below(100) < p }
}

fn random(rng: &mut Rng) -> String {
    let mut out = String::from("hostname R1\n");
    let entry = |rng: &mut Rng| match rng.below(6) {
        0 => "deny ip any any".to_string(),
        1 => "deny ip any any log".to_string(),
        2 => format!("remark r{}", rng.below(2)),
        n => format!("permit tcp any any eq {}", n * 11 + rng.below(3)),
    };
    for vlan in [10, 20, 30] { if rng.chance(50) { out += &format!("vlan {vlan}\n"); if rng.chance(50) { out += &format!(" name V{}\n", rng.below(3)); } } }
    for port in 1..=3 {
        out += &format!("interface GigabitEthernet0/{port}\n");
        if rng.chance(50) { out += &format!(" description d{}\n", rng.below(3)); }
        if rng.chance(40) { out += " shutdown\n"; }
        if rng.chance(40) { out += &format!(" ip address 10.{port}.0.{} 255.255.255.0\n", rng.below(2) + 1); }
        if rng.chance(30) { out += " ip access-group WEB in\n"; }
    }
    for n in [99, 5] { if rng.chance(60) { out += &format!("interface Vlan{n}\n ip address 10.0.{n}.1 255.255.255.0\n"); } }
    for n in [1, 2] { if rng.chance(60) { out += &format!("interface GigabitEthernet0/1.{n}\n encapsulation dot1Q {}\n", n + rng.below(2)); } }
    for p in [1, 2] { if rng.chance(50) { out += &format!("router ospf {p}\n"); for i in [1, 2, 3] { if rng.chance(50) { out += &format!(" passive-interface GigabitEthernet0/{i}\n"); } } if rng.chance(70) { out += " network 10.0.0.0 0.255.255.255 area 0\n"; } } }
    for list in ["WEB", "120"] { if rng.chance(75) { out += &format!("ip access-list extended {list}\n"); let mut seen: Vec<String> = Vec::new(); for _ in 0..rng.below(5) + 1 { let e = entry(rng); if !seen.contains(&e) { out += &format!(" {e}\n"); seen.push(e); } } } }
    for list in [101, 102] { if rng.chance(75) { let mut seen: Vec<String> = Vec::new(); for _ in 0..rng.below(5) + 1 { let e = entry(rng); if !seen.contains(&e) { out += &format!("access-list {list} {e}\n"); seen.push(e); } } } }
    for n in [10, 20, 30] { if rng.chance(50) { out += &format!("route-map RM {} {n}\n", if rng.chance(50) { "permit" } else { "deny" }); if rng.chance(60) { out += &format!(" match ip address {}\n", 101 + rng.below(2)); } if rng.chance(40) { out += &format!(" set metric {}\n", rng.below(3)); } } }
    for s in [1, 2] { if rng.chance(50) { for i in 1..=3 { if rng.chance(40) { out += &format!("monitor session {s} source interface Gi0/{i}\n"); } } } }
    if rng.chance(50) { out += "ip route 0.0.0.0 0.0.0.0 GigabitEthernet0/2\n"; }
    out += "line vty 0 4\n"; if rng.chance(50) { out += " transport input ssh\n"; }
    out += "line vty 5 15\n"; if rng.chance(50) { out += " exec-timeout 5 0\n"; }
    out
}

#[test]
fn fuzz() {
    let Ok(rounds) = std::env::var("FUZZ") else { return };
    let mut rng = Rng(0xfeed_1234_abcd_0777);
    let mut bad = 0;
    for round in 0..rounds.parse::<u32>().unwrap() {
        let (a, b) = (random(&mut rng), random(&mut rng));
        let there = hier::remediate(&a, &b, Syntax::Ios);
        let (tree, _) = nocturne_changes::plan::predict(&a, &there.commands, Syntax::Ios);
        let left = nocturne_changes::compare::differences(&ConfigTree::parse(&b, Syntax::Ios), &tree);
        let lists = |t: &ConfigTree| -> Vec<String> { let mut v: Vec<String> = t.render().lines().filter(|l| l.starts_with("access-list ")).map(String::from).collect(); v.sort_by_key(|l| l.split(' ').nth(1).unwrap().to_string()); v };
        let named = |t: &ConfigTree| -> Vec<Vec<String>> { let mut v: Vec<Vec<String>> = t.roots.iter().filter(|n| n.text.starts_with("ip access-list")).map(|n| std::iter::once(n.text.clone()).chain(n.children.iter().map(|c| c.text.clone())).collect()).collect(); v.sort(); v };
        let want = ConfigTree::parse(&b, Syntax::Ios);
        let order = lists(&tree) == lists(&want) && named(&tree) == named(&want);
        // nothing that B has is removed on the way, unless a list is rebuilt
        let took: Vec<&String> = there.commands.iter().filter(|c| c.starts_with("default interface") || c.starts_with("no ") && b.lines().any(|l| l == &c[3..] && !l.starts_with("ip access-list"))).collect();
        if !left.is_empty() || !order || !took.is_empty() {
            bad += 1;
            if bad < 4 { println!("round {round}: left {left:?} order {order} took {took:?}\n--- A\n{a}--- B\n{b}--- commands\n{}\n--- got\n{}", there.commands.join("\n"), tree.render()); }
        }
    }
    println!("bad {bad}");
}
