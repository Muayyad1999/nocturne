//! The reader against agents on loopback sockets, through `collect.run`.
//!
//! Every table is written by hand (synthetic): laid out the way the MIBs say,
//! or the way published recordings of real agents show their makers get it
//! wrong. What net-snmp's own agent serves is read in `snmpd.rs`.

use std::time::Duration;

use nocturne_snmp::{Value, oids};
use pretty_assertions::assert_eq;
use serde_json::{Value as Json, json};

use super::*;
use crate::testing::builder;
use crate::testing::snmp::{COMMUNITY, Host, Mib, Network, collect as collect_from, device};

mod entities;
mod interfaces;
mod neighbors;
mod poe;
mod routeros;
mod routes;
mod second;

const CAMERA: &str = "3c:ef:8c:10:20:30";
const PHONE: &str = "00:1b:21:aa:bb:cc";
const PRINTER: &str = "00:80:77:01:02:03";

/// A switch that numbers its interfaces from 10101, its bridge ports from 1
/// and its filtering databases from 1 too: none of the three is another.
fn switch() -> Mib {
    let mut mib = Mib::named("SW1", "Synthetic managed switch, not a real product");
    mib.port(10101, "Gi1/0/1", "GigabitEthernet1/0/1")
        .port(10102, "Gi1/0/2", "GigabitEthernet1/0/2")
        .port(10103, "Gi1/0/3", "GigabitEthernet1/0/3")
        .bridge(&[(1, 10101), (2, 10102), (3, 10103)])
        .vlan_database(1, 1)
        .vlan_database(20, 2)
        .vlan_database(30, 3)
        .learned(3, CAMERA, 2)
        .learned(2, PHONE, 3);
    mib
}

/// An application that knows one device, by its agent alone.
struct Setup {
    app: App,
    network: Arc<Network>,
    host: Host,
    id: String,
}

async fn known_by_snmp(mib: &Mib) -> Setup {
    with_profile(mib, "generic").await
}

async fn with_profile(mib: &Mib, profile: &str) -> Setup {
    let app = builder().build();
    let network = Network::of(&app);
    let host = network.host("10.0.0.2", mib).await;
    let id = device(&app, "SW1", "10.0.0.2", json!({"profile": profile})).await;
    Setup {
        app,
        network,
        host,
        id,
    }
}

impl Setup {
    async fn collect(&self, kinds: Json) -> Json {
        collect_from(&self.app, &self.id, kinds).await
    }

    /// Read the MAC table and give it in short.
    async fn mac_table(&self) -> Vec<Entry> {
        let outcome = self.collect(json!(["mac_table"])).await;
        assert_eq!(outcome["collected"], json!(["mac_table"]), "{outcome}");
        on(&self.stored("mac_table").await["rows"])
    }

    /// Read the MAC table, which cannot be read, and give the reason.
    async fn refused(&self) -> String {
        let outcome = self.collect(json!(["mac_table"])).await;
        assert_eq!(outcome["collected"], json!([]), "{outcome}");
        assert_eq!(outcome["problems"][0]["code"], "failed", "{outcome}");
        outcome["problems"][0]["message"]
            .as_str()
            .unwrap()
            .to_string()
    }

    async fn stored(&self, kind: &str) -> Json {
        self.app
            .rpc("collect.get", json!({"id": self.id, "kind": kind}))
            .await
            .unwrap()
    }

    /// What is known to be missing from a stored kind.
    async fn missing(&self, kind: &str) -> Json {
        self.stored(kind).await["missing"].clone()
    }

    async fn failures(&self) -> Json {
        self.app
            .rpc("collect.failures", json!({"id": self.id}))
            .await
            .unwrap()
    }
}

/// VLAN, address, interface and kind of a row of the MAC table.
type Entry = (Option<u64>, String, String, String);

fn on(rows: &Json) -> Vec<Entry> {
    rows.as_array()
        .expect("rows")
        .iter()
        .map(|row| {
            let text = |key: &str| row[key].as_str().unwrap_or_default().to_string();
            (
                row["vlan"].as_u64(),
                text("mac"),
                text("interface"),
                text("kind"),
            )
        })
        .collect()
}

fn entry(vlan: Option<u64>, mac: &str, interface: &str) -> Entry {
    (
        vlan,
        mac.to_string(),
        interface.to_string(),
        "dynamic".to_string(),
    )
}

// -------------------------------------------------------------- MAC table

#[tokio::test]
async fn an_address_is_on_the_interface_and_in_the_vlan_the_agent_says_and_not_the_number_it_uses()
{
    let setup = known_by_snmp(&switch()).await;
    let outcome = setup.collect(json!(["mac_table"])).await;
    assert_eq!(outcome["error"], Json::Null);
    assert_eq!(outcome["collected"], json!(["mac_table"]));
    assert_eq!(outcome["problems"], json!([]));

    let stored = setup.stored("mac_table").await;
    assert_eq!(stored["source"], "snmp");
    assert_eq!(
        on(&stored["rows"]),
        [
            entry(Some(20), PHONE, "Gi1/0/3"),
            entry(Some(30), CAMERA, "Gi1/0/2"),
        ]
    );
    assert_eq!(stored.get("missing"), None, "nothing is missing");
    assert_eq!(setup.failures().await, json!([]));
}

