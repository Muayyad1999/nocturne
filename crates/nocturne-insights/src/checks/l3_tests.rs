//! Addressing and routing checks, case by case.

use nocturne_drivers::hier::Syntax;
use nocturne_drivers::model::{Facts, Interface, Route};

use crate::model::{Severity, insight_id};
use crate::settings::Settings;
use crate::testdata::*;
use crate::world::{DeviceData, World};

fn addressed(name: &str, cidr: &str) -> Interface {
    Interface {
        ipv4: vec![cidr.to_string()],
        ..iface(name)
    }
}

// ------------------------------------------------------------- duplicate IP

/// The device stands at the one site of the test: on one network with the
/// others there.
fn here(mut data: DeviceData) -> DeviceData {
    data.device.site = "Leeds".into();
    data
}

/// Two devices of one site, each holding `cidr` on an interface, with the
/// configurations given.
fn two_holders(a_name: &str, a_cidr: &str, a_config: &str, b_cidr: &str, b_config: &str) -> World {
    world(vec![
        here(device("a", "SW1"))
            .interfaces(vec![addressed(a_name, a_cidr)])
            .config(a_config),
        here(device("b", "SW2"))
            .interfaces(vec![addressed("Vlan10", b_cidr)])
            .config(b_config),
    ])
}

#[test]
fn duplicate_ip_table() {
    // Positive: one address configured on two devices in one subnet, with
    // both configurations stored (so neither can be a redundancy group).
    let found = two_holders(
        "Vlan10",
        "10.0.0.5/24",
        "interface Vlan10\n ip address 10.0.0.5 255.255.255.0\n",
        "10.0.0.5/24",
        "interface Vlan10\n ip address 10.0.0.5 255.255.255.0\n",
    );
    let found = run("duplicate_ip", &found);
    assert_eq!(subjects(&found), ["a:10.0.0.5"]);
    assert_eq!(found.findings[0].related[0].device_id, "b");
    assert_eq!(
        found.findings[0].evidence.len(),
        3,
        "both holders are evidence, and what puts them on one network"
    );
    assert_eq!(
        found.findings[0].title,
        "10.0.0.5/24 is configured on both SW1 and SW2"
    );
    assert_eq!(found.findings[0].severity, Some(Severity::Critical));
    assert_eq!(
        found.findings[0].evidence[0].value,
        "10.0.0.5/24, read 2023-11-14 22:13 UTC"
    );

    // Negative: different addresses.
    assert!(
        run(
            "duplicate_ip",
            &two_holders(
                "Vlan10",
                "10.0.0.5/24",
                "interface Vlan10\n ip address 10.0.0.5 255.255.255.0\n",
                "10.0.0.6/24",
                "interface Vlan10\n ip address 10.0.0.6 255.255.255.0\n",
            )
        )
        .findings
        .is_empty()
    );

    // Look-alike 1: an HSRP virtual address. A redundant pair is *supposed*
    // to answer for it, and it is in both configurations as `standby ip`.
    let hsrp = world(vec![
        device("a", "DIST1")
            .interfaces(vec![addressed("Vlan10", "10.0.0.1/24")])
            .config(
                "interface Vlan10\n ip address 10.0.0.1 255.255.255.0\n standby 10 ip 10.0.0.1\n",
            ),
        device("b", "DIST2")
            .interfaces(vec![addressed("Vlan10", "10.0.0.1/24")])
            .config(
                "interface Vlan10\n ip address 10.0.0.2 255.255.255.0\n standby 10 ip 10.0.0.1\n",
            ),
    ]);
    assert!(run("duplicate_ip", &hsrp).findings.is_empty());

    // Look-alike 2: an anycast loopback. A /32 on a loopback is meant to be
    // in several places at once.
    let anycast = world(vec![
        device("a", "R1")
            .interfaces(vec![addressed("Loopback0", "10.255.0.1/32")])
            .config("interface Loopback0\n ip address 10.255.0.1 255.255.255.255\n"),
        device("b", "R2")
            .interfaces(vec![addressed("Loopback0", "10.255.0.1/32")])
            .config("interface Loopback0\n ip address 10.255.0.1 255.255.255.255\n"),
    ]);
    assert!(run("duplicate_ip", &anycast).findings.is_empty());

    // Look-alike 3: the same address in two different subnets — two isolated
    // networks that both use 10.0.0.1 are not in conflict.
    assert!(
        run(
            "duplicate_ip",
            &two_holders(
                "Vlan10",
                "10.0.0.1/24",
                "interface Vlan10\n ip address 10.0.0.1 255.255.255.0\n",
                "10.0.0.1/30",
                "interface Vlan10\n ip address 10.0.0.1 255.255.255.252\n",
            )
        )
        .findings
        .is_empty()
    );

    // Not enough data: one device's data is older than the staleness threshold.
    let stale = world(vec![
        device("a", "SW1")
            .interfaces_at(vec![addressed("Vlan10", "10.0.0.5/24")], NOW)
            .config("interface Vlan10\n ip address 10.0.0.5 255.255.255.0\n"),
        device("b", "SW2")
            .interfaces_at(
                vec![addressed("Vlan10", "10.0.0.5/24")],
                NOW - 30 * 86_400_000,
            )
            .config("interface Vlan10\n ip address 10.0.0.5 255.255.255.0\n"),
    ]);
    let report = run("duplicate_ip", &stale);
    assert!(report.findings.is_empty());
    assert!(report.skips().any(|(device, _)| device == "b"));
    assert!(
        report
            .undecided_ids()
            .contains(&insight_id("duplicate_ip", "a", "10.0.0.5")),
        "a clash found before is not over because one of the two stopped answering"
    );
}

