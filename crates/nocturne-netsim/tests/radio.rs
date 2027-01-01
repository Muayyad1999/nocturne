//! The lab radio (`docs/dev/spec-netsim.md`, *The lab radio*): its settings,
//! its reads and the radio medium. All text here is the simulator's own
//! output; nothing in it was recorded from a real radio.

mod common;

use common::radio::{advance_to, air, came_up, link_up, pair, radio, set, state};
use common::{SECOND, exec};
use nocturne_netsim::{
    CableKind, Fault, HostConfig, Lab, LabEvent, LabSpec, LinkId, NodeId, NodeOptions, NodeSpec,
    RfBusy, RfSource, catalog, radio_catalog,
};

#[test]
fn a_link_forms_only_where_the_non_root_looks() {
    let (mut lab, _root, station, link) = pair("5180,5200");
    lab.advance(600 * SECOND);
    assert_eq!(state(&mut lab, station), "searching");
    assert!(!link_up(&lab, link));
    let peers = exec(&mut lab, station, "show radio peers");
    assert_eq!(peers.lines().count(), 1, "the header only:\n{peers}");

    // Once its list holds the root's channel, third in it, the search that
    // starts with the new list finds it 2 s × 3 + 3 s later, and not before.
    let changed = lab.now();
    set(&mut lab, station, &["scan-list 5180,5200,5745"]);
    advance_to(&mut lab, changed + 9 * SECOND - 1);
    assert_eq!(state(&mut lab, station), "searching");
    assert!(!link_up(&lab, link));
    lab.advance(1);
    assert_eq!(state(&mut lab, station), "up");
    assert!(link_up(&lab, link));
    let brief = exec(&mut lab, station, "show radio brief");
    assert!(brief.contains("non-root  up         5745"), "{brief}");
}

#[test]
fn a_longer_list_takes_longer_to_follow() {
    let mut lab = Lab::new("two links");
    let (r1, s1) = (radio(&mut lab, "R1"), radio(&mut lab, "S1"));
    let (r2, s2) = (radio(&mut lab, "R2"), radio(&mut lab, "S2"));
    air(&mut lab, r1, s1, 78.0);
    air(&mut lab, r2, s2, 78.0);
    for (root, station, list) in [
        (r1, s1, "5745,5805"),
        (r2, s2, "5180,5200,5220,5240,5745,5805"),
    ] {
        set(
            &mut lab,
            root,
            &["role root", "ssid L", "key K", "channel 5745"],
        );
        set(
            &mut lab,
            station,
            &[
                "role non-root",
                "ssid L",
                "key K",
                &format!("scan-list {list}"),
            ],
        );
    }
    lab.advance(60 * SECOND);
    let joined = lab.take_events();
    // 5745 is first in S1's list and fifth in S2's.
    assert_eq!(came_up(&joined, s1), [5 * SECOND]);
    assert_eq!(came_up(&joined, s2), [13 * SECOND]);

    // Both roots move to 5805 at the same instant; each slave follows when its
    // walk reaches 5805: second in S1's list, sixth in S2's.
    let moved = lab.now();
    set(&mut lab, r1, &["channel 5805"]);
    set(&mut lab, r2, &["channel 5805"]);
    lab.advance(60 * SECOND);
    let followed = lab.take_events();
    assert_eq!(came_up(&followed, s1), [moved + 7 * SECOND]);
    assert_eq!(came_up(&followed, s2), [moved + 15 * SECOND]);
}

#[test]
fn the_key_is_in_the_running_config_and_not_in_show_radio() {
    let marker = "K3yMarker-41";
    let (mut lab, root, station, _) = pair("5745");
    set(&mut lab, root, &[&format!("key {marker}")]);
    set(&mut lab, station, &[&format!("key {marker}")]);
    lab.advance(30 * SECOND);
    assert_eq!(state(&mut lab, station), "up", "the keys match again");

    for node in [root, station] {
        let running = exec(&mut lab, node, "show running-config");
        let line = running
            .lines()
            .find(|l| l.starts_with("radio Dot11Radio0 "))
            .unwrap_or_else(|| panic!("no radio line in:\n{running}"));
        assert!(line.contains(&format!(" key={marker} ")), "{line}");
        for read in [
            "show radio brief",
            "show radio Dot11Radio0",
            "show radio peers",
            "show radio channels Dot11Radio0",
            "show radio scan-list Dot11Radio0",
        ] {
            let out = exec(&mut lab, node, read);
            assert!(!out.trim().is_empty(), "{read} printed nothing");
            assert!(!out.contains(marker), "{read} printed the key:\n{out}");
            assert!(!out.contains("key"), "{read} names the key:\n{out}");
        }
    }
}

/// Everything the lab says with a time on it, from one run of a scenario
/// that moves the clock in `steps` equal parts.
fn timed_run(steps: u64) -> (Vec<(NodeId, u64, String)>, Vec<String>) {
    let (mut lab, root, station, _) = pair("default");
    lab.take_events();
    let walk = |lab: &mut Lab, span: u64| {
        for _ in 0..steps {
            lab.advance(span / steps);
        }
    };
    walk(&mut lab, 120 * SECOND);
    // The root moves at 120 s; the station follows on its walk of the list.
    set(&mut lab, root, &["channel 5765"]);
    walk(&mut lab, 120 * SECOND);
    let log: Vec<(NodeId, u64, String)> = lab
        .take_events()
        .into_iter()
        .filter_map(|event| match event {
            LabEvent::Syslog {
                node, time, line, ..
            } => Some((node, time, line)),
            _ => None,
        })
        .collect();
    let reads = [root, station]
        .iter()
        .flat_map(|node| {
            [
                "show radio peers",
                "show radio Dot11Radio0",
                "show logging",
                "show clock",
            ]
            .iter()
            .map(|read| lab.exec(*node, read).unwrap())
            .collect::<Vec<_>>()
        })
        .collect();
    (log, reads)
}

#[test]
fn one_advance_and_a_thousand_give_the_same_instants() {
    let (one_log, one_reads) = timed_run(1);
    let (many_log, many_reads) = timed_run(1000);
    pretty_assertions::assert_eq!(one_log, many_log);
    pretty_assertions::assert_eq!(one_reads, many_reads);
    // And the instants are the rule's, not an artefact of when anyone looked:
    // 5745 is 20th and 5765 21st of the default list of country zz.
    let station_up: Vec<u64> = one_log
        .iter()
        .filter(|(node, _, line)| {
            *node == 2
                && line.ends_with("Line protocol on Interface Dot11Radio0, changed state to up")
        })
        .map(|(_, time, _)| *time)
        .collect();
    assert_eq!(
        station_up,
        [43 * SECOND, 120 * SECOND + 45 * SECOND],
        "{one_log:#?}"
    );
}

#[test]
fn a_setting_is_in_effect_and_stored_the_moment_it_is_accepted() {
    let (mut lab, root, station, link) = pair("5745");
    lab.advance(10 * SECOND);
    assert!(link_up(&lab, link));
    // An IOS-style change waits for `write memory`; a radio setting does not.
    let outcome = lab
        .configure(root, &["hostname CHANGED".to_string()])
        .unwrap();
    assert!(outcome.ok);
    set(&mut lab, root, &["tx-power 17", "max-stations 3"]);
    let reload = exec(&mut lab, root, "show startup-config");
    assert!(reload.contains(" tx-power=17"), "{reload}");
    lab.set_power(root, false);
    lab.set_power(root, true);
    let running = lab.running_config(root).unwrap();
    assert!(
        running.contains("hostname TOWER-A"),
        "the hostname was never saved"
    );
    assert!(
        running.contains(
            "radio Dot11Radio0 role=root ssid=TOWERS key=7Q2xLab channel=5745 width=20 offset=0 \
             scan-list=default country=zz regulatory=normal max-stations=3 tx-power=17"
        ),
        "{running}"
    );
    // The restart is a restart: the station finds the root again.
    lab.advance(10 * SECOND);
    assert_eq!(state(&mut lab, station), "up");
    // Saving does not double the line, and booting from it does not change it.
    exec(&mut lab, root, "write memory");
    let saved = exec(&mut lab, root, "show startup-config");
    assert_eq!(saved.matches("radio Dot11Radio0 ").count(), 1, "{saved}");
    lab.set_power(root, false);
    lab.set_power(root, true);
    assert_eq!(exec(&mut lab, root, "show startup-config"), saved);
}

