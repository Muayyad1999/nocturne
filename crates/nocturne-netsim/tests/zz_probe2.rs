//! TEMPORARY: probes of verifier 2. Never to be committed.
mod common;

use common::radio::*;
use common::{SECOND, exec, host, output, typed};
use nocturne_netsim::*;

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
    fn pick<'a>(&mut self, of: &[&'a str]) -> &'a str {
        of[self.below(of.len() as u64) as usize]
    }
}

const NAMES: [&str; 4] = ["R1", "R2", "R3", "R4"];

fn random_source(r: &mut Rng) -> RfSource {
    let width = [5, 10, 20, 40, 80, 160][r.below(6) as usize];
    let centre = [5745, 5755, 5500, 5530, 5775, 5610][r.below(6) as usize];
    RfSource {
        decodable: width >= 20 && r.below(3) > 0,
        penalty: (r.below(3) == 0).then(|| r.below(30) as f64),
        ..source(
            NAMES[r.below(4) as usize],
            centre,
            width,
            -(r.below(70) as f64) - 30.0,
            r.below(21) as f64 / 20.0,
        )
    }
}

/// What happens at each instant is fixed by `seed`; how the clock gets there by `slices`.
fn run(seed: u64, slices: u64, noop: bool) -> (Vec<String>, Vec<String>) {
    let mut r = Rng(seed);
    let mut w = Rng(seed ^ 0xABCD ^ slices);
    let mut lab = Lab::new("fuzz");
    let ids: Vec<NodeId> = NAMES.iter().map(|n| radio(&mut lab, n)).collect();
    let mut links = Vec::new();
    for a in 0..4 {
        for b in a + 1..4 {
            links.push(air(&mut lab, ids[a], ids[b], 70.0 + r.below(30) as f64));
        }
    }
    for id in &ids {
        let role = if r.below(2) == 0 { "role root" } else { "role non-root" };
        set(&mut lab, *id, &[role, "max-stations 2", "scan-list 5745,5500,5765,5600,5785"]);
    }
    let mut said = Vec::new();
    let mut faults: Vec<FaultId> = Vec::new();
    let mut consoles: Vec<ConsoleId> = Vec::new();
    for _ in 0..60 {
        let span = if r.below(3) == 0 { r.below(900 * SECOND) } else { r.below(40 * SECOND) };
        let end = lab.now() + span;
        while lab.now() < end {
            let step = if slices <= 1 { end - lab.now() } else { (1 + w.below(span / slices * 2 + 1)).min(end - lab.now()) };
            lab.advance(step);
            if noop && w.below(3) == 0 {
                let same = lab.rf_sources();
                lab.set_rf_sources(same).unwrap();
            }
            said.extend(lab.take_events().into_iter().filter_map(|e| match e {
                LabEvent::Syslog { node, time, line, .. } => Some(format!("{node} {time} {line}")),
                LabEvent::LinkState { link, up } => Some(format!("link {link} {up}")),
                _ => None,
            }));
        }
        let at = r.below(4) as usize;
        let id = ids[at];
        said.push(format!("op at {}", lab.now()));
        match r.below(16) {
            0 => drop(exec_or(&mut lab, id, &format!("radio do0 set role {}", r.pick(&["root", "non-root", "root", "non-root", "off"])))),
            1 | 2 => drop(exec_or(&mut lab, id, &format!("radio do0 set channel {}", r.pick(&["5745", "5500", "5600", "auto", "5785", "5825"])))),
            3 => {
                let (w, o) = [("20", "0"), ("40", "10"), ("40", "-10"), ("80", "30"), ("80", "10")][r.below(5) as usize];
                drop(exec_or(&mut lab, id, &format!("radio do0 set width {w}")));
                drop(exec_or(&mut lab, id, &format!("radio do0 set offset {o}")));
            }
            4 => drop(exec_or(&mut lab, id, &format!("radio do0 set scan-list {}", r.pick(&["default", "5745", "5500,5745", "5765,5600,default", "5123", "5785,5745,5500"])))),
            5 => drop(exec_or(&mut lab, id, &format!("radio do0 set max-stations {}", 1 + r.below(3)))),
            6 => drop(exec_or(&mut lab, id, &format!("radio do0 set tx-power {}", r.below(31)))),
            7 => drop(exec_or(&mut lab, id, &format!("radio do0 set regulatory {}", r.pick(&["normal", "normal", "test"])))),
            8 => faults.push(radar(&mut lab, id, [5500, 5600, 5745, 5765][r.below(4) as usize])),
            9 => {
                let s = random_source(&mut r);
                faults.push(interferer(&mut lab, s));
            }
            10 => {
                let link = links[r.below(6) as usize];
                faults.push(lab.inject(Fault::LinkDown { link }).unwrap());
            }
            11 | 12 => {
                if !faults.is_empty() {
                    let f = faults.remove(r.below(faults.len() as u64) as usize);
                    lab.clear_fault(f);
                }
            }
            13 => {
                let n = r.below(6);
                let list: Vec<RfSource> = (0..n).map(|_| random_source(&mut r)).collect();
                lab.set_rf_sources(list).unwrap();
            }
            14 => {
                if let Ok(console) = lab.console_open(id) {
                    typed(&mut lab, console, "enable");
                    typed(&mut lab, console, "");
                    let rounds = r.pick(&["", " rounds 1", " rounds 3"]);
                    typed(&mut lab, console, &format!("radio Dot11Radio0 scan{rounds}"));
                    consoles.push(console);
                }
            }
            _ => {
                if r.below(2) == 0 {
                    faults.push(lab.inject(Fault::PowerOff { node: id }).unwrap());
                } else if !consoles.is_empty() {
                    let c = consoles.remove(r.below(consoles.len() as u64) as usize);
                    lab.console_close(c);
                }
            }
        }
        for id in &ids {
            let powered = exec_or(&mut lab, *id, "show radio Dot11Radio0");
            let peers = exec_or(&mut lab, *id, "show radio peers");
            said.push(powered + &peers);
        }
        check(&mut lab, &ids);
    }
    let mut reads = Vec::new();
    for c in consoles {
        reads.extend(output(&mut lab, c).lines().filter(|l| l.starts_with("02:") || l.starts_with("Address")).map(str::to_string));
    }
    (said, reads)
}

