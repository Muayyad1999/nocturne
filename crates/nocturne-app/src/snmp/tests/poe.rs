//! Which port gives power, how much, and out of what.
//!
//! The rows are written by hand (synthetic), in the layouts that published
//! recordings of the makers' switches show, and for the switch kit's, of
//! which there is no recording, in the one its MIB describes.

use pretty_assertions::assert_eq;

use super::*;

/// `cpeExtPsePortEntry` and `cpeExtMainPseUsedPower`.
const CISCO: &str = "1.3.6.1.4.1.9.9.402.1.2.1";
const CISCO_USED: &str = "1.3.6.1.4.1.9.9.402.1.3.1.4";
/// `vtssPoeStatusInterfaceEntry` and `vtssPoeConfigSwitchParamMaxPower`,
/// under the number of the kit.
const KIT: &str = "1.3.6.1.4.1.6603.1.43.1.3.1.1";
const KIT_MAX: &str = "1.3.6.1.4.1.6603.1.43.1.2.2.1.1.2";
const TP_LINK: &str = "1.3.6.1.4.1.11863.6.56.1.1";
const MIKROTIK: &str = "1.3.6.1.4.1.14988.1.1.15.1.1";
const HUAWEI: &str = "1.3.6.1.4.1.2011.5.25.195";
const FOUNDRY: &str = "1.3.6.1.4.1.1991.1.1.2.14";
const MARVELL: &str = "1.3.6.1.4.1.89.108.1.1";

/// The switch of the other tests, whose three ports can give power: a camera
/// on the first takes some, the second is waiting, the third is switched off.
fn powered() -> Mib {
    let mut mib = switch();
    mib.powers(1, 1, true, 3)
        .powers(1, 2, true, 2)
        .powers(1, 3, false, 1)
        .cell(oids::PETH_PSE_PORT_POWER_CLASSIFICATIONS, &[1, 1], 4)
        .supply(1, 370, 9);
    mib
}

/// A row in short: what is not known is a question mark, and what is not
/// said is left out.
fn short(row: &Json) -> String {
    let mut said = vec![
        match (row["enabled"].as_bool(), row["delivering"].as_bool()) {
            (Some(false), Some(false)) => "off".to_string(),
            (Some(true), Some(false)) => "waits".to_string(),
            (Some(true), Some(true)) => "gives".to_string(),
            (enabled, delivering) => format!("{enabled:?}/{delivering:?}"),
        },
    ];
    let watts = |key: &str| match row[key].as_f64() {
        Some(watts) => format!("{watts} W"),
        None => "?".to_string(),
    };
    said.push(format!("draws {}", watts("drawn_w")));
    if !row["allotted_w"].is_null() {
        said.push(format!("has {}", watts("allotted_w")));
    }
    if let Some(class) = row["class"].as_u64() {
        said.push(format!("class {class}"));
    }
    for key in ["group", "fault"] {
        if let Some(text) = row[key].as_str().filter(|text| !text.is_empty()) {
            said.push(format!("{key} {text}"));
        }
    }
    format!(
        "{}: {}",
        row["interface"].as_str().unwrap(),
        said.join(", ")
    )
}

impl Setup {
    /// Read the ports that give power and tell them in short.
    async fn power(&self) -> Vec<String> {
        let outcome = self.collect(json!(["poe"])).await;
        assert_eq!(outcome["collected"], json!(["poe"]), "{outcome}");
        let stored = self.stored("poe").await;
        assert_eq!(stored["source"], "snmp");
        stored["rows"]
            .as_array()
            .expect("rows")
            .iter()
            .map(short)
            .collect()
    }

    /// The row of the standard table each port was read from.
    async fn standard_rows(&self) -> Vec<(String, Json)> {
        let stored = self.stored("poe").await;
        let rows = stored["rows"].as_array().unwrap();
        rows.iter()
            .map(|row| {
                let port = row["interface"].as_str().unwrap().to_string();
                (port, row.get("row").cloned().unwrap_or(Json::Null))
            })
            .collect()
    }

