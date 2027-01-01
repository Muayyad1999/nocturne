//! What a link needs, and what it achieves in its busy hours (N5, N6).

use super::fixtures::{achieving, candidates, ch, figure, link, mbps, scored, share, usage};
use crate::{
    AirtimeFrom, Decision, End, EngineInput, NeedInput, NeedSource, Outcome, Sample, achieved,
    evaluate, need,
};

/// T1's link: a neighbour busy 60 % of the time on the master's channel.
fn t1() -> EngineInput {
    let mut input = link(
        ch(5755, 40),
        vec![usage("m", End::Master, &[(5745, 20, -70.0, 60.0)])],
        vec![usage("s", End::Slave, &[])],
    );
    input.candidates = candidates(&[ch(5795, 40)]);
    input
}

fn traffic(down_mbps: f64, up_mbps: f64) -> NeedInput {
    NeedInput {
        p95_down_bps: Some(down_mbps * 1e6),
        p95_up_bps: Some(up_mbps * 1e6),
        ..NeedInput::default()
    }
}

#[test]
fn the_airtime_is_split_by_the_traffic() {
    // N5: a backhaul carrying 100 Mbit/s down and 10 up at the 95th
    // percentile, nothing committed, no split reported by the device. By
    // its traffic the downlink has 0.9 of the airtime and the uplink 0.1
    // (held at the bounds): it needs 238.1 down and 214.3 up.
    let mut input = t1();
    input.link.need = traffic(100.0, 10.0);
    let n5 = evaluate(&input).need.expect("a need");
    assert_eq!(n5.airtime.from, AirtimeFrom::Traffic);
    assert_eq!((n5.airtime.down, n5.airtime.up), (0.9, 0.1));
    assert_eq!(n5.source, NeedSource::Traffic);
    figure(n5.down_bps.unwrap() / 1e6, 238.095_238_095_238_1, 238.1, 1);
    figure(n5.up_bps.unwrap() / 1e6, 214.285_714_285_714_29, 214.3, 1);
    // The other way round for a link that carries mostly uplink.
    input.link.need = traffic(10.0, 100.0);
    let uplink = evaluate(&input).need.unwrap();
    assert_eq!(uplink.airtime.from, AirtimeFrom::Traffic);
    assert_eq!((uplink.airtime.down, uplink.airtime.up), (0.1, 0.9));
    figure(
        uplink.down_bps.unwrap() / 1e6,
        214.285_714_285_714_29,
        214.3,
        1,
    );
    figure(
        uplink.up_bps.unwrap() / 1e6,
        238.095_238_095_238_1,
        238.1,
        1,
    );

    // Under a flat half it would need 428.6 down, and be recorded as short
    // while carrying everything asked of it.
    let flat = need(
        &NeedInput {
            downlink_share: Some(0.5),
            ..traffic(100.0, 10.0)
        },
        1.5,
        0.7,
        None,
    )
    .unwrap();
    assert_eq!(flat.airtime.from, AirtimeFrom::Device);
    figure(
        flat.down_bps.unwrap() / 1e6,
        428.571_428_571_428_57,
        428.6,
        1,
    );

    // 40 and 40: half each, 171.4 each way.
    input.link.need = traffic(40.0, 40.0);
    let even = evaluate(&input).need.unwrap();
    assert_eq!((even.airtime.down, even.airtime.up), (0.5, 0.5));
    figure(
        even.down_bps.unwrap() / 1e6,
        171.428_571_428_571_43,
        171.4,
        1,
    );
    figure(even.up_bps.unwrap() / 1e6, 171.428_571_428_571_43, 171.4, 1);

    // Committed and carried: the larger of the two, never both. 50 down
    // against 100 carried with its headroom, 90 up against 40.
    let larger = need(
        &NeedInput {
            committed_down_bps: Some(50e6),
            committed_up_bps: Some(90e6),
            ..traffic(100.0, 40.0)
        },
        1.5,
        0.7,
        None,
    )
    .unwrap();
    figure(larger.down_bps.unwrap() / 1e6, 300.0, 300.0, 1);
    figure(larger.up_bps.unwrap() / 1e6, 450.0, 450.0, 1);
    assert_eq!(larger.source, NeedSource::Committed);

    // A committed figure with no traffic history: the even split is an
    // assumption, and the evaluation names it.
    input.link.need = NeedInput {
        committed_down_bps: Some(50e6),
        ..NeedInput::default()
    };
    let committed = evaluate(&input);
    let need_down = committed.need.as_ref().unwrap();
    assert_eq!(need_down.airtime.from, AirtimeFrom::Assumed);
    assert_eq!((need_down.airtime.down, need_down.airtime.up), (0.5, 0.5));
    figure(
        need_down.down_bps.unwrap() / 1e6,
        142.857_142_857_142_86,
        142.9,
        1,
    );
    assert_eq!(need_down.source, NeedSource::Committed);
    assert!(committed.assumed.contains(&"the airtime split".to_string()));
    // The uplink, with nothing committed and no traffic, is not known: the
    // top rate at the present width stands in for it.
    assert_eq!(need_down.up_bps, None);
    assert_eq!(need_down.used().unwrap().1, 360e6);
    // A history of one direction alone is a need from traffic, and no split
    // can be read from it.
    for (one, other) in [(true, false), (false, true)] {
        input.link.need = NeedInput {
            p95_down_bps: one.then_some(40e6),
            p95_up_bps: other.then_some(40e6),
            ..NeedInput::default()
        };
        let half = evaluate(&input);
        let formed = half.need.as_ref().unwrap();
        assert_eq!(formed.source, NeedSource::Traffic);
        assert_eq!(formed.airtime.from, AirtimeFrom::Assumed);
        assert_eq!(
            (formed.down_bps.is_some(), formed.up_bps.is_some()),
            (one, other)
        );
        assert!(half.assumed.contains(&"the airtime split".to_string()));
    }

    // Nothing committed and no traffic at all: the need is not known, the
    // score prefers capacity, and no split was assumed for it.
    input.link.need = NeedInput::default();
    let unknown = evaluate(&input);
    let need_unknown = unknown.need.as_ref().unwrap();
    assert_eq!(need_unknown.source, NeedSource::Unknown);
    assert_eq!(need_unknown.used(), Some((360e6, 360e6)));
    assert!(!unknown.assumed.contains(&"the airtime split".to_string()));
}

