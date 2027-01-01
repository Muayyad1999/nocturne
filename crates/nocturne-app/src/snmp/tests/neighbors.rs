//! Who is heard on which port, over LLDP and CDP.

use pretty_assertions::assert_eq;

use super::*;
use crate::testing::snmp::Announces;

const SWITCH: &str = "20:77:59:00:00:01";

/// A camera as it describes itself: no name for its port, the address of its
/// card instead.
const A_CAMERA: Announces<'static> = Announces {
    mac: CAMERA,
    name: "CAM-GATE-3",
    description: "IP Camera",
    port: "",
    port_description: "eth0",
    // stationOnly
    capabilities: 0x01,
    address: "10.20.0.33",
};

/// The switch upstream.
const AN_UPLINK: Announces<'static> = Announces {
    mac: SWITCH,
    name: "CORE1",
    description: "Synthetic core switch",
    port: "Gi2/0/24",
    port_description: "to the car park",
    // bridge and router
    capabilities: 0x28,
    address: "10.0.0.1",
};

impl Setup {
    /// Read the neighbours and give the ones there are.
    async fn neighbors(&self) -> Vec<Heard> {
        let outcome = self.collect(json!(["neighbors"])).await;
        assert_eq!(outcome["collected"], json!(["neighbors"]), "{outcome}");
        self.heard().await
    }

    async fn heard(&self) -> Vec<Heard> {
        self.stored("neighbors").await["rows"]
            .as_array()
            .expect("rows")
            .iter()
            .map(|row| {
                let text = |key: &str| row[key].as_str().unwrap_or_default().to_string();
                (
                    text("local_interface"),
                    text("device"),
                    text("remote_interface"),
                )
            })
            .collect()
    }
}

/// The port a neighbour was heard on, what it is called and what it calls its
/// own port.
type Heard = (String, String, String);

fn heard(on: &str, who: &str, at: &str) -> Heard {
    (on.to_string(), who.to_string(), at.to_string())
}

#[tokio::test]
async fn a_neighbour_is_on_its_port_with_what_it_says_it_is_and_where_to_reach_it() {
    let mut mib = switch();
    mib.neighbour(&[0, 2, 7], &A_CAMERA)
        .neighbour(&[0, 3, 1], &AN_UPLINK);
    // What the camera adds as an endpoint: its class, its maker, its model.
    mib.cell(oids::LLDP_XMED_REM_DEVICE_CLASS, &[0, 2, 7], 1)
        .cell(oids::LLDP_XMED_REM_MFG_NAME, &[0, 2, 7], "Dahua")
        .cell(oids::LLDP_XMED_REM_MODEL_NAME, &[0, 2, 7], "IPC-HFW5442E");
    let setup = known_by_snmp(&mib).await;
    let outcome = setup.collect(json!(["neighbors"])).await;
    assert_eq!(outcome["problems"], json!([]), "{outcome}");
    let stored = setup.stored("neighbors").await;
    assert_eq!(stored["source"], "snmp");
    assert_eq!(
        stored["rows"],
        json!([
            {
                "local_interface": "Gi1/0/2",
                "device": "CAM-GATE-3",
                "chassis": A_CAMERA.mac,
                "remote_interface": "eth0",
                "platform": "Dahua IPC-HFW5442E",
                "address": "10.20.0.33",
                "protocol": "lldp",
                "capabilities": "Station Only, Host (LLDP-MED endpoint)",
            },
            {
                "local_interface": "Gi1/0/3",
                "device": "CORE1",
                "chassis": AN_UPLINK.mac,
                "remote_interface": "Gi2/0/24",
                "platform": "Synthetic core switch",
                "address": "10.0.0.1",
                "protocol": "lldp",
                "capabilities": "Bridge, Router",
            },
        ])
    );
}