#[test]
fn the_dialect_refuses_what_the_country_does_not_allow_unless_the_radio_accepts_it_and_goes_down() {
    let (mut lab, root, station, link) = pair("5745");
    lab.advance(10 * SECOND);
    let before = lab.running_config(root).unwrap();
    for (command, refusal) in [
        (
            "radio Dot11Radio0 set channel 5123",
            "% channel 5123 is not allowed in country zz\n",
        ),
        ("radio Dot11Radio0 set width 160", "% invalid value\n"),
        ("radio Dot11Radio0 set role master", "% invalid value\n"),
        ("radio Dot11Radio1 set channel 5765", "% unknown radio\n"),
        (
            "radio GigabitEthernet0 set channel 5765",
            "% unknown radio\n",
        ),
    ] {
        assert_eq!(exec(&mut lab, root, command), refusal, "{command}");
    }
    assert_eq!(lab.running_config(root).unwrap(), before, "nothing changed");
    lab.advance(10 * SECOND);
    assert!(link_up(&lab, link));

    // The width is part of what a channel allows: 5825 is 20 MHz only.
    set(&mut lab, root, &["channel 5825"]);
    assert_eq!(
        exec(&mut lab, root, "radio Dot11Radio0 set width 40"),
        "% channel 5825 is not allowed in country zz\n"
    );
    // And a country without the channel refuses it the same way.
    set(&mut lab, root, &["channel 5500"]);
    assert_eq!(
        exec(&mut lab, root, "radio Dot11Radio0 set country zx"),
        "% channel 5500 is not allowed in country zx\n"
    );

    // A radio that accepts what is disallowed takes it, and goes down on it.
    set(&mut lab, root, &["channel 5745"]);
    lab.advance(10 * SECOND);
    assert!(link_up(&lab, link));
    lab.set_node_options(
        root,
        NodeOptions {
            accepts_disallowed: true,
            ..NodeOptions::default()
        },
    )
    .unwrap();
    set(&mut lab, root, &["channel 5123"]);
    assert!(lab.running_config(root).unwrap().contains(" channel=5123 "));
    assert_eq!(state(&mut lab, root), "down");
    assert!(!link_up(&lab, link));
    assert_eq!(state(&mut lab, station), "searching");
    // Without the option again, only what decides the channel is checked:
    // a name is not refused for the channel taken earlier.
    lab.set_node_options(root, NodeOptions::default()).unwrap();
    set(&mut lab, root, &["ssid OTHER"]);
    assert_eq!(
        exec(&mut lab, root, "radio Dot11Radio0 set channel 5124"),
        "% channel 5124 is not allowed in country zz\n"
    );
}

#[test]
fn a_node_without_a_radio_says_so() {
    let mut lab = Lab::new("no radio");
    let router = lab.add_node("router", Some("R1"), 0.0, 0.0).unwrap();
    for read in [
        "show radio brief",
        "show radio peers",
        "show radio Dot11Radio0",
        "show radio channels Dot11Radio0",
        "show radio scan-list Dot11Radio0",
    ] {
        assert_eq!(exec(&mut lab, router, read), "% no radio\n", "{read}");
    }
}

#[test]
fn the_reads_print_the_layout_the_specification_gives() {
    let (mut lab, root, station, _) = pair("5745,5765,5785");
    set(&mut lab, root, &["width 40", "offset 10", "tx-power 23"]);
    lab.advance(8 * SECOND + 600 * SECOND);
    let mac = |lab: &mut Lab, node: NodeId| -> String {
        let shown = exec(lab, node, "show interfaces Dot11Radio0");
        let dotted = shown
            .split("address is ")
            .nth(1)
            .and_then(|rest| rest.split_whitespace().next())
            .unwrap()
            .replace('.', "");
        dotted
            .as_bytes()
            .chunks(2)
            .map(|pair| String::from_utf8_lossy(pair).to_string())
            .collect::<Vec<_>>()
            .join(":")
    };
    let (root_mac, station_mac) = (mac(&mut lab, root), mac(&mut lab, station));

    assert_eq!(
        exec(&mut lab, root, "show radio brief"),
        "Interface    Role      State      Channel  Width\n\
         Dot11Radio0  root      up         5745     40\n"
    );
    assert_eq!(
        exec(&mut lab, root, "show radio Dot11Radio0"),
        format!(
            "interface: Dot11Radio0\nrole: root\nstate: up\nssid: TOWERS\naddress: {root_mac}\n\
             channel: 5745\nwidth: 40\noffset: 10\nconfigured-channel: 5745\nscan-list: default\n\
             country: zz\nregulatory: normal\ntx-power: 23\nnoise-floor: -92\nstations: 1\n\
             max-stations: 1\nroot-address:\n"
        )
    );
    // The non-root names its root; its own width and offset are its settings.
    let detail = exec(&mut lab, station, "show radio Dot11Radio0");
    assert!(detail.contains("\nchannel: 5745\n"), "{detail}");
    assert!(detail.contains("\nconfigured-channel: auto\n"), "{detail}");
    assert!(
        detail.ends_with(&format!("root-address: {root_mac}\n")),
        "{detail}"
    );
    // 23 dBm less 78 dB at the station, 20 dBm less 78 dB at the root, over a
    // 40 MHz floor of -92 dBm: 37 dB and 34 dB, both above the top modulation.
    assert_eq!(
        exec(&mut lab, root, "show radio peers"),
        format!(
            "Interface    Address            Name     Signal  Remote  Noise  SNR  TxRate  RxRate  Uptime\n\
             Dot11Radio0  {station_mac}  TOWER-B  -58     -55     -92    34   360.0   360.0   603\n"
        )
    );
    assert_eq!(
        exec(&mut lab, station, "show radio peers"),
        format!(
            "Interface    Address            Name     Signal  Remote  Noise  SNR  TxRate  RxRate  Uptime\n\
             Dot11Radio0  {root_mac}  TOWER-A  -55     -58     -92    37   360.0   360.0   603\n"
        )
    );
    let channels = exec(&mut lab, root, "show radio channels Dot11Radio0");
    assert!(
        channels.starts_with(
            "Channel  Widths    MaxPower  Flags\n\
             5180     20,40,80  20        indoor\n"
        ),
        "{channels}"
    );
    assert!(channels.contains("\n5500     20,40,80  27        radar\n"));
    assert!(channels.contains("\n5745     20,40,80  30        -\n"));
    assert!(channels.ends_with("\n5825     20        30        -\n"));
    assert_eq!(
        exec(&mut lab, station, "show radio scan-list Dot11Radio0"),
        "5745,5765,5785\n"
    );
    // The lab's clock, from Monday 1 January 2024, in the dialect's own form.
    assert_eq!(
        exec(&mut lab, root, "show clock"),
        "00:10:08 UTC Mon Jan 1 2024\n"
    );
}

