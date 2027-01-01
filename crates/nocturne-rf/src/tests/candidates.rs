//! The three kinds of candidate: what cannot be scored, what is scored and
//! is not a possible target, and the figures that decide which.

use super::fixtures::{
    MASTER_MAC, achieving, candidates, ch, clean_now, facts, figure, fresh, link, list,
    master_only, mbps, needing_it_all, network, rows, scan, scored, share, slave_only, usage,
};
use crate::{
    Candidate, Channel, Class, Coupling, Decision, End, EngineInput, FindingKind, NeedInput,
    OtherLink, Outcome, OwnRadio, Peer, Present, Radar, ScanList, evaluate,
};

/// The networks surveys of N1 and N2 walk 5745 to 5805 on a radio working
/// on 5755/40 with a floor of -92 dBm.
const WALKED: [u32; 4] = [5745, 5765, 5785, 5805];

fn reasons(input: &EngineInput, channel: crate::Channel) -> Vec<String> {
    let outcome = evaluate(input);
    scored(&outcome, channel).not_a_target.clone()
}

#[test]
fn a_figure_that_is_not_finite_or_a_sum_of_no_bins_never_scores_a_candidate() {
    let clean = || {
        let mut input = link(
            ch(5755, 40),
            vec![usage("m", End::Master, &[])],
            vec![usage("s", End::Slave, &[])],
        );
        input.candidates = candidates(&[ch(5795, 40)]);
        input
    };
    let unscored = |input: &EngineInput, reason: &str| {
        let outcome = evaluate(input);
        assert_eq!(outcome.current, None, "{outcome:?}");
        assert!(outcome.candidates.is_empty(), "{:?}", outcome.candidates);
        assert_eq!(outcome.not_scored.len(), 2);
        for not in &outcome.not_scored {
            assert_eq!(not.reason, reason);
        }
        assert_eq!(outcome.decision, Decision::Stay);
        assert_eq!(outcome.best, None);
    };

    // A signal that is not a number: as a signal-to-noise it would meet no
    // threshold and read as "no modulation" on the current channel, which
    // makes every candidate a gain.
    let mut input = clean();
    input.link.master.signal_dbm = Some(f64::NAN);
    unscored(&input, "the signal at the master is not a finite figure");
    input.link.master.signal_dbm = Some(f64::INFINITY);
    unscored(&input, "the signal at the master is not a finite figure");
    input.link.master.signal_dbm = None;
    unscored(&input, "no signal figure at the master");

    // A blind end's present figures, likewise.
    let mut input = clean();
    input.link.slave.surveys.clear();
    input.link.slave.present = Some(Present {
        quiet_snr_db: f64::NAN,
        ..clean_now()
    });
    unscored(
        &input,
        "a present figure at the slave is not a finite figure",
    );
    for busy in [1.5, 1.005, -0.1] {
        input.link.slave.present = Some(Present {
            busy,
            ..clean_now()
        });
        unscored(
            &input,
            "the present busy fraction at the slave is not a fraction",
        );
    }
    // Busy all of the time is a fraction; a figure of no width was measured
    // on nothing.
    input.link.slave.present = Some(Present {
        busy: 1.0,
        ..clean_now()
    });
    assert!(evaluate(&input).current.is_some());
    input.link.slave.present = Some(Present {
        width_mhz: 0,
        ..clean_now()
    });
    unscored(&input, "the present figures at the slave give no width");
    input.link.slave.present = None;
    unscored(
        &input,
        "the slave has no survey, and its present figures were not read",
    );

    // An infinite level is a perfect channel: a coupling, or a setting.
    let mut input = clean();
    input.link.master.own = vec![OwnRadio {
        name: "TOWER-A/wlan2".to_string(),
        addresses: Vec::new(),
        channel: ch(5835, 20),
        coupled_dbm: Some(f64::NEG_INFINITY),
        synchronised: false,
    }];
    unscored(
        &input,
        "the coupling of TOWER-A/wlan2 is not a finite figure",
    );
    let mut input = clean();
    input.policy.bins.quiet_bin_dbm = f64::NAN;
    unscored(&input, "the setting quiet_bin_dbm is not a finite figure");
    // A share of anything is from 0 to 1. Written as a percentage it would
    // read as a link that always has what it needs, or as surveys that always
    // explain it.
    let shares: [(&str, fn(&mut EngineInput, f64)); 5] = [
        ("mac_efficiency", |i, x| i.policy.mac_efficiency = x),
        ("min_gain", |i, x| i.policy.min_gain = x),
        ("sufficient", |i, x| i.policy.sufficient = x),
        ("explained_within", |i, x| i.policy.explained_within = x),
        ("assumed_busy", |i, x| i.policy.bins.assumed_busy = x),
    ];
    for (name, set) in shares {
        let mut input = clean();
        set(&mut input, 1.0);
        assert!(evaluate(&input).current.is_some(), "all of it: {name}");
        for more_than_all in [1.01, 15.0] {
            set(&mut input, more_than_all);
            unscored(&input, &format!("the setting {name} is not a fraction"));
        }
    }
    let mut input = clean();
    input.policy.min_gain = -0.1;
    unscored(&input, "the setting min_gain is not a fraction");
    let factors: [fn(&mut EngineInput, f64); 3] = [
        |i, x| i.policy.headroom = x,
        |i, x| i.policy.mac_efficiency = x,
        |i, x| i.policy.min_ratio = x,
    ];
    for set in factors {
        let mut input = clean();
        set(&mut input, 0.0);
        unscored(
            &input,
            "headroom, mac_efficiency and min_ratio must be over 0",
        );
        // None on top of the traffic, no loss to the medium, no ratio at all.
        set(&mut input, 1.0);
        assert!(evaluate(&input).current.is_some());
    }
    // A leak whose steps are out of order would give a far radio the leak of
    // a near one, and of two that end at one place one is never used.
    for (from, to) in [(0, 1), (1, 2)] {
        let mut input = clean();
        input.policy.leak.swap(from, to);
        unscored(&input, "the steps of the leak are not in rising order");
        input = clean();
        input.policy.leak[from].under_mhz = input.policy.leak[to].under_mhz;
        unscored(&input, "the steps of the leak are not in rising order");
    }
    let mut input = clean();
    input.policy.leak[1].db = f64::NAN;
    unscored(&input, "a step of the leak is not a finite figure");
    let mut input = clean();
    input.link.nss = 0;
    unscored(&input, "the link reports no spatial stream");
    // A table with a step missing, or with none.
    let mut input = clean();
    input.link.rates.bits.pop();
    unscored(
        &input,
        "the rate table holds 10 signal-to-noise requirements and 9 bit counts",
    );
    let mut input = clean();
    input.link.rates.snr_req_db.clear();
    input.link.rates.bits.clear();
    unscored(
        &input,
        "the rate table holds 0 signal-to-noise requirements and 0 bit counts",
    );
    // One figure in it that is not one would show on the channels whose
    // signal happens to meet it, and nowhere else.
    for not_a_figure in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
        let mut input = clean();
        input.link.rates.snr_req_db[4] = not_a_figure;
        unscored(
            &input,
            "a signal-to-noise requirement of the rate table is not a finite figure",
        );
    }
    for not_a_count in [f64::NAN, f64::INFINITY, -0.5] {
        let mut input = clean();
        input.link.rates.bits[4] = not_a_count;
        unscored(
            &input,
            "a bit count of the rate table is not a finite figure of zero or more",
        );
    }
    for no_time in [0.0, -4.0, f64::NAN, f64::INFINITY] {
        let mut input = clean();
        input.link.rates.tsym_us = no_time;
        unscored(
            &input,
            "the symbol time of the rate table is not a positive figure",
        );
    }
    // A symbol of half a microsecond is a short one, and no fault.
    let mut input = clean();
    input.link.rates.tsym_us = 0.5;
    assert_eq!(evaluate(&input).current.unwrap().q, 1.0);
    // A width with one subcarrier is a width of the table; one with none is
    // not.
    let mut input = clean();
    input.link.rates.nsd.insert(40, 1);
    assert_eq!(evaluate(&input).current.unwrap().q, 1.0);
    input.link.rates.nsd.insert(40, 0);
    let no_rate = "the link's need is not known, and the radio's band gives no rate at its present \
                   width (40 MHz)";
    unscored(&input, no_rate);
    // A table whose modulations carry nothing gives a need of nothing to a
    // link whose need is not known: every share would be divided by zero.
    let mut input = clean();
    input.link.rates.bits = vec![0.0; 10];
    unscored(&input, no_rate);

    // A level so low that its power is nothing: the noise of the channel it
    // fills is the dB of zero, minus infinity, and is never scored as a
    // perfect channel.
    let mut input = clean();
    let mut deaf = usage("deaf", End::Master, &[]);
    let row = |control_mhz, width, noise_floor_dbm| crate::SurveyRow {
        control_mhz,
        width_mhz: Some(width),
        busy_pct: Some(0.0),
        noise_floor_dbm: Some(noise_floor_dbm),
        ..crate::SurveyRow::default()
    };
    deaf.rows = vec![
        row(5745, 20, -101.0 + crate::db(4.0)),
        row(5765, 20, -101.0 + crate::db(4.0)),
        row(5795, 40, -1e308),
    ];
    input.link.master.surveys = vec![super::fixtures::fresh(deaf)];
    let outcome = evaluate(&input);
    assert!(outcome.current.is_some());
    assert_eq!(
        outcome.not_scored[0].reason,
        "the noise at the master on 5795/40 is not a finite figure"
    );

    // A sum of no bins: a candidate the evidence of an observed end does not
    // reach is never surveyed there, and never scored at all, where the dB of
    // the empty sum would call it perfect.
    let mut input = clean();
    input.candidates = candidates(&[ch(5795, 40), ch(5875, 40)]);
    let outcome = evaluate(&input);
    let far = outcome
        .not_scored
        .iter()
        .find(|not| not.channel == ch(5875, 40))
        .expect("5875/40 lies on no bin of the surveys");
    assert_eq!(far.reason, "never surveyed at the master");
    assert!(outcome.candidates.iter().all(|c| c.channel != ch(5875, 40)));
}

#[test]
fn an_answer_that_scores_nothing_still_says_whether_both_ends_were_seen() {
    let mut input = link(
        ch(5755, 40),
        vec![usage("m", End::Master, &[])],
        vec![usage("s", End::Slave, &[])],
    );
    input.link.nss = 0;
    // One that failed is no survey, and takes nothing from one that did not.
    let mut failed = input.link.master.surveys[0].clone();
    failed.survey.ok = false;
    input.link.master.surveys.push(failed.clone());
    let seen = evaluate(&input);
    assert_eq!(seen.why, "the link reports no spatial stream");
    assert_eq!((seen.one_sided, seen.trial), (false, false));
    for blind in [End::Master, End::Slave] {
        let mut input = input.clone();
        match blind {
            End::Master => input.link.master.surveys = vec![failed.clone()],
            End::Slave => input.link.slave.surveys.clear(),
        }
        assert!(evaluate(&input).one_sided, "{blind:?}");
    }
}