    async fn no_power(&self) -> (String, String) {
        let outcome = self.collect(json!(["poe"])).await;
        assert_eq!(outcome["collected"], json!([]), "{outcome}");
        let problem = &outcome["problems"][0];
        (
            problem["code"].as_str().unwrap().to_string(),
            problem["message"].as_str().unwrap().to_string(),
        )
    }

    async fn budget(&self) -> Json {
        let outcome = self.collect(json!(["poe_budget"])).await;
        assert_eq!(outcome["collected"], json!(["poe_budget"]), "{outcome}");
        self.stored("poe_budget").await["rows"].clone()
    }
}

#[tokio::test]
async fn a_port_says_whether_it_gives_power_and_watts_nobody_measures_are_unknown() {
    let setup = known_by_snmp(&powered()).await;
    assert_eq!(
        setup.power().await,
        [
            "Gi1/0/1: gives, draws ?, class 3, group 1",
            "Gi1/0/2: waits, draws ?, group 1",
            "Gi1/0/3: off, draws ?, group 1",
        ],
        "the standard table has no watts, and a class only for what is powered"
    );
    assert_eq!(setup.stored("poe").await.get("missing"), None);
    // The supply measures although its ports do not. What it has set aside
    // is in no standard object.
    assert_eq!(
        setup.budget().await,
        json!([{"group": "1", "capacity_w": 370.0, "allotted_w": null, "drawn_w": 9.0, "state": "on"}])
    );
}

#[tokio::test]
async fn ciscos_own_table_has_the_watts_of_a_port_and_why_one_is_refused() {
    let mut mib = powered();
    mib.powers(1, 2, true, 4);
    // Physical entity 1010 is the first port. The second has none, which the
    // names make up for.
    for (port, bits, allotted, drawn, entity) in [
        (1, 0x20_u8, 15_400, 6_952, 1010),
        (2, 0x80, 0, 0, 0),
        (3, 0x00, 0, 0, 1012),
    ] {
        let at = &[1, port];
        mib.cell(&format!("{CISCO}.5"), at, Value::OctetString(vec![bits]))
            .cell(&format!("{CISCO}.7"), at, Value::Gauge32(allotted))
            .cell(&format!("{CISCO}.9"), at, Value::Gauge32(drawn))
            .cell(&format!("{CISCO}.11"), at, entity);
    }
    for (entity, interface) in [(1010, 10101_u32), (1012, 10103)] {
        mib.cell(
            oids::ENT_ALIAS_MAPPING_IDENTIFIER,
            &[entity, 0],
            Value::Oid(format!("{}.{interface}", oids::IF_INDEX).parse().unwrap()),
        );
    }
    mib.cell(CISCO_USED, &[1], Value::Gauge32(15_400));
    // Both for the type somebody has set and for one nobody has.
    for (profile, port) in [("cisco_ios", "GigabitEthernet1/0/"), ("generic", "Gi1/0/")] {
        let setup = with_profile(&mib, profile).await;
        assert_eq!(
            setup.power().await,
            [
                format!("{port}1: gives, draws 6.952 W, has 15.4 W, class 3, group 1"),
                format!("{port}2: waits, draws 0 W, has 0 W, group 1, fault budget"),
                format!("{port}3: off, draws 0 W, has 0 W, group 1"),
            ],
            "{profile}"
        );
        assert_eq!(
            setup.standard_rows().await[1].1,
            json!({"group": 1, "port": 2})
        );
        assert_eq!(
            setup.budget().await,
            json!([{"group": "1", "capacity_w": 370.0, "allotted_w": 15.4, "drawn_w": 9.0, "state": "on"}]),
            "{profile}: what it can give, what is set aside, what is drawn"
        );
    }
}

