//! TEMPORARY: probes of the verifier. Never to be committed.
mod common;

use common::radio::*;
use common::{SECOND, exec, host, output, typed};
use nocturne_netsim::*;

const MINUTE: u64 = 60 * SECOND;

fn console(lab: &mut Lab, node: NodeId) -> ConsoleId {
    let c = lab.console_open(node).unwrap();
    typed(lab, c, "enable");
    typed(lab, c, "");
    c
}

fn show(what: &str, text: &str) {
    println!("--- {what}\n{}", text.replace("\r\n", "\n"));
}

#[test]
fn p01_alternating_directions() {
    // One second the root is drowned, the next the station: what drops?
    for (a, b) in [(0.5, 0.5), (1.0, 0.0), (0.7, 0.7)] {
        let (mut lab, root, station, link) = pair("5745");
        lab.set_rf_sources(vec![
            RfSource { address: Some("02:00:00:00:00:01".into()), ..source("TOWER-A", 5745, 20, -40.0, a) },
            RfSource { address: Some("02:00:00:00:00:02".into()), ..source("TOWER-B", 5745, 20, -40.0, b) },
        ])
        .unwrap();
        lab.advance(30 * MINUTE);
        let events = lab.take_events();
        println!("{a}/{b}: up {} times, down {} times, link {}", came_up(&events, station).len(), went(&events, station, "down").len(), link_up(&lab, link));
        show("root log", &exec(&mut lab, root, "show logging | include LOST"));
        show("station log", exec(&mut lab, station, "show logging | include LOST").lines().take(4).collect::<Vec<_>>().join("\n").as_str());
    }
}

#[test]
fn p02_scan_corner_words() {
    let (mut lab, _, station, _) = linked_pair();
    for line in [
        "radio Dot11Radio0 scan rounds 1 | include TOWER",
        "radio dot0 scan rounds 1",
        "radio do0 sc r 1",
        "rad do0 scan rounds 1",
        "radio Dot11Radio0 scan rounds 1 rounds 2",
        "radio Dot11Radio0 scan 3",
        "radio GigabitEthernet0 scan",
        "radio Dot11Radio0 scan rounds 99999999999999999999",
        "radio Dot11Radio0 scan rounds -1",
        "radio Dot11Radio0 scan rounds 1.5",
        "radio Dot11Radio0",
        "radio",
        "do radio Dot11Radio0 scan rounds 1",
    ] {
        let before = lab.now();
        let out = exec(&mut lab, station, line);
        show(&format!("{line}  ({} s)", (lab.now() - before) as f64 / 1e6), &out);
        lab.advance(30 * SECOND);
    }
    // At the user prompt.
    let c = lab.console_open(station).unwrap();
    println!("{:?}", output(&mut lab, c));
    println!("{:?}", typed(&mut lab, c, "radio Dot11Radio0 scan rounds 1"));
    lab.advance(5 * SECOND);
    println!("{:?} state {}", output(&mut lab, c), state(&mut lab, station));
    // From configuration mode.
    let out = lab.configure(station, &["do radio Dot11Radio0 scan rounds 1".into()]).unwrap();
    println!("{out:?}");
}

#[test]
fn p03_abort_key_and_two_consoles() {
    let (mut lab, _, station, link) = linked_pair();
    let one = console(&mut lab, station);
    let two = console(&mut lab, station);
    typed(&mut lab, one, "radio Dot11Radio0 scan");
    println!("two: {:?}", typed(&mut lab, two, "radio Dot11Radio0 scan"));
    lab.console_close(two);
    println!("after the other console closed: {}", state(&mut lab, station));
    lab.advance(3 * SECOND);
    output(&mut lab, one);
    lab.console_input(one, b"\x1e");
    println!("abort: {:?} {}", output(&mut lab, one), state(&mut lab, station));
    lab.advance(10 * SECOND);
    println!("link {} console {:?}", link_up(&lab, link), output(&mut lab, one));
    // Keys typed during a scan.
    typed(&mut lab, one, "radio Dot11Radio0 scan rounds 2");
    lab.console_input(one, b"show clock\r");
    lab.advance(10 * SECOND);
    println!("typed ahead: {:?}", output(&mut lab, one));
}