#[test]
fn what_a_link_achieves_is_a_mean_within_the_hour() {
    // N6: T1's link through one busy hour, the downlink at 360 throughout,
    // the uplink at 360 in 40 % of the samples and at 108 in 60 %.
    let sample = |up_mbps: f64| Sample {
        down_bps: Some(360e6),
        up_bps: Some(up_mbps * 1e6),
    };
    let hour = |at_top: usize| -> Vec<Sample> {
        (0..10)
            .map(|i| sample(if i < at_top { 360.0 } else { 108.0 }))
            .collect()
    };
    let mut input = t1();
    input.achieved = vec![hour(4)];
    let mean = evaluate(&input);
    // The mean of the capped shares is 0.580, which is what the score
    // predicts for T1: row 4 holds. The median modulation would say 0.300,
    // and row 4 would fail on perfect evidence.
    share(mean.achieved.unwrap(), 0.58, 0.580);
    assert!(
        !mean.held_by.iter().any(|row| row.starts_with("row 4")),
        "{:?}",
        mean.held_by
    );

    // The other way round, degraded for 40 % of the hour: 0.720 by the
    // mean, where the median would call the link sufficient and keep it.
    input.achieved = vec![hour(6)];
    let degraded = evaluate(&input);
    share(degraded.achieved.unwrap(), 0.72, 0.720);
    assert_eq!(degraded.decision, Decision::Proposal);

    // Over several hours, the median of the hours' means; over an even
    // count, the mean of the middle two.
    input.achieved = vec![hour(2), hour(6), hour(10)];
    share(evaluate(&input).achieved.unwrap(), 0.72, 0.720);
    input.achieved = vec![hour(0), hour(10)];
    share(evaluate(&input).achieved.unwrap(), 0.65, 0.650);
    input.achieved = vec![hour(9), hour(0), hour(10), hour(2), hour(6)];
    share(evaluate(&input).achieved.unwrap(), 0.72, 0.720);

    // A sample that lacks a direction, or holds no finite rate, says nothing
    // of which direction was worse; an hour of such samples is no hour, and
    // with none the link's achievement is not known.
    let mut gaps = hour(4);
    gaps.push(Sample {
        down_bps: None,
        up_bps: Some(0.0),
    });
    gaps.push(Sample {
        down_bps: Some(0.0),
        up_bps: None,
    });
    gaps.push(Sample {
        down_bps: Some(f64::NAN),
        up_bps: Some(0.0),
    });
    for (down, up) in [
        (f64::INFINITY, 0.0),
        (-1.0, 0.0),
        (0.0, f64::INFINITY),
        (0.0, -1.0),
    ] {
        gaps.push(Sample {
            down_bps: Some(down),
            up_bps: Some(up),
        });
    }
    input.achieved = vec![gaps];
    share(evaluate(&input).achieved.unwrap(), 0.58, 0.580);
    input.achieved = vec![vec![Sample::default(); 4]];
    assert_eq!(evaluate(&input).achieved, None);

    // A rate of nothing is a rate: a minute in which either direction had
    // none counts as one in which the link achieved nothing.
    for (down, up) in [(0.0, 360e6), (360e6, 0.0)] {
        let mut stalls = hour(10);
        stalls.extend(vec![
            Sample {
                down_bps: Some(down),
                up_bps: Some(up),
            };
            10
        ]);
        input.achieved = vec![stalls];
        share(evaluate(&input).achieved.unwrap(), 0.5, 0.500);
    }
    // And there is no share of a need that is no need.
    for no_need in [f64::NAN, f64::INFINITY, -1.0] {
        assert_eq!(achieved(&[hour(10)], no_need, 1e6), None, "{no_need}");
        assert_eq!(achieved(&[hour(10)], 1e6, no_need), None, "{no_need}");
    }
}

