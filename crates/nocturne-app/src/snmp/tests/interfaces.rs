//! What an agent says of each interface, and of the VLANs they are in.
//! Synthetic, as everything in this directory is.

use pretty_assertions::assert_eq;

use super::*;

/// A switch whose agent has everything there is to say about a port: one for
/// a camera, one nobody is plugged in to, a trunk, and an address in VLAN 30.
fn talkative() -> Mib {
    let mut mib = switch();
    mib.port(10104, "Gi1/0/4", "GigabitEthernet1/0/4")
        .interface(30, "Vl30", "Vlan30", 53)
        .bridge(&[(1, 10101), (2, 10102), (3, 10103), (4, 10104)])
        .cell(oids::IF_OPER_STATUS, &[10103], 2)
        .cell(oids::IF_OPER_STATUS, &[10104], 7)
        .cell(oids::IF_ADMIN_STATUS, &[10104], 2);
    for (n, port) in [10101u32, 10102, 10103, 10104].into_iter().enumerate() {
        let (at, n) = (&[port], n as u8 + 1);
        mib.cell(
            oids::IF_PHYS_ADDRESS,
            at,
            Value::OctetString(vec![2, 0, 0, 0, 1, n]),
        )
        .cell(oids::IF_MTU, at, 1_500)
        .cell(oids::IF_SPEED, at, Value::Gauge32(1_000_000_000))
        .cell(oids::IF_HIGH_SPEED, at, Value::Gauge32(1_000))
        .cell(
            oids::DOT3_STATS_DUPLEX_STATUS,
            at,
            if n == 2 { 2 } else { 3 },
        )
        .cell(oids::DOT3_STATS_FCS_ERRORS, at, Value::Counter32(n.into()));
        for (column, value) in [
            // More than 32 bits hold.
            (oids::IF_HC_IN_OCTETS, 5_000_000_000 + u64::from(n)),
            (oids::IF_HC_OUT_OCTETS, 6_000_000_000),
            (oids::IF_HC_IN_UCAST_PKTS, 1_000),
            (oids::IF_HC_IN_MULTICAST_PKTS, 200),
            (oids::IF_HC_IN_BROADCAST_PKTS, 30),
            (oids::IF_HC_OUT_UCAST_PKTS, 4_000),
            (oids::IF_HC_OUT_MULTICAST_PKTS, 500),
            (oids::IF_HC_OUT_BROADCAST_PKTS, 60),
        ] {
            mib.cell(column, at, Value::Counter64(value));
        }
        for (column, value) in [
            (oids::IF_IN_ERRORS, 1),
            (oids::IF_OUT_ERRORS, 2),
            (oids::IF_IN_DISCARDS, 3),
            (oids::IF_OUT_DISCARDS, 4),
        ] {
            mib.cell(column, at, Value::Counter32(value));
        }
    }
    mib.cell(oids::IF_ALIAS, &[10101], "Kamera Tor\t3 \n")
        // Port 3 has nobody on it and port 4 is switched off, and both are in
        // their VLANs all the same.
        .vlan(1, "default", &[2, 3], &[2, 3])
        .vlan(20, "voice", &[2], &[])
        .vlan(30, "cameras", &[1, 2, 4], &[1, 4])
        .pvid(1, 30)
        .pvid(2, 1)
        .pvid(3, 1)
        .pvid(4, 30)
        .address(30, "10.0.30.1/24")
        .address(30, "10.0.31.1/25");
    mib
}

impl Setup {
    /// Read the interfaces, and give the rows by name.
    async fn ports(&self) -> std::collections::BTreeMap<String, Json> {
        let outcome = self.collect(json!(["interfaces"])).await;
        assert_eq!(outcome["collected"], json!(["interfaces"]), "{outcome}");
        self.stored("interfaces").await["rows"]
            .as_array()
            .unwrap()
            .iter()
            .map(|row| (row["name"].as_str().unwrap().to_string(), row.clone()))
            .collect()
    }
}

