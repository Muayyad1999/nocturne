//! Surveys as bins: their states, the link's own peer, and several surveys
//! of one end combined.

use super::{NOV_21, spec_bin_constants};
use crate::{
    Bin, BinConstants, BinState, Bins, Channel, Coverage, End, Measures, Peer, Survey,
    SurveyNetwork, SurveyRow, combine, db, lin,
};

/// The bins of 5745/20.
const BINS_5745: [u32; 4] = [5735, 5740, 5745, 5750];

fn survey(id: &str, end: End, measures: Measures) -> Survey {
    Survey {
        id: id.to_string(),
        link_id: Some("link-1".to_string()),
        device_id: format!("dev-{}", if end == End::Master { "m" } else { "s" }),
        interface: "wlan1".to_string(),
        end,
        change_id: format!("change-{id}"),
        survey: "scan".to_string(),
        measures,
        started_at: NOV_21,
        finished_at: NOV_21 + 40_000,
        outage_s: Some(41),
        covered: Coverage::default(),
        rows: Vec::new(),
        networks: Vec::new(),
        removed: Vec::new(),
        ok: true,
        error: None,
        unverified: true,
        noise_floor_dbm: None,
        working: None,
    }
}

/// A `usage` survey of one 20 MHz channel.
fn usage(id: &str, control_mhz: u32, busy_pct: f64, floor: f64, strongest: Option<f64>) -> Survey {
    let mut survey = survey(id, End::Master, Measures::Usage);
    survey.rows = vec![SurveyRow {
        control_mhz,
        width_mhz: Some(20),
        busy_pct: Some(busy_pct),
        noise_floor_dbm: Some(floor),
        max_signal_dbm: strongest,
        ..SurveyRow::default()
    }];
    survey
}

fn network(
    address: &str,
    control_mhz: u32,
    width_mhz: u32,
    offset_mhz: i32,
    signal: i32,
) -> SurveyNetwork {
    SurveyNetwork {
        address: address.to_string(),
        control_mhz,
        width_mhz: Some(width_mhz),
        offset_mhz: Some(offset_mhz),
        signal_dbm: Some(signal),
        ..SurveyNetwork::default()
    }
}

/// A `networks` survey that walked `covered`, on a radio working on 5755/40
/// with a noise floor of -95 dBm.
fn scan(id: &str, end: End, covered: &[u32], networks: Vec<SurveyNetwork>) -> Survey {
    let mut survey = survey(id, end, Measures::Networks);
    survey.covered = Coverage {
        known: true,
        control_mhz: covered.to_vec(),
    };
    survey.networks = networks;
    survey.noise_floor_dbm = Some(-95);
    survey.working = Some(Channel::new(5745, 40, 10));
    survey
}

fn bins(survey: &Survey, in_busy_hours: bool) -> Bins {
    survey.bins(&Peer::default(), &spec_bin_constants(), in_busy_hours)
}

fn at(bins: &Bins, k: u32) -> Bin {
    *bins.get(k).unwrap_or_else(|| panic!("no bin at {k}"))
}

