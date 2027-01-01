//! What a stored evaluation relies on: that the same input gives the same
//! bits wherever and in whatever order it is computed, and that no figure
//! that is not a number ever leaves the engine.

use super::fixtures::{
    achieving, candidates, ch, clean_now, facts, fresh, link, network, scan, scored, usage,
};
use crate::{
    Coupling, End, EngineInput, LinkInput, NeedInput, OtherLink, Outcome, OwnRadio, Present,
    Sample, evaluate,
};

fn own(name: &str, centre: u32, coupled_dbm: f64) -> OwnRadio {
    OwnRadio {
        name: name.to_string(),
        addresses: Vec::new(),
        channel: ch(centre, 20),
        coupled_dbm: Some(coupled_dbm),
        synchronised: false,
    }
}

/// T6's mast with levels off the round figures and a third radio on it: a
/// sum of eight bins, their neighbours and two more powers.
fn mast() -> EngineInput {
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
    input.link.master.signal_dbm = Some(-55.3);
    input.link.master.own = vec![own("MAST/L2", 5785, -48.3), own("MAST/L4", 5825, -70.7)];
    input.candidates = candidates(&[ch(5765, 20), ch(5825, 20)]);
    input
}

/// The bits were worked out apart from this crate, with a second program
/// that does the same additions, multiplications and divisions in the same
/// order on the same doubles. A change of one unit in the last place, from a
/// sum taken in another order as much as from another library's logarithm,
/// would make a proposal stored by one Nocturne disagree with the same
/// proposal recomputed by the next.
#[test]
fn a_score_gives_the_same_bits_on_every_platform() {
    let outcome = evaluate(&mast());
    for (channel, quiet, busy, rate, q) in [
        (
            ch(5745, 20),
            0x4040_13d3_fb92_3680_u64,
            0x4031_92c8_65cc_f434_u64,
            0x4199_6a59_0000_0000_u64,
            0x3fe3_ae14_7ae1_47ae_u64,
        ),
        (
            ch(5765, 20),
            0x4029_fb3a_83ce_3888,
            0x4029_f6d5_b9f8_0028,
            0x4188_cba8_0000_0000,
            0x3fd3_3333_3333_3333,
        ),
        (
            ch(5825, 20),
            0x402e_9e58_aec0_2020,
            0x402d_b21b_6848_cf18,
            0x4188_cba8_0000_0000,
            0x3fd3_3333_3333_3333,
        ),
    ] {
        let scored = scored(&outcome, channel);
        let master = &scored.ends.master;
        assert_eq!(
            [
                master.quiet_snr_db.to_bits(),
                master.busy_snr_db.to_bits(),
                master.rate_bps.to_bits(),
                scored.q.to_bits()
            ],
            [quiet, busy, rate, q],
            "{channel}: {master:?}, q {}",
            scored.q
        );
    }

    // A 40 MHz channel whose halves are unlike: added from the top down, its
    // bins come out four units in the last place higher, and the rate written
    // as `quiet + busy * (rate - quiet)` one lower.
    let mut halves = link(
        ch(5755, 40),
        vec![usage(
            "m",
            End::Master,
            &[(5745, 20, -73.0, 55.9), (5765, 20, -86.2, 10.0)],
        )],
        vec![usage("s", End::Slave, &[])],
    );
    halves.link.master.signal_dbm = Some(-57.9);
    let outcome = evaluate(&halves);
    let master = &outcome.current.as_ref().unwrap().ends.master;
    assert_eq!(
        [
            master.quiet_snr_db.to_bits(),
            master.busy_snr_db.to_bits(),
            master.rate_bps.to_bits()
        ],
        [
            0x4041_08d8_45e7_6c35,
            0x402d_cb15_16bb_20bc,
            0x41aa_1f60_c000_0001
        ],
        "{master:?}"
    );

    // A blind end beside the operator's radio, and on a channel twice as
    // wide.
    let mut blind = mast();
    blind.link.master.surveys.clear();
    blind.link.master.own.truncate(1);
    blind.link.master.present = Some(Present {
        quiet_snr_db: 40.1,
        busy_snr_db: 33.3,
        busy: 0.25,
        width_mhz: 20,
    });
    blind.candidates = candidates(&[ch(5765, 20), ch(5535, 40)]);
    let outcome = evaluate(&blind);
    let beside = &scored(&outcome, ch(5765, 20)).ends.master;
    assert_eq!(beside.quiet_snr_db.to_bits(), 0x402a_11f9_009f_3ae0);
    assert_eq!(beside.busy_snr_db.to_bits(), 0x402a_017c_11ad_0768);
    let wider = &scored(&outcome, ch(5535, 40)).ends.master;
    assert_eq!(wider.quiet_snr_db.to_bits(), 0x4042_8b7b_4a80_5745);
}