#[tokio::test]
async fn a_port_says_how_it_stands_what_has_passed_and_what_it_is_for() {
    let setup = with_profile(&talkative(), "cisco_ios").await;
    let ports = setup.ports().await;
    assert_eq!(setup.missing("interfaces").await, Json::Null);
    assert_eq!(
        ports["GigabitEthernet1/0/1"],
        json!({
            "name": "GigabitEthernet1/0/1", "description": "Kamera Tor 3",
            "admin_up": true, "oper_up": true, "speed_bps": 1_000_000_000,
            "duplex": "full", "mtu": 1_500, "mac": "02:00:00:00:01:01",
            "ipv4": [], "ipv6": [], "mode": "access", "vlan": 30,
            "kind": "ethernetCsmacd",
            "counters": {
                "in_octets": 5_000_000_001_u64, "out_octets": 6_000_000_000_u64,
                "in_packets": 1_230, "out_packets": 4_560,
                "in_errors": 1, "out_errors": 2, "in_discards": 3, "out_discards": 4,
                "crc": 1, "in_rate_bps": null, "out_rate_bps": null,
            },
            "parent": null, "members": null,
        })
    );
    let trunk = &ports["GigabitEthernet1/0/2"];
    assert_eq!(
        (&trunk["mode"], &trunk["vlan"], &trunk["duplex"]),
        (&json!("trunk"), &json!(1), &json!("half"))
    );
    // Nobody is plugged in, and what speed and duplex would come of it is
    // not known; the agent has the ones the port is capable of.
    let empty = &ports["GigabitEthernet1/0/3"];
    assert_eq!(
        (&empty["admin_up"], &empty["oper_up"], &empty["duplex"]),
        (&json!(true), &json!(false), &json!(""))
    );
    assert_eq!(
        (&empty["mode"], &empty["vlan"]),
        (&json!("access"), &json!(1))
    );
    let off = &ports["GigabitEthernet1/0/4"];
    assert_eq!(
        (&off["admin_up"], &off["oper_up"], &off["vlan"]),
        (&json!(false), &json!(false), &json!(30))
    );
    // An interface of the device itself.
    let inside = &ports["Vlan30"];
    assert_eq!(inside["ipv4"], json!(["10.0.30.1/24", "10.0.31.1/25"]));
    assert_eq!(
        (&inside["mode"], &inside["vlan"]),
        (&json!(""), &Json::Null)
    );
}

#[tokio::test]
async fn what_an_agent_does_not_say_of_a_port_is_unknown_and_not_nought() {
    // The switch of the other tests says no more than what its ports are
    // called and that they are up.
    let mut mib = switch();
    // testing(3), and unknown(4).
    mib.cell(oids::IF_ADMIN_STATUS, &[10102], 3)
        .cell(oids::IF_OPER_STATUS, &[10102], 4)
        // What an agent says that cannot write the speed down, and what one
        // says that does not know it.
        .cell(oids::IF_SPEED, &[10101], Value::Gauge32(u32::MAX))
        .cell(oids::IF_HIGH_SPEED, &[10102], Value::Gauge32(0))
        .cell(oids::IF_SPEED, &[10102], Value::Gauge32(0))
        .cell(oids::IF_MTU, &[10101], 0)
        // Address of nobody.
        .cell(
            oids::IF_PHYS_ADDRESS,
            &[10101],
            Value::OctetString(vec![0; 6]),
        );
    let setup = known_by_snmp(&mib).await;
    let ports = setup.ports().await;
    let nothing = json!({
        "in_octets": null, "out_octets": null, "in_packets": null, "out_packets": null,
        "in_errors": null, "out_errors": null, "in_discards": null, "out_discards": null,
        "crc": null, "in_rate_bps": null, "out_rate_bps": null,
    });
    let expected = |name: &str, up: Json| {
        json!({
            "name": name, "description": "", "admin_up": up, "oper_up": up,
            "speed_bps": null, "duplex": "", "mtu": null, "mac": "",
            "ipv4": [], "ipv6": [], "mode": "", "vlan": null, "kind": "ethernetCsmacd",
            "counters": nothing, "parent": null, "members": null,
        })
    };
    assert_eq!(ports["Gi1/0/1"], expected("Gi1/0/1", json!(true)));
    assert_eq!(ports["Gi1/0/2"], expected("Gi1/0/2", Json::Null));
    // It says so, rather than let the blanks look like answers.
    assert_eq!(
        setup.missing("interfaces").await,
        json!([
            "the agent does not say which IP addresses the device has",
            "the agent does not say which VLANs its ports are in: it does not serve Q-BRIDGE-MIB",
        ])
    );
}

