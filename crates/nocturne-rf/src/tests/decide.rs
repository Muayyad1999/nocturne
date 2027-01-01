//! When to move: the baseline, the rows a proposal is held by, and the
//! order of the ranking.

use super::fixtures::{
    AT, DAY, HOUR, achieving, candidates, ch, clean_now, facts, figure, fresh, link, list,
    master_only, mbps, needing, needing_it_all, network, radio, scan, scored, share, slave_only,
    usage,
};
use crate::{
    Candidate, Channel, Class, Coupling, Decision, End, EndInput, EngineInput, EvidenceSurvey,
    FindingKind, LinkInput, NeedInput, OtherLink, Outcome, OwnRadio, Present, ScanList, Survey,
    Verdict, evaluate,
};

/// T1's link: a neighbour busy 60 % of the time on the master's channel,
/// 5795/40 clean at both ends.
fn t1() -> EngineInput {
    let mut input = link(
        ch(5755, 40),
        vec![usage("m", End::Master, &[(5745, 20, -70.0, 60.0)])],
        vec![usage("s", End::Slave, &[])],
    );
    input.candidates = candidates(&[ch(5795, 40)]);
    input
}

fn held_by_row(held_by: &[String], row: u8) -> bool {
    held_by
        .iter()
        .any(|held| held.starts_with(&format!("row {row} ")))
}

#[test]
fn a_link_that_has_what_it_needs_stays() {
    // N3: a 20 MHz link that needs 140 each way. The master decodes an idle
    // neighbour on its own channel and a fainter one on the candidate. A
    // networks survey reports whole dBm, so the example's half decibel sits
    // in the signal: -54.5 dBm, networks at -75 and -83 (busy SNR 20.5 on the
    // current channel, as the example has it, and 28.5 on the candidate).
    let walked = [5745, 5765, 5785, 5805, 5825];
    let master = scan(
        "m",
        End::Master,
        &walked,
        -95,
        ch(5745, 20),
        vec![
            network("4C:5E:0C:11:22:33", 5745, 20, -75),
            network("4C:5E:0C:44:55:66", 5825, 20, -83),
        ],
    );
    let slave = scan("s", End::Slave, &walked, -95, ch(5745, 20), Vec::new());
    let mut input = link(ch(5745, 20), vec![master], vec![slave]);
    input.link.master.signal_dbm = Some(-54.5);
    input.link.slave.signal_dbm = Some(-54.5);
    input.link.need = NeedInput {
        committed_down_bps: Some(140e6 * 0.5 * 0.7),
        committed_up_bps: Some(140e6 * 0.5 * 0.7),
        downlink_share: Some(0.5),
        ..NeedInput::default()
    };
    input.candidates = candidates(&[ch(5825, 20)]);

    // From the surveys alone a rule that reads only them calls this a move.
    let surveys_alone = evaluate(&input);
    let current = scored(&surveys_alone, ch(5745, 20));
    figure(
        current.ends.master.busy_snr_db,
        20.499_744_101_835_09,
        20.5,
        1,
    );
    mbps(current.up_bps, 104.0, 104.0);
    share(current.q, 0.742_857_142_857_142_9, 0.743);
    let candidate = scored(&surveys_alone, ch(5825, 20));
    figure(
        candidate.ends.master.busy_snr_db,
        28.498_385_644_245_28,
        28.5,
        1,
    );
    mbps(candidate.up_bps, 156.0, 156.0);
    share(candidate.q, 1.0, 1.000);
    share(surveys_alone.gain.unwrap(), 0.257_142_857_142_857_1, 0.257);
    figure(
        candidate.a / surveys_alone.base.unwrap(),
        1.346_153_846_153_846_2,
        1.35,
        2,
    );
    assert_eq!(surveys_alone.decision, Decision::Proposal);

    // The link achieves 1.000 in its busy hours: the baseline is what it
    // does, there is nothing to gain, and row 1 keeps it with no proposal.
    input.achieved = achieving(1.0, 140e6);
    let n3 = evaluate(&input);
    share(n3.base.unwrap(), 1.0, 1.000);
    share(n3.gain.unwrap(), 0.0, 0.000);
    assert_eq!(n3.decision, Decision::Stay);
    assert_eq!(
        n3.why,
        "the link has what it needs: it achieves 1.000 of its need in its busy hours"
    );
    assert!(n3.held_by.is_empty());
    assert!(
        n3.findings
            .iter()
            .any(|finding| finding.kind == FindingKind::SurveysOverstate)
    );

    // T1b: T1's link achieving 0.97 stays.
    let mut t1b = t1();
    t1b.achieved = achieving(0.97, 360e6);
    let sufficient = evaluate(&t1b);
    assert_eq!(sufficient.decision, Decision::Stay);
    assert!(sufficient.why.starts_with("the link has what it needs"));

    // Row 1 holds by itself: under a policy that would move for any gain at
    // all, a link that has what it needs still stays, and one just short of
    // it does not.
    t1b.policy.min_gain = 0.01;
    t1b.policy.min_ratio = 1.0;
    let any_gain = evaluate(&t1b);
    assert!(any_gain.gain.unwrap() > t1b.policy.min_gain);
    assert_eq!(any_gain.decision, Decision::Stay);
    assert!(any_gain.why.starts_with("the link has what it needs"));
    t1b.achieved = achieving(0.94, 360e6);
    assert_eq!(evaluate(&t1b).decision, Decision::Proposal);
}

#[test]
fn a_prediction_far_from_what_the_link_achieves_moves_nothing_either_way() {
    let achieving_t1 = |share: Option<f64>| {
        let mut input = t1();
        if let Some(share) = share {
            input.achieved = achieving(share, 360e6);
        }
        evaluate(&input)
    };

    // T1c: the surveys predict 0.580 and the link achieves 0.80. The gain of
    // 0.200 qualifies, and the proposal is held: the surveys count something
    // that does not hurt this link.
    let t1c = achieving_t1(Some(0.80));
    share(t1c.base.unwrap(), 0.8, 0.800);
    share(t1c.gain.unwrap(), 0.2, 0.200);
    assert_eq!(t1c.decision, Decision::Proposal);
    assert!(held_by_row(&t1c.held_by, 4), "{:?}", t1c.held_by);
    assert!(t1c.held_by.iter().any(|held| held.contains("0.220 worse")));
    // Held, and no trial: nothing it rests on was assumed, and both ends of
    // both channels were measured.
    assert!(!t1c.trial);
    assert!(
        t1c.findings
            .iter()
            .any(|finding| finding.kind == FindingKind::SurveysOverstate)
    );

    // The other way: the surveys predict 0.580 where the link achieves 0.40.
    // The cause is something they did not see, or is not the channel: held.
    let under = achieving_t1(Some(0.40));
    share(under.base.unwrap(), 0.58, 0.580);
    assert_eq!(under.decision, Decision::Proposal);
    assert!(held_by_row(&under.held_by, 4), "{:?}", under.held_by);
    assert!(
        under
            .held_by
            .iter()
            .any(|held| held.contains("0.180 better"))
    );

    // Not known is not explained.
    let unknown = achieving_t1(None);
    assert!(held_by_row(&unknown.held_by, 4), "{:?}", unknown.held_by);

    // 0.150 apart is within 0.15, though 0.73 less 0.58 comes out a hair over
    // it in floating point; 0.151 is not.
    let at_the_bound = achieving_t1(Some(0.73));
    assert!(at_the_bound.achieved.unwrap() - at_the_bound.current.as_ref().unwrap().a > 0.15);
    assert!(
        !held_by_row(&at_the_bound.held_by, 4),
        "{:?}",
        at_the_bound.held_by
    );
    assert!(at_the_bound.findings.is_empty());
    assert!(held_by_row(&achieving_t1(Some(0.731)).held_by, 4));

    // Within 0.15 it is explained, and row 4 is not among what holds it.
    let explained = achieving_t1(Some(0.58));
    assert!(
        !held_by_row(&explained.held_by, 4),
        "{:?}",
        explained.held_by
    );
}

#[test]
fn a_radar_channels_price_is_not_what_the_surveys_predict_of_it() {
    // 5510/40 is a radar channel with five detections: what it carries is
    // priced at 0.70 of what it is. Its link leaves it for 5755/40.
    let achieving_on_radar = |share: f64, busy_pct: f64| {
        let mut input = link(
            ch(5510, 40),
            vec![usage("m", End::Master, &[(5500, 20, -70.0, busy_pct)])],
            vec![usage("s", End::Slave, &[])],
        );
        input.candidates = candidates(&[ch(5755, 40)]);
        input.candidates.push(Candidate {
            channel: ch(5510, 40),
            detections: 5,
        });
        input.achieved = achieving(share, 360e6);
        let outcome = evaluate(&input);
        assert_eq!(outcome.decision, Decision::Proposal);
        outcome
    };
    let row_4 = |outcome: &Outcome| -> Vec<String> {
        let held = outcome.held_by.iter();
        held.filter(|held| held.starts_with("row 4 "))
            .cloned()
            .collect()
    };

    // The surveys are clean and predict 1.000. The link does 0.90 there: that
    // is explained, and nothing in the surveys is wrong.
    let explained = achieving_on_radar(0.90, 0.0);
    let current = scored(&explained, ch(5510, 40));
    share(current.q, 1.0, 1.000);
    share(current.a, 0.7, 0.700);
    share(explained.base.unwrap(), 0.7, 0.700);
    assert_eq!(row_4(&explained), Vec::<String>::new());
    assert!(explained.findings.is_empty(), "{:?}", explained.findings);

    // It does 0.60, which its price would hide: something the surveys did not
    // see takes the rest, and a move might not cure it.
    let unexplained = achieving_on_radar(0.60, 0.0);
    assert_eq!(
        row_4(&unexplained),
        vec![
            "row 4 (explained): the surveys predict 5510/40 0.400 better than the link achieves on \
             it (1.000 against 0.600): the cause is something they did not see, or is not the channel"
        ]
    );
    assert!(
        unexplained.findings.is_empty(),
        "{:?}",
        unexplained.findings
    );

    // T1c's neighbour there: the surveys predict 0.580 where it does 0.80.
    let overstated = achieving_on_radar(0.80, 60.0);
    assert_eq!(
        row_4(&overstated),
        vec![
            "row 4 (explained): the surveys predict 5510/40 0.220 worse than the link achieves on it \
             (0.580 against 0.800): they count something that does not hurt it"
        ]
    );
    let [finding] = overstated.findings.as_slice() else {
        panic!("{:?}", overstated.findings);
    };
    assert_eq!(finding.kind, FindingKind::SurveysOverstate);
    assert_eq!(
        finding.text,
        "the surveys predict 5510/40 0.220 worse than the link achieves on it (0.580 against \
         0.800): they count something that is not hurting this link"
    );
}

/// T1's link with two channels to go to, 5795/40 and 5815/40, as clean as each
/// other, and a slave that looks on `looks` alone.
fn t1_looking_on(looks: &[u32]) -> EngineInput {
    let mut input = t1();
    input.candidates = candidates(&[ch(5795, 40), ch(5815, 40)]);
    facts(&mut input.link.slave).scan = Some(ScanList {
        plain_mhz: looks.to_vec(),
        effective_mhz: None,
    });
    input
}

fn said(outcome: &Outcome) -> Vec<(FindingKind, &str)> {
    let findings = outcome.findings.iter();
    findings.map(|f| (f.kind, f.text.as_str())).collect()
}

