//! What a lab radio meets in the air besides the radio it is linked with
//! (`docs/dev/spec-netsim.md`, *The scan*, *Radar*, *The air*): neighbours and
//! noise, radar, and the survey that shows them at the price of the link. All
//! text here is the simulator's own output; nothing in it was recorded from a
//! real radio.

mod common;

use std::collections::{BTreeMap, BTreeSet};

use common::radio::{
    PeerRow, address, advance_to, air, came_up, channel, link_up, linked_pair, pair, peer, radio,
    set, source, state, went,
};
use common::{SECOND, exec, host, output, typed};
use nocturne_netsim::air_tables::{QUIET_CDBM, modulation, rate_tenths};
use nocturne_netsim::{
    CableKind, Fault, FaultId, FlowPattern, FlowSpec, Lab, LabEvent, LabSpec, NodeId, NodeOptions,
    PduKind, RfBusy, RfSource,
};

const HEADER: &str = "Address            SSID      Channel  Width  Signal  Noise  Name\n";
const MINUTE: u64 = 60 * SECOND;
const HOUR: u64 = 60 * MINUTE;

fn interferer(lab: &mut Lab, source: RfSource) -> FaultId {
    lab.inject(Fault::Interferer { source }).unwrap()
}

fn radar(lab: &mut Lab, node: NodeId, control_mhz: u32) -> FaultId {
    lab.inject(Fault::Radar { node, control_mhz }).unwrap()
}

/// Channel, signal, noise and name of every row a scan printed.
fn rows(scan: &str) -> Vec<(String, i64, i64, String)> {
    scan.lines()
        .skip(1)
        .map(|line| {
            let row: Vec<&str> = line.split_whitespace().collect();
            (
                row[2].to_string(),
                row[4].parse().unwrap(),
                row[5].parse().unwrap(),
                row[6].to_string(),
            )
        })
        .collect()
}

// ------------------------------------------------------------------ the scan

/// A station among neighbours that come and go, three to a channel.
fn crowd(seed: u64) -> (Lab, NodeId) {
    let (lab, _, _, _) = pair("5745,5765,5785");
    let mut spec = lab.to_spec();
    spec.seed = seed;
    for (index, centre) in [5745, 5745, 5745, 5765, 5765, 5785].into_iter().enumerate() {
        let level = -50.0 - 3.0 * index as f64;
        spec.rf.push(source("TOWER-B", centre, 20, level, 0.5));
    }
    let mut lab = Lab::from_spec(&spec).unwrap();
    lab.advance(30 * SECOND);
    let station = lab.node_by_name("TOWER-B").unwrap();
    (lab, station)
}

#[test]
fn the_same_seed_replays_the_same_scan() {
    let scan = |seed: u64| {
        let (mut lab, station) = crowd(seed);
        exec(&mut lab, station, "radio Dot11Radio0 scan rounds 3")
    };
    let once = scan(7);
    // Six neighbours and the peer, channel by channel and by address in each.
    let names: Vec<String> = rows(&once).into_iter().map(|row| row.3).collect();
    assert_eq!(
        names,
        ["nb-1", "nb-2", "nb-3", "TOWER-A", "nb-4", "nb-5", "nb-6"],
        "{once}"
    );
    pretty_assertions::assert_eq!(once, scan(7));

    // Nor does it matter who types it, or how the clock is moved on.
    let (mut lab, station) = crowd(7);
    let console = lab.console_open(station).unwrap();
    let echo = typed(&mut lab, console, "enable") + &typed(&mut lab, console, "");
    assert!(echo.ends_with("TOWER-B#"), "{echo}");
    typed(&mut lab, console, "radio Dot11Radio0 scan rounds 3");
    for _ in 0..1000 {
        lab.advance(9 * SECOND / 1000);
    }
    let printed = output(&mut lab, console).replace("\r\n", "\n");
    assert!(printed.starts_with(&once), "{printed}");

    // Another seed is another air. (And other addresses, which `rows` leaves
    // out: a scan that differs in nothing else has not shown it.)
    assert!((8..12).any(|seed| rows(&scan(seed)) != rows(&once)));
}

#[test]
fn a_scan_lists_its_own_peer() {
    let (mut lab, root, station, _) = pair("5745,5765");
    set(&mut lab, root, &["width 40", "offset 10"]);
    advance_to(&mut lab, 30 * SECOND);
    let known = peer(&mut lab, station).unwrap();
    assert_eq!(
        (known.signal, &known.address),
        (-58, &address(&mut lab, root))
    );

    let printed = exec(&mut lab, station, "radio Dot11Radio0 scan rounds 1");
    assert_eq!(
        printed,
        format!(
            "{HEADER}{}  TOWERS    5745     40     -58     -95    TOWER-A\n",
            known.address
        )
    );

    // The other way round there is nothing to read: a station announces no
    // network, so the root's own scan does not know it.
    lab.advance(MINUTE);
    assert_eq!(state(&mut lab, station), "up");
    let printed = exec(&mut lab, root, "radio Dot11Radio0 scan rounds 1");
    assert_eq!(printed, HEADER);

    // The root sends what its channel allows and not what it is set to: 30 dBm
    // are 20 on 5180, and that is what arrives.
    set(&mut lab, root, &["tx-power 30", "channel 5180"]);
    set(&mut lab, station, &["scan-list 5180"]);
    let printed = exec(&mut lab, station, "radio Dot11Radio0 scan rounds 1");
    assert_eq!(
        rows(&printed),
        [("5180".into(), -58, -95, "TOWER-A".into())],
        "{printed}"
    );
}

#[test]
fn a_scan_lists_every_root_in_hearing_whatever_its_name() {
    let (mut lab, _, station, _) = pair("5745,5765");
    for (name, wired) in [("HILL", true), ("VALLEY", false)] {
        let mast = radio(&mut lab, name);
        if wired {
            air(&mut lab, mast, station, 90.0);
        }
        set(
            &mut lab,
            mast,
            &["role root", "ssid OTHERS", "channel 5765", "tx-power 10"],
        );
    }
    lab.advance(10 * SECOND);
    let printed = exec(&mut lab, station, "radio Dot11Radio0 scan rounds 1");
    // The lab's radios are no noise to one another: the lab would say so.
    assert_eq!(
        rows(&printed),
        [
            ("5745".into(), -58, -95, "TOWER-A".into()),
            ("5765".into(), -80, -95, "HILL".into()),
        ],
        "{printed}"
    );
}

#[test]
fn a_scan_of_two_rounds_prints_each_transmitter_once_as_it_was_last_heard() {
    let (mut lab, _, station, _) = pair("5745,5765");
    let heard = |name: &str, address: &str, centre: u32, level: f64| RfSource {
        address: Some(address.to_string()),
        name: Some(name.to_string()),
        ..source("TOWER-B", centre, 20, level, 1.0)
    };
    let (gone, bar, shop) = (
        "02:00:00:00:00:05",
        "02:00:00:00:00:03",
        "02:00:00:00:00:09",
    );
    lab.set_rf_sources(vec![
        heard("shop", shop, 5765, -70.0),
        heard("gone", gone, 5745, -60.0),
        heard("bar", bar, 5765, -75.0),
    ])
    .unwrap();
    lab.advance(10 * SECOND);
    let console = lab.console_open(station).unwrap();
    typed(&mut lab, console, "enable");
    typed(&mut lab, console, "");
    typed(&mut lab, console, "radio Dot11Radio0 scan rounds 2");
    // In the third of its four seconds it is on 5745 again. One neighbour has
    // left, one has come over to that channel and one is louder.
    lab.advance(2 * SECOND + 500_000);
    lab.set_rf_sources(vec![
        heard("shop", shop, 5765, -64.0),
        heard("bar", bar, 5745, -66.0),
    ])
    .unwrap();
    // It walks the list it began with.
    set(&mut lab, station, &["scan-list 5785"]);
    lab.advance(SECOND + 500_000);
    let printed = output(&mut lab, console).replace("\r\n", "\n");
    let table = printed.split("TOWER-B#").next().unwrap();
    assert_eq!(
        rows(table),
        [
            // In the order first heard, whatever they do later; the noise of
            // each is the strongest of the others.
            ("5745".into(), -60, -90, "gone".into()),
            ("5745".into(), -58, -66, "TOWER-A".into()),
            ("5745".into(), -66, -84, "bar".into()),
            ("5765".into(), -64, -86, "shop".into()),
        ],
        "{printed}"
    );
    // And then it searches by the one it has now.
    lab.advance(MINUTE);
    assert_eq!(state(&mut lab, station), "searching");
}

#[test]
fn a_scan_says_what_the_second_it_listened_in_was_like() {
    let (mut lab, _, station, _) = pair("5745");
    // Loud until one o'clock, and not a second longer.
    let hours = (0..168).map(|hour| f64::from(u8::from(hour == 0)));
    lab.set_rf_sources(vec![RfSource {
        busy: RfBusy::Weekly(hours.collect()),
        ..source("TOWER-B", 5765, 20, -50.0, 1.0)
    }])
    .unwrap();
    advance_to(&mut lab, HOUR - SECOND);
    for noise in [-70, -95] {
        let printed = exec(&mut lab, station, "radio Dot11Radio0 scan rounds 1");
        assert_eq!(rows(&printed)[0].2, noise, "{printed}");
    }
    assert_eq!(lab.now(), HOUR + SECOND);
}

#[test]
fn a_scan_does_not_see_what_it_cannot_decode() {
    let (mut lab, _, station, _) = pair("5180,5745,5765,5785");
    let weak = |level: f64, name: &str| RfSource {
        name: Some(name.to_string()),
        ..source("TOWER-B", 5180, 20, level, 1.0)
    };
    lab.set_rf_sources(vec![
        source("TOWER-B", 5765, 20, -80.0, 1.0),
        // Not a network: it is heard as noise and never listed.
        RfSource {
            decodable: false,
            ..source("TOWER-B", 5765, 20, -50.0, 1.0)
        },
        weak(-90.0, "at-the-limit"),
        weak(-89.99, "just-above-it"),
        // Decodable, on a channel that is not in the list.
        source("TOWER-B", 5805, 20, -60.0, 1.0),
        // Its lowest 20 MHz are on 5785; a scan finds it there and nowhere else.
        RfSource {
            busy: RfBusy::Constant(0.0),
            ..source("TOWER-B", 5795, 40, -71.0, 1.0)
        },
        // Heard at the other end of the link, and not at this one.
        source("TOWER-A", 5745, 20, -40.0, 1.0),
    ])
    .unwrap();
    lab.advance(30 * SECOND);
    let printed = exec(&mut lab, station, "radio Dot11Radio0 scan rounds 1");
    assert_eq!(
        rows(&printed),
        [
            // The one that is a hundredth too weak is noise under the other.
            ("5180".into(), -90, -90, "just-above-it".into()),
            // What it cannot name on 5765 it hears next door, 20 dB down ...
            ("5745".into(), -58, -70, "TOWER-A".into()),
            // ... and on 5765 itself in full.
            ("5765".into(), -80, -50, "nb-1".into()),
            // An idle network still says that it is there.
            ("5785".into(), -71, -70, "nb-6".into()),
        ],
        "{printed}"
    );
    assert!(
        printed.contains("\n02:00:5e:20:00:06  NEIGHBOR  5785     40     -71     -70    nb-6\n"),
        "{printed}"
    );
}