#[test]
fn a_radio_of_the_same_site_heard_by_a_survey_is_counted_once() {
    // T6, with L2 heard: L1's master survey decodes L2 at -48 dBm on its
    // channel, 5785/20, where no usage survey measured. L2 is one of the
    // operator's radios at the same site, so it is left out of the bins and
    // counted through `own` at the level the survey heard, and T6's figures
    // stand.
    const L2_MAC: &str = "00:0C:42:CC:00:07";
    let mut measured = usage(
        "m",
        End::Master,
        &[
            (5745, 20, -73.0, 70.0),
            (5805, 20, -80.0, 30.0),
            (5825, 20, -80.0, 10.0),
        ],
    );
    // No usage row reaches 5775 to 5790; a 10 MHz row keeps 5765 and 5770.
    measured.rows.retain(|row| row.control_mhz != 5780);
    measured.rows.push(crate::SurveyRow {
        control_mhz: 5770,
        width_mhz: Some(10),
        busy_pct: Some(0.0),
        noise_floor_dbm: Some(-101.0 + crate::db(2.0)),
        ..crate::SurveyRow::default()
    });
    let heard = scan(
        "m-scan",
        End::Master,
        &[5785],
        -95,
        ch(5745, 20),
        vec![network(L2_MAC, 5785, 20, -48)],
    );
    let mut input = link(
        ch(5745, 20),
        vec![measured, heard],
        vec![usage("s", End::Slave, &[])],
    );
    input.candidates = candidates(&[ch(5765, 20), ch(5805, 20), ch(5825, 20)]);
    input.link.master.own = vec![OwnRadio {
        name: "MAST/L2".to_string(),
        addresses: vec![L2_MAC.to_ascii_lowercase()],
        channel: ch(5785, 20),
        coupled_dbm: None,
        synchronised: false,
    }];
    let once = evaluate(&input);
    for (channel, reference_q, printed_q) in [
        (ch(5745, 20), 0.615, 0.615),
        (ch(5765, 20), 0.3, 0.300),
        (ch(5805, 20), 0.3, 0.300),
        (ch(5825, 20), 0.975, 0.975),
    ] {
        share(scored(&once, channel).q, reference_q, printed_q);
    }
    figure(
        scored(&once, ch(5765, 20)).ends.master.quiet_snr_db,
        12.991_302_201_542_373,
        13.0,
        1,
    );
    // The level was measured, so nothing stood in for it.
    assert!(!once.assumed.iter().any(|what| what.starts_with("coupling")));
    assert_eq!(scored(&once, ch(5745, 20)).evidence.master, Class::Measured);

    // A level once measured stands beside the one this survey heard, and the
    // stronger counts, whichever it is.
    let quiet_with = |coupled_dbm| {
        let mut input = input.clone();
        input.link.master.own[0].coupled_dbm = Some(coupled_dbm);
        let outcome = evaluate(&input);
        let beside = scored(&outcome, ch(5765, 20));
        assert!(beside.assumed.is_empty(), "{:?}", beside.assumed);
        beside.ends.master.quiet_snr_db
    };
    let heard_alone = scored(&once, ch(5765, 20)).ends.master.quiet_snr_db;
    assert_eq!(quiet_with(-60.0), heard_alone);
    assert!(quiet_with(-40.0) < heard_alone - 7.0);
    // So does the stronger of what two surveys heard.
    let mut heard_twice = input.clone();
    let mut fainter = heard_twice.link.master.surveys[1].clone();
    fainter.survey.networks[0].signal_dbm = Some(-60);
    heard_twice.link.master.surveys.push(fainter);
    // But not what one heard that failed: such a survey measured nothing.
    let mut louder = heard_twice.link.master.surveys[1].clone();
    louder.survey.networks[0].signal_dbm = Some(-30);
    louder.survey.ok = false;
    heard_twice.link.master.surveys.push(louder);
    let heard_twice = evaluate(&heard_twice);
    let beside = scored(&heard_twice, ch(5765, 20));
    assert_eq!(beside.ends.master.quiet_snr_db, heard_alone);

    // Not recognised as the site's own (its address unknown), the same
    // survey puts L2 in the bins as a stranger transmitting all the time on
    // 5785/20, and the default coupling counts it again: twice.
    input.link.master.own[0].addresses.clear();
    let twice = evaluate(&input);
    assert!(
        scored(&twice, ch(5745, 20)).q < 0.6,
        "{:?}",
        scored(&twice, ch(5745, 20))
    );
    assert!(twice.assumed.contains(&"coupling of MAST/L2".to_string()));
}

/// N1: T1's link seen by `scan`. The master decodes a neighbour on its
/// channel; the slave decodes its own master and nothing else; on 5795/40
/// nothing was decoded at either end. The link achieves 0.580.
fn n1() -> EngineInput {
    let master = scan(
        "m",
        End::Master,
        &WALKED,
        -92,
        ch(5755, 40),
        vec![network("4C:5E:0C:11:22:33", 5745, 20, -70)],
    );
    let slave = scan(
        "s",
        End::Slave,
        &WALKED,
        -92,
        ch(5755, 40),
        vec![network(MASTER_MAC, 5755, 40, -55)],
    );
    let mut input = link(ch(5755, 40), vec![master], vec![slave]);
    input.candidates = candidates(&[ch(5795, 40)]);
    input.achieved = achieving(0.58, 360e6);
    input
}

#[test]
fn a_scan_that_decoded_nothing_does_not_rule_a_channel_in() {
    let input = n1();

    // What must not happen: the master left in its own slave's survey, taken
    // for a stranger, makes the link's own channel a busy channel at the
    // link's own signal.
    let mut left_in = input.clone();
    left_in.link.slave.peer = vec!["00:0C:42:AA:00:09".to_string()];
    let wrong = evaluate(&left_in);
    let wrong_current = scored(&wrong, ch(5755, 40));
    figure(
        wrong_current.ends.slave.busy_snr_db,
        -0.000_002_552_994_288,
        0.0,
        1,
    );
    mbps(wrong_current.down_bps, 0.0, 0.0);
    share(wrong_current.q, 0.0, 0.000);

    // With it taken out: the current channel as heard at the master.
    let n1 = evaluate(&input);
    let current = scored(&n1, ch(5755, 40));
    mbps(current.up_bps, 108.0, 108.0);
    share(current.q, 0.3, 0.300);
    assert_eq!(current.evidence.master, Class::Heard);
    // 5795/40: not ruled out, which is all a scan that decoded nothing can
    // say. It scores 1.000, and that is never a measurement.
    let quiet = scored(&n1, ch(5795, 40));
    share(quiet.q, 1.0, 1.000);
    assert_eq!(quiet.evidence.master, Class::NothingDecoded);
    assert_eq!(quiet.evidence.slave, Class::NothingDecoded);
    assert_eq!(Class::NothingDecoded.words(), "not ruled out");
    share(n1.base.unwrap(), 0.58, 0.580);
    share(n1.gain.unwrap(), 0.42, 0.420);
    assert_eq!(n1.decision, Decision::Proposal);
    assert!(n1.trial);
    // How often the neighbour sends nobody measured: the baseline rests on
    // it, and the evaluation says so although the best channel does not.
    assert_eq!(current.assumed, vec!["occupancy at the master"]);
    assert!(quiet.assumed.is_empty(), "{:?}", quiet.assumed);
    assert_eq!(n1.assumed, vec!["occupancy at the master"]);
    // A radio that reported no floor of its own: the quiet level is the
    // default, and is named at that end.
    let mut no_floor = input.clone();
    no_floor.link.master.surveys[0].survey.noise_floor_dbm = None;
    assert_eq!(
        scored(&evaluate(&no_floor), ch(5795, 40)).assumed,
        vec!["noise floor at the master"]
    );
    // On a part of the channel it is named as well: one usage row that printed
    // no floor, beside one that did.
    let mut in_part = input.clone();
    let mut measured = usage("m", End::Master, &[]);
    let row = measured.rows.iter_mut().find(|row| row.control_mhz == 5800);
    row.expect("a row on 5800").noise_floor_dbm = None;
    in_part.link.master.surveys = vec![fresh(measured)];
    assert_eq!(
        scored(&evaluate(&in_part), ch(5795, 40)).assumed,
        vec!["noise floor at the master"]
    );
    let row_2 = n1
        .held_by
        .iter()
        .find(|row| row.starts_with("row 2"))
        .expect("held by row 2");
    assert!(
        row_2.contains("5795/40 at the master: not ruled out")
            && row_2.contains("5795/40 at the slave: not ruled out"),
        "{row_2}"
    );
}

#[test]
fn an_end_that_does_not_know_its_peer_is_not_scored_on_what_may_be_that_peer() {
    // N1 with no address for the slave's master: read as "nobody to take out",
    // the master would silence its own link's channel, and every other channel
    // would be a gain.
    let not_known = |peer: Vec<String>| {
        let mut input = n1();
        input.link.slave.peer = peer;
        input
    };
    for peer in [Vec::new(), vec![" ".to_string()]] {
        let outcome = evaluate(&not_known(peer));
        assert_eq!(outcome.decision, Decision::Stay);
        assert_eq!(outcome.best, None);
        assert_eq!(outcome.not_scored.len(), 2);
        for channel in &outcome.not_scored {
            assert_eq!(
                channel.reason,
                "the address of the link's own peer is not known at the slave, and a network its \
                 survey decoded may be that peer"
            );
        }
    }

    // Its survey was stored without the peer, so the peer was known then and is
    // not among what is left; or it decoded nobody; or it measured airtime and
    // names no transmitter at all. Then there is nobody to mistake.
    let known = evaluate(&n1());
    let mut taken_out = not_known(Vec::new());
    taken_out.link.slave.surveys[0]
        .survey
        .take_out_peer(&Peer::new([MASTER_MAC]));
    let mut decoded_nobody = not_known(Vec::new());
    decoded_nobody.link.slave.surveys[0].survey.networks.clear();
    for input in [taken_out, decoded_nobody] {
        assert_eq!(evaluate(&input), known);
    }
    // What a survey stored without the peer still holds is a stranger's.
    let mut beside_a_stranger = n1();
    let heard = &mut beside_a_stranger.link.slave.surveys[0].survey;
    heard
        .networks
        .push(network("4C:5E:0C:11:22:33", 5805, 20, -80));
    let known = evaluate(&beside_a_stranger);
    let heard = &mut beside_a_stranger.link.slave.surveys[0].survey;
    heard.take_out_peer(&Peer::new([MASTER_MAC]));
    assert_eq!(heard.networks.len(), 1);
    beside_a_stranger.link.slave.peer = Vec::new();
    assert_eq!(evaluate(&beside_a_stranger), known);
    assert!(known.not_scored.is_empty(), "{:?}", known.not_scored);
    let mut airtime = not_known(Vec::new());
    airtime.link.slave.surveys = vec![fresh(usage("s", End::Slave, &[]))];
    let airtime = evaluate(&airtime);
    assert!(airtime.not_scored.is_empty(), "{:?}", airtime.not_scored);
    share(scored(&airtime, ch(5755, 40)).q, 0.3, 0.300);

    // A neighbour on the same mast whose slave does not know its master:
    // read as drowned by that master already, it would have nothing left to
    // lose to this link beside it, and the harm would be none.
    let mut neighbour = link(
        ch(5785, 20),
        vec![usage("l2-m", End::Master, &[])],
        vec![scan(
            "l2-s",
            End::Slave,
            &[5785],
            -95,
            ch(5785, 20),
            vec![network("00:0C:42:CC:00:07", 5785, 20, -55)],
        )],
    )
    .link;
    neighbour.id = "link-2".to_string();
    neighbour.slave.peer = Vec::new();
    let mut input = link(
        ch(5745, 20),
        vec![usage("m", End::Master, &[])],
        vec![usage("s", End::Slave, &[])],
    );
    input.candidates = candidates(&[ch(5765, 20)]);
    input.others = vec![OtherLink {
        link: neighbour,
        couplings: vec![Coupling {
            end: End::Master,
            name: "MAST/L1".to_string(),
            addresses: Vec::new(),
            coupled_dbm: Some(-48.0),
            synchronised: false,
        }],
    }];
    assert_eq!(
        scored(&evaluate(&input), ch(5765, 20)).assumed,
        vec![
            "the harm to link link-2: the address of the link's own peer is not known at the \
             slave, and a network its survey decoded may be that peer"
        ]
    );
}