#[test]
fn several_surveys_of_one_end_combine_by_the_worst_bin() {
    // Three usage surveys of 5745/20 at the master: 03:00, 21:00 and 20:00.
    let night = bins(&usage("night", 5745, 10.0, -95.0, Some(-70.0)), false);
    let late = bins(&usage("late", 5745, 60.0, -97.0, Some(-78.0)), true);
    let evening = bins(&usage("evening", 5745, 30.0, -96.0, Some(-75.0)), true);
    let spread = db(4.0);

    let combined = combine([&night, &late, &evening]);
    for k in BINS_5745 {
        let bin = at(&combined, k);
        assert_eq!(bin.state, BinState::Measured);
        // The largest of each figure, wherever it came from: the busy share
        // of 21:00, the level and the floor of 03:00. Not the newest survey
        // (-78 dBm, -97 dBm) and not the mean of the three.
        assert_eq!(bin.b, 0.6);
        assert_eq!(bin.p_dbm, -70.0 - spread);
        assert_eq!(bin.q_dbm, -95.0 - spread);
        assert!(bin.measured_in_busy_hours);
    }
    // Nothing outside the channel was surveyed: unknown, not quiet.
    assert_eq!(combined.state(5730), None);
    assert_eq!(combined.state(5755), None);
    // The order the surveys come in does not matter.
    assert_eq!(combine([&evening, &night, &late]), combined);
    // A figure from 03:00 alone was measured outside the busy hours.
    assert!(!at(&combine([&night]), 5745).measured_in_busy_hours);

    // Where a survey measured the bin, a network another survey merely heard
    // there is not counted, however strong.
    let heard_strongly = bins(
        &scan(
            "heard",
            End::Master,
            &[5745],
            vec![network("02:00:00:00:00:01", 5745, 20, 0, -50)],
        ),
        true,
    );
    assert_eq!(combine([&heard_strongly, &night, &late]), combined);
    // Nor is the floor it was heard over, however high: how quiet the bin is
    // was measured too.
    let mut noisy = scan(
        "noisy",
        End::Master,
        &[5745],
        vec![network("02:00:00:00:00:01", 5745, 20, 0, -50)],
    );
    noisy.noise_floor_dbm = Some(-60);
    assert_eq!(combine([&bins(&noisy, true), &night, &late]), combined);
    assert_eq!(combine([&night, &late, &bins(&noisy, true)]), combined);

    // Where nothing measured it, the strongest network any survey heard.
    let heard_faint = bins(
        &scan(
            "faint",
            End::Master,
            &[5745, 5765],
            vec![network("02:00:00:00:00:02", 5745, 20, 0, -72)],
        ),
        false,
    );
    let heard_only = combine([&heard_faint, &heard_strongly]);
    for k in BINS_5745 {
        let bin = at(&heard_only, k);
        assert_eq!(bin.state, BinState::Heard);
        assert_eq!(bin.p_dbm, -50.0 - spread);
        assert_eq!(bin.b, 1.0);
    }
    // And nothing decoded only where no survey decoded anything.
    let decoded_elsewhere = bins(
        &scan(
            "elsewhere",
            End::Master,
            &[5765],
            vec![network("02:00:00:00:00:03", 5765, 20, 0, -81)],
        ),
        false,
    );
    assert_eq!(at(&heard_faint, 5765).state, BinState::NothingDecoded);
    let both = combine([&heard_faint, &decoded_elsewhere]);
    assert_eq!(at(&both, 5765).state, BinState::Heard);
    assert_eq!(at(&both, 5765).p_dbm, -81.0 - spread);
    assert_eq!(at(&both, 5745).state, BinState::Heard);
}

#[test]
fn a_busy_bin_with_no_level_is_an_assumption() {
    // A usage survey at 21:00 that measured 40 % busy on 5745/20 and printed
    // a noise floor but no level.
    let no_level = bins(&usage("no-level", 5745, 40.0, -95.0, None), true);
    let floor = -95.0 - db(4.0);
    for k in BINS_5745 {
        let bin = at(&no_level, k);
        assert_eq!(bin.state, BinState::LevelAssumed);
        assert_eq!(bin.state.counts_as(), BinState::Heard);
        // The busy share was measured; the level is the floor plus 10 dB.
        assert_eq!(bin.b, 0.4);
        assert_eq!(bin.q_dbm, floor);
        assert_eq!(bin.p_dbm, floor + 10.0);
        assert!(bin.p_assumed && !bin.q_assumed);
        // It is not a measured survey of the bin.
        assert!(!bin.measured_in_busy_hours);
    }

    // One that printed a level and no floor: how strong it is when somebody
    // sends was measured, how quiet when nobody does was not, and says so.
    let mut no_floor = usage("no-floor", 5745, 40.0, 0.0, Some(-70.0));
    no_floor.rows[0].noise_floor_dbm = None;
    let bin = at(&bins(&no_floor, true), 5745);
    assert_eq!((bin.state, bin.b), (BinState::Measured, 0.4));
    assert_eq!((bin.p_dbm, bin.p_assumed), (-70.0 - db(4.0), false));
    assert_eq!((bin.q_dbm, bin.q_assumed), (-101.0, true));

    // A bin that was never busy needs no level: quiet, and measured.
    let quiet = bins(&usage("quiet", 5745, 0.0, -95.0, None), false);
    let bin = at(&quiet, 5745);
    assert_eq!(bin.state, BinState::Measured);
    assert_eq!((bin.b, bin.p_dbm, bin.p_assumed), (0.0, floor, false));

    // Beside the quiet measurement of 03:00 it stays an assumption, and the
    // 40 % of 21:00 stands: the night's quiet does not speak for the evening.
    let together = at(&combine([&quiet, &no_level]), 5745);
    assert_eq!(together.state, BinState::LevelAssumed);
    assert_eq!(together.b, 0.4);
    assert_eq!(together.p_dbm, floor + 10.0);

    // A higher level measured at another hour is the worst level known, and
    // the bin takes it with the worst busy share. But how strong the bin was
    // at 21:00, when it was 40 % busy, nobody measured: the bin is still an
    // assumption, and counts as heard, in whichever order the two come.
    let measured_level = bins(&usage("level", 5745, 20.0, -95.0, Some(-75.0)), true);
    let both = at(&combine([&no_level, &measured_level]), 5745);
    assert_eq!(both.state, BinState::LevelAssumed);
    assert_eq!(both.state.counts_as(), BinState::Heard);
    assert_eq!(both.p_dbm, -75.0 - db(4.0));
    assert_eq!(both.b, 0.4);
    assert!(!both.p_assumed);
    assert_eq!(at(&combine([&measured_level, &no_level]), 5745), both);

    // A network decoded with no strength is heard at an assumed level too.
    let mut faceless = network("02:00:00:00:00:04", 5745, 20, 0, 0);
    faceless.signal_dbm = None;
    let heard = bins(&scan("faceless", End::Master, &[], vec![faceless]), false);
    let bin = at(&heard, 5745);
    assert_eq!(bin.state, BinState::Heard);
    assert!(bin.p_assumed);
    assert_eq!(bin.p_dbm, bin.q_dbm + 10.0);
}