#[test]
fn a_scan_does_not_hear_a_root_that_is_not_on_the_air() {
    let (mut lab, root, station, link) = pair("5500,5745");
    let scan = |lab: &mut Lab| rows(&exec(lab, station, "radio Dot11Radio0 scan rounds 1"));
    advance_to(&mut lab, 10 * SECOND);
    assert_eq!(scan(&mut lab).len(), 1);
    // Out of hearing.
    let fault = lab.inject(Fault::LinkDown { link }).unwrap();
    assert_eq!(scan(&mut lab), []);
    lab.clear_fault(fault);
    // Listening for radar, it says nothing itself; once it serves it is heard.
    set(&mut lab, root, &["channel 5500"]);
    assert_eq!(state(&mut lab, root), "radar-wait");
    assert_eq!(scan(&mut lab), []);
    lab.advance(MINUTE);
    assert_eq!(scan(&mut lab).len(), 1);
    // And one too weak to read is as good as none: 20 dBm less 110.01 dB.
    let (mut lab, _, station, link) = pair("5745");
    lab.remove_link(link).unwrap();
    let root = lab.node_by_name("TOWER-A").unwrap();
    for (loss, heard) in [(109.99, 1), (110.0, 0)] {
        let cable = air(&mut lab, root, station, loss);
        let printed = exec(&mut lab, station, "radio Dot11Radio0 scan rounds 1");
        assert_eq!(rows(&printed).len(), heard, "{loss} dB\n{printed}");
        lab.remove_link(cable).unwrap();
    }
}

#[test]
fn a_scan_takes_the_radio_off_the_air_until_it_prints() {
    let (mut lab, root, station, link) = pair("5745,5765,5785");
    advance_to(&mut lab, 20 * SECOND + 250_000);
    let console = lab.console_open(station).unwrap();
    typed(&mut lab, console, "enable");
    typed(&mut lab, console, "");
    lab.take_events();

    let began = lab.now();
    let echo = typed(&mut lab, console, "radio Dot11Radio0 scan rounds 2");
    assert!(!echo.contains("Address"), "nothing yet: {echo}");
    // Off the air from that very moment, and on no channel.
    assert_eq!(state(&mut lab, station), "scanning");
    assert_eq!(channel(&mut lab, station), "-");
    assert!(!link_up(&lab, link));
    assert_eq!(state(&mut lab, root), "up", "the root goes on serving");
    assert_eq!(peer(&mut lab, root), None);

    // Two rounds of three channels, a second each.
    let ends = began + 6 * SECOND;
    advance_to(&mut lab, ends - 1);
    assert_eq!(output(&mut lab, console), "");
    assert_eq!(state(&mut lab, station), "scanning");
    lab.advance(1);
    let printed = output(&mut lab, console).replace("\r\n", "\n");
    let table = printed.strip_suffix("TOWER-B#").unwrap();
    assert_eq!(rows(table).len(), 1, "{printed}");
    assert_eq!(state(&mut lab, station), "searching");

    // It searches from there, as after any other start: 2 s and 3 s.
    advance_to(&mut lab, ends + 5 * SECOND - 1);
    assert!(!link_up(&lab, link));
    lab.advance(1);
    assert!(link_up(&lab, link));
    let events = lab.take_events();
    assert_eq!(went(&events, station, "down"), [began]);
    assert_eq!(came_up(&events, station), [ends + 5 * SECOND]);
}

#[test]
fn a_roots_scan_costs_its_stations_their_link_and_ends_in_a_new_start() {
    let (mut lab, root, station, link) = pair("5500");
    set(&mut lab, root, &["channel 5500", "scan-list 5500,5745"]);
    // A minute of radar wait, 2 s and 3 s.
    advance_to(&mut lab, 65 * SECOND);
    assert!(link_up(&lab, link));
    lab.take_events();
    let began = lab.now();
    exec(&mut lab, root, "radio Dot11Radio0 scan rounds 1");
    let ended = lab.now();
    assert_eq!(ended, began + 2 * SECOND);
    // Whatever it had heard before, it has to listen for radar once more.
    assert_eq!(state(&mut lab, root), "radar-wait");
    lab.advance(2 * MINUTE);
    let events = lab.take_events();
    assert_eq!(went(&events, station, "down"), [began]);
    assert_eq!(came_up(&events, root), [ended + 60 * SECOND]);
    assert_eq!(came_up(&events, station), [ended + 65 * SECOND]);
}

#[test]
fn a_scan_without_rounds_runs_until_its_console_closes() {
    let (mut lab, _, station, link) = linked_pair();
    let open = |lab: &mut Lab| {
        let console = lab.console_open(station).unwrap();
        typed(lab, console, "enable");
        typed(lab, console, "");
        typed(lab, console, "radio Dot11Radio0 scan");
        console
    };
    let console = open(&mut lab);
    lab.advance(HOUR);
    assert_eq!(state(&mut lab, station), "scanning");
    let printed = output(&mut lab, console);
    assert!(!printed.contains("Address"), "{printed}");
    lab.take_events();
    let closed = lab.now();
    lab.console_close(console);
    assert_eq!(state(&mut lab, station), "searching");
    lab.advance(MINUTE);
    assert_eq!(came_up(&lab.take_events(), station), [closed + 5 * SECOND]);

    // Interrupted with either key, it gives the radio back as well, and says
    // what it heard.
    for key in [b"\x03", b"\x1e"] {
        let console = open(&mut lab);
        lab.advance(10 * SECOND);
        output(&mut lab, console);
        lab.console_input(console, key);
        assert_eq!(state(&mut lab, station), "searching");
        let printed = output(&mut lab, console).replace("\r\n", "\n");
        assert!(
            printed.contains(HEADER) && printed.contains("TOWER-A"),
            "{printed}"
        );
        assert!(printed.ends_with("TOWER-B#"), "{printed}");
        lab.advance(5 * SECOND);
        assert!(link_up(&lab, link));
    }

    // What runs a command to its end cannot wait for ever: after ten minutes
    // it takes what there is.
    let began = lab.now();
    let printed = exec(&mut lab, station, "radio Dot11Radio0 scan");
    assert_eq!(lab.now(), began + 10 * MINUTE);
    let (table, end) = printed.split_once('%').unwrap();
    assert_eq!(rows(table).len(), 1, "{printed}");
    assert!(end.contains("the command was still running"), "{printed}");
    assert_eq!(state(&mut lab, station), "searching");
}

#[test]
fn a_command_does_not_outlive_the_console_it_was_typed_on() {
    let (mut lab, _, station, _) = linked_pair();
    let console = lab.console_open(station).unwrap();
    typed(&mut lab, console, "enable");
    typed(&mut lab, console, "");
    // Nothing answers: every attempt is one more ARP request over the air.
    typed(&mut lab, console, "configure terminal");
    typed(&mut lab, console, "interface BVI1");
    typed(&mut lab, console, "ip address 10.0.0.2 255.255.255.0");
    typed(&mut lab, console, "end");
    typed(&mut lab, console, "ping 10.0.0.77 repeat 1000");
    let sent = |lab: &Lab| {
        let metrics = lab.metrics(station).unwrap();
        let radio = metrics.interfaces.iter().find(|i| i.name == "Dot11Radio0");
        radio.unwrap().out_pkts
    };
    let before = sent(&lab);
    lab.advance(20 * SECOND);
    assert!(sent(&lab) > before + 5);
    lab.console_close(console);
    let closed = sent(&lab);
    lab.advance(20 * SECOND);
    let after = sent(&lab) - closed;
    assert!(after < 5, "{after} frames after the console was closed");
}

#[test]
fn a_scan_that_never_ends_keeps_the_radio_until_the_fault_is_cleared() {
    let (mut lab, root, station, _) = linked_pair();
    let fault = lab.inject(Fault::ScanNeverEnds { node: station }).unwrap();
    // Another radio's scans end as they always did.
    let began = lab.now();
    exec(&mut lab, root, "radio Dot11Radio0 scan rounds 1");
    assert_eq!(state(&mut lab, root), "up");
    assert!(lab.now() < began + MINUTE);
    let console = lab.console_open(station).unwrap();
    typed(&mut lab, console, "enable");
    typed(&mut lab, console, "");
    typed(&mut lab, console, "radio Dot11Radio0 scan rounds 1");
    lab.advance(HOUR + 300_000);
    assert_eq!(state(&mut lab, station), "scanning");
    lab.clear_fault(fault);
    assert_eq!(state(&mut lab, station), "scanning", "it is listening");
    lab.advance(SECOND);
    assert_eq!(state(&mut lab, station), "searching");
    let printed = output(&mut lab, console).replace("\r\n", "\n");
    assert!(
        printed.contains(HEADER) && printed.contains("TOWER-A"),
        "{printed}"
    );
}

#[test]
fn a_scan_is_refused_where_it_could_not_listen() {
    let mut lab = Lab::new("refusals");
    let mast = radio(&mut lab, "TOWER-A");
    let scan = |lab: &mut Lab, words: &str| exec(lab, mast, &format!("radio {words}"));
    // A new radio has no role, and is off.
    let off = "% radio is off\n";
    assert_eq!(scan(&mut lab, "Dot11Radio0 scan rounds 1"), off);
    set(&mut lab, mast, &["role root", "scan-list 5180"]);
    assert_eq!(scan(&mut lab, "Dot11Radio1 scan"), "% unknown radio\n");
    assert_eq!(scan(&mut lab, "Dot11Radio0 scan rounds 1"), HEADER);
    for wrong in ["rounds 0", "rounds 101", "rounds", "rounds x"] {
        let printed = scan(&mut lab, &format!("Dot11Radio0 scan {wrong}"));
        assert!(printed.contains('%'), "{wrong}: {printed}");
        assert_eq!(state(&mut lab, mast), "up", "{wrong}");
    }
    // One at a time: a radio cannot listen on two channels.
    let console = lab.console_open(mast).unwrap();
    typed(&mut lab, console, "enable");
    typed(&mut lab, console, "");
    typed(&mut lab, console, "radio Dot11Radio0 scan");
    assert_eq!(
        scan(&mut lab, "Dot11Radio0 scan rounds 1"),
        "% a scan is running on this radio\n"
    );
    lab.console_close(console);
    lab.configure(mast, &["interface Dot11Radio0".into(), "shutdown".into()])
        .unwrap();
    assert_eq!(scan(&mut lab, "Dot11Radio0 scan rounds 1"), off);
    lab.configure(
        mast,
        &["interface Dot11Radio0".into(), "no shutdown".into()],
    )
    .unwrap();
    // Its country lets it listen on none of these.
    set(&mut lab, mast, &["country zx", "scan-list 5500,5520"]);
    assert_eq!(
        scan(&mut lab, "Dot11Radio0 scan rounds 1"),
        "% the scan list holds no channel this radio may use\n"
    );
    // A root that may not serve on its channel can still listen on others.
    let options = NodeOptions {
        accepts_disallowed: true,
        ..NodeOptions::default()
    };
    lab.set_node_options(mast, options).unwrap();
    set(&mut lab, mast, &["scan-list 5180,5745", "channel 5500"]);
    assert_eq!(state(&mut lab, mast), "down");
    assert_eq!(scan(&mut lab, "Dot11Radio0 scan rounds 1"), HEADER);
}