#[test]
fn a_slave_is_prepared_for_more_than_what_is_offered_gives_and_for_nothing_less() {
    let first = (
        FindingKind::SlaveCannotFollow,
        "5795/40 would gain 0.420, and the slave does not look on 5785: prepare the slave first",
    );

    // It looks where 5815/40 has its control channel. 5795/40 is as good and no
    // better: nobody is sent to the slave's list for it.
    let offered = evaluate(&t1_looking_on(&[5745, 5805]));
    assert_eq!(offered.best, Some(ch(5815, 40)));
    assert_eq!(
        scored(&offered, ch(5795, 40)).not_a_target,
        vec!["the slave does not look on 5785: prepare it first"]
    );
    assert_eq!(said(&offered), vec![]);

    // 5815/40 busy for a tenth of the time: it is offered still, and what
    // preparing the slave would add is said beside it.
    let mut busier = t1_looking_on(&[5745, 5805]);
    busier.link.master.surveys = vec![fresh(usage(
        "m",
        End::Master,
        &[(5745, 20, -70.0, 60.0), (5825, 20, -70.0, 10.0)],
    ))];
    let busier = evaluate(&busier);
    assert_eq!(busier.best, Some(ch(5815, 40)));
    share(busier.gain.unwrap(), 0.35, 0.350);
    assert_eq!(said(&busier), vec![first]);

    // It looks on neither: one of the two is named.
    let neither = evaluate(&t1_looking_on(&[5745]));
    assert_eq!(neither.decision, Decision::Stay);
    assert_eq!(said(&neither), vec![first]);

    // A channel that something else keeps from being offered hides no cure:
    // not the first of the two, excluded by the operator,
    let mut excluded = t1_looking_on(&[5745]);
    excluded.exclude_mhz = vec![(5780, 5785)];
    assert_eq!(
        said(&evaluate(&excluded)),
        vec![(
            FindingKind::SlaveCannotFollow,
            "5815/40 would gain 0.420, and the slave does not look on 5805: prepare the slave first"
        )]
    );

    // nor a radar channel that scores higher and can never be had.
    let mut beside_radar = t1_looking_on(&[5745]);
    beside_radar.link.master.surveys = vec![fresh(usage(
        "m",
        End::Master,
        &[(5745, 20, -70.0, 60.0), (5795, 40, -70.0, 10.0)],
    ))];
    beside_radar.candidates = candidates(&[ch(5510, 40), ch(5795, 40)]);
    assert_eq!(
        said(&evaluate(&beside_radar)),
        vec![
            (
                FindingKind::BestIsRadar,
                "5510/40 scores 0.950 and would gain 0.370, over the 0.20 a radar channel would have \
                 to clear: it is a radar channel, shown with what it would cost and never offered"
            ),
            (
                FindingKind::SlaveCannotFollow,
                "5795/40 would gain 0.350, and the slave does not look on 5785: prepare the slave first"
            )
        ]
    );
}

#[test]
fn a_channel_never_moved_to_is_the_best_only_where_nothing_scores_more() {
    // 5795/40 scores 1.000 and the operator excluded it. The radar channel
    // 5510/40 would gain enough too, and is not the best: nothing is said.
    let mut input = t1();
    input.candidates = candidates(&[ch(5510, 40), ch(5795, 40)]);
    input.exclude_mhz = vec![(5780, 5785)];
    let outscored = evaluate(&input);
    assert_eq!(outscored.decision, Decision::Stay);
    share(scored(&outscored, ch(5510, 40)).gain.unwrap(), 0.37, 0.370);
    assert_eq!(said(&outscored), vec![]);

    // Busy for 7.1 % of the time the excluded one scores 0.9503 and the radar
    // channel 0.95: as good as the best is the best, and the one there is
    // nothing to say of hides it no more.
    let mut busy_for = |percent: f64| {
        input.link.master.surveys = vec![fresh(usage(
            "m",
            End::Master,
            &[(5745, 20, -70.0, 60.0), (5795, 40, -70.0, percent)],
        ))];
        evaluate(&input)
    };
    let radar = vec![(
        FindingKind::BestIsRadar,
        "5510/40 scores 0.950 and would gain 0.370, over the 0.20 a radar channel would have to \
         clear: it is a radar channel, shown with what it would cost and never offered",
    )];
    let tied = busy_for(7.1);
    share(scored(&tied, ch(5795, 40)).a, 0.9503, 0.950);
    assert_eq!(said(&tied), radar);
    // To the millionth: 0.951000 is within 0.001 of it, 0.951001 is not.
    let last_tie = busy_for(7.0);
    share(scored(&last_tie, ch(5795, 40)).a, 0.951, 0.951);
    assert_eq!(said(&last_tie), radar);
    let first_apart = busy_for(6.9998);
    share(scored(&first_apart, ch(5795, 40)).a, 0.951_001_4, 0.951);
    assert_eq!(said(&first_apart), vec![]);
}

#[test]
fn a_link_that_stays_whatever_a_channel_scores_prepares_its_slave_for_nothing() {
    // On a radar channel with five detections any clean channel would gain
    // 0.300, and the slave does not look on the one there is.
    let mut input = link(
        ch(5510, 40),
        vec![usage("m", End::Master, &[])],
        vec![usage("s", End::Slave, &[])],
    );
    input.candidates = candidates(&[ch(5755, 40)]);
    input.candidates.push(Candidate {
        channel: ch(5510, 40),
        detections: 5,
    });
    facts(&mut input.link.slave).scan = Some(ScanList {
        plain_mhz: vec![5500],
        effective_mhz: None,
    });
    let kinds = |input: &EngineInput| -> Vec<FindingKind> {
        let outcome = evaluate(input);
        assert_eq!(outcome.decision, Decision::Stay);
        outcome
            .findings
            .iter()
            .map(|finding| finding.kind)
            .collect()
    };
    input.achieved = achieving(0.90, 360e6);
    assert_eq!(kinds(&input), vec![FindingKind::SlaveCannotFollow]);

    // It has what it needs where it is: row 1 would keep it there with the
    // slave prepared too.
    input.achieved = achieving(0.95, 360e6);
    assert_eq!(kinds(&input), vec![]);

    // Its worse direction is received at a slave nobody surveyed: no channel
    // can be shown to serve it better, prepared or not.
    input.achieved = Vec::new();
    input.link.slave.surveys.clear();
    input.link.slave.present = Some(Present {
        quiet_snr_db: 37.0,
        busy_snr_db: 11.0,
        busy: 0.5,
        width_mhz: 40,
    });
    input.policy.min_gain = 0.05;
    let unseen = evaluate(&input);
    let there = scored(&unseen, ch(5755, 40));
    assert!(there.gain.unwrap() > there.required, "{there:?}");
    assert_eq!(kinds(&input), vec![FindingKind::BlindBottleneck]);
}

#[test]
fn ties_keep_the_current_channel() {
    // The link is on 5795/40, whose master hears a neighbour 0.1 % of the
    // time: it scores 0.9993, 0.0007 under the clean 5755/40 below it. Within
    // 0.001 they are equal, and the link keeps its channel, although the
    // other is the higher-scoring and the lower frequency.
    let on_5795 = |busy_pct: f64| {
        let mut input = link(
            ch(5795, 40),
            vec![usage("m", End::Master, &[(5795, 40, -70.0, busy_pct)])],
            vec![usage("s", End::Slave, &[])],
        );
        input.candidates = candidates(&[ch(5755, 40)]);
        input
    };
    let tie = evaluate(&on_5795(0.1));
    let current = tie.current.as_ref().unwrap();
    let clean = scored(&tie, ch(5755, 40));
    assert!(clean.a > current.a && clean.a - current.a < 0.001);
    assert_eq!(current.rank, Some(1));
    assert_eq!(clean.rank, Some(2));
    assert_eq!(tie.best, Some(ch(5755, 40)));
    assert_eq!(tie.decision, Decision::Stay);
    // 0.002 apart is not a tie.
    let apart = evaluate(&on_5795(0.3));
    assert_eq!(scored(&apart, ch(5755, 40)).rank, Some(1));
    assert_eq!(apart.current.as_ref().unwrap().rank, Some(2));

    // Between two candidates that tie, the one on which the link's own
    // history shows it achieved its need goes first; with no history, the
    // lower frequency.
    let mut two = on_5795(0.0);
    two.candidates = candidates(&[ch(5815, 40), ch(5755, 40)]);
    let by_frequency = evaluate(&two);
    let order: Vec<_> = by_frequency.candidates.iter().map(|c| c.channel).collect();
    assert_eq!(order, vec![ch(5755, 40), ch(5815, 40)]);
    // Both were measured, and are equal: that is a rank, not a scan that
    // cannot tell.
    assert_eq!(scored(&by_frequency, ch(5755, 40)).a, 1.0);
    assert_eq!(scored(&by_frequency, ch(5815, 40)).a, 1.0);
    for candidate in &by_frequency.candidates {
        assert!(candidate.scan_cannot_tell.is_empty(), "{candidate:?}");
    }
    // The link has been elsewhere too.
    two.achieved_need_on = vec![ch(5180, 40), ch(5815, 40), ch(5660, 40)];
    let by_history = evaluate(&two);
    let order: Vec<_> = by_history.candidates.iter().map(|c| c.channel).collect();
    assert_eq!(order, vec![ch(5815, 40), ch(5755, 40)]);
    // What it once did at 80 MHz, over the same spectrum and more, says nothing
    // of this channel.
    two.achieved_need_on = vec![ch(5835, 80)];
    let by_another = evaluate(&two);
    let order: Vec<_> = by_another.candidates.iter().map(|c| c.channel).collect();
    assert_eq!(order, vec![ch(5755, 40), ch(5815, 40)]);
}

#[test]
fn ties_among_undecoded_channels_do_not_all_go_to_the_lowest_frequency() {
    // Two links in one town, each scanning its own neighbourhood. Nothing is
    // decoded on 5795/40 or on 5815/40 at either end of either link: with a
    // networks survey both score the same, and neither scan can tell them
    // apart. Each link goes the way away from what it did hear.
    let hearing = |strangers: &[(u32, i32)]| {
        let walked = [5745, 5765, 5785, 5805, 5825];
        let networks = strangers.iter().map(|&(centre, signal)| {
            let address = format!("4C:5E:0C:11:22:{:02X}", centre % 256);
            network(&address, centre, 20, signal)
        });
        let master = scan(
            "m",
            End::Master,
            &walked,
            -92,
            ch(5755, 40),
            networks.collect(),
        );
        let slave = scan("s", End::Slave, &walked, -92, ch(5755, 40), Vec::new());
        let mut input = link(ch(5755, 40), vec![master], vec![slave]);
        input.candidates = candidates(&[ch(5795, 40), ch(5815, 40)]);
        input
    };
    let town = |stranger_centre: u32| evaluate(&hearing(&[(stranger_centre, -80)]));

    // A stranger on the link's own channel, at 5765: 5815/40 lies 20 MHz from
    // it, 5795/40 touches it.
    let near_the_bottom = town(5765);
    let upper = scored(&near_the_bottom, ch(5815, 40));
    let lower = scored(&near_the_bottom, ch(5795, 40));
    assert_eq!(upper.a, lower.a);
    assert_eq!(upper.evidence.master, Class::NothingDecoded);
    assert_eq!(lower.evidence.master, Class::NothingDecoded);
    assert_eq!(upper.scan_cannot_tell, vec![ch(5795, 40)]);
    assert_eq!(lower.scan_cannot_tell, vec![ch(5815, 40)]);
    assert_eq!(near_the_bottom.best, Some(ch(5815, 40)));
    assert_eq!(near_the_bottom.decision, Decision::Proposal);

    // A stranger above them both, at 5845: now 5795/40 is the far one.
    let near_the_top = town(5845);
    let order: Vec<_> = near_the_top.candidates.iter().map(|c| c.channel).collect();
    assert_eq!(order, vec![ch(5795, 40), ch(5815, 40)]);
    assert_eq!(near_the_top.best, Some(ch(5795, 40)));

    // Two strangers: the nearer of them decides, though the farther, at 5905,
    // stands farther from the other channel.
    let between = evaluate(&hearing(&[(5765, -80), (5905, -80)]));
    assert_eq!(between.best, Some(ch(5815, 40)));

    // One heard on 5795/40 itself, too faint to cost it anything: it scores
    // the same still, and the scan does tell it from the other, whichever end
    // heard it.
    let at_the_master = hearing(&[(5785, -90)]);
    let mut at_the_slave = at_the_master.clone();
    std::mem::swap(
        &mut at_the_slave.link.master.surveys,
        &mut at_the_slave.link.slave.surveys,
    );
    for input in [at_the_master, at_the_slave] {
        let faint = evaluate(&input);
        let on_it = scored(&faint, ch(5795, 40));
        let classes = [on_it.evidence.master, on_it.evidence.slave];
        assert!(classes.contains(&Class::Heard), "{classes:?}");
        assert!(classes.contains(&Class::NothingDecoded), "{classes:?}");
        assert_eq!((on_it.a, scored(&faint, ch(5815, 40)).a), (1.0, 1.0));
        for candidate in &faint.candidates {
            assert!(candidate.scan_cannot_tell.is_empty(), "{candidate:?}");
        }
    }

    // With one end to scan from, what it cannot tell apart is what nobody can.
    let mut one_end = hearing(&[(5765, -80)]);
    master_only(&mut one_end, clean_now());
    let one_end = evaluate(&one_end);
    assert_eq!(
        scored(&one_end, ch(5795, 40)).scan_cannot_tell,
        vec![ch(5815, 40)]
    );
    assert_eq!(
        scored(&one_end, ch(5815, 40)).scan_cannot_tell,
        vec![ch(5795, 40)]
    );
}

