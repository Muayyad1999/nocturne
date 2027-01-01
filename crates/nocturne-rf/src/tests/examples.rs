//! The specification's worked examples ("The worked examples are the test
//! list"), each figure held to the independent reference and to what the
//! specification prints. The behaviours the specification names a test for
//! are in `candidates.rs` and `decide.rs`; these are the rest.

use super::fixtures::{
    MASTER_MAC, achieving, candidates, ch, figure, fresh, link, mbps, needing_it_all, network,
    scan, scored, share, usage,
};
use crate::{
    Class, Coupling, Decision, End, EngineInput, LinkInput, OtherLink, OwnRadio, evaluate,
};

/// T1 and T1a: a neighbour busy 60 % of the time on the master's channel,
/// and a clean channel beside it.
#[test]
fn a_neighbour_busy_on_the_current_channel_makes_a_clean_one_qualify() {
    let mut input = link(
        ch(5755, 40),
        vec![usage("m", End::Master, &[(5745, 20, -70.0, 60.0)])],
        vec![usage("s", End::Slave, &[])],
    );
    input.candidates = candidates(&[ch(5795, 40)]);
    let t1 = evaluate(&input);

    let current = scored(&t1, ch(5755, 40));
    mbps(current.down_bps, 360.0, 360.0);
    mbps(current.up_bps, 208.8, 208.8);
    share(current.q, 0.58, 0.580);
    share(current.a, 0.58, 0.580);
    let clean = scored(&t1, ch(5795, 40));
    mbps(clean.down_bps, 360.0, 360.0);
    mbps(clean.up_bps, 360.0, 360.0);
    share(clean.q, 1.0, 1.000);
    assert!(clean.not_a_target.is_empty(), "{:?}", clean.not_a_target);
    assert_eq!(clean.evidence.master, Class::Measured);

    // With what the link achieves unknown: the gain qualifies today.
    assert_eq!(t1.achieved, None);
    assert_eq!(t1.best, Some(ch(5795, 40)));
    share(t1.gain.unwrap(), 0.42, 0.420);
    assert_eq!(t1.decision, Decision::Proposal);

    // T1a: the link achieves 0.60 in its busy hours, better than the 0.580
    // the surveys predict, and that is the baseline.
    input.achieved = achieving(0.60, 360e6);
    let t1a = evaluate(&input);
    share(t1a.achieved.unwrap(), 0.60, 0.600);
    share(t1a.base.unwrap(), 0.60, 0.600);
    share(t1a.gain.unwrap(), 0.40, 0.400);
    assert_eq!(t1a.decision, Decision::Proposal);
}