#[test]
fn the_help_of_the_radio_command_says_what_a_scan_costs() {
    let mut lab = Lab::new("help");
    let mast = radio(&mut lab, "TOWER-A");
    let console = lab.console_open(mast).unwrap();
    typed(&mut lab, console, "enable");
    typed(&mut lab, console, "");
    let mut described = |line: &str, word: &str| {
        lab.console_input(console, format!("{line}?").as_bytes());
        let help = output(&mut lab, console);
        // Back to an empty line.
        lab.console_input(console, b"\x15");
        output(&mut lab, console);
        let of_word = help.lines().find_map(|l| l.trim_start().strip_prefix(word));
        of_word
            .unwrap_or_else(|| panic!("{help}"))
            .trim()
            .to_string()
    };
    assert_eq!(
        described("radio Dot11Radio0 ", "scan "),
        "List the transmitters it hears; its link is down meanwhile"
    );
    assert_eq!(
        described("radio Dot11Radio0 ", "set "),
        "Set a property; it takes effect and is stored at once"
    );
    assert_eq!(
        described("radio Dot11Radio0 scan ", "rounds "),
        "Times to walk the scan list; if left out, until the console closes"
    );
    assert_eq!(
        described("radio Dot11Radio0 scan rounds ", "<1-100> "),
        "Times to walk the scan list"
    );
    for word in [
        "role",
        "ssid",
        "key",
        "channel",
        "width",
        "offset",
        "scan-list",
        "country",
        "regulatory",
        "max-stations",
        "tx-power",
    ] {
        assert_ne!(described("radio Dot11Radio0 set ", word), "", "{word}");
    }
}

#[test]
fn a_radio_switched_off_in_a_scan_ends_it_and_says_so() {
    let (mut lab, _, station, _) = linked_pair();
    let console = lab.console_open(station).unwrap();
    typed(&mut lab, console, "enable");
    typed(&mut lab, console, "");
    typed(&mut lab, console, "radio Dot11Radio0 scan rounds 9");
    lab.advance(2 * SECOND + 500_000);
    // From another line of the same radio.
    set(&mut lab, station, &["role off"]);
    assert_eq!(state(&mut lab, station), "down");
    lab.advance(SECOND);
    let printed = output(&mut lab, console).replace("\r\n", "\n");
    assert!(
        printed.contains("TOWER-A\n% the radio was turned off during the scan\n"),
        "{printed}"
    );
    // A restart ends it without a word: there is nobody left to say it.
    set(&mut lab, station, &["role non-root"]);
    typed(&mut lab, console, "radio Dot11Radio0 scan");
    lab.set_power(station, false);
    lab.advance(SECOND);
    lab.set_power(station, true);
    lab.advance(MINUTE);
    assert_eq!(state(&mut lab, station), "up");
}

// --------------------------------------------------------------------- radar

#[test]
fn a_root_listens_for_radar_before_it_serves_and_does_not_say_how_long() {
    // The wait is that of the longest row the whole channel lies on: 5580
    // with 5600 beside it is a long one.
    for (settings, wait) in [
        ("channel 5500", 60),
        ("channel 5580", 60),
        ("channel 5600", 600),
        ("channel 5260", 60),
        ("channel 5745", 0),
        ("channel 5180", 0),
        ("width 40,offset 10,channel 5580", 600),
        ("width 40,offset -10,channel 5660", 600),
        ("width 40,offset 10,channel 5660", 60),
        ("width 80,offset 30,channel 5540", 600),
        ("regulatory test,channel 5600", 0),
    ] {
        let mhz = settings.rsplit(' ').next().unwrap().to_string();
        let (mut lab, root, station, _) = pair(&mhz);
        set(&mut lab, root, &["role off"]);
        set(&mut lab, root, &settings.split(',').collect::<Vec<_>>());
        lab.advance(1_234_567);
        lab.take_events();
        let start = lab.now();
        set(&mut lab, root, &["role root"]);
        if wait > 0 {
            assert_eq!(state(&mut lab, root), "radar-wait", "{settings}");
            assert_eq!(channel(&mut lab, root), mhz, "{settings}");
            advance_to(&mut lab, start + wait * SECOND - 1);
            assert_eq!(state(&mut lab, root), "radar-wait", "{settings}");
            // No read tells how long it takes, or how much is left.
            for read in [
                "show radio Dot11Radio0",
                "show radio brief",
                "show logging",
                "show interfaces Dot11Radio0",
            ] {
                let printed = exec(&mut lab, root, read).to_lowercase();
                for telling in ["remaining", "wait:", "seconds left", "60 s", "600"] {
                    let at_all = printed.replace(&mhz, "");
                    assert!(!at_all.contains(telling), "{read}: {printed}");
                }
            }
        }
        lab.advance(wait * SECOND + 10 * SECOND);
        let events = lab.take_events();
        let serves = start + wait * SECOND;
        assert_eq!(came_up(&events, root), [serves], "{settings}");
        // The station finds it from there, first on its list of one.
        assert_eq!(
            came_up(&events, station),
            [serves + 5 * SECOND],
            "{settings}"
        );
    }
    // The two kinds of channel print alike.
    let mut lab = Lab::new("marks");
    let mast = radio(&mut lab, "TOWER-A");
    let printed = exec(&mut lab, mast, "show radio channels Dot11Radio0");
    let row = |mhz: &str| {
        let line = printed.lines().find(|line| line.starts_with(mhz)).unwrap();
        line.replace(mhz, "")
    };
    assert_eq!(row("5580"), row("5600"));
    assert!(row("5600").ends_with("radar"));
}

#[test]
fn radar_sends_the_root_to_its_own_list() {
    // The station walks another list, and in another order.
    let (mut lab, root, station, link) = pair("5745,5500,5765");
    set(
        &mut lab,
        root,
        &["scan-list 5180,5500,5765,5745", "channel 5500"],
    );
    // A minute of listening, and the second place in the station's list.
    advance_to(&mut lab, 67 * SECOND);
    assert!(link_up(&lab, link));
    advance_to(&mut lab, 100 * SECOND + 250_000);
    lab.take_events();
    radar(&mut lab, root, 5500);
    let leaves = lab.now() + 10 * SECOND;
    advance_to(&mut lab, leaves - 1);
    assert!(link_up(&lab, link));
    assert_eq!(channel(&mut lab, root), "5500");
    lab.advance(1);
    // The next one down its own list: not the first of it, and not the
    // station's next.
    assert_eq!(channel(&mut lab, root), "5765");
    assert_eq!(state(&mut lab, root), "up");
    assert_eq!(state(&mut lab, station), "searching");
    // What it is set to is what it was set to.
    let detail = exec(&mut lab, root, "show radio Dot11Radio0");
    assert!(detail.contains("\nconfigured-channel: 5500\n"), "{detail}");
    assert!(
        exec(&mut lab, root, "show logging")
            .contains("%RADIO-4-RADAR: Interface Dot11Radio0, radar on 5500, moving to 5765\n"),
        "{}",
        exec(&mut lab, root, "show logging")
    );
    // Third in the station's list.
    lab.advance(MINUTE);
    let events = lab.take_events();
    assert_eq!(went(&events, station, "down"), [leaves]);
    assert_eq!(came_up(&events, station), [leaves + 9 * SECOND]);
    assert_eq!(channel(&mut lab, station), "5765");
    // It stays there: radar on a channel it is not on is nothing to it.
    lab.advance(HOUR);
    assert_eq!(channel(&mut lab, root), "5765");
    assert_eq!(went(&lab.take_events(), station, "down"), [0; 0]);
}

#[test]
fn a_station_that_does_not_walk_where_radar_sent_its_root_stays_lost() {
    let (mut lab, root, station, link) = pair("5500,5745");
    set(
        &mut lab,
        root,
        &["scan-list 5500,5765,5745", "channel 5500"],
    );
    lab.advance(2 * MINUTE);
    assert!(link_up(&lab, link));
    // Radar where the station is: only a root listens for it.
    radar(&mut lab, station, 5500);
    lab.advance(MINUTE);
    assert!(link_up(&lab, link));
    radar(&mut lab, root, 5500);
    lab.advance(HOUR);
    assert_eq!(channel(&mut lab, root), "5765");
    assert_eq!(state(&mut lab, station), "searching");
    set(&mut lab, station, &["scan-list 5500,5745,5765"]);
    lab.advance(9 * SECOND);
    assert!(link_up(&lab, link));
}

#[test]
fn radar_is_heard_while_a_root_still_listens_and_over_all_its_channel() {
    // A 40 MHz channel, 5500 and 5520: radar on its other half counts, and
    // while the root listens for it more than ever.
    let mut lab = Lab::new("wide");
    let root = radio(&mut lab, "TOWER-A");
    set(
        &mut lab,
        root,
        &[
            "role root",
            "width 40",
            "offset 10",
            "scan-list 5500,5520,5540,5745",
            "channel 5500",
        ],
    );
    lab.advance(20 * SECOND);
    let fault = radar(&mut lab, root, 5520);
    lab.advance(10 * SECOND - 1);
    assert_eq!(channel(&mut lab, root), "5500");
    lab.advance(1);
    // 5520 to 5540 shares the half that radar is on, so it is passed over,
    // and the wait begins again where the root went.
    assert_eq!(channel(&mut lab, root), "5540");
    assert_eq!(state(&mut lab, root), "radar-wait");
    lab.advance(MINUTE - 1);
    assert_eq!(state(&mut lab, root), "radar-wait");
    lab.advance(1);
    assert_eq!(state(&mut lab, root), "up");
    // Cleared in time, radar is not there: ten seconds have to be full.
    lab.clear_fault(fault);
    let again = radar(&mut lab, root, 5540);
    lab.advance(10 * SECOND - 1);
    lab.clear_fault(again);
    lab.advance(HOUR);
    assert_eq!(channel(&mut lab, root), "5540");
}

