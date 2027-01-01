//! A device writes a configuration in its own words: what was sent comes back
//! otherwise, or not at all, with lines nobody sent beside it. A right change
//! is not undone for that, and a wrong one is.

mod common;

use common::worded::{Bench, Section, Word, bench, word};
use common::*;
use serde_json::{Value, json};

const CONFIG: &str = "\
hostname SW1
enable secret 5 $1$mERr$hx5rVt7rPNoS4wqbXKX7m0
ip domain-name lab.example
ip http server
interface GigabitEthernet0/1
 description uplink
 switchport mode trunk
interface GigabitEthernet0/2
 description desk 12
 switchport mode access
interface GigabitEthernet0/3
 no switchport
 no ip address
interface Vlan1
 ip address 10.0.0.2 255.255.255.0
ip default-gateway 10.0.0.1
ip access-list extended WEB
 permit tcp any any eq 443
line con 0
 exec-timeout 5 0
line vty 0 4
 login local
 transport input telnet
";

fn without_a_switch() -> Value {
    json!({"guard_minutes": 0})
}

async fn changed(bench: &Bench, lines: &[&str]) -> Value {
    let change = planned(
        bench.app(),
        &bench.id,
        json!({"type": "lines", "lines": lines}),
        without_a_switch(),
    )
    .await;
    apply(bench.app(), &change).await
}

fn check(applied: &Value) -> Value {
    applied["targets"][0]["result"]["verification"]
        .as_array()
        .unwrap_or_else(|| panic!("no checks: {applied:#}"))
        .iter()
        .find(|check| check["name"] == "configuration")
        .expect("the configuration check")
        .clone()
}

/// The names the differences were given, without those that are elsewhere.
fn names(check: &Value) -> Vec<(String, String)> {
    check["notes"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|note| {
            (
                note["said"].as_str().unwrap().to_string(),
                note["line"].as_str().unwrap().to_string(),
            )
        })
        .collect()
}

/// One line a person types, and what the device makes of it.
struct Row {
    /// Lines of the configuration before, in place of `CONFIG`'s own.
    before: &'static [(&'static str, &'static str)],
    typed: &'static [&'static str],
    words: &'static [Word],
    /// Every name given to a difference.
    said: &'static [&'static str],
    /// What the device has to have afterwards.
    has: &'static [&'static str],
    /// The same lines again are nothing to do.
    converges: bool,
}

const ROW: Row = Row {
    before: &[],
    typed: &[],
    words: &[],
    said: &[],
    has: &[],
    converges: true,
};

const WORDED: &[&str] = &["worded"];
const DEFAULT: &[&str] = &["default"];
const ADDED: &[&str] = &["added"];

