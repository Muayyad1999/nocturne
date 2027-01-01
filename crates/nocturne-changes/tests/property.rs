//! The property the whole pipeline exists for: for two configurations A and
//! B, planning `Intended { B, exact }` on a device that has A and applying it
//! leaves the device with B — and undoing it leaves the device with A again.
//!
//! The configurations are small but randomly assembled from the things that
//! go wrong on real switches: VLANs that come and go, ports that change mode,
//! trunk allowed-VLAN lists that grow and shrink, static routes, NTP and
//! logging servers.

mod common;

use common::*;
use nocturne_drivers::hier::Syntax;
use nocturne_drivers::profile::ConfigSpec;
use serde_json::json;

/// A tiny deterministic generator: the seed is printed with any failure, so a
/// failing case can be replayed exactly.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        // xorshift64*
        let mut x = self.0;
        x ^= x >> 12;
        x ^= x << 25;
        x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }

    fn below(&mut self, limit: u64) -> u64 {
        self.next() % limit.max(1)
    }

    fn chance(&mut self, percent: u64) -> bool {
        self.below(100) < percent
    }

    fn pick<'a, T>(&mut self, from: &'a [T]) -> &'a T {
        &from[self.below(from.len() as u64) as usize]
    }
}

/// A small IOS configuration: a management SVI that never moves, a few
/// VLANs, three ports and a handful of global lines.
///
/// `snmp-server location` and the other global commands where setting a new
/// value *replaces* the old one are left out on purpose: the fake device in
/// `nocturne_app::testing` keeps both lines where a real IOS keeps one, so a
/// configuration containing them would be testing the fake, not the pipeline
/// (which correctly spots the difference and rolls the change back).
fn configuration(rng: &mut Rng) -> String {
    let mut out = String::from("hostname SW1\n");

    let mut vlans: Vec<u16> = vec![10];
    for vlan in [20u16, 30, 40, 50] {
        if rng.chance(60) {
            vlans.push(vlan);
        }
    }
    for vlan in &vlans {
        out.push_str(&format!("vlan {vlan}\n"));
        out.push_str(&format!(" name {}\n", rng.pick(&["users", "voice", "lab"])));
    }

    for port in 1..=3 {
        out.push_str(&format!("interface GigabitEthernet0/{port}\n"));
        if rng.chance(70) {
            out.push_str(&format!(
                " description {}\n",
                rng.pick(&["uplink", "desk 12", "printer", "ap"])
            ));
        }
        if rng.chance(45) {
            out.push_str(" switchport mode trunk\n");
            if rng.chance(75) {
                let allowed: Vec<String> = vlans
                    .iter()
                    .filter(|_| rng.chance(70))
                    .map(u16::to_string)
                    .collect();
                if !allowed.is_empty() {
                    out.push_str(&format!(
                        " switchport trunk allowed vlan {}\n",
                        allowed.join(",")
                    ));
                }
            }
        } else {
            out.push_str(" switchport mode access\n");
            out.push_str(&format!(" switchport access vlan {}\n", rng.pick(&vlans)));
            if rng.chance(40) {
                out.push_str(" spanning-tree portfast\n");
            }
        }
    }

    out.push_str("interface Vlan1\n ip address 10.0.0.2 255.255.255.0\n");
    out.push_str("ip default-gateway 10.0.0.1\n");
    for server in 1..=3u8 {
        if rng.chance(45) {
            out.push_str(&format!("ntp server 192.0.2.{server}\n"));
        }
    }
    if rng.chance(50) {
        out.push_str(&format!(
            "ip route 10.{}.0.0 255.255.255.0 10.0.0.1\n",
            rng.below(4) + 1
        ));
    }
    if rng.chance(40) {
        out.push_str(&format!("logging host 10.0.0.{}\n", rng.below(5) + 20));
    }
    out.push_str("line vty 0 4\n transport input ssh\n");
    out
}

/// "Nothing left to do to turn `actual` into `wanted`" — the engine's own
/// definition of two configurations being the same.
fn equals(actual: &str, wanted: &str) -> Result<(), Vec<String>> {
    let engine = ConfigSpec {
        syntax: Syntax::Ios,
        ..ConfigSpec::default()
    };
    let remaining = engine.remediate(actual, wanted);
    if remaining.commands.is_empty() {
        Ok(())
    } else {
        Err(remaining.commands)
    }
}

