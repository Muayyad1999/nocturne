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
//! reads it as quiet.
//!
//! A blind end uses its present figures for every candidate, less the
//! thermal noise a wider one adds, less any power the transmitter must give up
//! there, and less what the operator's own radios at its site add there beyond
//! what they add on the present channel: no better than now. Those radios are
//! known whether or not anybody ever surveyed the end:
//!
//! ```text
//! more(e,c) = max(0, own(e,c) - own(e,present))
//! N(e,c)    = dB( lin(signal[e] - SNR now) * max(1, W / W_now) + more(e,c) )      for the quiet and the busy SNR
//! SNR(e,c)  = signal[e] - (power given up) - N(e,c)
//! ```
//!
//! which is the present figure less the other two terms where `more` is 0.

use std::cmp::Ordering;
use std::collections::BTreeSet;

use crate::channel::{Channel, Span};
use crate::level::{db, hundredths, lin, meets};
use crate::rate::RateTable;
use crate::survey::{Bin, BinState, Bins, Coverage, End, Peer, combine, heard_on};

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
    /// What it adds to the noise of `c`, mW: in full where they overlap, by
    /// the share of it that overlaps; less the leak across a gap. `None`
    /// where it does not reach `c` at all: beyond the leak's last step.
    pub fn adds(&self, c: &Channel, arith: &Arith) -> Option<f64> {
        let (cs, js) = (c.span(), self.channel.span());
        let width_c = cs.hi_khz - cs.lo_khz;
        let width_j = js.hi_khz - js.lo_khz;
        // Both widths are whole MHz, so half their sum is a whole kHz.
        let gap =
            (c.centre_mhz() - self.channel.centre_mhz()).abs() * 1000 - (width_c + width_j) / 2;
        if gap < 0 {
            let overlap = cs.hi_khz.min(js.hi_khz) - cs.lo_khz.max(js.lo_khz);
            let share = (overlap as f64 / width_j as f64).min(1.0);
            Some(lin(self.coupled_dbm) * share)
        } else {
            arith.leak_db(gap).map(|leak| lin(self.coupled_dbm - leak))
        }
    }
}

/// What an end's figures are wanted for.
pub(super) struct Case<'a> {
    /// The channel the direction it receives is scored on.
    pub channel: &'a Channel,
    /// The channel the link is on now, on which a blind end's figures were
    /// read.
    pub present: &'a Channel,
    /// What the transmitter gives up on `channel`, dB.
    pub power_term: f64,
    /// Radios counted beside the site's own: this link's, when another link
    /// is scored.
    pub beside: &'a [Source],
    /// The same radios where they are now: what they add there, the present
    /// figures of a blind end hold already.
    pub beside_now: &'a [Source],
}

pub(super) const DAY_MS: i64 = 86_400_000;

/// What one survey of an end covered, for the rows that count surveys.
#[derive(Clone, Debug)]
pub(super) struct SurveyCover {
    pub started_at: i64,
    pub utc_offset_s: i32,
    pub in_busy_hours: bool,
    pub verdict: Option<Verdict>,
    pub covered: Coverage,
    /// The bins it gave, after the peer and the site's own radios were left
    /// out.
    pub keys: BTreeSet<u32>,
}

