//! What a device is, and the parts of it. Synthetic, in the layouts that
//! published recordings of agents show.

use pretty_assertions::assert_eq;

use super::*;

impl Setup {
    async fn facts(&self) -> Json {
        let outcome = self.collect(json!(["facts"])).await;
        assert_eq!(outcome["collected"], json!(["facts"]), "{outcome}");
        self.stored("facts").await["rows"][0].clone()
    }
}

/// A switch with a serial number, a power supply that has one, and a fan and
/// a port that have none.
fn with_parts() -> Mib {
    let mut mib = switch();
    mib.scalar(oids::SYS_LOCATION, "Lager 2\r\n")
        .part(1, 3, 0, ["Chassis", "SW-24P", "SN0001"])
        .cell(oids::ENT_PHYSICAL_MFG_NAME, &[1], "Synthetic Networks")
        .cell(oids::ENT_PHYSICAL_SOFTWARE_REV, &[1], "4.1.2")
        .part(2, 6, 1, ["PSU 1", "PSU-400", "PS0001"])
        .cell(oids::ENT_PHYSICAL_DESCR, &[2], "400 W supply")
        .part(3, 7, 1, ["Fan 1", "", ""])
        .part(4, 10, 1, ["Port 1", "", ""]);
    mib
}

#[tokio::test]
async fn a_device_says_what_it_is_and_the_inventory_shows_it() {
    let setup = known_by_snmp(&with_parts()).await;
    assert_eq!(
        setup.facts().await,
        json!({
            "hostname": "SW1", "vendor": "Synthetic Networks", "model": "SW-24P",
            "os": "", "os_version": "4.1.2", "serial": "SN0001", "uptime_s": 86_400,
            "extra": {
                "description": "Synthetic managed switch, not a real product",
                "location": "Lager 2",
                "object_id": "1.3.6.1.4.1.99999.1",
            },
        })
    );
    assert_eq!(setup.missing("facts").await, Json::Null);
    let device = setup
        .app
        .rpc("devices.get", json!({"id": setup.id}))
        .await
        .unwrap();
    assert_eq!(device["state"]["facts"]["serial"], "SN0001");

    // What its type says holds for every device of the type.
    let typed = with_profile(&with_parts(), "cisco_ios").await.facts().await;
    assert_eq!(typed["vendor"], "Cisco");
}

#[tokio::test]
async fn the_inventory_is_what_has_a_number_of_its_own() {
    let setup = known_by_snmp(&with_parts()).await;
    let outcome = setup.collect(json!(["inventory"])).await;
    assert_eq!(outcome["collected"], json!(["inventory"]), "{outcome}");
    assert_eq!(
        setup.stored("inventory").await["rows"],
        json!([
            {"name": "Chassis", "description": "", "part_id": "SW-24P", "serial": "SN0001"},
            {"name": "PSU 1", "description": "400 W supply", "part_id": "PSU-400",
             "serial": "PS0001"},
        ])
    );

    // A list of parts none of which has a number is no inventory, and is not
    // said to be an empty one.
    let mut nameless = switch();
    nameless.part(1, 3, 0, ["Chassis", "N/A", ""]);
    setup.host.show(&nameless);
    let outcome = setup.collect(json!(["inventory"])).await;
    assert_eq!(outcome["collected"], json!([]));
    assert_eq!(outcome["problems"][0]["code"], "unsupported");
    let why = outcome["problems"][0]["message"].as_str().unwrap();
    assert!(why.contains("lists 1 parts"), "{why}");
    assert_eq!(
        setup.stored("inventory").await["rows"]
            .as_array()
            .unwrap()
            .len(),
        2,
        "what was read before stays"
    );
}

#[tokio::test]
async fn a_stack_is_its_first_switch_and_lists_every_one() {
    let mut mib = switch();
    mib.part(1, 11, 0, ["Stack", "", ""])
        .part(1000, 3, 1, ["Switch 1", "SW-48P", "SN0001"])
        .part(1100, 9, 1000, ["Uplinks", "SFP-4", "SN0009"])
        .part(2000, 3, 1, ["Switch 2", "SW-24P", "SN0002"])
        // Room for a third.
        .part(3000, 3, 1, ["", "", ""]);
    let facts = known_by_snmp(&mib).await.facts().await;
    assert_eq!(
        (&facts["model"], &facts["serial"]),
        (&json!("SW-48P"), &json!("SN0001"))
    );
    assert_eq!(facts["extra"]["stack_models"], "SW-48P, SW-24P");
    assert_eq!(facts["extra"]["stack_serials"], "SN0001, SN0002");
}