#[test]
fn p04_restart_reload_remove_in_the_middle() {
    let (mut lab, root, station, link) = linked_pair();
    let one = console(&mut lab, station);
    let two = console(&mut lab, station);
    typed(&mut lab, one, "radio Dot11Radio0 scan");
    lab.advance(1_500_000);
    output(&mut lab, one);
    // Reload from the other console.
    println!("{:?}", typed(&mut lab, two, "reload"));
    println!("{:?}", typed(&mut lab, two, ""));
    println!("{:?}", typed(&mut lab, two, ""));
    println!("one after reload: {:?}", output(&mut lab, one));
    println!("state {}", state(&mut lab, station));
    lab.advance(10 * SECOND);
    println!("state {} link {}", state(&mut lab, station), link_up(&lab, link));
    // The cable goes in the middle of a scan.
    let one = console(&mut lab, station);
    typed(&mut lab, one, "radio Dot11Radio0 scan rounds 3");
    lab.advance(1_500_000);
    lab.remove_link(link).unwrap();
    lab.advance(10 * SECOND);
    println!("cable gone: {:?} {}", output(&mut lab, one), state(&mut lab, station));
    // The node goes in the middle of a scan.
    let one = console(&mut lab, station);
    typed(&mut lab, one, "radio Dot11Radio0 scan");
    lab.advance(1_500_000);
    lab.rename_node(station, "ELSEWHERE").unwrap();
    lab.advance(SECOND);
    println!("renamed: {:?}", output(&mut lab, one));
    lab.remove_node(station).unwrap();
    lab.advance(MINUTE);
    println!("node gone: {:?} root {}", output(&mut lab, one), state(&mut lab, root));
    lab.console_close(one);
}

#[test]
fn p05_off_and_on_within_a_second_of_a_scan() {
    let (mut lab, _, station, link) = linked_pair();
    let one = console(&mut lab, station);
    typed(&mut lab, one, "radio Dot11Radio0 scan rounds 4");
    lab.advance(1_200_000);
    set(&mut lab, station, &["role off"]);
    println!("off: {}", state(&mut lab, station));
    set(&mut lab, station, &["role non-root"]);
    println!("on: {}", state(&mut lab, station));
    lab.advance(SECOND);
    println!("a second on: {:?} {}", output(&mut lab, one), state(&mut lab, station));
    lab.advance(10 * SECOND);
    println!("later: {:?} {} link {}", output(&mut lab, one), state(&mut lab, station), link_up(&lab, link));
}

#[test]
fn p06_interferer_without_a_name() {
    let (mut lab, _, station, _) = linked_pair();
    let id = lab.inject(Fault::Interferer { source: source("TOWER-B", 5745, 20, -70.0, 1.0) }).unwrap();
    println!("fault {id}: {:?}", lab.faults());
    show("scan", &exec(&mut lab, station, "radio Dot11Radio0 scan rounds 1"));
    println!("rf {:?}", lab.to_spec().rf);
    // A source with the address of the root's own radio.
    let root = lab.node_by_name("TOWER-A").unwrap();
    let mac = address(&mut lab, root);
    lab.set_rf_sources(vec![RfSource { address: Some(mac), ..source("TOWER-B", 5745, 20, -50.0, 1.0) }]).unwrap();
    lab.advance(10 * SECOND);
    show("same address as the root", &exec(&mut lab, station, "radio Dot11Radio0 scan rounds 1"));
}

#[test]
fn p07_changed_events() {
    let changed = |lab: &mut Lab, node: NodeId| lab.take_events().iter().filter(|e| matches!(e, LabEvent::NodeChanged { node: n } if *n == node)).count();
    let (mut lab, root, station, _) = linked_pair();
    println!("nothing: {} {}", changed(&mut lab, root), changed(&mut lab, station));
    let f = lab.inject(Fault::Interferer { source: source("TOWER-B", 5745, 20, -70.0, 1.0) }).unwrap();
    println!("interferer at the station: {}", changed(&mut lab, station));
    let f2 = lab.inject(Fault::Interferer { source: source("TOWER-B", 5745, 20, -70.0, 1.0) }).unwrap();
    let ev = lab.take_events();
    println!("events {ev:?}");
    lab.clear_fault(f);
    lab.clear_fault(f2);
    println!("cleared: {:?}", lab.take_events());
    // Radar moves a root that has not served yet.
    let mut lab = Lab::new("x");
    let root = radio(&mut lab, "A");
    set(&mut lab, root, &["role root", "scan-list 5500,5520", "channel 5500"]);
    lab.inject(Fault::Radar { node: root, control_mhz: 5500 }).unwrap();
    lab.take_events();
    lab.advance(10 * SECOND - 1);
    println!("before it moves: {:?}", lab.take_events());
    lab.advance(1);
    println!("as it moves: {:?} {}", lab.take_events(), channel(&mut lab, root));
}