/// T6: two of the operator's links with their masters on one mast. L1, on
/// 5745/20, is evaluated; L2, on 5785/20, couples -48 dBm into L1's master,
/// and L1 as much into L2's; they are not synchronised.
#[test]
fn a_move_beside_another_link_on_the_mast_pays_for_the_harm_it_does() {
    const L2_MAC: &str = "00:0C:42:CC:00:07";
    let l1 = || -> EngineInput {
        let mut input = link(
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
        input.candidates = candidates(&[ch(5765, 20), ch(5805, 20), ch(5825, 20)]);
        input
    };
    let l2 = || -> LinkInput {
        LinkInput {
            id: "link-2".to_string(),
            ..link(
                ch(5785, 20),
                vec![usage("l2-m", End::Master, &[])],
                vec![usage("l2-s", End::Slave, &[])],
            )
            .link
        }
    };

    // Without L2 in the model it picks 5765, beside L2.
    let alone = evaluate(&l1());
    for (channel, q) in [(5745, 0.615), (5765, 1.0), (5805, 0.925), (5825, 0.975)] {
        share(scored(&alone, ch(channel, 20)).q, q, q);
    }
    assert_eq!(alone.best, Some(ch(5765, 20)));

    // With L2: next to it, L1 would take 0.700 of L2's share and keep 0.300
    // of its own; far enough, nothing.
    let mut input = l1();
    input.link.master.own = vec![OwnRadio {
        name: "MAST/L2".to_string(),
        addresses: vec![L2_MAC.to_string()],
        channel: ch(5785, 20),
        coupled_dbm: Some(-48.0),
        synchronised: false,
    }];
    input.others = vec![OtherLink {
        link: l2(),
        couplings: vec![Coupling {
            end: End::Master,
            name: "MAST/L1".to_string(),
            addresses: vec![MASTER_MAC.to_string()],
            coupled_dbm: Some(-48.0),
            synchronised: false,
        }],
    }];
    let t6 = evaluate(&input);
    let current = scored(&t6, ch(5745, 20));
    share(current.a, 0.615, 0.615);
    assert_eq!(current.harm, 0.0);
    for beside in [ch(5765, 20), ch(5805, 20)] {
        let scored = scored(&t6, beside);
        share(scored.q, 0.3, 0.300);
        share(scored.harm, 0.7, 0.700);
        share(scored.a, -0.4, -0.400);
        figure(
            scored.ends.master.quiet_snr_db,
            12.991_302_201_542_373,
            13.0,
            1,
        );
        assert!(
            scored
                .not_a_target
                .contains(&"quiet SNR 13.0 dB at the master".to_string()),
            "{:?}",
            scored.not_a_target
        );
    }
    let far = scored(&t6, ch(5825, 20));
    share(far.q, 0.975, 0.975);
    assert_eq!(far.harm, 0.0);
    share(far.a, 0.975, 0.975);
    assert_eq!(far.evidence.master, Class::Measured);
    assert_eq!(t6.best, Some(ch(5825, 20)));
    share(t6.gain.unwrap(), 0.36, 0.360);
    mbps(far.up_bps, 169.0, 169.0);

    // L1 and L2 declared synchronised: the coupling drops, both ways, and
    // 5765/20 is right.
    input.link.master.own[0].synchronised = true;
    input.others[0].couplings[0].synchronised = true;
    let synchronised = evaluate(&input);
    let beside = scored(&synchronised, ch(5765, 20));
    share(beside.q, 1.0, 1.000);
    assert_eq!(beside.harm, 0.0);
    assert!(beside.not_a_target.is_empty(), "{:?}", beside.not_a_target);
    assert_eq!(synchronised.best, Some(ch(5765, 20)));
    assert_eq!(synchronised.decision, Decision::Proposal);
}

/// L1 on `from`/20 with 5765, 5745 and 5825 to go to, its surveys clean, and
/// its master on one mast with the masters of `others`.
fn on_the_mast(from: u32, others: Vec<OtherLink>) -> EngineInput {
    let mut input = link(
        ch(from, 20),
        vec![usage("m", End::Master, &[])],
        vec![usage("s", End::Slave, &[])],
    );
    input.candidates = candidates(&[ch(5745, 20), ch(5765, 20), ch(5825, 20)]);
    input.others = others;
    input
}

/// A clean link on 5785/20 whose master hears L1 at `coupled_dbm`.
fn beside(id: &str, coupled_dbm: Option<f64>) -> OtherLink {
    OtherLink {
        link: LinkInput {
            id: id.to_string(),
            need: needing_it_all(),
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
            addresses: vec![MASTER_MAC.to_string()],
            coupled_dbm,
            synchronised: false,
        }],
    }
}

#[test]
fn harm_is_added_over_the_neighbours_and_never_credited() {
    // Two neighbours lose 0.700 each: the harm is both.
    let two = vec![beside("link-2", Some(-48.0)), beside("link-3", Some(-48.0))];
    let both = evaluate(&on_the_mast(5745, two.clone()));
    let next_to_them = scored(&both, ch(5765, 20));
    share(next_to_them.harm, 1.4, 1.400);
    share(next_to_them.a, -0.4, -0.400);

    // From 5765/20, where it harms them today, a move away does them good.
    // That is no merit of the channel: the harm is 0, and `A` is no more than
    // what the channel gives this link.
    let away = evaluate(&on_the_mast(5765, two));
    let farther = scored(&away, ch(5745, 20));
    assert_eq!(farther.harm, 0.0);
    assert_eq!(farther.a, 1.0);
}

