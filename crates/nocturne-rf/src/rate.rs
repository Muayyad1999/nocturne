//! What a modulation needs and carries (`docs/dev/spec-radio.md`, "Noise,
//! signal-to-noise, rate").
//!
//! ```text
//! mcs(x)     = the highest m with round(100 x) >= round(100 snr_req[m])
//! rate(m, W) = nss * nsd[W] * bits[m] / tsym          (0 when no modulation is met)
//! ```
//!
//! The table is profile data, never a constant here: the specification's
//! default is 802.11ac's, and a band whose table is `ht` stops at index 7.
//! Rates are in bit/s, as the evaluation carries them.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::level::meets;

/// One band's modulations.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RateTable {
    /// The signal-to-noise each modulation index needs, dB, lowest index
    /// first.
    pub snr_req_db: Vec<f64>,
    /// Data bits per subcarrier per stream at each index.
    pub bits: Vec<f64>,
    /// Data subcarriers by the channel's width in MHz. A width the table
    /// does not hold has no rate in this band.
    pub nsd: BTreeMap<u32, u32>,
    /// The symbol time, microseconds.
    pub tsym_us: f64,
}

impl RateTable {
    /// Why the table can give no rate at all, or `None`. A figure that is
    /// not finite would reach every rate the table gives.
    pub fn fault(&self) -> Option<String> {
        if self.snr_req_db.is_empty() || self.snr_req_db.len() != self.bits.len() {
            return Some(format!(
                "the rate table holds {} signal-to-noise requirements and {} bit counts",
                self.snr_req_db.len(),
                self.bits.len()
            ));
        }
        if self.snr_req_db.iter().any(|x| !x.is_finite()) {
            return Some(
                "a signal-to-noise requirement of the rate table is not a finite figure".into(),
            );
        }
        if self.bits.iter().any(|x| !x.is_finite() || *x < 0.0) {
            return Some(
                "a bit count of the rate table is not a finite figure of zero or more".into(),
            );
        }
        if !(self.tsym_us.is_finite() && self.tsym_us > 0.0) {
            return Some("the symbol time of the rate table is not a positive figure".into());
        }
        None
    }

    /// The highest modulation whose requirement `snr_db` meets, compared in
    /// whole hundredths; `None` where none is met, and where `snr_db` is not
    /// a number.
    pub fn modulation(&self, snr_db: f64) -> Option<usize> {
        (0..self.snr_req_db.len())
            .rev()
            .find(|&m| meets(snr_db, self.snr_req_db[m]))
    }

    /// The rate of modulation `m` (`None`: no modulation, 0) at `width_mhz`
    /// with `nss` streams, bit/s; `None` where the table holds no such
    /// width.
    pub fn rate_bps(&self, m: Option<usize>, width_mhz: u32, nss: u32) -> Option<f64> {
        let nsd = *self.nsd.get(&width_mhz).filter(|nsd| **nsd > 0)?;
        Some(match m.and_then(|m| self.bits.get(m)) {
            None => 0.0,
            Some(bits) => f64::from(nss) * f64::from(nsd) * bits * 1_000_000.0 / self.tsym_us,
        })
    }

    /// The top rate of the table at `width_mhz`: the need of a link whose need
    /// is not known (`ref`).
    pub fn top_bps(&self, width_mhz: u32, nss: u32) -> Option<f64> {
        let top = self.bits.len().checked_sub(1)?;
        self.rate_bps(Some(top), width_mhz, nss)
    }

    /// The signal-to-noise of the lowest modulation.
    pub fn lowest_snr_db(&self) -> Option<f64> {
        self.snr_req_db.first().copied()
    }
}
