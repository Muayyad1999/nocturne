//! The score: which channel would serve a link best, and whether that is
//! worth a move (`docs/dev/spec-radio.md`, "The score").
//!
//! "Best" is the channel on which the link's worse direction carries what
//! the link needs, in its busiest hours, without hurting the operator's
//! other links, and which both radios are allowed to use and able to find.
//!
//! ```text
//! down(c) = R(slave, c)    up(c) = R(master, c)
//! Q(c)    = min( min(down, need[down]) / need[down], min(up, need[up]) / need[up] )
//! harm(c) = sum over the other links j at a shared site of max(0, Q_j(now) - Q_j(with this link on c))
//! A(c)    = Q(c) * k_dfs(c) - harm(c)
//! k_dfs   = 1 - 0.05 * [c is a radar channel] - 0.05 * min(radar detections on c in 30 days, 5)
//! ```
//!
//! Every channel is one of three kinds: it cannot be scored (with the
//! reason: never surveyed at an observed end, no rate table for its width,
//! a blind end with no present figures, a figure that is not finite); it is
//! scored and not a possible target (with its reasons, rules 1 to 9); or it
//! is a possible target, and only those are ranked for a move. A figure that
//! is not finite never enters the arithmetic, and no sum is taken over no
//! bins: either would read as a perfect channel or as no modulation at all.
//!
//! A link of which Nocturne can ask only one end is scored all the same.
//! Where that is the master, its own list decides and a person states that
//! the slave will follow. Where it is the slave, no channel is a possible
//! target, because Nocturne changes nothing on a master it cannot read; the
//! channel that only this keeps from being one is ranked, and recommended with
//! its evidence to whoever controls the master, who sets it there by hand.
//!
//! The operator's own radios are counted at both ends of a link and at the
//! ends of the other links at its sites, surveyed or not: where they stand is
//! known, and a channel one of them is on is never "as good as now" for want
//! of a survey.
//!
//! The same input always gives the same answer, on every machine: the
//! arithmetic is `lin` and `db` and the four operations, in a fixed order,
//! and every comparison with a threshold is made in whole hundredths of a
//! decibel, or in whole millionths for a share of the need.

mod decide;
mod end;
mod input;
mod output;
mod rank;
mod rules;

pub use input::{
    AllowedList, Candidate, Coupling, EndInput, EngineInput, EvidenceSurvey, Leak, LinkInput,
    OtherLink, OwnRadio, Persistence, Policy, Present, RadioFacts, ScanList, Verdict,
};
pub use output::{
    Class, Decision, EndFigures, Ends, Finding, FindingKind, NotScored, Outcome, Scored,
};

use std::collections::BTreeMap;

use crate::channel::{Channel, Radar, Span};
use crate::need::{self, Need, of_need};
use crate::survey::End;

use end::{Arith, Case, EndEvidence, Figured, Source};

/// What a radar channel costs, and what each detection on it in the last 30
/// days adds, up to `RADAR_DETECTIONS_COUNTED` of them: the definition of
/// `k_dfs`.
const RADAR_PRICE: f64 = 0.05;
const RADAR_DETECTIONS_COUNTED: u32 = 5;

/// Scores every channel of `input` and decides whether a move is worth a
/// person's look.
pub fn evaluate(input: &EngineInput) -> Outcome {
    let link = &input.link;
    let policy = &input.policy;
    let channels = channels(input);
    if let Some(fault) = fault(input) {
        return unscored(input, &channels, None, fault);
    }
    let ref_bps = link.rates.top_bps(link.current.width_mhz, link.nss);
    let need = match need::need(&link.need, policy.headroom, policy.mac_efficiency, ref_bps) {
        Ok(need) => need,
        Err(why) => {
            return unscored(
                input,
                &channels,
                None,
                format!("the need cannot be formed: {why}"),
            );
        }
    };
    let Some(used) = need.used() else {
        let why = format!(
            "the link's need is not known, and the radio's band gives no rate at its present width ({} MHz)",
            link.current.width_mhz
        );
        return unscored(input, &channels, Some(need), why);
    };
    let ctx = Ctx::new(input, used);
    let achieved = need::achieved(&input.achieved, used.0, used.1);
    let mut drafts = Vec::new();
    let mut not_scored = Vec::new();
    for (channel, detections) in &channels {
        match ctx.score(channel, *detections) {
            Ok(draft) => drafts.push(draft),
            Err(reason) => not_scored.push(NotScored {
                channel: *channel,
                reason,
            }),
        }
    }
    decide::decide(&ctx, need, achieved, drafts, not_scored)
}