/// The gateway of a network as `name` has it, on an interface of this type.
fn on(id: &str, name: &str, port: &str, kind: &str, cidr: &str) -> DeviceData {
    here(device(id, name)).interfaces(vec![Interface {
        kind: kind.into(),
        ..addressed(port, cidr)
    }])
}

#[test]
fn an_address_shared_on_purpose_is_recognised_without_a_configuration() {
    let both =
        |make: &dyn Fn(&str, &str) -> DeviceData| world(vec![make("a", "R1"), make("b", "R2")]);
    let shared: [(&str, World); 5] = [
        (
            "a RouterOS VRRP interface",
            both(&|id, name| {
                on(id, name, "gateway", "vrrp", "10.0.0.1/24").syntax(Syntax::Routeros)
            }),
        ),
        (
            "an interface named after its protocol",
            both(&|id, name| on(id, name, "carp0", "", "10.0.0.1/24").syntax(Syntax::Flat)),
        ),
        (
            "a virtual MAC address",
            both(&|id, name| {
                let mut data = on(id, name, "Vlan10", "", "10.0.0.1/24");
                let ports = &mut data.interfaces.as_mut().unwrap().rows;
                ports[0].mac = "0000.5e00.010a".into();
                data
            }),
        ),
        (
            "a loopback by another name",
            both(&|id, name| on(id, name, "lo0", "bridge", "10.9.9.9/32").syntax(Syntax::Routeros)),
        ),
        (
            "the near end of tunnel sessions",
            both(&|id, name| {
                on(id, name, "<l2tp-alice>", "l2tp-in", "10.255.0.1/32").syntax(Syntax::Routeros)
            }),
        ),
    ];
    for (what, world) in shared {
        let report = run("duplicate_ip", &world);
        assert_eq!(subjects(&report), [] as [&str; 0], "{what}");
        assert_eq!(report.evaluated().len(), 2, "{what}: it was decided");
    }

    // A loopback that is no host route, and a bridge that is no loopback.
    for (port, cidr) in [("lo0", "10.0.0.1/24"), ("local", "10.0.0.1/32")] {
        let report = run(
            "duplicate_ip",
            &both(&|id, name| on(id, name, port, "bridge", cidr).syntax(Syntax::Routeros)),
        );
        assert_eq!(report.findings.len(), 1, "{port} {cidr}");
    }
}

#[test]
fn where_a_redundancy_group_cannot_be_seen_the_finding_says_so_and_is_less_severe() {
    // One of the two has no stored configuration: what the HSRP pair above
    // looks like from outside, and what a clash looks like too.
    let known = || {
        on("a", "SW1", "Vlan10", "", "10.0.0.1/24")
            .config("interface Vlan10\n ip address 10.0.0.1 255.255.255.0\n")
    };
    let unsure = run(
        "duplicate_ip",
        &world(vec![known(), on("b", "SW2", "Vlan10", "", "10.0.0.1/24")]),
    );
    assert_eq!(subjects(&unsure), ["a:10.0.0.1"]);
    let finding = &unsure.findings[0];
    assert_eq!(finding.severity, Some(Severity::Medium));
    assert_eq!(
        finding.title,
        "10.0.0.1/24 is on both SW1 and SW2, and Nocturne could not read whether SW2 shares it \
         on purpose"
    );
    assert!(!finding.detail.contains("genuine"));
    assert!(
        finding
            .evidence
            .iter()
            .any(|item| item.label == "Not known of SW2"
                && item.value == "no configuration of it is stored")
    );

    // A device that does not show such a group at all, and one that would.
    let host = run(
        "duplicate_ip",
        &world(vec![
            known(),
            on("b", "PC7", "eth0", "", "10.0.0.1/24").syntax(Syntax::Flat),
            on("c", "MT1", "ether1", "ether", "10.0.0.1/24").syntax(Syntax::Routeros),
        ]),
    );
    assert_eq!(
        host.findings[0].title,
        "10.0.0.1/24 is on MT1, PC7 and SW1, and Nocturne could not read whether PC7 shares it \
         on purpose"
    );
    let routers = run(
        "duplicate_ip",
        &world(vec![
            known(),
            on("c", "MT1", "ether1", "ether", "10.0.0.1/24").syntax(Syntax::Routeros),
        ]),
    );
    assert_eq!(routers.findings[0].severity, Some(Severity::Critical));
}