#[test]
fn a_network_one_survey_heard_stands_over_the_worst_floor_any_survey_read() {
    // The radio's floor was at -95 dBm when it decoded a network on 5745/20,
    // and at -88 dBm the next evening, when it decoded nobody there. The
    // network is not gone, and neither is the noise.
    let decoded = scan(
        "decoded",
        End::Master,
        &[5745],
        vec![network("02:00:00:00:00:09", 5745, 20, 0, -80)],
    );
    let mut noisier = scan("noisier", End::Master, &[5745], Vec::new());
    noisier.noise_floor_dbm = Some(-88);
    let (decoded, noisier) = (bins(&decoded, true), bins(&noisier, true));
    for both in [combine([&decoded, &noisier]), combine([&noisier, &decoded])] {
        let bin = at(&both, 5745);
        assert_eq!((bin.state, bin.p_dbm), (BinState::Heard, -80.0 - db(4.0)));
        assert_eq!((bin.q_dbm, bin.q_assumed), (-88.0 - db(8.0), false));
    }

    // One survey read the floor, and the radio of the other reported none and
    // was taken to have the same: the figure was read, and is no assumption.
    let constants = BinConstants {
        quiet_bin_dbm: -95.0 - db(8.0),
        ..spec_bin_constants()
    };
    let of = |survey: &Survey| survey.bins(&Peer::default(), &constants, true);
    let read = scan("read", End::Master, &[5745], Vec::new());
    let mut unread = read.clone();
    unread.noise_floor_dbm = None;
    let (read, unread) = (of(&read), of(&unread));
    assert!(!at(&read, 5745).q_assumed && at(&unread, 5745).q_assumed);
    for both in [combine([&read, &unread]), combine([&unread, &read])] {
        assert_eq!(both, read);
    }
}

#[test]
fn a_scan_in_the_busy_hours_measured_nothing_in_them() {
    // It says who is there, not for how much of the time: none of its bins is
    // one that was measured in the busy hours, alone or beside another scan.
    let evening = |id: &str, address: &str| {
        let networks = vec![network(address, 5745, 20, 0, -80)];
        bins(&scan(id, End::Master, &[5745, 5765], networks), true)
    };
    let first = evening("first", "02:00:00:00:00:0C");
    let second = evening("second", "02:00:00:00:00:0D");
    for seen in [combine([&first, &second]), first] {
        assert_eq!(seen.state(5745), Some(BinState::Heard));
        assert_eq!(seen.state(5765), Some(BinState::NothingDecoded));
        for (k, bin) in seen.iter() {
            assert!(!bin.measured_in_busy_hours, "{k}");
        }
    }
}