/// The ten seconds run from the first radar on the channel. Neither more of it
/// nor a new list starts them again, and it is the list at their end that says
/// where the root goes.
#[test]
fn a_root_leaves_ten_seconds_after_the_first_radar_whatever_comes_meanwhile() {
    let (mut lab, root, _, _) = linked_pair();
    set(&mut lab, root, &["scan-list 5745,5765"]);
    radar(&mut lab, root, 5745);
    let leaves = lab.now() + 10 * SECOND;
    lab.advance(4 * SECOND);
    radar(&mut lab, root, 5745);
    lab.advance(4 * SECOND);
    set(&mut lab, root, &["scan-list 5180,5745,5805,5765"]);
    advance_to(&mut lab, leaves - 1);
    assert_eq!(channel(&mut lab, root), "5745");
    lab.advance(1);
    assert_eq!(channel(&mut lab, root), "5805");
}

#[test]
fn radar_keeps_a_root_off_a_channel_for_half_an_hour() {
    let (mut lab, root, _, _) = pair("5500,5745");
    set(&mut lab, root, &["scan-list 5500,5745", "channel 5500"]);
    lab.advance(2 * MINUTE);
    let fault = radar(&mut lab, root, 5500);
    lab.advance(10 * SECOND);
    assert_eq!(channel(&mut lab, root), "5745");
    let left = lab.now();
    lab.clear_fault(fault);
    let restart = |lab: &mut Lab| {
        lab.set_power(root, false);
        lab.set_power(root, true);
        channel(lab, root)
    };
    // A restart does not make it forget, however often.
    assert_eq!(restart(&mut lab), "5745");
    advance_to(&mut lab, left + 1800 * SECOND - 1);
    assert_eq!(restart(&mut lab), "5745");
    lab.advance(1);
    // It does not go back of itself; started again, it goes to what it is set to.
    assert_eq!(channel(&mut lab, root), "5745");
    assert_eq!(restart(&mut lab), "5500");
    assert_eq!(state(&mut lab, root), "radar-wait");
}

#[test]
fn a_root_with_nowhere_left_to_go_is_down_until_a_channel_is_free_again() {
    let (mut lab, root, station, _) = pair("5500,5520");
    set(&mut lab, root, &["scan-list 5500,5520", "channel 5500"]);
    lab.advance(2 * MINUTE);
    let faults = [radar(&mut lab, root, 5500), radar(&mut lab, root, 5520)];
    let first = lab.now() + 10 * SECOND;
    advance_to(&mut lab, first);
    assert_eq!(channel(&mut lab, root), "5520");
    // Radar is there as well. It hears it ten seconds after it came.
    lab.advance(10 * SECOND - 1);
    assert_eq!(state(&mut lab, root), "radar-wait");
    lab.advance(1);
    assert_eq!(state(&mut lab, root), "down");
    assert_eq!(channel(&mut lab, root), "-");
    let log = exec(&mut lab, root, "show logging");
    assert!(
        log.contains("radar on 5520, no other channel to go to\n"),
        "{log}"
    );
    for fault in faults {
        lab.clear_fault(fault);
    }
    lab.take_events();
    advance_to(&mut lab, first + 1800 * SECOND - 1);
    assert_eq!(state(&mut lab, root), "down");
    lab.advance(1);
    assert_eq!(state(&mut lab, root), "radar-wait");
    assert_eq!(channel(&mut lab, root), "5500");
    lab.advance(2 * MINUTE);
    let free = first + 1800 * SECOND;
    let events = lab.take_events();
    assert_eq!(came_up(&events, root), [free + 60 * SECOND]);
    assert_eq!(came_up(&events, station), [free + 65 * SECOND]);

    // A new list may hold a way out at once.
    radar(&mut lab, root, 5500);
    radar(&mut lab, root, 5520);
    lab.advance(20 * SECOND);
    assert_eq!(state(&mut lab, root), "down");
    set(&mut lab, root, &["scan-list 5500,5520,5745"]);
    assert_eq!(channel(&mut lab, root), "5745");
    assert_eq!(state(&mut lab, root), "up");
}

#[test]
fn settling_waits_for_a_root_that_listens_and_not_for_a_link_that_cannot_be() {
    let (mut lab, root, _, link) = pair("5500");
    set(&mut lab, root, &["channel 5500"]);
    lab.settle(10 * MINUTE);
    assert!(link_up(&lab, link));
    assert!(lab.now() < 2 * MINUTE, "{}", lab.now());
    // Drowned for good: there is nothing to wait for.
    lab.set_rf_sources(vec![source("TOWER-B", 5500, 20, -20.0, 1.0)])
        .unwrap();
    lab.advance(MINUTE);
    assert!(!link_up(&lab, link));
    let before = lab.now();
    lab.settle(HOUR);
    assert!(lab.now() - before < MINUTE, "{}", lab.now() - before);
    // A root with nobody to find it is waited for as well.
    let mut lab = Lab::new("alone");
    let root = radio(&mut lab, "TOWER-A");
    set(&mut lab, root, &["role root", "channel 5500"]);
    lab.settle(10 * MINUTE);
    assert_eq!(state(&mut lab, root), "up");
    assert!((MINUTE..2 * MINUTE).contains(&lab.now()), "{}", lab.now());
}

// ------------------------------------------------------------------- the air

#[test]
fn the_public_tables_are_the_ones_the_air_uses() {
    for (width, quiet) in QUIET_CDBM {
        for loss in (60..=118).step_by(2) {
            let (mut lab, root, station, link) = pair("5745");
            lab.remove_link(link).unwrap();
            let link = air(&mut lab, root, station, f64::from(loss));
            if width > 20 {
                let offset = format!("offset {}", width / 2 - 10);
                set(&mut lab, root, &[&format!("width {width}"), &offset]);
            }
            lab.advance(10 * SECOND);
            let snr = i64::from(20 - loss) * 100 - quiet;
            let best = modulation(snr);
            assert_eq!(
                link_up(&lab, link),
                best.is_some(),
                "{width} MHz, {loss} dB"
            );
            let Some(here) = peer(&mut lab, station) else {
                assert!(best.is_none());
                continue;
            };
            let rate = rate_tenths(snr, width) as f64 / 10.0;
            assert_eq!((here.tx, here.rx), (rate, rate), "{width} MHz, {loss} dB");
            assert_eq!(here.noise, (quiet + 50).div_euclid(100));
        }
    }
}

/// The link of the specification's first worked example: 5755/40 at -55 dBm
/// both ways, and a neighbour on 5745 that its root hears at -70 dBm, on for
/// `busy` of the time.
fn worked_example(busy: f64) -> (Lab, NodeId, NodeId) {
    let (mut lab, root, station, _) = pair("5745");
    set(&mut lab, root, &["width 40", "offset 10", "tx-power 23"]);
    set(&mut lab, station, &["tx-power 23"]);
    lab.set_rf_sources(vec![source("TOWER-A", 5745, 20, -70.0, busy)])
        .unwrap();
    (lab, root, station)
}

#[test]
fn what_a_link_carries_follows_its_neighbours_second_by_second() {
    let (mut lab, root, station) = worked_example(0.6);
    advance_to(&mut lab, 10 * SECOND + 500_000);
    let mut mean = 0.0;
    for _ in 0..3600 {
        let (at_root, at_station) = (
            peer(&mut lab, root).unwrap(),
            peer(&mut lab, station).unwrap(),
        );
        let loud = at_root.noise == -70;
        let wanted = if loud {
            (-70, 15, 108.0)
        } else {
            (-92, 37, 360.0)
        };
        assert_eq!((at_root.noise, at_root.snr, at_root.rx), wanted);
        assert_eq!(at_station.tx, at_root.rx, "one direction, one rate");
        // Nobody disturbs the station: the other direction is as it was.
        assert_eq!(
            (at_station.noise, at_station.rx, at_root.tx),
            (-92, 360.0, 360.0)
        );
        mean += at_root.rx / 3600.0;
        lab.advance(SECOND);
    }
    // 0.4 x 360 + 0.6 x 108 = 208.8 Mbit/s of 360.
    assert!((mean / 360.0 - 0.58).abs() < 0.03, "{mean}");
}

/// The worked example with a host behind each radio and a flow of `bps`
/// from the station's to the root's.
fn with_hosts(mut lab: Lab, root: NodeId, station: NodeId, bps: u64) -> (Lab, u32) {
    for (name, mast, ip) in [("PC-A", root, "10.0.0.10"), ("PC-B", station, "10.0.0.20")] {
        let pc = lab.add_node("pc", Some(name), 0.0, 0.0).unwrap();
        lab.set_host_config(pc, host(ip, "255.255.255.0", None))
            .unwrap();
        lab.add_link(pc, "Ethernet0", mast, "GigabitEthernet0", CableKind::Auto)
            .unwrap();
    }
    lab.advance(20 * SECOND);
    let flow = lab
        .add_flow(FlowSpec {
            name: "upload".into(),
            src: "PC-B".into(),
            dst_ip: "10.0.0.10".into(),
            bps,
            pattern: FlowPattern::Constant,
            ..FlowSpec::default()
        })
        .unwrap();
    (lab, flow)
}

fn delivered(lab: &Lab) -> u64 {
    lab.flows()[0].2.delivered_octets
}

#[test]
fn a_flow_over_the_air_gets_what_the_link_carries_in_each_second() {
    let (lab, root, station) = worked_example(0.0);
    // More than the loud seconds carry, less than the quiet ones.
    let (mut lab, _) = with_hosts(lab, root, station, 300_000_000);
    lab.advance(5 * SECOND);
    // One neighbour leaves the link a slower rate, a louder one none at all.
    for (level, left) in [(-70.0, 108.0), (-40.0, 0.0)] {
        lab.set_rf_sources(vec![source("TOWER-A", 5745, 20, level, 0.4)])
            .unwrap();
        let (mut loud, mut quiet) = (0, 0);
        let mut before = delivered(&lab);
        for _ in 0..200 {
            lab.advance(SECOND / 2);
            let rate = peer(&mut lab, station).unwrap().tx;
            lab.advance(SECOND / 2);
            let octets = delivered(&lab) - before;
            before += octets;
            let mbps = octets as f64 * 8.0 / 1e6;
            let wanted = rate.min(300.0);
            assert!((mbps - wanted).abs() < 0.1, "{mbps} for {wanted}");
            if rate == left {
                loud += 1;
            } else {
                assert_eq!(rate, 360.0);
                quiet += 1;
            }
        }
        assert!(loud > 60 && quiet > 90, "{loud} loud, {quiet} quiet");
    }
}