#[test]
fn the_leaves_of_a_fabric_and_the_customers_of_a_router_have_one_address_by_design() {
    let leaf = |id: &str, name: &str, config: &str| {
        on(id, name, "Vlan10", "", "10.0.0.1/24").config(config)
    };
    for config in [
        "interface Vlan10\n ip address 10.0.0.1/24\n fabric forwarding mode anycast-gateway\n",
        "interface Vlan10\n ip address virtual 10.0.0.1/24\n",
        "interface Vlan10\n ip virtual-router address 10.0.0.1\n",
    ] {
        let report = run(
            "duplicate_ip",
            &world(vec![leaf("a", "LEAF1", config), leaf("b", "LEAF2", config)]),
        );
        assert_eq!(subjects(&report), [] as [&str; 0], "{config}");
    }

    // One MAC on two devices that are known to be two: somebody set it.
    let given = |serials: [&str; 2], macs: [&str; 2]| {
        let make = |id: &str, name: &str, place: usize| {
            let mut data = on(id, name, "irb.10", "", "10.0.0.1/24").syntax(Syntax::Set);
            data.interfaces.as_mut().unwrap().rows[0].mac = macs[place].into();
            data.facts(Facts {
                serial: serials[place].into(),
                ..facts("QFX5120", "21.4", 1)
            })
        };
        run(
            "duplicate_ip",
            &world(vec![make("a", "LEAF1", 0), make("b", "LEAF2", 1)]),
        )
    };
    let one_mac = ["00:1c:73:00:00:99"; 2];
    let unknown = given(["", ""], one_mac);
    assert!(
        unknown.findings[0]
            .evidence
            .iter()
            .any(|item| item.value.contains("one device entered twice")),
        "without serial numbers it may be either, and the finding says what it looks like"
    );
    assert!(given(["XA3718", "XB2205"], one_mac).findings.is_empty());
    let own_macs = ["00:1c:73:00:00:01", "00:1c:73:00:00:02"];
    assert_eq!(given(["XA3718", "XB2205"], own_macs).findings.len(), 1);

    // Two VRFs are two networks.
    let customer = |id: &str, name: &str, vrf: &str| {
        on(id, name, "Vlan10", "", "10.0.0.1/24").config(&format!(
            "interface Vlan10\n vrf forwarding {vrf}\n ip address 10.0.0.1 255.255.255.0\n"
        ))
    };
    let apart = world(vec![
        customer("a", "PE1", "RED"),
        customer("b", "PE2", "BLUE"),
    ]);
    assert!(run("duplicate_ip", &apart).findings.is_empty());
    let together = world(vec![
        customer("a", "PE1", "RED"),
        customer("b", "PE2", "RED"),
    ]);
    assert_eq!(run("duplicate_ip", &together).findings.len(), 1);
}

#[test]
fn one_device_entered_twice_is_one_holder_and_a_finding_of_its_own() {
    let entry = |id: &str, name: &str, serial: &str, address: &str| {
        on(id, name, "Vlan99", "", &format!("{address}/24"))
            .config(&format!(
                "interface Vlan99\n ip address {address} 255.255.255.0\n"
            ))
            .facts(Facts {
                serial: serial.into(),
                ..facts("C2960", "15.2", 1)
            })
            .address(address)
    };
    let twice = run(
        "duplicate_ip",
        &world(vec![
            entry("a", "AS-1", "NV03194105", "10.0.0.5"),
            entry("b", "AS-1 twice", "NV03194105", "10.0.0.5"),
        ]),
    );
    assert_eq!(subjects(&twice), ["a:serial NV03194105"], "and no clash");
    let finding = &twice.findings[0];
    assert_eq!(
        finding.title,
        "Two entries are one device: AS-1 and AS-1 twice, serial NV03194105"
    );
    assert_eq!(finding.severity, Some(Severity::Low));
    assert_eq!(finding.related[0].device_id, "b", "both are there to open");

    // A third device with the address clashes with the one behind them.
    let clash = run(
        "duplicate_ip",
        &world(vec![
            entry("a", "AS-1", "NV03194105", "10.0.0.5"),
            entry("b", "AS-1 twice", "NV03194105", "10.0.0.5"),
            entry("c", "AS-9", "NV99999901", "10.0.0.5"),
        ]),
    );
    assert_eq!(subjects(&clash), ["a:10.0.0.5", "a:serial NV03194105"]);
    assert!(
        clash
            .findings
            .iter()
            .any(|finding| finding.title == "10.0.0.5/24 is configured on both AS-1 and AS-9")
    );

    // Neither half is enough alone: a cloned machine has the serial number of
    // its original, and a serial number nobody wrote is everybody's.
    for (one, other, address) in [
        ("NV03194105", "NV03194105", "10.0.0.6"),
        ("", "", "10.0.0.5"),
        ("0000000000", "0000000000", "10.0.0.5"),
        ("Default string", "Default string", "10.0.0.5"),
    ] {
        let report = run(
            "duplicate_ip",
            &world(vec![
                entry("a", "AS-1", one, "10.0.0.5"),
                entry("b", "AS-2", other, address),
            ]),
        );
        assert!(
            !subjects(&report)
                .iter()
                .any(|subject| subject.contains("serial")),
            "{one} {address}"
        );
    }

    // A twin in a lab has the serial number of the original too, by rights.
    let twin = run(
        "duplicate_ip",
        &world(vec![
            entry("a", "AS-1", "NV03194105", "10.0.0.5"),
            entry("t", "AS-1", "NV03194105", "10.0.0.5").in_lab("campus"),
        ]),
    );
    assert!(twin.findings.is_empty());
}

#[test]
fn an_entry_nobody_has_read_for_days_does_not_make_the_others_a_clash() {
    let entry = |id: &str, name: &str, at: i64| {
        device(id, name)
            .interfaces_at(vec![addressed("Vlan99", "10.0.0.5/24")], at)
            .config("interface Vlan99\n ip address 10.0.0.5 255.255.255.0\n")
            .facts(Facts {
                serial: "NV03194105".into(),
                ..facts("C2960", "15.2", 1)
            })
    };
    let long_ago = NOW - 30 * 86_400_000;
    let mut old = entry("b", "AS-1 old", long_ago);
    old.facts.as_mut().unwrap().at = long_ago;
    let report = run(
        "duplicate_ip",
        &world(vec![
            entry("a", "AS-1", NOW),
            old,
            entry("c", "AS-1 twice", NOW),
        ]),
    );
    assert_eq!(subjects(&report), ["a:serial NV03194105"]);
    assert_eq!(report.findings[0].severity, Some(Severity::Low));
}