#[tokio::test]
async fn a_device_that_does_not_say_its_model_has_none_and_a_lost_answer_does_not_take_it_away() {
    let plain = known_by_snmp(&switch()).await;
    let facts = plain.facts().await;
    assert_eq!(
        (&facts["hostname"], &facts["model"], &facts["serial"]),
        (&json!("SW1"), &json!(""), &json!(""))
    );
    assert!(
        plain.missing("facts").await[0]
            .as_str()
            .unwrap()
            .contains("does not serve ENTITY-MIB")
    );

    // An agent that stops in the middle of its parts is a failed read: the
    // serial number that was known is not replaced by none.
    let setup = known_by_snmp(&with_parts()).await;
    let before = setup.facts().await;
    let (line, asked) = (&setup.host.line, setup.host.line.asked());
    setup.facts().await;
    // The last two requests were for the parts, and whether it restarted.
    line.cut_after(line.asked() - asked - 2);
    let outcome = setup.collect(json!(["facts"])).await;
    assert_eq!(outcome["collected"], json!([]), "{outcome}");
    assert_eq!(setup.stored("facts").await["rows"][0], before);
    assert_eq!(setup.failures().await[0]["kind"], "facts");
}

#[tokio::test]
async fn what_the_agent_was_bought_with_is_not_what_the_device_is() {
    // An agent kit's own row, which a maker has not put anything into.
    let mut mib = switch();
    mib.part(1, 3, 0, ["ISS", "", ""])
        .cell(oids::ENT_PHYSICAL_MFG_NAME, &[1], "Synthetic Agents Ltd")
        .cell(oids::ENT_PHYSICAL_SOFTWARE_REV, &[1], "6.2.0");
    let setup = known_by_snmp(&mib).await;
    let facts = setup.facts().await;
    assert_eq!(
        (&facts["vendor"], &facts["os_version"]),
        (&json!(""), &json!(""))
    );
    let missing = setup.missing("facts").await[0].to_string();
    assert!(missing.contains("says of none"), "{missing}");
}

#[tokio::test]
async fn the_address_of_a_box_is_not_its_serial_number() {
    // The kit in a dozen makers' switches has one row, with the text
    // `System MAC: …` where a serial number belongs.
    let mut mib = switch();
    mib.part(1, 3, 0, ["hall-3", "", "System MAC: 00-1B-21-aa-bb-cc"])
        .cell(oids::ENT_PHYSICAL_SOFTWARE_REV, &[1], "1.6");
    let setup = known_by_snmp(&mib).await;
    let facts = setup.facts().await;
    assert_eq!(facts["serial"], "");
    assert_eq!(facts["extra"]["base_mac"], "00:1b:21:aa:bb:cc");
    assert_eq!(facts["os_version"], "1.6", "it is this box's own row still");
    // There is no number on it that anybody could look a warranty up by.
    let outcome = setup.collect(json!(["inventory"])).await;
    assert_eq!(outcome["problems"][0]["code"], "unsupported", "{outcome}");

    // A serial number that only looks a little like it is one.
    for serial in ["MAC-00451", "001b21aabbcc", "MAC: 12"] {
        mib.part(1, 3, 0, ["hall-3", "", serial]);
        setup.host.show(&mib);
        assert_eq!(setup.facts().await["serial"], serial);
    }
}

#[tokio::test]
async fn a_view_without_interfaces_is_enough_to_say_what_the_device_is() {
    let mut mib = with_parts();
    mib.without("1.3.6.1.2.1.2").without("1.3.6.1.2.1.31");
    let setup = known_by_snmp(&mib).await;
    let outcome = setup.collect(json!(["facts", "mac_table"])).await;
    assert_eq!(outcome["collected"], json!(["facts"]), "{outcome}");
    assert_eq!(outcome["problems"][0]["kind"], "mac_table");
    assert!(
        outcome["problems"][0]["message"]
            .as_str()
            .unwrap()
            .contains("lists no interfaces")
    );
}