#[tokio::test]
async fn a_database_number_is_only_a_vlan_where_the_agent_or_the_vlans_it_has_say_so() {
    // Two VLANs learning into one database: which of them it was is not said.
    let mut shared = switch();
    shared.vlan_database(40, 3);
    let setup = known_by_snmp(&shared).await;
    assert_eq!(
        setup.mac_table().await,
        [
            entry(None, CAMERA, "Gi1/0/2"),
            entry(Some(20), PHONE, "Gi1/0/3"),
        ]
    );

    // No table that says which database a VLAN learns into.
    let mut silent = switch();
    silent.without(oids::DOT1Q_VLAN_CURRENT_TABLE);
    setup.host.show(&silent);
    let vlans = |table: &[Entry]| table.iter().map(|entry| entry.0).collect::<Vec<_>>();
    assert_eq!(vlans(&setup.mac_table().await), [None, None]);

    // The databases are numbered as VLANs the switch is known to have …
    let mut numbered = silent.clone();
    numbered
        .without(oids::DOT1Q_TP_FDB_TABLE)
        .learned(20, PHONE, 3)
        .learned(30, CAMERA, 2);
    for vlan in [1, 20, 30] {
        numbered.cell(oids::DOT1Q_VLAN_STATIC_ROW_STATUS, &[vlan], 1);
    }
    setup.host.show(&numbered);
    assert_eq!(vlans(&setup.mac_table().await), [Some(20), Some(30)]);

    // … while the one database of a switch with several VLANs is as likely
    // the one they all share as VLAN 1's.
    let mut one = numbered.clone();
    one.without(oids::DOT1Q_TP_FDB_TABLE).learned(1, CAMERA, 2);
    setup.host.show(&one);
    assert_eq!(vlans(&setup.mac_table().await), [None]);
}

#[tokio::test]
async fn databases_that_are_counted_are_not_taken_for_the_vlans_of_the_same_numbers() {
    let mut mib = switch();
    mib.without(oids::DOT1Q_VLAN_CURRENT_TABLE)
        .without(oids::DOT1Q_TP_FDB_TABLE);
    for vlan in [1, 2, 4, 5, 6] {
        mib.cell(oids::DOT1Q_VLAN_STATIC_ROW_STATUS, &[vlan], 1);
    }
    // Five VLANs, and databases 2, 4 and 5: counted, 4 is VLAN 5's.
    mib.learned(2, PHONE, 3)
        .learned(4, CAMERA, 2)
        .learned(5, PRINTER, 1);
    let setup = known_by_snmp(&mib).await;
    assert_eq!(
        setup.mac_table().await,
        [
            entry(None, PRINTER, "Gi1/0/1"),
            entry(None, CAMERA, "Gi1/0/2"),
            entry(Some(2), PHONE, "Gi1/0/3"),
        ]
    );
    // A number there are not so many VLANs for is no count.
    mib.learned(6, "00:80:77:00:00:09", 1);
    setup.host.show(&mib);
    let vlans: Vec<_> = setup.mac_table().await.iter().map(|row| row.0).collect();
    assert_eq!(vlans, [Some(2), Some(4), Some(5), Some(6)]);
}

#[tokio::test]
async fn an_address_in_two_vlans_nobody_can_tell_is_one_address_on_its_port() {
    let mut mib = switch();
    mib.without(oids::DOT1Q_VLAN_CURRENT_TABLE)
        .learned(7, CAMERA, 2)
        .learned(8, CAMERA, 2);
    let setup = known_by_snmp(&mib).await;
    assert_eq!(
        setup.mac_table().await,
        [
            entry(None, PHONE, "Gi1/0/3"),
            entry(None, CAMERA, "Gi1/0/2"),
        ]
    );
}

#[tokio::test]
async fn addresses_nobody_is_plugged_in_under_are_left_out() {
    let mut mib = switch();
    mib.entry(3, "02:00:00:00:00:01", 1, 4) // the switch's own
        .entry(3, "00:80:77:00:00:09", 1, 2) // no longer valid
        .entry(3, "01:00:5e:00:00:fb", 1, 3) // a multicast group
        .entry(3, "00:80:77:00:00:0a", 0, 3) // learned on no port
        .entry(3, PRINTER, 1, 5); // set by hand
    let setup = known_by_snmp(&mib).await;
    let table = setup.mac_table().await;
    assert_eq!(table.len(), 3, "{table:?}");
    let printer = table.iter().find(|entry| entry.1 == PRINTER).unwrap();
    assert_eq!(
        (printer.2.as_str(), printer.3.as_str()),
        ("Gi1/0/1", "static")
    );
}

#[tokio::test]
async fn a_bridge_without_vlans_and_one_that_numbers_its_rows_are_read_as_well() {
    let mut mib = switch();
    mib.without("1.3.6.1.2.1.17.7")
        .learned_plain(CAMERA, 2)
        .learned_plain(PHONE, 3);
    let setup = known_by_snmp(&mib).await;
    let expected = [
        entry(None, PHONE, "Gi1/0/3"),
        entry(None, CAMERA, "Gi1/0/2"),
    ];
    assert_eq!(setup.mac_table().await, expected);

    // FortiSwitch's layout: rows 1, 2, 3 …, the address in its column alone.
    mib.without(oids::DOT1D_TP_FDB_TABLE);
    for (row, mac, port) in [(1u32, CAMERA, 2), (2, PHONE, 3)] {
        let octets = mac
            .split(':')
            .map(|octet| u8::from_str_radix(octet, 16).unwrap())
            .collect();
        mib.cell(
            oids::DOT1D_TP_FDB_ADDRESS,
            &[row],
            Value::OctetString(octets),
        )
        .cell(oids::DOT1D_TP_FDB_PORT, &[row], port)
        .cell(oids::DOT1D_TP_FDB_STATUS, &[row], 3);
    }
    setup.host.show(&mib);
    assert_eq!(setup.mac_table().await, expected);

    // Q-BRIDGE-MIB indexes that say how long an address is.
    let mut long = switch();
    long.without(oids::DOT1Q_TP_FDB_TABLE).cell(
        oids::DOT1Q_TP_FDB_PORT,
        &[3, 6, 0x3c, 0xef, 0x8c, 0x10, 0x20, 0x30],
        2,
    );
    setup.host.show(&long);
    let table = setup.mac_table().await;
    assert_eq!(
        (table[0].0, table[0].1.as_str(), table[0].3.as_str()),
        (Some(30), CAMERA, ""),
        "and an agent that gives no status is not said to have learned it"
    );
}