#[test]
fn one_mac_address_on_both_holders_is_never_called_a_genuine_clash() {
    // Everything that would show a redundancy group was read, and the facts
    // with the serial numbers were not.
    let holder = |id: &str, name: &str, mac: &str| {
        let mut data = on(id, name, "Vlan10", "", "10.0.0.1/24")
            .config("interface Vlan10\n ip address 10.0.0.1 255.255.255.0\n");
        data.interfaces.as_mut().unwrap().rows[0].mac = mac.into();
        data
    };
    let both = |one: &str, other: &str| {
        let world = world(vec![holder("a", "SW1", one), holder("b", "SW2", other)]);
        run("duplicate_ip", &world).findings.remove(0)
    };
    let alike = both("0011.2233.4455", "00:11:22:33:44:55");
    assert_eq!(alike.severity, Some(Severity::Medium));
    assert_eq!(
        alike.title,
        "10.0.0.1/24 is on both SW1 and SW2, with one MAC address"
    );
    let advice = alike.suggestion.as_ref().expect("a suggestion");
    assert!(
        !alike.detail.contains("genuine") && advice.text.contains("Renumber nothing"),
        "whoever renumbers one of the two breaks a working switch"
    );
    let different = both("0011.2233.4455", "0011.2233.4466");
    assert_eq!(different.severity, Some(Severity::Critical));
}

/// Routers a provider hands out: an address of their own towards the
/// provider, and the factory's network on the customer's side.
fn customer_router(number: usize, site: &str) -> DeviceData {
    let port = |name: &str, kind: &str, cidr: String| Interface {
        kind: kind.into(),
        mac: format!("48:a9:8a:00:{number:02x}:{:02x}", name.len()),
        ..addressed(name, &cidr)
    };
    let mut data = device(&format!("r{number}"), &format!("CPE-{number}"))
        .interfaces(vec![
            port("ether1", "ether", format!("100.64.0.{}/24", number + 10)),
            port("bridge", "bridge", "192.168.88.1/24".into()),
        ])
        .arp(vec![arp(
            "192.168.88.10",
            &format!("aabb.cc00.00{number:02x}"),
            "bridge",
        )])
        .syntax(Syntax::Routeros);
    data.device.site = site.into();
    data
}

#[test]
fn the_same_private_network_behind_many_routers_is_not_a_clash_for_sure() {
    let found = |routers: Vec<DeviceData>| {
        let report = run("duplicate_ip", &world(routers));
        assert_eq!(
            subjects(&report),
            ["r1:192.168.88.1"],
            "one finding, and none about the hosts behind the routers"
        );
        report.findings[0].clone()
    };
    let many = found((1..=5).map(|number| customer_router(number, "")).collect());
    assert_eq!(many.severity, Some(Severity::Medium));
    assert_eq!(
        many.title,
        "192.168.88.1/24 is on CPE-1, CPE-2, CPE-3 and 2 more, and Nocturne could not tell \
         whether they are on one network"
    );

    let branches = found(vec![
        customer_router(1, "Leeds"),
        customer_router(2, "York"),
    ]);
    assert_eq!(branches.severity, Some(Severity::Medium));
    assert!(
        branches
            .evidence
            .iter()
            .any(|item| item.value.contains("Leeds and York")),
        "{:?}",
        branches.evidence
    );

    // Two are no surer than five where nobody said where they stand.
    for sites in [["", ""], ["Leeds", ""]] {
        let two = found(vec![
            customer_router(1, sites[0]),
            customer_router(2, sites[1]),
        ]);
        assert_eq!(two.severity, Some(Severity::Medium), "{sites:?}");
        let why = two.evidence.last().expect("why it is not sure");
        assert!(why.value.starts_with("no site is given for "), "{why:?}");
    }
    // Two of three at one site clash, whoever else has the address.
    let near = found(vec![
        customer_router(1, "Leeds"),
        customer_router(2, "leeds "),
        customer_router(3, "York"),
    ]);
    assert_eq!(near.severity, Some(Severity::Critical));
    let why = near.evidence.last().expect("what says so");
    assert_eq!(
        (why.label.as_str(), why.value.as_str()),
        ("On one network", "CPE-1 and CPE-2 are at one site, Leeds")
    );
}

/// The MAC address of the bridge of [`customer_router`], and of its uplink.
fn inside(number: usize) -> String {
    format!("48:a9:8a:00:{number:02x}:06")
}

fn uplink(number: usize) -> String {
    format!("48:a9:8a:00:{number:02x}:16")
}