#[tokio::test]
async fn a_neighbour_is_put_on_the_port_the_agent_means_whichever_way_it_numbers_them() {
    // Three ports whose ifIndexes, 1 to 3, are the numbers of other ports.
    let mut crossed = Mib::named("SW1", "Synthetic switch");
    crossed
        .port(1, "lan1", "Port 1")
        .port(2, "lan2", "Port 2")
        .port(3, "lan3", "Port 3")
        .bridge(&[(1, 3), (2, 1), (3, 2)])
        .neighbour(&[0, 2, 7], &A_CAMERA);
    // The agent says what it calls the ports its LLDP numbers mean: port 2 is
    // what neither of the two other readings makes of it.
    let mut by_name = crossed.clone();
    by_name.announced(2, "lan3");
    // It names another port and not this one, and the one it names shows
    // that its numbers are not the bridge's.
    let mut shown_wrong = crossed.clone();
    shown_wrong.announced(1, "lan1");
    let mut router = Mib::named("RT1", "Synthetic router, which has no bridge");
    router
        .port(4, "wan1", "wan1")
        .port(5, "lan1", "lan1")
        .neighbour(&[0, 5, 7], &A_CAMERA);
    let mut without_time = switch();
    without_time.neighbour(&[2, 7], &A_CAMERA);
    // Its bridge has its ports by their ifIndexes, and LLDP counts them.
    let mut counting = Mib::named("SW1", "Synthetic switch");
    counting
        .port(49153, "gigabitEthernet 1/0/1", "gigabitEthernet 1/0/1")
        .port(49154, "gigabitEthernet 1/0/2", "gigabitEthernet 1/0/2")
        .bridge(&[(49153, 49153), (49154, 49154)])
        .neighbour(&[0, 2, 7], &A_CAMERA);

    for (mib, on, what) in [
        (&by_name, "lan3", "the name it announces"),
        (&shown_wrong, "lan2", "the reading that is left"),
        (&router, "lan1", "the interface of that index"),
        (
            &without_time,
            "Gi1/0/2",
            "an index without its first number",
        ),
        (
            &counting,
            "gigabitEthernet 1/0/2",
            "the second port there is",
        ),
        (&crossed, "", "two readings, and nothing to choose by"),
    ] {
        let setup = known_by_snmp(mib).await;
        assert_eq!(
            setup.neighbors().await,
            [heard(on, "CAM-GATE-3", "eth0")],
            "{what}"
        );
        let missing = setup.missing("neighbors").await;
        if on.is_empty() {
            assert_eq!(
                missing,
                json!(["1 LLDP neighbour is listed without a word about the interface"]),
                "it says so rather than taking one"
            );
        } else {
            assert_eq!(missing, Json::Null, "{what}");
        }
    }
}

/// RouterOS up to 7.1 leaves the port out of its LLDP table, and has it in its
/// own neighbour table under the same number, as published recordings show.
#[tokio::test]
async fn a_port_the_lldp_table_leaves_out_is_taken_from_the_makers_own() {
    let mut mib = Mib::named("RT1", "RouterOS (synthetic)");
    mib.port(1, "ether1", "ether1")
        .port(2, "ether2", "ether2")
        .neighbour(&[0, 0, 11], &AN_UPLINK)
        .neighbour(&[0, 0, 12], &A_CAMERA)
        .cell("1.3.6.1.4.1.14988.1.1.11.1.1.8", &[11], 1)
        .cell("1.3.6.1.4.1.14988.1.1.11.1.1.8", &[12], 2);
    let known = with_profile(&mib, "mikrotik_routeros").await;
    assert_eq!(
        known.neighbors().await,
        [
            heard("ether1", "CORE1", "Gi2/0/24"),
            heard("ether2", "CAM-GATE-3", "eth0"),
        ]
    );
    assert_eq!(known.missing("neighbors").await, Json::Null);

    // Under a profile that knows nothing of that table, the neighbours are
    // there and the ports are said not to be known.
    let unknown = with_profile(&mib, "generic").await;
    let ports: Vec<String> = unknown
        .neighbors()
        .await
        .into_iter()
        .map(|(on, ..)| on)
        .collect();
    assert_eq!(ports, ["", ""]);
    assert!(
        unknown
            .missing("neighbors")
            .await
            .to_string()
            .contains("2 LLDP neighbours are listed without a word about the interface")
    );
}