const ROWS: &[Row] = &[
    // --- a list of VLANs is one line
    Row {
        before: &[(
            "ip http server",
            "ip http server\nip dhcp snooping vlan 10,20",
        )],
        typed: &["ip dhcp snooping vlan 30"],
        words: &[
            Word {
                takes: &["ip dhcp snooping vlan"],
                ..word(
                    "",
                    "ip dhcp snooping vlan 30",
                    &["ip dhcp snooping vlan 10,20,30"],
                )
            },
            Word {
                takes: &["ip dhcp snooping vlan"],
                ..word(
                    "",
                    "no ip dhcp snooping vlan 30",
                    &["ip dhcp snooping vlan 10,20"],
                )
            },
        ],
        has: &["ip dhcp snooping vlan 10,20,30"],
        ..ROW
    },
    Row {
        before: &[(
            "ip http server",
            "ip http server\nspanning-tree vlan 1-9 priority 24576",
        )],
        typed: &["spanning-tree vlan 10 root primary"],
        words: &[
            Word {
                takes: &["spanning-tree vlan"],
                ..word(
                    "",
                    "spanning-tree vlan 10 root primary",
                    &["spanning-tree vlan 1-10 priority 24576"],
                )
            },
            Word {
                takes: &["spanning-tree vlan"],
                ..word(
                    "",
                    "no spanning-tree vlan 10 priority",
                    &["spanning-tree vlan 1-9 priority 24576"],
                )
            },
        ],
        said: WORDED,
        converges: false,
        ..ROW
    },
    Row {
        before: &[("ip http server", "ip http server\nip name-server 10.0.0.2")],
        typed: &["ip name-server 10.0.0.3"],
        words: &[
            Word {
                takes: &["ip name-server"],
                ..word(
                    "",
                    "ip name-server 10.0.0.3",
                    &["ip name-server 10.0.0.2 10.0.0.3"],
                )
            },
            Word {
                takes: &["ip name-server"],
                ..word(
                    "",
                    "no ip name-server 10.0.0.3",
                    &["ip name-server 10.0.0.2"],
                )
            },
        ],
        has: &["ip name-server 10.0.0.2 10.0.0.3"],
        ..ROW
    },
    // --- one line that becomes many
    Row {
        typed: &["snmp-server enable traps"],
        words: &[word(
            "",
            "snmp-server enable traps",
            &[
                "snmp-server enable traps snmp authentication linkdown linkup coldstart warmstart",
                "snmp-server enable traps config",
                "snmp-server enable traps vlancreate",
            ],
        )],
        said: WORDED,
        converges: false,
        ..ROW
    },
    Row {
        typed: &["errdisable recovery cause all"],
        words: &[word(
            "",
            "errdisable recovery cause all",
            &[
                "errdisable recovery cause udld",
                "errdisable recovery cause bpduguard",
            ],
        )],
        said: WORDED,
        converges: false,
        ..ROW
    },
    // --- a banner on lines of its own
    Row {
        typed: &["banner login ^C", "Keep out", "^C"],
        has: &["banner login ^C", "Keep out", "^C"],
        ..ROW
    },
    // --- what the remedies of the compliance rules send
    Row {
        before: &[(
            "ip http server",
            "ip http server\nusername helpdesk password cisco\nno service password-encryption",
        )],
        typed: &["service password-encryption"],
        words: &[
            Word {
                takes: &["no service password-encryption", "username helpdesk"],
                ..word(
                    "",
                    "service password-encryption",
                    &[
                        "service password-encryption",
                        "username helpdesk password 7 02050D480809",
                    ],
                )
            },
            Word {
                takes: &["username helpdesk"],
                ..word(
                    "",
                    "username helpdesk password cisco",
                    &["username helpdesk password cisco"],
                )
            },
            Word {
                takes: &["service password-encryption"],
                ..word(
                    "",
                    "no service password-encryption",
                    &["no service password-encryption"],
                )
            },
        ],
        said: WORDED,
        ..ROW
    },
    Row {
        typed: &["ip ssh version 2", "line vty 0 4", "transport input ssh"],
        ..ROW
    },
    // --- a setting there is one of, whether Nocturne's list has it or not
    Row {
        before: &[(
            " description desk 12",
            " description desk 12\n delay-of-something 5",
        )],
        typed: &["interface Gi0/2", "delay-of-something 9"],
        words: &[
            Word {
                takes: &["delay-of-something"],
                ..word(
                    "interface ",
                    "delay-of-something 9",
                    &["delay-of-something 9"],
                )
            },
            Word {
                takes: &["delay-of-something"],
                ..word(
                    "interface ",
                    "delay-of-something 5",
                    &["delay-of-something 5"],
                )
            },
        ],
        said: WORDED,
        ..ROW
    },
    // --- secrets
    Row {
        typed: &["enable secret Winter-27"],
        words: &[word(
            "",
            "enable secret Winter-27",
            &["enable secret 9 $9$2MJBozw/9R3UsU$2lFhcKvpghcyw8deP25GOfyZaagyUOGBymkryvOdfo6"],
        )],
        said: WORDED,
        converges: false,
        ..ROW
    },
    Row {
        typed: &["username helpdesk privilege 1 secret Winter-27"],
        words: &[word(
            "",
            "username helpdesk privilege 1 secret Winter-27",
            &["username helpdesk secret 5 $1$w1Jm$bCt7eJNv.CjWPwyfWcobP0"],
        )],
        said: WORDED,
        converges: false,
        ..ROW
    },
    // With `service password-encryption` in force: type 7 can be read, and is.
    Row {
        typed: &["username helpdesk password cisco"],
        words: &[word(
            "",
            "username helpdesk password cisco",
            &["username helpdesk password 7 02050D480809"],
        )],
        said: WORDED,
        ..ROW
    },
    // --- the negative itself is printed
    Row {
        typed: &["no ip http server"],
        has: &["no ip http server"],
        ..ROW
    },
    Row {
        before: &[("ip http server", "no ip http server")],
        typed: &["ip http server"],
        has: &["ip http server"],
        ..ROW
    },
    Row {
        typed: &["no logging console"],
        has: &["no logging console"],
        ..ROW
    },
    Row {
        typed: &["no ip domain-lookup"],
        has: &["no ip domain-lookup"],
        ..ROW
    },
    Row {
        typed: &["no ip domain lookup"],
        words: &[word("", "no ip domain lookup", &["no ip domain-lookup"])],
        said: WORDED,
        has: &["no ip domain-lookup"],
        ..ROW
    },
    Row {
        typed: &["interface Vlan1", "no ip proxy-arp", "no ip redirects"],
        has: &[" no ip proxy-arp", " no ip redirects"],
        ..ROW
    },
    // Seen by a tester: always rolled back before.
    Row {
        typed: &["interface Gi0/3", "ip address 10.3.0.1 255.255.255.0"],
        has: &[" no switchport", " ip address 10.3.0.1 255.255.255.0"],
        ..ROW
    },
    Row {
        typed: &["interface Gi0/3", "switchport", "switchport mode access"],
        words: &[Word {
            takes: &["no switchport", "no ip address"],
            ..word("interface ", "switchport", &[])
        }],
        said: &["worded"],
        has: &[" switchport mode access"],
        ..ROW
    },
    Row {
        typed: &[
            "interface Gi0/2",
            "no switchport",
            "ip address 10.4.0.1 255.255.255.0",
        ],
        words: &[
            Word {
                takes: &["switchport"],
                ..word(
                    "interface ",
                    "no switchport",
                    &["no switchport", "no ip address"],
                )
            },
            Word {
                takes: &["no switchport", "no ip address", "ip address"],
                ..word("interface ", "switchport", &[])
            },
        ],
        has: &[" no switchport", " ip address 10.4.0.1 255.255.255.0"],
        ..ROW
    },
    // --- nothing is printed: it is the default
    Row {
        typed: &["interface Gi0/2", "speed auto", "mtu 1500"],
        words: &[
            word("interface ", "speed auto", &[]),
            word("interface ", "mtu 1500", &[]),
        ],
        said: &[],
        ..ROW
    },
    Row {
        before: &[(
            " description desk 12",
            " description desk 12\n speed 100\n mtu 9000",
        )],
        typed: &["interface Gi0/2", "speed auto", "mtu 1500"],
        words: &[
            word("interface ", "speed auto", &[]),
            word("interface ", "mtu 1500", &[]),
        ],
        said: &["default", "default"],
        ..ROW
    },
    Row {
        before: &[(
            " switchport mode access",
            " switchport mode access\n switchport access vlan 30",
        )],
        typed: &["interface Gi0/2", "switchport access vlan 1"],
        words: &[word("interface ", "switchport access vlan 1", &[])],
        said: DEFAULT,
        ..ROW
    },
    Row {
        typed: &["line con 0", "exec-timeout 10 0"],
        words: &[word("line ", "exec-timeout 10 0", &[])],
        said: DEFAULT,
        ..ROW
    },
    Row {
        before: &[(
            "ip default-gateway 10.0.0.1",
            "ip default-gateway 10.0.0.1\nlogging trap debugging",
        )],
        typed: &["logging trap informational"],
        words: &[word("", "logging trap informational", &[])],
        said: DEFAULT,
        ..ROW
    },
    Row {
        before: &[(
            " description desk 12",
            " description desk 12\n power inline never",
        )],
        typed: &["interface Gi0/2", "power inline auto"],
        words: &[word("interface ", "power inline auto", &[])],
        said: DEFAULT,
        ..ROW
    },
    // --- arguments completed or written otherwise
    Row {
        typed: &["line vty 0 4", "exec-timeout 5"],
        words: &[word("line ", "exec-timeout 5", &["exec-timeout 5 0"])],
        said: WORDED,
        has: &[" exec-timeout 5 0"],
        ..ROW
    },
    Row {
        typed: &["clock timezone EET 2"],
        words: &[word(
            "",
            "clock timezone EET 2",
            &["clock timezone EET 2 0"],
        )],
        said: WORDED,
        ..ROW
    },
    Row {
        typed: &["interface Gi0/2", "storm-control broadcast level 10"],
        words: &[word(
            "interface ",
            "storm-control broadcast level 10",
            &["storm-control broadcast level 10.00"],
        )],
        said: WORDED,
        ..ROW
    },
    Row {
        typed: &["interface Gi0/2", "spanning-tree portfast"],
        words: &[word(
            "interface ",
            "spanning-tree portfast",
            &["spanning-tree portfast edge"],
        )],
        said: WORDED,
        ..ROW
    },
    Row {
        typed: &["interface Gi0/2", "spanning-tree portfast edge"],
        words: &[word(
            "interface ",
            "spanning-tree portfast edge",
            &["spanning-tree portfast"],
        )],
        said: WORDED,
        ..ROW
    },
    Row {
        typed: &["snmp-server community Kiosk ro"],
        words: &[word(
            "",
            "snmp-server community Kiosk ro",
            &["snmp-server community Kiosk RO"],
        )],
        said: WORDED,
        ..ROW
    },
    Row {
        typed: &["logging 10.1.1.1"],
        words: &[word("", "logging 10.1.1.1", &["logging host 10.1.1.1"])],
        said: WORDED,
        ..ROW
    },
    Row {
        typed: &["ip domain name corp.example"],
        words: &[Word {
            takes: &["ip domain-name"],
            ..word(
                "",
                "ip domain name corp.example",
                &["ip domain-name corp.example"],
            )
        }],
        said: WORDED,
        ..ROW
    },
    Row {
        typed: &["banner motd #Keep out#"],
        words: &[word(
            "",
            "banner motd #Keep out#",
            &["banner motd ^CKeep out^C"],
        )],
        said: WORDED,
        ..ROW
    },
    Row {
        typed: &["spanning-tree vlan 10 root primary"],
        words: &[word(
            "",
            "spanning-tree vlan 10 root primary",
            &["spanning-tree vlan 10 priority 24576"],
        )],
        said: WORDED,
        converges: false,
        ..ROW
    },
    // --- access lists and pools
    Row {
        typed: &[
            "ip access-list extended WEB",
            "permit tcp any any eq 80",
            "permit tcp any any eq 23",
        ],
        words: &[
            word(
                "ip access-list ",
                "permit tcp any any eq 80",
                &["permit tcp any any eq www"],
            ),
            word(
                "ip access-list ",
                "permit tcp any any eq 23",
                &["permit tcp any any eq telnet"],
            ),
        ],
        said: &["worded", "worded"],
        ..ROW
    },
    Row {
        before: &[(
            " permit tcp any any eq 443",
            " 10 permit tcp any any eq 443",
        )],
        typed: &["ip access-list extended WEB", "permit tcp any any eq 80"],
        words: &[word(
            "ip access-list ",
            "permit tcp any any eq 80",
            &["20 permit tcp any any eq www"],
        )],
        said: WORDED,
        ..ROW
    },
    Row {
        typed: &["ip access-list standard STAFF", "permit host 10.1.1.1"],
        words: &[word(
            "ip access-list ",
            "permit host 10.1.1.1",
            &["permit 10.1.1.1"],
        )],
        said: WORDED,
        ..ROW
    },
    Row {
        typed: &["ip dhcp pool DESKS", "network 10.9.0.0 /24"],
        words: &[word(
            "ip dhcp pool ",
            "network 10.9.0.0 /24",
            &["network 10.9.0.0 255.255.255.0"],
        )],
        said: WORDED,
        ..ROW
    },
    Row {
        typed: &["router ospf 1", "network 10.0.0.0 0.0.0.255 area 0.0.0.0"],
        words: &[word(
            "router ",
            "network 10.0.0.0 0.0.0.255 area 0.0.0.0",
            &["network 10.0.0.0 0.0.0.255 area 0"],
        )],
        said: WORDED,
        ..ROW
    },
    // --- what the device adds by itself
    Row {
        typed: &["interface Vlan10"],
        words: &[Word {
            brings: &[("here", "no ip address")],
            ..word("", "interface Vlan10", &[])
        }],
        said: ADDED,
        has: &["interface Vlan10", " no ip address"],
        ..ROW
    },
    Row {
        typed: &["interface Gi0/2", "channel-group 1 mode active"],
        words: &[Word {
            brings: &[("", "interface Port-channel1")],
            ..word(
                "interface ",
                "channel-group 1 mode active",
                &["channel-group 1 mode active"],
            )
        }],
        said: ADDED,
        has: &["interface Port-channel1"],
        ..ROW
    },
    Row {
        typed: &["aaa new-model"],
        words: &[Word {
            brings: &[("", "aaa session-id common")],
            ..word("", "aaa new-model", &["aaa new-model"])
        }],
        said: ADDED,
        has: &["aaa session-id common"],
        ..ROW
    },
];

