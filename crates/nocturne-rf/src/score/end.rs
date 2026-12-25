//! One end's evidence, and the figures of the direction it receives
//! (`docs/dev/spec-radio.md`, "Noise, signal-to-noise, rate" and "Two ends,
//! and an end that cannot be seen").
//!
//! ```text
//! Nq(e,c) = dB( sum over bins k inside c of lin(q[k]) + own(e,c) )
//! Nb(e,c) = dB( sum over bins k inside c of lin(max(p[k], q[k]))
//!               + sum over bins k outside c with gap_k < 40 of lin(p[k] - leak(gap_k)) + own(e,c) )
//! busy    = the largest b[k] inside c, and of outside bins whose leaked level meets quiet_bin
//! SNRq    = S - Nq,  SNRb = S - Nb
//! R(e,c)  = (1 - busy) * rate(mcs(SNRq), W) + busy * rate(mcs(SNRb), W)
//! ```
//!
//! A sum is never taken over no bins, and over no bin that is unknown:
//! a candidate any part of which an observed end never surveyed cannot be
//! scored there, because unknown is not clean and a sum that leaves a bin out
//! reads it as quiet. A blind end uses its present figures for every
//! candidate, less the thermal noise a wider one adds and less any power the
//! transmitter must give up there: no better than now.

use std::cmp::Ordering;
use std::collections::BTreeSet;

use crate::channel::{Channel, MAX_WIDTH_MHZ, Span};
use crate::level::{db, lin, meets};
use crate::rate::RateTable;
use crate::survey::{BinState, Bins, Coverage, End, Peer, combine, placements};

use super::input::{EndInput, Leak, OwnRadio, Policy, Verdict};
use super::key;
use super::output::{Class, EndFigures};

pub(super) fn word(end: End) -> &'static str {
    match end {
        End::Master => "master",
        End::Slave => "slave",
    }
}

/// What the arithmetic of an end needs beside its evidence: the link's
/// table and streams, and the policy's leak and quiet level.
pub(super) struct Arith<'a> {
    pub table: &'a RateTable,
    pub nss: u32,
    pub leak: &'a [Leak],
    pub quiet_bin_dbm: f64,
}

impl Arith<'_> {
    /// `leak(gap)`: the first step the gap is under; `None` from the last
    /// step on, where nothing leaks.
    pub fn leak_db(&self, gap_khz: i64) -> Option<f64> {
        self.leak
            .iter()
            .find(|step| gap_khz < i64::from(step.under_mhz) * 1000)
            .map(|step| step.db)
    }

    fn rate(&self, snr_db: f64, width_mhz: u32) -> Option<f64> {
        self.table
            .rate_bps(self.table.modulation(snr_db), width_mhz, self.nss)
    }
}

/// A radio of the operator's counted in an end's noise: one of the site's
/// own radios, or one of this link's radios as another link hears it.
#[derive(Clone, Debug)]
pub(super) struct Source {
    pub name: String,
    pub channel: Channel,
    pub coupled_dbm: f64,
    /// The policy's default stood in for a measured level.
    pub assumed: bool,
}

impl Source {
    /// What it adds to the noise of `c`, mW, and whether it reaches `c` at
    /// all: in full where they overlap, by the share of it that overlaps;
    /// less the leak across a gap; nothing beyond the leak's last step.
    fn adds(&self, c: &Channel, arith: &Arith) -> (f64, bool) {
        let (cs, js) = (c.span(), self.channel.span());
        let width_c = cs.hi_khz - cs.lo_khz;
        let width_j = js.hi_khz - js.lo_khz;
        // Both widths are whole MHz, so half their sum is a whole kHz.
        let gap =
            (c.centre_mhz() - self.channel.centre_mhz()).abs() * 1000 - (width_c + width_j) / 2;
        if gap < 0 {
            let overlap = cs.hi_khz.min(js.hi_khz) - cs.lo_khz.max(js.lo_khz);
            let share = (overlap as f64 / width_j as f64).min(1.0);
            (lin(self.coupled_dbm) * share, true)
        } else if let Some(leak) = arith.leak_db(gap) {
            (lin(self.coupled_dbm - leak), true)
        } else {
            (0.0, false)
        }
    }
}

/// What one survey of an end covered, for the rows that count surveys.
#[derive(Clone, Debug)]
pub(super) struct SurveyCover {
    pub started_at: i64,
    pub in_busy_hours: bool,
    pub verdict: Option<Verdict>,
    pub covered: Coverage,
    /// The bins it gave, after the peer and the site's own radios were left
    /// out.
    pub keys: BTreeSet<u32>,
}