#[tokio::test]
async fn an_agent_without_the_wide_counters_is_read_by_the_narrow_ones() {
    let mut mib = talkative();
    for column in [
        oids::IF_HC_IN_OCTETS,
        oids::IF_HC_OUT_OCTETS,
        oids::IF_HC_IN_UCAST_PKTS,
        oids::IF_HC_IN_MULTICAST_PKTS,
        oids::IF_HC_IN_BROADCAST_PKTS,
        oids::IF_HC_OUT_UCAST_PKTS,
        oids::IF_HC_OUT_MULTICAST_PKTS,
        oids::IF_HC_OUT_BROADCAST_PKTS,
    ] {
        mib.without(column);
    }
    for (column, value) in [
        (oids::IF_IN_OCTETS, 100),
        (oids::IF_OUT_OCTETS, 200),
        (oids::IF_IN_UCAST_PKTS, 10),
        (oids::IF_IN_N_UCAST_PKTS, 1),
        (oids::IF_OUT_UCAST_PKTS, 20),
    ] {
        mib.cell(column, &[10101], Value::Counter32(value));
    }
    let setup = known_by_snmp(&mib).await;
    let ports = setup.ports().await;
    let counters = &ports["Gi1/0/1"]["counters"];
    assert_eq!(
        (&counters["in_octets"], &counters["out_octets"]),
        (&json!(100), &json!(200))
    );
    assert_eq!(counters["in_packets"], json!(11));
    assert_eq!(
        counters["out_packets"],
        Json::Null,
        "the ones to many are not counted, so nobody knows how many there were"
    );
    assert_eq!(counters["in_errors"], json!(1));
    assert_eq!(ports["Gi1/0/2"]["counters"]["in_octets"], Json::Null);
}

#[tokio::test]
async fn a_table_that_cannot_be_read_takes_its_own_part_of_the_interfaces_and_no_more() {
    let mut mib = talkative();
    // More VLANs than there are numbers for.
    for vlan in 1..=8_200 {
        mib.cell(oids::DOT1Q_VLAN_STATIC_NAME, &[vlan], "x");
    }
    let setup = known_by_snmp(&mib).await;
    let ports = setup.ports().await;
    let port = &ports["Gi1/0/1"];
    assert_eq!((&port["mode"], &port["vlan"]), (&json!(""), &Json::Null));
    assert_eq!(port["counters"]["crc"], json!(1));
    assert_eq!(ports["Vl30"]["ipv4"].as_array().unwrap().len(), 2);
    let missing = setup.missing("interfaces").await;
    let missing = missing.as_array().unwrap();
    assert_eq!(missing.len(), 1, "{missing:?}");
    let sentence = missing[0].as_str().unwrap();
    assert!(
        sentence
            .starts_with("the interfaces are here without their VLANs, which could not be read:")
            && sentence.contains("dot1qVlanStaticName"),
        "{sentence}"
    );
    // The VLANs themselves are a failure, and not half a list.
    let outcome = setup.collect(json!(["vlans"])).await;
    assert_eq!(outcome["problems"][0]["code"], "failed", "{outcome}");
    assert_eq!(setup.stored("vlans").await, Json::Null);

    // And without the agent there are no interfaces, short or whole.
    let good = setup.stored("interfaces").await;
    setup.host.show(&talkative());
    setup.host.line.cut_after(6);
    let outcome = setup.collect(json!(["interfaces"])).await;
    assert_eq!(outcome["collected"], json!([]), "{outcome}");
    assert_eq!(setup.stored("interfaces").await, good);
}