#[tokio::test]
async fn an_agent_whose_port_table_is_no_use_is_taken_at_the_names_it_announces() {
    // TP-Link's JetStream: the base table lists ifIndexes, the address table
    // counts the ports.
    let mut mib = Mib::named("SW1", "Synthetic, JetStream's layout");
    for port in 1..=4 {
        let name = format!("gigabitEthernet 1/0/{port}");
        mib.port(49152 + port, &name, &name);
    }
    mib.bridge(&[
        (49153, 49153),
        (49154, 49154),
        (49155, 49155),
        (49156, 49156),
    ])
    .learned(30, CAMERA, 2);
    let setup = known_by_snmp(&mib).await;
    // Even without a name announced: the ports are called 1 to 4, in order.
    let expected = [entry(None, CAMERA, "gigabitEthernet 1/0/2")];
    assert_eq!(setup.mac_table().await, expected);

    // Two of them do not count from one, and then the names have to say it.
    let mut odd = mib.clone();
    odd.port(
        49157,
        "ten-gigabitEthernet 1/0/1",
        "ten-gigabitEthernet 1/0/1",
    )
    .bridge(&[(49157, 49157)]);
    setup.host.show(&odd);
    let reason = setup.refused().await;
    assert!(
        reason.contains("1 addresses on bridge ports 2 and does not say which interfaces"),
        "{reason}"
    );
    odd.announced(2, "gigabitEthernet 1/0/2");
    setup.host.show(&odd);
    assert_eq!(setup.mac_table().await, expected);

    // SONiC's: the base table counts from nought, so all of it is off by one.
    let mut sonic = Mib::named("SW1", "Synthetic, SONiC's layout");
    for port in 1..=4 {
        let name = format!("Eth1/{port}");
        sonic.port(port, &name, &name).announced(port, &name);
    }
    sonic
        .bridge(&[(0, 1), (1, 2), (2, 3), (3, 4)])
        .learned(1, CAMERA, 2);
    setup.host.show(&sonic);
    assert_eq!(setup.mac_table().await, [entry(None, CAMERA, "Eth1/2")]);
}

#[tokio::test]
async fn numbers_that_are_interface_indexes_are_not_looked_up_as_ports() {
    // RouterOS's layout: ports 21 to 23 are ether1 to ether3, whose ifIndexes
    // are 1, 2 and 21, and the older table has ifIndexes for ports. Read as
    // the port it seems to be, 21 would be ether1.
    let mut mib = Mib::named("SW1", "Synthetic, RouterOS's layout");
    mib.port(1, "ether1", "ether1")
        .port(2, "ether2", "ether2")
        .port(21, "ether3", "ether3")
        .interface(30, "bridge1", "bridge1", 209)
        .bridge(&[(21, 1), (22, 2), (23, 21)])
        .learned_plain(CAMERA, 21)
        .learned_plain(PHONE, 2)
        .learned_plain("02:00:00:00:00:01", 30);
    let expected = [entry(None, PHONE, "ether2"), entry(None, CAMERA, "ether3")];
    let setup = with_profile(&mib, "mikrotik_routeros").await;
    assert_eq!(setup.mac_table().await, expected);
    // The numbers show it by themselves too, as long as one of them is no port.
    let setup = known_by_snmp(&mib).await;
    assert_eq!(setup.mac_table().await, expected);

    // And its newer table has bridge ports and VLANs, but not every address.
    mib.without(oids::DOT1D_TP_FDB_TABLE)
        .vlan_database(20, 20)
        .learned(20, PHONE, 22)
        .learned_plain(CAMERA, 21)
        .learned_plain(PHONE, 2);
    let setup = with_profile(&mib, "mikrotik_routeros").await;
    assert_eq!(
        setup.mac_table().await,
        [
            entry(None, CAMERA, "ether3"),
            entry(Some(20), PHONE, "ether2"),
        ]
    );
}

#[tokio::test]
async fn numbers_that_may_be_ports_and_may_be_interfaces_place_nobody() {
    // Port 2 is Ethernet11 if 2 is a bridge port, and Ethernet2 if it is an
    // ifIndex. That 13 is an interface and no bridge port says it may well be
    // the second, and then the camera is not where the first would have it.
    let mut mib = Mib::named("SW1", "Synthetic, two ways to read one number");
    for index in [2, 11, 12, 13] {
        let name = format!("Eth{index}");
        mib.port(index, &name, &name);
    }
    mib.bridge(&[(1, 12), (2, 11)])
        .learned(1, CAMERA, 2)
        .learned(1, PHONE, 13);
    let setup = known_by_snmp(&mib).await;
    let reason = setup.refused().await;
    assert!(
        reason.contains("2 addresses on bridge ports 2, 13 and does not say which"),
        "{reason}"
    );
}