#[test]
fn p08_nested_session() {
    let (lab, root, station, _) = pair("5745");
    let mut lab = lab;
    let pc = lab.add_node("pc", Some("PC-B"), 0.0, 0.0).unwrap();
    lab.set_host_config(pc, host("10.0.0.20", "255.255.255.0", None)).unwrap();
    lab.add_link(pc, "Ethernet0", station, "GigabitEthernet0", CableKind::Auto).unwrap();
    let out = lab.configure(station, &["interface BVI1", "ip address 10.0.0.2 255.255.255.0", "exit", "enable password x", "line vty 0 4", "password y", "login", "transport input telnet"].map(String::from)).unwrap();
    println!("{:?}", out.lines.iter().filter(|l| l.error).collect::<Vec<_>>());
    lab.advance(30 * SECOND);
    let c = lab.console_open(pc).unwrap();
    println!("{:?}", typed(&mut lab, c, "telnet 10.0.0.2"));
    lab.advance(3 * SECOND);
    println!("{:?}", output(&mut lab, c));
    println!("{:?}", typed(&mut lab, c, "y"));
    println!("{:?}", typed(&mut lab, c, "enable"));
    println!("{:?}", typed(&mut lab, c, "x"));
    println!("{:?}", typed(&mut lab, c, "radio Dot11Radio0 scan"));
    lab.advance(3 * SECOND);
    println!("{:?} {}", output(&mut lab, c), state(&mut lab, station));
    lab.console_close(c);
    println!("closed: {}", state(&mut lab, station));
    lab.advance(10 * SECOND);
    println!("{} {}", state(&mut lab, station), state(&mut lab, root));
    // And a ping on the way when the console closes.
    let c = lab.console_open(pc).unwrap();
    typed(&mut lab, c, "ping 10.0.0.2");
    lab.advance(300);
    lab.console_close(c);
    lab.advance(10 * SECOND);
    let c = lab.console_open(pc).unwrap();
    typed(&mut lab, c, "telnet 10.0.0.2");
    lab.console_close(c);
    lab.advance(10 * SECOND);
    println!("alive");
}

#[test]
fn p09_cost_of_a_crowded_air() {
    for count in [40usize, 400, 4096] {
        let (mut lab, _, station, _) = pair("5745");
        let mut sources = Vec::new();
        for i in 0..count {
            sources.push(source("TOWER-B", 5745, 20, -40.0 - (i % 7) as f64, 0.99));
        }
        let t = std::time::Instant::now();
        lab.set_rf_sources(sources).unwrap();
        println!("{count}: set {:?}", t.elapsed());
        let t = std::time::Instant::now();
        lab.advance(3600 * SECOND);
        println!("{count}: an hour of searching {:?} ({})", t.elapsed(), state(&mut lab, station));
        let t = std::time::Instant::now();
        for i in 0..20 {
            set(&mut lab, station, &[&format!("tx-power {}", 10 + i % 3)]);
        }
        println!("{count}: twenty settings {:?}", t.elapsed());
        let t = std::time::Instant::now();
        let out = exec(&mut lab, station, "radio Dot11Radio0 scan rounds 2");
        println!("{count}: scan {:?} {} rows", t.elapsed(), out.lines().count() - 1);
        let t = std::time::Instant::now();
        println!("{count}: spec {} bytes {:?}", serde_json::to_string(&lab.to_spec()).unwrap().len(), t.elapsed());
    }
}

#[test]
fn p10_cost_of_a_big_lab() {
    let mut lab = Lab::new("many");
    let mut stations = Vec::new();
    let mut sources = Vec::new();
    for i in 0..60 {
        let root = radio(&mut lab, &format!("A{i}"));
        let station = radio(&mut lab, &format!("B{i}"));
        air(&mut lab, root, station, 78.0);
        set(&mut lab, root, &["role root", &format!("ssid N{i}"), "channel 5745"]);
        set(&mut lab, station, &["role non-root", &format!("ssid N{i}"), "scan-list 5745"]);
        for (node, level) in [(format!("A{i}"), -60.0), (format!("B{i}"), -70.0)] {
            for _ in 0..10 {
                sources.push(source(&node, 5745, 20, level, 0.3));
            }
        }
        stations.push(station);
    }
    lab.set_rf_sources(sources).unwrap();
    let t = std::time::Instant::now();
    lab.advance(3600 * SECOND);
    println!("60 links, 1200 sources, an hour: {:?}; {} up", t.elapsed(), stations.iter().filter(|s| state(&mut lab, **s) == "up").count());
    let t = std::time::Instant::now();
    for i in 0..60 {
        exec(&mut lab, stations[i], "show radio peers");
    }
    println!("sixty reads {:?}", t.elapsed());
}

