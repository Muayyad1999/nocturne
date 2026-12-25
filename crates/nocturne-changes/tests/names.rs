//! Names the way the device writes them. A person types `interface fa0/1` and
//! `interface vlan 99`; the device takes both, and writes `FastEthernet0/1`
//! and `Vlan99`. Planned as typed they were sections the device never shows:
//! every such change failed its check, and its way back was `default
//! interface fa0/1`, which empties the port, or `no interface vlan 99`, which
//! deletes the interface the switch is managed through.

mod common;

use common::simulator::*;
use common::*;
use serde_json::{Value, json};

/// Plan these lines on a device.
async fn typed(app: &nocturne_app::App, id: &str, lines: &[&str]) -> Value {
    planned(app, id, json!({"type": "lines", "lines": lines}), json!({})).await
}

/// Whether a line empties a port or deletes an interface.
fn takes_an_interface_away(line: &str) -> bool {
    line.starts_with("default interface ") || line.starts_with("no interface ")
}

/// The change two testers made: a description on a port, typed the way
/// everybody types it.
#[tokio::test]
async fn a_port_named_the_short_way_is_the_port_the_switch_has() {
    let devices = in_service(&[("AS1", "switch")]).await;
    let app = devices.app();
    devices.by_hand(
        "AS1",
        &[
            "vlan 10",
            "interface FastEthernet0/1",
            "description Staff PC1",
            "switchport mode access",
            "switchport access vlan 10",
            "spanning-tree portfast",
        ]
        .map(String::from),
    );
    let before = devices.running("AS1");
    let id = devices.id("AS1");
    let spelled_out = typed(
        app,
        &id,
        &["interface FastEthernet0/1", "description Staff PC2", "exit"],
    )
    .await;
    for header in [
        "interface fa0/1",
        "interface Fa0/1",
        "interface fa 0/1",
        "interface fastethernet0/1",
        "interface FastEthernet 0/1",
        "interface FastEthernet0/01",
    ] {
        let change = typed(app, &id, &[header, "description Staff PC2", "exit"]).await;
        assert_eq!(
            commands(&change),
            ["interface FastEthernet0/1", "description Staff PC2", "exit"],
            "{header}"
        );
        assert_eq!(
            rollback(&change),
            ["interface FastEthernet0/1", "description Staff PC1", "exit"],
            "{header}: the way back is the description, not the port"
        );
        assert_eq!(
            plan(&change)["plan_hash"],
            plan(&spelled_out)["plan_hash"],
            "{header}: the same change, however its port is spelled"
        );
        assert_eq!(
            plan(&change)["risk"],
            plan(&spelled_out)["risk"],
            "{header}"
        );
    }

    let change = typed(app, &id, &["interface fa0/1", "description Staff PC2"]).await;
    let change = apply(app, &change).await;
    assert_eq!(target_state(&change), "applied", "{}", story(&change));
    assert_eq!(
        devices.running("AS1"),
        before.replace("description Staff PC1", "description Staff PC2"),
        "one line of the port changed, and nothing else"
    );
}