/// A link that uses every part of the input: surveys of the three kinds at
/// one end, an end never surveyed, the operator's radios at both, a
/// neighbour at the mast, traffic, a power list and a busy hour.
fn everything() -> EngineInput {
    let mut input = mast();
    input.link.master.surveys.push(fresh(scan(
        "m-scan",
        End::Master,
        &[5745, 5765, 5785, 5805, 5825],
        -95,
        ch(5745, 20),
        vec![network("4C:5E:0C:11:22:33", 5825, 20, -77)],
    )));
    let mut spectrum = usage("m-spectrum", End::Master, &[]);
    spectrum.measures = crate::Measures::Spectrum;
    for row in &mut spectrum.rows {
        row.avg_dbm = Some(-101.0);
        row.peak_dbm = Some(-90.0);
    }
    input.link.master.surveys.push(fresh(spectrum));
    input.link.slave.surveys.clear();
    input.link.slave.present = Some(Present {
        width_mhz: 20,
        ..clean_now()
    });
    input.link.slave.own = vec![own("HILL/L7", 5805, -60.0)];
    input.link.need = NeedInput {
        committed_down_bps: Some(20e6),
        committed_up_bps: Some(20e6),
        p95_down_bps: Some(30e6),
        p95_up_bps: Some(10e6),
        downlink_share: Some(0.6),
    };
    input.achieved = achieving(0.7, 60e6);
    let mut neighbour = link(
        ch(5785, 20),
        vec![usage("l2-m", End::Master, &[])],
        vec![usage("l2-s", End::Slave, &[])],
    )
    .link;
    neighbour.id = "link-2".to_string();
    neighbour.slave.surveys.clear();
    neighbour.slave.present = input.link.slave.present;
    input.others = vec![OtherLink {
        link: LinkInput {
            need: input.link.need.clone(),
            ..neighbour
        },
        couplings: vec![Coupling {
            end: End::Master,
            name: "MAST/L1".to_string(),
            addresses: Vec::new(),
            coupled_dbm: Some(-48.0),
            synchronised: false,
        }],
    }];
    input
}

/// Every figure of the answer.
fn figures(outcome: &Outcome) -> Vec<f64> {
    let mut all: Vec<f64> = [
        outcome.achieved,
        outcome.base,
        outcome.gain,
        outcome.required,
    ]
    .into_iter()
    .flatten()
    .collect();
    if let Some(need) = &outcome.need {
        all.extend([need.down_bps, need.up_bps].into_iter().flatten());
        all.extend([need.airtime.down, need.airtime.up]);
    }
    for scored in outcome.current.iter().chain(&outcome.candidates) {
        all.extend([
            scored.down_bps,
            scored.up_bps,
            scored.q,
            scored.harm,
            scored.a,
            scored.k_dfs,
            scored.required,
        ]);
        all.extend(scored.gain);
        for end in [&scored.ends.master, &scored.ends.slave] {
            all.extend([end.quiet_snr_db, end.busy_snr_db, end.busy, end.rate_bps]);
            all.extend(end.signal_dbm);
        }
    }
    all
}