/// A switch of the kit as the recorded ones number themselves: the 10G ports
/// come first in the bridge, and interfaces count from 1000001.
fn kit_switch() -> Mib {
    let mut mib = Mib::named("KIT", "Synthetic switch of the Vitesse kit");
    for (port, name) in [
        (1, "10GigabitEthernet 1/1"),
        (2, "10GigabitEthernet 1/2"),
        (3, "GigabitEthernet 1/1"),
        (4, "GigabitEthernet 1/2"),
        (5, "GigabitEthernet 1/3"),
        (6, "GigabitEthernet 1/4"),
    ] {
        mib.port(1_000_000 + port, name, name);
    }
    mib.bridge(
        &(1..=6)
            .map(|port| (port, 1_000_000 + port))
            .collect::<Vec<_>>(),
    );
    // mode, class, deciwatts
    for (port, state, class, drawn) in [
        (1, 0, -1, 0),
        (2, 0, -1, 0),
        (3, 3, 3, 64),
        (4, 1, -1, 0),
        (5, 7, -1, 0),
        (6, 2, -1, 0),
    ] {
        let at = &[1_000_000 + port];
        mib.cell(&format!("{KIT}.2"), at, class)
            .cell(&format!("{KIT}.3"), at, state)
            .cell(&format!("{KIT}.4"), at, drawn);
    }
    mib.cell(KIT_MAX, &[1], 120);
    mib
}

#[tokio::test]
async fn a_port_refused_for_want_of_power_is_told_from_one_that_somebody_switched_off() {
    let mut mib = kit_switch();
    let own = [
        "GigabitEthernet 1/1: gives, draws 6.4 W, class 3",
        "GigabitEthernet 1/2: waits, draws 0 W, fault budget",
        "GigabitEthernet 1/3: off, draws 0 W",
        "GigabitEthernet 1/4: waits, draws 0 W",
    ];
    let setup = known_by_snmp(&mib).await;
    assert_eq!(
        setup.power().await,
        own,
        "and the ports that can give none are not among them"
    );
    assert_eq!(
        setup.budget().await,
        json!([{"group": "1", "capacity_w": 120.0, "allotted_w": null, "drawn_w": null, "state": ""}])
    );

    // The standard table beside it numbers four ports from one. Whether 1 is
    // GigabitEthernet 1/1 or the bridge's first port, a 10G one, nothing
    // says, and nothing needs to: they are the same ports once more.
    for port in 1..=4 {
        mib.powers(1, port, true, 3);
    }
    setup.host.show(&mib);
    assert_eq!(setup.power().await, own);
    assert_eq!(setup.stored("poe").await.get("missing"), None);
    // Which of them is which would have to be known to write to one.
    for (port, row) in setup.standard_rows().await {
        assert_eq!(row, Json::Null, "{port}");
    }

    // The same rows where another seller of the kit has them.
    let moved: Vec<_> = mib
        .objects()
        .into_iter()
        .map(|(oid, value)| {
            let oid = oid.to_string();
            let oid = match oid.strip_prefix("1.3.6.1.4.1.6603.1.") {
                Some(rest) => format!("1.3.6.1.4.1.52642.9.{rest}"),
                None => oid,
            };
            (oid, value)
        })
        .collect();
    let mut elsewhere = Mib::default();
    for (oid, value) in moved {
        elsewhere.scalar(&oid, value);
    }
    setup.host.show(&elsewhere);
    assert_eq!(setup.power().await, own);
}

#[tokio::test]
async fn a_number_that_could_be_two_ports_is_neither() {
    // The standard table alone, on a switch whose names and bridge ports say
    // two different things: somebody will switch this port off and on again.
    let mut mib = kit_switch();
    mib.without("1.3.6.1.4.1.6603");
    for port in 1..=4 {
        mib.powers(1, port, true, 3);
    }
    let setup = known_by_snmp(&mib).await;
    let (code, message) = setup.no_power().await;
    assert_eq!(code, "failed");
    assert!(message.contains("4 ports"), "{message}");
    assert_eq!(setup.failures().await[0]["kind"], "poe");

    // Names that say nothing, and no bridge to ask: 1 to 3 may be the first
    // three interfaces, or the three ports after the one for management.
    let mut nameless = Mib::named("SW2", "Synthetic switch without a bridge table");
    nameless
        .port(1, "mgmt", "mgmt")
        .port(2, "north", "north")
        .port(3, "south", "south")
        .port(4, "gate", "gate");
    for port in 1..=3 {
        nameless.powers(1, port, true, 3);
    }
    setup.host.show(&nameless);
    assert_eq!(setup.no_power().await.0, "failed");
    // Where each of the interfaces has its row there is nothing to choose.
    nameless.powers(1, 4, true, 2);
    setup.host.show(&nameless);
    let power = setup.power().await;
    assert_eq!(power.len(), 4);
    assert_eq!(power[3], "gate: waits, draws ?, group 1");
}