#[test]
fn a_channel_never_surveyed_is_unknown_and_is_never_scored_as_clean() {
    // N4: the slave's list holds 5755 alone, so its survey covered 5755 and
    // nothing else. The link is 20 MHz wide on 5755.
    let master = scan(
        "m",
        End::Master,
        &[5745, 5755, 5765, 5785],
        -95,
        ch(5755, 20),
        Vec::new(),
    );
    let slave = scan("s", End::Slave, &[5755], -95, ch(5755, 20), Vec::new());
    let mut input = link(ch(5755, 20), vec![master], vec![slave]);
    input
        .link
        .master
        .radio
        .as_mut()
        .unwrap()
        .allowed
        .as_mut()
        .unwrap()
        .rows = list()
        .into_iter()
        .chain([crate::ListRow {
            control_mhz: 5755,
            widths: vec![20],
            radar: Some(false),
            max_power_dbm: Some(30),
            restrictions: Vec::new(),
        }])
        .collect();
    input.candidates = candidates(&[ch(5775, 20), ch(5765, 20), ch(5765, 40)]);
    let n4 = evaluate(&input);
    assert!(n4.current.is_some());
    let reason = |channel| {
        n4.not_scored
            .iter()
            .find(|not| not.channel == channel)
            .map(|not| not.reason.clone())
            .unwrap_or_else(|| panic!("{channel} was scored"))
    };
    assert_eq!(reason(ch(5775, 20)), "never surveyed at the slave");
    // Half surveyed is not surveyed: the unknown half is not quiet.
    assert_eq!(
        reason(ch(5765, 20)),
        "never surveyed at the slave on 5765-5775 MHz"
    );
    assert_eq!(
        reason(ch(5765, 40)),
        "never surveyed at the slave on 5765-5785 MHz"
    );
    assert!(n4.candidates.is_empty());
    let finding = n4
        .findings
        .iter()
        .find(|f| f.kind == FindingKind::SurveyCoveredOneChannel)
        .expect("the finding");
    assert_eq!(
        finding.text,
        "a survey of the slave: it covered one channel (5755 MHz); the order is: prepare the \
         slave's list, survey, evaluate"
    );

    // Two narrow surveys of the slave are both described, once each.
    let mut twice = input.clone();
    let mut other = twice.link.slave.surveys[0].clone();
    other.survey.covered.control_mhz = vec![5765, 5765];
    twice
        .link
        .slave
        .surveys
        .extend([other, twice.link.slave.surveys[0].clone()]);
    let texts: Vec<String> = evaluate(&twice)
        .findings
        .into_iter()
        .map(|finding| finding.text)
        .collect();
    assert_eq!(
        texts,
        vec![
            "surveys of the slave: it covered one channel (5755 MHz); it covered one channel (5765 \
             MHz); the order is: prepare the slave's list, survey, evaluate"
        ]
    );

    // One that walked two channels ranks two, and is no narrow survey.
    let mut two = input.clone();
    two.link.slave.surveys[0].survey.covered.control_mhz = vec![5755, 5765];
    let two = evaluate(&two);
    assert_eq!(
        scored(&two, ch(5765, 20)).evidence.slave,
        Class::NothingDecoded
    );
    assert!(two.findings.is_empty(), "{:?}", two.findings);

    // With the list `default`, what the survey walked cannot be shown: it
    // rules nothing in, not even the channel in use, and says so.
    let mut unknown = input.clone();
    let survey = &mut unknown.link.slave.surveys[0].survey;
    survey.covered = crate::Coverage {
        known: false,
        control_mhz: vec![5755],
    };
    let default = evaluate(&unknown);
    assert_eq!(default.current, None);
    assert!(
        default
            .not_scored
            .iter()
            .all(|not| not.reason.starts_with("never surveyed at the slave"))
    );
    assert!(default.findings.iter().any(|f| {
        f.kind == FindingKind::SurveyCoveredOneChannel && f.text.contains("cannot be shown")
    }));
}

#[test]
fn a_channel_the_link_would_drop_on_when_the_neighbour_transmits_is_not_a_target() {
    // T2: quiet most of the time at the slave, 5795/40 is under the floor
    // whenever its neighbour transmits.
    let mut input = link(
        ch(5755, 40),
        vec![usage("m", End::Master, &[(5745, 20, -74.0, 20.0)])],
        vec![usage("s", End::Slave, &[(5795, 40, -61.0, 80.0)])],
    );
    input.candidates = candidates(&[ch(5795, 40), ch(5510, 40)]);
    let t2 = evaluate(&input);
    let current = scored(&t2, ch(5755, 40));
    mbps(current.down_bps, 360.0, 360.0);
    mbps(current.up_bps, 320.4, 320.4);
    share(current.q, 0.89, 0.890);
    let busy = scored(&t2, ch(5795, 40));
    mbps(busy.down_bps, 93.6, 93.6);
    share(busy.q, 0.26, 0.260);
    figure(busy.ends.slave.busy_snr_db, 5.999_979_571_021_163, 6.0, 1);
    assert_eq!(busy.not_a_target, vec!["busy SNR 6.0 dB at the slave"]);
    let radar = scored(&t2, ch(5510, 40));
    share(radar.q, 1.0, 1.000);
    share(radar.a, 0.95, 0.950);
    assert!(!radar.not_a_target.is_empty());
    assert_eq!(t2.best, None);
    assert_eq!(t2.decision, Decision::Stay);
    assert_eq!(
        t2.why,
        "no channel but the present one is a possible target"
    );

    // From the master's survey alone, the slave as it is now: 5795/40 scores
    // 1.000 and is a possible target, because the slave's figures are its
    // present ones and predict nothing.
    let mut master_alone = input.clone();
    master_alone.link.slave.surveys.clear();
    master_alone.link.slave.present = Some(Present {
        quiet_snr_db: 36.969_100_130_080_56,
        busy_snr_db: 30.261_331_841_968_53,
        busy: 0.8,
        width_mhz: 40,
    });
    let alone = evaluate(&master_alone);
    let not_ruled_out = scored(&alone, ch(5795, 40));
    share(not_ruled_out.q, 1.0, 1.000);
    assert!(
        not_ruled_out.not_a_target.is_empty(),
        "{:?}",
        not_ruled_out.not_a_target
    );

    // N2, the same link seen by `scan`: the networks heard rule 5795/40 out.
    let master = scan(
        "m",
        End::Master,
        &WALKED,
        -92,
        ch(5755, 40),
        vec![network("4C:5E:0C:11:22:33", 5745, 20, -74)],
    );
    let slave = scan(
        "s",
        End::Slave,
        &WALKED,
        -92,
        ch(5755, 40),
        vec![network("4C:5E:0C:44:55:66", 5795, 40, -61)],
    );
    let mut seen = link(ch(5755, 40), vec![master], vec![slave]);
    seen.candidates = candidates(&[ch(5795, 40)]);
    let n2 = evaluate(&seen);
    let current = scored(&n2, ch(5755, 40));
    mbps(current.up_bps, 162.0, 162.0);
    share(current.q, 0.45, 0.450);
    let ruled_out = scored(&n2, ch(5795, 40));
    mbps(ruled_out.down_bps, 27.0, 27.0);
    share(ruled_out.q, 0.075, 0.075);
    figure(
        ruled_out.ends.slave.busy_snr_db,
        5.999_989_836_355_581,
        6.0,
        1,
    );
    assert_eq!(ruled_out.not_a_target, vec!["busy SNR 6.0 dB at the slave"]);
    // From the master's survey alone it is not ruled out.
    seen.link.slave.surveys.clear();
    seen.link.slave.present = Some(clean_now());
    let from_master = evaluate(&seen);
    assert_eq!(
        scored(&from_master, ch(5795, 40)).evidence.master,
        Class::NothingDecoded
    );
}

#[test]
fn a_radar_channel_is_priced_and_never_chosen() {
    let t7 = |busy_on: f64, busy_beside: f64, detections: u32| {
        let mut input = link(
            ch(5755, 40),
            vec![usage(
                "m",
                End::Master,
                &[(5755, 40, -70.0, busy_on), (5795, 40, -66.0, busy_beside)],
            )],
            vec![usage("s", End::Slave, &[])],
        );
        input.candidates = vec![
            Candidate {
                channel: ch(5795, 40),
                detections: 0,
            },
            Candidate {
                channel: ch(5510, 40),
                detections,
            },
        ];
        evaluate(&input)
    };

    // T7a: the radar channel, with one detection in 30 days, would gain
    // 0.180 against the 0.20 a radar channel would have had to clear.
    let t7a = t7(40.0, 30.0, 1);
    share(scored(&t7a, ch(5755, 40)).a, 0.72, 0.720);
    let beside = scored(&t7a, ch(5795, 40));
    share(beside.a, 0.69, 0.690);
    figure(
        beside.ends.master.busy_snr_db,
        10.994_876_895_643_397,
        11.0,
        1,
    );
    assert_eq!(beside.not_a_target, vec!["busy SNR 11.0 dB at the master"]);
    let radar = scored(&t7a, ch(5510, 40));
    assert_eq!(radar.radar, Radar::Radar);
    share(radar.k_dfs, 0.9, 0.900);
    share(radar.a, 0.9, 0.900);
    share(radar.gain.unwrap(), 0.18, 0.180);
    figure(radar.required, 0.2, 0.20, 2);
    assert_eq!(
        radar.not_a_target,
        vec!["radar channel at the master", "radar channel at the slave"]
    );
    assert_eq!(t7a.decision, Decision::Stay);
    assert!(t7a.findings.is_empty(), "{:?}", t7a.findings);
    // Neither is a target: the higher score is shown first.
    let shown: Vec<Channel> = t7a.candidates.iter().map(|c| c.channel).collect();
    assert_eq!(shown, vec![ch(5510, 40), ch(5795, 40)]);

    // T7b: busier, and no radar history. The radar channel would gain
    // 0.510: it is the best channel, shown with what it would cost and not
    // offered.
    let t7b = t7(80.0, 70.0, 0);
    share(scored(&t7b, ch(5755, 40)).a, 0.44, 0.440);
    share(scored(&t7b, ch(5795, 40)).a, 0.38, 0.380);
    let radar = scored(&t7b, ch(5510, 40));
    share(radar.a, 0.95, 0.950);
    share(radar.gain.unwrap(), 0.51, 0.510);
    assert_eq!(t7b.best, None);
    assert_eq!(t7b.decision, Decision::Stay);
    assert_eq!(t7b.findings.len(), 1);
    assert_eq!(t7b.findings[0].kind, FindingKind::BestIsRadar);

    // Five detections cost what they cost, and a sixth nothing more.
    for detections in [5, 6, 40] {
        let often = t7(40.0, 30.0, detections);
        share(scored(&often, ch(5510, 40)).k_dfs, 0.7, 0.700);
    }

    // T12 (f): a link that sits on a radar channel may be moved off it, and
    // its own channel is priced as what it is.
    let mut on_radar = link(
        ch(5510, 40),
        vec![usage("m", End::Master, &[(5510, 40, -66.0, 70.0)])],
        vec![usage("s", End::Slave, &[])],
    );
    on_radar.candidates = candidates(&[ch(5795, 40)]);
    let off = evaluate(&on_radar);
    let current = off.current.as_ref().unwrap();
    assert_eq!(current.radar, Radar::Radar);
    share(current.k_dfs, 0.95, 0.950);
    assert!(scored(&off, ch(5795, 40)).not_a_target.is_empty());
    assert_eq!(off.best, Some(ch(5795, 40)));
    assert_eq!(off.decision, Decision::Proposal);
    // What the link achieves on a radar channel is priced as the channel is:
    // 0.8 of its need there is worth 0.760.
    on_radar.achieved = achieving(0.8, 360e6);
    share(evaluate(&on_radar).base.unwrap(), 0.76, 0.760);
}

