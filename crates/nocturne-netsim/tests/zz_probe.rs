mod common;
use common::radio::{air, pair, radio, set, source, state};
use common::{SECOND, exec, host};
use nocturne_netsim::{CableKind, Fault, LabEvent, PduKind};

#[test]
fn q01_which_frame_is_lost() {
    let (mut lab, root, near, _) = pair("5745");
    set(&mut lab, root, &["max-stations 2"]);
    let far = radio(&mut lab, "TOWER-C");
    air(&mut lab, root, far, 100.0);
    set(&mut lab, far, &["role non-root", "ssid TOWERS", "key 7Q2xLab", "scan-list 5745"]);
    for (name, mast, ip) in [("PC-A", near, "10.0.0.10"), ("PC-B", root, "10.0.0.20"), ("PC-C", far, "10.0.0.30")] {
        let pc = lab.add_node("pc", Some(name), 0.0, 0.0).unwrap();
        lab.set_host_config(pc, host(ip, "255.255.255.0", None)).unwrap();
        lab.add_link(pc, "Ethernet0", mast, "GigabitEthernet0", CableKind::Auto).unwrap();
    }
    lab.advance(40 * SECOND);
    let sender = lab.node_by_name("PC-B").unwrap();
    for (noise_at, warm) in [("TOWER-B", false), ("TOWER-C", false), ("TOWER-B", true), ("TOWER-C", true)] {
        if warm {
            println!("{}", exec(&mut lab, sender, "ping 10.0.0.10").lines().count());
            println!("{}", exec(&mut lab, sender, "ping 10.0.0.30").lines().count());
        }
        let fault = lab.inject(Fault::Interferer { source: source(noise_at, 5745, 20, -50.0, 1.0) }).unwrap();
        println!("== noise at {noise_at}, addresses known {warm}: near {} far {}", state(&mut lab, near), state(&mut lab, far));
        for ip in ["10.0.0.10", "10.0.0.30"] {
            let probe = lab.probe_ping(sender, ip.parse().unwrap());
            println!("probe {ip}: {} {}", probe.ok, probe.reason);
        }
        lab.clear_fault(fault);
    }
    // The same as traced frames.
    let fault = lab.inject(Fault::Interferer { source: source("TOWER-B", 5745, 20, -50.0, 1.0) }).unwrap();
    lab.take_events();
    let trace = lab.start_trace(sender, "10.0.0.30".parse().unwrap(), PduKind::Icmp).unwrap();
    lab.advance(3 * SECOND);
    for event in lab.take_events() {
        match event {
            LabEvent::Packet(p) if p.trace == Some(trace) => println!("{} {:?} at {} {} | {} | {}", p.time, p.kind, p.at, p.interface, p.summary, p.decision),
            LabEvent::TraceDone { trace: t, ok, summary } => println!("trace {t} {ok} {summary}"),
            _ => {}
        }
    }
    lab.clear_fault(fault);
}
