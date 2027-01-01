//! Links written by hand for the score's tests: the specification's worked
//! examples and the cases around them. Every list, survey and figure here is
//! synthetic.
//!
//! The figures the tests expect come from an independent reference: a short
//! calculator written from the specification's formulas (not from this
//! crate) in 50-digit decimal arithmetic, over exactly these inputs, kept
//! with the delivery's report and not in this repository. A test holds each
//! figure to that reference within a part in a billion, and to the
//! specification's printed figure within half a unit of the last decimal it
//! prints (three for `Q` and `A`, one for a rate in Mbit/s).

use std::collections::BTreeMap;

use super::spec_bin_constants;
use crate::{
    AllowedList, Candidate, Channel, Coverage, End, EndInput, EngineInput, EvidenceSurvey, Leak,
    LinkInput, ListRow, Measures, NeedInput, Outcome, Persistence, Policy, Present, RadioFacts,
    RateTable, Sample, ScanList, Scored, Survey, SurveyNetwork, SurveyRow, db,
};

/// 2026-12-04 21:00 UTC: when the evaluations are made.
pub(super) const AT: i64 = 1_796_418_000_000;
pub(super) const HOUR: i64 = 3_600_000;
pub(super) const DAY: i64 = 86_400_000;

pub(super) const MASTER_MAC: &str = "00:0C:42:AA:00:01";
pub(super) const SLAVE_MAC: &str = "00:0C:42:BB:00:02";

/// `centre/width` with the control channel at its bottom, as the
/// specification's examples have them: 5755/40 is control 5745 with its
/// extension above.
pub(super) fn ch(centre: u32, width: u32) -> Channel {
    let offset = (width - 20) / 2;
    Channel::new(centre - offset, width, i32::try_from(offset).unwrap())
}

/// The specification's default table: 802.11ac's.
pub(super) fn vht() -> RateTable {
    RateTable {
        snr_req_db: vec![4.0, 7.0, 9.0, 12.0, 16.0, 20.0, 21.0, 22.0, 27.0, 29.0],
        bits: vec![0.5, 1.0, 1.5, 2.0, 3.0, 4.0, 4.5, 5.0, 6.0, 20.0 / 3.0],
        nsd: BTreeMap::from([(20, 52), (40, 108), (80, 234)]),
        tsym_us: 4.0,
    }
}

/// The `radio` settings' defaults, and the specification's leak.
pub(super) fn policy() -> Policy {
    Policy {
        headroom: 1.5,
        mac_efficiency: 0.7,
        fade_margin_db: 10.0,
        own_coupled_dbm: -45.0,
        min_gain: 0.10,
        min_ratio: 1.20,
        sufficient: 0.95,
        explained_within: 0.15,
        persistence: Persistence {
            days: 3,
            window_days: 5,
        },
        survey_max_age_h: 72,
        coverage_days: 3,
        bins: spec_bin_constants(),
        leak: vec![
            Leak {
                under_mhz: 10,
                db: 20.0,
            },
            Leak {
                under_mhz: 20,
                db: 28.0,
            },
            Leak {
                under_mhz: 40,
                db: 40.0,
            },
        ],
    }
}

/// A device's own list: 5500 to 5720 marked radar, 5745 to 5825 marked
/// clear, every row allowing 20, 40 and 80 MHz at 30 dBm.
pub(super) fn list() -> Vec<ListRow> {
    let row = |control_mhz, radar| ListRow {
        control_mhz,
        widths: vec![20, 40, 80],
        radar: Some(radar),
        max_power_dbm: Some(30),
        restrictions: Vec::new(),
    };
    (5500..=5720)
        .step_by(20)
        .map(|control| row(control, true))
        .chain((5745..=5825).step_by(20).map(|control| row(control, false)))
        .collect()
}

/// A radio that can be asked, with a checked list, in country `zz`.
pub(super) fn radio(rows: Vec<ListRow>, scan: Option<ScanList>) -> RadioFacts {
    RadioFacts {
        allowed: Some(AllowedList {
            rows,
            checked: true,
        }),
        bounds_power: Some(true),
        country: Some("zz".to_string()),
        refused: Vec::new(),
        scan,
        indoor_only: vec!["indoor".to_string()],
        installed_indoors: false,
    }
}