#[tokio::test]
async fn an_address_that_cannot_be_put_on_a_port_is_said_to_be_missing_and_none_is_guessed() {
    // Port 57 is the CPU's, or a tunnel, or a mistake.
    let mut mib = switch();
    mib.learned(3, PRINTER, 57);
    let setup = known_by_snmp(&mib).await;
    let outcome = setup.collect(json!(["mac_table"])).await;
    assert_eq!(outcome["collected"], json!(["mac_table"]));
    assert_eq!(outcome["problems"][0]["code"], "partial");
    let stored = setup.stored("mac_table").await;
    assert_eq!(on(&stored["rows"]).len(), 2, "{stored}");
    assert_eq!(
        stored["missing"],
        json!(["1 addresses are on bridge ports 57, which the agent ties to no interface"])
    );
    let status = setup
        .app
        .rpc("collect.status", json!({"id": setup.id}))
        .await
        .unwrap();
    assert_eq!(status[0]["missing"], stored["missing"]);

    // Not a single one can be: that is no table, not an empty one.
    mib.without(oids::DOT1D_BASE_PORT_TABLE);
    setup.host.show(&mib);
    let reason = setup.refused().await;
    assert!(
        reason.contains("3 addresses on bridge ports 2, 3, 57 and does not say which"),
        "{reason}"
    );
    // Nor is one that names no port at all.
    let mut portless = switch();
    portless
        .without(oids::DOT1Q_TP_FDB_TABLE)
        .learned(3, CAMERA, 0)
        .learned(3, PHONE, 0);
    setup.host.show(&portless);
    let reason = setup.refused().await;
    assert!(
        reason.contains("lists 2 addresses and names a port for none of them"),
        "{reason}"
    );
}

#[tokio::test]
async fn how_a_port_is_spelled_is_up_to_the_type_of_the_device_and_to_nothing_else() {
    for (profile, port) in [
        // Nobody has said what it is, and neither does the agent.
        ("", "Gi1/0/2"),
        ("generic", "Gi1/0/2"),
        // Kept as they are, and written out.
        ("hp_procurve", "Gi1/0/2"),
        ("cisco_ios", "GigabitEthernet1/0/2"),
    ] {
        let setup = with_profile(&switch(), profile).await;
        let table = setup.mac_table().await;
        assert_eq!(table[1], entry(Some(30), CAMERA, port), "{profile}");
    }
}

/// IOS's layout: the plain community sees VLAN 1, and every VLAN has an
/// address table and a base table of its own.
fn catalyst() -> (Mib, Mib, Mib) {
    let mut mib = Mib::named("SW1", "Synthetic, Cisco IOS's layout");
    mib.port(10101, "Gi1/0/1", "GigabitEthernet1/0/1")
        .port(10102, "Gi1/0/2", "GigabitEthernet1/0/2")
        .port(10103, "Gi1/0/3", "GigabitEthernet1/0/3");
    // Management domain 1; VLAN 99 is suspended, 1003 is for Token Ring.
    for (vlan, state, kind) in [(1u32, 1, 1), (30, 1, 1), (99, 2, 1), (1003, 1, 3)] {
        mib.cell(oids::VTP_VLAN_STATE, &[1, vlan], state).cell(
            oids::VTP_VLAN_TYPE,
            &[1, vlan],
            kind,
        );
    }
    let mut one = mib.clone();
    one.bridge(&[(1, 10101)]).learned_plain(PHONE, 1);
    // Port 1 of VLAN 30 is another interface than port 1 of VLAN 1.
    let mut thirty = mib.clone();
    thirty
        .bridge(&[(1, 10102), (2, 10103)])
        .learned_plain(CAMERA, 1)
        .learned_plain(PRINTER, 2);
    (one.clone(), one, thirty)
}

#[tokio::test]
async fn a_switch_that_keeps_a_table_per_vlan_is_asked_about_each() {
    let (plain, one, thirty) = catalyst();
    let setup = known_by_snmp(&plain).await;
    setup.host.show_as(&format!("{COMMUNITY}@1"), &one);
    setup.host.show_as(&format!("{COMMUNITY}@30"), &thirty);
    let expected = [
        entry(Some(1), PHONE, "Gi1/0/1"),
        entry(Some(30), PRINTER, "Gi1/0/3"),
        entry(Some(30), CAMERA, "Gi1/0/2"),
    ];
    assert_eq!(setup.mac_table().await, expected);

    // A VLAN it will not show: what the others have is not the table.
    let setup = known_by_snmp(&plain).await;
    setup.host.show_as(&format!("{COMMUNITY}@1"), &one);
    let reason = setup.refused().await;
    assert!(
        reason.contains("the one of VLAN 30 could not be read"),
        "{reason}"
    );
    assert!(!reason.contains(COMMUNITY), "a community is a secret");
}

// -------------------------------------------------------------------- ARP

#[tokio::test]
async fn an_arp_entry_says_the_address_the_mac_and_the_interface_by_its_name() {
    let mut mib = switch();
    mib.interface(30, "Vlan30", "Vlan30", 53)
        .arp(30, "10.0.30.7", CAMERA)
        .arp(30, "10.0.30.9", PHONE)
        .arp(30, "10.0.30.99", "00:00:00:00:00:00"); // asked, and no answer yet
    let setup = known_by_snmp(&mib).await;
    let outcome = setup.collect(json!(["arp"])).await;
    assert_eq!(outcome["problems"], json!([]));
    assert_eq!(
        setup.stored("arp").await["rows"],
        json!([
            {"ip": "10.0.30.7", "mac": CAMERA, "interface": "Vlan30", "age": ""},
            {"ip": "10.0.30.9", "mac": PHONE, "interface": "Vlan30", "age": ""},
        ])
    );

    // The newer table has the IPv6 neighbours and none of the others, as on
    // IOS XR: both are read. Of its four entries one was taken back, one is no
    // longer valid, and one is a question nobody has answered.
    for (last, kind, state) in [(7, 3, 1), (8, 2, 1), (9, 3, 5), (10, 3, 7)] {
        let mut six = vec![30, 2, 16, 0x20, 0x01, 0x0d, 0xb8];
        six.extend([0; 11]);
        six.push(last);
        mib.cell(
            oids::IP_NET_TO_PHYSICAL_PHYS_ADDRESS,
            &six,
            Value::OctetString(vec![0x3c, 0xef, 0x8c, 0x10, 0x20, 0x30]),
        )
        .cell(oids::IP_NET_TO_PHYSICAL_TYPE, &six, kind)
        .cell(oids::IP_NET_TO_PHYSICAL_STATE, &six, state);
    }
    setup.host.show(&mib);
    setup.collect(json!(["arp"])).await;
    let rows = setup.stored("arp").await["rows"].clone();
    let ips: Vec<&str> = rows
        .as_array()
        .unwrap()
        .iter()
        .map(|row| row["ip"].as_str().unwrap())
        .collect();
    assert_eq!(ips, ["2001:db8::7", "10.0.30.7", "10.0.30.9"]);
}