/// A scored channel with what the decision reads of it beyond its figures.
#[derive(Clone, Debug)]
struct Draft {
    scored: Scored,
    figured: Ends<Figured>,
    is_current: bool,
    /// Ranked for a move: a possible target, or `for_the_master`.
    rankable: bool,
    /// Not a possible target only because the master cannot be asked: what
    /// the specification calls a recommendation to whoever controls the
    /// master, which Nocturne cannot write.
    for_the_master: bool,
    /// Preparing the slave's list is all it takes to offer it.
    unprepared: bool,
}

/// Everything one evaluation computes with.
struct Ctx<'a> {
    input: &'a EngineInput,
    arith: Arith<'a>,
    /// The need in each direction, `ref` where it is not known.
    need: (f64, f64),
    master: EndEvidence<'a>,
    slave: EndEvidence<'a>,
    others: Vec<Other<'a>>,
}

impl<'a> Ctx<'a> {
    fn new(input: &'a EngineInput, need: (f64, f64)) -> Ctx<'a> {
        let link = &input.link;
        let policy = &input.policy;
        Ctx {
            input,
            arith: arith(link, policy),
            need,
            master: EndEvidence::new(End::Master, &link.master, policy, &[]),
            slave: EndEvidence::new(End::Slave, &link.slave, policy, &[]),
            others: input
                .others
                .iter()
                .map(|other| Other::new(other, input))
                .collect(),
        }
    }

    fn blind(&self) -> bool {
        !(self.master.observed && self.slave.observed)
    }

    fn score(&self, c: &Channel, detections: u32) -> Result<Draft, String> {
        if let Some(why) = c.fault() {
            return Err(format!("not a channel: {why}"));
        }
        let link = &self.input.link;
        let current = &link.current;
        // The uplink is received at the master and sent by the slave, the
        // downlink the other way round.
        let (up_term, up_assumed) = rules::power_term(&link.slave, End::Slave, current, c);
        let (down_term, down_assumed) = rules::power_term(&link.master, End::Master, current, c);
        let case = |power_term| Case {
            channel: c,
            present: current,
            power_term,
            beside: &[],
            beside_now: &[],
        };
        let master = self.master.figures(&case(up_term), &self.arith)?;
        let slave = self.slave.figures(&case(down_term), &self.arith)?;
        let (down_bps, up_bps) = (slave.figures.rate_bps, master.figures.rate_bps);
        let q = share(down_bps, up_bps, self.need);
        let (harm, harm_assumed) = self.harm(c);
        let radar = rules::radar_status(self.input, c);
        let priced = u32::from(radar != Radar::NotRadar) + detections.min(RADAR_DETECTIONS_COUNTED);
        let k_dfs = 1.0 - RADAR_PRICE * f64::from(priced);
        let a = q * k_dfs - harm;
        let is_current = c == current;
        let lowest = link
            .rates
            .lowest_snr_db()
            .expect("a table without a fault has a modulation");
        let judged = if is_current {
            rules::Judged::current()
        } else {
            rules::not_a_target(self.input, c, &master, &slave, lowest)
        };
        let for_the_master = judged.only_the_master_unseen;
        let rankable = judged.reasons.is_empty() || for_the_master;
        // Doubled where an end is blind, and for a recommendation to somebody
        // else also where surveys from before the master could no longer be
        // asked show its end; and a radar channel is shown with what it would
        // have had to clear, twice what a clear one must. A master that cannot
        // be asked makes every channel's status unknown, the present one's
        // too: a recommendation to whoever controls it goes by the list that
        // was read, or it would have to gain twice what a move of a link must
        // whose slave is the end that cannot be asked.
        let policy = &self.input.policy;
        let one_ended = self.blind() || link.master.radio.is_none();
        let clear = rules::radar_status_read(self.input, c) == Radar::NotRadar;
        let required =
            policy.min_gain * if one_ended { 2.0 } else { 1.0 } * if clear { 1.0 } else { 2.0 };
        let mut assumed = Vec::new();
        let named = master
            .assumed
            .iter()
            .chain(&slave.assumed)
            .chain(down_assumed.iter())
            .chain(up_assumed.iter())
            .chain(&harm_assumed);
        for what in named {
            if !assumed.contains(what) {
                assumed.push(what.clone());
            }
        }
        // Every figure an input carries was held to be finite, and so was
        // every rate: this is the last look before one leaves the engine.
        if ![q, harm, a, required].iter().all(|x| x.is_finite()) {
            return Err(format!("the score of {c} is not a finite figure"));
        }
        Ok(Draft {
            scored: Scored {
                channel: *c,
                radar,
                down_bps,
                up_bps,
                q,
                harm,
                a,
                k_dfs,
                detections,
                gain: None,
                required,
                evidence: Ends {
                    master: master.class,
                    slave: slave.class,
                },
                ends: Ends {
                    master: master.figures,
                    slave: slave.figures,
                },
                not_a_target: judged.reasons,
                slave_unseen: link.slave.radio.is_none(),
                master_unseen: link.master.radio.is_none(),
                assumed,
                rank: None,
                scan_cannot_tell: Vec::new(),
            },
            figured: Ends { master, slave },
            is_current,
            rankable,
            for_the_master,
            unprepared: judged.only_unprepared,
        })
    }

    /// What this link on `c` takes from the operator's other links, against
    /// where it is now: staying takes nothing. A link whose own figures cannot
    /// be computed is left out, and that is named.
    fn harm(&self, c: &Channel) -> (f64, Vec<String>) {
        let mut terms = Vec::new();
        let mut assumed = Vec::new();
        if *c == self.input.link.current {
            return (0.0, assumed);
        }
        for other in &self.others {
            // Out of its reach this link takes nothing from it, whatever that
            // link's figures are and whether or not anybody knows them.
            if !other.reached_from(c) {
                continue;
            }
            match other.loss_with(c) {
                Ok(loss) => {
                    terms.push(loss);
                    assumed.extend(other.rests_on(c));
                }
                Err(why) => assumed.push(format!("the harm to link {}: {why}", other.link.id)),
            }
        }
        // In an order of their own, as everything taken from a list is.
        assumed.sort();
        (need::total(terms), assumed)
    }

    /// How far `c` lies from the nearest network any survey of this link
    /// heard and from the nearest of the operator's own radios, kHz; `None`
    /// where there is neither.
    fn gap_khz(&self, c: &Channel) -> Option<i64> {
        let span = c.span();
        let link = &self.input.link;
        let own = link
            .master
            .own
            .iter()
            .chain(&link.slave.own)
            .filter(|radio| radio.channel.fault().is_none())
            .map(|radio| radio.channel.span());
        self.master
            .heard
            .iter()
            .chain(&self.slave.heard)
            .copied()
            .chain(own)
            .map(|other| distance(&span, &other))
            .min()
    }
}

/// Another link at a shared site, ready to be scored on its own channel with
/// this link's radios wherever this link might go.
struct Other<'a> {
    link: &'a LinkInput,
    /// The channel this link is on now.
    from: &'a Channel,
    arith: Arith<'a>,
    need: Result<(f64, f64), String>,
    /// What stood in for a measurement in that need.
    need_assumed: Vec<&'static str>,
    master: EndEvidence<'a>,
    slave: EndEvidence<'a>,
    /// This link's radios at that link's ends, on the channel this link is on
    /// now.
    couplings: Vec<(End, Source)>,
    /// Why nobody can say what they take from it: it is on no channel, or one
    /// of them has no level.
    fault: Option<String>,
    /// That link's `Q` as things are.
    now: Result<f64, String>,
    /// What an assumption stood in for in it, wherever this link goes.
    assumed: Vec<String>,
}