/// Plan it, apply it, plan it again, take it back.
async fn there_and_back(row: &'static Row) {
    let mut config = CONFIG.to_string();
    for (old, new) in row.before {
        assert!(config.contains(old), "{old}");
        config = config.replace(old, new);
    }
    let bench = bench(&config, row.words).await;
    let before = bench.running();
    let context = format!("{:?} on\n{before}", row.typed);

    let applied = changed(&bench, row.typed).await;
    if applied["targets"][0]["result"].is_null() {
        panic!("nothing was applied: {applied:#}\n{context}");
    }
    let check = check(&applied);
    assert_eq!(
        target_state(&applied),
        "applied",
        "{check:#}\n{}\n{context}",
        story(&applied)
    );
    assert_eq!(check["ok"], true, "{check:#}\n{context}");
    let said: Vec<String> = names(&check).into_iter().map(|(said, _)| said).collect();
    assert_eq!(said, row.said, "{check:#}\n{context}");
    let after = bench.running();
    for line in row.has {
        assert!(
            after.lines().any(|held| held == *line),
            "`{line}` is not there:\n{after}\n{context}"
        );
    }

    // The same lines on a device that has them in its own words.
    let again = planned(
        bench.app(),
        &bench.id,
        json!({"type": "lines", "lines": row.typed}),
        without_a_switch(),
    )
    .await;
    assert_eq!(
        commands(&again).is_empty(),
        row.converges,
        "{:?}\n{context}",
        commands(&again)
    );

    // And back, from what the device has.
    if after == before {
        return;
    }
    let undo = undo_of(bench.app(), applied["id"].as_str().unwrap(), json!([])).await;
    let undone = apply(bench.app(), &undo).await;
    assert_eq!(
        target_state(&undone),
        "applied",
        "{}\n{context}",
        story(&undone)
    );
    assert_eq!(
        canonical(&bench.running()),
        canonical(&before),
        "{context}\nundone with {:?}",
        commands(&undo)
    );
}
#[tokio::test]
async fn every_line_a_device_writes_in_its_own_words_is_verified_and_comes_back_undone() {
    let mut wrong = Vec::new();
    for row in ROWS {
        // One after the other, and every one that is wrong is named.
        if tokio::spawn(there_and_back(row)).await.is_err() {
            wrong.push(row.typed);
        }
    }
    assert!(
        wrong.is_empty(),
        "{} of {}: {wrong:#?}",
        wrong.len(),
        ROWS.len()
    );
}