#[test]
fn only_nothing_is_nothing_however_little_a_figure_is() {
    // Figures of under a bit a second, which no link has: they hold the edge
    // between a direction that needs nothing and one that needs something.
    let form = |input: &NeedInput, top: f64| need(input, 1.5, 0.7, Some(top)).unwrap();
    let quarter = NeedInput {
        committed_down_bps: Some(0.25),
        committed_up_bps: Some(0.25),
        ..NeedInput::default()
    };
    let committed = form(&quarter, 0.5);
    assert_eq!(committed.source, NeedSource::Committed);
    let (down, up) = committed.used().unwrap();
    figure(down, 0.714_285_714_285_714_3, 0.7, 1);
    figure(up, 0.714_285_714_285_714_3, 0.7, 1);
    assert!(committed.split_assumed());
    let half_of_it = Sample {
        down_bps: Some(down / 2.0),
        up_bps: Some(up),
    };
    assert_eq!(achieved(&[vec![half_of_it]], down, up), Some(0.5));

    assert_eq!(
        form(&traffic(0.000_000_3, 0.000_000_1), 0.5).airtime.from,
        AirtimeFrom::Traffic
    );
    // A top rate stands in for an unknown need whatever it is, unless it is
    // none.
    let unknown = NeedInput::default();
    assert_eq!(form(&unknown, 0.5).used(), Some((0.5, 0.5)));
    assert_eq!(form(&unknown, 0.0).used(), None);
}

#[test]
fn a_direction_known_to_carry_nothing_needs_nothing_and_is_not_an_unknown_need() {
    // T1's link, whose uplink is the busy direction, carrying 100 Mbit/s down
    // and nothing up: seven days of history say so. Its uplink needs nothing
    // and has it; held against the top rate, as an unknown need is, the link
    // would be judged by the direction nobody uses, and moved for it.
    let mut input = t1();
    input.link.need = traffic(100.0, 0.0);
    let one_way = evaluate(&input);
    let formed = one_way.need.as_ref().unwrap();
    assert_eq!(formed.up_bps, Some(0.0));
    assert_eq!(formed.source, NeedSource::Traffic);
    figure(
        formed.down_bps.unwrap() / 1e6,
        238.095_238_095_238_1,
        238.1,
        1,
    );
    let current = scored(&one_way, ch(5755, 40));
    mbps(current.up_bps, 208.8, 208.8);
    assert_eq!(current.q, 1.0);
    assert_eq!(one_way.decision, Decision::Stay);
    // One bit a second needs as good as nothing, and is judged the same.
    input.link.need = traffic(100.0, 0.000_001);
    assert_eq!(evaluate(&input).current.unwrap().q, 1.0);
    // What it achieves is judged by the direction it uses.
    let hours = achieving(0.0, formed.down_bps.unwrap());
    assert_eq!(achieved(&hours, formed.down_bps.unwrap(), 0.0), Some(1.0));

    // Nothing in either direction: nothing to gain anywhere, and no split of
    // the airtime was assumed for it.
    input.link.need = traffic(0.0, 0.0);
    let idle = evaluate(&input);
    assert_eq!(idle.need.as_ref().unwrap().used(), Some((0.0, 0.0)));
    assert_eq!(idle.current.as_ref().unwrap().q, 1.0);
    assert_eq!(idle.gain, Some(0.0));
    assert!(idle.assumed.is_empty(), "{:?}", idle.assumed);

    // A commitment to nothing, with no history, says nothing of what the
    // link needs.
    input.link.need = NeedInput {
        committed_down_bps: Some(0.0),
        committed_up_bps: Some(0.0),
        ..NeedInput::default()
    };
    let unknown = evaluate(&input).need.unwrap();
    assert_eq!((unknown.down_bps, unknown.up_bps), (None, None));
    assert_eq!(unknown.source, NeedSource::Unknown);
}