#[test]
fn a_channel_a_network_is_on_lies_no_farther_from_it_than_one_beside_it() {
    // The master decodes a stranger on 5805/20, too faint to cost it anything.
    // 5785/20 touches that channel: neither is any distance from it, both
    // score the same, and the lower frequency goes first.
    let walked = [5745, 5765, 5785, 5805, 5825];
    let stranger = network("4C:5E:0C:11:22:33", 5805, 20, -95);
    let mut input = link(
        ch(5745, 20),
        vec![scan(
            "m",
            End::Master,
            &walked,
            -95,
            ch(5745, 20),
            vec![stranger],
        )],
        vec![scan(
            "s",
            End::Slave,
            &walked,
            -95,
            ch(5745, 20),
            Vec::new(),
        )],
    );
    input.candidates = candidates(&[ch(5805, 20), ch(5785, 20)]);
    let outcome = evaluate(&input);
    let ranked: Vec<_> = outcome
        .candidates
        .iter()
        .map(|c| (c.channel, c.a))
        .collect();
    assert_eq!(ranked, vec![(ch(5785, 20), 1.0), (ch(5805, 20), 1.0)]);
}

#[test]
fn ties_go_to_the_channel_that_harms_less_and_stands_farther_from_the_operators_own_radios() {
    // L1 on 5745/20 may go to 5765/20 or 5825/20. On 5765/20 it has all it
    // needs and takes 0.100 from L2 beside it; 5825/20 gives it 0.900 and
    // takes nothing: 0.900 both ways, and the lower frequency is the one that
    // harms.
    let harming = |coupled_dbm: f64| {
        let mut input = link(
            ch(5745, 20),
            vec![usage("m", End::Master, &[(5825, 20, -82.7, 100.0)])],
            vec![usage("s", End::Slave, &[])],
        );
        input.candidates = candidates(&[ch(5765, 20), ch(5825, 20)]);
        input.others = vec![OtherLink {
            link: LinkInput {
                id: "link-2".to_string(),
                ..link(
                    ch(5785, 20),
                    vec![usage("l2-m", End::Master, &[])],
                    vec![usage("l2-s", End::Slave, &[])],
                )
                .link
            },
            couplings: vec![Coupling {
                end: End::Master,
                name: "MAST/L1".to_string(),
                addresses: Vec::new(),
                coupled_dbm: Some(coupled_dbm),
                synchronised: false,
            }],
        }];
        evaluate(&input)
    };
    let order = |outcome: &crate::Outcome| -> Vec<_> {
        outcome.candidates.iter().map(|c| c.channel).collect()
    };
    let tie = harming(-62.7);
    share(scored(&tie, ch(5765, 20)).harm, 0.1, 0.100);
    share(scored(&tie, ch(5765, 20)).a, 0.9, 0.900);
    share(scored(&tie, ch(5825, 20)).a, 0.9, 0.900);
    assert_eq!(order(&tie), vec![ch(5825, 20), ch(5765, 20)]);

    // Nothing heard anywhere, and one of the operator's own radios on
    // 5745/20 at the slave's site, too weak there to count: of two clean
    // channels the farther from it goes first.
    let mut beside_own = link(
        ch(5785, 20),
        vec![usage("m", End::Master, &[])],
        vec![usage("s", End::Slave, &[])],
    );
    beside_own.candidates = candidates(&[ch(5765, 20), ch(5825, 20)]);
    assert_eq!(
        order(&evaluate(&beside_own)),
        vec![ch(5765, 20), ch(5825, 20)]
    );
    let radio_on = |channel: Channel| {
        vec![OwnRadio {
            name: "HILL/wlan3".to_string(),
            addresses: Vec::new(),
            channel,
            coupled_dbm: Some(-90.0),
            synchronised: false,
        }]
    };
    // At the master's site it is as near.
    beside_own.link.master.own = radio_on(ch(5745, 20));
    assert_eq!(
        order(&evaluate(&beside_own)),
        vec![ch(5825, 20), ch(5765, 20)]
    );
    // Between the two it is nearer to one of them, whichever side of it they
    // lie on: 5765/20 ends at 5775 and 5825/20 begins at 5815.
    for (centre, farther) in [(5793, ch(5825, 20)), (5797, ch(5765, 20))] {
        beside_own.link.master.own = radio_on(Channel::new(centre, 5, 0));
        assert_eq!(order(&evaluate(&beside_own))[0], farther, "{centre}");
    }
    beside_own.link.master.own.clear();
    beside_own.link.slave.own = radio_on(ch(5745, 20));
    assert_eq!(
        order(&evaluate(&beside_own)),
        vec![ch(5825, 20), ch(5765, 20)]
    );
    // Read as on a channel its own control channel is not in, a radio whose
    // carrier harms nothing stands nowhere: not even where that would be.
    let nowhere = &mut beside_own.link.slave.own[0];
    nowhere.synchronised = true;
    nowhere.channel = Channel::new(5785, 20, -40);
    assert_eq!(nowhere.channel.span(), ch(5745, 20).span());
    assert_eq!(
        order(&evaluate(&beside_own)),
        vec![ch(5765, 20), ch(5825, 20)]
    );
}

#[test]
fn the_links_own_peer_is_no_network_to_keep_away_from() {
    // On 5765/20 the slave's scan decodes its own master and nothing else.
    // 5745/20 and 5805/20 are clean and equal; the one touches the channel in
    // use, the other lies 20 MHz off. That is no distance from anybody: the
    // master will not be there after the move. The lower goes first.
    let walked = [5745, 5765, 5785, 5805];
    let mut input = link(
        ch(5765, 20),
        vec![scan(
            "m",
            End::Master,
            &walked,
            -95,
            ch(5765, 20),
            Vec::new(),
        )],
        vec![scan(
            "s",
            End::Slave,
            &walked,
            -95,
            ch(5765, 20),
            vec![network(super::fixtures::MASTER_MAC, 5765, 20, -55)],
        )],
    );
    input.candidates = candidates(&[ch(5745, 20), ch(5805, 20)]);
    let order: Vec<_> = evaluate(&input)
        .candidates
        .iter()
        .map(|c| c.channel)
        .collect();
    assert_eq!(order, vec![ch(5745, 20), ch(5805, 20)]);
    // A stranger there is one to keep away from, too faint though it is to
    // cost the channel beside it anything.
    let stranger = &mut input.link.slave.surveys[0].survey.networks[0];
    stranger.address = "4C:5E:0C:11:22:33".to_string();
    stranger.signal_dbm = Some(-85);
    let order: Vec<_> = evaluate(&input)
        .candidates
        .iter()
        .map(|c| (c.channel, c.a))
        .collect();
    assert_eq!(order, vec![(ch(5805, 20), 1.0), (ch(5745, 20), 1.0)]);
}

#[test]
fn a_tie_is_with_the_best_and_not_with_the_next() {
    // Three channels, each 0.0006 under the one before it: 5785/20 clean,
    // and a neighbour on 5825/20 and on 5745/20 for a moment of the day. The
    // third is within 0.001 of the second and not of the first. A chain of
    // small steps is not a tie, or the lowest frequency would win it.
    let mut input = link(
        ch(5660, 20),
        vec![usage(
            "m",
            End::Master,
            &[(5825, 20, -70.0, 0.085_714), (5745, 20, -70.0, 0.171_429)],
        )],
        vec![usage("s", End::Slave, &[])],
    );
    input.candidates = candidates(&[ch(5745, 20), ch(5785, 20), ch(5825, 20)]);
    let outcome = evaluate(&input);
    let ranked: Vec<_> = outcome
        .candidates
        .iter()
        .map(|c| (c.channel, (c.a * 1e4).round() / 1e4))
        .collect();
    assert_eq!(
        ranked,
        vec![
            (ch(5785, 20), 1.0),
            (ch(5825, 20), 0.9994),
            (ch(5745, 20), 0.9988)
        ]
    );
}

#[test]
fn a_tie_is_a_thousandth_and_not_a_millionth_more() {
    // 5785/20 clean, and a neighbour on 5745/20 that leaves it three tenths of
    // the rate while it sends. As good as the clean channel it goes first, as
    // the lower frequency; a millionth worse than that it goes second.
    let first = |busy_pct: f64| {
        let mut input = link(
            ch(5660, 20),
            vec![usage("m", End::Master, &[(5745, 20, -70.0, busy_pct)])],
            vec![usage("s", End::Slave, &[])],
        );
        input.candidates = candidates(&[ch(5785, 20), ch(5745, 20)]);
        let outcome = evaluate(&input);
        let a = scored(&outcome, ch(5745, 20)).a;
        (outcome.candidates[0].channel, (a * 1e6).round())
    };
    assert_eq!(first(0.142_857), (ch(5745, 20), 999_000.0));
    assert_eq!(first(0.143), (ch(5785, 20), 998_999.0));
}

/// A usage survey of T1's link at one end, `hours_ago` before the
/// evaluation.
fn t1_survey(
    end: End,
    hours_ago: i64,
    in_busy_hours: bool,
    verdict: Option<Verdict>,
) -> EvidenceSurvey {
    let interferers: &[(u32, u32, f64, f64)] = match end {
        End::Master => &[(5745, 20, -70.0, 60.0)],
        End::Slave => &[],
    };
    let mut survey: Survey = usage(&format!("{end:?}-{hours_ago}"), end, interferers);
    survey.started_at = AT - hours_ago * HOUR;
    survey.finished_at = survey.started_at + 40_000;
    EvidenceSurvey {
        survey,
        in_busy_hours,
        utc_offset_s: 0,
        verdict,
    }
}

fn qualified(best: crate::Channel) -> Option<Verdict> {
    Some(Verdict {
        qualified: true,
        best: Some(best),
    })
}