/// The figures of one end on one channel, with what they rest on.
#[derive(Clone, Debug)]
pub(super) struct Figured {
    pub figures: EndFigures,
    pub class: Class,
    pub assumed: Vec<String>,
    /// The bins that count for the channel: those inside it, and those
    /// outside that lend it their busy fraction.
    pub counting: Vec<u32>,
}

/// One end's evidence.
pub(super) struct EndEvidence<'a> {
    pub end: End,
    pub input: &'a EndInput,
    /// It has a survey that did not fail.
    pub observed: bool,
    /// Its surveys by the worst bin, with the peer and the site's own radios
    /// left out.
    pub bins: Bins,
    pub surveys: Vec<SurveyCover>,
    /// The site's own radios that count, with their coupling.
    pub own: Vec<Source>,
    /// Why nothing can be scored at this end, if anything.
    pub fault: Option<String>,
    /// Where a survey of this end heard a network: every place it could sit.
    pub heard: Vec<Span>,
}

impl<'a> EndEvidence<'a> {
    /// `also_left_out`: addresses of radios counted through their coupling
    /// and not through the bins (this link's radios, in another link's
    /// surveys).
    pub fn new(
        end: End,
        input: &'a EndInput,
        policy: &Policy,
        also_left_out: &[String],
    ) -> EndEvidence<'a> {
        let name = word(end);
        let observed = input.surveys.iter().any(|s| s.survey.ok);
        let mut fault = if observed {
            match input.signal_dbm {
                None => Some(format!("no signal figure at the {name}")),
                Some(signal) if !signal.is_finite() => {
                    Some(format!("the signal at the {name} is not a finite figure"))
                }
                Some(_) => None,
            }
        } else {
            match input.present {
                None => Some(format!(
                    "the {name} has no survey, and its present figures were not read"
                )),
                Some(p) if !(p.quiet_snr_db.is_finite() && p.busy_snr_db.is_finite()) => Some(
                    format!("a present figure at the {name} is not a finite figure"),
                ),
                Some(p) if !(p.busy.is_finite() && (0.0..=1.0).contains(&p.busy)) => Some(format!(
                    "the present busy fraction at the {name} is not a fraction"
                )),
                Some(p) if p.width_mhz == 0 => {
                    Some(format!("the present figures at the {name} give no width"))
                }
                Some(_) => None,
            }
        };

        // The peer is not an interferer, and a radio of the same site is
        // counted through its coupling: in the bins too it would count twice.
        let left_out = Peer::new(
            input
                .peer
                .iter()
                .chain(input.own.iter().flat_map(|radio| radio.addresses.iter()))
                .chain(also_left_out.iter()),
        );
        let mut surveys = Vec::new();
        let mut each = Vec::new();
        let mut heard = Vec::new();
        for evidence in input.surveys.iter().filter(|s| s.survey.ok) {
            let bins = evidence
                .survey
                .bins(&left_out, &policy.bins, evidence.in_busy_hours);
            surveys.push(SurveyCover {
                started_at: evidence.survey.started_at,
                in_busy_hours: evidence.in_busy_hours,
                verdict: evidence.verdict.clone(),
                covered: evidence.survey.covered.clone(),
                keys: bins.iter().map(|(k, _)| k).collect(),
            });
            for network in &evidence.survey.networks {
                if left_out.is_peer(&network.address) {
                    continue;
                }
                heard.extend(
                    placements(network)
                        .iter()
                        .map(Channel::span)
                        .filter(|span| !span.is_empty()),
                );
            }
            each.push(bins);
        }
        let bins = combine(each.iter());