#[test]
fn a_channel_with_no_radar_mark_is_a_radar_channel() {
    // T12 (a): both 20 MHz rows of 5795/40 marked not radar: a possible
    // target, at full price.
    let mut input = link(
        ch(5755, 40),
        vec![usage("m", End::Master, &[(5745, 20, -70.0, 60.0)])],
        vec![usage("s", End::Slave, &[])],
    );
    input.candidates = candidates(&[ch(5795, 40)]);
    let marked = evaluate(&input);
    let clear = scored(&marked, ch(5795, 40));
    assert_eq!(clear.radar, Radar::NotRadar);
    assert_eq!(clear.k_dfs, 1.0);
    assert!(clear.not_a_target.is_empty());

    let with_row_5805 = |radar: Option<bool>| {
        let mut input = input.clone();
        let rows = &mut input
            .link
            .master
            .radio
            .as_mut()
            .unwrap()
            .allowed
            .as_mut()
            .unwrap()
            .rows;
        rows.iter_mut()
            .find(|row| row.control_mhz == 5805)
            .unwrap()
            .radar = radar;
        evaluate(&input)
    };
    // (b): one of its rows is marked radar.
    let one_radar = with_row_5805(Some(true));
    let radar = scored(&one_radar, ch(5795, 40));
    assert_eq!(radar.radar, Radar::Radar);
    assert_eq!(radar.not_a_target, vec!["radar channel at the master"]);
    // (c): one of its rows carries no mark: treated as radar, priced as
    // radar, and never a target.
    let unmarked = with_row_5805(None);
    let unknown = scored(&unmarked, ch(5795, 40));
    assert_eq!(unknown.radar, Radar::Unknown);
    share(unknown.k_dfs, 0.95, 0.950);
    share(unknown.a, 0.95, 0.950);
    assert_eq!(
        unknown.not_a_target,
        vec!["radar status unknown at the master"]
    );
    assert_eq!(unmarked.best, None);
    // The best channel is not offered for it, and is not called a radar
    // channel: nobody said that it is.
    let said = |outcome: &Outcome| -> Vec<String> {
        outcome.findings.iter().map(|f| f.text.clone()).collect()
    };
    assert_eq!(
        said(&unmarked),
        vec![
            "5795/40 scores 0.950 and would gain 0.370, over the 0.20 a radar channel would have to \
             clear: its radar status is not known, which counts as a radar channel, shown with what \
             it would cost and never offered"
        ]
    );
    assert!(said(&one_radar)[0].contains("clear: it is a radar channel, shown"));
    // A list whose read has not been checked is no list: unknown again.
    let mut unchecked = input.clone();
    unchecked
        .link
        .slave
        .radio
        .as_mut()
        .unwrap()
        .allowed
        .as_mut()
        .unwrap()
        .checked = false;
    let not_checked = evaluate(&unchecked);
    let unproven = scored(&not_checked, ch(5795, 40));
    assert_eq!(unproven.radar, Radar::Unknown);
    assert!(
        unproven
            .not_a_target
            .contains(&"radar status unknown at the slave".to_string())
    );
    assert!(
        unproven.not_a_target.contains(
            &"the slave's own list has not been checked against a real device".to_string()
        )
    );
}

#[test]
fn a_channel_with_no_power_figure_is_not_a_target() {
    // T12 (d): a row under 5795/40 with no power figure. It is scored and
    // shown, and it is not a target: its permitted power is not known.
    let mut input = link(
        ch(5755, 40),
        vec![usage("m", End::Master, &[(5745, 20, -70.0, 60.0)])],
        vec![usage("s", End::Slave, &[])],
    );
    input.candidates = candidates(&[ch(5795, 40)]);
    for row in rows(&mut input.link.slave, &[5785]) {
        row.max_power_dbm = None;
    }
    let outcome = evaluate(&input);
    let unknown = scored(&outcome, ch(5795, 40));
    share(unknown.q, 1.0, 1.000);
    assert_eq!(
        unknown.not_a_target,
        vec!["its permitted power is not known at the slave"]
    );
    // Its figures rest on a power term nobody could compute, and say so.
    assert!(
        unknown
            .assumed
            .contains(&"the slave's permitted power on 5795/40".to_string())
    );
    assert_eq!(outcome.best, None);
    assert_eq!(outcome.decision, Decision::Stay);

    // The figure missing under the channel in use: what the slave would give
    // up elsewhere is not known, and there it has the power it has.
    for row in rows(&mut input.link.slave, &[5745, 5785]) {
        row.max_power_dbm = (row.control_mhz == 5785).then_some(30);
    }
    let outcome = evaluate(&input);
    assert!(outcome.current.as_ref().unwrap().assumed.is_empty());
    assert_eq!(
        scored(&outcome, ch(5795, 40)).assumed,
        vec!["the slave's permitted power on 5795/40"]
    );
}

#[test]
fn another_width_is_shown_and_never_chosen() {
    // T4: an 80 MHz link whose lower half is busy at the slave. A 40 MHz
    // channel would serve it better, and the width is never changed.
    let mut input = link(
        ch(5775, 80),
        vec![usage("m", End::Master, &[])],
        vec![usage("s", End::Slave, &[(5755, 40, -68.0, 90.0)])],
    );
    input.link.master.signal_dbm = Some(-58.0);
    input.link.slave.signal_dbm = Some(-58.0);
    input.candidates = candidates(&[ch(5795, 40)]);
    let t4 = evaluate(&input);
    let wide = scored(&t4, ch(5775, 80));
    mbps(wide.down_bps, 235.95, 235.9);
    mbps(wide.up_bps, 780.0, 780.0);
    share(wide.q, 0.3025, 0.302);
    let narrow = scored(&t4, ch(5795, 40));
    mbps(narrow.down_bps, 360.0, 360.0);
    mbps(narrow.up_bps, 360.0, 360.0);
    share(narrow.q, 0.461_538_461_538_461_54, 0.462);
    share(narrow.gain.unwrap(), 0.159_038_461_538_461_54, 0.159);
    figure(
        narrow.a / t4.base.unwrap(),
        1.525_746_980_292_434_8,
        1.53,
        2,
    );
    assert_eq!(
        narrow.not_a_target,
        vec!["another width (40 MHz) than the link's 80 MHz"]
    );
    assert_eq!(t4.best, None);
    assert_eq!(t4.decision, Decision::Stay);
    assert_eq!(t4.findings.len(), 1);
    assert_eq!(t4.findings[0].kind, FindingKind::NarrowerWouldServe);
    assert_eq!(
        t4.findings[0].text,
        "5795/40 scores 0.462 and would gain 0.159 at a ratio of 1.53: it is 40 MHz wide where the \
         link is 80, and no width is changed, so it is shown and not offered"
    );

    // Where the link carries nothing now, no number of times is a ratio.
    let mut dead = input.clone();
    dead.link.slave.surveys = vec![super::fixtures::fresh(usage(
        "s",
        End::Slave,
        &[(5745, 20, -40.0, 100.0)],
    ))];
    let dead = evaluate(&dead);
    assert_eq!(dead.base, Some(0.0));
    assert_eq!(
        dead.findings[0].text,
        "5795/40 scores 0.312 and would gain 0.312: it is 40 MHz wide where the link is 80, and no \
         width is changed, so it is shown and not offered"
    );

    // The same spectrum with its control channel at the other end is another
    // layout: the slave would look for the master where it is not.
    let mut turned = link(
        ch(5755, 40),
        vec![usage("m", End::Master, &[(5745, 20, -70.0, 60.0)])],
        vec![usage("s", End::Slave, &[])],
    );
    let upside_down = Channel::new(5805, 40, -10);
    assert_eq!(upside_down.span(), ch(5795, 40).span());
    turned.candidates = candidates(&[upside_down]);
    let turned = evaluate(&turned);
    share(scored(&turned, upside_down).q, 1.0, 1.000);
    assert_eq!(
        scored(&turned, upside_down).not_a_target,
        vec!["another layout than the link's: its control channel sits elsewhere"]
    );
    assert_eq!(turned.best, None);

    // T5: with a need of 150 each way, both carry it: nothing to gain.
    input.link.need = crate::NeedInput {
        committed_down_bps: Some(150e6 * 0.5 * 0.7),
        committed_up_bps: Some(150e6 * 0.5 * 0.7),
        downlink_share: Some(0.5),
        ..crate::NeedInput::default()
    };
    let t5 = evaluate(&input);
    share(scored(&t5, ch(5775, 80)).q, 1.0, 1.000);
    share(scored(&t5, ch(5795, 40)).q, 1.0, 1.000);
    share(scored(&t5, ch(5795, 40)).gain.unwrap(), 0.0, 0.000);
    assert_eq!(t5.decision, Decision::Stay);
    assert!(t5.findings.is_empty(), "{:?}", t5.findings);
}

#[test]
fn a_blind_end_is_never_better_on_a_candidate_than_it_is_now() {
    // T9a: master only, the master clean. The downlink, received at the
    // slave Nocturne cannot see: quiet SNR 37, busy SNR 11, busy half the
    // time.
    let mut input = link(ch(5755, 40), vec![usage("m", End::Master, &[])], Vec::new());
    master_only(
        &mut input,
        Present {
            quiet_snr_db: 37.0,
            busy_snr_db: 11.0,
            busy: 0.5,
            width_mhz: 40,
        },
    );
    input.candidates = candidates(&[ch(5795, 40)]);
    let t9a = evaluate(&input);
    for channel in [ch(5755, 40), ch(5795, 40)] {
        let both = scored(&t9a, channel);
        mbps(both.down_bps, 220.5, 220.5);
        mbps(both.up_bps, 360.0, 360.0);
        share(both.q, 0.6125, 0.613);
        assert_eq!(both.evidence.slave, Class::NoBetterThanNow);
        assert_eq!(both.ends.slave.signal_dbm, None);
        // 11 dB while the neighbour transmits is under what a channel must
        // promise, and it is what the link lives with where it is: nobody
        // predicted it of 5795/40, and it does not rule 5795/40 out.
        assert!(both.not_a_target.is_empty(), "{:?}", both.not_a_target);
    }
    share(t9a.gain.unwrap(), 0.0, 0.000);
    assert_eq!(t9a.decision, Decision::Stay);
    assert_eq!(
        t9a.why,
        "the worse direction is received at the slave, which has no survey"
    );
    assert_eq!(t9a.findings.len(), 1);
    assert_eq!(t9a.findings[0].kind, FindingKind::BlindBottleneck);
    assert!(t9a.one_sided);
    assert!(
        t9a.assumed
            .contains(&"the slave end is no better than now".to_string())
    );

    // The bottleneck at the blind end is not cured by anything the master
    // sees: with the master's own channel busy, the slave still limits every
    // candidate to what it has now.
    let mut busy_master = input.clone();
    busy_master.link.master.surveys = vec![super::fixtures::fresh(usage(
        "m",
        End::Master,
        &[(5755, 40, -70.0, 40.0)],
    ))];
    let still = evaluate(&busy_master);
    assert!(scored(&still, ch(5795, 40)).q <= 0.6125 + 1e-12);
    assert_eq!(still.decision, Decision::Stay);
}

#[test]
fn a_wider_candidate_costs_a_blind_end_its_thermal_noise_and_a_narrower_one_earns_it_nothing() {
    // T9a's unseen slave, measured at 40 MHz: on 80 MHz it collects 3 dB more
    // noise; on 20 MHz it earns nothing back.
    let mut input = link(ch(5755, 40), vec![usage("m", End::Master, &[])], Vec::new());
    master_only(
        &mut input,
        Present {
            quiet_snr_db: 37.0,
            busy_snr_db: 11.0,
            busy: 0.5,
            width_mhz: 40,
        },
    );
    input.candidates = candidates(&[ch(5775, 80), ch(5745, 20)]);
    let outcome = evaluate(&input);
    let wider = scored(&outcome, ch(5775, 80));
    // 37 - 3.01 still meets the top modulation; 11 - 3.01 falls to the
    // second: 0.5 * 780 + 0.5 * 117.
    mbps(wider.down_bps, 448.5, 448.5);
    figure(
        wider.ends.slave.busy_snr_db,
        11.0 - 3.010_299_956_639_812,
        8.0,
        1,
    );
    let narrower = scored(&outcome, ch(5745, 20));
    // 11 dB, not 14: 0.5 * 173.3 + 0.5 * 39.
    mbps(narrower.down_bps, 106.166_666_666_666_67, 106.2);
    assert_eq!(narrower.ends.slave.busy_snr_db, 11.0);
}