#[test]
fn four_evaluations_of_one_survey_are_not_persistence() {
    let best = ch(5795, 40);
    let mut input = t1();
    input.achieved = achieving(0.58, 360e6);

    // T8 (a): one survey at each end, evaluated on four days. Every
    // evaluation qualifies, and they agree because they rest on one survey:
    // one day, not four.
    input.link.master.surveys = vec![t1_survey(End::Master, 1, true, None)];
    input.link.slave.surveys = vec![t1_survey(End::Slave, 1, true, None)];
    for day in 0..4 {
        let mut later = input.clone();
        later.at = AT + day * DAY;
        if day > 0 {
            for survey in later
                .link
                .master
                .surveys
                .iter_mut()
                .chain(later.link.slave.surveys.iter_mut())
            {
                survey.verdict = qualified(best);
            }
        }
        let evaluation = evaluate(&later);
        assert_eq!(evaluation.decision, Decision::Proposal);
        assert!(
            held_by_row(&evaluation.held_by, 5),
            "day {day}: {:?}",
            evaluation.held_by
        );
    }

    // T8 (b): surveys at both ends on three different days within five, one
    // of them in the busy hours, each stored by an evaluation that
    // qualified with the same best. Nothing holds the proposal.
    let three_days = |end: End| {
        vec![
            t1_survey(end, 49, false, qualified(best)),
            t1_survey(end, 25, false, qualified(best)),
            t1_survey(end, 1, true, None),
        ]
    };
    input.link.master.surveys = three_days(End::Master);
    input.link.slave.surveys = three_days(End::Slave);
    let persisted = evaluate(&input);
    assert_eq!(persisted.decision, Decision::Proposal);
    assert!(persisted.held_by.is_empty(), "{:?}", persisted.held_by);
    assert!(!persisted.trial);

    // The same evidence resting on one assumption the caller made is a
    // trial, with nothing held.
    input.assumed = vec!["the busy hours".to_string()];
    let assuming = evaluate(&input);
    assert!(assuming.held_by.is_empty());
    assert!(assuming.trial);
    input.assumed.clear();

    // Three days, the first of them six days ago at the slave: two within
    // the last five.
    let too_long_ago = t1_survey(End::Slave, 6 * 24, true, qualified(best));
    let recent = std::mem::replace(&mut input.link.slave.surveys[0], too_long_ago);
    let stretched = evaluate(&input).held_by;
    assert!(
        stretched.iter().any(|held| held.starts_with("row 5")
            && held
                .contains("on 3 different days at the master and 2 different days at the slave")),
        "{stretched:?}"
    );
    input.link.slave.surveys[0] = recent;

    // Three surveys on one day are one day.
    let one_day = |end: End| {
        vec![
            t1_survey(end, 3, false, qualified(best)),
            t1_survey(end, 2, false, qualified(best)),
            t1_survey(end, 1, true, None),
        ]
    };
    input.link.master.surveys = one_day(End::Master);
    input.link.slave.surveys = one_day(End::Slave);
    assert!(held_by_row(&evaluate(&input).held_by, 5));

    // Three days, and never in the busy hours at the slave.
    input.link.master.surveys = three_days(End::Master);
    input.link.slave.surveys = three_days(End::Slave);
    for survey in &mut input.link.slave.surveys {
        survey.in_busy_hours = false;
    }
    let at_night = evaluate(&input);
    let row_5 = at_night
        .held_by
        .iter()
        .find(|held| held.starts_with("row 5"))
        .expect("held by row 5");
    assert!(row_5.ends_with("; none at the slave was"), "{row_5}");

    // A day whose survey's evaluation did not qualify does not count.
    input.link.master.surveys = three_days(End::Master);
    input.link.slave.surveys = three_days(End::Slave);
    input.link.slave.surveys[0].verdict = Some(Verdict {
        qualified: false,
        best: Some(best),
    });
    assert!(held_by_row(&evaluate(&input).held_by, 5));
    // Nor does one that qualified with another channel.
    input.link.slave.surveys[0].verdict = qualified(ch(5815, 40));
    assert!(held_by_row(&evaluate(&input).held_by, 5));
    // Nor one that never looked at the whole of it, whatever was decided when
    // it was stored: the days that count are days on which it was seen.
    for verdict in [None, qualified(best)] {
        let elsewhere = &mut input.link.slave.surveys[0];
        elsewhere.verdict = verdict;
        elsewhere.survey.rows.retain(|row| row.control_mhz < 5800);
        assert!(held_by_row(&evaluate(&input).held_by, 5));
    }
}

#[test]
fn harm_held_against_what_was_only_assumed_of_a_neighbour_says_so() {
    // T8 (b), whose proposal nothing holds, with another of the operator's
    // links on 5825/20, edge to edge with 5795/40 and out of reach of the
    // channel in use. Its master scanned, and decoded a stranger on its channel
    // who may never send. Counted as sending all the time he leaves that link
    // nothing to lose, and the move beside it comes out as harming nobody.
    let three_days = |end: End| {
        vec![
            t1_survey(end, 49, false, qualified(ch(5795, 40))),
            t1_survey(end, 25, false, qualified(ch(5795, 40))),
            t1_survey(end, 1, true, None),
        ]
    };
    let mut input = t1();
    input.achieved = achieving(0.58, 360e6);
    input.link.master.surveys = three_days(End::Master);
    input.link.slave.surveys = three_days(End::Slave);
    let scanned = |networks| {
        let walked = [5805, 5825];
        fresh(scan(
            "l2",
            End::Master,
            &walked,
            -95,
            ch(5825, 20),
            networks,
        ))
    };
    let stranger = || vec![network("4C:5E:0C:11:22:33", 5825, 20, -50)];
    let mut l2 = link(
        ch(5825, 20),
        Vec::new(),
        vec![usage("l2-s", End::Slave, &[])],
    )
    .link;
    l2.id = "link-2".to_string();
    l2.need = needing_it_all();
    l2.master.surveys = vec![scanned(stranger())];
    input.others = vec![OtherLink {
        link: l2,
        couplings: vec![Coupling {
            end: End::Master,
            name: "MAST/L1".to_string(),
            addresses: Vec::new(),
            coupled_dbm: Some(-48.0),
            synchronised: false,
        }],
    }];
    let assumed = |input: &EngineInput, what: &[&str]| {
        let outcome = evaluate(input);
        assert_eq!(outcome.best, Some(ch(5795, 40)));
        assert_eq!(outcome.decision, Decision::Proposal);
        assert!(outcome.held_by.is_empty(), "{:?}", outcome.held_by);
        let named: Vec<String> = what
            .iter()
            .map(|what| format!("the harm to link link-2: {what}"))
            .collect();
        assert_eq!(outcome.assumed, named);
        assert_eq!(outcome.trial, !what.is_empty());
        // Staying harms nobody, and rests on nothing of that link.
        assert!(outcome.current.unwrap().assumed.is_empty());
        scored(&evaluate(input), ch(5795, 40)).harm
    };
    assert_eq!(assumed(&input, &["occupancy at the master"]), 0.0);

    // Everything else that is assumed of such a link counts as well: the
    // floor its radio did not report, and what a radio beside it was never
    // measured at.
    let master = &mut input.others[0].link.master;
    master.surveys[0].survey.noise_floor_dbm = None;
    master.own = vec![crate::OwnRadio {
        name: "MAST/L3".to_string(),
        addresses: Vec::new(),
        channel: ch(5845, 20),
        coupled_dbm: None,
        synchronised: false,
    }];
    input.others[0].link.need = NeedInput {
        committed_down_bps: Some(10e6),
        committed_up_bps: Some(10e6),
        ..NeedInput::default()
    };
    assumed(
        &input,
        &[
            "coupling of MAST/L3",
            "noise floor at the master",
            "occupancy at the master",
            "the airtime split",
        ],
    );

    // Measured all round, with a need it has room for, it loses nothing and
    // the proposal rests on nothing.
    let l2 = &mut input.others[0].link;
    l2.need.p95_down_bps = Some(5e6);
    l2.need.p95_up_bps = Some(5e6);
    l2.master.own.clear();
    l2.master.surveys = vec![fresh(usage("l2-m", End::Master, &[]))];
    assert_eq!(assumed(&input, &[]), 0.0);
}

#[test]
fn harm_to_a_neighbour_whose_need_is_not_known_says_so() {
    // T8 (b), whose proposal nothing holds, and edge to edge with 5795/40 a
    // weak link of the operator's that nobody knows the need of: measured at
    // both ends, its uplink runs at 39 Mbit/s. Beside this link it carries
    // nothing. Held against the top rate of its table that is under a quarter
    // of its need, and the move is proposed; held against the 30 Mbit/s its
    // traffic would have shown, it is all of it, and there is no move.
    let three_days = |end: End| {
        vec![
            t1_survey(end, 49, false, qualified(ch(5795, 40))),
            t1_survey(end, 25, false, qualified(ch(5795, 40))),
            t1_survey(end, 1, true, None),
        ]
    };
    let mut input = t1();
    input.achieved = achieving(0.58, 360e6);
    input.link.master.surveys = three_days(End::Master);
    input.link.slave.surveys = three_days(End::Slave);
    let mut l2 = link(
        ch(5825, 20),
        vec![usage("l2-m", End::Master, &[])],
        vec![usage("l2-s", End::Slave, &[])],
    )
    .link;
    l2.id = "link-2".to_string();
    l2.master.signal_dbm = Some(-85.0);
    input.others = vec![OtherLink {
        link: l2,
        couplings: vec![Coupling {
            end: End::Master,
            name: "MAST/L1".to_string(),
            addresses: Vec::new(),
            coupled_dbm: Some(-48.0),
            synchronised: false,
        }],
    }];
    // Whether what each direction needs is known.
    let with = |down: bool, up: bool| {
        let mut input = input.clone();
        let known = needing(30e6, 30e6);
        input.others[0].link.need = NeedInput {
            committed_down_bps: known.committed_down_bps.filter(|_| down),
            committed_up_bps: known.committed_up_bps.filter(|_| up),
            ..known
        };
        evaluate(&input)
    };
    for (down, up, named) in [
        (false, false, "its need is not known"),
        (true, false, "what its uplink needs is not known"),
    ] {
        let outcome = with(down, up);
        let harm = scored(&outcome, ch(5795, 40)).harm;
        assert!((harm - 0.225).abs() < 1e-9, "{harm}");
        assert_eq!(outcome.decision, Decision::Proposal);
        assert!(outcome.held_by.is_empty(), "{:?}", outcome.held_by);
        assert_eq!(
            outcome.assumed,
            vec![format!("the harm to link link-2: {named}")]
        );
        assert!(outcome.trial);
    }
    let downlink = with(false, true);
    assert_eq!(
        scored(&downlink, ch(5795, 40)).assumed,
        vec!["the harm to link link-2: what its downlink needs is not known".to_string()]
    );

    let known = with(true, true);
    assert_eq!(scored(&known, ch(5795, 40)).harm, 1.0);
    assert!(scored(&known, ch(5795, 40)).assumed.is_empty());
    assert_eq!(known.decision, Decision::Stay);
}

#[test]
fn what_is_not_offered_is_listed_with_the_best_first() {
    // Channels of 20 MHz beside a link of 40: shown and never offered, so that
    // a person sees what each would give. T6's strangers at the master are on
    // three of the five, and the lowest of them has the worst.
    let strangers = [
        (5745, 20, -73.0, 70.0),
        (5805, 20, -80.0, 30.0),
        (5825, 20, -80.0, 10.0),
    ];
    let mut input = link(
        ch(5755, 40),
        vec![usage("m", End::Master, &strangers)],
        vec![usage("s", End::Slave, &[])],
    );
    let narrow = [5745, 5765, 5785, 5805, 5825].map(|control| ch(control, 20));
    input.candidates = candidates(&narrow);
    let outcome = evaluate(&input);
    assert_eq!(outcome.best, None);
    let shown: Vec<u32> = outcome
        .candidates
        .iter()
        .map(|scored| scored.channel.control_mhz)
        .collect();
    // Of the two that are as good as each other the lower comes first.
    assert_eq!(shown, vec![5765, 5785, 5825, 5805, 5745]);
}

#[test]
fn a_candidate_measured_only_outside_the_busy_hours_is_a_trial() {
    // T8 (d): T1's link, every survey taken at night.
    let mut input = t1();
    input.achieved = achieving(0.58, 360e6);
    for survey in input
        .link
        .master
        .surveys
        .iter_mut()
        .chain(input.link.slave.surveys.iter_mut())
    {
        survey.in_busy_hours = false;
    }
    let night = evaluate(&input);
    assert_eq!(night.decision, Decision::Proposal);
    let best = scored(&night, ch(5795, 40));
    assert_eq!(best.evidence.master, Class::MeasuredOffPeak);
    assert_eq!(best.evidence.slave, Class::MeasuredOffPeak);
    assert!(night.trial);
    assert!(
        night
            .held_by
            .iter()
            .any(|held| held.starts_with("row 2")
                && held.contains("measured outside the busy hours")),
        "{:?}",
        night.held_by
    );

    // The same surveys in the busy hours: measured, and no trial.
    let day = evaluate(&t1_achieving());
    assert_eq!(scored(&day, ch(5795, 40)).evidence.master, Class::Measured);
    assert!(!held_by_row(&day.held_by, 2));
    assert!(!day.trial, "{:?}", day);
}

fn t1_achieving() -> EngineInput {
    let mut input = t1();
    input.achieved = achieving(0.58, 360e6);
    input
}

