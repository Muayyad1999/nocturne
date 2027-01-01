//! Helpers for the scenario tests of the lab radio.

use nocturne_netsim::{CableKind, Lab, LabEvent, LinkId, NodeId, RfBusy, RfSource};

use super::{SECOND, exec};

pub fn radio(lab: &mut Lab, name: &str) -> NodeId {
    lab.add_node("radio-bridge", Some(name), 0.0, 0.0).unwrap()
}

pub fn air(lab: &mut Lab, a: NodeId, b: NodeId, loss: f64) -> LinkId {
    lab.add_link(
        a,
        "Dot11Radio0",
        b,
        "Dot11Radio0",
        CableKind::Radio { path_loss_db: loss },
    )
    .unwrap()
}

/// Settings that are accepted print nothing.
pub fn set(lab: &mut Lab, node: NodeId, settings: &[&str]) {
    for setting in settings {
        let out = exec(lab, node, &format!("radio Dot11Radio0 set {setting}"));
        assert_eq!(out, "", "radio Dot11Radio0 set {setting}");
    }
}

pub fn advance_to(lab: &mut Lab, at: u64) {
    let now = lab.now();
    assert!(at >= now, "the clock does not go back");
    lab.advance(at - now);
}

/// One column of the radio's row in `show radio brief`, from 0.
fn brief(lab: &mut Lab, node: NodeId, column: usize) -> String {
    let brief = exec(lab, node, "show radio brief");
    brief
        .lines()
        .nth(1)
        .and_then(|row| row.split_whitespace().nth(column))
        .unwrap_or_default()
        .to_string()
}

/// `State` of the radio in `show radio brief`.
pub fn state(lab: &mut Lab, node: NodeId) -> String {
    brief(lab, node, 2)
}

/// `Channel` of the radio in `show radio brief`.
pub fn channel(lab: &mut Lab, node: NodeId) -> String {
    brief(lab, node, 3)
}

pub fn link_up(lab: &Lab, link: LinkId) -> bool {
    lab.snapshot()
        .links
        .iter()
        .find(|l| l.id == link)
        .is_some_and(|l| l.up)
}

/// The instants at which a node's radio changed to `up` or `down`, from its log.
pub fn went(events: &[LabEvent], node: NodeId, word: &str) -> Vec<u64> {
    let wanted = format!("Line protocol on Interface Dot11Radio0, changed state to {word}");
    events
        .iter()
        .filter_map(|event| match event {
            LabEvent::Syslog {
                node: n,
                time,
                message,
                ..
            } if *n == node && *message == wanted => Some(*time),
            _ => None,
        })
        .collect()
}

pub fn came_up(events: &[LabEvent], node: NodeId) -> Vec<u64> {
    went(events, node, "up")
}

/// A root on 5745 and a non-root of the same name and key, across 78 dB.
pub fn pair(station_list: &str) -> (Lab, NodeId, NodeId, LinkId) {
    let mut lab = Lab::new("pair");
    let root = radio(&mut lab, "TOWER-A");
    let station = radio(&mut lab, "TOWER-B");
    let link = air(&mut lab, root, station, 78.0);
    set(
        &mut lab,
        root,
        &["role root", "ssid TOWERS", "key 7Q2xLab", "channel 5745"],
    );
    set(
        &mut lab,
        station,
        &[
            "role non-root",
            "ssid TOWERS",
            "key 7Q2xLab",
            &format!("scan-list {station_list}"),
        ],
    );
    (lab, root, station, link)
}

/// The same pair, linked since 5 s, five seconds ago.
pub fn linked_pair() -> (Lab, NodeId, NodeId, LinkId) {
    let (mut lab, root, station, link) = pair("5745");
    advance_to(&mut lab, 10 * SECOND);
    assert!(link_up(&lab, link));
    lab.take_events();
    (lab, root, station, link)
}

/// A transmitter one radio hears, on for a share of the seconds.
pub fn source(node: &str, centre: u32, width: u32, level: f64, busy: f64) -> RfSource {
    RfSource {
        node: node.to_string(),
        centre_mhz: centre,
        width_mhz: width,
        level_dbm: level,
        busy: RfBusy::Constant(busy),
        ..RfSource::default()
    }
}

/// The first row of `show radio peers`: levels in dBm, rates in Mbit/s.
#[derive(Clone, Debug, PartialEq)]
pub struct PeerRow {
    pub address: String,
    pub signal: i64,
    pub remote: i64,
    pub noise: i64,
    pub snr: i64,
    pub tx: f64,
    pub rx: f64,
    pub uptime: u64,
}

pub fn peer(lab: &mut Lab, node: NodeId) -> Option<PeerRow> {
    let peers = exec(lab, node, "show radio peers");
    let row: Vec<&str> = peers.lines().nth(1)?.split_whitespace().collect();
    let number = |column: usize| row[column].parse::<i64>().unwrap();
    Some(PeerRow {
        address: row[1].to_string(),
        signal: number(3),
        remote: number(4),
        noise: number(5),
        snr: number(6),
        tx: row[7].parse().unwrap(),
        rx: row[8].parse().unwrap(),
        uptime: number(9) as u64,
    })
}

/// The address `show radio Dot11Radio0` prints of a radio.
pub fn address(lab: &mut Lab, node: NodeId) -> String {
    let detail = exec(lab, node, "show radio Dot11Radio0");
    detail
        .lines()
        .find_map(|line| line.strip_prefix("address: "))
        .unwrap()
        .to_string()
}
