// TEMPORARY: verifier's probe, never committed.
use std::time::Instant;
use nocturne_drivers::hier::{self, ConfigTree, Syntax};
use nocturne_netsim::Lab;

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        let mut x = self.0;
        x ^= x >> 12; x ^= x << 25; x ^= x >> 27;
        self.0 = x;
        x.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }
    fn below(&mut self, n: u64) -> u64 { self.next() % n.max(1) }
    fn chance(&mut self, p: u64) -> bool { self.below(100) < p }
}

fn lines(t: &str) -> std::collections::BTreeSet<String> {
    let mut out = std::collections::BTreeSet::new();
    let mut sec = String::new();
    for l in ConfigTree::parse(t, Syntax::Ios).render().lines() {
        if l.starts_with(' ') { out.insert(format!("{sec} / {}", l.trim())); } else { sec = l.to_string(); out.insert(l.to_string()); }
    }
    out
}

fn vlans(rng: &mut Rng) -> String {
    let names = ["A", "B", "C", "D", "E", "VLAN30", "x-y"];
    let mut out = String::from("vtp mode transparent\n");
    for v in [10, 20, 30, 40, 50] {
        if !rng.chance(70) { continue; }
        out.push_str(&format!("vlan {v}\n"));
        if rng.chance(65) { out.push_str(&format!(" name {}\n", names[rng.below(7) as usize])); }
        if rng.chance(20) { out.push_str(" state suspend\n"); }
        if rng.chance(20) { out.push_str(" shutdown\n"); }
        out.push_str("exit\n");
    }
    out
}

fn with(config: &str) -> Option<(Lab, nocturne_netsim::NodeId)> {
    let mut lab = Lab::new("probe");
    let n = lab.add_node("switch", Some("S1"), 0.0, 0.0).unwrap();
    let l: Vec<String> = config.lines().map(str::to_string).collect();
    let o = lab.configure(n, &l).unwrap();
    o.lines.iter().all(|l| !l.error).then_some((lab, n))
}

#[test]
fn vlan_pairs() {
    let mut rng = Rng(0xabc_1234_77);
    let (mut done, mut bad) = (0, 0);
    while done < 800 {
        let (a, b) = (vlans(&mut rng), vlans(&mut rng));
        let (Some((mut lab, n)), Some((lab2, n2))) = (with(&a), with(&b)) else { continue };
        done += 1;
        let (ra, rb) = (lab.running_config(n).unwrap(), lab2.running_config(n2).unwrap());
        for (from, to) in [(&ra, &rb), (&rb, &ra)] {
            let c = hier::remediate(from, to, Syntax::Ios).commands;
            let mut p = ConfigTree::parse(from, Syntax::Ios);
            p.apply(&c, Syntax::Ios);
            let o = lab.configure(n, &c).unwrap();
            let refused: Vec<_> = o.lines.iter().filter(|l| l.error).map(|l| l.output.clone()).collect();
            let now = lab.running_config(n).unwrap();
            if !refused.is_empty() || lines(&now) != lines(to) || lines(&p.render()) != lines(to) {
                bad += 1;
                if bad < 6 { println!("BAD refused={refused:?}\nFROM\n{}\nTO\n{}\nCMDS {c:#?}\nmissing {:?} extra {:?} predicted-ok {}", 
                    from.lines().filter(|l| l.contains("vlan ")||l.starts_with(" name")||l.contains("state")).collect::<Vec<_>>().join("\n"),
                    to.lines().filter(|l| l.contains("vlan ")||l.starts_with(" name")||l.contains("state")).collect::<Vec<_>>().join("\n"),
                    lines(to).difference(&lines(&now)).collect::<Vec<_>>(), lines(&now).difference(&lines(to)).collect::<Vec<_>>(), lines(&p.render()) == lines(to)); }
                break;
            }
        }
    }
    println!("vlan pairs {done} bad {bad}");
}

