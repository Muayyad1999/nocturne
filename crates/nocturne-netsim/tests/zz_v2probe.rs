mod common;
use common::radio::*;
use common::{SECOND, cfg, exec, link, output, pc, typed};
use nocturne_netsim::*;

fn from(config: &str) -> (Lab, NodeId) {
    let file = LabSpec { nodes: vec![NodeSpec { name: "R".into(), model: "radio-bridge".into(),
        startup_config: Some(config.into()), ..NodeSpec::default() }], ..LabSpec::default() };
    let lab = Lab::from_spec(&file).unwrap();
    let n = lab.node_by_name("R").unwrap();
    (lab, n)
}
#[test]
fn a_no_line() {
    for no in ["no schedule g", " NO sched g ", "no schedule g startup interval 5 run \"x\"", "default schedule g"] {
        let (mut lab, n) = from(&format!("hostname X\nschedule g startup interval 50 run \"show clock\"\n{no}\nend\n"));
        println!("== {no}: errors {:?}", lab.startup_errors(n));
        println!("{}", exec(&mut lab, n, "schedule add g startup interval 9 run \"show version\""));
        println!("stored:\n{}", lab.startup_config(n).unwrap());
        lab.set_power(n, false); lab.set_power(n, true);
        println!("after: [{}]", exec(&mut lab, n, "show schedule"));
    }
}
#[test]
fn b_console() {
    let mut lab = Lab::new("l");
    let n = radio(&mut lab, "R");
    let c = lab.console_open(n).unwrap();
    for l in ["", "enable"] { typed(&mut lab, c, l); }
    println!("{}", typed(&mut lab, c, "schedule add g startup interval 50 run \"schedule remove g; radio Dot11Radio0 set scan-list default,5745,5795; log mark \\\"g ran\\\"\""));
    println!("{}", typed(&mut lab, c, "show schedule"));
    let long = "a".repeat(1100);
    println!("{}", typed(&mut lab, c, &format!("schedule add h startup interval 50 run \"log mark \\\"{long}\\\"\"")));
    println!("{}", typed(&mut lab, c, "show schedule"));
    lab.console_input(c, b"schedule add k startup interval 50 run \"log mark \\\"a?b\\\"\"\r");
    println!("{}", output(&mut lab, c));
    println!("{}", typed(&mut lab, c, "show schedule | include name=g"));
    println!("{}", typed(&mut lab, c, "show schedule | include \"show"));
    println!("{}", typed(&mut lab, c, "disable"));
    for l in ["schedule add z startup interval 5 run \"show clock\"", "log mark \"a\"", "show log marks", "show log"] { println!("user> {}", typed(&mut lab, c, l)); }
}
#[test]
fn c_radar_in_stay() {
    let (mut lab, root, station, _) = pair("5745,5805,5765");
    let mut o = lab.node_options(root).unwrap(); o.retune_after_ms = 30_000; lab.set_node_options(root, o).unwrap();
    lab.advance(10 * SECOND);
    lab.take_events();
    lab.inject(Fault::Radar { node: root, control_mhz: 5745 }).unwrap();
    lab.advance(SECOND);
    set(&mut lab, root, &["channel 5805"]);
    for _ in 0..8 { lab.advance(5 * SECOND); println!("{} {} {} {}", lab.now()/SECOND, channel(&mut lab, root), state(&mut lab, root), state(&mut lab, station)); }
}
#[test]
fn d_one_station_port() {
    let (mut lab, root, station, _) = pair("5745");
    let mut o = lab.node_options(root).unwrap(); o.station_ports = true; lab.set_node_options(root, o).unwrap();
    lab.advance(10 * SECOND);
    cfg(&mut lab, root, "interface BVI1\nip address 10.0.0.1 255.255.255.0\nno shutdown");
    cfg(&mut lab, station, "interface BVI1\nip address 10.0.0.2 255.255.255.0\nno shutdown");
    let h = pc(&mut lab, "PC", "10.0.0.3", None);
    link(&mut lab, h, "Ethernet0", station, "GigabitEthernet0");
    lab.advance(40 * SECOND);
    println!("{}", exec(&mut lab, root, "ping 10.0.0.2"));
    println!("{}", exec(&mut lab, root, "ping 10.0.0.3"));
    println!("{}", exec(&mut lab, root, "show mac address-table"));
    println!("{}", exec(&mut lab, root, "clear mac address-table dynamic interface Dot11Radio0"));
    println!("{}", exec(&mut lab, root, "show mac address-table"));
    println!("{:?}", lab.node_tables(root).unwrap().mac);
    lab.advance(700 * SECOND);
    println!("{}", exec(&mut lab, root, "show mac address-table"));
}
#[test]
fn e_settle() {
    let (mut lab, root, _, _) = linked_pair();
    exec(&mut lab, root, "schedule add a startup interval 5 run \"show clock\"");
    let t = lab.now(); lab.settle(600 * SECOND); println!("show: {}", (lab.now()-t)/SECOND);
    exec(&mut lab, root, "schedule add b startup interval 5 run \"radio do0 set tx-power 20\"");
    let t = lab.now(); lab.settle(600 * SECOND); println!("set: {}", (lab.now()-t)/SECOND);
}