impl<'a> Other<'a> {
    fn new(other: &'a OtherLink, input: &'a EngineInput) -> Other<'a> {
        let link = &other.link;
        let policy = &input.policy;
        let addresses = |end: End| -> Vec<String> {
            other
                .couplings
                .iter()
                .filter(|coupling| coupling.end == end)
                .flat_map(|coupling| coupling.addresses.iter().cloned())
                .collect()
        };
        let master = EndEvidence::new(End::Master, &link.master, policy, &addresses(End::Master));
        let slave = EndEvidence::new(End::Slave, &link.slave, policy, &addresses(End::Slave));
        let need = need::need(
            &link.need,
            policy.headroom,
            policy.mac_efficiency,
            link.rates.top_bps(link.current.width_mhz, link.nss),
        );
        let need_assumed = need.as_ref().map_or_else(|_| Vec::new(), assumed_in_need);
        let need = need.and_then(|need| {
            need.used().ok_or_else(|| {
                "its need is not known and its table has no rate at its width".into()
            })
        });
        let mut couplings = Vec::new();
        // In an order of their own, as the site's radios are.
        let mut given: Vec<&Coupling> = other
            .couplings
            .iter()
            .filter(|coupling| !coupling.synchronised)
            .collect();
        given.sort_by(|a, b| {
            (a.end == End::Slave)
                .cmp(&(b.end == End::Slave))
                .then_with(|| a.name.cmp(&b.name))
                .then_with(|| end::level_order(a.coupled_dbm, b.coupled_dbm))
                .then_with(|| a.addresses.cmp(&b.addresses))
        });
        // Its channel comes from a device's read.
        let mut fault = link
            .current
            .fault()
            .filter(|_| !given.is_empty())
            .map(|why| format!("its channel is not one: {why}"));
        for coupling in given {
            let at = match coupling.end {
                End::Master => &master,
                End::Slave => &slave,
            };
            match at.coupling(
                &coupling.name,
                &coupling.addresses,
                coupling.coupled_dbm,
                policy.own_coupled_dbm,
            ) {
                Ok((coupled_dbm, assumed)) => couplings.push((
                    coupling.end,
                    Source {
                        name: coupling.name.clone(),
                        channel: input.link.current,
                        coupled_dbm,
                        assumed,
                    },
                )),
                Err(why) => {
                    fault.get_or_insert(why);
                }
            }
        }
        let mut model = Other {
            link,
            from: &input.link.current,
            arith: arith(link, policy),
            need,
            need_assumed,
            master,
            slave,
            couplings,
            fault,
            now: Err(String::new()),
            assumed: Vec::new(),
        };
        model.now = model.share_with(model.from);
        model.assumed = model.own_assumed();
        model
    }

    /// This link's radios that reach that link's channel from `c`.
    fn reaching<'s>(&'s self, c: &'s Channel) -> impl Iterator<Item = &'s (End, Source)> {
        self.couplings.iter().filter(move |(_, source)| {
            let there = Source {
                channel: *c,
                ..source.clone()
            };
            there.adds(&self.link.current, &self.arith).is_some()
        })
    }

    /// Whether this link reaches that one from `c`. Where that link is on no
    /// channel, or a coupling has no level, it cannot be shown not to.
    fn reached_from(&self, c: &Channel) -> bool {
        self.fault.is_some() || self.reaching(c).next().is_some()
    }

    /// What that link loses with this one on `c`.
    fn loss_with(&self, c: &Channel) -> Result<f64, String> {
        let now = self.now.clone()?;
        Ok((now - self.share_with(c)?).max(0.0))
    }

    /// What that link's own figures rest on that nobody measured. Each of
    /// them can hide what this link would take from it: a stranger its scan
    /// decoded, counted as always sending, leaves it nothing to lose, and a
    /// channel beside it reads as one that harms nobody. The top rate that
    /// stands in for a need nobody knows is far more than most links need, and
    /// a loss that is all a slow link carries reads as a small share of it.
    ///
    /// Of an end with a survey only: one without has its present figures, and
    /// they were read on the channel they are used for.
    fn own_assumed(&self) -> Vec<String> {
        let current = &self.link.current;
        let case = Case {
            channel: current,
            present: current,
            power_term: 0.0,
            beside: &[],
            beside_now: &[],
        };
        let mut assumed: Vec<String> = [&self.master, &self.slave]
            .into_iter()
            .filter(|evidence| evidence.observed)
            .filter_map(|evidence| evidence.figures(&case, &self.arith).ok())
            .flat_map(|figured| figured.assumed)
            .collect();
        assumed.extend(self.need_assumed.iter().map(|what| (*what).to_string()));
        assumed
    }

    /// What the loss it would have with this link on `c` rests on that
    /// nobody measured. `c` is in reach of it.
    fn rests_on(&self, c: &Channel) -> Vec<String> {
        let mut assumed: Vec<String> = self
            .assumed
            .iter()
            .map(|what| format!("the harm to link {}: {what}", self.link.id))
            .collect();
        for (at, source) in self.reaching(c) {
            if source.assumed {
                assumed.push(format!(
                    "coupling of {} into link {}",
                    source.name, self.link.id
                ));
            }
            let evidence = match at {
                End::Master => &self.master,
                End::Slave => &self.slave,
            };
            if !evidence.observed {
                assumed.push(format!(
                    "the harm to link {} at its {}, which has no survey",
                    self.link.id,
                    end::word(*at)
                ));
            }
        }
        assumed
    }

    /// That link's `Q` on its own channel with this link on `at`.
    fn share_with(&self, at: &Channel) -> Result<f64, String> {
        // Judged first: a width no radio has is also why that link's table has
        // no rate for it, and its need no figure.
        if let Some(why) = &self.fault {
            return Err(why.clone());
        }
        if let Some(why) = no_rate(self.link) {
            return Err(why);
        }
        let need = self.need.clone()?;
        let current = &self.link.current;
        let radios = |end: End, on: &Channel| -> Vec<Source> {
            self.couplings
                .iter()
                .filter(|(at_end, _)| *at_end == end)
                .map(|(_, source)| Source {
                    channel: *on,
                    ..source.clone()
                })
                .collect()
        };
        let rate = |evidence: &EndEvidence| -> Result<f64, String> {
            let figured = evidence.figures(
                &Case {
                    channel: current,
                    present: current,
                    power_term: 0.0,
                    beside: &radios(evidence.end, at),
                    beside_now: &radios(evidence.end, self.from),
                },
                &self.arith,
            )?;
            Ok(figured.figures.rate_bps)
        };
        let up_bps = rate(&self.master)?;
        let down_bps = rate(&self.slave)?;
        Ok(share(down_bps, up_bps, need))
    }
}