/// A slave list holding every control frequency of [`list`].
pub(super) fn looks_everywhere() -> ScanList {
    ScanList {
        plain_mhz: list().iter().map(|row| row.control_mhz).collect(),
        effective_mhz: None,
    }
}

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
        started_at: AT - HOUR,
        finished_at: AT - HOUR + 40_000,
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

/// The floor a usage row reports for `width` MHz so that each of its bins
/// is at -101 dBm.
fn floor(width: u32) -> f64 {
    -101.0 + db(f64::from(width / 5))
}

/// A `usage` survey: quiet from 5470 to 5850 MHz at -101 dBm a bin, and
/// each `(centre, width, level dBm, busy %)` an interferer spread evenly over
/// its bins (the specification's `interferer(f, W, P, b)`).
pub(super) fn usage(id: &str, end: End, interferers: &[(u32, u32, f64, f64)]) -> Survey {
    let controls: Vec<u32> = (5480..=5840).step_by(20).collect();
    let mut usage = survey(id, end, Measures::Usage);
    usage.rows = controls
        .iter()
        .map(|&control_mhz| SurveyRow {
            control_mhz,
            width_mhz: Some(20),
            busy_pct: Some(0.0),
            noise_floor_dbm: Some(floor(20)),
            ..SurveyRow::default()
        })
        .collect();
    for &(centre, width, level, busy_pct) in interferers {
        usage.rows.push(SurveyRow {
            control_mhz: centre,
            width_mhz: Some(width),
            busy_pct: Some(busy_pct),
            noise_floor_dbm: Some(floor(width)),
            max_signal_dbm: Some(level),
            ..SurveyRow::default()
        });
    }
    usage.covered = Coverage {
        known: true,
        control_mhz: controls,
    };
    usage
}

/// A decoded network, `network(f, W, P)`.
pub(super) fn network(address: &str, centre: u32, width: u32, signal: i32) -> SurveyNetwork {
    let channel = ch(centre, width);
    SurveyNetwork {
        address: address.to_string(),
        control_mhz: channel.control_mhz,
        width_mhz: Some(width),
        offset_mhz: Some(channel.offset_mhz),
        signal_dbm: Some(signal),
        ..SurveyNetwork::default()
    }
}

/// A `networks` survey that walked `walked`, on a radio working on
/// `working` with the noise floor `floor`.
pub(super) fn scan(
    id: &str,
    end: End,
    walked: &[u32],
    floor: i32,
    working: Channel,
    networks: Vec<SurveyNetwork>,
) -> Survey {
    let mut scan = survey(id, end, Measures::Networks);
    scan.covered = Coverage {
        known: true,
        control_mhz: walked.to_vec(),
    };
    scan.noise_floor_dbm = Some(floor);
    scan.working = Some(working);
    scan.networks = networks;
    scan
}

/// Taken an hour ago, in the busy hours, stored by this evaluation.
pub(super) fn fresh(survey: Survey) -> EvidenceSurvey {
    EvidenceSurvey {
        survey,
        in_busy_hours: true,
        utc_offset_s: 0,
        verdict: None,
    }
}

fn end(signal: f64, surveys: Vec<Survey>, peer: &str, radio: RadioFacts) -> EndInput {
    EndInput {
        signal_dbm: Some(signal),
        surveys: surveys.into_iter().map(fresh).collect(),
        peer: vec![peer.to_string()],
        own: Vec::new(),
        present: None,
        passive_busy_days: 3,
        radio: Some(radio),
    }
}

/// A link of two radios that can both be asked, on `current`, signal -55 dBm
/// at both ends, its need not known.
pub(super) fn link(current: Channel, master: Vec<Survey>, slave: Vec<Survey>) -> EngineInput {
    EngineInput {
        at: AT,
        link: LinkInput {
            id: "link-1".to_string(),
            current,
            nss: 2,
            rates: vht(),
            need: NeedInput::default(),
            master: end(-55.0, master, SLAVE_MAC, radio(list(), None)),
            slave: end(
                -55.0,
                slave,
                MASTER_MAC,
                radio(list(), Some(looks_everywhere())),
            ),
        },
        candidates: Vec::new(),
        others: Vec::new(),
        achieved: Vec::new(),
        achieved_need_on: Vec::new(),
        exclude_mhz: Vec::new(),
        licensed_mhz: Vec::new(),
        quarantined: Vec::new(),
        assumed: Vec::new(),
        policy: policy(),
    }
}