#[test]
fn the_bridge_and_its_own_address_are_what_the_far_radio_learns() {
    // A host behind each radio, the radios managed on their bridges.
    let mut lab = Lab::new("bridges");
    let (a, b) = (radio(&mut lab, "TOWER-A"), radio(&mut lab, "TOWER-B"));
    let pc = lab.add_node("pc", Some("PC1"), 0.0, 0.0).unwrap();
    lab.set_host_config(
        pc,
        HostConfig {
            ip: Some("10.0.0.10".into()),
            mask: Some("255.255.255.0".into()),
            ..HostConfig::default()
        },
    )
    .unwrap();
    lab.add_link(pc, "Ethernet0", a, "GigabitEthernet0", CableKind::Auto)
        .unwrap();
    air(&mut lab, a, b, 78.0);
    for (node, ip) in [(a, "10.0.0.1"), (b, "10.0.0.2")] {
        let outcome = lab
            .configure(
                node,
                &[
                    "interface BVI1".to_string(),
                    format!("ip address {ip} 255.255.255.0"),
                ],
            )
            .unwrap();
        assert!(outcome.ok, "{outcome:?}");
    }
    set(
        &mut lab,
        a,
        &["role root", "ssid T", "key K", "channel 5745"],
    );
    set(
        &mut lab,
        b,
        &["role non-root", "ssid T", "key K", "scan-list 5745"],
    );
    lab.advance(10 * SECOND);
    assert!(exec(&mut lab, pc, "ping 10.0.0.2").contains("Reply from 10.0.0.2"));

    // `show interfaces` lists the bridge with its own address ...
    let shown = exec(&mut lab, b, "show interfaces BVI1");
    assert!(
        shown.starts_with("BVI1 is up, line protocol is up\n"),
        "{shown}"
    );
    let bridge_mac = shown
        .split("Hardware is BVI, address is ")
        .nth(1)
        .and_then(|rest| rest.split_whitespace().next())
        .unwrap()
        .to_string();
    let ports = exec(&mut lab, b, "show interfaces");
    for port in ["GigabitEthernet0", "Dot11Radio0"] {
        let block = ports.split(&format!("{port} is ")).nth(1).unwrap();
        assert!(
            !block
                .lines()
                .nth(1)
                .unwrap_or_default()
                .contains(&bridge_mac),
            "{port} has the bridge's address"
        );
    }
    // ... which is the address the far radio learned the far end by, on the
    // radio side, and the host's on the wired side.
    let table = exec(&mut lab, a, "show mac address-table");
    assert!(
        table.contains(&format!("   1    {bridge_mac}    DYNAMIC     Do0\n")),
        "{table}"
    );
    // The far radio's own traffic leaves by its bridge: its ARP entries are
    // on BVI1, and the near radio learns the far one's bridge address.
    assert!(exec(&mut lab, b, "ping 10.0.0.10").contains("!!!!"));
    let arp = exec(&mut lab, b, "show arp");
    assert!(arp.contains("Internet  10.0.0.10"), "{arp}");
    assert!(
        arp.lines()
            .all(|l| l.starts_with("Protocol") || l.ends_with("BVI1")),
        "{arp}"
    );
    let far = exec(&mut lab, b, "show mac address-table");
    assert!(
        far.contains("DYNAMIC     Do0"),
        "the host is across the air:\n{far}"
    );
}

#[test]
fn a_non_root_with_two_roots_in_range_takes_the_first_in_its_list() {
    for (list, expected) in [("5745,5765", "R1"), ("5765,5745", "R2")] {
        let mut lab = Lab::new("two roots");
        let (r1, r2, s) = (
            radio(&mut lab, "R1"),
            radio(&mut lab, "R2"),
            radio(&mut lab, "S"),
        );
        air(&mut lab, r1, s, 80.0);
        air(&mut lab, r2, s, 70.0);
        set(
            &mut lab,
            r1,
            &["role root", "ssid N", "key K", "channel 5745"],
        );
        set(
            &mut lab,
            r2,
            &["role root", "ssid N", "key K", "channel 5765"],
        );
        set(
            &mut lab,
            s,
            &[
                "role non-root",
                "ssid N",
                "key K",
                &format!("scan-list {list}"),
            ],
        );
        lab.advance(30 * SECOND);
        let peers = exec(&mut lab, s, "show radio peers");
        assert_eq!(peers.lines().count(), 2, "{peers}");
        assert!(
            peers.contains(&format!("  {expected}  ")),
            "{list}: {peers}"
        );
    }
}

#[test]
fn a_root_takes_no_more_stations_than_it_is_set_to() {
    let mut lab = Lab::new("capacity");
    let (r, s1, s2) = (
        radio(&mut lab, "R"),
        radio(&mut lab, "S1"),
        radio(&mut lab, "S2"),
    );
    air(&mut lab, r, s1, 78.0);
    air(&mut lab, r, s2, 78.0);
    set(
        &mut lab,
        r,
        &["role root", "ssid N", "key K", "channel 5745"],
    );
    set(
        &mut lab,
        s1,
        &["role non-root", "ssid N", "key K", "scan-list 5745"],
    );
    lab.advance(SECOND);
    set(
        &mut lab,
        s2,
        &["role non-root", "ssid N", "key K", "scan-list 5745"],
    );
    lab.advance(60 * SECOND);
    assert_eq!(state(&mut lab, s1), "up");
    assert_eq!(state(&mut lab, s2), "searching", "max-stations is 1");
    // The place S1 leaves is S2's 5 s later.
    let left = lab.now();
    set(&mut lab, s1, &["role off"]);
    lab.take_events();
    lab.advance(60 * SECOND);
    assert_eq!(came_up(&lab.take_events(), s2), [left + 5 * SECOND]);
    // Two places: both are served.
    set(&mut lab, r, &["max-stations 2"]);
    set(&mut lab, s1, &["role non-root"]);
    lab.advance(60 * SECOND);
    assert_eq!(
        exec(&mut lab, r, "show radio peers").lines().count(),
        3,
        "two stations"
    );
}

#[test]
fn a_radio_cable_joins_two_radio_ports_and_nothing_else() {
    let mut lab = Lab::new("cables");
    let (a, b) = (radio(&mut lab, "A"), radio(&mut lab, "B"));
    let sw = lab.add_node("switch", Some("SW1"), 0.0, 0.0).unwrap();
    let ap = lab.add_node("ap", Some("AP1"), 0.0, 0.0).unwrap();
    let loss = CableKind::Radio { path_loss_db: 78.0 };
    assert!(
        lab.add_link(a, "GigabitEthernet0", b, "Dot11Radio0", loss)
            .is_err()
    );
    assert!(
        lab.add_link(a, "Dot11Radio0", ap, "Dot11Radio0", loss)
            .is_err()
    );
    assert!(
        lab.add_link(a, "Dot11Radio0", sw, "FastEthernet0/1", CableKind::Auto)
            .is_err(),
        "a wire never reaches a radio port"
    );
    for bad in [-1.0, 201.0, f64::NAN, f64::INFINITY] {
        assert!(
            lab.add_link(
                a,
                "Dot11Radio0",
                b,
                "Dot11Radio0",
                CableKind::Radio { path_loss_db: bad }
            )
            .is_err(),
            "{bad}"
        );
    }
    let link = air(&mut lab, a, b, 78.0);
    assert!(
        lab.add_link(b, "Dot11Radio0", a, "Dot11Radio0", loss)
            .is_err()
    );
    // A radio port hears every radio it has a cable to, and has no duplex.
    let c = radio(&mut lab, "C");
    air(&mut lab, a, c, 90.0);
    assert!(lab.inject(Fault::DuplexMismatch { link }).is_err());
    assert!(lab.inject(Fault::LinkDown { link }).is_ok());
    // The wired port stays an ordinary port.
    lab.add_link(
        a,
        "GigabitEthernet0",
        sw,
        "FastEthernet0/1",
        CableKind::Auto,
    )
    .unwrap();
    assert_eq!(lab.free_interfaces(a), Vec::<String>::new());
}