#[test]
fn a_neighbours_survey_that_heard_this_link_counts_it_once_and_where_it_goes() {
    // An end of L2 was scanned while L1 was on 5745/20 and decoded it at
    // -40 dBm. Left in L2's bins it would stay at 5745/20 wherever L1 goes,
    // and be counted beside L1's coupling: L2 would seem to have 0.675 of its
    // need now, and to lose 0.600 to L1 on 5765/20.
    for end in [End::Master, End::Slave] {
        let mut heard = beside("link-2", None);
        heard.couplings[0].end = end;
        // An address of its own: neither end of L2 has it for a peer.
        heard.couplings[0].addresses = vec!["00:0C:42:CC:00:01".to_string()];
        let receiver = match end {
            End::Master => &mut heard.link.master,
            End::Slave => &mut heard.link.slave,
        };
        receiver.surveys = vec![fresh(scan(
            "l2-scan",
            end,
            &[5745, 5765, 5785, 5805, 5825],
            -95,
            ch(5785, 20),
            vec![network("00-0c-42-cc-00-01", 5745, 20, -40)],
        ))];
        let outcome = evaluate(&on_the_mast(5745, vec![heard]));
        let next_to_it = scored(&outcome, ch(5765, 20));
        share(next_to_it.harm, 0.675, 0.675);
        // Its level was measured there: nothing stood in for it.
        assert!(next_to_it.assumed.is_empty(), "{:?}", next_to_it.assumed);
    }

    // Nobody measured how strong L2 receives L1, and no survey of it heard L1:
    // the default stands in, and the harm says so.
    let guessed = evaluate(&on_the_mast(5745, vec![beside("link-2", None)]));
    let next_to_it = scored(&guessed, ch(5765, 20));
    assert!(next_to_it.harm > 0.0);
    assert_eq!(
        next_to_it.assumed,
        vec!["coupling of MAST/L1 into link link-2"]
    );

    // A radio of L1's is left out of the bins of the end it is counted at, and
    // of no other. L2's master decoded L1's far radio on its own channel, 13 dB
    // under its slave, and L1 names that radio at L2's slave alone: L2 has
    // 0.300 of its need as things are, and 0.225 with L1's near radio on
    // 5765/20. Taken to be on a clean channel it would lose 0.700.
    let mut both_ends = beside("link-2", Some(-48.0));
    let far_radio = Coupling {
        end: End::Slave,
        name: "HILL/L1".to_string(),
        addresses: vec!["00:0C:42:CC:00:02".to_string()],
        coupled_dbm: Some(-110.0),
        synchronised: false,
    };
    both_ends.couplings.push(far_radio);
    both_ends.link.master.surveys = vec![fresh(scan(
        "l2-scan",
        End::Master,
        &[5745, 5765, 5785, 5805, 5825],
        -95,
        ch(5785, 20),
        vec![network("00:0C:42:CC:00:02", 5785, 20, -68)],
    ))];
    let outcome = evaluate(&on_the_mast(5745, vec![both_ends]));
    share(scored(&outcome, ch(5765, 20)).harm, 0.075, 0.075);

    // A coupling with no level a number could hold is named wherever L1
    // might go, because nothing shows that it does not reach.
    let unknown = on_the_mast(5745, vec![beside("link-2", Some(f64::NAN))]);
    let outcome = evaluate(&unknown);
    for candidate in [ch(5765, 20), ch(5825, 20)] {
        assert_eq!(
            scored(&outcome, candidate).assumed,
            vec!["the harm to link link-2: the coupling of MAST/L1 is not a finite figure"]
        );
    }
}

#[test]
fn another_link_reported_on_no_channel_is_named_and_never_laid_over_the_bins() {
    // T6's mast, L2 read as on a channel wider than any radio's, or on one its
    // own control channel is not in: a device's read says so, and the harm L1
    // would do it cannot be computed. Laid over the bins, the first would be on
    // every channel there is, and the second where it is not; it is named
    // instead, and L1 is scored without it.
    let mut input = link(
        ch(5745, 20),
        vec![usage("m", End::Master, &[(5745, 20, -73.0, 70.0)])],
        vec![usage("s", End::Slave, &[])],
    );
    input.candidates = candidates(&[ch(5765, 20)]);
    input.others = vec![OtherLink {
        link: LinkInput {
            id: "link-2".to_string(),
            ..link(
                crate::Channel::new(5785, u32::MAX, 0),
                vec![usage("l2-m", End::Master, &[])],
                vec![usage("l2-s", End::Slave, &[])],
            )
            .link
        },
        couplings: vec![Coupling {
            end: End::Master,
            name: "MAST/L1".to_string(),
            addresses: vec![MASTER_MAC.to_string()],
            coupled_dbm: Some(-48.0),
            synchronised: false,
        }],
    }];
    let held = |input: &EngineInput| {
        for (width, offset, why) in [
            (u32::MAX, 0, "4294967295 MHz wide"),
            (0, 0, "0 MHz wide"),
            (20, 40, "5785 MHz is no control channel of 5815-5835 MHz"),
        ] {
            let mut input = input.clone();
            input.others[0].link.current = crate::Channel::new(5785, width, offset);
            let outcome = evaluate(&input);
            let beside = scored(&outcome, ch(5765, 20));
            assert_eq!(beside.harm, 0.0);
            assert_eq!(
                beside.assumed,
                vec![format!(
                    "the harm to link link-2: its channel is not one: {why}"
                )]
            );
        }
    };
    // Its need not known, and no rate in its table for that width.
    held(&input);
    // Its need known: nothing but its channel stands between the bins and it.
    input.others[0].link.need.committed_down_bps = Some(20e6);
    input.others[0].link.need.committed_up_bps = Some(20e6);
    held(&input);
    // Where nothing of L1's counts at either end of it, L1 takes nothing from
    // it wherever it is.
    let mut apart = input.clone();
    apart.others[0].couplings[0].synchronised = true;
    let mut elsewhere = input.clone();
    elsewhere.others[0].couplings.clear();
    for input in [apart, elsewhere] {
        assert!(scored(&evaluate(&input), ch(5765, 20)).assumed.is_empty());
    }
}