/// What stood in for a measurement in a neighbour's need: an even split of
/// the airtime, and the top rate for a need that is not known. Of the link
/// being evaluated a proposal says the second in its own sentence
/// ([`Need::unknown_words`]); of a neighbour nothing else would.
fn assumed_in_need(need: &Need) -> Vec<&'static str> {
    let not_known = match (need.down_bps, need.up_bps) {
        (Some(_), Some(_)) => None,
        (None, None) => Some("its need is not known"),
        (None, Some(_)) => Some("what its downlink needs is not known"),
        (Some(_), None) => Some("what its uplink needs is not known"),
    };
    let split = need.split_assumed().then_some("the airtime split");
    split.into_iter().chain(not_known).collect()
}

fn arith<'a>(link: &'a LinkInput, policy: &'a Policy) -> Arith<'a> {
    Arith {
        table: &link.rates,
        nss: link.nss,
        leak: &policy.leak,
        quiet_bin_dbm: policy.bins.quiet_bin_dbm,
    }
}

/// `Q`: the share of its need the worse direction gets, each capped at 1.
fn share(down_bps: f64, up_bps: f64, (need_down, need_up): (f64, f64)) -> f64 {
    of_need(down_bps, need_down).min(of_need(up_bps, need_up))
}

/// A share of the need in whole millionths, halves away from zero: every
/// such figure is held against a threshold this way, so that one that meets
/// it on paper and lands a few units in the last place under it in floating
/// point meets it, on every machine alike. `None` for NaN, which meets
/// nothing.
fn millionths(x: f64) -> Option<i64> {
    // `as` saturates, so the infinities become the ends of the range.
    (!x.is_nan()).then(|| (x * 1_000_000.0).round() as i64)
}