#[tokio::test]
async fn an_address_has_the_length_of_its_prefix_from_whichever_table_says_it() {
    let mut mib = switch();
    let v4 = |last: u8| vec![1, 4, 10, 0, 9, u32::from(last)];
    let to = |index: &str| {
        Value::Oid(
            format!("{}.{index}", oids::IP_ADDRESS_PREFIX_ORIGIN)
                .parse()
                .unwrap(),
        )
    };
    let nowhere = || Value::Oid("0.0".parse().unwrap());
    let mut six = vec![2, 16, 0x20, 0x01, 0x0d, 0xb8];
    six.extend([0; 11]);
    six.push(7);
    let mut link_local = vec![2, 16, 0xfe, 0x80];
    link_local.extend([0; 13]);
    link_local.push(7);
    // Address, interface, type, prefix, status.
    for (at, index, kind, prefix, status) in [
        (v4(1), 10101, 1, to("10101.1.4.10.0.9.0.26"), 1),
        // One the newer table has no length for and the older one has.
        (v4(2), 10101, 1, nowhere(), 1),
        // One that nobody has a length for.
        (v4(3), 10101, 1, nowhere(), 1),
        // The network's broadcast address, and one that somebody else has.
        (v4(63), 10101, 3, to("10101.1.4.10.0.9.0.26"), 1),
        (v4(4), 10101, 1, nowhere(), 7),
        (
            six,
            10102,
            1,
            to("10102.2.16.32.1.13.184.0.0.0.0.0.0.0.0.0.0.0.0.64"),
            1,
        ),
        (link_local, 10102, 1, nowhere(), 1),
        // On an interface the agent does not list.
        (v4(5), 77, 1, nowhere(), 1),
    ] {
        mib.cell(oids::IP_ADDRESS_IF_INDEX, &at, index)
            .cell(oids::IP_ADDRESS_TYPE, &at, kind)
            .cell(oids::IP_ADDRESS_PREFIX, &at, prefix)
            .cell(oids::IP_ADDRESS_STATUS, &at, status);
    }
    mib.address(10101, "10.0.9.2/29")
        .address(10103, "10.0.8.1/32")
        .address(10103, "127.0.0.1/8");
    let setup = known_by_snmp(&mib).await;
    let ports = setup.ports().await;
    assert_eq!(
        ports["Gi1/0/1"]["ipv4"],
        json!(["10.0.9.1/26", "10.0.9.2/29", "10.0.9.3"])
    );
    assert_eq!(ports["Gi1/0/2"]["ipv6"], json!(["2001:db8::7/64"]));
    assert_eq!(ports["Gi1/0/3"]["ipv4"], json!(["10.0.8.1/32"]));
    assert_eq!(
        setup.missing("interfaces").await[0],
        "1 of the device's IP addresses are on interfaces the agent does not list"
    );
}

#[tokio::test]
async fn several_ports_that_are_one_say_which_they_are() {
    let mut mib = switch();
    mib.interface(5001, "Po1", "Port-channel1", 161)
        .interface(5002, "Po2", "Port-channel2", 161)
        .interface(5003, "Po3", "Port-channel3", 161)
        // Which aggregate a port has joined: the first, none, itself. Some
        // agents list the aggregates among the ports as well.
        .cell(oids::DOT3AD_AGG_PORT_ATTACHED_AGG_ID, &[5003], 5003)
        .cell(oids::DOT3AD_AGG_PORT_ATTACHED_AGG_ID, &[10101], 5001)
        .cell(oids::DOT3AD_AGG_PORT_ATTACHED_AGG_ID, &[10102], 0)
        .cell(oids::DOT3AD_AGG_PORT_ATTACHED_AGG_ID, &[10103], 10103);
    // Which interface is on top of which: two ports under the second, and
    // nothing under the third. A VLAN on top of a port is no aggregate.
    mib.interface(30, "Vl30", "Vlan30", 53);
    for pair in [[5002, 10102], [5002, 10103], [5003, 0], [30, 10101]] {
        mib.cell(oids::IF_STACK_STATUS, &pair, 1);
    }
    let setup = with_profile(&mib, "cisco_ios").await;
    let ports = setup.ports().await;
    let members = |name: &str| ports[name]["members"].clone();
    assert_eq!(members("Port-channel1"), json!(["GigabitEthernet1/0/1"]));
    assert_eq!(
        members("Port-channel2"),
        json!(["GigabitEthernet1/0/2", "GigabitEthernet1/0/3"])
    );
    assert_eq!(
        members("Port-channel3"),
        json!([]),
        "it says there are none"
    );
    assert_eq!(members("Vlan30"), Json::Null);

    // One of which nobody says anything has not none.
    mib.without(oids::IF_STACK_STATUS)
        .without(oids::DOT3AD_AGG_PORT_ATTACHED_AGG_ID);
    setup.host.show(&mib);
    assert_eq!(setup.ports().await["Port-channel1"]["members"], Json::Null);
}

// ------------------------------------------------------------------ VLANs

impl Setup {
    /// Read the VLANs: number, name, and the ports that are in it.
    async fn vlans(&self) -> Json {
        let outcome = self.collect(json!(["vlans"])).await;
        assert_eq!(outcome["collected"], json!(["vlans"]), "{outcome}");
        let rows = self.stored("vlans").await["rows"].clone();
        rows.as_array()
            .unwrap()
            .iter()
            .map(|row| json!([row["id"], row["name"], row["status"], row["interfaces"]]))
            .collect()
    }
}

#[tokio::test]
async fn a_vlan_has_its_name_and_the_ports_that_are_in_it() {
    let setup = known_by_snmp(&talkative()).await;
    assert_eq!(
        setup.vlans().await,
        json!([
            [1, "default", "active", ["Gi1/0/2", "Gi1/0/3"]],
            [20, "voice", "active", ["Gi1/0/2"]],
            [30, "cameras", "active", ["Gi1/0/1", "Gi1/0/2", "Gi1/0/4"]],
        ])
    );
    assert_eq!(setup.missing("vlans").await, Json::Null);
}