/// What has to hold at every instant, whatever was done.
fn check(lab: &mut Lab, ids: &[NodeId]) {
    let snapshot = lab.snapshot();
    let mut ends = 0;
    for id in ids {
        let detail = exec_or(lab, *id, "show radio Dot11Radio0");
        let field = |name: &str| detail.lines().find_map(|l| l.strip_prefix(&format!("{name}: "))).unwrap_or("").to_string();
        let stations: usize = field("stations").parse().unwrap_or(0);
        let max: usize = field("max-stations").parse().unwrap_or(0);
        ends += stations;
        assert!(stations <= max || field("role") == "non-root", "{detail}");
        let peers = exec_or(lab, *id, "show radio peers");
        if field("state") != "up" {
            assert_eq!(stations, 0, "{detail}{peers}");
        }
    }
    let up = snapshot.links.iter().filter(|l| l.up).count();
    assert_eq!(ends, up * 2, "both ends know of each link");
}

fn exec_or(lab: &mut Lab, node: NodeId, line: &str) -> String {
    lab.exec(node, line).unwrap_or_else(|e| e.to_string())
}

fn interferer(lab: &mut Lab, source: RfSource) -> FaultId {
    lab.inject(Fault::Interferer { source }).unwrap()
}
fn radar(lab: &mut Lab, node: NodeId, control_mhz: u32) -> FaultId {
    lab.inject(Fault::Radar { node, control_mhz }).unwrap()
}

