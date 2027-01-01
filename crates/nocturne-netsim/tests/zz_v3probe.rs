mod common;
use common::radio::set;
use common::{SECOND, exec};
use nocturne_netsim::{Lab, LabSpec, NodeId, NodeSpec};

fn started(config: &str) -> (Lab, NodeId) {
    let file = LabSpec {
        nodes: vec![NodeSpec { name: "R".into(), model: "radio-bridge".into(), startup_config: Some(config.into()), ..NodeSpec::default() }],
        ..LabSpec::default()
    };
    let lab = Lab::from_spec(&file).unwrap();
    let n = lab.node_by_name("R").unwrap();
    (lab, n)
}
struct R(u64);
impl R { fn n(&mut self, m: usize) -> usize { self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407); ((self.0 >> 33) as usize) % m } }

fn run(pool: &[&str], seeds: u64, label: &str) {
    let mut bad = 0;
    for seed in 0..seeds {
        let mut r = R(seed * 7919 + 13);
        let mut lines = vec![];
        for _ in 0..r.n(9) { lines.push(pool[r.n(pool.len())]); }
        let text = lines.join("\n") + if r.n(2) == 0 { "\n" } else { "" };
        let (mut lab, node) = started(&text);
        for step in 0..1 + r.n(5) {
            match r.n(6) {
                0 => set(&mut lab, node, &["tx-power 9"]),
                1 => { exec(&mut lab, node, "schedule add g startup interval 9 run \"log mark \\\"new\\\"\""); }
                2 => { exec(&mut lab, node, "schedule remove g"); }
                3 => { exec(&mut lab, node, "schedule add h startup interval 7 run \"schedule remove h; radio do0 set tx-power 5; log mark \\\"h\\\"\""); }
                4 => lab.advance(8 * SECOND),
                _ => set(&mut lab, node, &["ssid A"]),
            }
            // stores
            set(&mut lab, node, &["max-stations 3"]);
            let pick = |c: String| c.lines().filter(|l| l.starts_with("radio Dot11") || l.starts_with("schedule ")).map(str::to_string).collect::<Vec<_>>();
            let before = pick(lab.running_config(node).unwrap());
            let stored = lab.startup_config(node).unwrap();
            lab.set_power(node, false);
            lab.set_power(node, true);
            let after = pick(lab.running_config(node).unwrap());
            if before != after {
                bad += 1;
                if bad < 4 { println!("== {label} seed {seed} step {step}\nFILE\n{text}\nSTORED\n{stored}\nBEFORE {before:#?}\nAFTER {after:#?}"); }
                break;
            }
        }
    }
    println!("#### {label}: {bad} of {seeds} differ");
}
const POOL: &[&str] = &[
    "hostname X", "! a remark", "!", "", "interface BVI1", " ip address 10.0.0.1 255.255.255.0", " no shutdown", " exit",
    "schedule g startup interval 5 run \"log mark \\\"old\\\"\"", " SCHED g start int 6 r \"show clock\"", "no schedule g", "\tno sched g ",
    "schedule h startup interval 50 run \"radio do0 set tx-power 2\"", "radio do0 tx-power=3", " rad Dot11Radio0  ssid=Z tx-power=4",
    "radio do0 channel=5123", "radio do0 bogus=1", "schedule g startup interval 5 run us",
    "banner motd #one line#", "banner motd #\nschedule g startup interval 5 run \"show clock\"\nend\nradio do0 tx-power=1\n#", "bann log ^C\nno schedule g\n!\n  ^C",
    "banner motd $a\nb$ radio do0 tx-power=1", "interface do0", " no shutdown", "snmp-server community c ro", "line vty 0 4", " login", "END",
];
#[test]
fn probe() {
    let normal: Vec<&str> = POOL.iter().copied().filter(|l| *l != " exit").collect();
    run(&normal, 1500, "normal");
    let mut p = normal.clone(); p.push("interface BVI1\n exit"); run(&p, 800, "exit in interface");
    let mut p = normal.clone(); p.push("exit"); run(&p, 500, "top exit");
    let mut p = normal.clone(); p.push("do radio do0 set tx-power 7"); run(&p, 300, "do");
    let mut p = normal.clone(); p.push("banner motd #open"); run(&p, 300, "open banner");
    let mut p = normal.clone(); p.extend(["en", "do show clock", "banner motd", "banner login  #  \nx\n#tail", "banner motd ^"]); run(&p, 600, "odd");
    let mut p = normal.clone(); p.extend(["interface BVI1\n exit", "exit", "do radio do0 set tx-power 7", " Do  sched add g start int 8 run \"show clock\"", "do sched rem h", "do disable", "banner motd #open", "do show clock", "ex"]); run(&p, 4000, "all");
}