#[test]
fn no_figure_that_is_not_a_number_ever_leaves_the_engine() {
    type Put = fn(&mut EngineInput, f64);
    // Every figure an input carries, one at a time.
    let places: &[(&str, Put)] = &[
        ("signal", |i, x| i.link.master.signal_dbm = Some(x)),
        ("signal at the blind end", |i, x| {
            i.link.slave.signal_dbm = Some(x)
        }),
        ("quiet SNR now", |i, x| {
            i.link.slave.present.as_mut().unwrap().quiet_snr_db = x
        }),
        ("busy SNR now", |i, x| {
            i.link.slave.present.as_mut().unwrap().busy_snr_db = x
        }),
        ("busy fraction now", |i, x| {
            i.link.slave.present.as_mut().unwrap().busy = x
        }),
        ("coupling", |i, x| {
            i.link.master.own[0].coupled_dbm = Some(x)
        }),
        ("coupling at the blind end", |i, x| {
            i.link.slave.own[0].coupled_dbm = Some(x)
        }),
        ("coupling into the neighbour", |i, x| {
            i.others[0].couplings[0].coupled_dbm = Some(x)
        }),
        ("the neighbour's signal", |i, x| {
            i.others[0].link.master.signal_dbm = Some(x)
        }),
        ("the neighbour's SNR now", |i, x| {
            i.others[0].link.slave.present.as_mut().unwrap().busy_snr_db = x
        }),
        ("the neighbour's need", |i, x| {
            i.others[0].link.need.committed_up_bps = Some(x)
        }),
        ("the neighbour's table", |i, x| {
            i.others[0].link.rates.bits[9] = x
        }),
        ("the neighbour's symbol", |i, x| {
            i.others[0].link.rates.tsym_us = x
        }),
        ("a survey's floor", |i, x| {
            for row in &mut i.link.master.surveys[0].survey.rows {
                row.noise_floor_dbm = Some(x);
            }
        }),
        ("a survey's busy share", |i, x| {
            i.link.master.surveys[0].survey.rows[14].busy_pct = Some(x)
        }),
        ("a survey's level", |i, x| {
            for row in &mut i.link.master.surveys[0].survey.rows {
                row.max_signal_dbm = Some(x);
            }
        }),
        ("a spectrum's average", |i, x| {
            for row in &mut i.link.master.surveys[2].survey.rows {
                row.avg_dbm = Some(x);
            }
        }),
        ("a spectrum's peak", |i, x| {
            for row in &mut i.link.master.surveys[2].survey.rows {
                row.peak_dbm = Some(x);
            }
        }),
        ("committed", |i, x| i.link.need.committed_down_bps = Some(x)),
        ("traffic", |i, x| i.link.need.p95_up_bps = Some(x)),
        ("split", |i, x| i.link.need.downlink_share = Some(x)),
        ("a requirement", |i, x| i.link.rates.snr_req_db[0] = x),
        ("a bit count", |i, x| i.link.rates.bits[9] = x),
        ("the symbol", |i, x| i.link.rates.tsym_us = x),
        ("a sample", |i, x| {
            i.achieved[0].push(Sample {
                down_bps: Some(x),
                up_bps: Some(x),
            })
        }),
        ("headroom", |i, x| i.policy.headroom = x),
        ("mac_efficiency", |i, x| i.policy.mac_efficiency = x),
        ("fade_margin_db", |i, x| i.policy.fade_margin_db = x),
        ("own_coupled_dbm", |i, x| {
            i.link.master.own[0].coupled_dbm = None;
            i.policy.own_coupled_dbm = x;
        }),
        ("min_gain", |i, x| i.policy.min_gain = x),
        ("min_ratio", |i, x| i.policy.min_ratio = x),
        ("sufficient", |i, x| i.policy.sufficient = x),
        ("explained_within", |i, x| i.policy.explained_within = x),
        ("quiet_bin_dbm", |i, x| {
            for row in &mut i.link.master.surveys[0].survey.rows {
                row.noise_floor_dbm = None;
            }
            i.policy.bins.quiet_bin_dbm = x;
        }),
        ("assumed_busy", |i, x| i.policy.bins.assumed_busy = x),
        ("assumed_level_db", |i, x| {
            i.policy.bins.assumed_level_db = x
        }),
        ("leak", |i, x| i.policy.leak[0].db = x),
    ];
    let base = evaluate(&everything());
    assert_eq!(base.candidates.len(), 2, "{:?}", base.not_scored);
    assert!(scored(&base, ch(5765, 20)).harm > 0.0);
    let odd = [
        f64::NAN,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::MAX,
        f64::MIN,
        f64::MIN_POSITIVE,
        -1.0,
        0.0,
    ];
    for (what, put) in places {
        for x in odd {
            let mut input = everything();
            put(&mut input, x);
            let outcome = evaluate(&input);
            assert!(
                figures(&outcome).iter().all(|figure| figure.is_finite()),
                "{what} = {x}: {outcome:?}"
            );
            assert!(
                !figures(&outcome)
                    .iter()
                    .any(|figure| figure.to_bits() == (-0.0f64).to_bits()),
                "{what} = {x} gives a minus zero: {outcome:?}"
            );
            // Whatever is left out is named, and never scored as nothing.
            let answered = outcome.candidates.len()
                + outcome.not_scored.len()
                + usize::from(outcome.current.is_some());
            assert_eq!(answered, 3, "{what} = {x}");
            assert!(outcome.not_scored.iter().all(|not| !not.reason.is_empty()));
        }
    }
}