#[test]
fn holders_that_one_device_has_heard_on_one_segment_clash_wherever_they_stand() {
    // Two routers with one address behind them, at two sites, and something
    // else that has heard of them.
    let with = |other: DeviceData| {
        let mut routers = vec![customer_router(1, "Leeds"), customer_router(2, "York")];
        for (number, router) in routers.iter_mut().enumerate() {
            let ports = &mut router.interfaces.as_mut().unwrap().rows;
            ports[0].mac = uplink(number + 1);
            ports[1].mac = inside(number + 1);
        }
        routers.push(other);
        let report = run("duplicate_ip", &world(routers));
        let finding = report
            .findings
            .iter()
            .find(|finding| finding.subject == "192.168.88.1")
            .expect("the address is on both");
        (
            finding.severity,
            finding.evidence.last().unwrap().value.clone(),
        )
    };
    let sure = Some(Severity::Critical);
    let unsure = Some(Severity::Medium);
    let core = || device("x", "CORE1");
    let mndp = |local: &str, number: usize, port: &str| nocturne_drivers::model::Neighbor {
        protocol: "mndp".into(),
        ..neighbor(local, &format!("CPE-{number}"), port)
    };

    // A switch that learned both bridges in one VLAN, an ARP table with both
    // on one interface, a router that both announce their bridge to.
    let mut learned = vec![mac(20, &inside(1), "Gi0/1"), mac(20, &inside(2), "Gi0/2")];
    let (severity, why) = with(core().mac_table(learned.clone()));
    assert_eq!(severity, sure);
    assert_eq!(
        why,
        "CPE-1 and CPE-2: CORE1 has learned the MAC addresses of both in VLAN 20"
    );
    let arps = |second: &str| {
        vec![
            arp("192.168.88.1", &inside(1), "Vlan20"),
            arp("192.168.88.77", &inside(2), second),
        ]
    };
    assert_eq!(with(core().arp(arps("Vlan20"))).0, sure);
    let announced = |second: &str| {
        vec![
            mndp("ether5", 1, "bridge/ether2"),
            mndp(second, 2, "bridge"),
        ]
    };
    assert_eq!(with(core().neighbors(announced("ether5"))).0, sure);

    // Two VLANs, two interfaces, two cables: two networks for all it says.
    learned[1].vlan = Some(30);
    assert_eq!(with(core().mac_table(learned)).0, unsure);
    assert_eq!(with(core().arp(arps("Vlan30"))).0, unsure);
    assert_eq!(with(core().neighbors(announced("ether6"))).0, unsure);

    // The provider's router, which has every customer on one access network:
    // it sees their uplinks there, and that is not where the address is.
    let provider = core()
        .arp(vec![
            arp("100.64.0.11", &uplink(1), "ether1"),
            arp("100.64.0.12", &uplink(2), "ether1"),
        ])
        .mac_table(vec![
            mac(1, &uplink(1), "ether1"),
            mac(1, &uplink(2), "ether1"),
        ])
        .neighbors(vec![
            mndp("ether1", 1, "ether1"),
            mndp("ether1", 2, "ether1"),
        ]);
    let (severity, why) = with(provider);
    assert_eq!(severity, unsure, "{why}");

    // What was learned a month ago says where they were then.
    let mut old = core().interfaces(vec![iface("Vlan20")]).mac_table(vec![
        mac(20, &inside(1), "Gi0/1"),
        mac(20, &inside(2), "Gi0/2"),
    ]);
    old.mac_table.as_mut().unwrap().at = NOW - 30 * 86_400_000;
    assert_eq!(with(old).0, unsure);
}

#[test]
fn a_cable_between_two_switches_carries_the_vlan_they_both_have_the_address_in() {
    let cabled = |vlans: [&str; 2], uplink: Interface| {
        let switch = |id: &str, name: &str, other: &str, vlan: &str| {
            device(id, name)
                .interfaces(vec![addressed(vlan, "10.0.0.1/24"), uplink.clone()])
                .neighbors(vec![neighbor("Gi0/1", other, "Gi0/1")])
                .config(&format!(
                    "interface {vlan}\n ip address 10.0.0.1 255.255.255.0\nend\n"
                ))
        };
        let world = world(vec![
            switch("a", "SW1", "SW2", vlans[0]),
            switch("b", "SW2", "SW1", vlans[1]),
        ]);
        run("duplicate_ip", &world).findings[0].severity
    };
    let trunk = || iface("GigabitEthernet0/1");
    assert_eq!(
        cabled(["Vlan10", "Vlan10"], trunk()),
        Some(Severity::Critical)
    );
    assert_eq!(
        cabled(["Vlan10", "Vlan20"], trunk()),
        Some(Severity::Medium)
    );
    let routed = addressed("GigabitEthernet0/1", "10.9.9.1/30");
    assert_eq!(cabled(["Vlan10", "Vlan10"], routed), Some(Severity::Medium));
}

#[test]
fn a_switch_with_one_mac_address_for_all_its_vlans_is_heard_in_the_vlan_it_was_heard_in() {
    let switch = |id: &str, name: &str, mac: &str| {
        let on = |vlan: &str, cidr: &str| Interface {
            mac: mac.into(),
            ..addressed(vlan, cidr)
        };
        device(id, name)
            .interfaces(vec![
                on("Vlan10", "10.0.0.1/24"),
                on("Vlan20", &format!("10.0.20.{}/24", mac.len() + id.len())),
            ])
            .config("hostname X\nend\n")
    };
    let heard = |vlan: u64| {
        let world = world(vec![
            switch("a", "SW1", "0011.2233.0001"),
            switch("b", "SW2", "0011.2233.0002"),
            device("x", "CORE1").mac_table(vec![
                mac(vlan, "0011.2233.0001", "Gi0/1"),
                mac(vlan, "0011.2233.0002", "Gi0/2"),
            ]),
        ]);
        let report = run("duplicate_ip", &world);
        let finding = report.findings.iter().find(|f| f.subject == "10.0.0.1");
        finding.expect("the address is on both").severity
    };
    assert_eq!(heard(10), Some(Severity::Critical));
    assert_eq!(
        heard(20),
        Some(Severity::Medium),
        "both are there, and in VLAN 20"
    );
}

#[test]
fn a_host_address_is_compared_only_between_routers_that_can_see_one_host() {
    // A switch in the customer's own network sees the host as its router
    // does; that the two disagree is news, whoever else has such a network.
    let switch = device("s", "SW-IN-1")
        .interfaces(vec![addressed("vlan1", "192.168.88.2/24")])
        .arp(vec![arp("192.168.88.10", "aabb.cc00.00ff", "vlan1")]);
    let report = run("duplicate_ip", &world(vec![customer_router(1, ""), switch]));
    assert_eq!(subjects(&report), ["r1:192.168.88.10 (ARP)"]);

    // Routers that share the gateway on purpose are on one network, whatever
    // address they have in common.
    let redundant = |id: &str, name: &str, mac: &str| {
        device(id, name)
            .interfaces(vec![
                Interface {
                    kind: "vrrp".into(),
                    ..addressed("vrrp1", "10.0.0.1/24")
                },
                addressed("ether2", &format!("10.0.0.{}/24", id.len() + 1)),
            ])
            .arp(vec![arp("10.0.0.50", mac, "ether2")])
            .syntax(Syntax::Routeros)
    };
    let report = run(
        "duplicate_ip",
        &world(vec![
            redundant("a", "R1", "aabb.cc00.0001"),
            redundant("bb", "R2", "aabb.cc00.0002"),
        ]),
    );
    assert_eq!(subjects(&report), ["a:10.0.0.50 (ARP)"]);
}