/// `x >= t`, in whole millionths.
fn at_least(x: f64, t: f64) -> bool {
    matches!((millionths(x), millionths(t)), (Some(x), Some(t)) if x >= t)
}

/// A signed figure as a sentence shows it. One that rounds to nothing is
/// nothing: "would gain -0.000" says neither that a channel is worse nor that
/// it is the same.
fn shown(x: f64, places: usize) -> String {
    let text = format!("{x:.places$}");
    match text.strip_prefix('-') {
        Some(rest) if rest.bytes().all(|b| matches!(b, b'0' | b'.')) => rest.to_string(),
        _ => text,
    }
}

/// The distance between two spans, kHz: 0 where they overlap.
fn distance(a: &Span, b: &Span) -> i64 {
    if a.overlaps(b) {
        0
    } else {
        (b.lo_khz - a.hi_khz).max(a.lo_khz - b.hi_khz)
    }
}

/// The channels to score, each once with its largest count of detections,
/// the current channel among them: lowest first, so that nothing depends on
/// the order they were given in.
fn channels(input: &EngineInput) -> Vec<(Channel, u32)> {
    let mut by_key: BTreeMap<(i64, u32, u32), (Channel, u32)> = BTreeMap::new();
    by_key.insert(key(&input.link.current), (input.link.current, 0));
    for candidate in &input.candidates {
        let entry = by_key
            .entry(key(&candidate.channel))
            .or_insert((candidate.channel, 0));
        entry.1 = entry.1.max(candidate.detections);
    }
    by_key.into_values().collect()
}