/// The same with the interface a switch is managed through, by the spelling in
/// Cisco's own documents. Its description was a change of low risk whose way
/// back deleted the interface.
#[tokio::test]
async fn the_management_interface_is_protected_however_its_header_is_spelled() {
    let devices = in_service(&[("AS1", "switch")]).await;
    let app = devices.app();
    devices.by_hand(
        "AS1",
        &[
            "vlan 99",
            "interface Vlan99",
            "description Management",
            "ip address 10.0.99.11 255.255.255.0",
            "no shutdown",
        ]
        .map(String::from),
    );
    let id = devices.id("AS1");
    app.rpc("devices.update", json!({"id": id, "address": "10.0.99.11"}))
        .await
        .expect("the address Nocturne reaches it at");
    let spellings = ["vlan 99", "vlan99", "Vlan 99", "VLAN99", "vl99", "vlan 099"];

    for name in spellings {
        let header = format!("interface {name}");
        let described = typed(app, &id, &[&header, "description Building A"]).await;
        assert_eq!(
            rollback(&described),
            ["interface Vlan99", "description Management", "exit"],
            "{header}"
        );
    }

    // What cuts the switch off is seen for that, and armed against.
    for line in [
        "shutdown",
        "ip address 10.0.99.12 255.255.255.0",
        "no ip address 10.0.99.11 255.255.255.0",
    ] {
        let spelled_out = typed(app, &id, &["interface Vlan99", line]).await;
        for name in spellings {
            let header = format!("interface {name}");
            let change = typed(app, &id, &[&header, line]).await;
            assert!(
                hit_kinds(&change).contains(&"management_interface".to_string()),
                "{header}, {line}: {:?}",
                hit_kinds(&change)
            );
            assert!(
                plan(&change)["guard"].is_object(),
                "{header}, {line}: no dead-man switch"
            );
            assert!(
                !rollback(&change)
                    .iter()
                    .any(|line| takes_an_interface_away(line)),
                "{header}, {line}: {:?}",
                rollback(&change)
            );
            for part in ["plan_hash", "risk", "protected_hits", "guard", "rollback"] {
                assert_eq!(
                    plan(&change)[part],
                    plan(&spelled_out)[part],
                    "{header}, {line}: `{part}` depends on the spelling"
                );
            }
        }
    }

    // The interface itself, removed or emptied, is the same interface.
    for (short, long) in [
        ("no interface vlan 99", "no interface Vlan99"),
        ("default interface vlan 99", "default interface Vlan99"),
    ] {
        let change = typed(app, &id, &[short]).await;
        assert_eq!(commands(&change), [long]);
        assert!(
            hit_kinds(&change).contains(&"management_interface".to_string()),
            "{short}: {:?}",
            hit_kinds(&change)
        );
        assert!(plan(&change)["guard"].is_object(), "{short}");
    }
}