#[tokio::test]
async fn what_cdp_hears_stands_beside_what_lldp_does() {
    let mut mib = switch();
    mib.neighbour(&[0, 3, 1], &AN_UPLINK);
    let at = [10102, 4];
    mib.cell(oids::CDP_CACHE_DEVICE_ID, &at, "AP-7.example.net")
        .cell(oids::CDP_CACHE_DEVICE_PORT, &at, "GigabitEthernet0")
        .cell(oids::CDP_CACHE_PLATFORM, &at, "cisco AIR-AP2802I-E-K9")
        .cell(oids::CDP_CACHE_ADDRESS_TYPE, &at, 1)
        .cell(
            oids::CDP_CACHE_ADDRESS,
            &at,
            Value::OctetString(vec![10, 30, 0, 7]),
        )
        .cell(
            oids::CDP_CACHE_CAPABILITIES,
            &at,
            Value::OctetString(vec![0, 0, 0, 0x26]),
        );
    let setup = known_by_snmp(&mib).await;
    assert_eq!(
        setup.neighbors().await,
        [
            heard("Gi1/0/2", "AP-7.example.net", "GigabitEthernet0"),
            heard("Gi1/0/3", "CORE1", "Gi2/0/24"),
        ]
    );
    let row = &setup.stored("neighbors").await["rows"][0];
    assert_eq!(row["protocol"], "cdp");
    assert_eq!(row["address"], "10.30.0.7");
    assert_eq!(row["platform"], "cisco AIR-AP2802I-E-K9");
    assert_eq!(
        row["capabilities"],
        "Trans-Bridge, Source-Route-Bridge, IGMP"
    );
}

#[tokio::test]
async fn an_address_nothing_can_be_reached_at_is_not_given_for_a_neighbours() {
    let mut mib = switch();
    // Before it has one from DHCP, a camera announces 0.0.0.0; and a switch
    // may announce the address it has inside itself beside the real one.
    for (port, address) in [(1, "0.0.0.0"), (2, "255.255.255.255"), (3, "127.0.0.1")] {
        mib.neighbour(
            &[0, port, 1],
            &Announces {
                address,
                ..A_CAMERA
            },
        );
    }
    mib.cell(
        oids::LLDP_REM_MAN_ADDR_IF_SUBTYPE,
        &[0, 3, 1, 1, 4, 10, 0, 0, 9],
        2,
    );
    let setup = known_by_snmp(&mib).await;
    setup.neighbors().await;
    let rows = setup.stored("neighbors").await["rows"].clone();
    let addresses: Vec<&str> = rows
        .as_array()
        .unwrap()
        .iter()
        .map(|row| row["address"].as_str().unwrap())
        .collect();
    assert_eq!(addresses, ["", "", "10.0.0.9"]);
}

#[tokio::test]
async fn of_several_addresses_the_one_a_neighbour_is_best_reached_at_is_given() {
    const IPV4: &[u32] = &[1, 4];
    const IPV6: &[u32] = &[2, 16];
    let routed = [0x2001, 0xdb8, 0, 0, 0, 0, 0, 7];
    let on_the_cable = [0xfe80, 0, 0, 0, 0, 0, 0, 7];
    let octets = |words: [u32; 8]| words.map(|word| [word >> 8, word & 0xff]).concat();
    let mut mib = switch();
    for (port, addresses) in [
        // Wherever in the table the best one is.
        (
            1,
            vec![(IPV4, vec![10, 0, 30, 7]), (IPV4, vec![169, 254, 1, 1])],
        ),
        (2, vec![(IPV4, vec![10, 0, 30, 8]), (IPV6, octets(routed))]),
        (
            3,
            vec![(IPV4, vec![169, 254, 1, 1]), (IPV6, octets(routed))],
        ),
        // One that is good on the cable alone is better than none.
        (4, vec![(IPV6, octets(on_the_cable))]),
    ] {
        mib.neighbour(
            &[0, port, 1],
            &Announces {
                address: "",
                ..A_CAMERA
            },
        );
        for (kind, address) in addresses {
            let at = [&[0, port, 1], kind, &address].concat();
            mib.cell(oids::LLDP_REM_MAN_ADDR_IF_SUBTYPE, &at, 2);
        }
    }
    let setup = known_by_snmp(&mib).await;
    setup.neighbors().await;
    let rows = setup.stored("neighbors").await["rows"].clone();
    let mut addresses: Vec<&str> = rows
        .as_array()
        .unwrap()
        .iter()
        .map(|row| row["address"].as_str().unwrap())
        .collect();
    addresses.sort_unstable();
    assert_eq!(
        addresses,
        ["10.0.30.7", "10.0.30.8", "2001:db8::7", "fe80::7"]
    );
}

