//! What the link needs in each direction, and what it achieves
//! (`docs/dev/spec-radio.md`, "Need" and "When to move").
//!
//! ```text
//! need[d] = max(committed[d], p95_7days(traffic[d]) * headroom) / (airtime_share[d] * mac_efficiency)
//! ```
//!
//! `airtime_share[d]` is the device's own split where it reports one;
//! otherwise the direction's share of the traffic, held between 0.1 and 0.9;
//! an even split only where there is no traffic history, and then it is an
//! assumption. With nothing committed and no traffic history the need is
//! unknown, and the score uses `ref`, the top rate of the table at the
//! present width.
//!
//! A direction whose history shows no traffic, with nothing committed, is
//! another thing: its need is known, and it is nothing. Read as unknown it
//! would be held against the top rate, and a link that carries everything
//! asked of it in one direction and nothing in the other would be judged by
//! the direction nobody uses. A direction that needs nothing has all it needs
//! ([`Need::used`], the score's `Q`).
//!
//! What a link achieves in its busy hours (`Qach`) is, per hour, the mean
//! over that hour's samples of the worse direction's rate against its need,
//! each sample capped at 1; then the median over the hours. The mean, because
//! it is the statistic the score predicts: a share of the time at one rate
//! and the rest at another.

use serde::{Deserialize, Serialize};

/// The share of the airtime a direction's own traffic is held to, whatever
/// the traffic: `[0.1, 0.9]`.
const SHARE_BOUNDS: (f64, f64) = (0.1, 0.9);

/// What the need is computed from, bit/s.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct NeedInput {
    /// What the link is committed to carry. `None`: nothing committed.
    pub committed_down_bps: Option<f64>,
    pub committed_up_bps: Option<f64>,
    /// The 95th percentile of the radio interface's own traffic over seven
    /// days. `None`: no traffic history.
    pub p95_down_bps: Option<f64>,
    pub p95_up_bps: Option<f64>,
    /// The device's own share of the airtime for the downlink, above 0 and
    /// under 1, where it reports one; the uplink has the rest.
    pub downlink_share: Option<f64>,
}

/// Where the need came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NeedSource {
    /// A committed figure is in it.
    Committed,
    /// The traffic history alone.
    Traffic,
    /// Nothing committed and no traffic history: the score prefers capacity,
    /// and every proposal says that the link's need is not known.
    Unknown,
}

/// Where the split of the airtime came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AirtimeFrom {
    Device,
    Traffic,
    /// No traffic history: half each way, an assumption.
    Assumed,
}

/// The split of the airtime between the two directions.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Airtime {
    pub down: f64,
    pub up: f64,
    pub from: AirtimeFrom,
}

/// The need in each direction, as a modulation rate in bit/s.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Need {
    /// `None`: not known; the score uses `ref_bps`. 0: known, and nothing.
    pub down_bps: Option<f64>,
    pub up_bps: Option<f64>,
    pub source: NeedSource,
    /// The top rate of the table at the present width. `None`: the table
    /// gives none there.
    pub ref_bps: Option<f64>,
    pub airtime: Airtime,
}

impl Need {
    /// The need the score holds each direction against: the need, or `ref`
    /// where it is not known. `None` where a direction has neither: a table
    /// that gives no rate at the present width stands in for nothing.
    pub fn used(&self) -> Option<(f64, f64)> {
        let top = self.ref_bps.filter(|top| top.is_finite() && *top > 0.0);
        Some((self.down_bps.or(top)?, self.up_bps.or(top)?))
    }

    /// The airtime split stood in for a measurement in a need that was
    /// formed: an assumption the evaluation names. Nothing, whatever share of
    /// the airtime it gets, is nothing.
    pub fn split_assumed(&self) -> bool {
        self.airtime.from == AirtimeFrom::Assumed
            && [self.down_bps, self.up_bps]
                .iter()
                .any(|need| need.is_some_and(|need| need > 0.0))
    }

    /// What a proposal says where the need of a direction is not known;
    /// `None` where both are.
    pub fn unknown_words(&self) -> Option<&'static str> {
        match (self.down_bps, self.up_bps) {
            (Some(_), Some(_)) => None,
            (None, None) => Some(
                "the link's need is not known, so the channels are compared by what they could carry",
            ),
            (None, Some(_)) => {
                Some("what the downlink needs is not known, so its top rate stands in for it")
            }
            (Some(_), None) => {
                Some("what the uplink needs is not known, so its top rate stands in for it")
            }
        }
    }
}

/// The share of `need_bps` that `rate_bps` gives, at most 1. A direction that
/// needs nothing has all it needs, where the division would be 0 by 0.
pub(crate) fn of_need(rate_bps: f64, need_bps: f64) -> f64 {
    if need_bps > 0.0 {
        rate_bps.min(need_bps) / need_bps
    } else {
        1.0
    }
}