#[tokio::test]
async fn entries_that_cannot_be_read_are_counted_and_a_table_of_them_is_no_empty_one() {
    let nonsense = |mib: &mut Mib| {
        let mac = || Value::OctetString(vec![0x3c, 0xef, 0x8c, 0x10, 0x20, 0x30]);
        mib.cell(
            oids::IP_NET_TO_PHYSICAL_PHYS_ADDRESS,
            &[30, 1, 4, 10, 0],
            mac(),
        )
        .cell(
            oids::IP_NET_TO_MEDIA_PHYS_ADDRESS,
            &[30, 10, 0, 300, 1],
            mac(),
        );
    };
    let mut mib = switch();
    mib.interface(30, "Vlan30", "Vlan30", 53)
        .arp(30, "10.0.30.7", CAMERA);
    nonsense(&mut mib);
    let setup = known_by_snmp(&mib).await;
    setup.collect(json!(["arp"])).await;
    let stored = setup.stored("arp").await;
    assert_eq!(stored["rows"].as_array().unwrap().len(), 1);
    let missing = stored["missing"][0].as_str().unwrap();
    assert!(missing.contains("2 neighbours are left out"), "{missing}");

    // The older spelling of an index, with a word that an address follows,
    // can be read; and one nobody has answered for is nobody, wherever it is.
    let mut old = switch();
    old.cell(
        oids::IP_NET_TO_MEDIA_PHYS_ADDRESS,
        &[10101, 1, 10, 0, 30, 8],
        Value::OctetString(vec![0x3c, 0xef, 0x8c, 0x10, 0x20, 0x30]),
    )
    .cell(
        oids::IP_NET_TO_MEDIA_PHYS_ADDRESS,
        &[7],
        Value::OctetString(vec![0xff; 6]),
    );
    setup.host.show(&old);
    setup.collect(json!(["arp"])).await;
    let stored = setup.stored("arp").await;
    assert_eq!(stored["rows"][0]["ip"], "10.0.30.8");
    assert_eq!(stored["rows"][0]["interface"], "Gi1/0/1");
    assert_eq!(stored.get("missing"), None, "{stored}");

    let mut only = switch();
    nonsense(&mut only);
    setup.host.show(&only);
    let outcome = setup.collect(json!(["arp"])).await;
    assert_eq!(outcome["collected"], json!([]));
    assert_eq!(outcome["problems"][0]["code"], "failed", "{outcome}");
    assert_eq!(setup.stored("arp").await, stored, "what was known stays");
}

// ------------------------------------------------- not there, and nothing

#[tokio::test]
async fn an_agent_without_a_table_and_a_table_with_nothing_in_it_are_two_answers() {
    // A printer's agent: interfaces and nothing else.
    let mut printer = Mib::named("PRN", "Synthetic printer");
    printer.port(1, "eth0", "eth0").without(oids::IP_FORWARDING);
    let setup = known_by_snmp(&printer).await;
    let outcome = setup.collect(json!([])).await;
    assert_eq!(outcome["error"], Json::Null);
    assert_eq!(outcome["collected"], json!(["facts", "interfaces"]));
    for problem in outcome["problems"].as_array().unwrap() {
        let known = if problem["kind"] == "interfaces" || problem["kind"] == "facts" {
            // It has an address, or it could not have been asked, and it is
            // of some model or other.
            "partial"
        } else {
            "unsupported"
        };
        assert_eq!(problem["code"], known, "{problem}");
    }
    assert_eq!(setup.stored("mac_table").await, Json::Null);
    assert_eq!(setup.stored("arp").await, Json::Null);
    assert_eq!(setup.failures().await, json!([]), "nothing went wrong");

    // A switch nobody has said a word to yet.
    let mut quiet = switch();
    quiet.without(oids::DOT1Q_TP_FDB_TABLE);
    setup.host.show(&quiet);
    setup.collect(json!([])).await;
    assert_eq!(setup.stored("mac_table").await["rows"], json!([]));
    assert_eq!(setup.stored("arp").await["rows"], json!([]));
}

// ------------------------------------------------------------ cut short

/// A switch with `addresses` addresses on one port: many requests' worth.
fn crowded(addresses: u32) -> Mib {
    let mut mib = switch();
    for n in 0..addresses {
        let [_, a, b, c] = n.to_be_bytes();
        mib.learned(3, &format!("00:80:77:{a:02x}:{b:02x}:{c:02x}"), 1);
    }
    mib
}

#[tokio::test]
async fn a_table_cut_short_is_a_failure_and_the_last_good_one_stays_with_its_age() {
    let setup = known_by_snmp(&switch()).await;
    assert_eq!(setup.mac_table().await.len(), 2);
    let good = setup.stored("mac_table").await;

    // The device goes away in the middle of a table that has grown.
    setup.host.show(&crowded(400));
    setup.host.line.cut_after(8);
    let reason = setup.refused().await;
    assert!(
        reason.contains("dot1qTpFdbPort") && reason.contains("stopped answering after"),
        "{reason}"
    );
    assert_eq!(setup.stored("mac_table").await, good, "not a short table");
    let failures = setup.failures().await;
    assert_eq!(failures.as_array().unwrap().len(), 1, "{failures}");
    assert_eq!(failures[0]["kind"], "mac_table");
    assert_eq!(failures[0]["source"], "snmp");
    assert_eq!(failures[0]["attempts"], 1);
    assert_eq!(failures[0]["message"], reason);
    assert_eq!(failures[0]["last_good_at"], good["collected_at"]);

    // It fails again, and since when it has been failing stays.
    let since = failures[0]["since"].clone();
    setup.host.line.cut_after(8);
    setup.refused().await;
    let failures = setup.failures().await;
    assert_eq!(
        (&failures[0]["since"], &failures[0]["attempts"]),
        (&since, &json!(2))
    );

    // And then it works.
    setup.host.line.unplug(false);
    assert_eq!(setup.mac_table().await.len(), 402);
    assert_eq!(setup.failures().await, json!([]));
}