#[test]
fn a_higher_power_limit_elsewhere_earns_nothing() {
    // N7, the other way round: the transmitter's list gives 23 dBm on the
    // row of the channel in use and 30 on the candidate's. A higher limit is
    // a limit, not a setting: the candidate scores as with equal limits.
    let lists = |current: i32, candidate: i32| {
        let mut input = link(
            ch(5755, 40),
            vec![usage("m", End::Master, &[])],
            vec![usage("s", End::Slave, &[])],
        );
        input.candidates = candidates(&[ch(5795, 40)]);
        for row in &mut input
            .link
            .master
            .radio
            .as_mut()
            .unwrap()
            .allowed
            .as_mut()
            .unwrap()
            .rows
        {
            row.max_power_dbm = Some(match row.control_mhz {
                5745 | 5765 => current,
                _ => candidate,
            });
        }
        input
    };
    let higher = evaluate(&lists(23, 30));
    let equal = evaluate(&lists(30, 30));
    let there = scored(&higher, ch(5795, 40));
    assert_eq!(there.ends.slave.signal_dbm, Some(-55.0));
    assert_eq!(there, scored(&equal, ch(5795, 40)));

    // A radio that does not lower its own power keeps it everywhere: no term
    // at all, and a lower limit there makes the channel no target.
    let mut fixed = lists(30, 23);
    fixed.link.master.radio.as_mut().unwrap().bounds_power = Some(false);
    let kept = evaluate(&fixed);
    let lower = scored(&kept, ch(5795, 40));
    assert_eq!(lower.ends.slave.signal_dbm, Some(-55.0));
    assert_eq!(
        lower.not_a_target,
        vec![
            "the master does not lower its own power, and its limit here (23 dBm) is under the \
             present channel's (30 dBm)"
        ]
    );
    // A power mode nobody read is taken as one that does not lower it, and
    // is not called one. That the signal stays what it is there is then an
    // assumption, and is named.
    fixed.link.master.radio.as_mut().unwrap().bounds_power = None;
    let unread = evaluate(&fixed);
    let lower = scored(&unread, ch(5795, 40));
    assert_eq!(
        lower.not_a_target,
        vec![
            "whether the master lowers its own power is not known, and its limit here (23 dBm) is \
             under the present channel's (30 dBm)"
        ]
    );
    assert_eq!(
        lower.assumed,
        vec!["the master's permitted power on 5795/40".to_string()]
    );
    assert_eq!(lower.ends.slave.signal_dbm, Some(-55.0));
    // At the same limit it transmits as it does now, whatever its mode: there
    // is nothing to assume, and nothing to refuse the channel for.
    for mode in [Some(false), None] {
        let mut level = lists(30, 30);
        level.link.master.radio.as_mut().unwrap().bounds_power = mode;
        let level = evaluate(&level);
        let there = scored(&level, ch(5795, 40));
        assert!(there.not_a_target.is_empty(), "{:?}", there.not_a_target);
        assert!(there.assumed.is_empty(), "{:?}", there.assumed);
        assert_eq!(there.ends.slave.signal_dbm, Some(-55.0));
    }
    // A list nobody checked says nothing of the limit: the signal stays what
    // it is, and that is an assumption.
    let mut unchecked = lists(30, 23);
    let radio = unchecked.link.master.radio.as_mut().unwrap();
    radio.allowed.as_mut().unwrap().checked = false;
    let unchecked = evaluate(&unchecked);
    let there = scored(&unchecked, ch(5795, 40));
    assert_eq!(there.ends.slave.signal_dbm, Some(-55.0));
    assert_eq!(
        there.assumed,
        vec!["the master's permitted power on 5795/40".to_string()]
    );
    // With no figure for the present channel either, nothing shows that the
    // limit there is not lower.
    for row in &mut fixed
        .link
        .master
        .radio
        .as_mut()
        .unwrap()
        .allowed
        .as_mut()
        .unwrap()
        .rows
    {
        if row.control_mhz == 5745 {
            row.max_power_dbm = None;
        }
    }
    assert_eq!(
        reasons(&fixed, ch(5795, 40)),
        vec![
            "whether the master lowers its own power is not known, and the present channel's limit \
             is not known"
        ]
    );
}

#[test]
fn the_power_term_is_two_rows_of_the_devices_own_list() {
    // N7: the master's own list gives 30 dBm on the rows of the channel in
    // use and 23 on one row of the candidate's. The slave receives 7 dB
    // less there, whatever the master transmits now: the term is the lowest
    // row the candidate spans against the lowest the present channel spans.
    let mut input = link(
        ch(5755, 40),
        vec![usage("m", End::Master, &[])],
        vec![usage("s", End::Slave, &[])],
    );
    input.candidates = candidates(&[ch(5795, 40)]);
    for row in &mut input
        .link
        .master
        .radio
        .as_mut()
        .unwrap()
        .allowed
        .as_mut()
        .unwrap()
        .rows
    {
        if row.control_mhz == 5805 {
            row.max_power_dbm = Some(23);
        }
    }
    let outcome = evaluate(&input);
    let candidate = scored(&outcome, ch(5795, 40));
    figure(candidate.ends.slave.signal_dbm.unwrap(), -62.0, -62.0, 1);
    // The uplink is sent by the slave, whose own list is unchanged.
    assert_eq!(candidate.ends.master.signal_dbm, Some(-55.0));
    assert!(candidate.assumed.is_empty(), "{:?}", candidate.assumed);
    // The channel in use gives up nothing against itself.
    assert_eq!(
        outcome.current.as_ref().unwrap().ends.slave.signal_dbm,
        Some(-55.0)
    );

    // With no figure on the candidate's row it is not a target at all.
    for row in &mut input
        .link
        .master
        .radio
        .as_mut()
        .unwrap()
        .allowed
        .as_mut()
        .unwrap()
        .rows
    {
        if row.control_mhz == 5805 {
            row.max_power_dbm = None;
        }
    }
    assert_eq!(
        reasons(&input, ch(5795, 40)),
        vec!["its permitted power is not known at the master"]
    );
}

#[test]
fn an_unseen_slaves_power_is_an_assumption_and_a_lower_limit_on_the_masters_list_is_not_a_target() {
    // T9b: master only, the master hearing a neighbour on its own channel
    // 70 % of the time, the slave's present figures clean, the master's list
    // giving 5755 and 5795 the same power figure.
    let mut input = link(
        ch(5755, 40),
        vec![usage("m", End::Master, &[(5755, 40, -65.0, 70.0)])],
        Vec::new(),
    );
    master_only(&mut input, clean_now());
    input.candidates = candidates(&[ch(5795, 40)]);
    let t9b = evaluate(&input);
    let current = scored(&t9b, ch(5755, 40));
    mbps(current.up_bps, 164.7, 164.7);
    share(current.q, 0.4575, 0.458);
    let candidate = scored(&t9b, ch(5795, 40));
    share(candidate.q, 1.0, 1.000);
    // The uplink's power term is 0 because the slave's list cannot be read,
    // and that is named, never presented as a measurement.
    assert_eq!(
        candidate.assumed,
        vec![
            "the slave end is no better than now".to_string(),
            "the slave's permitted power on 5795/40".to_string()
        ]
    );
    assert!(
        t9b.assumed
            .contains(&"the slave's permitted power on 5795/40".to_string())
    );
    share(t9b.gain.unwrap(), 0.5425, 0.542);
    figure(t9b.required.unwrap(), 0.2, 0.20, 2);
    assert_eq!(t9b.decision, Decision::Proposal);
    assert!(t9b.trial);
    assert_eq!(
        t9b.held_by,
        vec![
            "row 2 (measured): 5755/40 at the slave: assumed no better than now; 5795/40 at the \
             slave: assumed no better than now",
            "row 3 (both ends seen): no survey at the slave",
            "row 4 (explained): what the link achieves on its current channel is not known",
            "row 5 (persistence): surveys of 5795/40 that qualified on 1 day at the master and 0 \
             different days at the slave within the last 5 days, where 3 different days are needed \
             at each end, one of them taken in the busy hours; none at the slave was",
            "row 7 (fresh): no survey of 5795/40 at the slave"
        ]
    );

    // Variant: the master's list gives 5795 a lower figure than 5755. A slave
    // in a fixed-power mode that followed would transmit above that limit,
    // and its mode cannot be read: not a target.
    for row in &mut input
        .link
        .master
        .radio
        .as_mut()
        .unwrap()
        .allowed
        .as_mut()
        .unwrap()
        .rows
    {
        if row.control_mhz == 5785 || row.control_mhz == 5805 {
            row.max_power_dbm = Some(23);
        }
    }
    let lower = evaluate(&input);
    assert_eq!(
        scored(&lower, ch(5795, 40)).not_a_target,
        vec!["the slave's power mode and its list cannot be read"]
    );
    assert_eq!(lower.decision, Decision::Stay);
}

#[test]
fn a_slave_surveyed_before_it_could_no_longer_be_asked_is_not_a_blind_end() {
    // T9b's link, whose slave gave a clean survey and is not managed any more.
    let mut input = link(
        ch(5755, 40),
        vec![usage("m", End::Master, &[(5755, 40, -65.0, 70.0)])],
        vec![usage("s", End::Slave, &[])],
    );
    input.link.slave.radio = None;
    input.candidates = candidates(&[ch(5795, 40)]);
    let seen = evaluate(&input);
    assert!(!seen.one_sided);
    // Its end was seen, so the gain it needs is not doubled. A person still
    // states that it will follow, and the proposal is a trial for that.
    let there = scored(&seen, ch(5795, 40));
    figure(there.required, 0.1, 0.10, 2);
    assert!(there.slave_unseen);
    assert_eq!(there.evidence.slave, Class::Measured);
    // What the master receives there is what it receives here: the limit of a
    // slave that cannot be asked is not known, and that is named.
    assert_eq!(there.ends.master.signal_dbm, Some(-55.0));
    assert_eq!(
        there.assumed,
        vec!["the slave's permitted power on 5795/40".to_string()]
    );
    assert_eq!(seen.decision, Decision::Proposal);
    assert!(seen.trial);
}

/// T1's link: a neighbour busy 60 % of the time on the master's channel,
/// 5795/40 clean at both ends and in both lists.
fn t1() -> EngineInput {
    let mut input = link(
        ch(5755, 40),
        vec![usage("m", End::Master, &[(5745, 20, -70.0, 60.0)])],
        vec![usage("s", End::Slave, &[])],
    );
    input.candidates = candidates(&[ch(5795, 40)]);
    input
}