/// The speed a lab tells of each radio port, in bit/s.
fn speeds<const N: usize>(lab: &Lab, nodes: [NodeId; N]) -> [u64; N] {
    nodes.map(|node| {
        let metrics = lab.metrics(node).unwrap();
        let port = metrics.interfaces.iter().find(|i| i.name == "Dot11Radio0");
        port.unwrap().speed_bps
    })
}

/// A root with two stations, a near one and a far one.
fn near_and_far() -> (Lab, NodeId, NodeId, NodeId) {
    let (mut lab, root, near, _) = pair("5745");
    set(&mut lab, root, &["max-stations 2"]);
    let far = radio(&mut lab, "TOWER-C");
    air(&mut lab, root, far, 100.0);
    set(
        &mut lab,
        far,
        &[
            "role non-root",
            "ssid TOWERS",
            "key 7Q2xLab",
            "scan-list 5745",
        ],
    );
    (lab, root, near, far)
}

/// How several stations share the air is not modelled: what goes out of their
/// root is held to what its best station receives, and the radios of all of
/// them show that station's speed.
#[test]
fn a_far_station_costs_a_near_one_of_the_same_root_nothing() {
    let (lab, root, near, far) = near_and_far();
    // From the host behind the root to the one behind the near station.
    let (mut lab, _) = with_hosts(lab, near, root, 100_000_000);
    let rates = [near, far].map(|node| peer(&mut lab, node).unwrap().rx);
    assert_eq!(rates, [173.3, 52.0]);
    assert_eq!(speeds(&lab, [root, near, far]), [174_000_000; 3]);
    let before = delivered(&lab);
    lab.advance(10 * SECOND);
    let mbps = (delivered(&lab) - before) as f64 * 8.0 / 1e7;
    assert!((mbps - 100.0).abs() < 0.5, "{mbps}");
    // Nor does it cost the near one its link when the far one is lost.
    let joined = peer(&mut lab, near).unwrap().uptime;
    interferer(&mut lab, source("TOWER-C", 5745, 20, -60.0, 1.0));
    lab.advance(10 * SECOND);
    assert_eq!(state(&mut lab, far), "searching");
    assert_eq!(peer(&mut lab, near).unwrap().uptime, joined + 10);
}

/// Nor is the first frame to a host nobody has heard of yet, which goes to
/// both: that one copy is lost says nothing of the other.
#[test]
fn what_a_root_sends_to_one_station_is_not_lost_in_the_noise_at_another() {
    let (lab, root, near, far) = near_and_far();
    let (mut lab, _) = with_hosts(lab, near, root, 1);
    let third = lab.add_node("pc", Some("PC-C"), 0.0, 0.0).unwrap();
    lab.set_host_config(third, host("10.0.0.30", "255.255.255.0", None))
        .unwrap();
    lab.add_link(third, "Ethernet0", far, "GigabitEthernet0", CableKind::Auto)
        .unwrap();
    lab.advance(20 * SECOND);
    let sender = lab.node_by_name("PC-B").unwrap();
    // The host behind the near station, and the one behind the far one.
    let hosts = ["10.0.0.10", "10.0.0.30"].map(|ip| ip.parse().unwrap());
    let probes = |lab: &mut Lab| hosts.map(|ip| lab.probe_ping(sender, ip));
    for known in [false, true] {
        for (loud_at, lost) in [("TOWER-B", 0), ("TOWER-C", 1)] {
            let noise = interferer(&mut lab, source(loud_at, 5745, 20, -50.0, 1.0));
            let probes = probes(&mut lab);
            let (there, why) = (&probes[1 - lost], &probes[lost].reason);
            assert!(there.ok, "{loud_at}, {known}: {}", there.reason);
            let said = format!("lost in the air: in this second {loud_at}, at the far end");
            assert!(why.contains(&said), "{why}");
            lab.clear_fault(noise);
        }
        // From here on the two hosts and the root know where each of them is.
        for ip in hosts {
            let replies = exec(&mut lab, sender, &format!("ping {ip}"));
            assert!(replies.contains("Reply from"), "{replies}");
        }
    }
}

#[test]
fn both_ends_of_a_radio_link_show_the_same_speed() {
    let (mut lab, root, station, _) = pair("5745");
    let both = |lab: &Lab| speeds(lab, [root, station]);
    // Not linked, a radio has its nominal speed.
    assert_eq!(both(&lab), [54_000_000; 2]);
    // 30 dBm one way and 10 the other across 78 dB, over -94.98: the top
    // modulation, and the one that asks for 22 dB.
    set(&mut lab, root, &["tx-power 30"]);
    set(&mut lab, station, &["tx-power 10"]);
    lab.advance(10 * SECOND);
    let at_station = peer(&mut lab, station).unwrap();
    assert_eq!((at_station.rx, at_station.tx), (173.3, 130.0));
    assert_eq!(both(&lab), [174_000_000; 2], "the better direction's");
    let shown = exec(&mut lab, station, "show interfaces Dot11Radio0");
    assert!(shown.contains("BW 174000 Kbit"), "{shown}");
    // It is what the link can do, not what it does this second.
    lab.set_rf_sources(vec![
        source("TOWER-A", 5745, 20, -70.0, 1.0),
        source("TOWER-B", 5745, 20, -60.0, 1.0),
    ])
    .unwrap();
    assert!(peer(&mut lab, station).unwrap().rx < 100.0);
    assert_eq!(both(&lab), [174_000_000; 2]);
    set(&mut lab, root, &["role off"]);
    assert_eq!(both(&lab), [54_000_000; 2]);
}

#[test]
fn the_noise_is_the_loudest_neighbour_and_never_their_sum() {
    let (mut lab, root, station, _) = linked_pair();
    let mut among = |levels: &[f64]| {
        let sources = levels
            .iter()
            .map(|level| source("TOWER-B", 5745, 20, *level, 1.0));
        lab.set_rf_sources(sources.collect()).unwrap();
        let seen = peer(&mut lab, station).unwrap();
        (seen.noise, seen.snr, seen.rx)
    };
    let alone = among(&[-75.0]);
    assert_eq!(alone, (-75, 17, 78.0));
    // Four as loud as one another would come to 6 dB more, and in whatever
    // order the lab lists them the loudest is the loudest.
    for crowd in [
        [-75.0, -75.0, -75.0, -75.0],
        [-75.0, -80.0, -94.0, -79.0],
        [-90.0, -80.0, -75.0, -76.0],
    ] {
        assert_eq!(among(&crowd), alone, "{crowd:?}");
    }
    // The floor is another figure: the quiet level, whoever transmits.
    let detail = exec(&mut lab, station, "show radio Dot11Radio0");
    assert!(detail.contains("\nnoise-floor: -95\n"), "{detail}");
    // And of the channel it is on, which is as wide as its root makes it and
    // not as it is set to itself.
    set(&mut lab, root, &["width 40", "offset 10"]);
    lab.advance(10 * SECOND);
    let detail = exec(&mut lab, station, "show radio Dot11Radio0");
    assert!(detail.contains("\nwidth: 20\n"), "{detail}");
    assert!(detail.contains("\nnoise-floor: -92\n"), "{detail}");
}

/// What is printed is rounded at the end and only there: -58.50 dBm over
/// -94.98 are 36.48 dB, although the two figures beside it read -58 and -95.
#[test]
fn the_signal_to_noise_is_not_the_difference_of_two_rounded_figures() {
    let (mut lab, root, station, link) = linked_pair();
    lab.remove_link(link).unwrap();
    air(&mut lab, root, station, 78.5);
    lab.advance(10 * SECOND);
    let seen = peer(&mut lab, station).unwrap();
    assert_eq!((seen.signal, seen.noise, seen.snr), (-58, -95, 36));
}

#[test]
fn a_penalty_takes_from_the_rate_and_shows_in_no_printed_figure() {
    let (mut lab, _, station, _) = linked_pair();
    let before = peer(&mut lab, station).unwrap();
    assert_eq!((before.snr, before.rx), (37, 173.3));
    // Far too weak to be heard, and it still costs 20 dB: 17 dB is the fifth
    // modulation, 78 Mbit/s.
    lab.set_rf_sources(vec![RfSource {
        penalty: Some(20.0),
        ..source("TOWER-B", 5745, 20, -115.0, 1.0)
    }])
    .unwrap();
    let after = peer(&mut lab, station).unwrap();
    assert_eq!(after, PeerRow { rx: 78.0, ..before });
    let printed = exec(&mut lab, station, "radio Dot11Radio0 scan rounds 1");
    assert_eq!(
        rows(&printed),
        [("5745".into(), -58, -95, "TOWER-A".into())],
        "{printed}"
    );
}

#[test]
fn a_penalty_costs_the_seconds_its_source_is_on_and_the_largest_counts_alone() {
    let (mut lab, _, station, _) = linked_pair();
    let costs = |db: f64, busy: f64| RfSource {
        penalty: Some(db),
        ..source("TOWER-B", 5745, 20, -115.0, busy)
    };
    // 37 dB less 20 is 17, and less both of them would be 7.
    lab.set_rf_sources(vec![costs(10.0, 1.0), costs(20.0, 1.0)])
        .unwrap();
    assert_eq!(peer(&mut lab, station).unwrap().rx, 78.0);
    // A source that is on for half the seconds costs nothing in the others.
    lab.set_rf_sources(vec![costs(20.0, 0.5)]).unwrap();
    let mut rates = BTreeMap::new();
    for _ in 0..200 {
        lab.advance(SECOND);
        let rate = peer(&mut lab, station).unwrap().rx;
        *rates.entry(rate.to_string()).or_insert(0) += 1;
    }
    let seconds = |rate: &str| rates.get(rate).copied().unwrap_or(0);
    let (on, off) = (seconds("78"), seconds("173.3"));
    assert!(on > 60 && off > 60 && on + off == 200, "{rates:?}");
}

#[test]
fn a_link_drops_ten_seconds_after_it_last_got_anything_through() {
    let (mut lab, root, station, link) = linked_pair();
    lab.advance(500_000);
    // At the root only: the station still hears its root as well as ever.
    let loud = lab.now();
    let noise = interferer(&mut lab, source("TOWER-A", 5745, 20, -40.0, 1.0));
    assert_eq!(peer(&mut lab, root).unwrap().rx, 0.0);
    assert_eq!(peer(&mut lab, station).unwrap().rx, 173.3);
    advance_to(&mut lab, loud + 10 * SECOND - 1);
    assert!(link_up(&lab, link));
    lab.advance(1);
    assert!(!link_up(&lab, link));
    assert_eq!(state(&mut lab, station), "searching");
    assert_eq!(state(&mut lab, root), "up", "it serves whoever comes");
    let log = exec(&mut lab, station, "show logging");
    assert!(
        log.contains("%RADIO-4-LOST: Interface Dot11Radio0, link to TOWER-A lost: nothing got through for 10 seconds\n"),
        "{log}"
    );
    // Its search passes the channel every two seconds and gets no answer ...
    lab.advance(HOUR + 700_000);
    assert_eq!(state(&mut lab, station), "searching");
    lab.take_events();
    // ... until the first time it passes after the noise has gone.
    let gone = lab.now();
    lab.clear_fault(noise);
    lab.advance(MINUTE);
    let first = loud + 15 * SECOND;
    let looks = (0..).map(|round| first + round * 2 * SECOND);
    let next = looks.into_iter().find(|at| *at >= gone).unwrap();
    assert_eq!(came_up(&lab.take_events(), station), [next]);
}