#[tokio::test]
async fn in_a_stack_the_group_is_the_switch_the_port_is_in() {
    let mut mib = Mib::named("STACK", "Synthetic stack of two");
    for member in 1..=2 {
        for port in 1..=2 {
            let name = format!("Gi{member}/0/{port}");
            mib.port(10_000 * member + port, &name, &name);
            mib.powers(member, port, true, if member == port { 3 } else { 2 });
        }
        mib.supply(member, 740, 9 * member);
    }
    let setup = known_by_snmp(&mib).await;
    assert_eq!(
        setup.power().await,
        [
            "Gi1/0/1: gives, draws ?, class 0, group 1",
            "Gi1/0/2: waits, draws ?, group 1",
            "Gi2/0/1: waits, draws ?, group 2",
            "Gi2/0/2: gives, draws ?, class 0, group 2",
        ]
    );
    assert_eq!(
        setup.standard_rows().await[2],
        ("Gi2/0/1".to_string(), json!({"group": 2, "port": 1}))
    );
    let budgets = setup.budget().await;
    let of = |row: &Json| {
        (
            row["group"].as_str().unwrap().to_string(),
            row["drawn_w"].as_f64().unwrap(),
        )
    };
    assert_eq!(
        budgets
            .as_array()
            .unwrap()
            .iter()
            .map(of)
            .collect::<Vec<_>>(),
        [("1".to_string(), 9.0), ("2".to_string(), 18.0)]
    );

    // The second switch has left the stack, and its rows have stayed.
    let mut torn = Mib::named("STACK", "Synthetic stack of one");
    torn.port(10_001, "Gi1/0/1", "Gi1/0/1")
        .port(10_002, "Gi1/0/2", "Gi1/0/2")
        .powers(2, 1, true, 3)
        .powers(2, 2, true, 3);
    setup.host.show(&torn);
    assert_eq!(
        setup.no_power().await.0,
        "failed",
        "port 1 of switch 2 is not port 1 of switch 1"
    );
}

#[tokio::test]
async fn a_table_numbered_by_the_port_alone_is_tied_to_the_names_on_the_front() {
    // JetStream: ifIndexes from 49153, PoE rows from 1, tenths of a watt.
    let mut mib = Mib::named("TPL", "Synthetic JetStream switch");
    for port in 1..=4_u32 {
        let name = format!("gigabitEthernet 1/0/{port} : copper");
        mib.port(49_152 + port, &name, &name);
    }
    for (port, enabled, status, drawn, class) in
        [(1, 1, 2, 44, 0), (2, 1, 4, 0, 7), (3, 0, 0, 0, 7)]
    {
        let at = &[port];
        mib.cell(&format!("{TP_LINK}.2.1.1.2"), at, enabled)
            .cell(&format!("{TP_LINK}.2.1.1.7"), at, drawn)
            .cell(&format!("{TP_LINK}.2.1.1.10"), at, class)
            .cell(&format!("{TP_LINK}.2.1.1.11"), at, status);
    }
    mib.scalar(&format!("{TP_LINK}.1.1.0"), 1_160)
        .scalar(&format!("{TP_LINK}.1.3.0"), 44)
        // One supply in two tables is one supply.
        .supply(1, 116, 5);
    let setup = known_by_snmp(&mib).await;
    assert_eq!(
        setup.power().await,
        [
            "gigabitEthernet 1/0/1 : copper: gives, draws 4.4 W, class 0",
            "gigabitEthernet 1/0/2 : copper: waits, draws 0 W, fault short_circuit",
            "gigabitEthernet 1/0/3 : copper: off, draws 0 W",
        ]
    );
    assert_eq!(
        setup.standard_rows().await[0].1,
        Json::Null,
        "the maker's table alone has a row for it"
    );
    assert_eq!(
        setup.budget().await,
        json!([{"group": "1", "capacity_w": 116.0, "allotted_w": null, "drawn_w": 4.4, "state": "on"}])
    );
}

