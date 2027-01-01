//! Where a device sends what is not for itself. Synthetic, in the layouts
//! that published recordings of agents show.

use pretty_assertions::assert_eq;

use super::*;

impl Setup {
    /// Read the routes and tell them in short.
    async fn routes(&self) -> Vec<String> {
        let outcome = self.collect(json!(["routes"])).await;
        assert_eq!(outcome["collected"], json!(["routes"]), "{outcome}");
        let stored = self.stored("routes").await;
        assert_eq!(stored["source"], "snmp");
        let word = |row: &Json, key: &str| match row[key].as_str().unwrap() {
            "" => "-".to_string(),
            word => word.to_string(),
        };
        stored["rows"]
            .as_array()
            .unwrap()
            .iter()
            .map(|row| {
                assert_eq!(row["distance"], Json::Null, "no agent says it: {row}");
                ["prefix", "protocol", "next_hop", "interface"]
                    .map(|key| word(row, key))
                    .join(" ")
            })
            .collect()
    }

    /// Ask for the routes, which there are none of to be had, and give the
    /// code and the reason.
    async fn no_routes(&self) -> (String, String) {
        let outcome = self.collect(json!(["routes"])).await;
        assert_eq!(outcome["collected"], json!([]), "{outcome}");
        assert_eq!(self.stored("routes").await, Json::Null);
        let text = |key: &str| outcome["problems"][0][key].as_str().unwrap().to_string();
        (text("code"), text("message"))
    }
}

/// A switch that routes: two networks of its own, a default route, one it
/// was told of, and the dozen entries every device has for itself.
fn router() -> Mib {
    let mut mib = switch();
    mib.interface(30, "Vl30", "Vlan30", 53)
        .interface(40, "Vl40", "Vlan40", 53)
        .route("10.0.30.0/24", "0.0.0.0", 30, 3, 2)
        .route("10.0.40.0/24", "0.0.0.0", 40, 3, 2)
        // Looked up by its next hop, so it has no interface of its own.
        .route("0.0.0.0/0", "10.0.30.254", 0, 4, 3)
        .route("10.9.0.0/16", "10.0.40.2", 40, 4, 13)
        // By way of a router, as a cloud's machines have it.
        .route("169.254.169.254/32", "10.0.30.254", 30, 4, 3)
        .route("2001:db8:9::/48", "fe80::1", 40, 4, 14)
        .route("127.0.0.0/8", "127.0.0.1", 30, 3, 2)
        .route("224.0.0.0/4", "0.0.0.0", 30, 3, 2)
        .route("255.255.255.255/32", "127.0.0.1", 30, 3, 2)
        .route("fe80::/64", "::", 30, 3, 2)
        .route("ff00::/8", "::", 30, 3, 2);
    mib
}

#[tokio::test]
async fn the_routes_of_a_router_are_read_without_the_ones_every_device_has() {
    let setup = with_profile(&router(), "cisco_ios").await;
    assert_eq!(
        setup.routes().await,
        [
            "0.0.0.0/0 static 10.0.30.254 -",
            "10.0.30.0/24 connected - Vlan30",
            "10.0.40.0/24 connected - Vlan40",
            "10.9.0.0/16 ospf 10.0.40.2 Vlan40",
            "169.254.169.254/32 static 10.0.30.254 Vlan30",
            "2001:db8:9::/48 bgp fe80::1 Vlan40",
        ]
    );
    assert_eq!(setup.missing("routes").await, Json::Null);
}

#[tokio::test]
async fn what_an_agent_does_not_know_of_a_route_is_not_made_up() {
    let mut mib = switch();
    // net-snmp, which calls everything its kernel has `local`.
    mib.route("0.0.0.0/0", "10.0.0.1", 10101, 4, 2)
        // Huawei's, with the device's own address for a next hop.
        .route("10.0.0.0/24", "10.0.0.2", 10101, 3, 2)
        // A static route an agent has as local, by way of another device.
        .route("10.8.0.0/24", "10.0.0.9", 10101, 3, 3)
        // By way of an interface the agent does not list.
        .route("10.7.0.0/24", "10.0.0.7", 99, 4, 8);
    let setup = known_by_snmp(&mib).await;
    assert_eq!(
        setup.routes().await,
        [
            "0.0.0.0/0 - 10.0.0.1 Gi1/0/1",
            "10.0.0.0/24 connected - Gi1/0/1",
            "10.7.0.0/24 rip 10.0.0.7 -",
            "10.8.0.0/24 static 10.0.0.9 Gi1/0/1",
        ]
    );
    assert!(
        setup.missing("routes").await[0]
            .as_str()
            .unwrap()
            .contains("1 route is over an interface the agent does not list")
    );
}