#[test]
fn a_master_only_candidate_is_a_trial_and_not_a_non_target() {
    // T9b and T11 (c): master only, nothing stated about the slave. Nothing
    // of its list can be read, so the master's own list alone decides, and
    // the candidate is a possible target that is always a trial.
    let mut input = link(
        ch(5755, 40),
        vec![usage("m", End::Master, &[(5755, 40, -65.0, 70.0)])],
        Vec::new(),
    );
    master_only(&mut input, clean_now());
    input.candidates = candidates(&[ch(5795, 40)]);
    let unseen = evaluate(&input);
    let candidate = scored(&unseen, ch(5795, 40));
    assert!(
        candidate.not_a_target.is_empty(),
        "{:?}",
        candidate.not_a_target
    );
    assert!(candidate.slave_unseen);
    assert_eq!(unseen.decision, Decision::Proposal);
    assert!(unseen.trial);
    let statement = unseen
        .findings
        .iter()
        .find(|finding| finding.kind == FindingKind::SlaveCannotFollow)
        .expect("what a person must state");
    assert_eq!(
        statement.text,
        "Nocturne cannot read the slave's list: approving states that the slave looks on 5785 MHz"
    );

    // Surveyed at both ends while it could still be asked, and since taken out
    // of the inventory: every row that asks for evidence holds, and a person
    // still has to state that the slave will follow. Always a trial.
    let best = ch(5795, 40);
    let mut gone = t1_achieving();
    let three_days = |end: End| {
        vec![
            t1_survey(end, 49, false, qualified(best)),
            t1_survey(end, 25, false, qualified(best)),
            t1_survey(end, 1, true, None),
        ]
    };
    gone.link.master.surveys = three_days(End::Master);
    gone.link.slave.surveys = three_days(End::Slave);
    gone.link.slave.radio = None;
    let gone = evaluate(&gone);
    assert_eq!(gone.best, Some(best));
    assert!(gone.held_by.is_empty(), "{:?}", gone.held_by);
    assert!(gone.trial);

    // A slave that can be asked and whose list could not be read is another
    // thing: then nothing may go where it cannot be shown to look.
    input.link.slave.radio = Some(super::fixtures::radio(super::fixtures::list(), None));
    input.link.slave.radio.as_mut().unwrap().allowed = None;
    let unread = evaluate(&input);
    let not_target = scored(&unread, ch(5795, 40));
    assert!(!not_target.slave_unseen);
    assert!(
        not_target
            .not_a_target
            .contains(&"the slave's own list could not be read".to_string())
    );
    assert_eq!(unread.decision, Decision::Stay);
}

/// Every order of `items`, by Heap's algorithm.
fn permutations<T: Clone>(items: &[T]) -> Vec<Vec<T>> {
    fn heap<T: Clone>(k: usize, items: &mut Vec<T>, out: &mut Vec<Vec<T>>) {
        if k <= 1 {
            out.push(items.clone());
            return;
        }
        heap(k - 1, items, out);
        for i in 0..k - 1 {
            if k.is_multiple_of(2) {
                items.swap(i, k - 1);
            } else {
                items.swap(0, k - 1);
            }
            heap(k - 1, items, out);
        }
    }
    let mut out = Vec::new();
    heap(items.len(), &mut items.to_vec(), &mut out);
    out
}

#[test]
fn the_ranking_does_not_depend_on_the_order_candidates_are_given_in() {
    // T6 with L2 at the mast (harm), a radar channel with detections, and a
    // channel given twice.
    let mut mast = link(
        ch(5745, 20),
        vec![usage(
            "m",
            End::Master,
            &[
                (5745, 20, -73.0, 70.0),
                (5805, 20, -80.0, 30.0),
                (5825, 20, -80.0, 10.0),
            ],
        )],
        vec![usage("s", End::Slave, &[])],
    );
    mast.link.master.own = vec![OwnRadio {
        name: "MAST/L2".to_string(),
        addresses: vec!["00:0C:42:CC:00:07".to_string()],
        channel: ch(5785, 20),
        coupled_dbm: Some(-48.0),
        synchronised: false,
    }];
    mast.others = vec![OtherLink {
        link: LinkInput {
            id: "link-2".to_string(),
            ..link(
                ch(5785, 20),
                vec![usage("l2-m", End::Master, &[])],
                vec![usage("l2-s", End::Slave, &[])],
            )
            .link
        },
        couplings: vec![Coupling {
            end: End::Master,
            name: "MAST/L1".to_string(),
            addresses: Vec::new(),
            coupled_dbm: Some(-48.0),
            synchronised: false,
        }],
    }];
    let mast_candidates = vec![
        Candidate {
            channel: ch(5765, 20),
            detections: 0,
        },
        Candidate {
            channel: ch(5520, 20),
            detections: 2,
        },
        Candidate {
            channel: ch(5825, 20),
            detections: 0,
        },
        Candidate {
            channel: ch(5805, 20),
            detections: 0,
        },
        Candidate {
            channel: ch(5520, 20),
            detections: 0,
        },
    ];

    // Ties among channels nothing was decoded on, a stranger heard, and an
    // operator's radio elsewhere on the band.
    let walked = [5745, 5765, 5785, 5805, 5825];
    let mut town = link(
        ch(5755, 40),
        vec![scan(
            "m",
            End::Master,
            &walked,
            -92,
            ch(5755, 40),
            vec![network("4C:5E:0C:11:22:33", 5765, 20, -80)],
        )],
        vec![scan(
            "s",
            End::Slave,
            &walked,
            -92,
            ch(5755, 40),
            Vec::new(),
        )],
    );
    town.link.slave.own = vec![OwnRadio {
        name: "HILL/wlan3".to_string(),
        addresses: Vec::new(),
        channel: ch(5180, 20),
        coupled_dbm: None,
        synchronised: false,
    }];
    let town_candidates = candidates(&[ch(5795, 40), ch(5815, 40), ch(5775, 40), ch(5835, 40)]);

    for (mut input, given) in [(mast, mast_candidates), (town, town_candidates)] {
        input.candidates = given.clone();
        let first = evaluate(&input);
        let ranked: Vec<_> = first.candidates.iter().filter_map(|c| c.rank).collect();
        assert!(!ranked.is_empty());
        for order in permutations(&given) {
            input.candidates = order;
            assert_eq!(evaluate(&input), first);
        }
    }
}

#[test]
fn the_answer_does_not_depend_on_the_order_of_surveys_radios_links_or_samples() {
    // T6's mast, busier: four of the operator's radios at L1's master, three
    // other links at its site, two surveys of the master and three of the
    // slave, a peer known by two addresses, the devices' lists in another
    // order, and a busy hour of uneven samples. A sum of three terms or more
    // can change in its last digit with the order it is taken in, and a
    // figure at the half of a hundredth then lands on either side of a
    // threshold: no sum may follow the order of the input. The levels below
    // are ones at which it did.
    const L2_MAC: &str = "00:0C:42:CC:00:07";
    let narrow = |id: &str, known: bool| {
        let mut survey = scan(id, End::Slave, &[5805], -95, ch(5745, 20), Vec::new());
        survey.covered.known = known;
        survey
    };
    let mut input = link(
        ch(5745, 20),
        vec![
            usage(
                "m",
                End::Master,
                &[
                    (5745, 20, -73.0, 70.0),
                    (5805, 20, -80.0, 30.0),
                    (5825, 20, -80.0, 10.0),
                ],
            ),
            scan(
                "m-scan",
                End::Master,
                &[5745, 5765, 5785, 5805, 5825, 5865],
                -95,
                ch(5745, 20),
                vec![
                    network("4C:5E:0C:11:22:33", 5865, 20, -77),
                    network(L2_MAC, 5785, 20, -63),
                ],
            ),
        ],
        vec![
            usage("s", End::Slave, &[(5805, 20, -78.0, 20.0)]),
            narrow("s-one", true),
            narrow("s-unknown", false),
        ],
    );
    input.link.master.peer.push("00-0c-42-bb-00-03".to_string());
    let own = |name: &str, address: &str, centre: u32, coupled_dbm: Option<f64>| OwnRadio {
        name: name.to_string(),
        addresses: vec![address.to_string()],
        channel: ch(centre, 20),
        coupled_dbm,
        synchronised: false,
    };
    input.link.master.own = vec![
        own("MAST/L2", L2_MAC, 5785, Some(-60.2)),
        own("MAST/L4", "00:0C:42:DD:00:09", 5825, Some(-70.0)),
        own("MAST/L5", "00:0C:42:DD:00:0A", 5865, Some(-59.4)),
        own("MAST/L6", "00:0C:42:DD:00:0B", 5705, None),
    ];
    let other = |id: &str, coupled_dbm: f64| OtherLink {
        link: LinkInput {
            id: id.to_string(),
            ..link(
                ch(5785, 20),
                vec![usage(&format!("{id}-m"), End::Master, &[])],
                vec![usage(&format!("{id}-s"), End::Slave, &[])],
            )
            .link
        },
        couplings: vec![Coupling {
            end: End::Master,
            name: "MAST/L1".to_string(),
            addresses: Vec::new(),
            coupled_dbm: Some(coupled_dbm),
            synchronised: false,
        }],
    };
    input.others = vec![
        other("link-2", -46.5),
        other("link-5", -55.3),
        other("link-6", -62.0),
    ];
    input.candidates = candidates(&[ch(5765, 20), ch(5805, 20), ch(5825, 20)]);
    let sample = |down_mbps: f64, up_mbps: f64| crate::Sample {
        down_bps: Some(down_mbps * 1e6),
        up_bps: Some(up_mbps * 1e6),
    };
    let hour = vec![
        sample(173.3, 52.1),
        sample(160.2, 173.3),
        sample(171.9, 98.7),
        sample(130.4, 117.0),
        sample(173.3, 61.9),
    ];
    input.achieved = vec![hour.clone()];
    let first = evaluate(&input);
    assert!(first.current.is_some(), "{first:?}");
    assert!(scored(&first, ch(5765, 20)).harm > 0.0);

    let same = |changed: &EngineInput, what: &str| {
        assert_eq!(evaluate(changed), first, "{what}");
    };
    for order in permutations(&input.link.master.own) {
        let mut changed = input.clone();
        changed.link.master.own = order;
        same(&changed, "the site's own radios in another order");
    }
    for order in permutations(&input.others) {
        let mut changed = input.clone();
        changed.others = order;
        same(&changed, "the other links in another order");
    }
    // So are the names of what stood in for a level nobody measured.
    let mut guessed = input.clone();
    for other in &mut guessed.others {
        other.couplings[0].coupled_dbm = None;
    }
    let rests_on = |input: &EngineInput| scored(&evaluate(input), ch(5765, 20)).assumed.clone();
    let named = rests_on(&guessed);
    assert!(named.len() >= guessed.others.len(), "{named:?}");
    for order in permutations(&guessed.others) {
        let mut changed = guessed.clone();
        changed.others = order;
        assert_eq!(rests_on(&changed), named);
    }
    for order in permutations(&hour) {
        let mut changed = input.clone();
        changed.achieved = vec![order];
        same(&changed, "an hour's samples in another order");
    }
    for order in permutations(&input.link.slave.surveys) {
        let mut changed = input.clone();
        changed.link.slave.surveys = order;
        same(&changed, "the slave's surveys in another order");
    }
    let mut changed = input.clone();
    changed.link.master.surveys.reverse();
    same(&changed, "the master's surveys in another order");
    changed = input.clone();
    changed.link.master.peer.reverse();
    same(&changed, "the peer's addresses in another order");
    changed = input.clone();
    for end in [&mut changed.link.master, &mut changed.link.slave] {
        end.radio
            .as_mut()
            .unwrap()
            .allowed
            .as_mut()
            .unwrap()
            .rows
            .reverse();
    }
    same(&changed, "the devices' lists in another order");
}