#[test]
fn where_a_slave_looks_is_what_it_walks_and_not_what_its_list_names() {
    // T11 (a): the slave's list is 5745,5755,5765, and 5795/40 is found on
    // 5785.
    let scan_list = |plain: &[u32], effective: Option<&[u32]>| {
        let mut input = t1();
        facts(&mut input.link.slave).scan = Some(ScanList {
            plain_mhz: plain.to_vec(),
            effective_mhz: effective.map(<[u32]>::to_vec),
        });
        input
    };
    let unprepared = evaluate(&scan_list(&[5745, 5755, 5765], None));
    assert_eq!(
        scored(&unprepared, ch(5795, 40)).not_a_target,
        vec!["the slave does not look on 5785: prepare it first"]
    );
    assert_eq!(unprepared.best, None);
    assert_eq!(unprepared.decision, Decision::Stay);
    assert_eq!(unprepared.findings.len(), 1);
    assert_eq!(unprepared.findings[0].kind, FindingKind::SlaveCannotFollow);
    assert_eq!(
        unprepared.findings[0].text,
        "5795/40 would gain 0.420, and the slave does not look on 5785: prepare the slave first"
    );
    // After a prepare the list holds it.
    let prepared = evaluate(&scan_list(&[5745, 5755, 5765, 5785], None));
    assert_eq!(prepared.best, Some(ch(5795, 40)));
    assert_eq!(prepared.decision, Decision::Proposal);

    // Where the list the slave says it walks has a checked read, that
    // decides. The configured list names 5785, and the slave drops it from
    // its walk (its country does not allow it): a master sent there would be
    // looked for by nobody. Preparing the slave would add what its list
    // already names, so nobody is told to.
    let dropped = evaluate(&scan_list(&[5745, 5785], Some(&[5745])));
    assert_eq!(
        scored(&dropped, ch(5795, 40)).not_a_target,
        vec!["the slave's list names 5785, and the slave says it does not look there"]
    );
    assert_eq!(dropped.best, None);
    assert!(dropped.findings.is_empty(), "{:?}", dropped.findings);
    // T11 (b): a list that is only a name holds no plain number, and what the
    // slave walks holds it all the same.
    let named = evaluate(&scan_list(&[], Some(&[5745, 5785])));
    assert_eq!(named.best, Some(ch(5795, 40)));
    assert_eq!(
        reasons(&scan_list(&[], None), ch(5795, 40)),
        vec!["the slave does not look on 5785: prepare it first"]
    );

    // A list nobody could read holds nothing that can be shown.
    let mut unread = t1();
    facts(&mut unread.link.slave).scan = None;
    assert_eq!(
        reasons(&unread, ch(5795, 40)),
        vec!["the slave's list of places to look could not be read"]
    );

    // A channel another rule refuses too is not one to prepare a slave for.
    let mut excluded = scan_list(&[5745], None);
    excluded.exclude_mhz = vec![(5800, 5850)];
    let outcome = evaluate(&excluded);
    assert_eq!(scored(&outcome, ch(5795, 40)).not_a_target.len(), 2);
    assert!(outcome.findings.is_empty(), "{:?}", outcome.findings);
}

#[test]
fn a_channel_one_radio_does_not_list_at_its_width_is_no_target() {
    // T11 (e): on the master's list and not on the slave's, which stops at
    // 5765.
    let mut input = t1();
    facts(&mut input.link.slave)
        .allowed
        .as_mut()
        .unwrap()
        .rows
        .retain(|row| row.control_mhz <= 5765);
    assert_eq!(
        reasons(&input, ch(5795, 40)),
        vec![
            "radar status unknown at the slave",
            "not in the slave's own list at 40 MHz",
            "its permitted power is not known at the slave"
        ]
    );
    // Listed, and not at 40 MHz.
    let mut narrow = t1();
    for row in rows(&mut narrow.link.master, &[5785]) {
        row.widths = vec![20];
    }
    assert_eq!(
        reasons(&narrow, ch(5795, 40)),
        vec!["not in the master's own list at 40 MHz"]
    );
    // The width that counts is the channel's, not the one in use.
    let mut wide = t1();
    wide.candidates = candidates(&[ch(5785, 20)]);
    for row in rows(&mut wide.link.slave, &[5785]) {
        row.widths = vec![40];
    }
    assert_eq!(
        reasons(&wide, ch(5785, 20)),
        vec![
            "not in the slave's own list at 20 MHz",
            "another width (20 MHz) than the link's 40 MHz"
        ]
    );
}

#[test]
fn ends_in_different_countries_or_in_a_state_the_profile_refuses_have_no_target() {
    // T11 (d): the mismatch is the report, and nothing is a target.
    let mut input = t1();
    facts(&mut input.link.slave).country = Some("zx".to_string());
    let differ = evaluate(&input);
    assert_eq!(
        scored(&differ, ch(5795, 40)).not_a_target,
        vec!["the ends report different countries (zz and zx)"]
    );
    assert_eq!((differ.best, differ.decision), (None, Decision::Stay));

    // A country nobody read is not the same country.
    facts(&mut input.link.slave).country = None;
    assert_eq!(
        reasons(&input, ch(5795, 40)),
        vec!["the slave reports no country"]
    );

    let mut refused = t1();
    facts(&mut refused.link.master).refused = vec!["this radio is choosing its own channel".into()];
    assert_eq!(
        reasons(&refused, ch(5795, 40)),
        vec!["the master: this radio is choosing its own channel"]
    );
}

#[test]
fn what_the_operator_excluded_is_no_target_whichever_end_was_written_first() {
    // 5795/40 spans 5775 to 5815.
    let excluding = |from: u32, to: u32| {
        let mut input = t1();
        input.exclude_mhz = vec![(from, to)];
        let outcome = evaluate(&input);
        (
            scored(&outcome, ch(5795, 40)).not_a_target.clone(),
            outcome.best,
        )
    };
    let (why, best) = excluding(5800, 5900);
    assert_eq!(why, vec!["excluded by the operator (5800-5900 MHz)"]);
    assert_eq!(best, None);
    // Written the other way round it is the same stretch, not nothing.
    assert_eq!(excluding(5900, 5800).0.len(), 1);
    assert_eq!(excluding(5790, 5700).0.len(), 1);
    // Both of its ends are in it; the channel's upper edge is not in the
    // channel.
    assert_eq!(excluding(5700, 5775).0.len(), 1);
    assert_eq!(excluding(5700, 5774), (vec![], Some(ch(5795, 40))));
    assert_eq!(excluding(5815, 5900), (vec![], Some(ch(5795, 40))));
    assert_eq!(excluding(5814, 5900).0.len(), 1);

    // Nor is licensed spectrum, or a channel the link was sent home from.
    let mut licensed = t1();
    licensed.licensed_mhz = vec![(5790, 5790)];
    assert_eq!(
        reasons(&licensed, ch(5795, 40)),
        vec!["licensed spectrum (5790-5790 MHz)"]
    );
    let mut sent_home = t1();
    sent_home.quarantined = vec![ch(5795, 40)];
    assert_eq!(
        reasons(&sent_home, ch(5795, 40)),
        vec!["in quarantine: this link was sent home from it"]
    );
    sent_home.quarantined = vec![ch(5815, 40)];
    assert_eq!(evaluate(&sent_home).best, Some(ch(5795, 40)));
}

#[test]
fn an_indoor_only_channel_is_no_target_unless_both_radios_say_they_are_indoors() {
    let mut input = t1();
    for row in rows(&mut input.link.master, &[5805]) {
        row.restrictions = vec!["indoor".to_string()];
    }
    let refused = vec![
        "marked indoor-only at the master, and the radios do not both say they are installed \
         indoors",
    ];
    assert_eq!(reasons(&input, ch(5795, 40)), refused);
    facts(&mut input.link.master).installed_indoors = true;
    assert_eq!(reasons(&input, ch(5795, 40)), refused);
    facts(&mut input.link.slave).installed_indoors = true;
    assert!(reasons(&input, ch(5795, 40)).is_empty());

    // A slave that cannot be asked did not say so.
    master_only(&mut input, clean_now());
    assert_eq!(reasons(&input, ch(5795, 40)), refused);
    // A restriction that does not mean "indoors" is not this one.
    for row in rows(&mut input.link.master, &[5805]) {
        row.restrictions = vec!["outdoor-ok".to_string()];
    }
    assert!(reasons(&input, ch(5795, 40)).is_empty());
}

#[test]
fn an_unseen_masters_power_is_judged_as_an_unseen_slaves_is() {
    // T9b's variant turned round. The slave's own list gives 5795/40 a lower
    // limit than the present channel. The master is in nobody's inventory:
    // one in a fixed-power mode set to 5795/40 would transmit above that
    // limit, and its mode cannot be read. Nor would the figures hold: the
    // downlink is scored as if the master kept its power.
    let mut input = link(
        ch(5755, 40),
        Vec::new(),
        vec![usage("s", End::Slave, &[(5755, 40, -65.0, 70.0)])],
    );
    slave_only(&mut input, clean_now());
    input.candidates = candidates(&[ch(5795, 40)]);
    assert_eq!(evaluate(&input).best, Some(ch(5795, 40)));
    for row in rows(&mut input.link.slave, &[5785, 5805]) {
        row.max_power_dbm = Some(23);
    }
    let lower = evaluate(&input);
    let candidate = scored(&lower, ch(5795, 40));
    assert_eq!(
        candidate.not_a_target,
        vec![
            "radar status unknown: the master cannot be asked",
            "the master cannot be asked: its own list is not known",
            "the master's power mode and its list cannot be read"
        ]
    );
    assert_eq!(candidate.rank, None);
    assert_eq!((lower.best, lower.decision), (None, Decision::Stay));
}

#[test]
fn a_power_limit_that_would_drop_an_unsurveyed_end_is_no_target() {
    // The slave can be asked and was never surveyed: its present figures are
    // 20 dB, quiet and busy. The master lowers its own power where its list
    // says so, and the list gives 5795/40 10 dBm less than the present
    // channel: what reaches the slave there is 10 dB less, and 10 dB is under
    // what a channel must promise. That much is known without a survey.
    let mut input = link(
        ch(5755, 40),
        vec![usage("m", End::Master, &[(5745, 20, -70.0, 60.0)])],
        Vec::new(),
    );
    input.link.slave.present = Some(Present {
        quiet_snr_db: 20.0,
        busy_snr_db: 20.0,
        ..clean_now()
    });
    input.candidates = candidates(&[ch(5795, 40)]);
    assert!(reasons(&input, ch(5795, 40)).is_empty());
    for row in rows(&mut input.link.master, &[5785, 5805]) {
        row.max_power_dbm = Some(20);
    }
    assert_eq!(
        reasons(&input, ch(5795, 40)),
        vec![
            "quiet SNR 10.0 dB at the slave",
            "busy SNR 10.0 dB at the slave"
        ]
    );
    // The quiet figure is held against the quiet one the link lives with: that
    // it lives with 5 dB while its neighbour transmits excuses no other.
    input.link.slave.present.as_mut().unwrap().busy_snr_db = 5.0;
    assert_eq!(
        reasons(&input, ch(5795, 40)),
        vec![
            "quiet SNR 10.0 dB at the slave",
            "busy SNR -5.0 dB at the slave"
        ]
    );
    // 13.996 dB is the 14 a channel must promise, in whole hundredths, and
    // 13.994 is not.
    let present = input.link.slave.present.as_mut().unwrap();
    present.quiet_snr_db = 23.996;
    present.busy_snr_db = 23.994;
    assert_eq!(
        reasons(&input, ch(5795, 40)),
        vec!["busy SNR 14.0 dB at the slave"]
    );
}

#[test]
fn a_neighbour_beside_a_measured_channel_makes_its_figure_what_was_heard() {
    // The master measured 5795/40 clean in the busy hours, and scanned the
    // rest: on 5825/20, touching it, it decoded a neighbour whose leakage
    // reaches the channel. How often that one sends nobody measured, and the
    // figure holds its share: it is as good as what was heard.
    let mut input = t1();
    let mut measured = usage("m", End::Master, &[]);
    measured.rows.truncate(2);
    measured.rows[0].control_mhz = 5785;
    measured.rows[1].control_mhz = 5805;
    let heard = scan(
        "m-scan",
        End::Master,
        &[5745, 5765, 5825],
        -92,
        ch(5755, 40),
        vec![network("4C:5E:0C:11:22:33", 5825, 20, -60)],
    );
    input.link.master.surveys = vec![
        super::fixtures::fresh(measured),
        super::fixtures::fresh(heard),
    ];
    let beside = evaluate(&input);
    let candidate = scored(&beside, ch(5795, 40));
    assert_eq!(candidate.ends.master.busy, 1.0);
    assert_eq!(candidate.evidence.master, Class::Heard);
    assert_eq!(candidate.assumed, vec!["occupancy at the master"]);

    // A neighbour too faint for its leakage to matter lends the channel
    // nothing, and leaves it measured.
    input.link.master.surveys[1].survey.networks[0].signal_dbm = Some(-80);
    let faint = evaluate(&input);
    let candidate = scored(&faint, ch(5795, 40));
    assert_eq!(candidate.ends.master.busy, 0.0);
    assert_eq!(candidate.evidence.master, Class::Measured);
}