/// A need known in both directions, as a modulation rate, with the device's
/// own split of the airtime: nothing in it is an assumption.
pub(super) fn needing(down_bps: f64, up_bps: f64) -> NeedInput {
    NeedInput {
        committed_down_bps: Some(down_bps * 0.5 * 0.7),
        committed_up_bps: Some(up_bps * 0.5 * 0.7),
        downlink_share: Some(0.5),
        ..NeedInput::default()
    }
}

/// A need of the top rate of the specification's table at 20 MHz with two
/// streams, which is also what stands in for one that is not known.
pub(super) fn needing_it_all() -> NeedInput {
    needing(520e6 / 3.0, 520e6 / 3.0)
}

/// What Nocturne read of an end's radio, to change.
pub(super) fn facts(end: &mut EndInput) -> &mut RadioFacts {
    end.radio.as_mut().expect("a radio that can be asked")
}

/// The rows of an end's own list whose control frequencies are `controls`,
/// to change.
pub(super) fn rows<'a>(
    end: &'a mut EndInput,
    controls: &'a [u32],
) -> impl Iterator<Item = &'a mut ListRow> {
    let list = facts(end).allowed.as_mut().expect("a list that was read");
    list.rows
        .iter_mut()
        .filter(|row| controls.contains(&row.control_mhz))
}

/// The candidates, with no radar detection.
pub(super) fn candidates(channels: &[Channel]) -> Vec<Candidate> {
    channels
        .iter()
        .map(|&channel| Candidate {
            channel,
            detections: 0,
        })
        .collect()
}

/// Master only: the slave cannot be asked and has no survey; `present` are
/// its figures now, as the master reports them.
pub(super) fn master_only(input: &mut EngineInput, present: Present) {
    let slave = &mut input.link.slave;
    slave.radio = None;
    slave.surveys.clear();
    slave.signal_dbm = None;
    slave.present = Some(present);
}

/// Slave only: the master cannot be asked and has no survey; `present` are
/// its figures now, as the slave's stack reports them.
pub(super) fn slave_only(input: &mut EngineInput, present: Present) {
    let master = &mut input.link.master;
    master.radio = None;
    master.surveys.clear();
    master.signal_dbm = None;
    master.present = Some(present);
}

/// Clean present figures at 40 MHz.
pub(super) fn clean_now() -> Present {
    Present {
        quiet_snr_db: 37.0,
        busy_snr_db: 37.0,
        busy: 0.0,
        width_mhz: 40,
    }
}

/// One busy hour in which the uplink carried `share` of `need_bps` in every
/// sample and the downlink all of it.
pub(super) fn achieving(share: f64, need_bps: f64) -> Vec<Vec<Sample>> {
    vec![vec![
        Sample {
            down_bps: Some(need_bps),
            up_bps: Some(share * need_bps),
        };
        10
    ]]
}

/// The scored channel `channel`, current or candidate.
pub(super) fn scored(outcome: &Outcome, channel: Channel) -> &Scored {
    outcome
        .current
        .iter()
        .chain(&outcome.candidates)
        .find(|scored| scored.channel == channel)
        .unwrap_or_else(|| panic!("{channel} was not scored: {:?}", outcome.not_scored))
}

/// Held to the reference within a part in a billion, and to the
/// specification's printed figure within half a unit of its last decimal.
pub(super) fn figure(got: f64, reference: f64, printed: f64, decimals: i32) {
    assert!(
        (got - reference).abs() <= 1e-9 * reference.abs().max(1.0),
        "{got} is not the reference {reference}"
    );
    let half = match decimals {
        1 => 0.05,
        2 => 0.005,
        _ => 0.0005,
    };
    assert!(
        (got - printed).abs() <= half + 1e-9,
        "{got} does not print as {printed}"
    );
}

/// A rate in bit/s, held as [`figure`] holds one in Mbit/s to one decimal.
pub(super) fn mbps(got_bps: f64, reference_mbps: f64, printed_mbps: f64) {
    figure(got_bps / 1e6, reference_mbps, printed_mbps, 1);
}

/// `Q` or `A`, to three decimals.
pub(super) fn share(got: f64, reference: f64, printed: f64) {
    figure(got, reference, printed, 3);
}
