//! Where to start: the networks `discovery.suggest` offers, on a machine whose
//! interfaces the test decides. (`live` asks for the ones this machine has.)

use serde_json::json;

use super::support;

#[tokio::test]
async fn a_machines_networks_are_offered_smallest_first_and_what_is_no_sweep_is_not() {
    let (lab, probes) = support::lab(&[]).await;
    probes
        .interface("lo", "127.0.0.1/8", true)
        .interface("eth0", "10.20.0.5/16", true)
        // What any machine with IPv6 has on every link…
        .interface("eth0", "fe80::21a:4aff:fe16:1/64", true)
        .interface("eth0", "2001:db8:7::5/64", true)
        .interface("eth1", "192.168.1.7/24", true)
        // …the same network once more, over Wi-Fi…
        .interface("wlan0", "192.168.1.8/24", true)
        // …what a VPN hands out…
        .interface("wg0", "100.64.3.9/32", true)
        .interface("wg0", "fd00:7::9/128", true)
        .interface("eth2", "198.51.100.10/29", true)
        // …and a port with nothing plugged in.
        .interface("eth3", "172.16.0.2/24", false)
        .gateway("192.168.1.1", "eth1")
        .gateway("", "ppp0");

    let suggestions = lab.app.rpc("discovery.suggest", json!({})).await.unwrap();
    assert_eq!(
        suggestions["networks"],
        json!([
            {
                "cidr": "198.51.100.8/29", "interface": "eth2", "hosts": 6,
                "address": "198.51.100.10", "too_large": false, "needs_allow_public": true
            },
            {
                "cidr": "192.168.1.0/24", "interface": "eth1", "hosts": 254,
                "address": "192.168.1.7", "too_large": false, "needs_allow_public": false
            },
            // Too large to sweep whole, and still worth naming: whoever works
            // here knows which part of it to type.
            {
                "cidr": "10.20.0.0/16", "interface": "eth0", "hosts": 65_534,
                "address": "10.20.0.5", "too_large": true, "needs_allow_public": false
            },
        ])
    );
    assert_eq!(
        suggestions["gateways"],
        json!([{"address": "192.168.1.1", "interface": "eth1", "destination": "0.0.0.0/0"}]),
        "a route without a next hop has no gateway to name"
    );
}

#[tokio::test]
async fn whether_a_network_is_too_large_is_the_settings_to_say() {
    let (lab, probes) = support::lab(&[]).await;
    probes.interface("eth0", "192.168.0.7/23", true);
    let too_large = |max_hosts: u32| {
        let app = lab.app.clone();
        async move {
            app.rpc(
                "settings.set",
                json!({"section": "discovery", "value": {"max_hosts": max_hosts}}),
            )
            .await
            .unwrap();
            let answer = app.rpc("discovery.suggest", json!({})).await.unwrap();
            assert_eq!(answer["max_hosts"], max_hosts);
            answer["networks"][0]["too_large"].as_bool().unwrap()
        }
    };
    assert!(!too_large(510).await, "exactly what one scan may cover");
    assert!(too_large(509).await);
}