#[test]
fn a_network_heard_is_busy_for_the_share_the_policy_assumes_and_never_more_than_always() {
    let seen = scan(
        "seen",
        End::Master,
        &[5745],
        vec![network("02:00:00:00:00:0C", 5745, 20, 0, -80)],
    );
    let assuming = |assumed_busy: f64| {
        let constants = BinConstants {
            assumed_busy,
            ..spec_bin_constants()
        };
        seen.bins(&Peer::default(), &constants, true)
    };
    assert_eq!(at(&assuming(0.3), 5745).b, 0.3);
    assert_eq!(at(&assuming(1.5), 5745).b, 1.0);
    assert_eq!(at(&assuming(-0.5), 5745).b, 0.0);
    // Of two shares assumed at different times, the larger.
    let both = combine([&assuming(0.3), &assuming(0.6)]);
    assert_eq!(at(&both, 5745).b, 0.6);
}

#[test]
fn an_address_is_the_peers_however_it_is_written_and_nobody_elses() {
    let peer = Peer::new(["00:0C:42:AA:00:01", " ", "wlan1-A"]);
    for written in [
        "00-0c-42-aa-00-01",
        "000c.42aa.0001",
        " 000C42AA0001 ",
        "WLAN1-a",
    ] {
        assert!(peer.is_peer(written), "{written}");
    }
    // An octet more or less, a letter no address holds, and no address at all.
    for written in [
        "00:0C:42:AA:00:01:00",
        "00:0C:42:AA:00",
        "00:0C:42:AA:00:01x",
        "",
        " ",
    ] {
        assert!(!peer.is_peer(written), "{written}");
    }
}

#[test]
fn the_links_own_peer_is_not_an_interferer() {
    // N1: T1's link on 5755/40 (control 5745), seen by `scan`. The master's
    // radio also carries a virtual access point the inventory knows.
    let master = "00:0C:42:AA:00:01";
    let master_virtual = "00:0C:42:AA:00:03";
    let slave = "00:0C:42:BB:00:02";
    let walked = [5745, 5765, 5785, 5805];
    let link_bins: Vec<u32> = (5735..5775).step_by(5).collect();

    // The slave's survey decodes its own master, and nothing else.
    let mut at_slave = scan(
        "slave",
        End::Slave,
        &walked,
        vec![
            network(master, 5745, 40, 10, -55),
            network(master_virtual, 5745, 40, 10, -56),
        ],
    );
    let constants = spec_bin_constants();
    let floor = -95.0 - db(8.0);

    // Left in, the master is a transmitter on the link's own channel at the
    // link's own signal: what must not happen.
    let left_in = at_slave.bins(&Peer::default(), &constants, true);
    for &k in &link_bins {
        let bin = at(&left_in, k);
        assert_eq!(bin.state, BinState::Heard);
        assert_eq!(bin.p_dbm, -55.0 - db(8.0));
    }

    // Taken out, by every address of the master's radio, the channel is
    // what the scan says of it once the master is gone: nothing decoded.
    let master_end = Peer::new([master, master_virtual]);
    let taken_out = at_slave.bins(&master_end, &constants, true);
    for &k in &link_bins {
        let bin = at(&taken_out, k);
        assert_eq!(bin.state, BinState::NothingDecoded);
        assert_eq!((bin.p_dbm, bin.q_dbm, bin.b), (floor, floor, 0.0));
    }
    // So is the candidate 5795/40.
    for k in (5775..5815).step_by(5) {
        assert_eq!(taken_out.state(k), Some(BinState::NothingDecoded));
    }
    // The survey records which addresses it left out.
    at_slave.take_out_peer(&master_end);
    assert!(at_slave.networks.is_empty());
    assert_eq!(
        at_slave.removed,
        vec![master.to_string(), master_virtual.to_string()]
    );
    assert_eq!(at_slave.bins(&master_end, &constants, true), taken_out);

    // The other way: the master's survey decodes its slave, a stranger on
    // 5745/20, and one of the operator's radios at another site.
    let mut another_site = network("00:0C:42:CC:00:09", 5805, 20, 0, -80);
    another_site.own = true;
    let mut at_master = scan(
        "master",
        End::Master,
        &walked,
        vec![
            network(slave, 5745, 40, 10, -57),
            network("4C:5E:0C:11:22:33", 5745, 20, 0, -70),
            another_site,
        ],
    );
    // The inventory writes the slave's MAC another way: it is the same radio.
    let slave_end = Peer::new(["00-0c-42-bb-00-02"]);
    let seen = at_master.bins(&slave_end, &constants, true);
    for k in [5755, 5760, 5765, 5770] {
        assert_eq!(seen.state(k), Some(BinState::NothingDecoded));
    }
    for k in BINS_5745 {
        assert_eq!(at(&seen, k).state, BinState::Heard);
        assert_eq!(at(&seen, k).p_dbm, -70.0 - db(4.0));
    }
    // The operator's radio at another site is an interferer like any other.
    for k in [5795, 5800, 5805, 5810] {
        assert_eq!(at(&seen, k).state, BinState::Heard);
        assert_eq!(at(&seen, k).p_dbm, -80.0 - db(4.0));
    }
    at_master.take_out_peer(&slave_end);
    assert_eq!(at_master.removed, vec![slave.to_string()]);
    assert_eq!(at_master.networks.len(), 2);
}