#[test]
fn p11_hostile_lab_files() {
    let (lab, _, _, _) = pair("5745");
    let mut base = serde_json::to_value(lab.to_spec()).unwrap();
    for rf in [
        r#"[{"node":"TOWER-A","centre_mhz":5745,"level_dbm":-70,"busy":{"weekly":[]}}]"#,
        r#"[{"node":"TOWER-A","centre_mhz":5745,"level_dbm":-70,"busy":{"constant":null}}]"#,
        r#"[{"node":"TOWER-A","centre_mhz":5745,"level_dbm":-70,"busy":"always"}]"#,
        r#"[{"node":"TOWER-A","centre_mhz":-5745,"level_dbm":-70}]"#,
        r#"[{"node":"TOWER-A","centre_mhz":5745.5,"level_dbm":-70}]"#,
        r#"[{"node":"TOWER-A","centre_mhz":5745,"level_dbm":-70,"extra":1}]"#,
        r#"[{"node":"TOWER-A","centre_mhz":5745,"level_dbm":-70,"address":"","name":"x"}]"#,
        r#"[{"node":"TOWER-A","centre_mhz":5745,"level_dbm":-70,"address":"0200.0000.0001"},{"node":"TOWER-A","centre_mhz":5745,"level_dbm":-70,"address":"02:00:00:00:00:01"}]"#,
        r#"null"#,
        r#"{}"#,
        r#"[]"#,
        r#"[{"node":"TOWER-A","centre_mhz":5745,"level_dbm":-70,"width_mhz":160,"control_mhz":5670}]"#,
        r#"[{"node":"TOWER-A","centre_mhz":1000,"level_dbm":-70,"width_mhz":160}]"#,
        r#"[{"node":"TOWER-A","centre_mhz":5745,"level_dbm":-70,"control_mhz":4294967295}]"#,
        r#"[{"node":"TOWER-A","centre_mhz":5745,"level_dbm":-70,"ssid":"a b"}]"#,
        r#"[{"node":"TOWER-A","centre_mhz":5745,"level_dbm":-70,"penalty":-0.0,"busy":{"constant":-0.0}}]"#,
    ] {
        base["rf"] = serde_json::from_str(rf).unwrap();
        let said = match serde_json::from_value::<LabSpec>(base.clone()) {
            Err(e) => format!("not a lab: {e}"),
            Ok(spec) => match Lab::from_spec(&spec) {
                Err(e) => format!("refused: {e}"),
                Ok(lab) => format!("taken: {}", serde_json::to_string(&lab.to_spec().rf).unwrap()),
            },
        };
        println!("{rf}\n    {said}");
    }
    for fault in [
        r#"{"radar":{"node":1}}"#,
        r#"{"radar":{"node":2,"control_mhz":5500}}"#,
        r#"{"interferer":{}}"#,
        r#"{"interferer":{"source":{"node":"TOWER-A"}}}"#,
        r#"{"scan_never_ends":2}"#,
    ] {
        println!("{fault}: {:?}", serde_json::from_str::<Fault>(fault).map_err(|e| e.to_string()));
    }
}

#[test]
fn p12_radar_at_a_station_and_silence_of_clearing() {
    let (mut lab, root, station, link) = pair("5500,5745");
    set(&mut lab, root, &["channel 5500", "scan-list 5500,5745"]);
    lab.advance(2 * MINUTE);
    println!("link {}", link_up(&lab, link));
    lab.inject(Fault::Radar { node: station, control_mhz: 5500 }).unwrap();
    lab.advance(2 * MINUTE);
    println!("radar at the station: link {} root on {}", link_up(&lab, link), channel(&mut lab, root));
    // A root given another channel by hand while radar holds the old one, and back.
    let f = lab.inject(Fault::Radar { node: root, control_mhz: 5500 }).unwrap();
    lab.advance(20 * SECOND);
    println!("root on {} {}", channel(&mut lab, root), state(&mut lab, root));
    lab.clear_fault(f);
    set(&mut lab, root, &["channel 5765"]);
    println!("set to 5765: {} {}", channel(&mut lab, root), state(&mut lab, root));
    set(&mut lab, root, &["channel 5500"]);
    println!("set to 5500 (barred): {} {}", channel(&mut lab, root), state(&mut lab, root));
    show("log", &exec(&mut lab, root, "show logging"));
    set(&mut lab, root, &["width 40", "offset 10"]);
    println!("wide: {} {}", channel(&mut lab, root), state(&mut lab, root));
}