#[test]
fn radios_told_apart_by_one_thing_alone_are_still_taken_in_one_order() {
    // Names are what a person typed and may be the same twice, and a level may
    // be the same figure: whatever it is that two radios differ in, the order
    // they were listed in is not what decides. Five radios that share all but
    // one thing, at the site's own master and as this link's own are heard at
    // another link.
    let radio = |name: usize, centre: u32, coupled_dbm: Option<f64>, address: usize| OwnRadio {
        name: format!("MAST/{name}"),
        addresses: vec![format!("00:0C:42:DD:00:{address:02X}")],
        channel: ch(centre, 20),
        coupled_dbm,
        synchronised: false,
    };
    // No survey hears the address 99, so what the input says of it stands.
    let alike: [Vec<OwnRadio>; 4] = [
        (0..5).map(|n| radio(n, 5765, None, 99)).collect(),
        [5725, 5745, 5765, 5785, 5805]
            .map(|centre| radio(0, centre, Some(-60.2), 99))
            .to_vec(),
        [-60.2, -71.3, -59.4, -66.6, -63.7]
            .map(|dbm| radio(0, 5765, Some(dbm), 99))
            .to_vec(),
        // Each is heard by a survey at a level of its own.
        (0..5).map(|n| radio(0, 5765, None, n)).collect(),
    ];
    let heard: Vec<_> = [-61, -64, -68, -71, -63]
        .iter()
        .enumerate()
        .map(|(n, &signal)| network(&format!("00:0C:42:DD:00:{n:02X}"), 5765, 20, signal))
        .collect();
    let hearing = |id: &str, here: Channel| {
        let walked = [5745, 5765, 5785, 5805, 5825];
        scan(id, End::Master, &walked, -95, here, heard.clone())
    };
    for (which, radios) in alike.iter().enumerate() {
        let listed = |radios: &[OwnRadio]| {
            let mut other = link(
                ch(5785, 20),
                vec![hearing("l2-m", ch(5785, 20))],
                vec![usage("l2-s", End::Slave, &[])],
            )
            .link;
            other.id = "link-2".to_string();
            let mut input = link(
                ch(5745, 20),
                vec![hearing("m", ch(5745, 20))],
                vec![usage("s", End::Slave, &[])],
            );
            input.candidates = candidates(&[ch(5765, 20), ch(5805, 20)]);
            input.link.master.own = radios.to_vec();
            input.others = vec![OtherLink {
                link: other,
                couplings: radios
                    .iter()
                    .map(|radio| Coupling {
                        end: End::Master,
                        name: radio.name.clone(),
                        addresses: radio.addresses.clone(),
                        coupled_dbm: radio.coupled_dbm,
                        synchronised: false,
                    })
                    .collect(),
            }];
            evaluate(&input)
        };
        let first = listed(radios);
        assert!(first.current.is_some(), "{first:?}");
        for order in permutations(radios) {
            assert_eq!(listed(&order), first, "{which}: {order:?}");
        }
    }
}

#[test]
fn no_last_digit_of_a_signal_to_noise_follows_the_order_radios_were_listed_in() {
    // Most sums of five powers that differ in their last digit are one figure
    // again in decibels, so one list of radios shows nothing: eighty are
    // tried, each told apart by its channels, its levels, or the addresses a
    // survey hears them by.
    let radio = |centre: u32, coupled_dbm: Option<f64>, address: i32| OwnRadio {
        name: "MAST/wlan1".to_string(),
        addresses: vec![format!("00:0C:42:DD:00:{address:02X}")],
        channel: ch(centre, 20),
        coupled_dbm,
        synchronised: false,
    };
    for n in 0..80 {
        let level = f64::from(-550 - n) / 10.0;
        let spread = |k: i32| level - f64::from((k * 37 + n * 11) % 97) / 10.0;
        let centres = [5745, 5755, 5765, 5775, 5785];
        let alike: [Vec<OwnRadio>; 3] = [
            centres.map(|c| radio(c, Some(level), 99)).to_vec(),
            (0..5).map(|k| radio(5765, Some(spread(k)), 99)).collect(),
            (0..5).map(|k| radio(5765, None, k)).collect(),
        ];
        let heard = (0..5).map(|k| {
            let signal = -55 - (k * 7 + n * 3) % 23;
            network(&format!("00:0C:42:DD:00:{k:02X}"), 5765, 20, signal)
        });
        let walked = [5745, 5765, 5785];
        let here = ch(5745, 20);
        let master = scan("m", End::Master, &walked, -95, here, heard.collect());
        let mut input = link(here, vec![master], vec![usage("s", End::Slave, &[])]);
        input.candidates = candidates(&[ch(5765, 20), ch(5785, 20)]);
        for (which, mut radios) in alike.into_iter().enumerate() {
            input.link.master.own = radios.clone();
            let first = evaluate(&input);
            radios.reverse();
            input.link.master.own = radios.clone();
            assert_eq!(evaluate(&input), first, "{n}, {which}: reversed");
            radios.swap(0, 2);
            radios.swap(1, 4);
            input.link.master.own = radios;
            assert_eq!(evaluate(&input), first, "{n}, {which}: shuffled");
        }
    }
}

#[test]
fn a_figure_that_rounds_to_nothing_loses_its_minus_and_any_other_keeps_it() {
    // The best other channel gives 0.925 of the need, and the link achieves
    // 0.925 in its busy hours: the same on paper, and in binary the baseline
    // is a digit in the last place above the channel. "Would gain -0.000" is
    // what no one can read.
    let mut input = link(
        ch(5745, 20),
        vec![usage(
            "m",
            End::Master,
            &[(5745, 20, -73.0, 70.0), (5805, 20, -80.0, 30.0)],
        )],
        vec![usage("s", End::Slave, &[])],
    );
    input.candidates = candidates(&[ch(5805, 20)]);
    let before = evaluate(&input);
    let there = scored(&before, ch(5805, 20)).q;
    share(there, 0.925, 0.925);
    let need = before.need.as_ref().unwrap().ref_bps.unwrap();
    let mut up_bps = there * need;
    while up_bps / need <= there {
        up_bps = up_bps.next_up();
    }
    input.achieved = vec![vec![crate::Sample {
        down_bps: Some(need),
        up_bps: Some(up_bps),
    }]];
    let after = evaluate(&input);
    let gain = after.gain.unwrap();
    assert!(gain < 0.0 && gain > -1e-12, "{gain}");
    assert_eq!(
        after.why,
        "5805/20 would gain 0.000 over 0.925, where a move needs 0.10 and 1.20 times the baseline"
    );
    input.achieved[0][0].up_bps = Some(0.94 * need);
    assert_eq!(
        evaluate(&input).why,
        "5805/20 would gain -0.015 over 0.940, where a move needs 0.10 and 1.20 times the baseline"
    );

    // The same of a signal-to-noise: a hair under nothing, and well under it.
    for (signal, low, high, words) in [
        (-94.98, -0.05, 0.0, "quiet SNR 0.0 dB at the slave"),
        (-98.0, -3.05, -2.95, "quiet SNR -3.0 dB at the slave"),
    ] {
        input.link.slave.signal_dbm = Some(signal);
        let faint = evaluate(&input);
        let there = scored(&faint, ch(5805, 20));
        let snr = there.ends.slave.quiet_snr_db;
        assert!(low < snr && snr < high, "{snr}");
        assert!(
            there.not_a_target.contains(&words.to_string()),
            "{:?}",
            there.not_a_target
        );
    }
}

#[test]
fn a_master_nocturne_cannot_ask_still_gets_its_best_channel_for_whoever_controls_it() {
    // Slave only: T9b turned round. The slave hears a neighbour 70 % of the
    // time on the link's channel. The master is not in the inventory: nothing
    // of its list, radar marks or power can be read, it cannot be surveyed,
    // and Nocturne cannot write it. Its present figures, as the slave's stack
    // reports them, are clean.
    let mut input = link(
        ch(5755, 40),
        Vec::new(),
        vec![usage("s", End::Slave, &[(5755, 40, -65.0, 70.0)])],
    );
    slave_only(&mut input, clean_now());
    input.candidates = candidates(&[ch(5795, 40)]);
    let outcome = evaluate(&input);
    let current = outcome.current.as_ref().unwrap();
    mbps(current.down_bps, 164.7, 164.7);
    share(current.q, 0.4575, 0.458);
    // The master did not say whether it is a radar channel: priced as one.
    share(current.a, 0.434_625, 0.435);
    let best = scored(&outcome, ch(5795, 40));
    share(best.q, 1.0, 1.000);
    share(best.a, 0.95, 0.950);
    // Never a target of a change Nocturne makes, and it says why ...
    assert_eq!(
        best.not_a_target,
        vec![
            "radar status unknown: the master cannot be asked",
            "the master cannot be asked: its own list is not known"
        ]
    );
    assert!(best.master_unseen);
    assert!(
        best.assumed
            .contains(&"the master's permitted power on 5795/40".to_string())
    );
    // ... and still the best channel, with its evidence, for the person who
    // controls the master.
    assert_eq!(best.rank, Some(1));
    assert_eq!(outcome.best, Some(ch(5795, 40)));
    share(outcome.gain.unwrap(), 0.515_375, 0.515);
    // One end is blind, so it must gain twice what it would have to
    // otherwise. The master's silence makes every channel's radar status
    // unknown, the present one's too: that says nothing of this one, whose
    // rows the slave's list marks clear, and doubles nothing again.
    figure(outcome.required.unwrap(), 0.2, 0.20, 2);
    assert_eq!(outcome.decision, Decision::Proposal);
    assert!(outcome.trial);
    assert!(held_by_row(&outcome.held_by, 3), "{:?}", outcome.held_by);
    assert_eq!(
        outcome.why,
        "5795/40 would gain 0.515 over 0.435; set it on the master: Nocturne cannot write it; the \
         link's need is not known, so the channels are compared by what they could carry"
    );
    let words = outcome
        .findings
        .iter()
        .find(|finding| finding.kind == FindingKind::MasterCannotBeAsked)
        .expect("who sets it, and why Nocturne cannot");
    assert!(
        words
            .text
            .contains("Set it on the master: Nocturne cannot write it.")
            && words
                .text
                .contains("(its own list, its radar marks, its power limit)"),
        "{}",
        words.text
    );

    // T1 turned round, the neighbour 60 % of the time on the slave's channel:
    // a move worth making where the slave is the one nobody can ask is worth
    // saying where it is the master. Asked for four times a link's usual gain
    // instead of twice, it would be kept from the person who could make it.
    let mut t1_from_the_slave = link(
        ch(5755, 40),
        Vec::new(),
        vec![usage("s", End::Slave, &[(5745, 20, -70.0, 60.0)])],
    );
    slave_only(&mut t1_from_the_slave, clean_now());
    t1_from_the_slave.candidates = candidates(&[ch(5795, 40)]);
    let worth_it = evaluate(&t1_from_the_slave);
    share(worth_it.base.unwrap(), 0.551, 0.551);
    share(worth_it.gain.unwrap(), 0.399, 0.399);
    assert_eq!(worth_it.best, Some(ch(5795, 40)));
    assert_eq!(worth_it.decision, Decision::Proposal);

    // Surveys of the master from the days before it could no longer be asked
    // show that end, and what is recommended to somebody else still has to
    // gain twice what a move Nocturne makes must.
    let mut lost_since = input.clone();
    lost_since.link.master.signal_dbm = Some(-55.0);
    lost_since.link.master.surveys = vec![fresh(usage("m", End::Master, &[]))];
    let lost = evaluate(&lost_since);
    assert!(!lost.one_sided);
    assert_eq!(lost.best, Some(ch(5795, 40)));
    figure(lost.required.unwrap(), 0.2, 0.20, 2);

    // What the slave rules out stays ruled out: a channel it does not look on
    // is recommended to nobody, and the person is told to prepare the slave,
    // not that the channel is a radar channel.
    let mut unprepared = input.clone();
    unprepared.link.slave.radio.as_mut().unwrap().scan = Some(ScanList {
        plain_mhz: vec![5745],
        effective_mhz: None,
    });
    let not_there = evaluate(&unprepared);
    assert_eq!(not_there.best, None);
    assert_eq!(not_there.decision, Decision::Stay);
    let kinds: Vec<FindingKind> = not_there.findings.iter().map(|f| f.kind).collect();
    assert_eq!(kinds, vec![FindingKind::SlaveCannotFollow]);

    // Where the slave cannot be asked either, no list says that anybody may
    // use the channel: it is recommended to nobody, and nothing read says that
    // it is clear.
    let mut nobody = input.clone();
    nobody.link.slave.radio = None;
    let neither = evaluate(&nobody);
    let unread = scored(&neither, ch(5795, 40));
    share(unread.q, 1.0, 1.000);
    assert_eq!(unread.not_a_target.len(), 2);
    assert_eq!(unread.rank, None);
    figure(unread.required, 0.4, 0.40, 2);
    assert_eq!((neither.best, neither.decision), (None, Decision::Stay));

    // A master that can be read is judged by its own list, and a proposal
    // for it is not this recommendation.
    let mut readable = input.clone();
    readable.link.master.radio = Some(radio(list(), None));
    let read = evaluate(&readable);
    let target = scored(&read, ch(5795, 40));
    assert!(target.not_a_target.is_empty(), "{:?}", target.not_a_target);
    assert!(!target.master_unseen);
    assert!(
        !read
            .findings
            .iter()
            .any(|finding| finding.kind == FindingKind::MasterCannotBeAsked)
    );
}