#[test]
fn the_answer_does_not_depend_on_the_order_of_a_surveys_rows_and_networks() {
    // The bins of one survey are worst per bin too, and so are the places a
    // wide network could sit: read in any order they are the same bins.
    let mut input = everything();
    let strangers = [
        network("4C:5E:0C:11:22:33", 5825, 20, -77),
        network("4C:5E:0C:11:22:44", 5755, 40, -81),
        crate::SurveyNetwork {
            offset_mhz: None,
            signal_dbm: None,
            ..network("4C:5E:0C:11:22:55", 5805, 40, -70)
        },
    ];
    input.link.master.surveys[1].survey.networks = strangers.to_vec();
    input.others[0].couplings.push(Coupling {
        end: End::Master,
        name: "MAST/L1-spare".to_string(),
        addresses: Vec::new(),
        coupled_dbm: Some(-63.4),
        synchronised: false,
    });
    input.others[0].link.master.own = vec![own("MAST/L9", 5825, -61.2)];
    // Two more neighbours with the same id on the same channel, each harmed
    // by another amount: nothing in them says which of the three comes first.
    for coupled_dbm in [-57.3, -61.9] {
        let mut twin = input.others[0].clone();
        twin.couplings[0].coupled_dbm = Some(coupled_dbm);
        twin.link.need.committed_up_bps = Some(37e6);
        input.others.push(twin);
    }
    let first = evaluate(&input);
    assert!(scored(&first, ch(5765, 20)).harm > 0.0);

    let mut other_way = input.clone();
    other_way.others.reverse();
    for survey in &mut other_way.link.master.surveys {
        survey.survey.rows.reverse();
        survey.survey.networks.reverse();
        survey.survey.covered.control_mhz.reverse();
    }
    for other in &mut other_way.others {
        other.couplings.reverse();
    }
    for facts in [
        facts(&mut other_way.link.master),
        facts(&mut other_way.link.slave),
    ] {
        if let Some(scan) = &mut facts.scan {
            scan.plain_mhz.reverse();
        }
    }
    assert_eq!(evaluate(&other_way), first);
    let mut turned = input.clone();
    for survey in &mut turned.link.master.surveys {
        let rows = survey.survey.rows.len();
        survey.survey.rows.rotate_left(rows / 3);
        if !survey.survey.networks.is_empty() {
            survey.survey.networks.rotate_left(1);
        }
    }
    assert_eq!(evaluate(&turned), first);
}

#[test]
fn a_modulation_does_not_hang_on_the_order_two_radios_were_listed_in() {
    // A neighbour with a radio of the operator's beside it, which hears two
    // radios of this link from 5765/20. The three powers added one way round
    // put its signal-to-noise a hair over 15.995 dB, which rounds to the 16 a
    // modulation needs, and the other way round a hair under it: 78 Mbit/s,
    // or 52. They are taken by name, whichever way they were listed.
    let mut input = link(
        ch(5745, 20),
        vec![usage("m", End::Master, &[])],
        vec![usage("s", End::Slave, &[])],
    );
    input.candidates = candidates(&[ch(5765, 20)]);
    let mut neighbour = link(
        ch(5785, 20),
        vec![usage("l2-m", End::Master, &[])],
        vec![usage("l2-s", End::Slave, &[])],
    )
    .link;
    neighbour.id = "link-2".to_string();
    neighbour.master.signal_dbm = Some(-50.749_339_856_033_68);
    neighbour.master.own = vec![own("MAST/L9", 5825, -58.3)];
    let hears = |name: &str, coupled_dbm: f64| Coupling {
        end: End::Master,
        name: name.to_string(),
        addresses: Vec::new(),
        coupled_dbm: Some(coupled_dbm),
        synchronised: false,
    };
    let radios = [hears("MAST/L1", -53.1), hears("MAST/L1-spare", -47.9)];
    let mut other_way = radios.to_vec();
    other_way.reverse();
    for couplings in [radios.to_vec(), other_way] {
        input.others = vec![OtherLink {
            link: neighbour.clone(),
            couplings,
        }];
        let outcome = evaluate(&input);
        let harm = scored(&outcome, ch(5765, 20)).harm;
        // 1 less 78 of 173.3.
        assert!((harm - 0.55).abs() < 1e-12, "{harm}");
    }
}
