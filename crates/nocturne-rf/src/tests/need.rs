//! What a link needs, and what it achieves in its busy hours (N5, N6).

use super::fixtures::{candidates, ch, figure, link, share, usage};
use crate::{
    AirtimeFrom, Decision, End, EngineInput, NeedInput, NeedSource, Sample, evaluate, need,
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

    // A committed figure with no traffic history: the even split is an
    // assumption, and the evaluation names it.
    input.link.need = NeedInput {
        committed_down_bps: Some(50e6),
        ..NeedInput::default()
    };
    let committed = evaluate(&input);
    let need_down = committed.need.as_ref().unwrap();
    assert_eq!(need_down.airtime.from, AirtimeFrom::Assumed);
    assert_eq!(need_down.source, NeedSource::Committed);
    assert!(committed.assumed.contains(&"the airtime split".to_string()));
    // The uplink, with nothing committed and no traffic, is not known: the
    // top rate at the present width stands in for it.
    assert_eq!(need_down.up_bps, None);
    assert_eq!(need_down.used().unwrap().1, 360e6);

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

    // A sample that lacks a direction, or holds no finite rate, says nothing
    // of which direction was worse; an hour of such samples is no hour, and
    // with none the link's achievement is not known.
    let mut gaps = hour(4);
    gaps.push(Sample {
        down_bps: None,
        up_bps: Some(0.0),
    });
    gaps.push(Sample {
        down_bps: Some(f64::NAN),
        up_bps: Some(0.0),
    });
    input.achieved = vec![gaps];
    share(evaluate(&input).achieved.unwrap(), 0.58, 0.580);
    input.achieved = vec![vec![Sample::default(); 4]];
    assert_eq!(evaluate(&input).achieved, None);
}