#[tokio::test]
async fn a_makers_table_without_groups_beside_the_standard_one_is_the_same_ports_once_more() {
    // JetStream's own table numbers the ports 1 to 3, the standard one 1.1 to
    // 1.3. The maker's has the watts, and the standard one the row that is
    // written to when the port is switched off and on again.
    let mut mib = Mib::named("TPL", "Synthetic JetStream switch with both tables");
    for port in 1..=3_u32 {
        let name = format!("gigabitEthernet 1/0/{port} : copper");
        mib.port(49_152 + port, &name, &name)
            .powers(1, port, true, 3);
        mib.cell(&format!("{TP_LINK}.2.1.1.7"), &[port], 40 + port as i32);
    }
    let setup = known_by_snmp(&mib).await;
    assert_eq!(
        setup.power().await,
        [
            "gigabitEthernet 1/0/1 : copper: gives, draws 4.1 W, class 0, group 1",
            "gigabitEthernet 1/0/2 : copper: gives, draws 4.2 W, class 0, group 1",
            "gigabitEthernet 1/0/3 : copper: gives, draws 4.3 W, class 0, group 1",
        ]
    );
    assert_eq!(
        setup.standard_rows().await[2].1,
        json!({"group": 1, "port": 3})
    );
    assert_eq!(setup.stored("poe").await.get("missing"), None);
}

#[tokio::test]
async fn names_that_leave_a_choice_do_not_let_a_third_port_be_switched_off() {
    // Two fast ports and two slow ones, both called 1 and 2 on the front, and
    // the bridge counts the fast ones first. The slow ones give the power.
    let mut mib = Mib::named("SW3", "Synthetic switch with two kinds of port");
    for (index, name) in [
        (1, "10GigabitEthernet 1/1"),
        (2, "10GigabitEthernet 1/2"),
        (3, "GigabitEthernet 1/1"),
        (4, "GigabitEthernet 1/2"),
        (5, "GigabitEthernet 1/3"),
    ] {
        mib.port(index, name, name);
    }
    mib.bridge(&[(1, 5), (2, 4), (3, 3), (4, 1), (5, 2)])
        .powers(1, 1, true, 3)
        .powers(1, 2, true, 2);
    let setup = known_by_snmp(&mib).await;
    let (code, _) = setup.no_power().await;
    assert_eq!(code, "failed", "port 1 is neither of the two called 1");

    // Where the bridge's port 1 is one of them, the names bear it out.
    mib.without(oids::DOT1D_BASE_PORT_TABLE)
        .bridge(&[(1, 3), (2, 4), (3, 5), (4, 1), (5, 2)]);
    setup.host.show(&mib);
    let power = setup.power().await;
    assert_eq!(
        power[0],
        "GigabitEthernet 1/1: gives, draws ?, class 0, group 1"
    );
}