#[test]
fn a_share_that_meets_its_threshold_on_paper_meets_it() {
    // T1's link achieving 0.9 of what it needs, under a policy whose ratio
    // the move clears: the clean channel's 1.000 gains exactly the 0.10 a
    // move needs. In floating point 1.0 - 0.9 lands a unit in the last
    // place under 0.1; held against it as it is, the move would fail the
    // threshold it meets.
    let mut input = t1();
    input.policy.min_ratio = 1.10;
    input.achieved = vec![vec![crate::Sample {
        down_bps: Some(360e6),
        up_bps: Some(324e6),
    }]];
    let outcome = evaluate(&input);
    assert_eq!(outcome.base, Some(0.9));
    let gain = outcome.gain.unwrap();
    assert!(gain < input.policy.min_gain, "the premise: {gain}");
    share(gain, 0.1, 0.100);
    assert_eq!(outcome.decision, Decision::Proposal, "{}", outcome.why);
}

#[test]
fn an_evening_is_one_day_wherever_the_machine_is() {
    // Three surveys at each end: two of one evening in New York, an hour
    // either side of midnight UTC (19:00 local), and one of the evening
    // before. Two evenings are two days; counted in UTC they would be three,
    // and the proposal would be held by nothing.
    let best = ch(5795, 40);
    let new_york = |hours_ago: i64, verdict: Option<Verdict>, end: End| EvidenceSurvey {
        utc_offset_s: -5 * 3600,
        ..t1_survey(end, hours_ago, true, verdict)
    };
    let mut input = t1_achieving();
    // The evaluation is made at 21:00 UTC: 20 hours ago is 01:00 UTC today,
    // 22 hours ago 23:00 UTC yesterday, 47 hours ago 22:00 UTC the day before.
    let two_evenings = |end: End| {
        vec![
            new_york(47, qualified(best), end),
            new_york(22, qualified(best), end),
            new_york(20, qualified(best), end),
        ]
    };
    input.link.master.surveys = two_evenings(End::Master);
    input.link.slave.surveys = two_evenings(End::Slave);
    let evenings = evaluate(&input);
    let row_5 = evenings
        .held_by
        .iter()
        .find(|held| held.starts_with("row 5"))
        .expect("held by row 5");
    assert!(
        row_5.contains("on 2 different days at the master and 2 different days at the slave"),
        "{row_5}"
    );
    // Its day begins at midnight there, 05:00 UTC, to the millisecond: the
    // last moment of one evening, the first of the next day and the last of
    // the evening before are three days.
    let mut to_the_moment = input.clone();
    for surveys in [
        &mut to_the_moment.link.master.surveys,
        &mut to_the_moment.link.slave.surveys,
    ] {
        let midnight = AT - 16 * HOUR;
        for (survey, at) in surveys
            .iter_mut()
            .zip([midnight - DAY - 1, midnight - 1, midnight])
        {
            survey.survey.started_at = at;
        }
    }
    assert!(!held_by_row(&evaluate(&to_the_moment).held_by, 5));

    // On a machine that keeps UTC the same three instants are three days.
    for survey in input
        .link
        .master
        .surveys
        .iter_mut()
        .chain(&mut input.link.slave.surveys)
    {
        survey.utc_offset_s = 0;
    }
    assert!(!held_by_row(&evaluate(&input).held_by, 5));
}

#[test]
fn a_busy_hour_that_shows_the_channel_occupied_takes_the_proposal_back() {
    // T8 (c): two nights find 5795/40 clean at the master, and the busy hour
    // finds a neighbour on it 55.7 % of the time. The worst per bin decides,
    // not the newest and not the mean: 0.030 is left of a gain of 0.420.
    let best = ch(5795, 40);
    let night = |hours_ago| t1_survey(End::Master, hours_ago, false, qualified(best));
    let mut busy = usage(
        "busy",
        End::Master,
        &[(5745, 20, -70.0, 60.0), (5795, 40, -70.0, 55.7)],
    );
    busy.started_at = AT - 60 * HOUR;
    let busy = EvidenceSurvey {
        verdict: qualified(best),
        ..fresh(busy)
    };
    let mut input = t1_achieving();
    input.link.master.surveys = vec![night(49), night(25)];
    assert_eq!(evaluate(&input).decision, Decision::Proposal);
    for at in 0..=2 {
        let mut surveys = vec![night(49), night(25)];
        surveys.insert(at, busy.clone());
        input.link.master.surveys = surveys;
        let observing = evaluate(&input);
        share(scored(&observing, best).q, 0.6101, 0.610);
        share(observing.gain.unwrap(), 0.0301, 0.030);
        assert_eq!(observing.decision, Decision::Stay);
        assert_eq!(
            observing.why,
            "5795/40 would gain 0.030 over 0.580, where a move needs 0.10 and 1.20 times the baseline"
        );
    }
}

#[test]
fn a_channel_in_use_nobody_watched_and_evidence_gone_old_hold_a_proposal() {
    let best = ch(5795, 40);
    let mut input = t1_achieving();
    let three_days = |end: End, last: i64| {
        vec![
            t1_survey(end, last + 48, false, qualified(best)),
            t1_survey(end, last + 24, false, qualified(best)),
            t1_survey(end, last, true, qualified(best)),
        ]
    };
    input.link.master.surveys = three_days(End::Master, 1);
    input.link.slave.surveys = three_days(End::Slave, 1);
    assert!(evaluate(&input).held_by.is_empty());

    // Row 6: the present channel was watched in its busy hours on two days
    // at one end, where three are needed at each.
    input.link.slave.passive_busy_days = 2;
    let unwatched = evaluate(&input);
    assert_eq!(unwatched.decision, Decision::Proposal);
    assert!(!unwatched.trial);
    assert_eq!(
        unwatched.held_by,
        vec![
            "row 6 (coverage): passive observations of 5755/40 in the busy hours on 3 days at the \
             master and 2 at the slave; 3 are needed at each end"
        ]
    );
    input.link.slave.passive_busy_days = 3;

    // Row 7: the newest survey at the slave is 72 hours old, then 73. A
    // neighbour who also optimises at night has moved by next week.
    input.link.slave.surveys = three_days(End::Slave, 72);
    assert!(evaluate(&input).held_by.is_empty(), "72 hours are not over");
    input.link.slave.surveys = three_days(End::Slave, 73);
    let held = evaluate(&input).held_by;
    assert!(
        held.iter().any(|held| held
            == "row 7 (fresh): the newest survey of 5795/40 at the slave is 73 hours old; a survey \
                of the slave the gain rests on is 5 days old"),
        "{held:?}"
    );
    // Five days old to the millisecond is five days old, and a millisecond
    // more is not: the first of three days, and what the gain rests on.
    input.link.slave.surveys = three_days(End::Slave, 1);
    input.link.slave.surveys[0].survey.started_at = AT - 5 * DAY;
    assert!(evaluate(&input).held_by.is_empty());
    input.link.slave.surveys[0].survey.started_at -= 1;
    let held = evaluate(&input).held_by;
    assert!(held_by_row(&held, 5) && held_by_row(&held, 7), "{held:?}");

    // A survey outside the five days still takes part in the worst per bin:
    // the gain rests on it, and says so. One that covered neither channel is
    // nothing the gain rests on.
    input.link.slave.surveys = three_days(End::Slave, 1);
    let mut old = t1_survey(End::Slave, 121, true, qualified(best));
    input.link.slave.surveys.push(old.clone());
    assert_eq!(
        evaluate(&input).held_by,
        vec!["row 7 (fresh): a survey of the slave the gain rests on is 5 days old"]
    );
    // Nor does it need to have covered the channel to move to: the gain is
    // over the present one, and rests on what was read there.
    let mut of_the_present = old.clone();
    of_the_present
        .survey
        .rows
        .retain(|row| (5735..5775).contains(&row.control_mhz));
    *input.link.slave.surveys.last_mut().unwrap() = of_the_present;
    assert_eq!(
        evaluate(&input).held_by,
        vec!["row 7 (fresh): a survey of the slave the gain rests on is 5 days old"]
    );
    old.survey.rows.retain(|row| row.control_mhz < 5600);
    *input.link.slave.surveys.last_mut().unwrap() = old;
    assert!(evaluate(&input).held_by.is_empty());
}

#[test]
fn a_survey_dated_after_the_evaluation_is_not_a_fresh_one() {
    // The machine's clock was ahead when the slave was surveyed, or the
    // machine has just started and does not know the date: how old such a
    // survey is nobody can say. Counted as taken this minute, every survey
    // ever made was a fresh one, on a day of its own.
    let best = ch(5795, 40);
    let taken = |end: End, hours_ago: [i64; 3]| {
        hours_ago
            .map(|ago| t1_survey(end, ago, true, qualified(best)))
            .to_vec()
    };
    let mut input = t1_achieving();
    input.link.master.surveys = taken(End::Master, [48, 24, 0]);
    input.link.slave.surveys = taken(End::Slave, [48, 24, 0]);
    assert!(evaluate(&input).held_by.is_empty(), "one is of this minute");
    let not_known = "row 7 (fresh): a survey of the slave the gain rests on is dated after this \
                     evaluation, and its age is not known";

    // Beside three whose ages are known it takes part in the worst per bin:
    // the gain rests on it, and says so.
    let ahead = t1_survey(End::Slave, -1, true, qualified(best));
    input.link.slave.surveys.push(ahead);
    assert_eq!(evaluate(&input).held_by, vec![not_known]);

    // Three of them on three days are no day of the last five.
    input.link.slave.surveys = taken(End::Slave, [-1, -25, -49]);
    let all_ahead = evaluate(&input);
    assert_eq!(all_ahead.decision, Decision::Proposal);
    assert_eq!(
        all_ahead.held_by,
        vec![
            "row 5 (persistence): surveys of 5795/40 that qualified on 3 different days at the master \
             and 0 different days at the slave within the last 5 days, where 3 different days are \
             needed at each end, one of them taken in the busy hours; none at the slave was",
            not_known,
        ]
    );
}

#[test]
fn a_proposal_for_a_link_whose_need_is_not_known_says_so() {
    let why = |need: NeedInput| {
        let mut input = t1();
        input.link.need = need;
        let outcome = evaluate(&input);
        assert_eq!(outcome.decision, Decision::Proposal);
        outcome.why
    };
    assert_eq!(
        why(NeedInput::default()),
        "5795/40 would gain 0.420 over 0.580; the link's need is not known, so the channels are \
         compared by what they could carry"
    );
    let committed = Some(360e6 * 0.5 * 0.7);
    assert_eq!(
        why(NeedInput {
            committed_down_bps: committed,
            ..NeedInput::default()
        }),
        "5795/40 would gain 0.420 over 0.580; what the uplink needs is not known, so its top rate \
         stands in for it"
    );
    assert_eq!(
        why(NeedInput {
            committed_up_bps: committed,
            ..NeedInput::default()
        }),
        "5795/40 would gain 0.420 over 0.580; what the downlink needs is not known, so its top \
         rate stands in for it"
    );
    assert_eq!(
        why(NeedInput {
            committed_down_bps: committed,
            committed_up_bps: committed,
            ..NeedInput::default()
        }),
        "5795/40 would gain 0.420 over 0.580"
    );
}