// ------------------------------------------------------- what is still wrong

/// Lines that are typed on a device that then has something else.
struct Wrong {
    what: &'static str,
    before: &'static [(&'static str, &'static str)],
    typed: &'static [&'static str],
    words: &'static [Word],
    /// What becomes of the configuration once the lines are typed.
    fault: fn(&mut Vec<Section>),
    /// A difference that has to be named.
    said: (&'static str, &'static str),
}

const WRONG: Wrong = Wrong {
    what: "",
    before: &[],
    typed: &[],
    words: &[],
    fault: |_| {},
    said: ("", ""),
};

fn replace(running: &mut [Section], old: &str, new: &str) {
    for section in running {
        for line in section.lines.iter_mut().chain([&mut section.line]) {
            if line == old {
                *line = new.to_string();
                return;
            }
        }
    }
    panic!("`{old}` is not there");
}

fn lose(running: &mut Vec<Section>, line: &str) {
    for section in running.iter_mut() {
        section.lines.retain(|held| held != line);
    }
    running.retain(|section| section.line != line);
}

const FAULTS: &[Wrong] = &[
    Wrong {
        what: "another value",
        typed: &["interface Gi0/2", "mtu 9000"],
        fault: |running| replace(running, "mtu 9000", "mtu 1500"),
        said: ("missing", "interface GigabitEthernet0/2 / mtu 9000"),
        ..WRONG
    },
    Wrong {
        what: "a secret that was not there and is not",
        before: &[("enable secret 5 $1$mERr$hx5rVt7rPNoS4wqbXKX7m0\n", "")],
        typed: &["enable secret Winter-27"],
        fault: |running| lose(running, "enable secret Winter-27"),
        said: ("missing", "enable secret <hidden>"),
        ..WRONG
    },
    Wrong {
        what: "the hash from before",
        typed: &["enable secret Winter-27"],
        fault: |running| {
            replace(
                running,
                "enable secret Winter-27",
                "enable secret 5 $1$mERr$hx5rVt7rPNoS4wqbXKX7m0",
            )
        },
        said: ("missing", "enable secret <hidden>"),
        ..WRONG
    },
    Wrong {
        what: "a password that can be read and is another",
        typed: &["username helpdesk password cisco"],
        words: &[word(
            "",
            "username helpdesk password cisco",
            // `nocturne`, by the cipher of type 7.
            &["username helpdesk password 7 14191D081811382521"],
        )],
        said: ("missing", "username helpdesk password <hidden>"),
        ..WRONG
    },
    Wrong {
        what: "the wrong section",
        typed: &["interface Gi0/2", "ip helper-address 10.0.0.9"],
        fault: |running| {
            lose(running, "ip helper-address 10.0.0.9");
            let other = running
                .iter_mut()
                .find(|section| section.line == "interface GigabitEthernet0/1")
                .unwrap();
            other.lines.push("ip helper-address 10.0.0.9".into());
        },
        said: (
            "missing",
            "interface GigabitEthernet0/2 / ip helper-address 10.0.0.9",
        ),
        ..WRONG
    },
    Wrong {
        what: "a remark cut short",
        typed: &[
            "ip access-list extended WEB",
            "remark the kiosks in the hall",
        ],
        words: &[word(
            "ip access-list ",
            "remark the kiosks in the hall",
            &["remark the kiosks"],
        )],
        said: (
            "missing",
            "ip access-list extended WEB / remark the kiosks in the hall",
        ),
        ..WRONG
    },
    Wrong {
        what: "the entries of a list in another order",
        typed: &["ip access-list extended WEB", "deny tcp any any"],
        fault: |running| {
            let list = running
                .iter_mut()
                .find(|section| section.line.starts_with("ip access-list "))
                .unwrap();
            list.lines.reverse();
        },
        said: ("missing", "ip access-list extended WEB / "),
        ..WRONG
    },
    Wrong {
        what: "something that should have gone",
        typed: &["interface Gi0/2", "no description"],
        fault: |running| {
            let port = running
                .iter_mut()
                .find(|section| section.line == "interface GigabitEthernet0/2")
                .unwrap();
            port.lines.insert(0, "description desk 12".into());
        },
        said: ("kept", "interface GigabitEthernet0/2 / description desk 12"),
        ..WRONG
    },
    Wrong {
        what: "something that should have stayed",
        typed: &["interface Gi0/2", "mtu 9000"],
        fault: |running| lose(running, "description uplink"),
        said: ("lost", "interface GigabitEthernet0/1 / description uplink"),
        ..WRONG
    },
    Wrong {
        what: "a default the device does not have",
        before: &[(" description desk 12", " description desk 12\n speed 100")],
        typed: &["interface Gi0/2", "speed auto"],
        fault: |running| replace(running, "speed auto", "speed 100"),
        said: ("missing", "interface GigabitEthernet0/2 / speed auto"),
        ..WRONG
    },
];