/// A channel's place in every order that must not depend on how the input
/// was given: centre, then width, then control frequency.
fn key(channel: &Channel) -> (i64, u32, u32) {
    (channel.centre_mhz(), channel.width_mhz, channel.control_mhz)
}

/// Why nothing at all can be scored, where a figure that would reach every
/// channel is not one.
fn fault(input: &EngineInput) -> Option<String> {
    let policy = &input.policy;
    let figures = [
        ("headroom", policy.headroom),
        ("mac_efficiency", policy.mac_efficiency),
        ("fade_margin_db", policy.fade_margin_db),
        ("own_coupled_dbm", policy.own_coupled_dbm),
        ("min_gain", policy.min_gain),
        ("min_ratio", policy.min_ratio),
        ("sufficient", policy.sufficient),
        ("explained_within", policy.explained_within),
        ("quiet_bin_dbm", policy.bins.quiet_bin_dbm),
        ("assumed_busy", policy.bins.assumed_busy),
        ("assumed_level_db", policy.bins.assumed_level_db),
    ];
    if let Some((name, _)) = figures.iter().find(|(_, x)| !x.is_finite()) {
        return Some(format!("the setting {name} is not a finite figure"));
    }
    if !(policy.headroom > 0.0 && policy.mac_efficiency > 0.0 && policy.min_ratio > 0.0) {
        return Some("headroom, mac_efficiency and min_ratio must be over 0".into());
    }
    // 70 written for 0.7 would leave every link with more than it needs, and
    // 15 for 0.15 would have the surveys explain whatever a link does.
    let shares = [
        ("mac_efficiency", policy.mac_efficiency),
        ("min_gain", policy.min_gain),
        ("sufficient", policy.sufficient),
        ("explained_within", policy.explained_within),
        ("assumed_busy", policy.bins.assumed_busy),
    ];
    if let Some((name, _)) = shares.iter().find(|(_, x)| !(0.0..=1.0).contains(x)) {
        return Some(format!("the setting {name} is not a fraction"));
    }
    if policy.leak.iter().any(|step| !step.db.is_finite()) {
        return Some("a step of the leak is not a finite figure".into());
    }
    if policy
        .leak
        .windows(2)
        .any(|pair| pair[0].under_mhz >= pair[1].under_mhz)
    {
        return Some("the steps of the leak are not in rising order".into());
    }
    no_rate(&input.link)
}

/// Why a link has a rate on no channel, whatever it hears there.
fn no_rate(link: &LinkInput) -> Option<String> {
    let streams = || (link.nss == 0).then(|| "the link reports no spatial stream".to_string());
    link.rates.fault().or_else(streams)
}

/// The answer where nothing can be scored.
fn unscored(
    input: &EngineInput,
    channels: &[(Channel, u32)],
    need: Option<Need>,
    why: String,
) -> Outcome {
    let observed = |end: &EndInput| end.surveys.iter().any(|s| s.survey.ok);
    Outcome {
        need,
        achieved: None,
        current: None,
        candidates: Vec::new(),
        not_scored: channels
            .iter()
            .map(|(channel, _)| NotScored {
                channel: *channel,
                reason: why.clone(),
            })
            .collect(),
        decision: Decision::Stay,
        why,
        best: None,
        base: None,
        gain: None,
        required: None,
        trial: false,
        held_by: Vec::new(),
        findings: Vec::new(),
        assumed: input.assumed.clone(),
        one_sided: !(observed(&input.link.master) && observed(&input.link.slave)),
    }
}