#[tokio::test]
async fn a_route_somebody_configured_out_of_an_interface_is_not_a_network_the_device_is_on() {
    let mut mib = switch();
    mib.route("10.20.0.0/16", "0.0.0.0", 10101, 3, 3)
        .route("10.30.0.0/16", "0.0.0.0", 10102, 3, 13)
        // other(1), and on the device's own doorstep.
        .route("10.0.0.0/24", "0.0.0.0", 10103, 3, 1);
    let setup = known_by_snmp(&mib).await;
    assert_eq!(
        setup.routes().await,
        [
            "10.0.0.0/24 connected - Gi1/0/3",
            "10.20.0.0/16 static - Gi1/0/1",
            "10.30.0.0/16 ospf - Gi1/0/2",
        ]
    );
}

#[tokio::test]
async fn an_agent_without_the_newer_tables_is_asked_for_the_older_ones() {
    // ipCidrRouteTable: destination, mask, type of service, next hop.
    let mut middle = switch();
    for (index, out_of, kind, learned) in [
        ([0u32, 0, 0, 0, 0, 0, 0, 0, 0, 10, 0, 0, 1], 10101, 4, 3),
        ([10, 0, 0, 0, 255, 255, 255, 0, 0, 0, 0, 0, 0], 10101, 3, 2),
    ] {
        middle
            .cell(oids::IP_CIDR_ROUTE_IF_INDEX, &index, out_of)
            .cell(oids::IP_CIDR_ROUTE_TYPE, &index, kind)
            .cell(oids::IP_CIDR_ROUTE_PROTO, &index, learned);
    }
    let expected = [
        "0.0.0.0/0 static 10.0.0.1 Gi1/0/1",
        "10.0.0.0/24 connected - Gi1/0/1",
    ];
    let setup = known_by_snmp(&middle).await;
    assert_eq!(setup.routes().await, expected);

    // The newest has IPv6 and nothing else: that is not all there is.
    middle.route("2001:db8::/64", "::", 10101, 3, 2);
    setup.host.show(&middle);
    assert_eq!(setup.routes().await.len(), 3);

    // ipRouteTable, by destination alone. invalid(2) is one that was.
    let mut oldest = switch();
    for (to, mask, next_hop, kind, learned) in [
        ([0u32, 0, 0, 0], [0u8, 0, 0, 0], [10u8, 0, 0, 1], 4, 3),
        ([10, 0, 0, 0], [255, 255, 255, 0], [0, 0, 0, 0], 3, 2),
        ([10, 5, 0, 0], [255, 255, 255, 0], [10, 0, 0, 5], 2, 3),
    ] {
        oldest
            .cell(oids::IP_ROUTE_IF_INDEX, &to, 10101)
            .cell(oids::IP_ROUTE_NEXT_HOP, &to, Value::IpAddress(next_hop))
            .cell(oids::IP_ROUTE_TYPE, &to, kind)
            .cell(oids::IP_ROUTE_PROTO, &to, learned)
            .cell(oids::IP_ROUTE_MASK, &to, Value::IpAddress(mask));
    }
    setup.host.show(&oldest);
    assert_eq!(setup.routes().await, expected);
}

#[tokio::test]
async fn a_router_with_the_whole_internet_in_it_is_not_asked_for_it() {
    let mut mib = router();
    mib.scalar(oids::INET_CIDR_ROUTE_NUMBER, Value::Gauge32(950_000));
    let setup = known_by_snmp(&mib).await;
    let (code, why) = setup.no_routes().await;
    assert_eq!(code, "failed");
    assert!(why.contains("the device has 950000 routes"), "{why}");
    let failure = &setup.failures().await[0];
    assert_eq!(
        (&failure["kind"], &failure["source"]),
        (&json!("routes"), &json!("snmp"))
    );
}

#[tokio::test]
async fn no_routes_no_table_and_a_table_that_makes_no_sense_are_three_things() {
    let setup = known_by_snmp(&switch()).await;
    let (code, why) = setup.no_routes().await;
    assert_eq!(code, "unsupported");
    assert!(why.contains("IP-FORWARD-MIB"), "{why}");

    let mut counted = switch();
    counted.scalar(oids::INET_CIDR_ROUTE_NUMBER, Value::Gauge32(13));
    setup.host.show(&counted);
    let (code, why) = setup.no_routes().await;
    assert_eq!(code, "unsupported");
    assert!(why.contains("13 routes and lists none"), "{why}");

    let mut nonsense = switch();
    nonsense.cell(oids::INET_CIDR_ROUTE_IF_INDEX, &[1, 4, 10, 0], 1);
    setup.host.show(&nonsense);
    let (code, why) = setup.no_routes().await;
    assert_eq!(code, "failed");
    assert!(why.contains("1 routes"), "{why}");

    counted.scalar(oids::INET_CIDR_ROUTE_NUMBER, Value::Gauge32(0));
    setup.host.show(&counted);
    assert_eq!(setup.routes().await, [""; 0], "it has none, and says so");

    // One that cannot be read among ones that can is named.
    nonsense.route("10.0.0.0/24", "0.0.0.0", 10101, 3, 2);
    setup.host.show(&nonsense);
    assert_eq!(setup.routes().await.len(), 1);
    assert!(
        setup.missing("routes").await[0]
            .as_str()
            .unwrap()
            .contains("1 route is left out of 2,")
    );
}