#[test]
fn a_survey_that_cannot_show_what_it_walked_rules_no_channel_in() {
    // N4's other half: the slave's list is `default,5745,5765`, read with no
    // checked effective list, so what the scan walked cannot be shown, even
    // where frequencies are written. It still rules out where it decoded
    // something.
    let mut walked_unknown = scan(
        "default-list",
        End::Slave,
        &[],
        vec![network("02:00:00:00:00:05", 5785, 20, 0, -66)],
    );
    walked_unknown.covered = Coverage {
        known: false,
        control_mhz: vec![5745, 5765],
    };
    let ruled_out = bins(&walked_unknown, true);
    let states: Vec<(u32, BinState)> = ruled_out.iter().map(|(k, bin)| (k, bin.state)).collect();
    assert_eq!(
        states,
        [5775, 5780, 5785, 5790].map(|k| (k, BinState::Heard))
    );

    // A survey that failed measured nothing: no bin is known from it, not
    // even as "nothing decoded".
    let mut failed = scan("failed", End::Master, &[5745, 5765], Vec::new());
    failed.ok = false;
    failed.error = Some("the scan did not return within 120 s".to_string());
    assert!(bins(&failed, true).is_empty());
}

#[test]
fn a_wide_network_whose_place_was_not_given_is_heard_wherever_it_could_be() {
    // A 40 MHz network on control 5745 whose scan row gave no offset: its
    // other half is above or below, and both are heard, each at the level its
    // own 40 MHz spreads -61 dBm to.
    let mut unplaced = network("02:00:00:00:00:06", 5745, 40, 0, -61);
    unplaced.offset_mhz = None;
    let heard = bins(&scan("unplaced", End::Master, &[], vec![unplaced]), false);
    let keys: Vec<u32> = heard.iter().map(|(k, _)| k).collect();
    assert_eq!(keys, (5715..5775).step_by(5).collect::<Vec<u32>>());
    for (_, bin) in heard.iter() {
        assert_eq!(bin.state, BinState::Heard);
        assert_eq!(bin.p_dbm, -61.0 - db(8.0));
    }

    // An 80 MHz one has four places, the widest there is has 432, and one of
    // 30 MHz has its control channel at its top or at its bottom. They are one
    // stretch, from the lowest to the highest of them, and what lies below
    // 0 MHz is nowhere. One no wider than its control channel has one place.
    for (width, stretch, own_bins) in [
        (80, 5675..5815, 16.0),
        (30, 5725..5765, 6.0),
        (20, 5735..5755, 4.0),
        (10, 5740..5750, 2.0),
        (8_640, 0..14_375, 1_728.0),
    ] {
        let mut wide = network("02:00:00:00:00:06", 5745, width, 0, -61);
        wide.offset_mhz = None;
        let heard = bins(&scan("wide", End::Master, &[], vec![wide]), false);
        let keys: Vec<u32> = heard.iter().map(|(k, _)| k).collect();
        assert_eq!(keys, stretch.step_by(5).collect::<Vec<u32>>());
        for (_, bin) in heard.iter() {
            assert_eq!(bin.p_dbm, -61.0 - db(own_bins));
        }
    }

    // With its offset given, it is where it is.
    let placed = bins(
        &scan(
            "placed",
            End::Master,
            &[],
            vec![network("02:00:00:00:00:06", 5745, 40, 10, -61)],
        ),
        false,
    );
    let keys: Vec<u32> = placed.iter().map(|(k, _)| k).collect();
    assert_eq!(keys, (5735..5775).step_by(5).collect::<Vec<u32>>());
}