/// The sum of `terms`, whatever order they came in: a sum changes in its last
/// digit with the order it is taken in, and the order here is the caller's.
/// From 0, where the standard library's starts from minus zero: a channel
/// that harms nobody would be stored, and could be shown, as "-0".
pub(crate) fn total(mut terms: Vec<f64>) -> f64 {
    terms.sort_by(f64::total_cmp);
    terms.iter().fold(0.0, |sum, term| sum + term)
}

/// The need of a link, or why it cannot be formed: a figure that is not a
/// finite number of zero or more never enters it, and a need that came out
/// beyond every number never leaves it.
pub fn need(
    input: &NeedInput,
    headroom: f64,
    mac_efficiency: f64,
    ref_bps: Option<f64>,
) -> Result<Need, String> {
    let figures = [
        ("committed downlink", input.committed_down_bps),
        ("committed uplink", input.committed_up_bps),
        ("downlink traffic", input.p95_down_bps),
        ("uplink traffic", input.p95_up_bps),
    ];
    for (name, figure) in figures {
        if let Some(x) = figure
            && !(x.is_finite() && x >= 0.0)
        {
            return Err(format!(
                "the {name} figure is not a finite number of zero or more"
            ));
        }
    }
    let airtime = match (input.downlink_share, input.p95_down_bps, input.p95_up_bps) {
        (Some(share), _, _) => {
            if !(share.is_finite() && share > 0.0 && share < 1.0) {
                return Err("the device's airtime split is not a share between 0 and 1".into());
            }
            Airtime {
                down: share,
                up: 1.0 - share,
                from: AirtimeFrom::Device,
            }
        }
        (None, Some(down), Some(up)) if down + up > 0.0 => Airtime {
            down: (down / (down + up)).clamp(SHARE_BOUNDS.0, SHARE_BOUNDS.1),
            up: (up / (down + up)).clamp(SHARE_BOUNDS.0, SHARE_BOUNDS.1),
            from: AirtimeFrom::Traffic,
        },
        _ => Airtime {
            down: 0.5,
            up: 0.5,
            from: AirtimeFrom::Assumed,
        },
    };
    let direction = |name: &str, committed: Option<f64>, p95: Option<f64>, share: f64| {
        // A commitment to nothing commits to nothing: only a history can say
        // that a direction needs none.
        let committed = committed.filter(|x| *x > 0.0);
        if committed.is_none() && p95.is_none() {
            return Ok(None);
        }
        let base = committed.unwrap_or(0.0).max(p95.unwrap_or(0.0) * headroom);
        let need = base / (share * mac_efficiency);
        if need.is_finite() {
            Ok(Some(need))
        } else {
            Err(format!("the {name} need is not a finite figure"))
        }
    };
    let down_bps = direction(
        "downlink",
        input.committed_down_bps,
        input.p95_down_bps,
        airtime.down,
    )?;
    let up_bps = direction(
        "uplink",
        input.committed_up_bps,
        input.p95_up_bps,
        airtime.up,
    )?;
    let committed = [input.committed_down_bps, input.committed_up_bps]
        .into_iter()
        .flatten()
        .any(|x| x > 0.0);
    let source = if committed {
        NeedSource::Committed
    } else if down_bps.is_some() || up_bps.is_some() {
        NeedSource::Traffic
    } else {
        NeedSource::Unknown
    };
    Ok(Need {
        down_bps,
        up_bps,
        source,
        // A table can overflow into an infinite rate, which no stored answer
        // could hold.
        ref_bps: ref_bps.filter(|top| top.is_finite()),
        airtime,
    })
}

/// One sample of the link's modulation rates, bit/s.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Sample {
    pub down_bps: Option<f64>,
    pub up_bps: Option<f64>,
}

/// What the link achieves in its busy hours, `Qach`: per hour the mean of the
/// worse direction's share of its need, each sample capped at 1, then the
/// median over the hours. `None` where no hour holds a sample with both
/// rates: the stack reports no rates.
///
/// A sample that lacks a direction, or holds a figure that is not a finite
/// rate, says nothing of which direction was worse, and is left out.
pub fn achieved(hours: &[Vec<Sample>], need_down_bps: f64, need_up_bps: f64) -> Option<f64> {
    let known = |need: f64| need.is_finite() && need >= 0.0;
    if !(known(need_down_bps) && known(need_up_bps)) {
        return None;
    }
    let mut means: Vec<f64> = hours
        .iter()
        .filter_map(|samples| {
            let shares: Vec<f64> = samples
                .iter()
                .filter_map(|sample| {
                    let down = sample.down_bps.filter(|x| x.is_finite() && *x >= 0.0)?;
                    let up = sample.up_bps.filter(|x| x.is_finite() && *x >= 0.0)?;
                    Some(of_need(down, need_down_bps).min(of_need(up, need_up_bps)))
                })
                .collect();
            if shares.is_empty() {
                return None;
            }
            let count = shares.len() as f64;
            Some(total(shares) / count)
        })
        .collect();
    if means.is_empty() {
        return None;
    }
    means.sort_by(f64::total_cmp);
    let n = means.len();
    Some(if n % 2 == 1 {
        means[n / 2]
    } else {
        (means[n / 2 - 1] + means[n / 2]) / 2.0
    })
}