#[test]
fn q01_slices() {
    let from: u64 = std::env::var("FROM").ok().and_then(|v| v.parse().ok()).unwrap_or(0);
    let to: u64 = std::env::var("TO").ok().and_then(|v| v.parse().ok()).unwrap_or(25);
    let mut links = 0;
    let mut stats = [0; 6];
    let mut tables = 0;
    for seed in from..to {
        let one = run(seed, 1, false);
        links += one.0.iter().filter(|l| l.starts_with("link")).count();
        for (n, w) in ["RADIO-4-LOST", "RADIO-4-RADAR", "state: scanning", "state: radar-wait", "nowhere", "no other channel"].iter().enumerate() { stats[n] += one.0.iter().filter(|l| l.contains(w)).count(); }
        tables += one.1.len();
        for (slices, noop) in [(7, false), (40, true)] {
            let other = run(seed, slices, noop);
            for (a, b) in one.0.iter().zip(&other.0) {
                assert_eq!(a, b, "seed {seed} slices {slices} noop {noop}");
            }
            assert_eq!(one.0.len(), other.0.len(), "seed {seed} {slices}");
            assert_eq!(one.1, other.1, "seed {seed} {slices}");
        }
    }
    println!("{links} link changes, {stats:?}, {tables} table lines");
    assert!(links > 50);
}

/// Live traces over a root with two stations, one of them deaf.
#[test]
fn q02_refused() {
    let (mut lab, root, near, _) = pair("5745");
    set(&mut lab, root, &["max-stations 2"]);
    let far = radio(&mut lab, "TOWER-C");
    air(&mut lab, root, far, 80.0);
    set(&mut lab, far, &["role non-root", "ssid TOWERS", "key 7Q2xLab", "scan-list 5745"]);
    for (name, mast, ip) in [("PC-A", root, "10.0.0.10"), ("PC-B", near, "10.0.0.20"), ("PC-C", far, "10.0.0.30")] {
        let pc = lab.add_node("pc", Some(name), 0.0, 0.0).unwrap();
        lab.set_host_config(pc, host(ip, "255.255.255.0", None)).unwrap();
        lab.add_link(pc, "Ethernet0", mast, "GigabitEthernet0", CableKind::Auto).unwrap();
    }
    lab.advance(30 * SECOND);
    let a = lab.node_by_name("PC-A").unwrap();
    for (what, busy, at) in [("quiet", 0.0, "TOWER-B"), ("near deaf", 1.0, "TOWER-B"), ("far deaf sometimes", 0.5, "TOWER-C")] {
        let noise = interferer(&mut lab, source(at, 5745, 20, -40.0, busy));
        for _ in 0..4 {
            lab.exec(a, "arp -d").unwrap();
            let dst = "10.0.0.30".parse().unwrap();
            println!("{what}: probe_tcp {:?}", lab.probe_tcp(a, dst, 80).reason);
            lab.take_events();
            lab.start_trace(a, dst, PduKind::Tcp { port: 80 }).unwrap();
            lab.advance(6 * SECOND);
            for e in lab.take_events() {
                if let LabEvent::TraceDone { ok, summary, .. } = e {
                    println!("{what}: trace {ok} {summary}");
                }
            }
        }
        lab.clear_fault(noise);
    }
}

/// A lab under any of it saves and opens as the same lab, and its air does not
/// depend on the reopening.
#[test]
fn q03_saved() {
    for seed in 0..200 {
        let mut r = Rng(seed);
        let mut lab = Lab::new("s");
        for n in NAMES { radio(&mut lab, n); }
        for _ in 0..30 {
            let n = r.below(8);
            let mut list = lab.rf_sources();
            match r.below(6) {
                0 => { for _ in 0..n { list.push(random_source(&mut r)); } }
                1 => { if !list.is_empty() { let i = r.below(list.len() as u64) as usize; list.remove(i); } }
                2 => { list.reverse(); }
                3 => { let old = NAMES[r.below(4) as usize]; if let Some(id) = lab.node_by_name(old) { lab.rename_node(id, "TMP").unwrap(); let back = lab.to_spec(); assert!(back.rf.iter().all(|s| s.node != old)); lab.rename_node(id, old).unwrap(); } list = lab.rf_sources(); }
                4 => { if let Some(s) = list.get_mut(0) { s.address = None; s.name = None; } }
                _ => { list.insert(0, random_source(&mut r)); }
            }
            let want = list.clone();
            lab.set_rf_sources(list).unwrap();
            let got = lab.rf_sources();
            assert_eq!(got.len(), want.len());
            for (g, w) in got.iter().zip(&want) {
                if w.address.is_some() { assert_eq!(g, w); }
            }
            let mut all: Vec<_> = got.iter().map(|s| (s.node.clone(), s.address.clone())).collect();
            all.sort(); all.dedup();
            assert_eq!(all.len(), got.len());
            let text = serde_json::to_string(&lab.to_spec()).unwrap();
            let again = Lab::from_spec(&serde_json::from_str(&text).unwrap()).unwrap();
            assert_eq!(again.rf_sources(), got);
        }
    }
}