#[test]
fn an_operators_radio_at_an_end_nobody_surveyed_still_counts() {
    // T6's mast, its master never surveyed: signal -55, 40 dB quiet and busy
    // on 5745/20. L2's radio stands beside it on 5785/20, -48 dBm in L1's
    // receiver on the same channel. The slave is surveyed and clean. Nobody
    // scanned at the mast, and everybody knows that L2 is there: a channel
    // L2 is on is not "as good as now" because no survey says otherwise.
    let mut input = link(ch(5745, 20), Vec::new(), vec![usage("s", End::Slave, &[])]);
    input.link.master.present = Some(Present {
        quiet_snr_db: 40.0,
        busy_snr_db: 40.0,
        busy: 0.0,
        width_mhz: 20,
    });
    input.link.master.own = vec![OwnRadio {
        name: "MAST/L2".to_string(),
        addresses: Vec::new(),
        channel: ch(5785, 20),
        coupled_dbm: Some(-48.0),
        synchronised: false,
    }];
    let around = [ch(5765, 20), ch(5785, 20), ch(5805, 20), ch(5825, 20)];
    input.candidates = candidates(&around);
    let mast = evaluate(&input);
    // The present figures hold what L2 adds to 5745/20 today.
    assert_eq!(
        mast.current.as_ref().unwrap().ends.master.quiet_snr_db,
        40.0
    );
    for beside in [ch(5765, 20), ch(5805, 20)] {
        let scored = scored(&mast, beside);
        figure(
            scored.ends.master.quiet_snr_db,
            13.034_904_019_943_892,
            13.0,
            1,
        );
        share(scored.q, 0.3, 0.300);
        assert_eq!(
            scored.not_a_target,
            vec![
                "quiet SNR 13.0 dB at the master",
                "busy SNR 13.0 dB at the master"
            ]
        );
        assert_eq!(scored.evidence.master, Class::NoBetterThanNow);
    }
    let on_it = scored(&mast, ch(5785, 20));
    figure(
        on_it.ends.master.quiet_snr_db,
        -6.999_652_344_744_8,
        -7.0,
        1,
    );
    assert_eq!(on_it.q, 0.0);
    // As far from L2 as the link is now: its present figures, and no better.
    let far = scored(&mast, ch(5825, 20));
    assert_eq!(far.ends.master.quiet_snr_db, 40.0);
    assert_eq!(mast.best, Some(ch(5825, 20)));

    // Where the slave must transmit 7 dB less as well, both are lost.
    let mut less_power = input.clone();
    for row in rows(&mut less_power.link.slave, &[5765]) {
        row.max_power_dbm = Some(23);
    }
    let quiet_at_master = |input: &EngineInput, channel| {
        let outcome = evaluate(input);
        scored(&outcome, channel).ends.master.quiet_snr_db
    };
    figure(
        quiet_at_master(&less_power, ch(5765, 20)),
        6.034_904_019_943_892,
        6.0,
        1,
    );
    // On 40 MHz the end collects twice the noise it has now, and L2's beside
    // it, here at -70 dBm: more than either alone would cost it.
    let mut wider = input.clone();
    wider.link.master.own[0].coupled_dbm = Some(-70.0);
    wider.candidates = candidates(&[ch(5755, 40)]);
    figure(
        quiet_at_master(&wider, ch(5755, 40)),
        32.898_271_974_287,
        32.9,
        1,
    );

    // A level nobody measured is the default, and is named where it counts.
    let named = |channel| {
        let mut input = input.clone();
        input.link.master.own[0].coupled_dbm = None;
        let outcome = evaluate(&input);
        scored(&outcome, channel)
            .assumed
            .contains(&"coupling of MAST/L2".to_string())
    };
    assert!(named(ch(5765, 20)));
    assert!(!named(ch(5825, 20)));

    // Without the signal the level can be held against nothing: the channels
    // L2 is beside cannot be scored, and the others still can.
    let mut no_signal = input.clone();
    for signal in [None, Some(f64::NAN), Some(f64::INFINITY)] {
        no_signal.link.master.signal_dbm = signal;
        let unscored = evaluate(&no_signal);
        let named: Vec<Channel> = unscored.not_scored.iter().map(|not| not.channel).collect();
        assert_eq!(named, vec![ch(5765, 20), ch(5785, 20), ch(5805, 20)]);
        assert_eq!(
            unscored.not_scored[0].reason,
            "no signal figure at the master to hold the noise of MAST/L2 on 5765/20 against"
        );
        assert_eq!(unscored.best, Some(ch(5825, 20)));
    }

    // Declared synchronised, L2 is no noise to L1.
    input.link.master.own[0].synchronised = true;
    share(scored(&evaluate(&input), ch(5765, 20)).q, 1.0, 1.000);
}

#[test]
fn radios_that_add_as_much_on_paper_add_no_more_by_a_last_digit() {
    // Three of the operator's radios at a master nobody surveyed, none of
    // their levels measured. The link is on 5755/80, all of which L3 fills,
    // with L4 beside it; on 5695/80 a quarter of L3 and three quarters of L4
    // fall into it, with L2 beside it. That is one radio's whole power and one
    // radio's leakage both times, and as doubles the second sum comes out
    // 7e-21 mW over the first. It is no more: the present figures stand, and
    // no coupling is named for what rests on none.
    let mut input = link(ch(5755, 80), Vec::new(), vec![usage("s", End::Slave, &[])]);
    input.link.master.present = Some(Present {
        width_mhz: 80,
        ..clean_now()
    });
    input.link.master.own = [
        ("MAST/L2", ch(5645, 20)),
        ("MAST/L3", ch(5755, 80)),
        ("MAST/L4", ch(5675, 80)),
    ]
    .map(|(name, channel)| OwnRadio {
        name: name.to_string(),
        addresses: Vec::new(),
        channel,
        coupled_dbm: None,
        synchronised: false,
    })
    .to_vec();
    input.candidates = candidates(&[ch(5695, 80)]);
    let outcome = evaluate(&input);
    let candidate = scored(&outcome, ch(5695, 80));
    assert_eq!(candidate.ends.master.quiet_snr_db, 37.0);
    assert!(
        !candidate
            .assumed
            .iter()
            .any(|what| what.starts_with("coupling")),
        "{:?}",
        candidate.assumed
    );
}

#[test]
fn a_channel_no_radio_can_be_on_is_never_scored_as_one() {
    let none = [
        (0, 0, "0 MHz wide"),
        (8_641, 0, "8641 MHz wide"),
        (40, 50, "5785 MHz is no control channel of 5815-5855 MHz"),
    ];
    for (width, offset, why) in none {
        let channel = Channel::new(5785, width, offset);
        let mut input = t1();
        input.candidates = candidates(&[channel, ch(5795, 40)]);
        let offered = evaluate(&input);
        assert_eq!(offered.not_scored.len(), 1);
        assert_eq!(offered.not_scored[0].channel, channel);
        assert_eq!(
            offered.not_scored[0].reason,
            format!("not a channel: {why}")
        );
        assert_eq!(offered.best, Some(ch(5795, 40)));

        // The link itself, read as on one: every gain would be held against a
        // place it is not at.
        let mut misread = t1();
        misread.link.current = channel;
        let misread = evaluate(&misread);
        assert_eq!((misread.current, misread.decision), (None, Decision::Stay));

        // And a radio on its mast: nobody knows where its noise falls.
        let mut beside = t1();
        beside.link.master.own = vec![OwnRadio {
            name: "MAST/L2".to_string(),
            addresses: Vec::new(),
            channel,
            coupled_dbm: Some(-60.0),
            synchronised: false,
        }];
        let beside = evaluate(&beside);
        assert_eq!(beside.not_scored.len(), 2);
        for not in &beside.not_scored {
            assert_eq!(
                not.reason,
                format!("the channel of MAST/L2 is not one: {why}")
            );
        }
    }
}

#[test]
fn a_width_the_band_cannot_carry_is_said_before_what_nobody_knows_of_it() {
    // 160 MHz, in a band whose table stops at 80, over spectrum the slave
    // never surveyed.
    let mut input = t1();
    let wide = Channel::new(5825, 160, 70);
    input.candidates = candidates(&[wide]);
    let outcome = evaluate(&input);
    assert_eq!(outcome.not_scored.len(), 1);
    assert_eq!(
        outcome.not_scored[0].reason,
        "the radio's band has no rate table for 160 MHz"
    );
    // A table that names the width and gives it no subcarrier has none either.
    let mut empty = input.clone();
    empty.link.rates.nsd.insert(160, 0);
    assert_eq!(evaluate(&empty), outcome);
    // The same of the channel in use: there is no baseline, and nothing to
    // compare the others with.
    input.link.need = NeedInput {
        committed_down_bps: Some(20e6),
        committed_up_bps: Some(20e6),
        ..NeedInput::default()
    };
    input.link.current = wide;
    input.candidates = candidates(&[ch(5795, 40)]);
    let no_baseline = evaluate(&input);
    assert_eq!(no_baseline.current, None);
    assert_eq!(
        no_baseline.why,
        "the current channel cannot be scored: the radio's band has no rate table for 160 MHz"
    );
    assert_eq!(scored(&no_baseline, ch(5795, 40)).gain, None);
    assert_eq!(no_baseline.decision, Decision::Stay);
    assert!(
        !no_baseline.trial,
        "nothing is proposed, so nothing on trial"
    );
}

#[test]
fn a_neighbour_nobody_surveyed_is_harmed_all_the_same() {
    // T6 with L2 never surveyed: its present figures are clean at both ends,
    // signal -55. L1 beside it takes 0.700 of its share as in T6, and the
    // evaluation says that L2's end has no survey.
    let l2 = |need: NeedInput| {
        let mut l2 = link(ch(5785, 20), Vec::new(), Vec::new()).link;
        l2.id = "link-2".to_string();
        l2.need = need;
        for end in [&mut l2.master, &mut l2.slave] {
            end.present = Some(Present {
                quiet_snr_db: 40.0,
                busy_snr_db: 40.0,
                busy: 0.0,
                width_mhz: 20,
            });
        }
        l2
    };
    let mut input = link(
        ch(5745, 20),
        vec![usage("m", End::Master, &[(5745, 20, -73.0, 70.0)])],
        vec![usage("s", End::Slave, &[])],
    );
    input.candidates = candidates(&[ch(5765, 20), ch(5825, 20), ch(5725, 20)]);
    input.others = vec![OtherLink {
        link: l2(needing_it_all()),
        couplings: vec![Coupling {
            end: End::Master,
            name: "MAST/L1".to_string(),
            addresses: Vec::new(),
            coupled_dbm: Some(-48.0),
            synchronised: false,
        }],
    }];
    let no_survey = "the harm to link link-2 at its master, which has no survey".to_string();
    let outcome = evaluate(&input);
    let beside = scored(&outcome, ch(5765, 20));
    share(beside.harm, 0.7, 0.700);
    share(beside.a, 0.3, 0.300);
    assert_eq!(beside.assumed, vec![no_survey.clone()]);
    // As far from L2 as L1 is now it takes nothing, and says what that rests
    // on; out of its reach there is nothing to rest it on.
    let as_now = scored(&outcome, ch(5825, 20));
    assert_eq!(as_now.harm, 0.0);
    assert_eq!(as_now.assumed, vec![no_survey]);
    let names_l2 = |outcome: &Outcome, channel| {
        let assumed = &scored(outcome, channel).assumed;
        assumed.iter().any(|what| what.contains("link-2"))
    };
    assert_eq!(scored(&outcome, ch(5725, 20)).harm, 0.0);
    assert!(!names_l2(&outcome, ch(5725, 20)));
    // Staying harms nobody, whatever nobody knows of the neighbour.
    assert!(outcome.current.as_ref().unwrap().assumed.is_empty());

    // A neighbour whose figures cannot be computed is named where this link
    // would reach it, and nowhere else.
    input.others[0].link.master.present = None;
    let unknown = evaluate(&input);
    assert_eq!(
        scored(&unknown, ch(5765, 20)).assumed,
        vec![
            "the harm to link link-2: the master has no survey, and its present figures were not \
             read"
        ]
    );
    assert!(!names_l2(&unknown, ch(5725, 20)));

    // Nor can those of one that has no rate anywhere, for reasons of its own.
    input.others[0].link = l2(needing_it_all());
    input.others[0].link.nss = 0;
    let no_stream = evaluate(&input);
    input.others[0].link = l2(needing_it_all());
    input.others[0].link.rates.bits.pop();
    let no_table = evaluate(&input);
    for (outcome, why) in [
        (no_stream, "the link reports no spatial stream"),
        (
            no_table,
            "the rate table holds 10 signal-to-noise requirements and 9 bit counts",
        ),
    ] {
        assert_eq!(
            scored(&outcome, ch(5765, 20)).assumed,
            vec![format!("the harm to link link-2: {why}")]
        );
    }

    // A table whose modulations carry nothing makes a need of nothing for a
    // neighbour whose need is not known: divided by it, its share would be no
    // number at all, and the harm to it would read as none.
    input.others[0].link = l2(NeedInput::default());
    input.others[0].link.rates.bits = vec![0.0; 10];
    assert_eq!(
        scored(&evaluate(&input), ch(5765, 20)).assumed,
        vec![
            "the harm to link link-2: its need is not known and its table has no rate at its width"
        ]
    );
}