async fn is_undone(wrong: &'static Wrong) {
    let mut config = CONFIG.to_string();
    for (old, new) in wrong.before {
        assert!(config.contains(old), "{old}");
        config = config.replace(old, new);
    }
    let bench = bench(&config, wrong.words).await;
    let before = bench.running();
    let change = planned(
        bench.app(),
        &bench.id,
        json!({"type": "lines", "lines": wrong.typed}),
        without_a_switch(),
    )
    .await;
    bench.with(|state| state.fault = Some(Box::new(wrong.fault)));
    let applied = apply(bench.app(), &change).await;
    let check = check(&applied);
    let context = format!("{}\n{check:#}\n{}", wrong.what, story(&applied));
    assert_eq!(target_state(&applied), "rolled_back", "{context}");
    assert_eq!(check["ok"], false, "{context}");
    let (said, line) = wrong.said;
    assert!(
        names(&check)
            .iter()
            .any(|(name, held)| name == said && held.starts_with(line)),
        "`{line}` is not called {said}: {context}"
    );
    assert!(!check.to_string().contains("Winter-27"), "{context}");
    assert_eq!(
        canonical(&bench.running()),
        canonical(&before),
        "it is put back: {context}"
    );
}

#[tokio::test]
async fn what_the_device_does_not_have_as_it_was_sent_is_still_undone() {
    let mut not_undone = Vec::new();
    for wrong in FAULTS {
        if tokio::spawn(is_undone(wrong)).await.is_err() {
            not_undone.push(wrong.what);
        }
    }
    assert!(not_undone.is_empty(), "{not_undone:#?}");
}