impl SurveyCover {
    /// The day it was taken on, as the machine's clock counts days: in UTC an
    /// evening in the Americas is two days, and a morning in the east is too.
    pub fn day(&self) -> i64 {
        self.started_at
            .saturating_add(i64::from(self.utc_offset_s) * 1000)
            .div_euclid(DAY_MS)
    }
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
        // A survey can hear the link's own peer, as strong as the link is.
        // Where nobody knows its address it cannot be taken out: the channel
        // in use would read as drowned, and every other one as a gain.
        let peer_unknown = Peer::new(&input.peer).is_empty();
        let mut surveys = Vec::new();
        let mut each = Vec::new();
        let mut heard = Vec::new();
        for evidence in input.surveys.iter().filter(|s| s.survey.ok) {
            let bins = evidence
                .survey
                .bins(&left_out, &policy.bins, evidence.in_busy_hours);
            surveys.push(SurveyCover {
                started_at: evidence.survey.started_at,
                utc_offset_s: evidence.utc_offset_s,
                in_busy_hours: evidence.in_busy_hours,
                verdict: evidence.verdict.clone(),
                covered: evidence.survey.covered.clone(),
                keys: bins.iter().map(|(k, _)| k).collect(),
            });
            for network in &evidence.survey.networks {
                if left_out.is_peer(&network.address) {
                    continue;
                }
                // A survey that was stored without its peer holds it no more.
                if peer_unknown && evidence.survey.removed.is_empty() {
                    fault.get_or_insert_with(|| {
                        format!(
                            "the address of the link's own peer is not known at the {name}, and a \
                             network its survey decoded may be that peer"
                        )
                    });
                }
                let (span, _) = heard_on(network);
                heard.push(span);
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
            if let Some(why) = radio.channel.fault() {
                fault.get_or_insert(format!("the channel of {} is not one: {why}", radio.name));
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

    /// The figures of the direction this end receives.
    pub fn figures(&self, case: &Case, arith: &Arith) -> Result<Figured, String> {
        if let Some(fault) = &self.fault {
            return Err(fault.clone());
        }
        // A width the band cannot carry is what is wrong with the channel,
        // whatever is known or not known of its spectrum.
        if arith.rate(0.0, case.channel.width_mhz).is_none() {
            return Err(no_table(case.channel));
        }
        if self.observed {
            self.surveyed(case, arith)
        } else {
            self.unsurveyed(case, arith)
        }
    }

    /// What the operator's own radios add to the noise of `c` at this end,
    /// mW (`own(e, c)`), and those of them that reach it.
    fn own_power<'s>(
        &'s self,
        c: &Channel,
        beside: &'s [Source],
        arith: &Arith,
    ) -> (f64, Vec<&'s Source>) {
        let mut own = 0.0;
        let mut reaching = Vec::new();
        for source in self.own.iter().chain(beside) {
            if let Some(adds) = source.adds(c, arith) {
                own += adds;
                reaching.push(source);
            }
        }
        (own, reaching)
    }

    fn surveyed(&self, case: &Case, arith: &Arith) -> Result<Figured, String> {
        let c = case.channel;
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

        let (own, reaching) = self.own_power(c, case.beside, arith);
        let mut assumed = levels_assumed(&reaching);

        let mut quiet = 0.0;
        let mut busy_sum = 0.0;
        let mut busy: f64 = 0.0;
        let mut counting = Vec::new();
        let mut busy_level = false;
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
            // Whether it lends its busy fraction at all goes by its level, so
            // one nobody read is an assumption also where the figure put in
            // its place is too low to count.
            busy_level |= level_not_read(bin);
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
        let signal = self.input.signal_dbm.expect("an observed end has a signal") - case.power_term;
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
        let mut occupancy = false;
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
            busy_level |= level_not_read(bin);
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

    /// No better than now: the present figures, less what the channel is
    /// known to take from them (the module's first lines).
    fn unsurveyed(&self, case: &Case, arith: &Arith) -> Result<Figured, String> {
        let c = case.channel;
        let name = word(self.end);
        let present = self
            .input
            .present
            .expect("a blind end without a fault has its figures");
        let wider = if c.width_mhz > present.width_mhz {
            db(f64::from(c.width_mhz) / f64::from(present.width_mhz))
        } else {
            0.0
        };
        let mut assumed = vec![format!("the {name} end is no better than now")];
        let mut quiet_snr = present.quiet_snr_db - wider - case.power_term;
        let mut busy_snr = present.busy_snr_db - wider - case.power_term;

        let (there, reaching) = self.own_power(c, case.beside, arith);
        let (now, _) = self.own_power(case.present, case.beside_now, arith);
        // More is a level that is higher in whole hundredths, as levels are
        // compared everywhere: what stands as far on one side of the link as
        // on the other adds the same on paper, and the last digit of a sum
        // must not say otherwise.
        if hundredths(db(there)) > hundredths(db(now)) {
            let more = there - now;
            // A level can be held against a noise only through the signal.
            let signal = self
                .input
                .signal_dbm
                .filter(|signal| signal.is_finite())
                .ok_or_else(|| {
                    let radios: Vec<&str> = reaching.iter().map(|s| s.name.as_str()).collect();
                    format!(
                        "no signal figure at the {name} to hold the noise of {} on {c} against",
                        radios.join(" and ")
                    )
                })?;
            let with_more =
                |now_db: f64| signal - case.power_term - db(lin(signal - now_db + wider) + more);
            // Never better than without them, not by a last digit either.
            quiet_snr = quiet_snr.min(with_more(present.quiet_snr_db));
            busy_snr = busy_snr.min(with_more(present.busy_snr_db));
            if !(quiet_snr.is_finite() && busy_snr.is_finite()) {
                return Err(format!(
                    "the signal-to-noise at the {name} on {c} is not a finite figure"
                ));
            }
            assumed.extend(levels_assumed(&reaching));
        }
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
            assumed,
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
        let quiet = arith
            .rate(quiet_snr, c.width_mhz)
            .ok_or_else(|| no_table(c))?;
        let busy_rate = arith
            .rate(busy_snr, c.width_mhz)
            .ok_or_else(|| no_table(c))?;
        let rate = (1.0 - busy) * quiet + busy * busy_rate;
        if !rate.is_finite() {
            return Err(format!(
                "the rate at the {} on {c} is not a finite figure",
                word(self.end)
            ));
        }
        Ok(rate)
    }
}

/// A level measured at another hour does not say how strong the bin was when it
/// was busy and nobody read a level: what it is counted at stays an assumption,
/// also where it is not the assumed figure that counts.
fn level_not_read(bin: &Bin) -> bool {
    bin.p_assumed || bin.state == BinState::LevelAssumed
}

fn no_table(c: &Channel) -> String {
    format!("the radio's band has no rate table for {} MHz", c.width_mhz)
}

/// The radios whose level nobody measured, as the evaluation names them.
fn levels_assumed(sources: &[&Source]) -> Vec<String> {
    sources
        .iter()
        .filter(|source| source.assumed)
        .map(|source| format!("coupling of {}", source.name))
        .collect()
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