#[tokio::test]
async fn a_table_that_is_longer_than_one_read_takes_or_never_ends_is_a_failure() {
    let setup = known_by_snmp(&crowded(60)).await;
    let agent = |app: &App| {
        let device = inventory::get(app, &setup.id).unwrap();
        Agent::of(app, &device).unwrap()
    };
    let columns = [oids::DOT1Q_TP_FDB_PORT, oids::DOT1Q_TP_FDB_STATUS];
    let rows = agent(&setup.app).table(columns, 1_000).await.unwrap();
    assert_eq!(rows.len(), 62);
    let Err(Trouble::Bad(reason)) = agent(&setup.app).table(columns, 50).await else {
        panic!("a table of 62 rows is not one of 50");
    };
    assert!(reason.contains("more than the 50 rows"), "{reason}");

    // An agent that takes longer over a table than anybody waits for it.
    setup.host.line.delay(Duration::from_millis(30));
    let mut hurried = agent(&setup.app).patience(Duration::from_millis(40));
    hurried.begin(Kind::MacTable);
    let Err(Trouble::Bad(reason)) = hurried.table(columns, 1_000).await else {
        panic!("three pages at 30 ms each are not read in 40 ms");
    };
    assert!(reason.contains("longer than it is waited for"), "{reason}");
}

#[tokio::test]
async fn an_answer_too_long_for_the_way_back_is_asked_for_in_smaller_pieces() {
    let setup = known_by_snmp(&crowded(60)).await;
    // A page of this table is some two thousand octets.
    setup.host.line.lose_longer_than(700);
    setup
        .app
        .state::<SnmpState>()
        .set_timeout(Duration::from_millis(150));
    assert_eq!(setup.mac_table().await.len(), 62);
}

#[tokio::test]
async fn an_agent_that_stops_answering_is_not_asked_for_the_rest() {
    let mut mib = switch();
    mib.arp(10101, "10.0.0.9", CAMERA);
    let setup = known_by_snmp(&mib).await;
    // The uptime, two pages for the interfaces, and nothing after them.
    setup.host.line.cut_after(2);
    let before = setup.host.line.asked();
    let outcome = setup.collect(json!(["mac_table", "arp"])).await;
    assert_eq!(outcome["collected"], json!([]));
    let problems = outcome["problems"].as_array().unwrap();
    assert_eq!(problems.len(), 2, "one for each kind: {outcome}");
    let asked = setup.host.line.asked() - before;
    assert!(asked < 20, "asked {asked} times");

    // Nobody there at all: the device's error, and both kinds have failed.
    setup.host.line.unplug(true);
    let outcome = setup.collect(json!(["mac_table", "arp"])).await;
    let error = outcome["error"].as_str().unwrap();
    assert!(error.contains("the agent did not answer"), "{error}");
    let failures = setup.failures().await;
    let failed: Vec<_> = failures
        .as_array()
        .unwrap()
        .iter()
        .map(|failure| {
            (
                failure["kind"].as_str().unwrap(),
                failure["last_good_at"].clone(),
            )
        })
        .collect();
    assert_eq!(failed, [("mac_table", Json::Null), ("arp", Json::Null)]);
}

/// The switch with two VLANs on its ports: one of them for the camera alone,
/// and both on the port between it and the next switch.
fn with_vlans() -> Mib {
    let mut mib = switch();
    mib.vlan(20, "phones", &[1, 3], &[3])
        .vlan(30, "cameras", &[1, 2], &[2])
        .pvid(1, 1)
        .pvid(2, 30)
        .pvid(3, 20)
        .arp(10101, "10.0.0.9", CAMERA);
    mib
}

#[tokio::test]
async fn an_agent_that_stumbles_over_the_table_of_vlans_is_read_as_any_other_is() {
    let setup = known_by_snmp(&with_vlans()).await;
    let kinds = ["mac_table", "arp", "interfaces", "vlans", "facts"];
    let read = async || {
        let outcome = setup.collect(json!([])).await;
        assert_eq!(outcome["collected"].as_array().unwrap().len(), kinds.len());
        let mut rows = Vec::new();
        for kind in kinds {
            let stored = setup.stored(kind).await;
            rows.push((kind, stored["rows"].clone(), stored["missing"].clone()));
        }
        rows
    };
    let well_mannered = read().await;
    let interfaces = &well_mannered[2].1;
    assert_eq!(
        (&interfaces[1]["mode"], &interfaces[1]["vlan"]),
        (&json!("access"), &json!(30)),
        "there are VLANs to lose: {interfaces}"
    );
    // What the agent of RouterOS does, which `nocturne_snmp::Agent` says
    // more about: no answer at all to the four columns of that table.
    let tables = oids::DOT1Q_VLAN_STATIC_TABLE.parse::<nocturne_snmp::Oid>();
    let tables = tables.unwrap().parent().unwrap();
    setup.host.agent().stumble_over(tables, 4);
    assert_eq!(read().await, well_mannered);
    assert_eq!(setup.failures().await, json!([]));
}