#[test]
fn a_network_whose_width_is_not_known_is_heard_on_its_control_channel() {
    // Not printed, or printed as nothing: it was decoded on 5745 all the same,
    // and left out it would be a channel where nothing was decoded. Without a
    // width no offset says where the rest of it lies.
    let mut unknown = network("02:00:00:00:00:0A", 5745, 20, 10, -61);
    for (width, offset) in [
        (None, None),
        (None, Some(10)),
        (Some(0), None),
        (Some(0), Some(10)),
    ] {
        unknown.width_mhz = width;
        unknown.offset_mhz = offset;
        let heard = bins(
            &scan("unknown", End::Master, &[5745], vec![unknown.clone()]),
            false,
        );
        assert_eq!(
            heard.iter().map(|(k, _)| k).collect::<Vec<u32>>(),
            BINS_5745
        );
        let bin = at(&heard, 5745);
        assert_eq!((bin.state, bin.p_dbm), (BinState::Heard, -61.0 - db(4.0)));
    }
}

#[test]
fn a_network_is_heard_on_the_channel_it_was_decoded_on_whatever_offset_it_claims() {
    // Its centre is what its own beacon says, which may be anything. One that
    // puts it beside the channel it was decoded on is no place of its: it is
    // heard wherever it could be, as one that gave none is. Believed, it left
    // the channel somebody is on as one where nothing was decoded.
    let claiming = |width: u32, offset: i32| {
        let network = network("02:00:00:00:00:0B", 5745, width, offset, -61);
        let heard = bins(
            &scan("claiming", End::Master, &[5745], vec![network]),
            false,
        );
        for (_, bin) in heard.iter() {
            let own_bins = f64::from(width / 5);
            assert_eq!(
                (bin.state, bin.p_dbm),
                (BinState::Heard, -61.0 - db(own_bins))
            );
        }
        heard.iter().map(|(k, _)| k).collect::<Vec<u32>>()
    };
    for offset in [i32::MIN, -200, -11, 11, 30, i32::MAX] {
        assert_eq!(
            claiming(40, offset),
            (5715..5775).step_by(5).collect::<Vec<u32>>()
        );
        assert_eq!(claiming(20, offset), BINS_5745);
    }
}

#[test]
fn a_radio_narrower_than_a_bin_is_on_one() {
    // 3 MHz on 5747 lies inside the bin of 5745: all a network as narrow sends
    // is heard there, and a radio that works as narrow reads its floor there.
    let narrow = network("02:00:00:00:00:0E", 5747, 3, 0, -61);
    let mut seen = scan("narrow", End::Master, &[5765], vec![narrow]);
    seen.working = Some(Channel::new(5747, 3, 0));
    let seen = bins(&seen, false);
    let bin = at(&seen, 5745);
    assert_eq!((bin.state, bin.p_dbm), (BinState::Heard, -61.0));
    assert_eq!((bin.q_dbm, bin.q_assumed), (-95.0, false));
    assert_eq!((seen.state(5740), seen.state(5750)), (None, None));
}

#[test]
fn a_reading_that_contradicts_itself_measures_nothing() {
    // A usage row busy less than never is not a quiet channel: its bins stay
    // unknown, where read as 0 % they were quiet and measured.
    assert!(bins(&usage("negative", 5745, -5.0, -95.0, Some(-70.0)), true).is_empty());
    // More than always busy is as busy as can be.
    assert_eq!(
        at(
            &bins(&usage("over", 5745, 140.0, -95.0, Some(-70.0)), true),
            5745
        )
        .b,
        1.0
    );

    // A spectrum row whose peak lies under its own average, here at the
    // band's floor, which made the busy fraction 0 although its average
    // stands 10 dB above that floor. It measures nothing, and sets no floor.
    let mut spectrum = survey("contradiction", End::Master, Measures::Spectrum);
    let row = |control_mhz, avg_dbm, peak_dbm| SurveyRow {
        control_mhz,
        avg_dbm: Some(avg_dbm),
        peak_dbm: Some(peak_dbm),
        ..SurveyRow::default()
    };
    spectrum.rows = vec![row(5745, -100.0, -100.0), row(5765, -90.0, -100.0)];
    let measured = bins(&spectrum, true);
    assert_eq!(measured.state(5765), None);
    assert_eq!(at(&measured, 5745).q_dbm, -100.0);
    assert_eq!(measured.len(), 1);
}