/// What RouterOS 7.16.2 in a virtual machine was read as (`/interface print
/// detail`, `/ip address print detail`, `/system resource print`, 1 January
/// 2027): no serial number, and a VRRP interface under a name of its owner's
/// choosing.
fn virtual_router(id: &str, name: &str, hostname: &str, mac: &str) -> DeviceData {
    let port = |name: &str, kind: &str, mac: &str, cidrs: &[&str]| Interface {
        name: name.into(),
        kind: kind.into(),
        mac: mac.into(),
        oper_up: Some(true),
        ipv4: cidrs.iter().map(ToString::to_string).collect(),
        ..Interface::default()
    };
    device(id, name)
        .interfaces(vec![
            port("ether1", "ether", mac, &["10.213.3.2/24", "10.9.0.2/24"]),
            port("gw-office", "vrrp", "00:00:5e:00:01:14", &["10.9.0.1/32"]),
            port("l2tp-in1", "l2tp-in", "", &[]),
            port("lo", "loopback", "00:00:00:00:00:00", &[]),
        ])
        .facts(Facts {
            hostname: hostname.into(),
            serial: String::new(),
            vendor: "MikroTik".into(),
            ..facts("CHR", "7.16.2", 143)
        })
        .syntax(Syntax::Routeros)
}

#[test]
fn a_virtual_router_entered_twice_is_known_by_its_name_and_hardware_address() {
    let checked = |a: (&str, &str), b: (&str, &str)| {
        run(
            "duplicate_ip",
            &world(vec![
                virtual_router("a", "ROS-A", a.0, a.1),
                virtual_router("b", "ROS-B", b.0, b.1),
            ]),
        )
    };
    let mac = "52:54:00:d5:03:02";

    // Two critical findings used to say that one of the two should be
    // renumbered, and there is only one.
    let twice = checked(("MikroTik", mac), ("MikroTik", mac));
    assert_eq!(subjects(&twice), [format!("a:MAC address {mac}")]);
    let finding = &twice.findings[0];
    assert_eq!(
        finding.title,
        format!("Two entries are one device: ROS-A and ROS-B, MAC address {mac}")
    );
    assert_eq!(finding.severity, Some(Severity::Low));
    assert!(finding.detail.contains("host name"), "{}", finding.detail);

    // The factory's host name on two routers makes them no one device, and
    // neither does one address that two with names of their own were given.
    // The VRRP address is on purpose in every case.
    for (a, b) in [
        (("MikroTik", mac), ("MikroTik", "52:54:00:d5:04:02")),
        (("edge-1", mac), ("edge-2", mac)),
        (("", mac), ("", mac)),
    ] {
        assert_eq!(
            subjects(&checked(a, b)),
            ["a:10.213.3.2", "a:10.9.0.2"],
            "{a:?} {b:?}"
        );
    }
}

#[test]
fn duplicate_ip_in_arp_tables_table() {
    let seen_by = |a_mac: &str, b_mac: &str, apart_minutes: i64| {
        world(vec![
            device("a", "R1").arp_at(vec![arp("10.0.0.50", a_mac, "Vlan10")], NOW),
            device("b", "R2").arp_at(
                vec![arp("10.0.0.50", b_mac, "Vlan10")],
                NOW - apart_minutes * 60_000,
            ),
        ])
    };

    // Positive: two routers, read minutes apart, disagree about the MAC.
    let found = run(
        "duplicate_ip",
        &seen_by("aabb.cc00.0001", "aabb.cc00.0002", 5),
    );
    assert_eq!(subjects(&found), ["a:10.0.0.50 (ARP)"]);
    assert_eq!(
        found.findings[0].title,
        "10.0.0.50 is used by 2 hosts: R1 and R2 have different MAC addresses for it"
    );

    // Negative: they agree.
    assert!(
        run(
            "duplicate_ip",
            &seen_by("aabb.cc00.0001", "aabb.cc00.0001", 5)
        )
        .findings
        .is_empty()
    );

    // Look-alike 1: one of them is a redundancy group's virtual MAC.
    assert!(
        run(
            "duplicate_ip",
            &seen_by("aabb.cc00.0001", "0000.0c07.ac0a", 5)
        )
        .findings
        .is_empty()
    );
    assert!(
        run(
            "duplicate_ip",
            &seen_by("0000.5e00.0114", "aabb.cc00.0002", 5)
        )
        .findings
        .is_empty()
    );

    // Look-alike 2: a MAC that belongs to one of our own devices — a router
    // answering for the address (proxy ARP, or it *is* the gateway).
    let proxy = world(vec![
        device("a", "R1").arp(vec![arp("10.0.0.50", "aabb.cc00.0001", "Vlan10")]),
        device("b", "R2").arp(vec![arp("10.0.0.50", "0011.2233.4455", "Vlan10")]),
        device("c", "R3").interfaces(vec![Interface {
            mac: "0011.2233.4455".into(),
            ..iface("Vlan10")
        }]),
    ]);
    assert!(run("duplicate_ip", &proxy).findings.is_empty());

    // Look-alike 3: an incomplete ARP entry is not a second holder.
    let incomplete = world(vec![
        device("a", "R1").arp(vec![arp("10.0.0.50", "aabb.cc00.0001", "Vlan10")]),
        device("b", "R2").arp(vec![arp("10.0.0.50", "Incomplete", "Vlan10")]),
    ]);
    assert!(run("duplicate_ip", &incomplete).findings.is_empty());

    // Not enough data: tables read hours apart. The host may simply have been
    // replaced in between.
    let apart = run(
        "duplicate_ip",
        &seen_by("aabb.cc00.0001", "aabb.cc00.0002", 600),
    );
    assert!(apart.findings.is_empty());
    assert!(
        apart
            .undecided_ids()
            .contains(&insight_id("duplicate_ip", "a", "10.0.0.50 (ARP)")),
        "and is no proof that only one of them is left"
    );
}