#[tokio::test]
async fn the_makers_tables_that_go_by_ifindex_are_read_in_their_own_words() {
    // MikroTik has 91 where 9.1 W flow, and a word for all that can be wrong.
    let mut mikrotik = Mib::named("RB", "RouterOS RB5009UPr+S+");
    for (port, state, power) in [(1, 3, 91), (2, 5, 0), (3, 4, 0), (4, 1, 0), (5, 11, 0)] {
        let name = format!("ether{port}");
        mikrotik
            .port(port, &name, &name)
            .cell(&format!("{MIKROTIK}.3"), &[port], state)
            .cell(&format!("{MIKROTIK}.6"), &[port], power);
    }
    let told = [
        "ether1: gives, draws 9.1 W",
        "ether2: waits, draws 0 W, fault short_circuit",
        "ether3: waits, draws 0 W, fault overload",
        "ether4: off, draws 0 W",
        "ether5: None/None, draws 0 W",
    ];
    let setup = with_profile(&mikrotik, "mikrotik_routeros").await;
    assert_eq!(setup.power().await, told);
    // SwOS shares the table and not the operating system.
    let setup = known_by_snmp(&mikrotik).await;
    assert_eq!(setup.power().await, told);

    // Huawei says it in letters, and what is set aside beside what is drawn.
    let mut huawei = Mib::named("S5720", "Synthetic S5720");
    for (port, enabled, on, class, drawn) in [
        (6, 1, "on", 4, 6_307),
        (7, 1, "off", 255, 0),
        (8, 2, "off", 255, 0),
    ] {
        let name = format!("GigabitEthernet0/0/{port}");
        let at = &[port];
        huawei
            .port(port, &name, &name)
            .cell(&format!("{HUAWEI}.3.1.3"), at, enabled)
            .cell(&format!("{HUAWEI}.3.1.6"), at, on)
            .cell(&format!("{HUAWEI}.3.1.8"), at, class)
            .cell(
                &format!("{HUAWEI}.3.1.9"),
                at,
                if on == "on" { 30_000 } else { 0 },
            )
            .cell(&format!("{HUAWEI}.3.1.10"), at, drawn);
    }
    huawei
        .cell(&format!("{HUAWEI}.2.1.2"), &[0], 369_600)
        .cell(&format!("{HUAWEI}.2.1.4"), &[0], 30_000)
        .cell(&format!("{HUAWEI}.2.1.5"), &[0], 6_307);
    let setup = known_by_snmp(&huawei).await;
    assert_eq!(
        setup.power().await,
        [
            "GigabitEthernet0/0/6: gives, draws 6.307 W, has 30 W, class 4",
            "GigabitEthernet0/0/7: waits, draws 0 W, has 0 W",
            "GigabitEthernet0/0/8: off, draws 0 W, has 0 W",
        ]
    );
    assert_eq!(
        setup.budget().await,
        json!([{"group": "0", "capacity_w": 369.6, "allotted_w": 30.0, "drawn_w": 6.307, "state": ""}])
    );

    // Foundry has a row for every port, and 1 for one that cannot.
    let mut foundry = Mib::named("ICX", "Synthetic FastIron");
    for (port, control, drawn) in [(1, 3, 17_600), (2, 2, 0), (3, 3, 0), (4, 1, 0)] {
        let name = format!("ethernet1/{port}");
        foundry
            .port(port, &name, &name)
            .cell(&format!("{FOUNDRY}.2.2.1.2"), &[port], control)
            .cell(&format!("{FOUNDRY}.2.2.1.4"), &[port], 4)
            .cell(&format!("{FOUNDRY}.2.2.1.6"), &[port], drawn);
    }
    let setup = known_by_snmp(&foundry).await;
    assert_eq!(
        setup.power().await,
        [
            "ethernet1/1: gives, draws 17.6 W, class 4",
            "ethernet1/2: off, draws 0 W",
            "ethernet1/3: Some(true)/None, draws 0 W",
        ]
    );
}

#[tokio::test]
async fn a_port_that_gives_power_and_draws_none_is_not_measured() {
    // Marvell's table numbers a port by its ifIndex, and this agent has the
    // table and nothing in it. What draws no current has its power cut.
    let mut mib = Mib::named("MES", "Synthetic switch on Marvell's software");
    for port in 1..=2_u32 {
        let name = format!("gi1/0/{port}");
        mib.port(48 + port, &name, &name)
            .powers(1, 48 + port, true, if port == 1 { 3 } else { 2 })
            .cell(&format!("{MARVELL}.5"), &[1, 48 + port], 0);
    }
    let setup = known_by_snmp(&mib).await;
    assert_eq!(
        setup.power().await,
        [
            "gi1/0/1: gives, draws ?, class 0, group 1",
            "gi1/0/2: waits, draws 0 W, group 1",
        ]
    );
    mib.cell(&format!("{MARVELL}.5"), &[1, 49], 3_900);
    setup.host.show(&mib);
    assert_eq!(
        setup.power().await[0],
        "gi1/0/1: gives, draws 3.9 W, class 0, group 1"
    );
}