#[tokio::test]
async fn a_switch_that_only_lists_the_vlans_in_effect_is_read_by_those() {
    let mut mib = switch();
    // The table of what is configured has the names, and a bridge port that
    // is no interface: the switch's own processor, as Dell has it.
    mib.vlan(30, "cameras", &[], &[]);
    for (since, vlan, ports, untagged) in [
        // Without a list of its own in the other table.
        (0, 1, vec![2, 3], vec![2, 3]),
        // The same VLAN at two times, as a D-Link has it.
        (0, 30, vec![1, 3, 481], vec![1]),
        (7_201, 30, vec![1, 3, 481], vec![1]),
        // Junos has numbers of its own for VLANs without one.
        (0, 4_097, vec![1], vec![1]),
    ] {
        let list = crate::testing::snmp::port_list;
        mib.cell(
            oids::DOT1Q_VLAN_CURRENT_EGRESS_PORTS,
            &[since, vlan],
            list(&ports),
        )
        .cell(
            oids::DOT1Q_VLAN_CURRENT_UNTAGGED_PORTS,
            &[since, vlan],
            list(&untagged),
        );
    }
    let setup = known_by_snmp(&mib).await;
    assert_eq!(
        setup.vlans().await,
        json!([
            [1, "", "active", ["Gi1/0/2", "Gi1/0/3"]],
            [30, "cameras", "active", ["Gi1/0/1", "Gi1/0/3"]],
        ])
    );
    assert_eq!(
        setup.missing("vlans").await,
        json!([
            "bridge ports 481 are in VLANs, and the agent ties them to no interface",
            "the agent has VLANs 4097, and no VLAN has a number above 4094, so they are left out",
        ])
    );
    // The port that carries VLAN 30 with a tag beside the one it has without.
    let ports = setup.ports().await;
    assert_eq!(
        (&ports["Gi1/0/1"]["mode"], &ports["Gi1/0/1"]["vlan"]),
        (&json!("access"), &json!(30))
    );
    assert_eq!(
        (&ports["Gi1/0/3"]["mode"], &ports["Gi1/0/3"]["vlan"]),
        (&json!(""), &json!(1)),
        "a telephone and a computer, or a switch: the agent does not say which"
    );
}

#[tokio::test]
async fn one_vlan_for_every_port_is_only_believed_where_the_lists_bear_it_out() {
    // Cisco's small switches have 1 for the VLAN of everything that comes in,
    // whichever VLAN the port is in.
    let mut mib = switch();
    mib.vlan(1, "default", &[3], &[3])
        .vlan(30, "cameras", &[1], &[1])
        .pvid(1, 1)
        .pvid(2, 1)
        .pvid(3, 1);
    let setup = known_by_snmp(&mib).await;
    let ports = setup.ports().await;
    let of = |name: &str| (ports[name]["mode"].clone(), ports[name]["vlan"].clone());
    assert_eq!(of("Gi1/0/1"), (json!("access"), json!(30)));
    assert_eq!(of("Gi1/0/2"), (json!(""), Json::Null), "in no list");
    assert_eq!(of("Gi1/0/3"), (json!("access"), json!(1)));

    // One that has nobody anywhere but in VLAN 1 says the same thing and
    // means it.
    mib.without(oids::DOT1Q_VLAN_STATIC_TABLE)
        .vlan(1, "default", &[1, 3], &[1, 3]);
    setup.host.show(&mib);
    let ports = setup.ports().await;
    assert_eq!(
        ports["Gi1/0/2"]["vlan"],
        json!(1),
        "down, and not in the list"
    );
}

#[tokio::test]
async fn a_switch_without_a_vlan_and_an_agent_that_does_not_say_are_two_answers() {
    let mut none = switch();
    none.scalar(oids::DOT1Q_NUM_VLANS, Value::Gauge32(0));
    let setup = known_by_snmp(&none).await;
    assert_eq!(setup.vlans().await, json!([]));

    let setup = known_by_snmp(&switch()).await;
    let outcome = setup.collect(json!(["vlans"])).await;
    assert_eq!(outcome["collected"], json!([]));
    assert_eq!(outcome["problems"][0]["code"], "unsupported", "{outcome}");
    assert_eq!(setup.stored("vlans").await, Json::Null);
    assert_eq!(setup.failures().await, json!([]));
}