#[test]
fn a_twin_with_the_addresses_of_the_original_is_no_second_holder() {
    let switch = |id: &str, name: &str, address: &str| {
        device(id, name)
            .interfaces(vec![addressed("Vlan99", &format!("{address}/24"))])
            .config(&format!(
                "interface Vlan99\n ip address {address} 255.255.255.0\n"
            ))
    };
    // The real switches, their twin, and another lab built from one plan. The
    // twin has no stored configuration, which must not leave the real ones
    // undecided either.
    let mut bare = switch("t1", "SW1", "10.0.0.5").in_lab("campus");
    bare.config = None;
    let apart = run(
        "duplicate_ip",
        &world(vec![
            switch("a", "SW1", "10.0.0.5"),
            switch("b", "SW2", "10.0.0.6"),
            bare,
            switch("t2", "SW2", "10.0.0.6").in_lab("campus"),
            switch("u1", "SW1", "10.0.0.5").in_lab("branch"),
        ]),
    );
    assert_eq!(subjects(&apart), [] as [&str; 0]);
    assert_eq!(apart.skips().count(), 0, "every one of them is judged");
    assert_eq!(apart.evaluated().len(), 5);

    // A clash is one where it is: in the lab here, and it names only devices
    // of that lab.
    let in_the_lab = run(
        "duplicate_ip",
        &world(vec![
            switch("a", "SW1", "10.0.0.5"),
            switch("t1", "SW1", "10.0.0.5").in_lab("campus"),
            switch("t2", "SW2", "10.0.0.5").in_lab("campus"),
        ]),
    );
    assert_eq!(subjects(&in_the_lab), ["t1:10.0.0.5"]);
    let finding = &in_the_lab.findings[0];
    assert_eq!(
        finding.title,
        "10.0.0.5/24 is configured on both campus/SW1 and campus/SW2"
    );
    let related: Vec<&str> = finding
        .related
        .iter()
        .map(|other| other.device_id.as_str())
        .collect();
    assert_eq!(related, ["t2"]);
}

#[test]
fn the_arp_tables_of_a_lab_say_nothing_about_the_real_network() {
    let router = |id: &str, mac: &str| device(id, "R1").arp(vec![arp("10.0.0.50", mac, "Vlan10")]);
    let (one, two) = ("aabb.cc00.0001", "aabb.cc00.0002");

    // The lab gives the host a MAC address of its own.
    let apart = run(
        "duplicate_ip",
        &world(vec![router("a", one), router("t", two).in_lab("campus")]),
    );
    assert_eq!(subjects(&apart), [] as [&str; 0]);

    // Two real routers disagree, and that one of the two MAC addresses is on a
    // port of a simulated switch does not explain it.
    let clash = run(
        "duplicate_ip",
        &world(vec![
            router("a", one),
            router("b", two),
            device("t", "SW1")
                .interfaces(vec![Interface {
                    mac: two.into(),
                    ..iface("Vlan10")
                }])
                .in_lab("campus"),
        ]),
    );
    assert_eq!(subjects(&clash), ["a:10.0.0.50 (ARP)"]);
}

// --------------------------------------------------------- mask mismatch

fn linked(a: Interface, b: Interface) -> World {
    let (a_name, b_name) = (a.name.clone(), b.name.clone());
    world(vec![
        device("a", "R1")
            .interfaces(vec![a])
            .neighbors(vec![neighbor(&a_name, "R2", &b_name)]),
        device("b", "R2")
            .interfaces(vec![b])
            .neighbors(vec![neighbor(&b_name, "R1", &a_name)]),
    ])
}

#[test]
fn subnet_mask_mismatch_table() {
    // Positive: /24 against /25 on one link.
    let found = run(
        "subnet_mask_mismatch",
        &linked(
            addressed("GigabitEthernet0/1", "10.0.0.1/24"),
            addressed("GigabitEthernet0/2", "10.0.0.2/25"),
        ),
    );
    assert_eq!(subjects(&found), ["a:GigabitEthernet0/1"]);

    // Negative: the same prefix length.
    assert!(
        run(
            "subnet_mask_mismatch",
            &linked(
                addressed("GigabitEthernet0/1", "10.0.0.1/24"),
                addressed("GigabitEthernet0/2", "10.0.0.2/24"),
            )
        )
        .findings
        .is_empty()
    );

    // Look-alike 1: addresses that do not overlap at all. That is a different
    // fault, and point-to-point links and unnumbered interfaces make guessing
    // at it unreliable.
    assert!(
        run(
            "subnet_mask_mismatch",
            &linked(
                addressed("GigabitEthernet0/1", "10.0.0.1/24"),
                addressed("GigabitEthernet0/2", "10.9.9.2/30"),
            )
        )
        .findings
        .is_empty()
    );

    // Look-alike 2: secondary addressing. An interface with two addresses is
    // doing something deliberate.
    let secondary = linked(
        Interface {
            ipv4: vec!["10.0.0.1/24".into(), "10.0.1.1/25".into()],
            ..iface("GigabitEthernet0/1")
        },
        addressed("GigabitEthernet0/2", "10.0.0.2/25"),
    );
    let report = run("subnet_mask_mismatch", &secondary);
    assert!(report.findings.is_empty());
    assert_eq!(report.skips().count(), 2);

    // Not enough data: a switchport with no address.
    let report = run(
        "subnet_mask_mismatch",
        &linked(
            iface("GigabitEthernet0/1"),
            addressed("GigabitEthernet0/2", "10.0.0.2/25"),
        ),
    );
    assert!(report.findings.is_empty());
    assert_eq!(report.skips().count(), 2);
}