#[tokio::test]
async fn planning_an_intended_configuration_reaches_it_and_rolling_back_undoes_it() {
    let lab = lab(&["SW1"]).await;
    let app = &lab.app;
    let mut rng = Rng(0x5eed_1234_abcd_0001);

    for round in 0..12u32 {
        let seed = rng.0;
        let a = configuration(&mut rng);
        let b = configuration(&mut rng);
        let context = format!("round {round}, seed {seed:#x}\n--- A ---\n{a}\n--- B ---\n{b}");

        load(&lab, "SW1", &a);
        let change = planned(
            app,
            &lab.id("SW1"),
            json!({"type": "intended", "config": b, "exact": true}),
            json!({"guard_minutes": 0}),
        )
        .await;

        // The plan's own rollback must put the prediction back where it started.
        let predicted = {
            let (tree, report) = nocturne_changes::plan::predict(
                &a,
                &commands(&change)
                    .iter()
                    .map(String::to_string)
                    .collect::<Vec<_>>(),
                Syntax::Ios,
            );
            assert!(
                report.supported && report.unmodelled.is_empty(),
                "{context}"
            );
            tree.render()
        };
        equals(&predicted, &b).unwrap_or_else(|left| {
            panic!("the prediction is not B ({left:?})\n{context}");
        });
        let (undone, _) =
            nocturne_changes::plan::predict(&predicted, &rollback(&change), Syntax::Ios);
        equals(&undone.render(), &a).unwrap_or_else(|left| {
            panic!("the plan's rollback does not restore A ({left:?})\n{context}");
        });

        // Now do it for real.
        let applied = apply(app, &change).await;
        assert_eq!(
            target_state(&applied),
            "applied",
            "{:?}\n{context}",
            applied["targets"][0]["result"]["error"]
        );
        let on_device = lab.fake("SW1").running_config();
        equals(&on_device, &b).unwrap_or_else(|left| {
            panic!("the device is not B after the change ({left:?})\n{context}\n--- device ---\n{on_device}");
        });

        // …and undo it: the undo is planned from the device and applied
        // like any change.
        let asked = app
            .rpc("changes.rollback", json!({"id": change["id"]}))
            .await
            .unwrap_or_else(|err| panic!("{err}\n{context}"));
        finish(app, &asked).await;
        let undo = app
            .rpc("changes.get", json!({"id": asked["change"]["id"]}))
            .await
            .unwrap();
        let undone = apply(app, &undo).await;
        assert_eq!(
            target_state(&undone),
            "applied",
            "{:?}\n{context}",
            undone["targets"][0]["result"]["error"]
        );
        let rolled_back = app
            .rpc("changes.get", json!({"id": change["id"]}))
            .await
            .unwrap();
        assert_eq!(target_state(&rolled_back), "rolled_back", "{context}");
        let on_device = lab.fake("SW1").running_config();
        equals(&on_device, &a).unwrap_or_else(|left| {
            panic!("the device is not A after the rollback ({left:?})\n{context}\n--- device ---\n{on_device}");
        });
    }
}

/// What a generated device calls its things: the ports of one maker, and the
/// capitals that maker prints.
struct Style {
    port: &'static str,
    channel: &'static str,
    vlan: &'static str,
}

const STYLES: [Style; 3] = [
    Style {
        port: "GigabitEthernet0/",
        channel: "Port-channel",
        vlan: "Vlan",
    },
    // NX-OS.
    Style {
        port: "Ethernet1/",
        channel: "port-channel",
        vlan: "Vlan",
    },
    // EOS.
    Style {
        port: "Ethernet",
        channel: "Port-Channel",
        vlan: "Vlan",
    },
];

/// An interface the way somebody might type it: cut to two letters, in other
/// capitals, with a blank, with a nought in front.
fn another_name(name: &str, rng: &mut Rng) -> String {
    let (kind, number) = nocturne_drivers::ifname::split(name);
    let kind = match rng.below(4) {
        0 => kind.to_string(),
        1 => kind.to_ascii_lowercase(),
        2 => kind[..2].to_ascii_lowercase(),
        _ => kind[..2].to_string(),
    };
    let (module, last) = match number.rsplit_once('/') {
        Some((module, last)) => (format!("{module}/"), last),
        None => (String::new(), number),
    };
    let nought = if rng.chance(20) { "0" } else { "" };
    let blank = if rng.chance(40) { " " } else { "" };
    format!("{kind}{blank}{module}{nought}{last}")
}

/// A line of `typed` in other words: `{X}` is an interface, `<a|b>` is one
/// thing said in the way the device prints it, or in another.
fn spelled(line: &str, in_other_words: bool, rng: &mut Rng) -> String {
    let mut out = String::new();
    let mut rest = line;
    while let Some(at) = rest.find(['{', '<']) {
        out.push_str(&rest[..at]);
        let end = at + rest[at..].find(['}', '>']).expect("closed");
        let inner = &rest[at + 1..end];
        if rest[at..].starts_with('{') {
            out.push_str(&if in_other_words {
                another_name(inner, rng)
            } else {
                inner.to_string()
            });
        } else {
            let words: Vec<&str> = inner.split('|').collect();
            out.push_str(if in_other_words {
                rng.pick(&words)
            } else {
                words[0]
            });
        }
        rest = &rest[end + 1..];
    }
    out.push_str(rest);
    if in_other_words && rng.chance(30) {
        out = out.replacen(' ', "  ", 1);
    }
    out
}