#[tokio::test]
async fn a_switch_without_power_over_ethernet_says_so_and_nothing_has_failed() {
    let setup = known_by_snmp(&switch()).await;
    let outcome = setup.collect(json!(["poe", "poe_budget"])).await;
    assert_eq!(outcome["collected"], json!([]));
    let codes: Vec<&Json> = outcome["problems"]
        .as_array()
        .unwrap()
        .iter()
        .map(|problem| &problem["code"])
        .collect();
    assert_eq!(codes, ["unsupported", "unsupported"], "{outcome}");
    assert_eq!(setup.failures().await, json!([]));
}

#[tokio::test]
async fn a_list_of_powered_ports_cut_short_is_a_failure_and_the_last_whole_one_stays() {
    let mut mib = Mib::named("SW48", "Synthetic switch of 48 ports");
    for port in 1..=48_u32 {
        let name = format!("Gi1/0/{port}");
        mib.port(10_100 + port, &name, &name)
            .powers(1, port, true, 3);
    }
    let setup = known_by_snmp(&mib).await;
    assert_eq!(setup.power().await.len(), 48);
    let whole = setup.stored("poe").await;
    let took = setup.host.line.asked();

    // The agent falls silent in the middle of the same read.
    setup.host.line.cut_after(took / 2 + 1);
    let (code, _) = setup.no_power().await;
    assert_eq!(code, "failed");
    assert_eq!(setup.stored("poe").await, whole, "as old as it is");
    let failures = setup.failures().await;
    assert_eq!(failures[0]["kind"], "poe");
    assert_eq!(failures[0]["last_good_at"], whole["collected_at"]);
}

#[tokio::test]
async fn power_stays_with_its_port_when_a_restart_numbers_the_interfaces_afresh() {
    let setup = known_by_snmp(&powered()).await;
    let before = setup.power().await;
    let mut renumbered = Mib::named("SW1", "Synthetic managed switch, not a real product");
    renumbered
        .port(1, "Gi1/0/3", "GigabitEthernet1/0/3")
        .port(2, "Gi1/0/2", "GigabitEthernet1/0/2")
        .port(3, "Gi1/0/1", "GigabitEthernet1/0/1")
        .bridge(&[(1, 3), (2, 2), (3, 1)])
        .powers(1, 1, true, 3)
        .powers(1, 2, true, 2)
        .powers(1, 3, false, 1)
        .cell(oids::PETH_PSE_PORT_POWER_CLASSIFICATIONS, &[1, 1], 4);
    setup.host.show(&renumbered);
    let mut after = setup.power().await;
    after.sort();
    assert_eq!(after, before);
    assert!(
        setup
            .standard_rows()
            .await
            .contains(&("Gi1/0/1".to_string(), json!({"group": 1, "port": 1})))
    );
}

#[tokio::test]
async fn a_supply_that_gives_twenty_times_what_it_has_is_not_believed() {
    let mut mib = powered();
    // A published recording has 3800 W out of 190.
    mib.supply(1, 190, 3_800);
    let setup = known_by_snmp(&mib).await;
    assert_eq!(
        setup.budget().await,
        json!([{"group": "1", "capacity_w": 190.0, "allotted_w": null, "drawn_w": null, "state": "on"}])
    );
    let missing = setup.stored("poe_budget").await["missing"].to_string();
    assert!(missing.contains("3800 W"), "{missing}");

    // Nor is a supply of nothing: it is one the agent has no figure for.
    mib.supply(1, 0, 0)
        .cell(oids::PETH_MAIN_PSE_OPER_STATUS, &[1], 3);
    setup.host.show(&mib);
    assert_eq!(
        setup.budget().await,
        json!([{"group": "1", "capacity_w": null, "allotted_w": null, "drawn_w": 0.0, "state": "faulty"}])
    );
}