// ----------------------------------------------------- overlapping subnets

#[test]
fn overlapping_subnets_table() {
    let with = |addresses: &[(&str, &str)]| {
        world(vec![
            device("a", "R1").interfaces(
                addresses
                    .iter()
                    .map(|(name, cidr)| addressed(name, cidr))
                    .collect(),
            ),
        ])
    };

    // Positive: a typed mask leaves two interfaces overlapping.
    let found = run(
        "overlapping_subnets",
        &with(&[("Vlan10", "10.0.0.1/24"), ("Vlan20", "10.0.0.129/25")]),
    );
    assert_eq!(found.findings.len(), 1);
    assert!(found.findings[0].subject.contains("Vlan10"));

    // Negative: ordinary, separate subnets.
    assert!(
        run(
            "overlapping_subnets",
            &with(&[("Vlan10", "10.0.0.1/24"), ("Vlan20", "10.0.1.1/24")])
        )
        .findings
        .is_empty()
    );

    // Look-alike 1: loopbacks and point-to-point links. /32s and /31s overlap
    // with everything by design.
    assert!(
        run(
            "overlapping_subnets",
            &with(&[
                ("Loopback0", "10.255.0.1/32"),
                ("Vlan10", "10.0.0.1/24"),
                ("GigabitEthernet0/1", "10.0.0.5/31"),
            ])
        )
        .findings
        .is_empty()
    );

    // Look-alike 2: two addresses on one interface are secondary addressing,
    // not two overlapping interfaces.
    assert!(
        run(
            "overlapping_subnets",
            &world(vec![device("a", "R1").interfaces(vec![Interface {
                ipv4: vec!["10.0.0.1/24".into(), "10.0.0.129/25".into()],
                ..iface("Vlan10")
            }])])
        )
        .findings
        .is_empty()
    );

    // Not enough data: one addressed interface.
    let thin = run("overlapping_subnets", &with(&[("Vlan10", "10.0.0.1/24")]));
    assert!(thin.findings.is_empty());
    assert_eq!(thin.skips().count(), 1);
}

// ------------------------------------------------------- no default route

fn route(prefix: &str, protocol: &str) -> Route {
    Route {
        prefix: prefix.to_string(),
        protocol: protocol.to_string(),
        ..Route::default()
    }
}

#[test]
fn no_default_route_table() {
    // Positive: a routing device with no default.
    let found = run(
        "no_default_route",
        &world(vec![device("a", "R1").role("access").routes(vec![
            route("10.0.0.0/24", "connected"),
            route("10.1.0.0/16", "ospf"),
        ])]),
    );
    assert_eq!(subjects(&found), ["a:0.0.0.0/0"]);
    assert_eq!(
        found.findings[0].severity,
        Some(crate::model::Severity::Low)
    );

    // Negative: there is a default.
    assert!(
        run(
            "no_default_route",
            &world(vec![device("a", "R1").routes(vec![
                route("0.0.0.0/0", "static"),
                route("10.0.0.0/24", "connected")
            ]),])
        )
        .findings
        .is_empty()
    );

    // Look-alike 1: a layer-2 switch. Its "routes" are not a routing table,
    // and `ip default-gateway` is how it reaches the world.
    let switch = run(
        "no_default_route",
        &world(vec![
            device("a", "SW1")
                .routes(vec![route("10.0.0.0/24", "connected")])
                .config("ip default-gateway 10.0.0.1\n"),
        ]),
    );
    assert!(switch.findings.is_empty());
    assert_eq!(switch.skips().count(), 1);

    // Look-alike 2: a core device in a default-free core. Reported, but as
    // information: the design is deliberate.
    let core = run(
        "no_default_route",
        &world(vec![
            device("a", "CORE1")
                .role("core")
                .routes(vec![route("10.0.0.0/8", "ospf")]),
        ]),
    );
    assert_eq!(
        core.findings[0].severity,
        Some(crate::model::Severity::Info)
    );

    // Not enough data: no routing table collected.
    let unknown = run("no_default_route", &world(vec![device("a", "R1")]));
    assert!(unknown.findings.is_empty());
    assert_eq!(unknown.skips().count(), 1);
}

#[test]
fn the_staleness_threshold_is_a_setting() {
    let stale = world(vec![
        device("a", "SW1")
            .interfaces_at(vec![addressed("Vlan10", "10.0.0.5/24")], NOW)
            .config("interface Vlan10\n ip address 10.0.0.5 255.255.255.0\n"),
        device("b", "SW2")
            .interfaces_at(
                vec![addressed("Vlan10", "10.0.0.5/24")],
                NOW - 10 * 86_400_000,
            )
            .config("interface Vlan10\n ip address 10.0.0.5 255.255.255.0\n"),
    ]);
    assert!(run("duplicate_ip", &stale).findings.is_empty());
    let patient = Settings {
        thresholds: crate::settings::Thresholds {
            stale_data_hours: 24 * 30,
            ..Default::default()
        },
        ..Settings::default()
    };
    assert_eq!(run_with("duplicate_ip", &stale, &patient).findings.len(), 1);
}