/// A change that only spells differently is the same change: the same lines
/// are sent, and the hash, the risk, the protected resources, the dead-man
/// switch and the way back are the same.
#[tokio::test]
async fn a_change_is_the_same_however_its_ports_and_sections_are_spelled() {
    let lab = lab(&["SW1"]).await;
    let app = &lab.app;
    let mut rng = Rng(0x5eed_9876_4321_0007);

    for round in 0..45u32 {
        let seed = rng.0;
        let Style {
            port,
            channel,
            vlan,
        } = &STYLES[(round % 3) as usize];
        let ports = 3 + rng.below(4);
        let mut config = String::from("hostname SW1\nvlan 10\n name users\nvlan 20\n");
        config.push_str("class-map match-any VOICE\n match dscp ef\n");
        config.push_str(&format!("interface {channel}1\n switchport mode trunk\n"));
        for number in 1..=ports {
            config.push_str(&format!("interface {port}{number}\n"));
            if rng.chance(60) {
                config.push_str(" description desk 12\n");
            }
            config.push_str(rng.pick(&[
                " switchport mode trunk\n",
                " switchport access vlan 10\n",
                " shutdown\n",
                "",
            ]));
        }
        config.push_str(&format!(
            "interface {vlan}1\n ip address 10.0.0.2 255.255.255.0\ninterface {vlan}99\n description management\n"
        ));
        config.push_str(&format!(
            "router ospf 1\n passive-interface {vlan}99\n network 10.0.0.0 0.0.0.255 area 0\n"
        ));
        config.push_str(&format!("ip route 10.9.0.0 255.255.0.0 {port}1\n"));
        config.push_str("ip access-list extended WEB\n permit tcp any any eq www\n");
        config.push_str("route-map OUT permit 10\n match ip address WEB\n");
        config.push_str("line con 0\nline vty 0 4\n transport input ssh\nline vty 5 15\n");

        // What is done to it: each a list of lines, the sections closed.
        let some = format!("{{{port}{}}}", 1 + rng.below(ports));
        let every: Vec<String> = vec![
            format!("interface {some}\n description to gi0/1, desk 14\n exit"),
            format!("interface {some}\n shutdown\n exit"),
            format!("interface {some}\n no description\n exit"),
            format!("interface {{{vlan}99}}\n description core\n exit"),
            format!("interface {{{vlan}1}}\n no ip address 10.0.0.2 255.255.255.0\n exit"),
            format!("interface {{{vlan}30}}\n ip address 10.0.30.1 255.255.255.0\n exit"),
            format!("interface {{{channel}1}}\n switchport trunk allowed vlan 10\n exit"),
            format!("interface {{{port}1.10}}\n encapsulation dot1Q 10\n exit"),
            format!("no interface {{{vlan}99}}"),
            format!("default interface {some}"),
            "vlan <10|010|0010>\n name clerks\n exit".into(),
            "vlan <30|030>\n name printers\n exit".into(),
            "no vlan <20|020>".into(),
            format!("router ospf <1|01>\n passive-interface {some}\n exit"),
            format!("router ospf <1|001>\n no passive-interface {{{vlan}99}}\n exit"),
            "no router ospf <1|01>".into(),
            format!("ip route 10.8.0.0 255.255.0.0 {some}"),
            format!("no ip route 10.9.0.0 255.255.0.0 {{{port}1}}"),
            format!("ip radius source-interface {{{vlan}99}}"),
            format!("monitor session 1 source interface {some}"),
            "ip access-list <extended WEB|WEB>\n permit tcp any any eq 443\n exit".into(),
            "class-map <match-any VOICE|VOICE>\n match dscp cs5\n exit".into(),
            "route-map OUT< permit 10|| permit 010| permit>\n match tag 7\n exit".into(),
            "line <con|console> 0\n logging synchronous\n exit".into(),
            "line vty <0 4|00 04>\n exec-timeout 5 0\n exit".into(),
        ];
        let change: Vec<&String> = (0..1 + rng.below(3)).map(|_| rng.pick(&every)).collect();
        let text = |in_other_words: bool, rng: &mut Rng| -> Vec<String> {
            change
                .iter()
                .flat_map(|part| part.lines())
                .map(|line| spelled(line, in_other_words, rng))
                .collect()
        };

        lab.fake("SW1").with(|state| {
            state
                .outputs
                .insert("show running-config".into(), config.clone())
        });
        let plan = async |lines: &[String]| {
            app.rpc(
                "changes.preview",
                json!({"device_id": lab.id("SW1"), "intent": {"type": "lines", "lines": lines}}),
            )
            .await
        };
        let plain = text(false, &mut rng);
        let expected = plan(&plain).await;
        for _ in 0..3 {
            let other = text(true, &mut rng);
            let context = format!(
                "round {round}, seed {seed:#x}\n--- typed ---\n{}\n--- as the device writes it ---\n{}\n--- device ---\n{config}",
                other.join("\n"),
                plain.join("\n")
            );
            let (expected, got) = match (&expected, plan(&other).await) {
                (Ok(expected), Ok(got)) => (expected, got),
                // Two parts of one change can contradict each other.
                (Err(expected), Err(got)) if expected.code == got.code => continue,
                (expected, got) => panic!("{expected:?}\n{got:?}\n{context}"),
            };
            for part in [
                "commands",
                "rollback",
                "plan_hash",
                "predicted_sha256",
                "risk",
                "protected_hits",
                "guard",
                "diff",
                "warnings",
            ] {
                assert_eq!(got[part], expected[part], "{part}: {context}");
            }
        }
    }
}