#[test]
fn a_width_no_radio_has_is_not_laid_over_the_bins() {
    // A scan row claiming a network 20 GHz wide with no offset. Taken as
    // written it would be heard on every channel of the band. It was decoded
    // on its control channel, and is heard there, as a 20 MHz network would
    // be.
    let mut wide = network("02:00:00:00:00:07", 5745, 20_000, 0, -61);
    wide.offset_mhz = None;
    let heard = bins(&scan("wide", End::Master, &[], vec![wide.clone()]), false);
    assert_eq!(
        heard.iter().map(|(k, _)| k).collect::<Vec<u32>>(),
        BINS_5745
    );
    assert_eq!(at(&heard, 5745).p_dbm, -61.0 - db(4.0));
    wide.width_mhz = Some(u32::MAX);
    wide.offset_mhz = Some(i32::MAX);
    let widest = bins(&scan("widest", End::Master, &[], vec![wide]), false);
    assert_eq!(
        widest.iter().map(|(k, _)| k).collect::<Vec<u32>>(),
        BINS_5745
    );

    // A usage row as wide measures nothing a bin can hold.
    let mut usage_row = usage("wide-usage", 5745, 30.0, -95.0, Some(-70.0));
    usage_row.rows[0].width_mhz = Some(20_000);
    assert!(bins(&usage_row, true).is_empty());
    usage_row.rows[0].width_mhz = Some(u32::MAX);
    assert!(bins(&usage_row, true).is_empty());

    // And a working channel as wide spreads no floor: the quiet level is
    // assumed.
    let mut floor = scan("wide-working", End::Master, &[5765], Vec::new());
    floor.working = Some(Channel::new(5745, 20_000, 0));
    let bin = at(&bins(&floor, false), 5765);
    assert_eq!((bin.q_dbm, bin.q_assumed), (-101.0, true));
    floor.working = Some(Channel::new(5745, u32::MAX, 0));
    assert!(at(&bins(&floor, false), 5765).q_assumed);

    // The widest a radio can be is a width like any other.
    usage_row.rows[0].width_mhz = Some(8_640);
    assert_eq!(bins(&usage_row, true).len(), 1_728);
    floor.working = Some(Channel::new(5745, 8_640, 0));
    let bin = at(&bins(&floor, false), 5765);
    assert_eq!((bin.q_dbm, bin.q_assumed), (-95.0 - db(1_728.0), false));
}

#[test]
fn a_frequency_no_radio_has_is_in_no_bin() {
    // Every wide network a scan lists has bins of its own where its frequency
    // is its own. Below 200 GHz there are forty thousand bins and no more,
    // however long the scan; up to u32::MAX there were 860 million.
    let nowhere = 4_000_000_000;
    let mut wide = network("02:00:00:00:00:08", nowhere, 8_640, 0, -61);
    let heard = |network: &SurveyNetwork| {
        let walked_there = scan("far", End::Master, &[nowhere], vec![network.clone()]);
        bins(&walked_there, false)
    };
    assert!(heard(&wide).is_empty());
    wide.offset_mhz = None;
    assert!(heard(&wide).is_empty());
    // Nor is one just past the last of them, some of whose places would reach
    // below it.
    wide.control_mhz = 200_010;
    wide.width_mhz = Some(80);
    assert!(heard(&wide).is_empty());
    assert!(bins(&usage("far", nowhere, 30.0, -95.0, Some(-70.0)), true).is_empty());
    let spectrum = |control_mhz| {
        let mut spectrum = survey("far", End::Master, Measures::Spectrum);
        spectrum.rows = vec![SurveyRow {
            control_mhz,
            avg_dbm: Some(-100.0),
            peak_dbm: Some(-60.0),
            ..SurveyRow::default()
        }];
        bins(&spectrum, true)
    };
    assert!(spectrum(nowhere).is_empty());
    // 200 GHz itself is past the last bin, which begins 5 MHz under it.
    assert!(spectrum(200_000).is_empty());
    assert_eq!(spectrum(199_999).state(199_995), Some(BinState::Measured));

    // The highest band a link uses is measured like any other.
    let highest = bins(&usage("d-band", 174_700, 30.0, -95.0, Some(-70.0)), true);
    assert_eq!(
        highest.iter().map(|(k, _)| k).collect::<Vec<u32>>(),
        [174_690, 174_695, 174_700, 174_705]
    );
}