#[test]
fn a_moment_that_gets_through_starts_the_ten_seconds_again() {
    let (mut lab, _, station, link) = linked_pair();
    lab.advance(500_000);
    let noise = |lab: &mut Lab| interferer(lab, source("TOWER-B", 5745, 20, -40.0, 1.0));
    let first = noise(&mut lab);
    lab.advance(10 * SECOND - 2);
    lab.clear_fault(first);
    lab.advance(1);
    let again = lab.now();
    noise(&mut lab);
    lab.advance(10 * SECOND - 1);
    assert!(link_up(&lab, link));
    lab.advance(1);
    assert!(!link_up(&lab, link));
    let events = lab.take_events();
    assert_eq!(went(&events, station, "down"), [again + 10 * SECOND]);
}

/// Reads in every second what gets through each way, and says when the link has
/// to drop: at the end of ten in a row in which one end or the other could not
/// make out the one it is linked with, whichever of the two it was in each.
#[test]
fn a_link_in_a_restless_air_drops_after_ten_loud_seconds_in_a_row_and_not_before() {
    let (mut dropped, mut in_turns) = (0, 0);
    for (at_root, at_station) in [(0.7, 0.0), (0.8, 0.0), (0.0, 0.9), (0.5, 0.5)] {
        let (mut lab, root, station, link) = pair("5745");
        lab.set_rf_sources(vec![
            source("TOWER-A", 5745, 20, -40.0, at_root),
            source("TOWER-B", 5745, 20, -40.0, at_station),
        ])
        .unwrap();
        advance_to(&mut lab, 500_000);
        // Which ends were deaf, in the seconds in a row in which one was.
        let mut run: Vec<(bool, bool)> = Vec::new();
        for _ in 0..1200 {
            let was_up = link_up(&lab, link);
            let deaf = peer(&mut lab, root).map(|peer| (peer.rx == 0.0, peer.tx == 0.0));
            lab.take_events();
            lab.advance(SECOND / 2);
            // On the second: ten of them, all loud, and the link is gone now.
            match deaf {
                Some(ends) if ends != (false, false) => run.push(ends),
                _ => run.clear(),
            }
            let events = lab.take_events();
            if run.len() == 10 {
                assert_eq!(went(&events, station, "down"), [lab.now()]);
                dropped += 1;
                let one_end = run.iter().all(|ends| ends.0) || run.iter().all(|ends| ends.1);
                in_turns += usize::from(!one_end);
                run.clear();
            } else if was_up {
                assert!(went(&events, station, "down").is_empty(), "after {run:?}");
            }
            lab.advance(SECOND / 2);
        }
    }
    assert!(
        dropped > 20 && in_turns > 5,
        "{dropped}, {in_turns} in turns"
    );
}

/// A look that finds nothing for the noise is repeated when the search comes
/// round to the channel again, which takes it the whole of its list.
#[test]
fn a_search_the_noise_got_the_better_of_looks_again_once_in_every_round_of_its_list() {
    let (first, round) = (7 * SECOND, 6 * SECOND);
    let mut late = 0;
    for seed in 1..=20 {
        // 5745 is the second of three channels: looked at after 7 s, 13 s, ...
        let (lab, _, station, _) = pair("5765,5745,5785");
        let mut spec = lab.to_spec();
        spec.seed = seed;
        spec.rf = vec![source("TOWER-B", 5745, 20, -40.0, 0.7)];
        let mut lab = Lab::from_spec(&spec).unwrap();
        lab.advance(5 * MINUTE);
        let found = came_up(&lab.take_events(), station)[0];
        assert_eq!((found - first) % round, 0, "seed {seed}: {found}");
        late += usize::from(found > first);
    }
    assert!(late > 8, "{late}");
}

/// A root that can never be understood is no reason to miss one that can,
/// whichever of the two the station is told of first.
#[test]
fn a_root_too_faint_to_understand_does_not_hide_another_one() {
    for losses in [[78.0, 130.0], [130.0, 78.0]] {
        let (mut lab, _, station, link) = pair("5765,5745");
        lab.remove_link(link).unwrap();
        for (name, loss) in ["HILL", "VALLEY"].into_iter().zip(losses) {
            let root = radio(&mut lab, name);
            air(&mut lab, root, station, loss);
            set(
                &mut lab,
                root,
                &["role root", "ssid TOWERS", "key 7Q2xLab", "channel 5745"],
            );
        }
        lab.advance(MINUTE);
        let found = peer(&mut lab, station).map(|peer| peer.signal);
        assert_eq!(found, Some(-58), "{losses:?}");
        assert_eq!(came_up(&lab.take_events(), station), [7 * SECOND]);
    }
}

/// What the air holds is read ahead for minutes at a time. What lies beyond
/// is not lost, and not late.
#[test]
fn what_the_air_brings_hours_from_now_comes_at_its_own_second() {
    let (mut lab, _, station, _) = pair("5745");
    // Too loud for anything until five, quiet until nine, and loud for good.
    let hours = (0..168)
        .map(|hour| f64::from(u8::from(!(5..9).contains(&hour))))
        .collect();
    lab.set_rf_sources(vec![RfSource {
        busy: RfBusy::Weekly(hours),
        ..source("TOWER-A", 5745, 20, -40.0, 1.0)
    }])
    .unwrap();
    lab.take_events();
    lab.advance(12 * HOUR);
    let events = lab.take_events();
    // Its search passes the channel at 5 s and every two seconds from there.
    assert_eq!(came_up(&events, station), [5 * HOUR + SECOND]);
    assert_eq!(went(&events, station, "down"), [9 * HOUR + 10 * SECOND]);
}

#[test]
fn a_frame_sent_in_a_second_that_carries_nothing_is_lost() {
    let (lab, root, station, _) = pair("5745");
    let (mut lab, _) = with_hosts(lab, root, station, 1);
    let pc = lab.node_by_name("PC-B").unwrap();
    let gateway = "10.0.0.10".parse().unwrap();
    // While it is quiet the two learn each other's address.
    exec(&mut lab, pc, "ping 10.0.0.10");
    // Half the seconds are too loud at the root for anything.
    lab.set_rf_sources(vec![source("TOWER-A", 5745, 20, -40.0, 0.5)])
        .unwrap();
    lab.set_capture(true);
    let (mut through, mut lost) = (0, 0);
    let second = lab.now() / SECOND + 1;
    for number in second..second + 60 {
        advance_to(&mut lab, number * SECOND + 200_000);
        let Some(at_root) = peer(&mut lab, root) else {
            continue;
        };
        lab.take_events();
        let trace = lab.start_trace(pc, gateway, PduKind::Icmp).unwrap();
        lab.advance(300_000);
        let events = lab.take_events();
        let answered = events.iter().any(
            |event| matches!(event, LabEvent::TraceDone { trace: t, ok: true, .. } if *t == trace),
        );
        // It is the way to the noise that nothing gets through on: what the
        // station sends is lost, and what the root sends is not.
        let drowned = events.iter().any(|event| {
            matches!(event, LabEvent::Packet(p) if p.trace == Some(trace) && p.at == station
                && p.decision.contains("cannot make out even the slowest rate"))
        });
        assert_eq!(answered, at_root.rx > 0.0, "second {number}");
        assert_eq!(drowned, !answered, "second {number}");
        // The instant probe answers for this very moment, and gives the reason.
        let probe = lab.probe_ping(pc, gateway);
        assert_eq!(probe.ok, answered, "second {number}: {}", probe.reason);
        let why = probe.reason.contains("lost in the air");
        assert_eq!(why, !answered, "second {number}: {}", probe.reason);
        // Where a flow goes is another question than what gets through.
        let flow = &lab.flows()[0].2;
        assert!(flow.active, "second {number}: {}", flow.reason);
        if answered {
            through += 1;
        } else {
            lost += 1;
        }
    }
    assert!(through > 10 && lost > 10, "{through} through, {lost} lost");
}

#[test]
fn a_neighbour_that_is_loud_in_office_hours_leaves_the_night_alone() {
    let (mut lab, _, station, _) = pair("5745");
    // Monday to Friday, eight to five.
    let hours = (0..168)
        .map(|hour| f64::from(u8::from(hour / 24 < 5 && (8..17).contains(&(hour % 24)))))
        .collect();
    lab.set_rf_sources(vec![RfSource {
        busy: RfBusy::Weekly(hours),
        ..source("TOWER-B", 5745, 20, -75.0, 1.0)
    }])
    .unwrap();
    for (day, name) in ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun", "Mon"]
        .into_iter()
        .enumerate()
    {
        // From the first moment of an hour on, and to the last one of it.
        for (hour, minute, working) in
            [(7, 30, false), (8, 0, true), (16, 30, true), (17, 0, false)]
        {
            advance_to(&mut lab, (day as u64 * 24 + hour) * HOUR + minute * MINUTE);
            let clock = exec(&mut lab, station, "show clock");
            assert!(
                clock.contains(&format!("{hour:02}:{minute:02}:00 UTC {name}")),
                "{clock}"
            );
            let loud = working && !matches!(name, "Sat" | "Sun");
            let noise = peer(&mut lab, station).unwrap().noise;
            assert_eq!(noise, if loud { -75 } else { -95 }, "{clock}");
        }
    }
}