#[test]
fn an_operators_radio_wider_than_the_channel_adds_the_share_of_it_that_falls_there() {
    // A radio on 5785/40, -80 dBm in the master's receiver, is on 5765 to
    // 5805, and 5765/20 is 5755 to 5775: a quarter of it falls there, and so
    // a quarter of its power.
    let mut input = link(
        ch(5745, 20),
        vec![usage("m", End::Master, &[])],
        vec![usage("s", End::Slave, &[])],
    );
    input.candidates = candidates(&[ch(5765, 20)]);
    input.link.master.own = vec![OwnRadio {
        name: "MAST/L2".to_string(),
        addresses: Vec::new(),
        channel: ch(5785, 40),
        coupled_dbm: Some(-80.0),
        synchronised: false,
    }];
    let outcome = evaluate(&input);
    figure(
        scored(&outcome, ch(5765, 20)).ends.master.quiet_snr_db,
        30.501_004_246_919_09,
        30.5,
        1,
    );
}

#[test]
fn a_level_under_the_floor_makes_no_busy_channel_quieter_than_a_quiet_one() {
    // A usage survey that printed a strongest level under its own noise
    // floor: while the neighbour transmits the floor is still there.
    let mut survey = usage("m", End::Master, &[(5745, 20, -95.0, 50.0)]);
    survey.rows.last_mut().unwrap().noise_floor_dbm = Some(-85.0);
    let input = link(
        ch(5745, 20),
        vec![survey],
        vec![usage("s", End::Slave, &[])],
    );
    let outcome = evaluate(&input);
    let master = outcome.current.as_ref().unwrap().ends.master;
    figure(master.quiet_snr_db, 30.0, 30.0, 1);
    assert!(
        master.busy_snr_db <= master.quiet_snr_db,
        "{} busy, {} quiet",
        master.busy_snr_db,
        master.quiet_snr_db
    );
}

#[test]
fn a_neighbour_nobody_surveyed_holds_this_link_as_it_is_in_its_present_figures() {
    // L2, never surveyed, 40 dB at its master, which L1 reaches at -40 dBm
    // on the same channel. L1 is on 5745/20 today, and what it adds to L2
    // from there is in the 40 dB already: beside L2 it adds the difference,
    // and L2 falls from its whole need to 0.075 of it.
    let mut l2 = link(ch(5785, 20), Vec::new(), Vec::new()).link;
    l2.id = "link-2".to_string();
    for end in [&mut l2.master, &mut l2.slave] {
        end.present = Some(Present {
            quiet_snr_db: 40.0,
            busy_snr_db: 40.0,
            busy: 0.0,
            width_mhz: 20,
        });
    }
    let mut input = link(
        ch(5745, 20),
        vec![usage("m", End::Master, &[])],
        vec![usage("s", End::Slave, &[])],
    );
    input.candidates = candidates(&[ch(5765, 20)]);
    input.others = vec![OtherLink {
        link: l2,
        couplings: vec![Coupling {
            end: End::Master,
            name: "MAST/L1".to_string(),
            addresses: Vec::new(),
            coupled_dbm: Some(-40.0),
            synchronised: false,
        }],
    }];
    let outcome = evaluate(&input);
    share(scored(&outcome, ch(5765, 20)).harm, 0.925, 0.925);
}

#[test]
fn an_end_nobody_surveyed_is_blind_though_it_can_be_asked() {
    // T1's link with the survey of one end missing and both radios managed:
    // the gain is doubled and the evidence is one end's, whichever it is.
    for blind in [End::Master, End::Slave] {
        let mut input = link(
            ch(5755, 40),
            vec![usage("m", End::Master, &[(5745, 20, -70.0, 60.0)])],
            vec![usage("s", End::Slave, &[(5745, 20, -70.0, 60.0)])],
        );
        input.candidates = candidates(&[ch(5795, 40)]);
        let end = match blind {
            End::Master => &mut input.link.master,
            End::Slave => &mut input.link.slave,
        };
        end.surveys.clear();
        end.present = Some(clean_now());
        let outcome = evaluate(&input);
        assert!(outcome.one_sided, "{blind:?}");
        let there = scored(&outcome, ch(5795, 40));
        assert!(!there.slave_unseen && !there.master_unseen);
        figure(there.required, 0.2, 0.20, 2);
        assert_eq!(outcome.decision, Decision::Proposal);
        assert!(outcome.trial);
        let name = match blind {
            End::Master => "master",
            End::Slave => "slave",
        };
        let row_3 = format!("row 3 (both ends seen): no survey at the {name}");
        assert!(outcome.held_by.contains(&row_3), "{:?}", outcome.held_by);
    }
}

#[test]
fn a_radar_status_nobody_read_is_unknown_and_never_called_radar() {
    // The slave's list marks 5795/40 clear and the master cannot be asked;
    // then neither can. Priced as radar, and not said to be.
    let mut input = link(ch(5755, 40), Vec::new(), vec![usage("s", End::Slave, &[])]);
    input.candidates = candidates(&[ch(5795, 40), ch(5510, 40)]);
    slave_only(&mut input, clean_now());
    let slave_only = evaluate(&input);
    assert_eq!(scored(&slave_only, ch(5795, 40)).radar, Radar::Unknown);
    assert_eq!(scored(&slave_only, ch(5510, 40)).radar, Radar::Radar);
    input.link.slave.radio = None;
    let neither = evaluate(&input);
    for channel in [ch(5795, 40), ch(5510, 40)] {
        let status = scored(&neither, channel);
        assert_eq!((status.radar, status.k_dfs), (Radar::Unknown, 0.95));
    }
}

#[test]
fn channels_that_share_a_centre_are_each_scored() {
    // One width laid out two ways, and two widths on one control channel:
    // none of them stands for another.
    let mut input = t1();
    let given = [
        Channel::new(5785, 40, 10),
        Channel::new(5805, 40, -10),
        Channel::new(5785, 20, 0),
        Channel::new(5785, 40, 0),
    ];
    input.candidates = candidates(&given);
    let outcome = evaluate(&input);
    assert_eq!(outcome.candidates.len(), 4);
    for channel in given {
        scored(&outcome, channel);
    }
    assert_eq!(
        scored(&outcome, Channel::new(5805, 40, -10)).not_a_target,
        vec!["another layout than the link's: its control channel sits elsewhere"]
    );
}

#[test]
fn harm_is_said_to_rest_on_no_survey_only_of_the_end_that_has_none() {
    // L2 was surveyed at one end, and L1 is heard at one end: what the harm to
    // it rests on is whether that is the same end.
    for surveyed in [End::Master, End::Slave] {
        for heard_at in [End::Master, End::Slave] {
            let mut l2 = link(
                ch(5785, 20),
                vec![usage("l2-m", End::Master, &[])],
                vec![usage("l2-s", End::Slave, &[])],
            )
            .link;
            l2.id = "link-2".to_string();
            l2.need = needing_it_all();
            let unseen = match surveyed {
                End::Master => &mut l2.slave,
                End::Slave => &mut l2.master,
            };
            unseen.surveys.clear();
            unseen.present = Some(Present {
                width_mhz: 20,
                ..clean_now()
            });
            let mut input = link(
                ch(5745, 20),
                vec![usage("m", End::Master, &[])],
                vec![usage("s", End::Slave, &[])],
            );
            input.candidates = candidates(&[ch(5765, 20)]);
            input.others = vec![OtherLink {
                link: l2,
                couplings: vec![Coupling {
                    end: heard_at,
                    name: "MAST/L1".to_string(),
                    addresses: Vec::new(),
                    coupled_dbm: Some(-48.0),
                    synchronised: false,
                }],
            }];
            let name = match heard_at {
                End::Master => "master",
                End::Slave => "slave",
            };
            let rests_on = if surveyed == heard_at {
                Vec::new()
            } else {
                vec![format!(
                    "the harm to link link-2 at its {name}, which has no survey"
                )]
            };
            let outcome = evaluate(&input);
            let beside = scored(&outcome, ch(5765, 20));
            assert!(beside.harm > 0.0);
            assert_eq!(beside.assumed, rests_on, "{surveyed:?} {heard_at:?}");
        }
    }
}

#[test]
fn a_setting_that_is_no_figure_is_named() {
    let settings: [(&str, fn(&mut crate::Policy)); 11] = [
        ("headroom", |p| p.headroom = f64::NAN),
        ("mac_efficiency", |p| p.mac_efficiency = f64::NAN),
        ("fade_margin_db", |p| p.fade_margin_db = f64::NAN),
        ("own_coupled_dbm", |p| p.own_coupled_dbm = f64::NAN),
        ("min_gain", |p| p.min_gain = f64::NAN),
        ("min_ratio", |p| p.min_ratio = f64::NAN),
        ("sufficient", |p| p.sufficient = f64::NAN),
        ("explained_within", |p| p.explained_within = f64::NAN),
        ("quiet_bin_dbm", |p| p.bins.quiet_bin_dbm = f64::NAN),
        ("assumed_busy", |p| p.bins.assumed_busy = f64::NAN),
        ("assumed_level_db", |p| p.bins.assumed_level_db = f64::NAN),
    ];
    for (name, spoil) in settings {
        let mut input = t1();
        spoil(&mut input.policy);
        let outcome = evaluate(&input);
        assert_eq!(outcome.current, None);
        assert_eq!(
            outcome.why,
            format!("the setting {name} is not a finite figure")
        );
    }
}

#[test]
fn a_survey_that_failed_says_nothing_beside_one_that_did_not() {
    // A scan that broke off after it had decoded a network on 5795/40: what it
    // walked is not known, and neither is whom it heard.
    let mut input = t1();
    let without = evaluate(&input);
    assert_eq!(without.best, Some(ch(5795, 40)));
    let strangers = vec![network("4C:5E:0C:11:22:33", 5795, 40, -50)];
    let mut broken = scan("broken", End::Slave, &[], -92, ch(5755, 40), strangers);
    broken.covered.known = false;
    broken.ok = false;
    broken.error = Some("the session ended".to_string());
    input.link.slave.surveys.push(fresh(broken));
    assert_eq!(evaluate(&input), without);
    // Nor does it ask whether that network was the link's own peer.
    input.link.slave.peer.clear();
    assert_eq!(evaluate(&input), without);
}