fn big(ports: usize, text: &str) -> String {
    let mut s = String::from("version 15.2\nhostname BIG\n");
    for p in 0..ports {
        s.push_str(&format!("interface GigabitEthernet{}/0/{}\n description {text} {p}\n switchport access vlan {}\n switchport mode access\n switchport voice vlan 200\n ip access-group {text} in\n speed 100\n spanning-tree portfast\n spanning-tree bpduguard enable\n storm-control broadcast level 5\n ip dhcp snooping limit rate 10{}\n!\n", p/48+1, p%48+1, 10 + p % 50, if text == "old" { "" } else { "0" }));
    }
    s
}

#[test]
fn how_long_for_a_big_switch() {
    for ports in [100, 400, 800] {
        let (a, b) = (big(ports, "old"), big(ports, "new"));
        let t = Instant::now();
        let c = hier::remediate(&a, &b, Syntax::Ios).commands;
        let t1 = t.elapsed();
        let t = Instant::now();
        let r = hier::qos_room_first(&a, &c).is_some();
        let t2 = t.elapsed();
        let t = Instant::now();
        let r2 = hier::qos_over_on_the_way(&a, &c).is_some();
        let t3 = t.elapsed();
        let t = Instant::now();
        let r3 = hier::qos_refusal(&a, &c).is_some();
        let t4 = t.elapsed();
        println!("{ports} ports, {} commands: remediate {t1:?} room_first {t2:?} {r} over {t3:?} {r2} refusal {t4:?} {r3}", c.len());
    }
}

#[test]
fn hostile_configurations() {
    let mut rng = Rng(0x99_1234_77);
    let heads = ["policy-map P", "policy-map Q", "policy-map R", "class-map match-any C", "class-map D", "class-map", "policy-map", "vlan 10,20-22", "vlan 1-4094", "vlan 4095", "vlan 30", "vlan 20-10", "interface Gi0/1", "interface Gi0/2", "vtp mode server", "no vlan 20", "no policy-map P", "no class-map C", "control-plane", "no", "no ", "default vlan 20", "exit", "end", "interface"];
    let subs = ["class C", "class D", "class class-default", "class", "no class C", "service-policy P", "service-policy Q", "service-policy output P", "service-policy input Q", "service-policy", "no service-policy P", "bandwidth percent 18446744073709551615", "bandwidth 18446744073709551615", "priority percent 99", "priority", "bandwidth", "bandwidth percent 60", "bandwidth 99999999999999999999999", "shape average 18446744073709551615", "shape average 0", "speed 18446744073709551615", "bandwidth 1", "name A", "name VLAN0030", "state active", "state suspend", "shutdown", "match dscp ef", "match dscp", "no name", "no bandwidth", "no shape average 0", "\u{fc}n\u{ef}"];
    let gen_one = |rng: &mut Rng| {
        let mut s = String::new();
        for _ in 0..rng.below(14) {
            s.push_str(heads[rng.below(heads.len() as u64) as usize]); s.push('\n');
            for _ in 0..rng.below(7) {
                s.push_str(&" ".repeat(1 + rng.below(3) as usize));
                s.push_str(subs[rng.below(subs.len() as u64) as usize]); s.push('\n');
            }
        }
        s
    };
    let mut worst = std::time::Duration::ZERO;
    for i in 0..400 {
        let (a, b) = (gen_one(&mut rng), gen_one(&mut rng));
        let t = Instant::now();
        let c = hier::remediate(&a, &b, Syntax::Ios).commands;
        let typed: Vec<String> = b.lines().map(|l| l.trim().to_string()).collect();
        let t0 = t.elapsed();
        for cmds in [&c, &typed] {
            let _ = hier::qos_room_first(&a, cmds);
            let _ = hier::qos_over_on_the_way(&a, cmds);
            let _ = hier::qos_refusal(&a, cmds);
            let mut t = ConfigTree::parse(&a, Syntax::Ios);
            t.apply(cmds, Syntax::Ios);
            let _ = t.qos_short();
        }
        let e = t.elapsed();
        if e > worst { worst = e; println!("round {i}: {e:?}, remediate {t0:?}, {} commands", c.len()); }
    }
}