#[tokio::test]
async fn ports_beyond_those_that_are_read_are_said_to_be_left_out() {
    let mut mib = switch();
    mib.vlan(20, "phones", &[3], &[3])
        .vlan(30, "cameras", &[2, 16_400], &[2]);
    let setup = known_by_snmp(&mib).await;
    setup.collect(json!(["interfaces", "vlans"])).await;
    for kind in ["interfaces", "vlans"] {
        let missing = setup.missing(kind).await.to_string();
        assert!(
            missing.contains("numbers above 16384 in 1 of its VLANs"),
            "{kind}: {missing}"
        );
    }
    let vlans = setup.stored("vlans").await["rows"].clone();
    assert_eq!(vlans[1]["interfaces"], json!(["Gi1/0/2"]), "{vlans}");
}

#[tokio::test]
async fn a_table_an_agent_says_nothing_to_costs_its_own_kind_and_no_other() {
    let setup = known_by_snmp(&with_vlans()).await;
    setup
        .app
        .state::<SnmpState>()
        .set_timeout(Duration::from_millis(100));
    setup
        .host
        .line
        .lose_questions_about(oids::DOT1Q_VLAN_STATIC_TABLE);
    let outcome = setup.collect(json!([])).await;
    assert_eq!(
        outcome["collected"],
        json!(["facts", "interfaces", "mac_table", "arp"]),
        "{outcome}"
    );
    let failures = setup.failures().await;
    assert_eq!(failures.as_array().unwrap().len(), 1, "{failures}");
    assert_eq!(failures[0]["kind"], "vlans");
    let why = failures[0]["message"].as_str().unwrap();
    assert!(
        why.contains("does not answer when it is asked for this table")
            && why.contains("although it answers for others"),
        "{why}"
    );
    // The ports are there, and it is said what is not known of them.
    let missing = setup.missing("interfaces").await;
    assert!(
        missing
            .to_string()
            .contains("does not answer when it is asked"),
        "{missing}"
    );
}

#[tokio::test]
async fn an_agent_that_answers_for_its_clock_and_nothing_else_is_given_up_on() {
    let setup = known_by_snmp(&with_vlans()).await;
    let asked = |kinds: Json| {
        let setup = &setup;
        async move {
            let before = setup.host.line.asked();
            let outcome = setup.collect(kinds).await;
            (outcome, setup.host.line.asked() - before)
        }
    };
    setup
        .app
        .state::<SnmpState>()
        .set_timeout(Duration::from_millis(50));
    let device = inventory::get(&setup.app, &setup.id).unwrap();
    let mut agent = Agent::of(&setup.app, &device).unwrap();
    setup.host.line.lose_questions_about("1.3.6.1.2.1.17");
    for (time, gone) in [(1, false), (2, false), (3, true)] {
        let error = agent.table([oids::DOT1Q_PVID], 10).await.err().unwrap();
        assert_eq!(matches!(error, Trouble::Silent(_)), gone, "{time}: {error}");
    }
    // One that answers in between is not.
    agent.table([oids::IF_NAME], 10).await.unwrap();
    let error = agent.table([oids::DOT1Q_PVID], 10).await.err().unwrap();
    assert!(matches!(error, Trouble::Bad(_)), "{error}");
    drop(agent);

    // And one that is gone is not asked for each of ten kinds.
    setup.host.line.unplug(true);
    let (outcome, asked) = asked(json!([])).await;
    assert!(
        outcome["error"]
            .as_str()
            .unwrap()
            .contains("did not answer")
    );
    assert!(asked < 20, "asked {asked} times");
}

#[tokio::test]
async fn a_look_at_a_table_sees_what_an_agent_says_only_column_by_column() {
    let setup = known_by_snmp(&with_vlans()).await;
    let device = inventory::get(&setup.app, &setup.id).unwrap();
    let mut agent = Agent::of(&setup.app, &device).unwrap();
    let columns = [
        oids::DOT1Q_VLAN_STATIC_NAME,
        oids::DOT1Q_VLAN_STATIC_ROW_STATUS,
    ];
    let complete = |rows: Vec<ask::Row<2>>| {
        rows.iter()
            .filter(|row| row.cells.iter().all(Option::is_some))
            .count()
    };
    let tables = oids::DOT1Q_VLAN_STATIC_TABLE.parse::<nocturne_snmp::Oid>();
    let tables = tables.unwrap().parent().unwrap();
    setup.host.agent().stumble_over(tables, 4);
    assert_eq!(complete(agent.glance(columns).await.unwrap()), 2);
}

// ---------------------------------------------------------- renumbering

#[tokio::test]
async fn interfaces_numbered_afresh_after_a_restart_do_not_move_a_host() {
    let setup = known_by_snmp(&switch()).await;
    let before = setup.mac_table().await;

    // The switch restarts with a module more: every ifIndex has moved on by
    // one, and 10102 is now the port next to the camera's.
    let mut mib = switch();
    mib.without(oids::IF_TABLE)
        .without(oids::IF_X_TABLE)
        .without(oids::DOT1D_BASE_PORT_TABLE)
        .port(10101, "Te1/1/1", "TenGigabitEthernet1/1/1")
        .port(10102, "Gi1/0/1", "GigabitEthernet1/0/1")
        .port(10103, "Gi1/0/2", "GigabitEthernet1/0/2")
        .port(10104, "Gi1/0/3", "GigabitEthernet1/0/3")
        .bridge(&[(1, 10102), (2, 10103), (3, 10104)]);
    setup.host.show(&mib);
    assert_eq!(setup.mac_table().await, before);
}