#[test]
fn a_lab_with_radios_saves_and_loads_unchanged() {
    let (mut lab, root, _station, link) = pair("5745");
    lab.set_node_options(
        root,
        NodeOptions {
            accepts_disallowed: true,
            ..NodeOptions::default()
        },
    )
    .unwrap();
    lab.advance(10 * SECOND);
    let spec = lab.to_spec();
    let text = serde_json::to_string(&spec).unwrap();
    assert!(
        text.contains(r#""cable":{"radio":{"path_loss_db":78.0}}"#),
        "{text}"
    );
    assert!(text.contains(r#""options":{"accepts_disallowed":true"#));
    let loaded: LabSpec = serde_json::from_str(&text).unwrap();
    assert_eq!(loaded, spec);
    let mut copy = Lab::from_spec(&loaded).unwrap();
    assert_eq!(copy.to_spec(), spec);
    copy.advance(10 * SECOND);
    assert!(link_up(&copy, link));
    for node in [root, 2] {
        assert_eq!(
            copy.running_config(node).unwrap(),
            lab.running_config(node).unwrap()
        );
    }
    // A lab file that leaves the loss out gets the default one.
    let mut spec = loaded;
    let file = serde_json::to_string(&spec)
        .unwrap()
        .replace(r#"{"radio":{"path_loss_db":78.0}}"#, r#"{"radio":{}}"#);
    spec = serde_json::from_str(&file).unwrap();
    assert_eq!(spec.links[0].cable, CableKind::Radio { path_loss_db: 78.0 });
    // A node that leaves its options out has them all off.
    let plain: NodeSpec = serde_json::from_str(r#"{"name":"X","model":"radio-bridge"}"#).unwrap();
    assert_eq!(plain.options, NodeOptions::default());
}

/// Move the clock `span` forward in `steps` parts that add up to it exactly.
fn walk(lab: &mut Lab, span: u64, steps: u64) {
    let part = span / steps;
    for _ in 1..steps {
        lab.advance(part);
    }
    lab.advance(span - part * (steps - 1));
}

/// The instants at which a station searching from the start comes up, on a
/// root of its name that begins serving on `channel` `root_late` later, the
/// clock moved in `steps` parts.
fn found(scan_list: &str, channel: &str, root_late: u64, steps: u64) -> Vec<u64> {
    let mut lab = Lab::new("walk");
    let root = radio(&mut lab, "R");
    let station = radio(&mut lab, "S");
    air(&mut lab, root, station, 78.0);
    set(
        &mut lab,
        station,
        &[
            "role non-root",
            "ssid W",
            "key K",
            &format!("scan-list {scan_list}"),
        ],
    );
    set(
        &mut lab,
        root,
        &["ssid W", "key K", &format!("channel {channel}")],
    );
    lab.take_events();
    walk(&mut lab, root_late, steps);
    set(&mut lab, root, &["role root"]);
    walk(&mut lab, 90 * SECOND, steps);
    came_up(&lab.take_events(), station)
}

#[test]
fn every_place_in_lists_of_several_lengths_is_found_at_its_own_instant() {
    let channels = [
        "5180", "5200", "5220", "5240", "5745", "5765", "5785", "5805",
    ];
    // A root that starts with the search, and one that starts later, off a
    // whole second: the walk counts from whichever began last.
    for root_late in [0, 1_234_567] {
        for length in [1, 2, 4, 8] {
            let list = channels[..length].join(",");
            for position in 1..=length {
                let at = root_late + (2 * position as u64 + 3) * SECOND;
                for steps in [1, 997] {
                    assert_eq!(
                        found(&list, channels[position - 1], root_late, steps),
                        [at],
                        "{list}, position {position}, root {root_late} µs late, {steps} steps"
                    );
                }
            }
        }
        // `default` is every channel the country lists, in its order; a written
        // list keeps only what the country allows, so 5123 takes no place.
        // `default` among frequencies, as preparing a station writes it, walks
        // in the order written.
        for (list, channel, position) in [
            ("default", "5180", 1),
            ("default", "5745", 20),
            ("default", "5825", 24),
            ("5123,5745", "5745", 1),
            ("default,5745,5795", "5745", 20),
            ("5765,default", "5765", 1),
            ("5765,default", "5180", 2),
        ] {
            let at = root_late + (2 * position + 3) * SECOND;
            for steps in [1, 997] {
                assert_eq!(
                    found(list, channel, root_late, steps),
                    [at],
                    "{list}, {channel}, {steps} steps"
                );
            }
        }
    }
}

#[test]
fn the_walk_is_timed_from_whichever_began_last_the_root_the_search_or_the_air() {
    // 5745 is second in the station's list: 7 s of walk.
    const WALK: u64 = 7 * SECOND;
    let station_settings = ["role non-root", "ssid W", "key K", "scan-list 5180,5745"];
    let root_settings = ["role root", "ssid W", "key K", "channel 5745"];

    // The root serves from the start; the search begins 30 s later.
    let mut lab = Lab::new("search late");
    let (root, station) = (radio(&mut lab, "R"), radio(&mut lab, "S"));
    air(&mut lab, root, station, 78.0);
    set(&mut lab, root, &root_settings);
    lab.advance(30 * SECOND);
    set(&mut lab, station, &station_settings);
    lab.advance(60 * SECOND);
    assert_eq!(came_up(&lab.take_events(), station), [30 * SECOND + WALK]);

    // Both are ready from the start and hear each other only once the cable
    // is laid, 50 s later.
    let mut lab = Lab::new("air late");
    let (root, station) = (radio(&mut lab, "R"), radio(&mut lab, "S"));
    set(&mut lab, root, &root_settings);
    set(&mut lab, station, &station_settings);
    lab.advance(50 * SECOND);
    let link = air(&mut lab, root, station, 78.0);
    lab.advance(10 * SECOND);
    assert_eq!(came_up(&lab.take_events(), station), [50 * SECOND + WALK]);

    // A fault takes the air away at 100 s; when it clears at 130 s the walk
    // starts again from then, not from when the link dropped.
    advance_to(&mut lab, 100 * SECOND);
    let fault = lab.inject(Fault::LinkDown { link }).unwrap();
    lab.advance(30 * SECOND);
    assert!(!link_up(&lab, link));
    assert_eq!(state(&mut lab, station), "searching");
    lab.clear_fault(fault);
    advance_to(&mut lab, 130 * SECOND + WALK - 1);
    assert!(!link_up(&lab, link), "found before its walk");
    lab.advance(1);
    assert!(link_up(&lab, link));
    assert_eq!(came_up(&lab.take_events(), station), [130 * SECOND + WALK]);
}

#[test]
fn a_root_that_starts_again_on_the_same_channel_is_followed_again() {
    let (mut lab, root, station, link) = pair("5745");
    set(&mut lab, root, &["width 40", "offset 10"]);
    lab.advance(30 * SECOND);
    assert!(link_up(&lab, link));
    lab.take_events();

    // Power and room are not a restart: the association found at 5 s holds,
    // and at 40 s it is 35 s old.
    set(&mut lab, root, &["tx-power 12", "max-stations 2"]);
    lab.advance(10 * SECOND);
    assert!(link_up(&lab, link));
    let peers = exec(&mut lab, station, "show radio peers");
    assert!(peers.trim_end().ends_with(" 35"), "{peers}");

    // The other side of the control channel is a new channel layout: the root
    // starts again on 5745 and its station follows it round its walk.
    let moved = lab.now();
    set(&mut lab, root, &["offset -10"]);
    assert!(!link_up(&lab, link), "a restart drops the station");
    advance_to(&mut lab, moved + 5 * SECOND - 1);
    assert!(!link_up(&lab, link));
    lab.advance(1);
    assert!(link_up(&lab, link));
    assert_eq!(came_up(&lab.take_events(), station), [moved + 5 * SECOND]);
}

#[test]
fn lowering_max_stations_sends_away_the_station_that_joined_last() {
    let mut lab = Lab::new("capacity");
    let (r, s1, s2) = (
        radio(&mut lab, "R"),
        radio(&mut lab, "S1"),
        radio(&mut lab, "S2"),
    );
    air(&mut lab, r, s1, 78.0);
    air(&mut lab, r, s2, 78.0);
    set(
        &mut lab,
        r,
        &[
            "role root",
            "ssid N",
            "key K",
            "channel 5745",
            "max-stations 2",
        ],
    );
    // S2 is created second and so has the higher node id; it joins first.
    set(
        &mut lab,
        s2,
        &["role non-root", "ssid N", "key K", "scan-list 5745"],
    );
    lab.advance(SECOND);
    set(
        &mut lab,
        s1,
        &["role non-root", "ssid N", "key K", "scan-list 5745"],
    );
    lab.advance(30 * SECOND);
    assert_eq!(
        (state(&mut lab, s1), state(&mut lab, s2)),
        ("up".into(), "up".into())
    );

    set(&mut lab, r, &["max-stations 1"]);
    assert_eq!(state(&mut lab, s2), "up", "the first to join stays");
    assert_eq!(state(&mut lab, s1), "searching");
    assert_eq!(exec(&mut lab, r, "show radio peers").lines().count(), 2);
}

#[test]
fn a_stored_setting_survives_a_restart_whatever_the_option_says_now() {
    let (mut lab, root, station, link) = pair("5745");
    lab.set_node_options(
        root,
        NodeOptions {
            accepts_disallowed: true,
            ..NodeOptions::default()
        },
    )
    .unwrap();
    set(&mut lab, root, &["channel 5123"]);
    lab.set_node_options(root, NodeOptions::default()).unwrap();
    let before = lab.running_config(root).unwrap();
    assert!(before.contains(" channel=5123 "), "{before}");

    lab.set_power(root, false);
    lab.set_power(root, true);
    assert_eq!(
        lab.running_config(root).unwrap(),
        before,
        "nothing was lost"
    );
    assert_eq!(lab.startup_errors(root), Vec::new());
    assert_eq!(state(&mut lab, root), "down", "on a channel it cannot use");

    // Typed, a channel the country does not allow is refused as always.
    assert_eq!(
        exec(&mut lab, root, "radio Dot11Radio0 set channel 5124"),
        "% channel 5124 is not allowed in country zz\n"
    );
    set(&mut lab, root, &["channel 5745"]);
    lab.advance(10 * SECOND);
    assert!(link_up(&lab, link));
    assert_eq!(state(&mut lab, station), "up");

    // A lab file written that way boots the same: down, with every setting.
    let line = "radio Dot11Radio0 role=root ssid=N key=FileKey9 channel=5500 width=20 \
                offset=0 scan-list=default country=zx regulatory=normal max-stations=1 \
                tx-power=20";
    let copy = Lab::from_spec(&LabSpec {
        nodes: vec![NodeSpec {
            name: "FILE".into(),
            model: "radio-bridge".into(),
            startup_config: Some(format!("{line}\nend\n")),
            ..NodeSpec::default()
        }],
        ..LabSpec::default()
    })
    .unwrap();
    let id = copy.node_by_name("FILE").unwrap();
    assert_eq!(copy.startup_errors(id), Vec::new());
    assert!(copy.running_config(id).unwrap().contains(line));
}

#[test]
fn the_key_is_in_the_configuration_and_in_nothing_else_the_radio_says() {
    let marker = "Kx9Marker-77";
    let (mut lab, root, station, _) = pair("5745");
    let pc = lab.add_node("pc", Some("PC1"), 0.0, 0.0).unwrap();
    lab.add_link(pc, "Ethernet0", root, "GigabitEthernet0", CableKind::Auto)
        .unwrap();
    for node in [root, station] {
        set(&mut lab, node, &[&format!("key {marker}")]);
    }
    // A refused line that carries the key changes nothing and echoes nothing.
    let refused = lab
        .configure(
            root,
            &[format!("radio Dot11Radio0 key=Other{marker} channel=5123")],
        )
        .unwrap();
    assert!(!refused.ok);
    assert!(!refused.lines[0].output.contains(marker), "{refused:?}");
    assert_eq!(
        exec(
            &mut lab,
            root,
            &format!("radio Dot11Radio0 set key {marker}\"")
        ),
        "% invalid value\n"
    );
    lab.advance(30 * SECOND);
    assert_eq!(state(&mut lab, station), "up");

    for node in [root, station] {
        for config in [
            "show running-config",
            "show startup-config",
            "write terminal",
        ] {
            let out = exec(&mut lab, node, config);
            assert_eq!(
                out.matches(&format!("key={marker} ")).count(),
                1,
                "{config}:\n{out}"
            );
        }
        for read in [
            "show version",
            "show inventory",
            "show clock",
            "show users",
            "show logging",
            "show interfaces",
            "show interfaces description",
            "show interfaces counters",
            "show ip interface",
            "show ip interface brief",
            "show arp",
            "show ip route",
            "show mac address-table",
            "show cdp neighbors detail",
            "show lldp neighbors detail",
            "show processes cpu",
            "show memory statistics",
            "show snmp",
            "show line",
            "show radio brief",
            "show radio Dot11Radio0",
            "show radio peers",
            "show radio channels Dot11Radio0",
            "show radio scan-list Dot11Radio0",
        ] {
            let out = exec(&mut lab, node, read);
            assert!(!out.contains(marker), "{read} printed the key:\n{out}");
        }
    }
    let events = format!("{:?}", lab.take_events());
    assert!(!events.contains(marker), "an event carries the key");
    let snapshot = serde_json::to_string(&lab.snapshot()).unwrap();
    assert!(!snapshot.contains(marker));
}

#[test]
fn the_radio_clock_is_the_labs_and_a_restart_does_not_reset_it() {
    let mut lab = Lab::new("clock");
    let node = radio(&mut lab, "R");
    lab.advance(3_725 * SECOND);
    assert_eq!(
        exec(&mut lab, node, "show clock"),
        "01:02:05 UTC Mon Jan 1 2024\n"
    );
    lab.set_power(node, false);
    lab.advance(55 * SECOND);
    lab.set_power(node, true);
    lab.advance(86_400 * SECOND);
    assert_eq!(
        exec(&mut lab, node, "show clock"),
        "01:03:00 UTC Tue Jan 2 2024\n"
    );
    // What a restart does reset is the uptime a restart test reads.
    let version = exec(&mut lab, node, "show version");
    assert!(version.contains("\nR uptime is 1 day\n"), "{version}");
}

#[test]
fn the_bridge_interface_can_be_taken_away_and_made_again() {
    let mut lab = Lab::new("bvi");
    let node = radio(&mut lab, "R");
    let lines = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
    let outcome = lab
        .configure(
            node,
            &lines(&["interface BVI1", "ip address 10.0.0.1 255.255.255.0"]),
        )
        .unwrap();
    assert!(outcome.ok, "{outcome:?}");
    assert!(
        lab.configure(node, &lines(&["no interface BVI1"]))
            .unwrap()
            .ok
    );
    assert!(!lab.running_config(node).unwrap().contains("interface BVI1"));
    let outcome = lab
        .configure(
            node,
            &lines(&["interface BVI1", "ip address 10.0.0.2 255.255.255.0"]),
        )
        .unwrap();
    assert!(outcome.ok, "{outcome:?}");
    let brief = exec(&mut lab, node, "show ip interface brief");
    assert!(
        brief
            .lines()
            .any(|l| l.split_whitespace().take(2).eq(["BVI1", "10.0.0.2"])),
        "{brief}"
    );
    // It is the radio's one bridge: there is no second one to make.
    assert!(!lab.configure(node, &lines(&["interface BVI2"])).unwrap().ok);
}

#[test]
fn the_radio_bridge_is_kept_out_of_the_catalog() {
    assert!(catalog().iter().all(|m| m.id != "radio-bridge"));
    assert_eq!(
        radio_catalog()
            .iter()
            .map(|m| m.id.as_str())
            .collect::<Vec<_>>(),
        ["radio-bridge"]
    );
}

// ------------------------------------------------------------------- fuzz

struct Dice(u64);

impl Dice {
    fn roll(&mut self, sides: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        ((self.0 >> 33) as usize) % sides
    }

    fn pick<'a>(&mut self, from: &[&'a str]) -> &'a str {
        from[self.roll(from.len())]
    }

    fn one_of<T: Clone>(&mut self, from: &[T]) -> T {
        from[self.roll(from.len())].clone()
    }

    /// A transmitter as a lab file could state it: mostly a possible one, and
    /// now and then one that has something wrong with it.
    fn source(&mut self) -> RfSource {
        let text = |word: &str| Some(word.to_string());
        let mut source = RfSource {
            node: self.pick(&["R0", "R1", "R2"]).into(),
            centre_mhz: self.one_of(&[5745, 5755, 5765, 5775, 5500, 5180, 5190, 5250]),
            width_mhz: self.one_of(&[20, 20, 20, 40, 40, 80, 160]),
            level_dbm: self.one_of(&[-95.0, -80.0, -70.0, -55.0, -30.0]),
            decodable: self.roll(3) > 0,
            busy: self.one_of(&[
                RfBusy::Constant(1.0),
                RfBusy::Constant(0.0),
                RfBusy::Constant(0.5),
                RfBusy::Constant(0.93),
                RfBusy::Weekly([0.0, 1.0, 0.7, 0.95].repeat(42)),
            ]),
            penalty: self.one_of(&[None, None, Some(3.0), Some(25.0)]),
            control_mhz: None,
            address: self.one_of(&[None, None, None, text("02:00:00:00:00:01")]),
            ssid: self.one_of(&[None, text("SHOP")]),
            name: self.one_of(&[None, text("shop-1")]),
        };
        if self.roll(6) == 0 {
            match self.roll(8) {
                0 => source.node = self.pick(&["PC", "X", ""]).into(),
                1 => source.centre_mhz = self.one_of(&[0, 5747, u32::MAX]),
                2 => source.width_mhz = self.one_of(&[0, 5, 10, 60, u32::MAX]),
                3 => source.level_dbm = self.one_of(&[-121.0, 1.0, f64::NAN, f64::INFINITY]),
                4 => source.busy = RfBusy::Weekly(vec![0.5; self.roll(170)]),
                5 => source.penalty = self.one_of(&[Some(-1.0), Some(f64::NAN)]),
                6 => source.control_mhz = self.one_of(&[Some(5745), Some(5765), Some(0)]),
                _ => source.ssid = text("two words"),
            }
        }
        source
    }
}

impl Dice {
    fn guard_fault(&mut self, node: NodeId) -> Fault {
        let property = self.pick(&PROPERTIES).to_string();
        match self.roll(10) {
            0 => Fault::GuardRunsAtOnce { node },
            1 => Fault::GuardRunsLate {
                node,
                by_s: self.one_of(&[0, 7, u32::MAX]),
            },
            2 => Fault::GuardDueEarly { node },
            3 => Fault::GuardNoNextRun { node },
            4 => Fault::GuardKeepsEntry { node },
            5 => Fault::GuardRemoveKeepsEntry { node },
            6 => Fault::GuardStopsAfterRemove { node },
            7 => Fault::SettingNotTaken { node, property },
            8 => Fault::SetAlsoChanges { node, property },
            _ => Fault::ClockStep {
                node,
                by_s: self.one_of(&[-90, 3600, 315_360_000, -315_360_000, i64::MIN]),
            },
        }
    }

    /// A line about the schedule: mostly one that is taken, and its body made
    /// of lines that are and are not.
    fn schedule_line(&mut self) -> String {
        let name = self.pick(&["a", "b", "c", "nocturne-guard-2", "x=y", "\"a\""]);
        if self.roll(5) == 0 {
            return format!("schedule remove {name}");
        }
        let mut body: Vec<String> = Vec::new();
        for _ in 0..1 + self.roll(4) {
            body.push(match self.roll(9) {
                0 => "schedule remove a".to_string(),
                1 | 2 => "log mark \"m; n | o\"".to_string(),
                3 => {
                    let property = self.pick(&PROPERTIES);
                    format!(
                        "radio do0 set {property} {}",
                        self.pick(plausible(property))
                    )
                }
                4 => "schedule add c startup interval 4 run \"schedule remove c; x\"".to_string(),
                5 => self
                    .pick(&[
                        "radio do0 scan",
                        "ping 10.0.0.1",
                        "reload",
                        "exit",
                        "disable",
                    ])
                    .to_string(),
                6 => "configure terminal; interface do0; no shutdown; end".to_string(),
                7 => self.pick(&["", " ", "\\", "\"", "x\ty", "ünï"]).to_string(),
                _ => "show clock".to_string(),
            });
        }
        let body = body.join("; ").replace('\\', "\\\\").replace('"', "\\\"");
        let every = self.pick(&["1", "3", "20", "0", "31536000", "-1", "99999999999"]);
        let close = self.pick(&["\"", "\"", "\"", "\"", "", "\" x", "\\\""]);
        format!("schedule add {name} startup interval {every} run \"{body}{close}")
    }
}

/// The radio's export line, taken apart as the lab profile's `line_parser`
/// does: a find-all of `(?P<key>[a-z-]+)=(?P<value>\S+)`.
fn pairs(line: &str) -> Vec<(String, String)> {
    line.split_whitespace()
        .filter_map(|word| word.split_once('='))
        .filter(|(key, value)| {
            !key.is_empty()
                && key.bytes().all(|b| b.is_ascii_lowercase() || b == b'-')
                && !value.is_empty()
        })
        .map(|(key, value)| (key.to_string(), value.to_string()))
        .collect()
}

/// Values each property takes (and a few it does not).
fn plausible(property: &str) -> &'static [&'static str] {
    match property {
        "role" => &["root", "non-root", "off", "non-root"],
        "ssid" => &["N", "N", "N", "other"],
        "key" => &["K", "K", "K", "other"],
        "channel" => &[
            "5745", "5765", "5805", "5825", "5180", "5500", "auto", "5123",
        ],
        "width" => &["20", "40", "80"],
        "offset" => &["0", "10", "-10", "30", "-30"],
        "scan-list" => &[
            "default",
            "5745",
            "5765,5745",
            "5180,5200,5745,5765,5805",
            "5123",
            "default,5745,5795",
            "5805,default",
        ],
        "country" => &["zz", "zx"],
        "regulatory" => &["normal", "test", "normal"],
        "max-stations" => &["1", "2", "3"],
        "tx-power" => &["0", "17", "23", "30"],
        _ => &["x"],
    }
}

const PROPERTIES: [&str; 11] = [
    "role",
    "ssid",
    "key",
    "channel",
    "width",
    "offset",
    "scan-list",
    "country",
    "regulatory",
    "max-stations",
    "tx-power",
];

#[test]
fn no_radio_input_panics_and_every_state_it_leaves_types_back() {
    let long = "x".repeat(300);
    let values: Vec<&str> = vec![
        "root",
        "non-root",
        "off",
        "auto",
        "5745",
        "5765",
        "5825",
        "5123",
        "5500",
        "99999",
        "0",
        "-10",
        "10",
        "30",
        "-30",
        "20",
        "40",
        "80",
        "160",
        "default",
        "5745,5765",
        "5765,5745,5765",
        "5745,,5765",
        "default,5560,default",
        "default,",
        ",",
        "5180,5200,5220,5240,5745",
        "zz",
        "zx",
        "us",
        "normal",
        "test",
        "1",
        "2",
        "2007",
        "2008",
        "23",
        "31",
        "-1",
        "N",
        "K",
        "a=b",
        "\"q\"",
        "ünï",
        "18446744073709551616",
        "-99999999999999999999",
        &long,
    ];
    let properties: Vec<&str> = PROPERTIES
        .iter()
        .copied()
        .chain(["colour", "ro", "sc", "max"])
        .collect();
    let interfaces = [
        "Dot11Radio0",
        "do0",
        "Dot11Radio1",
        "GigabitEthernet0",
        "BVI1",
        "x",
        "Dot11Radio0.1",
    ];
    let reads = [
        "show radio brief",
        "show radio peers",
        "show radio Dot11Radio0",
        "show radio channels Dot11Radio0",
        "show radio scan-list do0",
        "show radio channels",
        "show radio x",
        "show running-config",
        "show interfaces",
        "show mac address-table",
        "show clock",
        "show schedule",
        "show schedule a",
        "show log marks",
    ];

    let mut lab = Lab::new("fuzz");
    let radios: Vec<NodeId> = (0..3).map(|i| radio(&mut lab, &format!("R{i}"))).collect();
    let pc = lab.add_node("pc", Some("PC"), 0.0, 0.0).unwrap();
    lab.add_link(
        pc,
        "Ethernet0",
        radios[0],
        "GigabitEthernet0",
        CableKind::Auto,
    )
    .unwrap();
    for (i, j) in [(0, 1), (0, 2), (1, 2)] {
        air(&mut lab, radios[i], radios[j], 70.0 + 5.0 * i as f64);
    }
    for (index, node) in radios.iter().enumerate() {
        let role = if index == 0 {
            "role root"
        } else {
            "role non-root"
        };
        set(&mut lab, *node, &[role, "ssid N", "key K"]);
    }

    let mut dice = Dice(0x00D1_0C0D);
    let mut accepted = 0;
    let mut linked_checks = 0;
    let mut consoles = Vec::new();
    let (mut airs, mut tables, mut ran) = (0, 0, 0);
    for round in 0..4000 {
        // Now and then a working arrangement again, so that what follows
        // meets associated radios and not only broken ones.
        if round % 100 == 0 {
            for console in consoles.drain(..) {
                lab.console_close(console);
            }
            repair(&mut lab, &radios);
            assert!(
                check_invariants(&mut lab, &radios, round),
                "round {round}: the repaired arrangement links"
            );
        }
        let node = radios[dice.roll(radios.len())];
        match dice.roll(29) {
            0..=6 => {
                let property = dice.pick(&properties);
                // Half the time a value the property takes, so that the
                // accepted paths are walked as often as the refused ones.
                let value = if dice.roll(2) == 0 {
                    dice.pick(plausible(property))
                } else {
                    dice.pick(&values)
                };
                let radio = if dice.roll(4) == 0 {
                    dice.pick(&interfaces)
                } else {
                    "Dot11Radio0"
                };
                let command = format!("radio {radio} set {property} {value}");
                if lab.exec(node, &command).is_ok_and(|out| out.is_empty()) {
                    accepted += 1;
                }
            }
            7 => {
                let _ = lab.exec(node, dice.pick(&reads));
            }
            8 => {
                let mut line = format!("radio {}", dice.pick(&interfaces));
                for _ in 0..dice.roll(13) {
                    line.push_str(&format!(
                        " {}={}",
                        dice.pick(&properties),
                        dice.pick(&values)
                    ));
                }
                let _ = lab.configure(node, &[line]);
            }
            9 => {
                let shut = if dice.roll(3) == 0 {
                    "shutdown"
                } else {
                    "no shutdown"
                };
                let _ = lab.configure(node, &["interface Dot11Radio0".into(), shut.into()]);
            }
            10 => {
                let on = lab
                    .snapshot()
                    .nodes
                    .iter()
                    .any(|n| n.id == node && n.powered);
                // Off now and then; back on more often than not.
                if !on || dice.roll(3) == 0 {
                    lab.set_power(node, !on);
                }
            }
            11 => {
                let other = radios[dice.roll(radios.len())];
                let existing: Vec<LinkId> = lab
                    .snapshot()
                    .links
                    .iter()
                    .filter(|l| matches!(l.cable, CableKind::Radio { .. }))
                    .map(|l| l.id)
                    .collect();
                if dice.roll(4) == 0 && !existing.is_empty() {
                    let _ = lab.remove_link(existing[dice.roll(existing.len())]);
                } else {
                    let loss = [-5.0, 0.0, 60.0, 78.0, 140.0, 200.5, f64::NAN][dice.roll(7)];
                    let _ = lab.add_link(
                        node,
                        "Dot11Radio0",
                        other,
                        "Dot11Radio0",
                        CableKind::Radio { path_loss_db: loss },
                    );
                }
            }
            12 => {
                let links: Vec<LinkId> = lab.snapshot().links.iter().map(|l| l.id).collect();
                if let Some(link) = links.get(dice.roll(links.len().max(1))) {
                    let fault = match dice.roll(4) {
                        0 => Fault::LinkDown { link: *link },
                        1 => Fault::Flapping {
                            link: *link,
                            period_s: 1 + dice.roll(20) as u32,
                        },
                        2 => Fault::PacketLoss {
                            link: *link,
                            percent: dice.roll(101) as u8,
                        },
                        _ => Fault::DuplexMismatch { link: *link },
                    };
                    let _ = lab.inject(fault);
                }
                if dice.roll(3) == 0
                    && let Some((id, _)) = lab.faults().first().cloned()
                {
                    lab.clear_fault(id);
                }
            }
            13 => {
                let options = NodeOptions {
                    accepts_disallowed: dice.roll(2) == 0,
                    list_change_restarts: dice.roll(2) == 0,
                    same_value_restarts: dice.roll(2) == 0,
                    retune_after_ms: dice.one_of(&[0, 0, 1, 700, 45_000, u32::MAX]),
                    software: dice.one_of(&[None, Some("2.0(1)".to_string())]),
                    unmarked_radar: dice.one_of(&[None, None, Some(5745), Some(5765)]),
                    site: dice.one_of(&[None, Some("Hill".to_string())]),
                    station_ports: dice.roll(2) == 0,
                };
                lab.set_node_options(node, options).unwrap();
            }
            // A scan somebody starts and leaves, or comes back to.
            14 => {
                if let Ok(console) = lab.console_open(node) {
                    let rounds = dice.pick(&["", " rounds 1", " rounds 2", " rounds 0"]);
                    let line = format!("enable\r\rradio do0 scan{rounds}\r");
                    lab.console_input(console, line.as_bytes());
                    consoles.push(console);
                }
            }
            15 if !consoles.is_empty() => {
                let index = dice.roll(consoles.len());
                if dice.roll(2) == 0 {
                    lab.console_input(consoles[index], b"\x03");
                } else {
                    lab.console_close(consoles.swap_remove(index));
                }
            }
            16 => {
                let scan = lab.exec(node, "radio Dot11Radio0 scan rounds 1");
                tables += usize::from(scan.is_ok_and(|out| out.lines().count() > 1));
            }
            17 => {
                let sources = (0..dice.roll(4)).map(|_| dice.source()).collect();
                airs += usize::from(lab.set_rf_sources(sources).is_ok());
            }
            18 => {
                let _ = lab.inject(match dice.roll(5) {
                    0 => Fault::ScanNeverEnds { node },
                    1 | 2 => Fault::Radar {
                        node,
                        control_mhz: dice.one_of(&[5745, 5765, 5500, 5180, 4000]),
                    },
                    _ => Fault::Interferer {
                        source: dice.source(),
                    },
                });
            }
            19 => {
                let _ = lab.inject(dice.guard_fault(node));
            }
            20 | 21 => {
                let line = dice.schedule_line();
                if dice.roll(3) == 0 {
                    let line = line.replacen("schedule add ", "schedule ", 1);
                    let _ = lab.configure(node, &[line]);
                } else {
                    let _ = lab.exec(node, &line);
                }
                ran += lab
                    .exec(node, "show log marks")
                    .map_or(0, |marks| marks.lines().count());
            }
            _ => lab.advance(dice.roll(90) as u64 * SECOND / 3),
        }

        if round % 25 == 24 {
            linked_checks += usize::from(check_invariants(&mut lab, &radios, round));
        }
    }
    assert!(
        accepted > 200,
        "the generator has to say something valid: {accepted}"
    );
    assert!(
        linked_checks >= 10,
        "random commands have to meet linked radios too: {linked_checks} of 160 checks"
    );
    assert!(
        airs > 50 && tables > 20,
        "and an air with something in it: {airs} airs, {tables} scans"
    );

    assert!(ran > 100, "and entries that run: {ran} marks");

    // Raw bytes typed at the privileged prompt, between radio commands.
    lab.set_power(radios[1], true);
    let console = lab.console_open(radios[1]).unwrap();
    lab.console_input(console, b"enable\r");
    for chunk in 0..200 {
        let bytes: Vec<u8> = (0..100).map(|_| dice.roll(256) as u8).collect();
        lab.console_input(console, &bytes);
        if chunk % 10 == 0 {
            lab.console_input(console, b"\x03\x15radio Dot11Radio0 set channel 5745\r");
        }
        let _ = lab.console_output(console);
        lab.advance(SECOND / 10);
    }
    check_invariants(&mut lab, &radios, 3000);
}

/// Every fault cleared, the air empty, every radio on, enabled and in hearing
/// of the others, one root and two non-roots of one name, and the time they
/// need to find each other: a minute, or more where radar keeps the root off
/// its channel and sends it to one with a wait.
fn repair(lab: &mut Lab, radios: &[NodeId]) {
    for (id, _) in lab.faults() {
        lab.clear_fault(id);
    }
    lab.set_rf_sources(Vec::new()).unwrap();
    for (i, j) in [(0, 1), (0, 2), (1, 2)] {
        // Refused where the two already hear each other.
        let _ = lab.add_link(
            radios[i],
            "Dot11Radio0",
            radios[j],
            "Dot11Radio0",
            CableKind::Radio { path_loss_db: 75.0 },
        );
    }
    for (index, node) in radios.iter().enumerate() {
        lab.set_power(*node, true);
        lab.set_node_options(*node, NodeOptions::default()).unwrap();
        for name in ["a", "b", "c", "nocturne-guard-2"] {
            lab.exec(*node, &format!("schedule remove {name}")).unwrap();
        }
        let _ = lab.configure(
            *node,
            &["interface Dot11Radio0".into(), "no shutdown".into()],
        );
        let role = if index == 0 { "root" } else { "non-root" };
        let line = format!(
            "radio Dot11Radio0 role={role} ssid=N key=K channel=5745 width=20 offset=0 \
             scan-list=default country=zz regulatory=normal max-stations=2"
        );
        let outcome = lab.configure(*node, &[line]).unwrap();
        assert!(outcome.ok, "{outcome:?}");
    }
    for _ in 0..3 {
        lab.advance(60 * SECOND);
        if state(lab, radios[1]) == "up" {
            break;
        }
    }
}

/// What must hold whatever the commands did: every radio's line names every
/// property once, in order; the running configuration boots back into
/// itself, and the lab's file into the same lab; a link is up exactly where a
/// radio says it is associated, and nowhere while a radio scans or listens
/// for radar. Says whether any radio link was up.
fn check_invariants(lab: &mut Lab, radios: &[NodeId], round: usize) -> bool {
    let spec = lab.to_spec();
    let read: LabSpec = serde_json::from_str(&serde_json::to_string(&spec).unwrap()).unwrap();
    assert_eq!(read.rf, spec.rf, "round {round}");
    assert_eq!(Lab::from_spec(&read).unwrap().rf_sources(), spec.rf);
    let snapshot = lab.snapshot();
    for node in radios {
        let view = snapshot.nodes.iter().find(|n| n.id == *node).unwrap();
        if !view.powered {
            continue;
        }
        let running = lab.running_config(*node).unwrap();
        let line = running
            .lines()
            .find(|l| l.starts_with("radio Dot11Radio0 "))
            .unwrap_or_else(|| panic!("round {round}: no radio line\n{running}"));
        let keys: Vec<String> = pairs(line).into_iter().map(|(key, _)| key).collect();
        assert_eq!(keys, PROPERTIES, "round {round}: {line}");

        let copy = Lab::from_spec(&LabSpec {
            nodes: vec![NodeSpec {
                name: view.name.clone(),
                model: "radio-bridge".into(),
                startup_config: Some(running.clone()),
                options: lab.node_options(*node).unwrap(),
                ..NodeSpec::default()
            }],
            ..LabSpec::default()
        })
        .unwrap();
        let id = copy.node_by_name(&view.name).unwrap();
        pretty_assertions::assert_eq!(copy.running_config(id).unwrap(), running, "round {round}");

        let associated = lab
            .exec(*node, "show radio Dot11Radio0")
            .unwrap()
            .lines()
            .any(|l| l.starts_with("root-address: "));
        let carried = snapshot.links.iter().any(|l| {
            l.up && matches!(l.cable, CableKind::Radio { .. }) && (l.a == *node || l.b == *node)
        });
        let brief = lab.exec(*node, "show radio brief").unwrap();
        let row: Vec<&str> = brief.lines().nth(1).unwrap().split_whitespace().collect();
        let (up, on_a_channel) = (row[2] == "up", row[3] != "-");
        match row[2] {
            "up" | "radar-wait" => assert!(on_a_channel, "round {round}: {brief}"),
            "scanning" | "searching" | "down" => {
                assert!(!on_a_channel, "round {round}: {brief}");
            }
            other => panic!("round {round}: no such state as {other}"),
        }
        if associated {
            assert!(
                carried && up,
                "round {round}: an associated radio with no link up"
            );
        }
        if carried {
            assert!(
                up,
                "round {round}: a link up at a radio that is not up\n{brief}"
            );
        }
    }
    snapshot
        .links
        .iter()
        .any(|l| l.up && matches!(l.cable, CableKind::Radio { .. }))
}