        let mut evidence = EndEvidence {
            end,
            input,
            observed,
            bins,
            surveys,
            own: Vec::new(),
            fault: None,
            heard,
        };
        // A sum of three powers or more changes in its last digit with the
        // order it is taken in, and a signal-to-noise on the half of a
        // hundredth then meets a threshold or not by how a list was written:
        // the site's radios are taken in an order of their own, which also
        // decides which faulty one is named.
        let mut radios: Vec<&OwnRadio> = input.own.iter().collect();
        radios.sort_by(|a, b| {
            a.name
                .cmp(&b.name)
                .then_with(|| key(&a.channel).cmp(&key(&b.channel)))
                .then_with(|| level_order(a.coupled_dbm, b.coupled_dbm))
                .then_with(|| a.addresses.cmp(&b.addresses))
                .then_with(|| a.synchronised.cmp(&b.synchronised))
        });
        for radio in radios {
            if radio.synchronised {
                continue;
            }
            if radio.channel.width_mhz == 0 || radio.channel.width_mhz > MAX_WIDTH_MHZ {
                fault.get_or_insert(format!("the channel of {} is not a channel", radio.name));
                continue;
            }
            match evidence.coupling(
                &radio.name,
                &radio.addresses,
                radio.coupled_dbm,
                policy.own_coupled_dbm,
            ) {
                Ok((coupled_dbm, assumed)) => evidence.own.push(Source {
                    name: radio.name.clone(),
                    channel: radio.channel,
                    coupled_dbm,
                    assumed,
                }),
                Err(why) => {
                    fault.get_or_insert(why);
                }
            }
        }
        evidence.fault = fault;
        evidence
    }

    /// The level a radio of the operator's produces at this end: the
    /// stronger of a level once measured and the strongest a survey of this
    /// end heard it at; with neither, `default`, and that is an assumption.
    pub fn coupling(
        &self,
        name: &str,
        addresses: &[String],
        given: Option<f64>,
        default: f64,
    ) -> Result<(f64, bool), String> {
        if let Some(level) = given
            && !level.is_finite()
        {
            return Err(format!("the coupling of {name} is not a finite figure"));
        }
        let radio = Peer::new(addresses);
        let heard = self
            .input
            .surveys
            .iter()
            .filter(|s| s.survey.ok)
            .flat_map(|s| s.survey.networks.iter())
            .filter(|network| radio.is_peer(&network.address))
            .filter_map(|network| network.signal_dbm.map(f64::from))
            .reduce(f64::max);
        Ok(match (given, heard) {
            (Some(given), Some(heard)) => (given.max(heard), false),
            (Some(level), None) | (None, Some(level)) => (level, false),
            (None, None) => (default, true),
        })
    }

    /// The figures of the direction this end receives on `c`, with the
    /// transmitter giving up `power_term` dB there. `extra`: radios counted
    /// beside the site's own (this link's, when another link is scored).
    pub fn figures(
        &self,
        c: &Channel,
        extra: &[Source],
        power_term: f64,
        arith: &Arith,
    ) -> Result<Figured, String> {
        if let Some(fault) = &self.fault {
            return Err(fault.clone());
        }
        if self.observed {
            self.surveyed(c, extra, power_term, arith)
        } else {
            self.unsurveyed(c, power_term, arith)
        }
    }

    fn surveyed(
        &self,
        c: &Channel,
        extra: &[Source],
        power_term: f64,
        arith: &Arith,
    ) -> Result<Figured, String> {
        let name = word(self.end);
        let span = c.span();
        let inside = span.bins();
        let missing: Vec<u32> = inside
            .iter()
            .copied()
            .filter(|k| self.bins.get(*k).is_none())
            .collect();
        if missing.len() == inside.len() {
            return Err(format!("never surveyed at the {name}"));
        }
        if !missing.is_empty() {
            return Err(format!(
                "never surveyed at the {name} on {}",
                stretches(&missing)
            ));
        }

        let mut assumed = Vec::new();
        let mut own = 0.0;
        for source in self.own.iter().chain(extra) {
            let (adds, reaches) = source.adds(c, arith);
            own += adds;
            if reaches && source.assumed {
                assumed.push(format!("coupling of {}", source.name));
            }
        }

        let mut quiet = 0.0;
        let mut busy_sum = 0.0;
        let mut busy: f64 = 0.0;
        let mut counting = Vec::new();
        for &k in &inside {
            let bin = self.bins.get(k).expect("every bin inside is known");
            quiet += lin(bin.q_dbm);
            busy_sum += lin(bin.p_dbm.max(bin.q_dbm));
            busy = busy.max(bin.b);
            counting.push(k);
        }
        for (k, bin) in self.bins.iter() {
            let lo = i64::from(k) * 1000;
            let hi = lo + 5000;
            let gap = if hi <= span.lo_khz {
                span.lo_khz - hi
            } else if lo >= span.hi_khz {
                lo - span.hi_khz
            } else {
                continue;
            };
            let Some(leak) = arith.leak_db(gap) else {
                continue;
            };
            let leaked = bin.p_dbm - leak;
            busy_sum += lin(leaked);
            if meets(leaked, arith.quiet_bin_dbm) {
                busy = busy.max(bin.b);
                counting.push(k);
            }
        }
        quiet += own;
        busy_sum += own;
        let (noise_quiet, noise_busy) = (db(quiet), db(busy_sum));
        // The dB of nothing is minus infinity: a perfect channel.
        if !(noise_quiet.is_finite() && noise_busy.is_finite()) {
            return Err(format!(
                "the noise at the {name} on {c} is not a finite figure"
            ));
        }
        let signal = self.input.signal_dbm.expect("an observed end has a signal") - power_term;
        let (quiet_snr, busy_snr) = (signal - noise_quiet, signal - noise_busy);
        if !(quiet_snr.is_finite() && busy_snr.is_finite()) {
            return Err(format!(
                "the signal-to-noise at the {name} on {c} is not a finite figure"
            ));
        }
        let rate_bps = self.rate(quiet_snr, busy_snr, busy, c, arith)?;

        // Measured only where every bin that counts was measured. Otherwise a
        // network heard on any of them is what the figure stands for ("if
        // every network heard were always transmitting"); "not ruled out" is
        // true only where nothing at all was decoded.
        let (mut all_measured, mut any_heard, mut in_busy_hours) = (true, false, true);
        let (mut busy_level, mut occupancy) = (false, false);
        for k in &counting {
            let bin = self.bins.get(*k).expect("a counting bin is known");
            match bin.state {
                BinState::Measured => in_busy_hours &= bin.measured_in_busy_hours,
                BinState::LevelAssumed | BinState::Heard => {
                    all_measured = false;
                    any_heard = true;
                }
                BinState::NothingDecoded => all_measured = false,
            }
            busy_level |= bin.p_assumed;
            occupancy |= bin.state == BinState::Heard;
        }
        let class = match (all_measured, any_heard) {
            (true, _) if in_busy_hours => Class::Measured,
            (true, _) => Class::MeasuredOffPeak,
            (false, true) => Class::Heard,
            (false, false) => Class::NothingDecoded,
        };
        if busy_level {
            assumed.push(format!("busy level at the {name} on {c}"));
        }
        if occupancy {
            assumed.push(format!("occupancy at the {name}"));
        }
        if inside
            .iter()
            .any(|k| self.bins.get(*k).is_some_and(|bin| bin.q_assumed))
        {
            assumed.push(format!("noise floor at the {name}"));
        }
        Ok(Figured {
            figures: EndFigures {
                signal_dbm: Some(signal),
                quiet_snr_db: quiet_snr,
                busy_snr_db: busy_snr,
                busy,
                rate_bps,
            },
            class,
            assumed,
            counting,
        })
    }

    /// No better than now: the present figures, less the thermal noise a
    /// wider channel adds (a narrower one earns nothing) and less the power
    /// the transmitter gives up there.
    fn unsurveyed(&self, c: &Channel, power_term: f64, arith: &Arith) -> Result<Figured, String> {
        let present = self
            .input
            .present
            .expect("a blind end without a fault has its figures");
        let wider = if c.width_mhz > present.width_mhz {
            db(f64::from(c.width_mhz) / f64::from(present.width_mhz))
        } else {
            0.0
        };
        let quiet_snr = present.quiet_snr_db - wider - power_term;
        let busy_snr = present.busy_snr_db - wider - power_term;
        let rate_bps = self.rate(quiet_snr, busy_snr, present.busy, c, arith)?;
        Ok(Figured {
            figures: EndFigures {
                signal_dbm: None,
                quiet_snr_db: quiet_snr,
                busy_snr_db: busy_snr,
                busy: present.busy,
                rate_bps,
            },
            class: Class::NoBetterThanNow,
            assumed: vec![format!("the {} end is no better than now", word(self.end))],
            counting: Vec::new(),
        })
    }

    fn rate(
        &self,
        quiet_snr: f64,
        busy_snr: f64,
        busy: f64,
        c: &Channel,
        arith: &Arith,
    ) -> Result<f64, String> {
        let no_table = || format!("the radio's band has no rate table for {} MHz", c.width_mhz);
        let quiet = arith.rate(quiet_snr, c.width_mhz).ok_or_else(no_table)?;
        let busy_rate = arith.rate(busy_snr, c.width_mhz).ok_or_else(no_table)?;
        Ok((1.0 - busy) * quiet + busy * busy_rate)
    }
}

/// A total order of two optional levels, none first.
pub(super) fn level_order(a: Option<f64>, b: Option<f64>) -> Ordering {
    match (a, b) {
        (Some(a), Some(b)) => a.total_cmp(&b),
        (a, b) => a.is_some().cmp(&b.is_some()),
    }
}

/// Bins as the stretches of spectrum they cover: "5805-5815 MHz".
fn stretches(bins: &[u32]) -> String {
    let mut spans: Vec<Span> = Vec::new();
    for &k in bins {
        let lo = i64::from(k) * 1000;
        match spans.last_mut() {
            Some(last) if last.hi_khz == lo => last.hi_khz = lo + 5000,
            _ => spans.push(Span {
                lo_khz: lo,
                hi_khz: lo + 5000,
            }),
        }
    }
    spans
        .iter()
        .map(Span::to_string)
        .collect::<Vec<_>>()
        .join(", ")
}