#[test]
fn an_interferer_comes_and_goes_and_one_with_a_known_address_takes_its_place() {
    let (mut lab, _, station, _) = linked_pair();
    lab.set_rf_sources(vec![source("TOWER-B", 5745, 20, -80.0, 1.0)])
        .unwrap();
    // As the lab tells it, a source can be told apart from every other.
    let listed = lab.rf_sources();
    let known = &listed[0];
    let noise = |lab: &mut Lab| peer(lab, station).unwrap().noise;
    assert_eq!(noise(&mut lab), -80);
    // A louder one beside it, which says no more of itself than that.
    let louder = interferer(&mut lab, source("TOWER-B", 5745, 20, -65.0, 1.0));
    assert_eq!(noise(&mut lab), -65);
    let scan = "radio Dot11Radio0 scan rounds 1";
    let printed = exec(&mut lab, station, scan);
    let row = format!(
        "02:5e:00:00:00:{louder:02x}  NEIGHBOR  5745     20     -65     -80    fault-{louder}\n"
    );
    assert!(printed.contains(&row), "{printed}");
    lab.advance(10 * SECOND);
    // The known one falls silent.
    let silent = interferer(
        &mut lab,
        RfSource {
            busy: RfBusy::Constant(0.0),
            ..known.clone()
        },
    );
    lab.clear_fault(louder);
    assert_eq!(noise(&mut lab), -95);
    // Still a source to be decoded, and only once.
    let printed = exec(&mut lab, station, scan);
    assert_eq!(printed.matches("02:00:5e:20:00:01").count(), 1, "{printed}");
    // With nothing to decode either, it is gone altogether.
    let gone = interferer(
        &mut lab,
        RfSource {
            busy: RfBusy::Constant(0.0),
            decodable: false,
            ..known.clone()
        },
    );
    let printed = exec(&mut lab, station, scan);
    assert!(!printed.contains("02:00:5e:20:00:01"), "{printed}");
    lab.clear_fault(gone);
    lab.advance(10 * SECOND);
    lab.clear_fault(silent);
    assert_eq!(noise(&mut lab), -80);
    // The lab's own list never knew of any of it.
    assert_eq!(lab.rf_sources(), listed);
}

/// The nodes the lab has said to look at again since it was last asked.
fn changed(lab: &mut Lab) -> Vec<NodeId> {
    let nodes: BTreeSet<NodeId> = lab
        .take_events()
        .into_iter()
        .filter_map(|event| match event {
            LabEvent::NodeChanged { node } => Some(node),
            _ => None,
        })
        .collect();
    nodes.into_iter().collect()
}

/// A screen that shows a radio reads it again when it is told to, and not
/// before: what it is not told of it shows wrong.
#[test]
fn a_lab_says_which_radio_to_look_at_again_when_it_or_its_air_is_another() {
    let (mut lab, root, station, _) = linked_pair();
    let noise = interferer(&mut lab, source("TOWER-B", 5745, 20, -70.0, 1.0));
    assert_eq!(changed(&mut lab), [station]);
    lab.clear_fault(noise);
    assert_eq!(changed(&mut lab), [station]);
    // In the lab's own list one that is gone counts as much as one that came.
    lab.set_rf_sources(vec![source("TOWER-A", 5745, 20, -70.0, 1.0)])
        .unwrap();
    assert_eq!(changed(&mut lab), [root]);
    lab.set_rf_sources(vec![source("TOWER-B", 5745, 20, -70.0, 1.0)])
        .unwrap();
    assert_eq!(changed(&mut lab), [root, station]);
    lab.set_rf_sources(Vec::new()).unwrap();
    assert_eq!(changed(&mut lab), [station]);
    // A root nobody has found is up before radar sends it on and up after, and
    // it is another channel that it is up on.
    let mut lab = Lab::new("alone");
    let root = radio(&mut lab, "TOWER-A");
    set(
        &mut lab,
        root,
        &["role root", "scan-list 5745,5765", "channel 5745"],
    );
    radar(&mut lab, root, 5745);
    lab.advance(10 * SECOND - 1);
    changed(&mut lab);
    lab.advance(1);
    assert_eq!(changed(&mut lab), [root]);
    assert_eq!(
        (state(&mut lab, root), channel(&mut lab, root)),
        ("up".into(), "5765".into())
    );
}

// ------------------------------------------------- the lab file and its edits

#[test]
fn a_labs_air_is_saved_with_it_and_a_lab_without_one_as_before() {
    let (mut lab, _, _, _) = pair("5745");
    let plain = serde_json::to_value(lab.to_spec()).unwrap();
    assert!(plain.get("rf").is_none(), "{plain}");
    let written = serde_json::json!({
        "node": "TOWER-A", "centre_mhz": 5755, "width_mhz": 40, "level_dbm": -70.5,
        "decodable": true, "busy": {"weekly": vec![0.25; 168]}, "penalty": 3.0,
        "control_mhz": 5765, "address": "02:aa:bb:cc:dd:ee", "ssid": "SHOP", "name": "shop-1"
    });
    let short = serde_json::json!({"node": "TOWER-B", "centre_mhz": 5745, "level_dbm": -70.0});
    let sources: Vec<RfSource> =
        serde_json::from_value(serde_json::json!([written, short])).unwrap();
    assert_eq!(sources[1], source("TOWER-B", 5745, 20, -70.0, 1.0));
    lab.set_rf_sources(sources.clone()).unwrap();
    let spec = lab.to_spec();
    assert_eq!(spec.rf[0], sources[0]);
    let json = serde_json::to_value(&spec).unwrap();
    assert_eq!(json["rf"][0], written);
    // The file says what a scan prints, also where it was left to the lab.
    assert_eq!(
        json["rf"][1],
        serde_json::json!({
            "node": "TOWER-B", "centre_mhz": 5745, "width_mhz": 20, "level_dbm": -70.0,
            "decodable": true, "busy": {"constant": 1.0},
            "address": "02:00:5e:20:00:02", "name": "nb-2"
        })
    );
    let read: LabSpec = serde_json::from_value(json).unwrap();
    let mut again = Lab::from_spec(&read).unwrap();
    assert_eq!(again.to_spec(), spec);
    // What was read is what is heard.
    again.advance(10 * SECOND);
    let station = again.node_by_name("TOWER-B").unwrap();
    assert_eq!(peer(&mut again, station).unwrap().noise, -70);
    // A source that does not say where it is or how loud is not a source.
    for missing in ["node", "centre_mhz", "level_dbm"] {
        let mut short = short.clone();
        short.as_object_mut().unwrap().remove(missing);
        assert!(
            serde_json::from_value::<RfSource>(short).is_err(),
            "{missing}"
        );
    }
}

#[test]
fn a_source_that_cannot_be_is_refused_and_nothing_changes() {
    let (mut lab, _, station, _) = linked_pair();
    lab.add_node("switch", Some("SW1"), 0.0, 0.0).unwrap();
    let good = source("TOWER-B", 5745, 20, -70.0, 1.0);
    lab.set_rf_sources(vec![good.clone()]).unwrap();
    let taken = lab.rf_sources();
    let with = |change: fn(&mut RfSource)| {
        let mut bad = good.clone();
        change(&mut bad);
        bad
    };
    let week = |hours: usize| RfBusy::Weekly(vec![0.5; hours]);
    let mut short_week = good.clone();
    short_week.busy = week(167);
    let mut wild_week = good.clone();
    wild_week.busy = RfBusy::Weekly([vec![0.5; 167], vec![1.5]].concat());
    for (bad, why) in [
        (with(|s| s.node = "TOWER-X".into()), "TOWER-X"),
        (with(|s| s.node = "SW1".into()), "SW1 has no radio"),
        (with(|s| s.centre_mhz = 999), "1000 to 100000 MHz"),
        (with(|s| s.centre_mhz = u32::MAX), "1000 to 100000 MHz"),
        (with(|s| s.width_mhz = 0), "wide, not 0"),
        (with(|s| s.width_mhz = 60), "wide, not 60"),
        (with(|s| s.level_dbm = 0.5), "-120 to 0 dBm"),
        (with(|s| s.level_dbm = -120.5), "-120 to 0 dBm"),
        (with(|s| s.level_dbm = f64::NAN), "-120 to 0 dBm"),
        (with(|s| s.width_mhz = 10), "cannot decode a 10 MHz"),
        (with(|s| s.busy = RfBusy::Constant(1.01)), "0 to 1"),
        (with(|s| s.busy = RfBusy::Constant(-0.1)), "0 to 1"),
        (with(|s| s.busy = RfBusy::Constant(f64::NAN)), "0 to 1"),
        (short_week, "168 hours, not 167"),
        (wild_week, "0 to 1, not 1.5"),
        (with(|s| s.penalty = Some(-1.0)), "0 to 60 dB"),
        (with(|s| s.penalty = Some(60.5)), "0 to 60 dB"),
        (with(|s| s.penalty = Some(f64::INFINITY)), "0 to 60 dB"),
        (with(|s| s.control_mhz = Some(5765)), "5765 is not"),
        (with(|s| s.address = Some("nonsense".into())), "nonsense"),
        (
            with(|s| s.address = Some("01:00:5e:00:00:01".into())),
            "01:00",
        ),
        (
            with(|s| s.address = Some("00:00:00:00:00:00".into())),
            "00:00",
        ),
        (with(|s| s.ssid = Some("two words".into())), "two words"),
        (with(|s| s.name = Some(String::new())), "a scan can print"),
    ] {
        let sources = vec![source("TOWER-B", 5765, 20, -40.0, 1.0), bad.clone()];
        let error = lab.set_rf_sources(sources).unwrap_err().to_string();
        assert!(error.contains(why), "{why}: {error}");
        let fault = lab.inject(Fault::Interferer {
            source: bad.clone(),
        });
        let error = fault.unwrap_err().to_string();
        assert!(error.contains(why), "{why}: {error}");
        // A lab file that states it is no lab, rather than one with less in
        // its air than the file says.
        let mut spec = lab.to_spec();
        spec.rf.push(bad);
        let error = Lab::from_spec(&spec).err().unwrap().to_string();
        assert!(error.contains(why), "{why}: {error}");
    }
    // Two of one address at one radio are one too many; at two radios they
    // are one transmitter that both hear.
    let twin = |node: &str| RfSource {
        address: Some("02:00:00:00:00:09".into()),
        ..source(node, 5745, 20, -70.0, 1.0)
    };
    let error = lab
        .set_rf_sources(vec![twin("TOWER-A"), good.clone(), twin("TOWER-A")])
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("source 3") && error.contains("source 1"),
        "{error}"
    );
    let too_many = vec![good.clone(); 4097];
    let error = lab.set_rf_sources(too_many).unwrap_err().to_string();
    assert!(error.contains("4096"), "{error}");
    assert_eq!(lab.rf_sources(), taken);
    assert_eq!(peer(&mut lab, station).unwrap().noise, -70);
    assert_eq!(lab.faults(), []);
    lab.set_rf_sources(vec![twin("TOWER-A"), twin("TOWER-B")])
        .unwrap();
    // As many as there may be, all of them far from the link's channel.
    lab.set_rf_sources(vec![source("TOWER-B", 5180, 20, -70.0, 1.0); 4096])
        .unwrap();
    assert_eq!(lab.rf_sources().len(), 4096);
}

#[test]
fn a_transmitter_two_radios_hear_is_on_at_both_in_the_same_seconds() {
    let (mut lab, root, station, _) = linked_pair();
    let heard = |node: &str, address: &str| RfSource {
        address: Some(address.to_string()),
        ..source(node, 5745, 20, -75.0, 0.5)
    };
    let together = |lab: &mut Lab, a: &str, b: &str| {
        lab.set_rf_sources(vec![heard("TOWER-A", a), heard("TOWER-B", b)])
            .unwrap();
        (0..200)
            .filter(|_| {
                lab.advance(SECOND);
                let noise = |lab: &mut Lab, node| peer(lab, node).unwrap().noise;
                noise(lab, root) == noise(lab, station)
            })
            .count()
    };
    let one = "02:00:00:00:00:01";
    assert_eq!(together(&mut lab, one, one), 200);
    let apart = together(&mut lab, one, "02:00:00:00:00:02");
    assert!((60..140).contains(&apart), "{apart}");
}