#[tokio::test]
async fn a_default_nobody_confirms_is_a_line_that_is_missing() {
    const BEFORE: (&str, &str) = (" description desk 12", " description desk 12\n speed 100");
    let config = CONFIG.replace(BEFORE.0, BEFORE.1);
    let bench = bench(&config, &[word("interface ", "speed auto", &[])]).await;
    let before = bench.running();
    // An older release does not know the question.
    bench.with(|state| state.shows_defaults = false);
    let applied = changed(&bench, &["interface Gi0/2", "speed auto"]).await;
    assert_eq!(target_state(&applied), "rolled_back", "{}", story(&applied));
    assert_eq!(
        names(&check(&applied)),
        [(
            "missing".to_string(),
            "interface GigabitEthernet0/2 / speed auto".to_string()
        )]
    );
    assert_eq!(canonical(&bench.running()), canonical(&before));
}

// ---------------------------------------------------------------- at random

/// A tiny deterministic generator: the seed is printed with any failure.
struct Rng(u64);

impl Rng {
    fn below(&mut self, limit: usize) -> usize {
        // xorshift64*
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        (self.0.wrapping_mul(0x2545_f491_4f6c_dd1d) >> 33) as usize % limit
    }
}

/// Rows of the table that can be one change on `CONFIG`: none that needs
/// another configuration before it, and no two that type the same thing.
fn some_rows(rng: &mut Rng) -> Vec<&'static Row> {
    let mut left: Vec<&Row> = ROWS
        .iter()
        .filter(|row| row.before.is_empty() && !row.typed.contains(&"mtu 1500"))
        .collect();
    let mut rows: Vec<&Row> = Vec::new();
    let what = |row: &Row| -> Vec<String> {
        row.typed
            .iter()
            .map(|line| {
                let line = line.strip_prefix("no ").unwrap_or(line);
                line.split(' ').take(2).collect::<Vec<_>>().join(" ")
            })
            .filter(|line| !line.starts_with("interface "))
            .collect()
    };
    for _ in 0..5 {
        let row = left.remove(rng.below(left.len()));
        let port = |row: &Row| row.typed[0].contains("Gi0/2") || row.typed[0].contains("Gi0/3");
        let clash = rows.iter().any(|other| {
            what(other).iter().any(|line| what(row).contains(line))
                || port(other) && port(row) && other.typed[0] == row.typed[0]
        });
        if !clash {
            rows.push(row);
        }
    }
    rows
}