#[tokio::test]
async fn a_neighbour_under_a_number_the_mib_does_not_have_is_counted_and_spoils_no_other() {
    let says = |name: &'static str, address: &'static str| Announces {
        mac: CAMERA,
        name,
        address,
        ..Announces::default()
    };
    let mut mib = switch();
    mib.neighbour(&[0, 2, 1, 9], &says("ODD", ""));
    let odd = mib.clone();
    mib.neighbour(&[0, 2, 1], &says("CAM7", "10.0.30.7"));
    let setup = known_by_snmp(&mib).await;
    setup.collect(json!(["neighbors"])).await;
    let stored = setup.stored("neighbors").await;
    let rows = stored["rows"].as_array().unwrap();
    assert_eq!(rows.len(), 1);
    assert_eq!(
        (&rows[0]["device"], &rows[0]["address"]),
        (&json!("CAM7"), &json!("10.0.30.7"))
    );
    let missing = stored["missing"][0].as_str().unwrap();
    assert!(
        missing.contains("1 LLDP neighbour is left out"),
        "{missing}"
    );

    // Nothing but those: that is not a switch with nobody around it.
    setup.host.show(&odd);
    let outcome = setup.collect(json!(["neighbors"])).await;
    assert_eq!(outcome["problems"][0]["code"], "failed", "{outcome}");
    assert_eq!(setup.stored("neighbors").await, stored);
}

#[tokio::test]
async fn nobody_there_nobody_listening_and_no_such_table_are_three_answers() {
    let without = known_by_snmp(&switch()).await;
    let outcome = without.collect(json!(["neighbors"])).await;
    assert_eq!(outcome["collected"], json!([]));
    assert_eq!(outcome["problems"][0]["code"], "unsupported", "{outcome}");
    let said = outcome["problems"][0]["message"].as_str().unwrap();
    assert!(
        said.contains("neither LLDP-MIB nor CISCO-CDP-MIB"),
        "{said}"
    );

    // LLDP on every port, and nobody who speaks it.
    let mut listening = switch();
    for port in 1..=3 {
        listening.cell(oids::LLDP_PORT_CONFIG_ADMIN_STATUS, &[port], 3);
    }
    let alone = known_by_snmp(&listening).await;
    assert_eq!(alone.neighbors().await, []);
    assert_eq!(alone.missing("neighbors").await, Json::Null);

    // LLDP off everywhere, as some switches leave the factory: that nobody
    // is heard says nothing about what is plugged in.
    let mut deaf = switch();
    for port in 1..=3 {
        deaf.cell(oids::LLDP_PORT_CONFIG_ADMIN_STATUS, &[port], 4);
    }
    let deaf = known_by_snmp(&deaf).await;
    let outcome = deaf.collect(json!(["neighbors"])).await;
    assert_eq!(outcome["collected"], json!([]), "{outcome}");
    assert_eq!(outcome["problems"][0]["code"], "unsupported", "{outcome}");
    let said = outcome["problems"][0]["message"].as_str().unwrap();
    assert!(said.contains("LLDP is off"), "{said}");
    assert_eq!(deaf.stored("neighbors").await, Json::Null);
}

#[tokio::test]
async fn a_neighbour_may_announce_anything_and_stays_one_row_of_text() {
    let long = "x".repeat(255);
    let mut mib = switch();
    mib.neighbour(
        &[0, 1, 1],
        &Announces {
            mac: PHONE,
            // Colours and a cleared screen, a line that is not one, letters
            // turned round.
            name: "CORE1\u{202e}2WS\r\nGi0/1 CORE9",
            description: &long,
            port: "Gi0/1\n\n",
            ..Announces::default()
        },
    )
    .neighbour(
        &[0, 2, 2],
        &Announces {
            mac: PRINTER,
            name: "\u{1b}[2J\u{1b}[31mowned",
            ..Announces::default()
        },
    )
    // A row with nothing in it that could be called anything.
    .cell(oids::LLDP_REM_CHASSIS_ID_SUBTYPE, &[0, 3, 3], 7)
    .cell(oids::LLDP_REM_CHASSIS_ID, &[0, 3, 3], "");
    let setup = known_by_snmp(&mib).await;
    assert_eq!(
        setup.neighbors().await,
        [
            heard("Gi1/0/1", "CORE12WS Gi0/1 CORE9", "Gi0/1"),
            // What is no text at all is not shown, and the card's address
            // still says who it is.
            heard("Gi1/0/2", PRINTER, PRINTER),
        ]
    );
    let rows = setup.stored("neighbors").await["rows"].clone();
    assert_eq!(rows[0]["platform"].as_str().unwrap().len(), 255);
    assert_eq!(
        setup.missing("neighbors").await,
        json!([
            "1 LLDP neighbour is listed with neither a name nor an address, so there is nothing to go by"
        ])
    );
}