#[tokio::test]
async fn what_was_read_across_a_restart_is_not_kept() {
    let mut mib = switch();
    let setup = known_by_snmp(&mib).await;
    // The uptime goes back between the first question and the last.
    setup.host.line.delay(Duration::from_millis(20));
    let restarting = async {
        tokio::time::sleep(Duration::from_millis(60)).await;
        mib.scalar(oids::SYS_UP_TIME, Value::TimeTicks(300));
        setup.host.show(&mib);
    };
    let (reason, ()) = tokio::join!(setup.refused(), restarting);
    assert!(
        reason.contains("restarted while it was being read"),
        "{reason}"
    );
    assert_eq!(setup.stored("mac_table").await, Json::Null);
}

#[test]
fn a_restart_is_told_from_a_counter_that_turned_over_and_from_a_fast_clock() {
    let took = Duration::from_secs(20);
    // Twenty seconds later, by the device's clock.
    assert!(!restarted(1_000_000, 1_002_000, took));
    // A clock that is stuck, and one that runs at ten times the speed.
    assert!(!restarted(1_000_000, 1_000_000, took));
    assert!(!restarted(1_000_000, 1_020_000, took));
    // 497 days, and on from nought.
    assert!(!restarted(u32::MAX - 500, 1_500, took));
    // Up for ten seconds, for a year and for a few seconds: then a restart.
    for before in [1_000, 3_153_600_000, 700] {
        assert!(restarted(before, 500, took), "{before}");
    }
}

// ------------------------------------------------------- one at a time

#[tokio::test]
async fn a_poll_gets_its_turn_in_the_middle_of_a_long_table() {
    let setup = known_by_snmp(&crowded(1_500)).await;
    setup.host.line.delay(Duration::from_millis(10));
    let reading = setup.mac_table();
    let polling = async {
        // Well into the table: some sixty requests at ten milliseconds each.
        tokio::time::sleep(Duration::from_millis(150)).await;
        let device = inventory::get(&setup.app, &setup.id).unwrap();
        let started = std::time::Instant::now();
        let mut agent = Agent::of(&setup.app, &device).unwrap();
        agent.get([oids::SYS_NAME]).await.unwrap();
        started.elapsed()
    };
    let started = std::time::Instant::now();
    let (table, (waited, polled_at)) = tokio::join!(reading, async {
        let waited = polling.await;
        (waited, started.elapsed())
    });
    let read = started.elapsed();
    assert_eq!(table.len(), 1_502);
    assert!(
        polled_at < read && waited < read / 2,
        "the poll waited {waited:?} for a table that took {read:?}"
    );
}

// ------------------------------------------------------------- hostile

#[tokio::test]
async fn an_interface_may_be_called_anything_and_stays_one_line_of_data() {
    let mut mib = switch();
    mib.without(oids::IF_X_TABLE)
        .cell(
            oids::IF_NAME,
            &[10101],
            "uplink\r\n'; DROP TABLE documents; --",
        )
        .cell(oids::IF_NAME, &[10102], "cam\u{202e}era <script>")
        .cell(oids::IF_NAME, &[10103], "x".repeat(20_000));
    let setup = known_by_snmp(&mib).await;
    let table = setup.mac_table().await;
    let of = |mac: &str| {
        table
            .iter()
            .find(|entry| entry.1 == mac)
            .map(|entry| entry.2.clone())
            .unwrap()
    };
    assert_eq!(of(CAMERA), "camera <script>");
    assert_eq!(of(PHONE).chars().count(), 255);
}

// -------------------------------------------------------- which way in

#[tokio::test]
async fn a_device_the_inventory_knows_nothing_about_is_known_by_its_agent() {
    let mut mib = switch();
    mib.scalar(
        oids::SYS_DESCR,
        "Cisco IOS Software, C2960X Software (C2960X-UNIVERSALK9-M), Version 15.2(4)E10",
    );
    let app = builder().build();
    let network = Network::of(&app);
    let host = network.host("10.0.0.2", &mib).await;
    let id = device(&app, "SW1", "10.0.0.2", json!({})).await;
    let outcome = collect_from(&app, &id, json!(["mac_table"])).await;
    assert_eq!(outcome["collected"], json!(["mac_table"]), "{outcome}");
    let state = app.rpc("devices.get", json!({"id": id})).await.unwrap()["state"].clone();
    assert_eq!(state["detected_profile"], "cisco_ios");
    // From here on it is not asked again who it is.
    let asked = host.line.asked();
    collect_from(&app, &id, json!(["mac_table"])).await;
    let first = asked;
    let second = host.line.asked() - asked;
    assert_eq!(second, first - 1);
}

#[tokio::test]
async fn a_device_nobody_can_ask_says_so() {
    let setup = known_by_snmp(&switch()).await;
    // A kind no agent has a standard table for.
    let outcome = setup.collect(json!(["qos"])).await;
    assert_eq!(outcome["error"], Json::Null);
    assert_eq!(outcome["problems"][0]["code"], "unsupported");
    // An address with nobody at it.
    let id = device(&setup.app, "SW2", "10.0.0.3", json!({"profile": "generic"})).await;
    let outcome = collect_from(&setup.app, &id, json!(["mac_table"])).await;
    assert!(outcome["error"].as_str().is_some(), "{outcome}");
    // And one whose credential has no community.
    let credential = setup
        .app
        .rpc(
            "credentials.create",
            json!({"name": "ssh only", "username": "admin", "password": "pw"}),
        )
        .await
        .unwrap();
    let _host = setup.network.host("10.0.0.4", &switch()).await;
    let id = device(
        &setup.app,
        "SW3",
        "10.0.0.4",
        json!({"profile": "generic", "monitor": {"snmp": true, "snmp_credential_id": credential["id"]}}),
    )
    .await;
    let outcome = collect_from(&setup.app, &id, json!(["mac_table"])).await;
    let error = outcome["error"].as_str().unwrap();
    assert!(error.contains("SNMP"), "{error}");
    let failures = setup
        .app
        .rpc("collect.failures", json!({"id": id}))
        .await
        .unwrap();
    assert_eq!(failures[0]["message"], error);
}