/// One line of the configuration is lost, another than it was, or in another
/// section. Nothing for one that says nothing wrong: a negation that is not
/// printed, a hash nobody can read, what the device brought itself.
fn something_wrong(rng: &mut Rng, running: &mut Vec<Section>, brought: &[&str]) -> Option<String> {
    let at = rng.below(running.len());
    let section = running[at].clone();
    let counts = |line: &str| {
        !line.starts_with("no ")
            && !line.contains('$')
            && !line.contains(" 7 ")
            && !brought.contains(&line)
    };
    let (how, sub) = (rng.below(3), section.lines.len());
    if sub == 0 {
        if !counts(&section.line) || section.line.starts_with("interface ") {
            return None;
        }
        running.remove(at);
        if how == 0 {
            return Some(format!("without `{}`", section.line));
        }
        let other = format!("{}7", section.line);
        running.push(Section {
            line: other.clone(),
            lines: Vec::new(),
        });
        return Some(format!("`{other}` for `{}`", section.line));
    }
    let line = section.lines[rng.below(sub)].clone();
    if !counts(&line) {
        return None;
    }
    running[at].lines.retain(|held| *held != line);
    match how {
        0 => Some(format!("without `{line}` in `{}`", section.line)),
        1 => {
            let other = format!("{line}7");
            running[at].lines.push(other.clone());
            Some(format!("`{other}` for `{line}` in `{}`", section.line))
        }
        _ => {
            let other = (0..running.len()).find(|other| {
                *other != at
                    && !running[*other].lines.is_empty()
                    && !running[*other].lines.contains(&line)
            })?;
            running[other].lines.push(line.clone());
            Some(format!("`{line}` in `{}`", running[other].line))
        }
    }
}

