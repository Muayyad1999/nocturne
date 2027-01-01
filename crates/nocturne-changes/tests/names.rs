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

/// The error this plan is refused with.
async fn refused(app: &nocturne_app::App, id: &str, lines: &[&str]) -> nocturne_app::AppError {
    app.rpc(
        "changes.preview",
        json!({"device_id": id, "intent": {"type": "lines", "lines": lines}}),
    )
    .await
    .expect_err(&format!("{lines:?}"))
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
            assert!(
                error
                    .message
                    .contains(&header.replace("int ", "`interface ")),
                "{header}: {error}"
            );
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

/// A router and switch in one: everything that names a port, and every kind of
/// section, the way Cisco IOS prints it.
const MUCH: &str = "\
hostname SW1
ip domain-name lab.example
vlan 10
 name users
vlan 20
 name voice
ip vrf BLUE
 rd 65001:2
vrf definition RED
 rd 65001:1
 address-family ipv4
 exit-address-family
track 1 interface GigabitEthernet0/1 line-protocol
class-map match-any VOICE
 match dscp ef
policy-map WAN
 class VOICE
  priority percent 10
interface Loopback0
 ip address 10.255.0.1 255.255.255.255
interface Port-channel1
 switchport mode trunk
interface FastEthernet0/1
 description Staff PC1
 switchport mode access
 switchport access vlan 10
interface FastEthernet0/2
 description Staff PC2
interface FastEthernet0/3
interface GigabitEthernet0/1
 description uplink
 ip address 10.1.0.1 255.255.255.252
interface GigabitEthernet0/2
 description desk 12
 switchport mode access
interface Vlan1
 ip address 10.0.0.2 255.255.255.0
interface Vlan99
 description Management
 ip address 10.0.99.11 255.255.255.0
router eigrp 100
 network 10.0.0.0
router ospf 1
 passive-interface Vlan99
 network 10.0.0.0 0.0.0.255 area 0
router bgp 65001
 neighbor 10.1.0.2 remote-as 65002
 address-family ipv4
  neighbor 10.1.0.2 activate
 exit-address-family
ip default-gateway 10.0.0.1
ip route 10.9.0.0 255.255.0.0 GigabitEthernet0/1
ip access-list standard ADMINS
 permit 10.0.0.0 0.0.0.255
ip access-list extended WEB
 permit tcp any any eq www
ip dhcp pool users
 network 10.0.0.0 255.255.255.0
key chain KEYS
 key 1
route-map OUT permit 10
 match ip address WEB
line con 0
 exec-timeout 5 0
line vty 0 4
 transport input ssh
line vty 5 15
 transport input none
monitor session 1 source interface Fa0/2
monitor session 1 destination interface Fa0/3
";

/// The fake device prints this for its running configuration, whatever it knows
/// of it: for plans that are not applied.
fn prints(lab: &nocturne_app::testing::Lab, config: &str) {
    lab.fake("SW1").with(|state| {
        state
            .outputs
            .insert("show running-config".into(), config.to_string())
    });
}

/// Where a line names a port as an argument it is the device's name for it
/// too, and what somebody wrote as text stays what they wrote.
#[tokio::test]
async fn a_port_named_in_a_line_is_written_like_the_device_writes_it() {
    let lab = lab(&["SW1"]).await;
    let app = &lab.app;
    prints(&lab, MUCH);
    for (section, given, sent) in [
        (
            "router ospf 1",
            "passive-interface gi0/1",
            "passive-interface GigabitEthernet0/1",
        ),
        (
            "router ospf 1",
            "no passive-interface vlan 99",
            "no passive-interface Vlan99",
        ),
        (
            "router ospf 1",
            "passive-interface lo0",
            "passive-interface Loopback0",
        ),
        (
            "",
            "ip route 10.8.0.0 255.255.0.0 gi0/1",
            "ip route 10.8.0.0 255.255.0.0 GigabitEthernet0/1",
        ),
        (
            "",
            "ip route 10.8.0.0 255.255.0.0 gi0/1 10.1.0.2",
            "ip route 10.8.0.0 255.255.0.0 GigabitEthernet0/1 10.1.0.2",
        ),
        (
            "",
            "no ip route 10.9.0.0 255.255.0.0 gi 0/1",
            "no ip route 10.9.0.0 255.255.0.0 GigabitEthernet0/1",
        ),
        (
            "",
            "ip nat inside source list 1 interface gi0/1 overload",
            "ip nat inside source list 1 interface GigabitEthernet0/1 overload",
        ),
        (
            "",
            "ip radius source-interface lo0",
            "ip radius source-interface Loopback0",
        ),
        (
            "",
            "logging source-interface vlan 99",
            "logging source-interface Vlan99",
        ),
        (
            "",
            "snmp-server trap-source vlan99",
            "snmp-server trap-source Vlan99",
        ),
        ("", "ntp source vl99", "ntp source Vlan99"),
        (
            "",
            "track 2 interface fa0/2 line-protocol",
            "track 2 interface FastEthernet0/2 line-protocol",
        ),
        (
            "interface vlan 99",
            "standby 1 track gi0/1",
            "standby 1 track GigabitEthernet0/1",
        ),
        (
            "interface vlan 99",
            "ip unnumbered lo0",
            "ip unnumbered Loopback0",
        ),
        // What is text is not a name.
        (
            "interface fa0/1",
            "description to gi0/1 and fa 0/2",
            "description to gi0/1 and fa 0/2",
        ),
        ("vlan 10", "name gi0/1", "name gi0/1"),
        (
            "",
            "snmp-server location rack 3, gi0/1",
            "snmp-server location rack 3, gi0/1",
        ),
    ] {
        let lines: Vec<&str> = [section, given]
            .into_iter()
            .filter(|line| !line.is_empty())
            .collect();
        let change = typed(app, &lab.id("SW1"), &lines).await;
        assert_eq!(
            commands(&change).last().map(String::as_str),
            Some(sent),
            "{given}"
        );
        let told = plan(&change)["written"].as_array().expect("a list").clone();
        let entry = told.iter().find(|entry| entry["given"] == given);
        if given == sent {
            assert!(entry.is_none(), "{given}: {told:?}");
        } else {
            assert_eq!(entry.expect(given)["sent"], json!([sent]), "{told:?}");
        }
    }
}

/// `interface range` is what every engineer types. A device answers it with a
/// section for each port, and so does a plan.
#[tokio::test]
async fn a_range_is_a_section_for_each_of_its_ports() {
    let devices = in_service(&[("AS1", "switch")]).await;
    let app = devices.app();
    devices.by_hand("AS1", &["vlan 10", "name staff"].map(String::from));
    let id = devices.id("AS1");
    let before = devices.running("AS1");
    for range in [
        "interface range fa0/1 - 4 , gi0/1",
        "interface range fa0/1-4,gi0/1",
        "interface range FastEthernet 0/1 - 4 , GigabitEthernet0/1",
        "interface range fa 0/1 - 4 , gi 0/1",
        "interface fa0/1-4,gi0/1",
        "interface range fa0/1 , fa0/2 - 4 , gi0/1",
    ] {
        let change = typed(
            app,
            &id,
            &[
                range,
                "switchport access vlan 10",
                "exit",
                "vlan 10",
                "name clerks",
            ],
        )
        .await;
        let ports = [
            "interface FastEthernet0/1",
            "interface FastEthernet0/2",
            "interface FastEthernet0/3",
            "interface FastEthernet0/4",
            "interface GigabitEthernet0/1",
        ];
        let sent: Vec<&str> = ports
            .iter()
            .flat_map(|port| [*port, "switchport access vlan 10"])
            .chain(["exit", "vlan 10", "name clerks"])
            .collect();
        assert_eq!(commands(&change), sent, "{range}");
        assert_eq!(
            plan(&change)["written"],
            json!([{"given": range, "sent": ports}])
        );
        assert!(
            !rollback(&change)
                .iter()
                .any(|line| takes_an_interface_away(line)),
            "{range}: {:?}",
            rollback(&change)
        );
    }
    let change = typed(
        app,
        &id,
        &["interface range fa0/1 - 4", "switchport access vlan 10"],
    )
    .await;
    let change = apply(app, &change).await;
    assert_eq!(target_state(&change), "applied", "{}", story(&change));
    let running = devices.running("AS1");
    assert_eq!(
        running.matches("switchport access vlan 10").count(),
        4,
        "{running}"
    );
    let undone = undo_of(app, change["id"].as_str().unwrap(), json!([id])).await;
    let undone = apply(app, &undone).await;
    assert_eq!(target_state(&undone), "applied", "{}", story(&undone));
    assert_eq!(devices.running("AS1"), before);

    // VLAN interfaces, and a list without the word.
    let change = typed(app, &id, &["interface range vlan 1", "description x"]).await;
    assert_eq!(commands(&change)[0], "interface Vlan1");

    for (range, why) in [
        (
            "interface range fa0/20 - 30",
            "the last one there is `FastEthernet0/24`",
        ),
        ("interface range fa0/1 - gi0/1", ""),
        ("interface range fa0/4 - 1", ""),
        ("interface range fa0/1 -", ""),
        (
            "interface range macro DESKS",
            "a list that is kept on the device by a name",
        ),
        ("interface range vlan 1 , vlan 77", "`Vlan77`"),
    ] {
        let error = refused(app, &id, &[range, "shutdown"]).await;
        assert_eq!(error.code, "invalid", "{range}: {error}");
        assert!(error.message.contains(why), "{range}: {error}");
        assert!(
            error.message.contains(range),
            "the line is named: {range}: {error}"
        );
    }
}

/// A list of ports the way NX-OS and EOS take it, on a device that writes its
/// ports the way they do.
#[tokio::test]
async fn a_list_of_ports_without_the_word_range_is_read_on_a_device_that_takes_it() {
    let lab = lab(&["SW1"]).await;
    let app = &lab.app;
    load(
        &lab,
        "SW1",
        "hostname SW1\ninterface Ethernet1/1\ninterface Ethernet1/2\n description b\ninterface Ethernet1/3\ninterface Ethernet1/4\ninterface Ethernet1/6\ninterface port-channel1\ninterface mgmt0\n",
    );
    let id = lab.id("SW1");
    let change = typed(
        app,
        &id,
        &["interface Ethernet1/1-4,Ethernet1/6", "shutdown"],
    )
    .await;
    assert_eq!(
        commands(&change)
            .iter()
            .filter(|line| line.starts_with("interface "))
            .cloned()
            .collect::<Vec<_>>(),
        ["1/1", "1/2", "1/3", "1/4", "1/6"].map(|port| format!("interface Ethernet{port}"))
    );
    for (given, own) in [
        ("interface eth1/2", "interface Ethernet1/2"),
        ("interface e1/2", "interface Ethernet1/2"),
        ("interface po1", "interface port-channel1"),
        ("interface Port-Channel 1", "interface port-channel1"),
        // A new one, like the others of its kind.
        ("interface Port-channel2", "interface port-channel2"),
        ("interface mgmt 0", "interface mgmt0"),
    ] {
        let change = typed(app, &id, &[given, "description x"]).await;
        assert_eq!(commands(&change)[0], own, "{given}");
    }
}

/// Five lines used to be five rounds: one word was refused at a time.
#[tokio::test]
async fn every_short_word_is_named_in_one_refusal_with_the_line_written_out() {
    let lab = lab(&["SW1"]).await;
    let app = &lab.app;
    let id = lab.id("SW1");
    let short = [
        "int gi0/2",
        "desc desk 14",
        "sw acc vl 20",
        "no shut",
        "switchport mode access",
        "exit",
        "username ann sec S3cretOfAnn",
    ];
    let error = refused(app, &id, &short).await;
    let details = error.details.clone().expect("details");
    let lines = details["lines"].as_array().expect("lines").clone();
    let told: Vec<(u64, &str, &str)> = lines
        .iter()
        .map(|line| {
            (
                line["index"].as_u64().unwrap(),
                line["given"].as_str().unwrap(),
                line["full"].as_str().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        told,
        [
            (0, "int gi0/2", "interface gi0/2"),
            (1, "desc desk 14", "description desk 14"),
            (2, "sw acc vl 20", "switchport access vlan 20"),
            (3, "no shut", "no shutdown"),
            (
                6,
                "username ann sec <hidden>",
                "username ann secret <hidden>"
            ),
        ]
    );
    assert!(
        lines
            .iter()
            .all(|line| !line["why"].as_str().unwrap().is_empty())
    );
    assert!(
        !serde_json::to_string(&error)
            .unwrap()
            .contains("S3cretOfAnn")
    );

    // The button: the words put in the lines the person has, and nothing else.
    let mut full: Vec<String> = short.iter().map(|line| line.to_string()).collect();
    for line in &lines {
        let at = line["index"].as_u64().unwrap() as usize;
        let mut words: Vec<String> = full[at].split_whitespace().map(String::from).collect();
        for word in line["words"].as_array().unwrap() {
            let place = word["at"].as_u64().unwrap() as usize;
            assert_eq!(words[place], word["given"].as_str().unwrap());
            words[place] = word["full"].as_str().unwrap().to_string();
        }
        full[at] = words.join(" ");
    }
    assert_eq!(full[6], "username ann secret S3cretOfAnn");
    let full: Vec<&str> = full.iter().map(String::as_str).collect();
    let change = typed(app, &id, &full).await;
    assert_eq!(commands(&change)[0], "interface GigabitEthernet0/2");

    // What can be read in two ways has no full form, and the others are still
    // named beside it.
    let error = refused(app, &id, &["interface Gi0/2", "s", "desc x"]).await;
    let lines = error.details.expect("details")["lines"].clone();
    assert_eq!(lines[0]["index"], 1);
    assert_eq!(lines[0]["full"], Value::Null);
    assert_eq!(lines[1]["full"], "description x");
}

/// A port the configuration does not have is most often a slip; it can also
/// be a module that is not there yet. The plan says it and is never low.
#[tokio::test]
async fn a_port_the_device_does_not_have_is_said_and_is_never_of_low_risk() {
    let lab = lab(&["SW1"]).await;
    let app = &lab.app;
    let id = lab.id("SW1");
    let known = typed(app, &id, &["interface gi0/2", "description desk 14"]).await;
    assert_eq!(plan(&known)["risk"]["level"], "low");
    assert!(plan(&known)["guard"].is_null());
    for lines in [
        ["interface gi0/99", "description desk 14"],
        ["interface vlan 1", "ip unnumbered lo7"],
    ] {
        let change = typed(app, &id, &lines).await;
        let name = if lines[0].ends_with("99") {
            "GigabitEthernet0/99"
        } else {
            "Loopback7"
        };
        assert!(
            warnings(&change).contains(&format!("`SW1` has no `{name}` in its configuration")),
            "{}",
            warnings(&change)
        );
        assert_ne!(plan(&change)["risk"]["level"], "low", "{lines:?}");
        assert!(
            plan(&change)["guard"].is_object(),
            "{lines:?}: no dead-man switch"
        );
        assert!(
            !rollback(&change)
                .iter()
                .any(|line| line.starts_with("default interface ")),
            "{:?}",
            rollback(&change)
        );
    }
    // A sub-interface is made by the change; the port it is on is not.
    for (header, name) in [
        ("interface gi0/99.10", "GigabitEthernet0/99"),
        ("interface po7.10", "Port-channel7"),
    ] {
        let change = typed(app, &id, &[header, "encapsulation dot1q 10"]).await;
        assert!(
            warnings(&change).contains(&format!("`SW1` has no `{name}` in its configuration")),
            "{header}: {}",
            warnings(&change)
        );
        assert!(plan(&change)["guard"].is_object(), "{header}");
    }
    // What a change makes is new, not missing.
    for name in [
        "Vlan30",
        "Loopback7",
        "Tunnel1",
        "Port-channel1",
        "GigabitEthernet0/1.10",
    ] {
        let header = format!("interface {name}");
        let change = typed(app, &id, &[&header, "description new"]).await;
        assert!(
            !warnings(&change).contains("has no"),
            "{name}: {}",
            warnings(&change)
        );
        assert_eq!(rollback(&change), [format!("no interface {name}")]);
    }
}

/// The rest of the grammar: a section the device has under other words is
/// that section, and its way back is what was in it.
#[tokio::test]
async fn a_section_typed_in_other_words_is_the_section_the_device_has() {
    let lab = lab(&["SW1"]).await;
    let app = &lab.app;
    let id = lab.id("SW1");
    prints(&lab, MUCH);
    for (given, line, own) in [
        ("vlan 0010", "name clerks", "vlan 10"),
        ("router ospf 01", "router-id 10.255.0.1", "router ospf 1"),
        ("line vty 00 04", "exec-timeout 5 0", "line vty 0 4"),
        ("line console 0", "logging synchronous", "line con 0"),
        (
            "ip access-list WEB",
            "permit tcp any any eq 443",
            "ip access-list extended WEB",
        ),
        (
            "class-map VOICE",
            "match dscp cs5",
            "class-map match-any VOICE",
        ),
        ("route-map OUT", "match tag 7", "route-map OUT permit 10"),
        (
            "interface GigabitEthernet 0/2",
            "description x",
            "interface GigabitEthernet0/2",
        ),
        (
            "interface GIGABITETHERNET0/2",
            "description x",
            "interface GigabitEthernet0/2",
        ),
    ] {
        let change = typed(app, &id, &[given, line]).await;
        assert_eq!(commands(&change)[0], own, "{given}");
        let spelled_out = typed(app, &id, &[own, line]).await;
        for part in ["plan_hash", "risk", "protected_hits", "rollback", "guard"] {
            assert_eq!(
                plan(&change)[part],
                plan(&spelled_out)[part],
                "{given}: {part}"
            );
        }
        assert_eq!(takes_away(&rollback(&change), MUCH), None, "{given}");
    }

    // The sixteen terminal lines are two groups here.
    let change = typed(app, &id, &["line vty 0 15", "exec-timeout 5 0"]).await;
    assert_eq!(
        commands(&change),
        [
            "line vty 0 4",
            "exec-timeout 5 0",
            "line vty 5 15",
            "exec-timeout 5 0"
        ]
    );

    // What the device has as something else is not made a second time.
    for (given, own) in [
        ("ip vrf RED", "`vrf definition RED`"),
        ("vrf definition BLUE", "`ip vrf BLUE`"),
        ("line vty 0 7", "`line vty 0 4`"),
        ("router bgp 65009", "`router bgp 65001`"),
        (
            "ip access-list standard WEB",
            "`ip access-list extended WEB`",
        ),
    ] {
        let error = refused(app, &id, &[given, "description x"]).await;
        assert!(error.message.contains(own), "{given}: {error}");
    }

    // Two names that differ in capitals are two: said, and never low.
    let change = typed(
        app,
        &id,
        &["ip access-list extended web", "permit ip any any"],
    )
    .await;
    assert!(
        warnings(&change).contains("`ip access-list extended WEB`"),
        "{}",
        warnings(&change)
    );
    assert_ne!(plan(&change)["risk"]["level"], "low");
    assert!(plan(&change)["guard"].is_object());
}

/// The headers of a configuration's sections.
fn sections_of(config: &str) -> Vec<String> {
    use nocturne_drivers::hier::{ConfigTree, Syntax, opens_section};
    ConfigTree::parse(config, Syntax::Ios)
        .roots
        .iter()
        .map(|node| node.text.clone())
        .filter(|text| opens_section(text, Syntax::Ios))
        .collect()
}

/// The line that takes away a whole section `before` has, or empties a port.
///
/// Two kinds are typed again, and only where they are. The maps of a QoS
/// policy: a device takes a value out of every statement of a class map that
/// lists it, so the map is not edited (`hier.rs`, what has to come off a
/// device). And an access list whose entries have no numbers, where one has to
/// go in front of another: a device adds at the end.
fn takes_away(lines: &[String], before: &str) -> Option<String> {
    let there = sections_of(before);
    let mut left = lines.iter();
    while let Some(line) = left.next() {
        if line.starts_with("default interface ") {
            return Some(line.clone());
        }
        let Some(own) = line
            .strip_prefix("no ")
            .filter(|what| there.iter().any(|own| own == what))
        else {
            continue;
        };
        let is_back = if own.starts_with("class-map ") || own.starts_with("policy-map ") {
            left.clone().any(|later| later == own)
        } else {
            own.starts_with("ip access-list ")
                && left.clone().next().is_some_and(|next| next == own)
        };
        if !is_back {
            return Some(line.clone());
        }
    }
    None
}

/// The rule for every kind of section: a way back never takes one away that
/// was there before the change.
#[tokio::test]
async fn a_way_back_takes_no_section_away_that_was_there_whatever_kind_it_is() {
    let lab = lab(&["SW1"]).await;
    let app = &lab.app;
    let id = lab.id("SW1");
    prints(&lab, MUCH);
    for header in sections_of(MUCH) {
        // One line more in it, and one it has changed or gone.
        let (more, less) = match header.split(' ').next().unwrap() {
            "interface" => ("bandwidth 1000", "no description"),
            "vlan" => ("name other", "no name"),
            "ip" if header.starts_with("ip access-list") => {
                ("remark seen", "no permit 10.0.0.0 0.0.0.255")
            }
            "ip" if header.starts_with("ip dhcp") => (
                "default-router 10.0.0.1",
                "no network 10.0.0.0 255.255.255.0",
            ),
            "ip" | "vrf" => ("description x", "no rd 65001:1"),
            "class-map" => ("match dscp cs5", "no match dscp ef"),
            "policy-map" => ("description x", "no class VOICE"),
            "router" => ("distance 90", "no network 10.0.0.0"),
            "key" => ("key 2", "no key 1"),
            "route-map" => ("match tag 7", "no match ip address WEB"),
            "line" => ("logging synchronous", "no transport input ssh"),
            _ => continue,
        };
        for line in [more, less] {
            let change = typed(app, &id, &[&header, line]).await;
            let back = rollback(&change);
            assert_eq!(takes_away(&back, MUCH), None, "{header} / {line}: {back:?}");
        }
    }
}

/// An access list is read from the top: an entry that was taken out of its
/// middle and put back at its end is another list. The way back types the whole
/// of it again, and the plan says that the list is gone for that moment.
#[tokio::test]
async fn an_entry_out_of_the_middle_of_an_access_list_comes_back_where_it_was() {
    let lab = lab(&["SW1"]).await;
    let app = &lab.app;
    let id = lab.id("SW1");
    load(
        &lab,
        "SW1",
        "\
hostname SW1
interface GigabitEthernet0/2
 description desk 12
ip access-list extended WEB
 permit tcp any any eq 22
 deny tcp any any eq www
 permit ip any any
",
    );
    let before = lab.fake("SW1").running_config();
    let change = planned(
        app,
        &id,
        json!({"type": "lines", "lines": [
            "ip access-list WEB",
            "no deny tcp any any eq www",
        ]}),
        json!({"verify": {"pings": ["192.0.2.7"]}}),
    )
    .await;
    assert_eq!(takes_away(&rollback(&change), &before), None);
    assert!(
        warnings(&change).contains(
            "Undoing this change: `ip access-list extended WEB` is order-sensitive and is rebuilt from scratch"
        ),
        "{}",
        warnings(&change)
    );
    lab.fake("SW1")
        .with(|state| state.unreachable.push("192.0.2.7".into()));
    let change = apply(app, &change).await;
    assert_eq!(target_state(&change), "rolled_back", "{}", story(&change));
    assert_eq!(lab.fake("SW1").running_config(), before);
}

/// A device that did not take what the plan said it would is not put back
/// with the plan's way back, which starts from what it never held: what to
/// send is worked out from what it does hold.
#[tokio::test]
async fn where_the_device_holds_something_else_the_way_back_starts_from_that() {
    let lab = lab(&["SW1"]).await;
    let app = &lab.app;
    let id = lab.id("SW1");
    let change = typed(
        app,
        &id,
        &[
            "vlan 30",
            "name printers",
            "exit",
            "interface gi0/2",
            "description desk 14",
            "exit",
            "ntp server 192.0.2.1",
        ],
    )
    .await;
    assert!(rollback(&change).contains(&"no ntp server 192.0.2.1".to_string()));
    let before = lab.fake("SW1").running_config();
    // The device took the lines and keeps them in its own way: one VLAN is
    // not there, one server under another word, a name of its own.
    let fake = lab.fake("SW1").clone();
    when_step(app, "apply", move || {
        fake.with(|state| {
            state
                .apply(&[
                    "no vlan 30",
                    "no ntp server 192.0.2.1",
                    "ntp peer 192.0.2.1",
                ])
                .unwrap();
        });
    });
    lab.fake("SW1").clear_seen();
    let change = apply(app, &change).await;
    assert_eq!(target_state(&change), "rolled_back", "{}", story(&change));
    assert_eq!(lab.fake("SW1").running_config(), before);
    let seen = lab.fake("SW1").seen();
    assert!(
        seen.contains(&"no ntp peer 192.0.2.1".to_string()),
        "{seen:#?}"
    );
    for never in ["no vlan 30", "no ntp server 192.0.2.1"] {
        assert!(
            !seen.contains(&never.to_string()),
            "`{never}` undoes what the device does not have: {seen:#?}"
        );
    }
    assert!(
        story(&change).contains("worked out from what the device holds now"),
        "{}",
        story(&change)
    );
}

/// The same for every kind of section, with the device losing or changing
/// what was sent: nothing that was there before is taken away to put it back.
#[tokio::test]
async fn a_way_back_from_what_the_device_holds_takes_no_section_away_that_was_there() {
    let lab = lab(&["SW1"]).await;
    let app = &lab.app;
    let id = lab.id("SW1");
    // The sections the fake device knows, one of each kind.
    let config = "\
hostname SW1
vlan 10
 name users
interface GigabitEthernet0/2
 description desk 12
interface GigabitEthernet0/3
interface Vlan1
 ip address 10.0.0.2 255.255.255.0
router ospf 1
 network 10.0.0.0 0.0.0.255 area 0
ip access-list extended WEB
 permit tcp any any eq www
line vty 0 4
 transport input ssh
";
    load(&lab, "SW1", config);
    let before = lab.fake("SW1").running_config();
    let change = typed(
        app,
        &id,
        &[
            "vlan 0010",
            "name clerks",
            "exit",
            "interface gi0/2",
            "description desk 14",
            "exit",
            "interface gi0/3",
            "description desk 15",
            "exit",
            "interface vlan1",
            "description management",
            "exit",
            "router ospf 01",
            "passive-interface vlan 1",
            "exit",
            "ip access-list WEB",
            "permit tcp any any eq 443",
            "exit",
            "line vty 0 4",
            "exec-timeout 5 0",
        ],
    )
    .await;
    let fake = lab.fake("SW1").clone();
    when_step(app, "apply", move || {
        fake.with(|state| {
            state
                .apply(&[
                    "router ospf 1",
                    "no passive-interface Vlan1",
                    "passive-interface default",
                    "interface GigabitEthernet0/3",
                    "speed 100",
                ])
                .unwrap();
        });
    });
    lab.fake("SW1").clear_seen();
    let change = apply(app, &change).await;
    assert_eq!(target_state(&change), "rolled_back", "{}", story(&change));
    assert_eq!(
        canonical(&lab.fake("SW1").running_config()),
        canonical(&before)
    );
    assert_eq!(takes_away(&lab.fake("SW1").seen(), &before), None);
}

/// A platform that prints only the ports something is set on: one that the
/// configuration to go back to does not name had nothing set, and is emptied
/// line by line.
#[tokio::test]
async fn a_port_a_configuration_does_not_name_is_not_reset_where_bare_ports_are_not_printed() {
    let profile = verified_profile()
        .replace("id: test_ios_verified", "id: test_sparse")
        .replace("  syntax: ios", "  syntax: ios\n  lists_every_port: false");
    let lab = lab_with(&["SW1"], &[profile]).await;
    let app = &lab.app;
    let id = lab.id("SW1");
    app.rpc(
        "devices.update",
        json!({"id": id, "profile": "test_sparse"}),
    )
    .await
    .expect("the device type");
    let without = BASE_CONFIG.replace(
        "interface GigabitEthernet0/2\n description desk 12\n switchport mode access\n switchport access vlan 10\n",
        "",
    );
    assert_ne!(without, BASE_CONFIG);
    let change = planned(
        app,
        &id,
        json!({"type": "intended", "exact": true, "config": without}),
        json!({}),
    )
    .await;
    let sent = commands(&change);
    assert!(sent.contains(&"no description".to_string()), "{sent:?}");
    assert!(
        !sent.iter().any(|line| takes_an_interface_away(line)),
        "{sent:?}"
    );
    // And there a port that is not printed is no slip.
    let change = typed(app, &id, &["interface gi0/7", "description desk 14"]).await;
    assert_eq!(
        plan(&change)["risk"]["level"],
        "low",
        "{}",
        warnings(&change)
    );
}

/// What is copied out of a terminal has the session in it: how the
/// configuration was entered, how it was saved. Saved by the change, it would
/// be what the switch comes back with when its dead-man switch restarts it;
/// and `do show run` was offered as `dot1x show run`.
#[tokio::test]
async fn what_belongs_to_the_session_is_named_and_is_no_configuration() {
    let lab = lab(&["SW1"]).await;
    let app = &lab.app;
    let id = lab.id("SW1");
    app.rpc("devices.update", json!({"id": id, "profile": "cisco_ios"}))
        .await
        .expect("profile");
    let pasted = [
        "en",
        "conf t",
        "interface gi0/2",
        "description desk 14",
        "do sh run",
        "end",
        "wr",
        "copy run start",
        "show running-config",
    ];
    let error = refused(app, &id, &pasted).await;
    let lines = error.details.expect("details")["lines"].clone();
    let told: Vec<u64> = lines
        .as_array()
        .unwrap()
        .iter()
        .map(|line| {
            assert_eq!(line["full"], Value::Null, "{line}");
            assert!(
                line["why"].as_str().unwrap().ends_with("leave it out"),
                "{line}"
            );
            line["index"].as_u64().unwrap()
        })
        .collect();
    assert_eq!(told, [0, 1, 4, 5, 6, 7, 8]);

    // Nor in a configuration somebody wrote, where a device's own closing
    // `end` is no line.
    let intended = |config: &str| json!({"type": "intended", "config": config});
    for pasted in ["wr mem", "configure terminal", "do show run"] {
        let config = format!("interface GigabitEthernet0/2\n description desk 14\nend\n{pasted}\n");
        let error = app
            .rpc(
                "changes.preview",
                json!({"device_id": id, "intent": intended(&config)}),
            )
            .await
            .expect_err(pasted);
        assert!(
            error.message.contains(pasted) && error.message.ends_with("leave it out"),
            "{}",
            error.message
        );
    }
    let config = "interface GigabitEthernet0/2\n description desk 14\nend\n";
    let change = planned(app, &id, intended(config), json!({})).await;
    assert_eq!(commands(&change).len(), 3, "{:?}", commands(&change));

    // Without them it is the change that was meant; an `end` with nothing
    // behind it does no harm.
    let change = typed(app, &id, &["interface gi0/2", "description desk 14", "end"]).await;
    assert_eq!(plan(&change)["risk"]["level"], "low");
}

/// A value is known for a secret by the keyword in front of it, and a keyword
/// cut short is none of those: such a line was quoted with its password, in an
/// error or in a plan. Now the keyword is asked for, and the value is hidden.
#[tokio::test]
async fn a_secret_behind_a_keyword_cut_short_is_told_to_nobody() {
    let lab = lab(&["SW1"]).await;
    let app = &lab.app;
    let id = lab.id("SW1");
    for (section, line) in [
        ("", "username ops priv 15 sec {}"),
        ("", "username ops privilege 15 sec {}"),
        ("", "username ops algorithm-type sha256 sec {}"),
        ("", "snmp-server host 10.1.1.1 ver 2c {}"),
        ("", "snmp-server host 10.1.1.1 inf ver 2c {}"),
        ("", "snmp-server host 10.1.1.1 vrf MGMT ver 2c {}"),
        ("", "snmp-server user ops ALL v3 au sha {} pri aes 128 {}"),
        ("", "tacacs-server host 10.1.1.1 k {}"),
        ("", "radius-server host 10.1.1.1 auth-port 1812 k {}"),
        ("", "ntp authentication-key 1 md {}"),
        ("interface Gi0/2", "ip ospf message-digest-key 1 md {}"),
        ("interface Gi0/2", "ip ospf authentication-k {}"),
        ("interface Gi0/2", "standby 1 authentication md5 key-s {}"),
        ("interface Gi0/2", "standby 1 auth md5 key-string {}"),
        ("interface Gi0/2", "ppp chap pass {}"),
        ("interface Gi0/2", "vrrp 1 auth {}"),
    ] {
        let line = line.replace("{}", "N0cturneS3cret");
        let given: Vec<&str> = [section, &line]
            .into_iter()
            .filter(|line| !line.is_empty())
            .collect();
        let error = refused(app, &id, &given).await;
        let told = serde_json::to_string(&error).unwrap();
        assert!(!told.contains("N0cturneS3cret"), "{line}: {told}");
        assert!(told.contains("abbreviation"), "{line}: {told}");

        // In a configuration somebody wrote the line would be sent as it is,
        // and stand in the plan.
        let config = given.join("\n ");
        let error = app
            .rpc(
                "changes.preview",
                json!({"device_id": id, "intent": {"type": "intended", "config": config}}),
            )
            .await
            .expect_err(&line);
        let told = serde_json::to_string(&error).unwrap();
        assert!(!told.contains("N0cturneS3cret"), "{line}: {told}");
    }
    // A community may be called anything, the start of a keyword as well.
    for line in [
        "snmp-server host 10.1.1.1 inf",
        "snmp-server host 10.1.1.1 version 2c inf",
        "username sec privilege 15",
    ] {
        assert_eq!(commands(&typed(app, &id, &[line]).await).len(), 1, "{line}");
    }
}

/// A telephone writes the first letter of a line large. `No vlan 10` was a new
/// line in the prediction, and took the VLAN away on the switch.
#[tokio::test]
async fn a_no_in_capitals_is_a_no() {
    let lab = lab(&["SW1"]).await;
    let app = &lab.app;
    let id = lab.id("SW1");
    for (given, full) in [
        ("No vlan 10", "no vlan 10"),
        ("NO Interface vlan 99", "no interface vlan 99"),
        ("Default interface gi0/2", "default interface gi0/2"),
    ] {
        let error = refused(app, &id, &[given]).await;
        let line = error.details.expect("details")["lines"][0].clone();
        assert_eq!(line["full"], full, "{given}");
    }
    let error = refused(app, &id, &["interface gi0/2", "No shutdown"]).await;
    assert_eq!(
        error.details.expect("details")["lines"][0]["full"],
        "no shutdown"
    );
}

/// What is added to an access list goes behind what is there. Given in another
/// order, the entries the switch has were typed once more, with no way back;
/// now the one that is missing is sent, and the plan says where it ends up.
#[tokio::test]
async fn an_entry_added_to_an_access_list_is_said_to_stand_at_its_end() {
    let lab = lab(&["SW1"]).await;
    let app = &lab.app;
    let id = lab.id("SW1");
    for (config, intended, sent) in [
        (
            "hostname SW1\naccess-list 101 permit tcp any any eq 22\naccess-list 101 deny ip any any\n",
            "access-list 101 permit tcp any any eq 443\naccess-list 101 deny ip any any\naccess-list 101 permit tcp any any eq 22\n",
            vec!["access-list 101 permit tcp any any eq 443"],
        ),
        (
            "hostname SW1\nip access-list extended WEB\n permit tcp any any eq 22\n deny ip any any\n",
            "ip access-list extended WEB\n permit tcp any any eq 443\n deny ip any any\n",
            vec![
                "ip access-list extended WEB",
                "permit tcp any any eq 443",
                "exit",
            ],
        ),
    ] {
        prints(&lab, config);
        let change = planned(
            app,
            &id,
            json!({"type": "intended", "config": intended}),
            json!({}),
        )
        .await;
        assert_eq!(commands(&change), sent);
        let said = warnings(&change);
        assert!(
            said.contains("Entries are only added here, behind those that are there"),
            "{said}"
        );
        // Nothing is rebuilt, and nothing was to be removed.
        for never in ["rebuilt from scratch", "cannot be removed automatically"] {
            assert!(!said.contains(never), "{said}");
        }
    }
}

/// A slip in a number, in what is typed or in what a device prints, is no
/// reason to fall over.
#[tokio::test]
async fn a_line_with_a_number_no_device_has_is_planned_as_it_stands() {
    let lab = lab(&["SW1"]).await;
    let app = &lab.app;
    let id = lab.id("SW1");
    let change = typed(
        app,
        &id,
        &[
            "line vty 0 4294967295",
            "login",
            "exit",
            "line vty 0 4294967295",
            "login",
        ],
    )
    .await;
    assert_eq!(commands(&change)[0], "line vty 0 4294967295");
}

/// A switch that prints a blank in front of the number (`interface ethernet
/// 1/1/2`) means it: written together, its own port was a section it does not
/// have, and the way back reset the port.
#[tokio::test]
async fn a_switch_that_prints_a_blank_in_its_names_has_them_with_the_blank() {
    let lab = lab(&["SW1"]).await;
    let app = &lab.app;
    let id = lab.id("SW1");
    let config = "\
hostname SW1
interface ethernet 1/1/1
 description uplink
interface ethernet 1/1/2
 description desk 12
interface ethernet 1/1/3
interface vlan 99
 ip address 10.0.0.2 255.255.255.0
router ospf 1
 passive-interface ethernet 1/1/2
";
    prints(&lab, config);
    for header in [
        "interface ethernet 1/1/2",
        "interface ethernet1/1/2",
        "interface eth 1/1/2",
        "INTERFACE Ethernet 1/1/2",
    ] {
        // Capitals in the word `interface` itself are refused, by their own
        // rule.
        let header = header.replace("INTERFACE", "interface");
        let change = typed(app, &id, &[&header, "description desk 14"]).await;
        assert_eq!(
            commands(&change),
            ["interface ethernet 1/1/2", "description desk 14"],
            "{header}"
        );
        assert_eq!(
            rollback(&change),
            ["interface ethernet 1/1/2", "description desk 12", "exit"],
            "{header}"
        );
    }
    let change = typed(
        app,
        &id,
        &[
            "interface range eth1/1/2 - 3",
            "shutdown",
            "exit",
            "interface vlan100",
            "description new",
            "exit",
            "router ospf 1",
            "passive-interface eth1/1/3",
            "no passive-interface eth1/1/2",
        ],
    )
    .await;
    assert_eq!(
        commands(&change),
        [
            "interface ethernet 1/1/2",
            "shutdown",
            "interface ethernet 1/1/3",
            "shutdown",
            "exit",
            "interface vlan 100",
            "description new",
            "exit",
            "router ospf 1",
            "passive-interface ethernet 1/1/3",
            "no passive-interface ethernet 1/1/2",
        ]
    );
    let back = rollback(&change);
    assert_eq!(takes_away(&back, config), None, "{back:?}");
    assert!(
        back.contains(&"no interface vlan 100".to_string()),
        "what the change makes, its way back removes: {back:?}"
    );
}

/// On a platform with a candidate configuration `commit` in the middle puts
/// half of a change into force before anything of it is checked, and `abort`
/// throws that half away.
#[tokio::test]
async fn a_commit_in_the_middle_of_a_change_is_no_configuration() {
    let lab = lab(&["SW1"]).await;
    let app = &lab.app;
    let id = lab.id("SW1");
    for (profile, config, first, pasted) in [
        (
            "cisco_xr",
            "hostname R1\n",
            "hostname R2",
            &[
                "commit",
                "commit confirmed 30",
                "commit label mine",
                "abort",
                "conf t",
            ][..],
        ),
        (
            "juniper_junos",
            "set system host-name R1\n",
            "set system host-name R2",
            &["commit", "commit and-quit", "configure exclusive"],
        ),
        (
            "cisco_nxos",
            "hostname R1\n",
            "hostname R2",
            &["copy running-config startup-config vdc-all", "copy r s"],
        ),
    ] {
        app.rpc("devices.update", json!({"id": id, "profile": profile}))
            .await
            .expect("profile");
        prints(&lab, config);
        for line in pasted {
            let error = refused(app, &id, &[first, line]).await;
            assert!(
                error.message.contains(line) && error.message.contains("leave it out"),
                "{profile}, {line}: {}",
                error.message
            );
        }
    }
}

/// What the way back is worked out from can hold a line no console takes: a
/// description a colleague gave the port over SNMP. It is said, and the rest
/// of the way back is sent all the same.
#[tokio::test]
async fn a_line_that_cannot_be_typed_does_not_keep_the_others_from_going_back() {
    let lab = lab(&["SW1"]).await;
    let app = &lab.app;
    let id = lab.id("SW1");
    let config = BASE_CONFIG.replace("desk 12", "caf\u{e9}");
    load(&lab, "SW1", &config);
    let change = typed(
        app,
        &id,
        &[
            "interface gi0/2",
            "description desk 14",
            "exit",
            "ntp server 192.0.2.1",
        ],
    )
    .await;
    let fake = lab.fake("SW1").clone();
    when_step(app, "apply", move || {
        // Not what was planned, so that the way back is worked out here.
        fake.with(|state| state.apply(&["ntp server 192.0.2.7"]).unwrap());
    });
    let change = apply(app, &change).await;
    assert_eq!(
        target_state(&change),
        "rollback_failed",
        "{}",
        story(&change)
    );
    let now = lab.fake("SW1").running_config();
    assert!(!now.contains("ntp server"), "{now}");
    says(
        &story(&change),
        &["cannot put this back on `SW1`", "description caf\u{e9}"],
    );
    assert!(
        error_of(&change).contains("caf\u{e9}"),
        "{}",
        error_of(&change)
    );
}