#[test]
fn a_need_beyond_every_number_is_refused_and_an_ht_band_stands_in_with_its_own_top() {
    // A committed figure that overflows on the way: an infinite need would
    // make every channel worth nothing, and the best of nothing the lowest
    // frequency.
    let mut input = t1();
    input.link.need = NeedInput {
        committed_down_bps: Some(1e308),
        downlink_share: Some(0.01),
        ..NeedInput::default()
    };
    let outcome = evaluate(&input);
    assert_eq!(
        outcome.why,
        "the need cannot be formed: the downlink need is not a finite figure"
    );
    assert_eq!((outcome.current, outcome.best), (None, None));
    assert_eq!(outcome.not_scored.len(), 2);
    input.link.need = traffic(-1.0, 10.0);
    assert_eq!(
        evaluate(&input).why,
        "the need cannot be formed: the downlink traffic figure is not a finite number of zero or \
         more"
    );

    // A symbol that takes next to no time: every rate of the table is beyond
    // every number. No channel is scored, and no figure of the answer is one
    // that a stored document would lose.
    for wanted in [NeedInput::default(), traffic(10.0, 10.0)] {
        let mut input = t1();
        input.link.need = wanted;
        input.link.rates.tsym_us = 1e-300;
        let overflown = evaluate(&input);
        assert_eq!((&overflown.current, &overflown.best), (&None, &None));
        assert_eq!(overflown.need.as_ref().unwrap().ref_bps, None);
        let stored = serde_json::to_string(&overflown).unwrap();
        assert_eq!(serde_json::from_str::<Outcome>(&stored).unwrap(), overflown);
    }

    // A split a device cannot have reported.
    for downlink_share in [0.0, 1.0, 1.5, -0.2] {
        input.link.need = NeedInput {
            downlink_share: Some(downlink_share),
            ..traffic(10.0, 10.0)
        };
        assert_eq!(
            evaluate(&input).why,
            "the need cannot be formed: the device's airtime split is not a share between 0 and 1"
        );
    }

    // A band whose table is `ht` stops at index 7: two streams carry 270
    // Mbit/s at 40 MHz at most, and that is what stands in for an unknown need.
    input.link.need = NeedInput::default();
    input.link.rates.snr_req_db.truncate(8);
    input.link.rates.bits.truncate(8);
    let ht = evaluate(&input);
    assert_eq!(ht.need.as_ref().unwrap().used(), Some((270e6, 270e6)));
    mbps(scored(&ht, ch(5795, 40)).up_bps, 270.0, 270.0);
}

#[test]
fn what_each_direction_needs_is_its_own() {
    // A history of uplink alone: the split is the traffic's, held at its
    // bounds, and the downlink is known to need nothing.
    let form = |input: &NeedInput| need(input, 1.5, 0.7, Some(360e6));
    let up_only = form(&traffic(0.0, 10.0)).unwrap();
    assert_eq!(up_only.airtime.from, AirtimeFrom::Traffic);
    assert_eq!((up_only.airtime.down, up_only.airtime.up), (0.1, 0.9));
    assert_eq!(up_only.down_bps, Some(0.0));
    // One commitment, in either direction, is a commitment.
    for (down, up) in [(Some(50e6), None), (None, Some(50e6))] {
        let committed = form(&NeedInput {
            committed_down_bps: down,
            committed_up_bps: up,
            ..traffic(10.0, 10.0)
        });
        assert_eq!(committed.unwrap().source, NeedSource::Committed);
    }
    // Each is used for its own direction, and the one that is not known has
    // the top rate.
    let both = form(&traffic(100.0, 10.0)).unwrap();
    assert_eq!(both.used(), both.down_bps.zip(both.up_bps));
    assert_ne!(both.down_bps, both.up_bps);

    // The figure that is not one is the one that is named.
    let faults: [(&str, fn(&mut NeedInput)); 4] = [
        ("committed downlink", |i| {
            i.committed_down_bps = Some(f64::NAN)
        }),
        ("committed uplink", |i| i.committed_up_bps = Some(f64::NAN)),
        ("downlink traffic", |i| i.p95_down_bps = Some(f64::NAN)),
        ("uplink traffic", |i| i.p95_up_bps = Some(f64::NAN)),
    ];
    for (name, spoil) in faults {
        let mut input = traffic(10.0, 10.0);
        spoil(&mut input);
        assert_eq!(
            form(&input).unwrap_err(),
            format!("the {name} figure is not a finite number of zero or more")
        );
    }

    // Half of what the downlink needs, all of what the uplink does: the link
    // achieves a half, and it is not the other way round.
    let hour = vec![vec![Sample {
        down_bps: Some(50e6),
        up_bps: Some(50e6),
    }]];
    assert_eq!(achieved(&hour, 100e6, 50e6), Some(0.5));
    assert_eq!(achieved(&hour, 50e6, 100e6), Some(0.5));
    assert_eq!(achieved(&hour, 50e6, 50e6), Some(1.0));
}