/// A configuration somebody wrote, or an assistant, has the short names too.
#[tokio::test]
async fn an_intended_configuration_with_short_names_is_about_the_same_ports() {
    let lab = lab(&["SW1"]).await;
    let app = &lab.app;
    let intended = json!({"type": "intended", "exact": false, "config": "\
interface Gi0/2
 description desk 14
interface vlan 1
 description management
"});
    let change = planned(app, &lab.id("SW1"), intended, json!({})).await;
    assert_eq!(
        commands(&change),
        [
            "interface GigabitEthernet0/2",
            "description desk 14",
            "exit",
            "interface Vlan1",
            "description management",
            "exit",
        ]
    );
    assert_eq!(
        rollback(&change),
        [
            "interface GigabitEthernet0/2",
            "description desk 12",
            "exit",
            "interface Vlan1",
            "no description",
            "exit",
        ]
    );

    // Exact, the whole configuration with its ports spelled the short way is
    // the configuration the device has: there is nothing to add or remove.
    let whole = BASE_CONFIG
        .replace("GigabitEthernet0/", "Gi0/")
        .replace("interface Vlan1", "interface vlan 1");
    let same = planned(
        app,
        &lab.id("SW1"),
        json!({"type": "intended", "exact": true, "config": whole}),
        json!({}),
    )
    .await;
    assert!(commands(&same).is_empty(), "{:?}", commands(&same));
}

/// What the shipped templates write for a port is IOS's own spelling, and
/// what a person writes under a neighbour's port is whatever the neighbour
/// says of itself: both are the port the device has.
#[tokio::test]
async fn the_lines_of_a_shipped_template_enter_the_port_the_device_has() {
    let lab = lab(&["SW1"]).await;
    let app = &lab.app;
    // `ios_access_port` as nocturne-automation renders it (its tests hold it
    // to the full names), and the same typed with a blank in the name.
    for header in [
        "interface GigabitEthernet0/2",
        "interface GigabitEthernet 0/2",
    ] {
        let change = typed(
            app,
            &lab.id("SW1"),
            &[
                header,
                " description desk 14",
                " switchport mode access",
                " switchport access vlan 20",
                " spanning-tree portfast",
            ],
        )
        .await;
        assert_eq!(
            rollback(&change),
            [
                "interface GigabitEthernet0/2",
                "description desk 12",
                "switchport access vlan 10",
                "no spanning-tree portfast",
                "exit",
            ],
            "{header}"
        );
        let applied = apply(app, &change).await;
        assert_eq!(target_state(&applied), "applied", "{}", story(&applied));
        load(&lab, "SW1", BASE_CONFIG);
    }
}

/// `int gi 0/1` is the same port with its keyword cut short as well. It is
/// refused with the word it stands for, as an abbreviation always was, and in
/// a configuration somebody wrote it is no section of its own either.
#[tokio::test]
async fn a_header_with_its_keyword_cut_short_is_refused_and_never_a_new_section() {
    let lab = lab(&["SW1"]).await;
    let app = &lab.app;
    for header in ["int gi 0/2", "int Gi0/2", "int vlan 1"] {
        for intent in [
            json!({"type": "lines", "lines": [header, "description desk 14"]}),
            json!({"type": "intended", "exact": false, "config": format!("{header}\n description desk 14\n")}),
        ] {
            let error = app
                .rpc(
                    "changes.preview",
                    json!({"device_id": lab.id("SW1"), "intent": intent}),
                )
                .await
                .expect_err(header);
            assert_eq!(error.code, "invalid", "{header}: {error}");
            assert!(error.message.contains("`interface`"), "{header}: {error}");
        }
    }
}

/// The header of a sub-interface can say more than its name. By its name
/// alone it is the same section; naming it as another kind would have been a
/// second one, whose way back removes the first.
#[tokio::test]
async fn a_sub_interface_is_entered_by_its_name_and_is_not_made_another_kind() {
    let lab = lab(&["R1"]).await;
    let app = &lab.app;
    load(
        &lab,
        "R1",
        "\
hostname R1
!
interface Serial0/0/0
 no ip address
 encapsulation frame-relay
!
interface Serial0/0/0.1 point-to-point
 description to R2
 ip address 10.1.12.1 255.255.255.252
!
end
",
    );
    let change = typed(
        app,
        &lab.id("R1"),
        &["interface se0/0/0.1", "description to R2, second line"],
    )
    .await;
    assert_eq!(
        commands(&change),
        [
            "interface Serial0/0/0.1 point-to-point",
            "description to R2, second line",
        ]
    );
    assert_eq!(
        rollback(&change),
        [
            "interface Serial0/0/0.1 point-to-point",
            "description to R2",
            "exit",
        ]
    );

    let error = app
        .rpc(
            "changes.preview",
            json!({"device_id": lab.id("R1"), "intent": {"type": "lines", "lines": [
                "interface Serial0/0/0.1 multipoint",
                "description to R2, second line",
            ]}}),
        )
        .await
        .expect_err("the sub-interface is there as another kind");
    assert_eq!(error.code, "invalid", "{error}");
    assert!(
        error
            .message
            .contains("`interface Serial0/0/0.1 point-to-point`"),
        "{error}"
    );
}

/// An interface the device does not have yet is a new one, and is taken away
/// again: that did not change.
#[tokio::test]
async fn an_interface_the_device_does_not_have_is_still_a_new_one() {
    let lab = lab(&["SW1"]).await;
    let app = &lab.app;
    let change = typed(
        app,
        &lab.id("SW1"),
        &["interface Vlan30", "ip address 10.0.30.1 255.255.255.0"],
    )
    .await;
    assert_eq!(rollback(&change), ["no interface Vlan30"]);
}