#[test]
fn a_source_follows_its_radio_to_a_new_name_and_leaves_with_it() {
    let (mut lab, root, station, _) = linked_pair();
    lab.set_rf_sources(vec![
        source("TOWER-A", 5745, 20, -80.0, 0.5),
        source("TOWER-B", 5745, 20, -75.0, 0.5),
    ])
    .unwrap();
    interferer(&mut lab, source("TOWER-B", 5745, 20, -90.0, 1.0));
    radar(&mut lab, root, 5500);
    lab.inject(Fault::ScanNeverEnds { node: root }).unwrap();
    lab.rename_node(station, "HILL").unwrap();
    assert_eq!(lab.rf_sources()[1].node, "HILL");
    assert!(
        matches!(&lab.faults()[0].1, Fault::Interferer { source } if source.node == "HILL"),
        "{:?}",
        lab.faults()
    );
    // When a neighbour transmits is its own affair, whatever its place in the
    // lab's list: a mast that is taken away changes nothing for the others.
    let seconds = |lab: &mut Lab| -> Vec<bool> {
        let mut twin = Lab::from_spec(&lab.to_spec()).unwrap();
        let hill = twin.node_by_name("HILL").unwrap();
        let far = twin.node_by_name("TOWER-A");
        let mast = far.unwrap_or_else(|| {
            let mast = radio(&mut twin, "TOWER-A");
            air(&mut twin, mast, hill, 78.0);
            mast
        });
        set(
            &mut twin,
            mast,
            &["role root", "ssid TOWERS", "key 7Q2xLab", "channel 5745"],
        );
        advance_to(&mut twin, MINUTE);
        (0..60)
            .map(|_| {
                twin.advance(SECOND);
                peer(&mut twin, hill).unwrap().noise == -75
            })
            .collect()
    };
    let before = seconds(&mut lab);
    lab.remove_node(root).unwrap();
    let left = lab.rf_sources();
    assert_eq!(left.len(), 1);
    assert_eq!((left[0].node.as_str(), left[0].level_dbm), ("HILL", -75.0));
    assert_eq!(seconds(&mut lab), before);
    assert_eq!(lab.faults().len(), 1, "{:?}", lab.faults());
    lab.remove_node(station).unwrap();
    assert_eq!((lab.rf_sources(), lab.faults()), (vec![], vec![]));
}

#[test]
fn a_source_keeps_its_address_whatever_becomes_of_the_list() {
    let (mut lab, root, station, _) = linked_pair();
    let neighbour = |node: &str| source(node, 5745, 20, -70.0, 0.5);
    let sources = [["TOWER-A"; 3], ["TOWER-B"; 3]].concat();
    lab.set_rf_sources(sources.into_iter().map(neighbour).collect())
        .unwrap();
    let numbers = |lab: &Lab| -> Vec<String> {
        let sources = lab.rf_sources();
        let called = sources.iter().map(|s| (s.address.clone(), s.name.clone()));
        called
            .map(|(address, name)| {
                let number = name.unwrap().replace("nb-", "");
                assert_eq!(address, Some(format!("02:00:5e:20:00:0{number}")));
                number
            })
            .collect()
    };
    assert_eq!(numbers(&lab), ["1", "2", "3", "4", "5", "6"]);
    // The first is taken out and another put in, at the place of one that
    // still has that place's address, though at the other mast.
    let mut sources = lab.rf_sources();
    sources.remove(0);
    sources.push(neighbour("TOWER-A"));
    lab.set_rf_sources(sources).unwrap();
    assert_eq!(numbers(&lab), ["2", "3", "4", "5", "6", "7"]);
    // A mast goes with all it heard, and two more come where it was not.
    lab.remove_node(root).unwrap();
    assert_eq!(numbers(&lab), ["4", "5", "6"]);
    let mut sources = lab.rf_sources();
    sources.extend([neighbour("TOWER-B"), neighbour("TOWER-B")]);
    sources[4].name = Some("shop".into());
    lab.set_rf_sources(sources).unwrap();
    let printed = exec(&mut lab, station, "radio Dot11Radio0 scan rounds 1");
    let found: Vec<(&str, &str)> = printed
        .lines()
        .skip(1)
        .map(|row| (&row[..17], row.rsplit(' ').next().unwrap()))
        .collect();
    assert_eq!(
        found,
        [
            ("02:00:5e:20:00:04", "nb-4"),
            ("02:00:5e:20:00:05", "nb-5"),
            ("02:00:5e:20:00:06", "nb-6"),
            ("02:00:5e:20:00:07", "nb-7"),
            ("02:00:5e:20:00:08", "shop"),
        ],
        "{printed}"
    );
}

#[test]
fn a_radio_fault_is_refused_where_there_is_no_radio_to_have_it() {
    let (mut lab, root, _, _) = linked_pair();
    let switch = lab.add_node("switch", Some("SW1"), 0.0, 0.0).unwrap();
    for (fault, why) in [
        (
            Fault::Radar {
                node: switch,
                control_mhz: 5500,
            },
            "SW1 has no radio",
        ),
        (Fault::ScanNeverEnds { node: switch }, "SW1 has no radio"),
        (
            Fault::Radar {
                node: root,
                control_mhz: 4899,
            },
            "4900 to 6100",
        ),
        (
            Fault::Radar {
                node: root,
                control_mhz: 6101,
            },
            "4900 to 6100",
        ),
        (Fault::ScanNeverEnds { node: 999 }, "999"),
    ] {
        let error = lab.inject(fault.clone()).unwrap_err().to_string();
        assert!(error.contains(why), "{fault:?}: {error}");
    }
    assert_eq!(lab.faults(), []);
}

#[test]
fn the_radio_faults_have_one_form_each_on_the_wire() {
    for (json, fault) in [
        (
            serde_json::json!({"radar": {"node": 1, "control_mhz": 5500}}),
            Fault::Radar {
                node: 1,
                control_mhz: 5500,
            },
        ),
        (
            serde_json::json!({"scan_never_ends": {"node": 2}}),
            Fault::ScanNeverEnds { node: 2 },
        ),
        (
            serde_json::json!({"interferer": {"source": {
                "node": "TOWER-A", "centre_mhz": 5745, "width_mhz": 20, "level_dbm": -70.0,
                "decodable": true, "busy": {"constant": 0.6}
            }}}),
            Fault::Interferer {
                source: source("TOWER-A", 5745, 20, -70.0, 0.6),
            },
        ),
    ] {
        assert_eq!(serde_json::to_value(&fault).unwrap(), json);
        assert_eq!(serde_json::from_value::<Fault>(json).unwrap(), fault);
    }
}

// ----------------------------------------------------------------- the clock

/// One hour of everything at once, with the clock moved on in `steps` equal
/// parts between one thing a person does and the next: neighbours that come
/// and go and drown the link at times, radar, a scan, a flow.
fn restless_hour(steps: u64) -> (Vec<String>, Vec<String>) {
    let (lab, root, station, _) = pair("5745,5500,5765");
    let (mut lab, _) = with_hosts(lab, root, station, 300_000_000);
    set(
        &mut lab,
        root,
        &["scan-list 5500,5765,5745", "channel 5500"],
    );
    lab.set_rf_sources(vec![
        source("TOWER-A", 5500, 20, -45.0, 0.85),
        source("TOWER-B", 5775, 40, -50.0, 0.9),
        source("TOWER-B", 5745, 20, -70.0, 0.5),
    ])
    .unwrap();
    lab.take_events();
    let mut said = Vec::new();
    let mut walk = |lab: &mut Lab, span: u64| {
        for _ in 0..steps {
            lab.advance(span / steps);
            // Seen as they come: when nobody asks, they are the same.
            said.extend(lab.take_events().into_iter().filter_map(|e| match e {
                LabEvent::Syslog {
                    node, time, line, ..
                } => Some(format!("{node} {time} {line}")),
                LabEvent::LinkState { link, up } => Some(format!("link {link} {up}")),
                _ => None,
            }));
        }
    };
    walk(&mut lab, 20 * MINUTE);
    let fault = radar(&mut lab, root, 5500);
    walk(&mut lab, 20 * MINUTE);
    lab.clear_fault(fault);
    let console = lab.console_open(station).unwrap();
    typed(&mut lab, console, "enable");
    typed(&mut lab, console, "");
    typed(&mut lab, console, "radio Dot11Radio0 scan rounds 20");
    walk(&mut lab, 20 * MINUTE);
    // The table only: how the log lines after it are grouped on a console
    // does depend on how often somebody looks.
    let printed = output(&mut lab, console);
    let table = printed.split("TOWER-B#").next().unwrap().to_string();
    let mut reads = vec![table, delivered(&lab).to_string()];
    for node in [root, station] {
        for read in [
            "show radio peers",
            "show radio Dot11Radio0",
            "show logging",
            "show interfaces Dot11Radio0",
        ] {
            reads.push(exec(&mut lab, node, read));
        }
    }
    (said, reads)
}

#[test]
fn one_advance_and_a_thousand_give_the_same_instants_in_a_restless_air() {
    let (one, one_reads) = restless_hour(1);
    let (many, many_reads) = restless_hour(1000);
    pretty_assertions::assert_eq!(one, many);
    pretty_assertions::assert_eq!(one_reads, many_reads);
    // The hour held what it was meant to.
    let count = |what: &str| one.iter().filter(|line| line.contains(what)).count();
    assert!(count("%RADIO-4-LOST") > 5, "{one:#?}");
    assert_eq!(count("%RADIO-4-RADAR"), 1);
    assert!(one_reads[0].contains("nb-2"), "{}", one_reads[0]);
    assert!(one_reads[1].parse::<u64>().unwrap() > 0);
}

/// A lab file made from a lab in which a link is up behaves as that lab does:
/// nothing about the air is remembered anywhere but in the file.
#[test]
fn a_lab_reopened_from_its_file_has_the_same_air() {
    let (mut lab, station) = crowd(99);
    let mut twin = Lab::from_spec(&lab.to_spec()).unwrap();
    advance_to(&mut twin, lab.now());
    for _ in 0..60 {
        lab.advance(SECOND);
        twin.advance(SECOND);
        let (a, b) = (peer(&mut lab, station), peer(&mut twin, station));
        assert_eq!(a.map(|p| (p.noise, p.rx)), b.map(|p| (p.noise, p.rx)));
    }
}
