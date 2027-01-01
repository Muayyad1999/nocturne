//! When two sightings are one thing, and when they only look like one.

mod common;

use common::{Chance, NOW, devices, seen};
use nocturne_identify::join::{Joined, KeyKind, Sighting, things};
use nocturne_identify::{Observation, Packs};

const DAY: i64 = 24 * 60 * 60 * 1000;

fn at<'a>(mac: Option<&'a str>, seen: &'a [Observation]) -> Sighting<'a> {
    Sighting {
        mac,
        network: "10.0.4.0/24",
        lab: None,
        seen,
    }
}

fn join(sightings: &[Sighting<'_>]) -> Joined {
    things(&Packs::built_in(), sightings, &[], NOW)
}

/// Which sightings came together, in a form that is easily compared.
fn groups(joined: &Joined) -> Vec<Vec<usize>> {
    joined
        .things
        .iter()
        .map(|thing| thing.sightings.clone())
        .collect()
}

#[test]
fn the_same_address_of_a_card_is_the_same_thing_however_it_is_written() {
    let by_switch = [seen("port.poe_state", "delivering")];
    let by_search = [
        seen("maker.mac", "3C-EF-8C-00-00-01"),
        seen("maker.class", "IPC"),
    ];
    let joined = join(&[at(Some("3cef.8c00.0001"), &by_switch), at(None, &by_search)]);
    assert_eq!(groups(&joined), [vec![0, 1]]);
    let by = &joined.things[0].by;
    assert_eq!(by.len(), 1, "a person can see by what: {by:?}");
    assert_eq!(by[0].kind, KeyKind::Mac);
    assert_eq!(by[0].shown, "3c:ef:8c:00:00:01");
}

/// Name, model and address are none of its own: the next box has the same.
#[test]
fn a_model_and_an_address_alone_join_nothing() {
    let one = [seen("onvif.scope.hardware", "IPC-HDW2431T")];
    let two = [seen("onvif.scope.hardware", "IPC-HDW2431T")];
    let joined = join(&[at(None, &one), at(None, &two)]);
    assert_eq!(groups(&joined), [vec![0], vec![1]]);
    assert!(joined.common.is_empty());
}

#[test]
fn a_serial_number_joins_with_its_maker_beside_it_and_not_without() {
    let search = [
        seen("maker.search", "dahua_search"),
        seen("maker.brand", "Dahua"),
        seen("maker.serial", "5A0ABCDPAG12345"),
    ];
    let signed_in = [
        seen("onvif.manufacturer", "Dahua").signed_in("cred_1"),
        seen("onvif.serial", "5a0abcdpag12345").signed_in("cred_1"),
    ];
    let of_nobody = [seen("ssdp.serial", "5A0ABCDPAG12345")];
    let joined = join(&[
        at(None, &search),
        at(None, &signed_in),
        at(None, &of_nobody),
    ]);
    assert_eq!(groups(&joined), [vec![0, 1], vec![2]]);
    assert_eq!(joined.things[0].by[0].kind, KeyKind::Serial);
}

#[test]
fn a_key_on_two_macs_joins_nothing() {
    let key = [seen("ssh.key", "AAAAC3NzaC1lZDI1NTE5AAAAIFromTheWorks")];
    let joined = join(&[
        at(Some("3c:ef:8c:00:00:01"), &key),
        at(Some("3c:ef:8c:00:00:02"), &key),
        // One nobody has an address of: it may be any of them, so it is none.
        at(None, &key),
    ]);
    assert_eq!(groups(&joined), [vec![0], vec![1], vec![2]]);
    assert_eq!(joined.common.len(), 1, "{:?}", joined.common);
    let (key, on) = &joined.common[0];
    assert_eq!((key.kind, *on), (KeyKind::SshKey, 2));
}

/// Sixty new cameras out of their boxes: one certificate, one ONVIF number,
/// one address, one name; sixty cameras.
#[test]
fn sixty_from_the_works_stay_sixty() {
    let macs: Vec<String> = (1..=60)
        .map(|n| format!("3c:ef:8c:00:00:{n:02x}"))
        .collect();
    let seen: Vec<Vec<Observation>> = macs
        .iter()
        .map(|mac| {
            vec![
                seen("maker.mac", mac.as_str()),
                seen("tls.sha256", "AB".repeat(32)),
                seen(
                    "onvif.endpoint",
                    "urn:uuid:a0000000-0000-4000-8000-000000000001",
                ),
                seen("dhcp.host_name", "dahua-vto"),
                seen("maker.address", "192.168.1.108"),
            ]
        })
        .collect();
    let all: Vec<Sighting<'_>> = seen.iter().map(|seen| at(None, seen)).collect();
    let joined = join(&all);
    assert_eq!(joined.things.len(), 60);
    let kinds: Vec<KeyKind> = joined.common.iter().map(|(key, _)| key.kind).collect();
    assert_eq!(kinds, [KeyKind::TlsKey, KeyKind::HostName]);
    assert!(joined.common.iter().all(|(_, on)| *on == 60));
}

#[test]
fn one_key_beside_two_serial_numbers_joins_nothing() {
    let camera = |serial: &str| {
        [
            seen("maker.brand", "Hikvision"),
            seen("maker.serial", serial),
            seen("tls.sha256", "cd".repeat(32)),
        ]
    };
    let (one, two) = (
        camera("DS-2CD2143G0-I20190101AAWRD12345678"),
        camera("DS-2CD2143G0-I20190101AAWRD87654321"),
    );
    let joined = join(&[at(None, &one), at(None, &two)]);
    assert_eq!(groups(&joined), [vec![0], vec![1]]);
    assert_eq!(joined.common[0].1, 2);
}

#[test]
fn two_addresses_of_cards_are_one_thing_when_the_device_lists_both() {
    let cable = [seen("port.poe_state", "delivering")];
    let air = [seen("dhcp.class", "udhcp 1.24.1")];
    let lists = [seen(
        "maker.mac",
        serde_json::json!(["3c:ef:8c:00:00:01", "3c:ef:8c:00:00:02"]),
    )];
    let sightings = [
        at(Some("3c:ef:8c:00:00:01"), &cable),
        at(Some("3c:ef:8c:00:00:02"), &air),
        at(None, &lists),
    ];
    assert_eq!(groups(&join(&sightings)), [vec![0, 1, 2]]);
    assert_eq!(groups(&join(&sightings[..2])), [vec![0], vec![1]]);
}

#[test]
fn a_private_address_joins_in_its_own_network_and_for_a_week() {
    let mac = Some("a6:11:22:33:44:55");
    let now = [seen("dhcp.host_name", "Marta-s-phone")];
    let old = [Observation::value(
        "dhcp.host_name",
        "old",
        NOW - 8 * DAY,
        "",
    )];
    let here = at(mac, &now);
    let elsewhere = Sighting {
        network: "10.9.0.0/16",
        ..here
    };
    assert_eq!(groups(&join(&[here, here])), [vec![0, 1]]);
    assert_eq!(groups(&join(&[here, elsewhere])), [vec![0], vec![1]]);
    assert_eq!(groups(&join(&[here, at(mac, &old)])), [vec![0], vec![1]]);
}

/// What the neighbours of a thing and the router that gave it its address have
/// in their tables is as good a key as when it says it itself.
#[test]
fn what_a_switch_or_a_router_read_of_a_thing_joins_it() {
    for (field, other, text) in [
        ("lldp.chassis", "lldp.chassis", "FOC1234X0AB"),
        ("lldp.system_name", "snmp.sys_name", "access-7"),
        ("dhcp.host_name", "netbios.name", "kasse-3"),
    ] {
        let table = [seen(field, text).told()];
        let itself = [seen(other, text)];
        let joined = join(&[at(None, &table), at(None, &itself)]);
        assert_eq!(groups(&joined), [[0, 1]], "{field}");
        let twice = join(&[at(None, &table), at(None, &table)]);
        assert_eq!(groups(&twice), [[0, 1]], "{field}");
    }
}

/// Telephones call themselves by the address they have, and before they have
/// one by 0.0.0.0. The next telephone at that address is another one.
#[test]
fn a_chassis_that_is_an_address_or_everybodys_name_joins_nothing() {
    for (chassis, together) in [
        ("192.0.2.31", false),
        ("0.0.0.0", false),
        ("fe80::1", false),
        ("MikroTik", false),
        ("FOC1234X0AB", true),
    ] {
        let one = [seen("lldp.chassis", chassis).told()];
        let joined = join(&[at(None, &one), at(None, &one)]);
        assert_eq!(joined.things.len() == 1, together, "{chassis}");
    }
}

#[test]
fn a_file_sharing_number_nobody_filled_in_joins_nothing() {
    for (guid, together) in [
        ("00000000-0000-0000-0000-000000000000", false),
        ("3f2504e0-4f89-11d3-9a0c-0305e82c3301", true),
    ] {
        let one = [seen("smb.guid", guid)];
        let joined = join(&[at(None, &one), at(None, &one)]);
        assert_eq!(joined.things.len() == 1, together, "{guid}");
    }
}

/// Two routers show one address for both, and it moves from one to the other
/// when the first fails.
#[test]
fn the_shared_address_of_two_routers_joins_nothing() {
    for shared in [
        "00:00:5e:00:01:0a",
        "00:00:5e:00:02:0a",
        "00:00:0c:07:ac:01",
        "00:00:0c:9f:f0:01",
        "00:05:73:a0:00:01",
        "00:07:b4:00:01:02",
    ] {
        let (one, two) = (
            [seen("lldp.chassis", "c4:ad:34:00:00:01")],
            [seen("lldp.chassis", "c4:ad:34:00:00:02")],
        );
        let joined = join(&[at(Some(shared), &one), at(Some(shared), &two)]);
        assert_eq!(groups(&joined), [vec![0], vec![1]], "{shared}");
    }
}

#[test]
fn a_name_joins_within_its_network_unless_it_is_everybodys() {
    let windows = [seen("snmp.sys_name", "Kasse-3.shop.example")];
    let lease = [seen("dhcp.host_name", "kasse-3")];
    let here = [at(None, &windows), at(None, &lease)];
    assert_eq!(groups(&join(&here)), [vec![0, 1]]);
    let elsewhere = Sighting {
        network: "10.9.0.0/16",
        ..here[1]
    };
    assert_eq!(groups(&join(&[here[0], elsewhere])), [vec![0], vec![1]]);

    for name in [
        "localhost",
        "android",
        "camera",
        "XVR",
        "fritz.box",
        "RouterOS",
        "192.168.1.108",
        "pc",
    ] {
        let any = [seen("dhcp.host_name", name)];
        let joined = join(&[at(None, &any), at(None, &any)]);
        assert_eq!(groups(&joined), [vec![0], vec![1]], "{name}");
    }
    // Radios call themselves as their model is called until somebody names
    // them; two masts are two.
    let radio = |name: &str| {
        [
            seen("snmp.sys_name", name),
            seen("onvif.model", "NanoStation M5"),
        ]
    };
    for (name, together) in [("NanoStation-M5", false), ("UBNT", false), ("mast-2", true)] {
        let one = radio(name);
        let joined = join(&[at(None, &one), at(None, &one)]);
        assert_eq!(joined.things.len() == 1, together, "{name}");
    }
}

/// The name server names an address and not a thing. A till that took over the
/// address of an old printer also took over its name there.
#[test]
fn the_name_of_an_address_joins_nothing() {
    let printer = [
        seen("dns.reverse", "drucker-2.shop.example"),
        seen("ipp.make_and_model", "Kyocera ECOSYS M2040dn"),
    ];
    let till = [
        seen("dns.reverse", "drucker-2.shop.example"),
        seen("dhcp.host_name", "kasse-3"),
    ];
    let joined = join(&[at(None, &printer), at(None, &till)]);
    assert_eq!(groups(&joined), [vec![0], vec![1]]);
}

/// Recorded from RouterOS 7.16.2 and 6.49.17 as they come: both send the same
/// engine number and call themselves MikroTik, like every other one. Behind
/// another router there is no MAC address that would tell two of them apart.
#[test]
fn two_routers_as_they_come_are_two() {
    let fresh = [
        seen("snmp.engine_id", "80003a8c04"),
        seen("snmp.sys_name", "MikroTik"),
        seen("snmp.sys_descr", "RouterOS CHR"),
    ];
    let two = [at(None, &fresh), at(None, &fresh)];
    assert_eq!(groups(&join(&two)), [[0], [1]]);
    // An engine number made of an address goes with the address.
    for (engine, sightings) in [
        ("80 00 3A 8C 01 C0 A8 58 01", vec![vec![0], vec![1]]),
        ("0x80003a8c04000000", vec![vec![0], vec![1]]),
        ("80003a8c0461623132", vec![vec![0, 1]]),
        // The older form has no byte that says what follows.
        ("0000000902000001c0a80101", vec![vec![0, 1]]),
    ] {
        let one = [seen("snmp.engine_id", engine)];
        let joined = join(&[at(None, &one), at(None, &one)]);
        assert_eq!(groups(&joined), sightings, "{engine}");
    }
}

/// Boxes that were never given a number all say the same one.
#[test]
fn a_serial_number_of_zeros_joins_nothing() {
    for none in [
        "000000000000",
        "0",
        "12345678",
        "XXXXXXXX",
        "To be filled by O.E.M.",
    ] {
        let it = [seen("maker.brand", "Dahua"), seen("maker.serial", none)];
        let joined = join(&[at(None, &it), at(None, &it)]);
        assert_eq!(groups(&joined), [vec![0], vec![1]], "{none}");
    }
}

#[test]
fn what_is_simulated_is_never_joined_with_what_is_real() {
    let camera = [
        seen("maker.brand", "Dahua"),
        seen("maker.serial", "5A0ABCDPAG12345"),
    ];
    let real = at(Some("3c:ef:8c:00:00:01"), &camera);
    let in_lab = Sighting {
        lab: Some("lab_1"),
        ..real
    };
    let in_another = Sighting {
        lab: Some("lab_2"),
        ..real
    };
    let joined = join(&[real, in_lab, in_another, in_lab]);
    assert_eq!(groups(&joined), [vec![0], vec![1, 3], vec![2]]);

    // Not even when somebody calls a real network like a lab.
    let name = [seen("dhcp.host_name", "kasse-3")];
    let real = Sighting {
        network: "lab lab_1/office",
        ..at(None, &name)
    };
    let in_lab = Sighting {
        network: "office",
        lab: Some("lab_1"),
        ..real
    };
    assert_eq!(groups(&join(&[real, in_lab])), [vec![0], vec![1]]);
}

#[test]
fn what_a_person_said_are_two_stay_two() {
    let name = [seen("dhcp.host_name", "kasse-3")];
    let all = [
        at(Some("3c:ef:8c:00:00:01"), &name),
        at(Some("3c:ef:8c:00:00:01"), &name),
    ];
    let packs = Packs::built_in();
    for apart in [(0, 1), (1, 0)] {
        let joined = things(&packs, &all, &[apart], NOW);
        assert_eq!(groups(&joined), [vec![0], vec![1]]);
    }
}

/// A recorder keeps the address of a camera that was exchanged long ago; only
/// while it calls it connected does its word hold.
#[test]
fn a_list_joins_only_what_it_calls_connected() {
    let list = |connected: bool| {
        [
            seen("told.connected", connected).told(),
            seen("told.mac", "3c:ef:8c:00:00:01").told(),
        ]
    };
    let camera = [seen("maker.class", "IPC")];
    let (yes, no) = (list(true), list(false));
    let it = at(Some("3c:ef:8c:00:00:01"), &camera);
    assert_eq!(groups(&join(&[it, at(None, &yes)])), [vec![0, 1]]);
    assert_eq!(groups(&join(&[it, at(None, &no)])), [vec![0], vec![1]]);

    // What holds is the last it said, and only for what it said with it.
    let told = |field: &str, value: serde_json::Value, ago: i64| {
        Observation::value(field, value, NOW - ago, "NVR-1").told()
    };
    let mac = |ago| told("told.mac", "3c:ef:8c:00:00:01".into(), ago);
    let connected = |yes: bool, ago| told("told.connected", yes.into(), ago);
    for (joins, list) in [
        (
            true,
            [mac(DAY), connected(true, DAY), connected(false, 2 * DAY)],
        ),
        (false, [mac(DAY), connected(true, DAY), connected(false, 0)]),
        // The channel has another camera since.
        (
            false,
            [
                mac(DAY),
                connected(true, DAY),
                told("told.mac", "3c:ef:8c:00:00:02".into(), 0),
            ],
        ),
        (false, [mac(DAY), connected(true, 0), connected(false, DAY)]),
        // A source that writes the word and not the value.
        (
            true,
            [
                mac(0),
                told("told.connected", "true".into(), 30_000),
                connected(false, DAY),
            ],
        ),
    ] {
        let joined = join(&[it, at(None, &list)]);
        assert_eq!(joined.things.len() == 1, joins, "{list:?}");
    }
}

#[test]
fn the_order_of_sightings_changes_nothing() {
    let mut chance = Chance(7);
    let macs = [
        "3c:ef:8c:00:00:01",
        "3c:ef:8c:00:00:02",
        "3c:ef:8c:00:00:03",
    ];
    let devices = devices();
    let mut sightings: Vec<(Option<&str>, Vec<Observation>)> = Vec::new();
    for _ in 0..40 {
        let mut seen = chance.of(&devices).1.clone();
        seen.push(common::seen("ssh.key", format!("key-{}", chance.below(12))));
        // The same number in two spellings.
        let serial = ["AB-12", "ab12", "AB12", "CD-34"];
        seen.push(common::seen("maker.brand", "Dahua"));
        seen.push(common::seen("maker.serial", *chance.of(&serial)));
        if chance.below(3) == 0 {
            seen.push(common::seen("dhcp.host_name", *chance.of(&["one", "two"])));
        }
        let mac = (chance.below(2) == 0).then(|| *chance.of(&macs));
        sightings.push((mac, seen));
    }
    // What has to be the same: who is with whom, by what, and what is common.
    let result = |order: &[usize]| {
        let list: Vec<Sighting<'_>> = order
            .iter()
            .map(|at| &sightings[*at])
            .map(|(mac, seen)| self::at(*mac, seen))
            .collect();
        let joined = join(&list);
        let mut things: Vec<_> = joined
            .things
            .into_iter()
            .map(|thing| {
                let mut who: Vec<usize> = thing.sightings.iter().map(|at| order[*at]).collect();
                who.sort_unstable();
                (who, thing.by)
            })
            .collect();
        things.sort();
        (things, joined.common)
    };
    let mut order: Vec<usize> = (0..sightings.len()).collect();
    let first = result(&order);
    assert!(
        first.0.iter().any(|(who, _)| who.len() > 2) && !first.1.is_empty(),
        "the list shows both cases: {first:?}"
    );
    for _ in 0..20 {
        for at in (1..order.len()).rev() {
            order.swap(at, chance.below(at + 1));
        }
        assert_eq!(result(&order), first);
    }
}