#[test]
fn q04_crowded_air() {
    for (what, weekly, level) in [("constant", false, -60.0), ("weekly", true, -60.0)] {
        let (mut lab, root, station, _) = pair("default");
        let hours: Vec<f64> = (0..168).map(|h| if h % 7 == 0 { 0.02 } else { 0.01 }).collect();
        let list = (0..4096).map(|i| RfSource {
            busy: if weekly { RfBusy::Weekly(hours.clone()) } else { RfBusy::Constant(0.002) },
            ..source(if i % 2 == 0 { "TOWER-A" } else { "TOWER-B" }, 5745, 20, level, 0.5)
        }).collect();
        let t = std::time::Instant::now();
        lab.set_rf_sources(list).unwrap();
        println!("{what} set {:?}", t.elapsed());
        let t = std::time::Instant::now();
        lab.advance(600 * SECOND);
        println!("{what} ten minutes {:?}", t.elapsed());
        let t = std::time::Instant::now();
        println!("{}", exec(&mut lab, station, "show radio peers"));
        exec(&mut lab, root, "radio Dot11Radio0 scan rounds 1");
        println!("{what} scan {:?}", t.elapsed());
        let t = std::time::Instant::now();
        for p in 0..50 { exec(&mut lab, root, &format!("radio Dot11Radio0 set tx-power {}", p % 30)); }
        println!("{what} 50 settings {:?}", t.elapsed());
    }
}

/// Rejected documents say why and never panic.
#[test]
fn q05_json() {
    for rf in [
        r#"[{"node":"TOWER-A","centre_mhz":5745}]"#,
        r#"[{"node":"TOWER-A","centre_mhz":4294967295,"level_dbm":-50}]"#,
        r#"[{"node":"TOWER-A","centre_mhz":5745,"level_dbm":-50,"control_mhz":4294967295}]"#,
        r#"[{"node":"TOWER-A","centre_mhz":5745,"level_dbm":-50,"control_mhz":0}]"#,
        r#"[{"node":"TOWER-A","centre_mhz":5745,"level_dbm":1e308}]"#,
        r#"[{"node":"TOWER-A","centre_mhz":5745,"level_dbm":-50,"busy":{"weekly":[]}}]"#,
        r#"[{"node":"TOWER-A","centre_mhz":5745,"level_dbm":-50,"busy":{"weekly":[1],"constant":1}}]"#,
        r#"[{"node":"TOWER-A","centre_mhz":5745,"level_dbm":-50,"busy":null}]"#,
        r#"[{"node":"TOWER-A","centre_mhz":5745,"level_dbm":-50,"ssid":"\u0000"}]"#,
        r#"[{"node":"TOWER-A","centre_mhz":5745,"level_dbm":-50,"ssid":"ü"}]"#,
        r#"[{"node":"tower-a","centre_mhz":5745,"level_dbm":-50}]"#,
        r#"[{"node":"TOWER-A","centre_mhz":5745,"level_dbm":-50,"address":"zz"}]"#,
        r#"[{"node":"TOWER-A","centre_mhz":5745,"level_dbm":-50,"address":"0200.5e20.0001"},{"node":"TOWER-A","centre_mhz":5745,"level_dbm":-50}]"#,
        r#"[{"node":"TOWER-A","centre_mhz":5745,"level_dbm":-50,"penalty":null}]"#,
    ] {
        let (lab, ..) = pair("5745");
        let mut doc = serde_json::to_value(lab.to_spec()).unwrap();
        doc["rf"] = serde_json::from_str(rf).unwrap();
        match serde_json::from_value::<LabSpec>(doc) {
            Err(e) => println!("{rf}\n   parse: {e}"),
            Ok(spec) => match Lab::from_spec(&spec) {
                Err(e) => println!("{rf}\n   lab: {e}"),
                Ok(lab) => println!("{rf}\n   OK {:?}", lab.rf_sources()),
            },
        }
    }
}