#[test]
fn a_spectrum_survey_measures_busy_as_how_far_the_average_rises_toward_the_peak() {
    let mut spectrum = survey("spectrum", End::Master, Measures::Spectrum);
    let row = |control_mhz, avg_dbm, peak_dbm| SurveyRow {
        control_mhz,
        avg_dbm: Some(avg_dbm),
        peak_dbm: Some(peak_dbm),
        ..SurveyRow::default()
    };
    // 5745 never rises above the band's floor; 5750 and 5752 fall in one bin.
    spectrum.rows = vec![
        row(5745, -100.0, -100.0),
        row(5750, -90.0, -80.0),
        row(5752, -95.0, -70.0),
    ];
    let measured = bins(&spectrum, true);

    // q is the lowest average seen on the band.
    let floor = at(&measured, 5745);
    assert_eq!((floor.q_dbm, floor.p_dbm, floor.b), (-100.0, -100.0, 0.0));
    assert_eq!(floor.state, BinState::Measured);

    // b = (lin(avg) - lin(q)) / (lin(peak) - lin(q)), the worst of the two
    // rows in the bin, and the worst peak with it.
    let busy = at(&measured, 5750);
    let b = (lin(-90.0) - lin(-100.0)) / (lin(-80.0) - lin(-100.0));
    assert_eq!(busy.b, b);
    assert!((b - 1.0 / 11.0).abs() < 1e-12);
    assert_eq!(busy.p_dbm, -70.0);
    assert!(busy.measured_in_busy_hours);
    // Neither level is one that stood in for a reading.
    assert!(!busy.q_assumed && !busy.p_assumed);
    assert_eq!(measured.len(), 2);
}

#[test]
fn a_level_keeps_its_own_word_on_whether_it_was_read() {
    // Two evenings on 5745/20. One printed a level and no floor, so its floor
    // is the quiet bin's -101 dBm; the other printed both, over a floor that
    // is lower. The floor that stands is the one nobody read, and the level
    // is the one somebody did: each says so of itself.
    let mut no_floor = usage("no-floor", 5745, 40.0, 0.0, Some(-70.0));
    no_floor.rows[0].noise_floor_dbm = None;
    let read = usage("read", 5745, 40.0, -100.0, Some(-80.0));
    // And one that printed a high floor and no level, which is then put over
    // that floor, above any that was read.
    let no_level = usage("no-level", 5745, 40.0, -75.0, None);
    let of = |survey: &Survey| bins(survey, true);
    for both in [
        combine([&of(&no_floor), &of(&read)]),
        combine([&of(&read), &of(&no_floor)]),
    ] {
        let bin = at(&both, 5745);
        assert_eq!((bin.q_dbm, bin.q_assumed), (-101.0, true));
        assert_eq!((bin.p_dbm, bin.p_assumed), (-70.0 - db(4.0), false));
    }
    for both in [
        combine([&of(&no_level), &of(&read)]),
        combine([&of(&read), &of(&no_level)]),
    ] {
        let bin = at(&both, 5745);
        assert_eq!((bin.q_dbm, bin.q_assumed), (-75.0 - db(4.0), false));
        assert_eq!((bin.p_dbm, bin.p_assumed), (-75.0 - db(4.0) + 10.0, true));
    }

    // The same where one scan decoded a network and another nobody: whichever
    // of the two read no floor, -101 dBm is an assumption, and the network's
    // own level is not.
    let scanned = |networks, floor: Option<i32>| {
        let mut scan = scan("scan", End::Master, &[5745], networks);
        scan.noise_floor_dbm = floor;
        bins(&scan, true)
    };
    let stranger = || vec![network("02:00:00:00:00:0E", 5745, 20, 0, -80)];
    for (decoded, nobody) in [
        (scanned(stranger(), None), scanned(vec![], Some(-95))),
        (scanned(stranger(), Some(-95)), scanned(vec![], None)),
    ] {
        for both in [combine([&decoded, &nobody]), combine([&nobody, &decoded])] {
            let bin = at(&both, 5745);
            assert_eq!((bin.q_dbm, bin.q_assumed), (-101.0, true));
            assert_eq!((bin.p_dbm, bin.p_assumed), (-80.0 - db(4.0), false));
        }
    }
}