#[test]
fn a_busy_level_nobody_read_is_named_whatever_another_hour_measured() {
    // Two surveys of the master on 5795/40: at night a neighbour was measured
    // at -75 dBm, a tenth of the time; in the busy hour it was there for half
    // of it, and the survey printed no level. The stronger level is the
    // measured one and is what counts, and it does not say how strong the
    // neighbour was in the busy hour: the evaluation names the assumption.
    let mut input = t1_achieving();
    let night = usage(
        "night",
        End::Master,
        &[(5745, 20, -70.0, 60.0), (5795, 40, -75.0, 10.0)],
    );
    let mut evening = usage("evening", End::Master, &[(5795, 40, 0.0, 50.0)]);
    evening.rows.last_mut().unwrap().max_signal_dbm = None;
    let named = "busy level at the master on 5795/40".to_string();
    for surveys in [
        vec![fresh(night.clone()), fresh(evening.clone())],
        vec![fresh(evening), fresh(night)],
    ] {
        input.link.master.surveys = surveys;
        let outcome = evaluate(&input);
        let candidate = scored(&outcome, ch(5795, 40));
        assert_eq!(candidate.evidence.master, Class::Heard);
        assert_eq!(candidate.assumed, vec![named.clone()]);
        assert_eq!(candidate.ends.master.busy, 0.5);
        assert!(outcome.assumed.contains(&named));
        assert!(outcome.trial);
    }
}

#[test]
fn a_busy_level_nobody_read_beside_a_channel_is_named_as_well() {
    // Half of the time somebody is on 5825/20, edge to edge with 5795/40, and
    // the survey printed no level for him. Put 10 dB over the floor he is too
    // weak to count; at -50 dBm the busy half of the time would be his. Which
    // it is, nobody measured.
    let beside = |centre: u32, level: Option<f64>| {
        let mut input = t1_achieving();
        let mut survey = usage(
            "m",
            End::Master,
            &[(5745, 20, -70.0, 60.0), (centre, 20, 0.0, 50.0)],
        );
        survey.rows.last_mut().unwrap().max_signal_dbm = level;
        input.link.master.surveys = vec![fresh(survey)];
        evaluate(&input)
    };
    let strong = beside(5825, Some(-50.0));
    assert_eq!(scored(&strong, ch(5795, 40)).ends.master.busy, 0.5);
    assert!(scored(&strong, ch(5795, 40)).assumed.is_empty());

    let named = vec!["busy level at the master on 5795/40".to_string()];
    let unread = beside(5825, None);
    let candidate = scored(&unread, ch(5795, 40));
    assert_eq!(candidate.ends.master.busy, 0.0);
    assert_eq!(candidate.evidence.master, Class::Measured);
    assert_eq!(candidate.assumed, named);
    assert!(unread.trial);
    // The channel in use ends 40 MHz below him, where nothing leaks: what it
    // would give rests on no guess.
    assert!(scored(&unread, ch(5755, 40)).assumed.is_empty());

    // As far from both, he reaches neither, however strong he is.
    let far = beside(5865, None);
    assert!(scored(&far, ch(5795, 40)).assumed.is_empty());
    assert!(!far.trial);
}

#[test]
fn evidence_for_the_channel_in_use_is_asked_for_as_well() {
    // The master measured 5795/40, and only scanned the channel in use,
    // where it decoded a neighbour: the gain is the difference of a
    // measurement and of something heard, and the proposal is a trial.
    let mut input = t1_achieving();
    let mut measured = usage("m", End::Master, &[]);
    measured
        .rows
        .retain(|row| (5790..=5840).contains(&row.control_mhz) || row.control_mhz == 5780);
    let heard = scan(
        "m-scan",
        End::Master,
        &[5745, 5765],
        -92,
        ch(5755, 40),
        vec![network("4C:5E:0C:11:22:33", 5745, 20, -70)],
    );
    input.link.master.surveys = vec![fresh(measured), fresh(heard)];
    let outcome = evaluate(&input);
    assert_eq!(
        scored(&outcome, ch(5795, 40)).evidence.master,
        Class::Measured
    );
    assert_eq!(outcome.decision, Decision::Proposal);
    assert!(outcome.trial);
    let row_2 = outcome
        .held_by
        .iter()
        .find(|held| held.starts_with("row 2"))
        .expect("held by row 2");
    assert_eq!(
        row_2,
        "row 2 (measured): 5755/40 at the master: as if every network heard were always transmitting"
    );
}

#[test]
fn a_bottleneck_at_a_master_nobody_can_see_is_said_as_one_at_a_slave_is() {
    // T9a turned round: the slave clean, and the uplink, received at a
    // master nobody can ask, busy half the time. No channel can be shown to
    // serve it better.
    let mut input = link(ch(5755, 40), Vec::new(), vec![usage("s", End::Slave, &[])]);
    slave_only(
        &mut input,
        crate::Present {
            quiet_snr_db: 37.0,
            busy_snr_db: 11.0,
            busy: 0.5,
            width_mhz: 40,
        },
    );
    input.candidates = candidates(&[ch(5795, 40)]);
    let outcome = evaluate(&input);
    mbps(outcome.current.as_ref().unwrap().up_bps, 220.5, 220.5);
    assert_eq!(outcome.decision, Decision::Stay);
    assert_eq!(
        outcome.why,
        "the worse direction is received at the master, which has no survey"
    );
    let kinds: Vec<FindingKind> = outcome.findings.iter().map(|f| f.kind).collect();
    assert_eq!(kinds, vec![FindingKind::BlindBottleneck]);
    // The best channel is still named, with what it would gain: nothing.
    assert_eq!(outcome.best, Some(ch(5795, 40)));
    assert_eq!(outcome.gain, Some(0.0));
}

#[test]
fn a_bottleneck_nobody_can_see_is_short_of_its_need_and_no_better_than_the_other_direction() {
    let short = Present {
        quiet_snr_db: 37.0,
        busy_snr_db: 11.0,
        busy: 0.5,
        width_mhz: 40,
    };
    // -66.5 dBm for half of the time leaves an end that was surveyed 11.5 dB:
    // the modulation the unseen one has at 11, and the same rate.
    let as_short: &[(u32, u32, f64, f64)] = &[(5755, 40, -66.5, 50.0)];
    for unseen in [End::Master, End::Slave] {
        let found = |now: Present, heard: &[(u32, u32, f64, f64)]| {
            let mut input = if unseen == End::Slave {
                let master = vec![usage("m", End::Master, heard)];
                let mut input = link(ch(5755, 40), master, Vec::new());
                master_only(&mut input, now);
                input
            } else {
                let slave = vec![usage("s", End::Slave, heard)];
                let mut input = link(ch(5755, 40), Vec::new(), slave);
                slave_only(&mut input, now);
                input
            };
            input.candidates = candidates(&[ch(5795, 40)]);
            let outcome = evaluate(&input);
            let current = outcome.current.as_ref().unwrap();
            let mut findings = outcome.findings.iter();
            (
                (current.down_bps / 1e6, current.up_bps / 1e6),
                findings.any(|finding| finding.kind == FindingKind::BlindBottleneck),
            )
        };
        // Both directions as short as each other: nothing the seen end gains
        // makes the link any better.
        assert_eq!(found(short, as_short), ((220.5, 220.5), true), "{unseen:?}");
        // All the link needs both ways, and nothing is a bottleneck.
        assert_eq!(found(clean_now(), &[]), ((360.0, 360.0), false));
        // The short direction is the one that can be seen, and cured.
        assert!(!found(clean_now(), as_short).1);
    }
}

#[test]
fn a_gain_small_against_what_the_link_has_is_no_move() {
    // T1's link achieving 0.85: the clean channel would gain 0.150, over the
    // 0.10 a move needs, and is 1.176 times the baseline, under 1.20.
    let mut input = t1();
    input.achieved = achieving(0.85, 360e6);
    let outcome = evaluate(&input);
    share(outcome.gain.unwrap(), 0.15, 0.150);
    assert_eq!(outcome.decision, Decision::Stay);
    // At 0.83 it is 1.205 times.
    input.achieved = achieving(0.83, 360e6);
    assert_eq!(evaluate(&input).decision, Decision::Proposal);
}

#[test]
fn evidence_missing_at_one_end_holds_a_proposal_whichever_end_it_is() {
    let best = ch(5795, 40);
    let three_days = |end: End| {
        vec![
            t1_survey(end, 49, false, qualified(best)),
            t1_survey(end, 25, false, qualified(best)),
            t1_survey(end, 1, true, None),
        ]
    };
    for lacking in [End::Master, End::Slave] {
        let mut whole = t1_achieving();
        whole.link.master.surveys = three_days(End::Master);
        whole.link.slave.surveys = three_days(End::Slave);
        assert!(evaluate(&whole).held_by.is_empty());
        let held_without = |take: &dyn Fn(&mut EndInput)| {
            let mut input = whole.clone();
            take(match lacking {
                End::Master => &mut input.link.master,
                End::Slave => &mut input.link.slave,
            });
            let outcome = evaluate(&input);
            assert_eq!(outcome.decision, Decision::Proposal);
            outcome.held_by
        };
        let only_row = |held: Vec<String>, row: u8| {
            assert!(
                held.len() == 1 && held_by_row(&held, row),
                "row {row} at the {lacking:?}: {held:?}"
            );
        };
        // Row 5 and row 6 ask it of each end, not of the two together.
        only_row(held_without(&|end| drop(end.surveys.remove(0))), 5);
        only_row(held_without(&|end| end.passive_busy_days = 2), 6);

        // Row 7: an old survey of this end found a neighbour beside one of the
        // two channels, strong enough there to lend it its busy share. It is
        // not on the channel, and the figure rests on it all the same.
        for beside in [5725, 5825] {
            let held = held_without(&|end| {
                let mut old = t1_survey(lacking, 121, true, qualified(best));
                old.survey.rows = vec![crate::SurveyRow {
                    control_mhz: beside,
                    width_mhz: Some(20),
                    busy_pct: Some(5.0),
                    noise_floor_dbm: Some(-95.0),
                    max_signal_dbm: Some(-74.0),
                    ..crate::SurveyRow::default()
                }];
                end.surveys.push(old);
            });
            let end = match lacking {
                End::Master => "master",
                End::Slave => "slave",
            };
            assert_eq!(
                held,
                vec![format!(
                    "row 7 (fresh): a survey of the {end} the gain rests on is 5 days old"
                )],
                "{beside}"
            );
        }
    }
}

#[test]
fn the_worse_direction_is_worse_against_its_own_need() {
    // An end nobody surveyed receives 220.5 Mbit/s, and the other 360. What is
    // short is judged by what each direction needs, not by the rates alone.
    let short = Present {
        quiet_snr_db: 37.0,
        busy_snr_db: 11.0,
        busy: 0.5,
        width_mhz: 40,
    };
    // `unseen`, `seen`: what the two directions need, Mbit/s.
    let bottleneck = |end: End, unseen: f64, seen: f64, heard: &[(u32, u32, f64, f64)]| {
        let mut input = match end {
            End::Slave => link(
                ch(5755, 40),
                vec![usage("m", End::Master, heard)],
                Vec::new(),
            ),
            End::Master => link(
                ch(5755, 40),
                Vec::new(),
                vec![usage("s", End::Slave, heard)],
            ),
        };
        let (down, up) = match end {
            End::Slave => {
                master_only(&mut input, short);
                (unseen, seen)
            }
            End::Master => {
                slave_only(&mut input, short);
                (seen, unseen)
            }
        };
        let committed = |mbps: f64| Some(mbps * 1e6 * 0.5 * 0.7);
        input.link.need = NeedInput {
            committed_down_bps: committed(down),
            committed_up_bps: committed(up),
            downlink_share: Some(0.5),
            ..NeedInput::default()
        };
        let outcome = evaluate(&input);
        let found = outcome
            .findings
            .iter()
            .any(|finding| finding.kind == FindingKind::BlindBottleneck);
        (found, outcome.current.unwrap().q)
    };
    for end in [End::Master, End::Slave] {
        // 300 wanted and 220.5 given; the other way has all of its 100.
        let (found, q) = bottleneck(end, 300.0, 100.0, &[]);
        assert!(found, "{end:?}");
        share(q, 0.735, 0.735);
        // 200 wanted of it is less than it gives.
        let (found, q) = bottleneck(end, 200.0, 360.0, &[]);
        assert!(!found, "{end:?}");
        assert_eq!(q, 1.0);
        // Short of its need, and less short than the direction that can be
        // seen, which a better channel would cure.
        let drowned: &[(u32, u32, f64, f64)] = &[(5755, 40, -60.0, 90.0)];
        let (found, q) = bottleneck(end, 300.0, 300.0, drowned);
        assert!(!found, "{end:?}");
        assert!(q < 0.5, "{q}");
    }
}