/// The property this is all for: whatever lines are sent, a device that keeps
/// them in its own words passes, and one line that is lost, changed or
/// misplaced, whichever it is, undoes the change.
#[tokio::test]
async fn lines_in_other_words_pass_and_one_line_that_is_wrong_does_not() {
    let mut rng = Rng(0x5eed_2027_0101_0001);
    let (mut passed, mut undone) = (0, 0);
    for round in 0..24 {
        let seed = rng.0;
        let rows = some_rows(&mut rng);
        let words: Vec<Word> = rows.iter().flat_map(|row| row.words).copied().collect();
        let brought: Vec<&str> = words
            .iter()
            .flat_map(|word| word.brings)
            .map(|(_, line)| *line)
            .collect();
        let mut typed: Vec<&str> = Vec::new();
        for row in &rows {
            typed.extend(row.typed);
            if row.typed.len() > 1 || row.typed[0].starts_with("interface ") {
                typed.push("exit");
            }
        }
        let bench = bench(CONFIG, &words).await;
        let before = bench.running();
        let change = planned(
            bench.app(),
            &bench.id,
            json!({"type": "lines", "lines": typed}),
            without_a_switch(),
        )
        .await;
        let wrong = std::sync::Arc::new(parking_lot::Mutex::new(None));
        if round % 2 == 1 {
            let (mut own, wrong, brought) = (Rng(rng.0 ^ 0xff), wrong.clone(), brought.clone());
            bench.with(|state| {
                state.fault = Some(Box::new(move |running| {
                    for _ in 0..50 {
                        let mut next = running.clone();
                        if let Some(what) = something_wrong(&mut own, &mut next, &brought) {
                            *running = next;
                            *wrong.lock() = Some(what);
                            return;
                        }
                    }
                }));
            });
        }
        let applied = apply(bench.app(), &change).await;
        let wrong = wrong.lock().clone();
        let context = format!(
            "round {round}, seed {seed:#x}: {typed:?}\n{wrong:?}\n{:#}\n{}",
            check(&applied),
            story(&applied)
        );
        if wrong.is_none() {
            assert_eq!(target_state(&applied), "applied", "{context}");
            passed += 1;
            continue;
        }
        assert_eq!(target_state(&applied), "rolled_back", "{context}");
        let (now, was) = (canonical(&bench.running()), canonical(&before));
        let gone: Vec<&String> = was.iter().filter(|line| !now.contains(line)).collect();
        assert!(gone.is_empty(), "{gone:#?} is not put back: {context}");
        // A line in a section it does not belong in was sent by nobody: it can
        // be a colleague's, so it is named and left alone.
        for line in now.iter().filter(|line| !was.contains(line)) {
            assert!(
                story(&applied).contains(&format!("sent by no line of this change: `{line}`")),
                "`{line}` is left without a word: {context}"
            );
        }
        undone += 1;
    }
    assert!(
        passed >= 12 && undone >= 10,
        "{passed} passed, {undone} undone"
    );
}