#[test]
fn p13_flow_between_whole_seconds() {
    let (lab, _, _, _) = pair("5745");
    let mut lab = lab;
    let root = lab.node_by_name("TOWER-A").unwrap();
    let station = lab.node_by_name("TOWER-B").unwrap();
    for (name, mast, ip) in [("PC-A", root, "10.0.0.10"), ("PC-B", station, "10.0.0.20")] {
        let pc = lab.add_node("pc", Some(name), 0.0, 0.0).unwrap();
        lab.set_host_config(pc, host(ip, "255.255.255.0", None)).unwrap();
        lab.add_link(pc, "Ethernet0", mast, "GigabitEthernet0", CableKind::Auto).unwrap();
    }
    lab.advance(20 * SECOND + 730_000);
    lab.set_rf_sources(vec![source("TOWER-A", 5745, 20, -70.0, 0.5)]).unwrap();
    lab.add_flow(FlowSpec { name: "up".into(), src: "PC-B".into(), dst_ip: "10.0.0.10".into(), bps: 200_000_000, pattern: FlowPattern::Constant, ..FlowSpec::default() }).unwrap();
    let mut sum = 0.0;
    let start = lab.now();
    for _ in 0..600 {
        sum += peer(&mut lab, station).unwrap().tx.min(200.0);
        lab.advance(SECOND);
    }
    let got = lab.flows()[0].2.delivered_octets as f64 * 8.0 / 1e6;
    println!("{} s: {got} Mbit delivered, {sum} by the rates read", (lab.now() - start) / SECOND);
    println!("{:?}", lab.metrics(station).unwrap().interfaces.iter().find(|i| i.name == "Dot11Radio0"));
}

#[test]
fn p14_powered_off_masts_and_sources() {
    let (mut lab, root, station, link) = linked_pair();
    lab.set_rf_sources(vec![source("TOWER-B", 5745, 20, -70.0, 1.0)]).unwrap();
    lab.set_power(root, false);
    show("scan with the root off", &exec(&mut lab, station, "radio Dot11Radio0 scan rounds 1"));
    lab.set_power(root, true);
    lab.advance(20 * SECOND);
    println!("link {}", link_up(&lab, link));
    let f = lab.inject(Fault::PowerOff { node: station }).unwrap();
    lab.set_rf_sources(vec![]).unwrap();
    lab.clear_fault(f);
    lab.advance(20 * SECOND);
    println!("link {} {:?}", link_up(&lab, link), peer(&mut lab, station));
    println!("{}", serde_json::to_string(&lab.to_spec()).unwrap().contains("rf"));
}

#[test]
fn p15_two_radio_bridges_with_two_stations() {
    let (mut lab, root, station, _) = pair("5745");
    let far = radio(&mut lab, "TOWER-C");
    air(&mut lab, root, far, 90.0);
    set(&mut lab, root, &["max-stations 2"]);
    set(&mut lab, far, &["role non-root", "ssid TOWERS", "key 7Q2xLab", "scan-list 5745"]);
    lab.advance(20 * SECOND);
    show("peers", &exec(&mut lab, root, "show radio peers"));
    for node in [root, station, far] {
        let m = lab.metrics(node).unwrap();
        println!("{:?}", m.interfaces.iter().find(|i| i.name == "Dot11Radio0").unwrap().speed_bps);
    }
    // The far one is drowned at the root for good, the near one is not.
    lab.set_rf_sources(vec![source("TOWER-A", 5745, 20, -72.0, 1.0)]).unwrap();
    show("peers", &exec(&mut lab, root, "show radio peers"));
    lab.advance(10 * SECOND);
    println!("near {} far {}", state(&mut lab, station), state(&mut lab, far));
    for node in [root, station, far] {
        let m = lab.metrics(node).unwrap();
        println!("{:?}", m.interfaces.iter().find(|i| i.name == "Dot11Radio0").unwrap().speed_bps);
    }
}
