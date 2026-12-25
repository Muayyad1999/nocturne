//! When to move (`docs/dev/spec-radio.md`, "When to move").
//!
//! ```text
//! base     = max( A(cur), k_dfs(cur) * Qach(cur) )      A(cur) alone where Qach is unknown
//! gain     = A(best) - base
//! required = min_gain * (2 if an end is blind)           (and twice that for a radar channel)
//! qualifies today = gain >= required AND A(best) >= min_ratio * base
//! ```
//!
//! The baseline is the better of what the surveys predict for the current
//! channel and what the link really does there, so that a faint network
//! that transmits one percent of the time cannot make every link "gain" by
//! moving. Nothing here moves anything: a qualifying gain is a proposal for a
//! person, and rows 2 to 7 say how far its evidence goes.

use std::collections::BTreeSet;

use crate::channel::Radar;
use crate::need::Need;
use crate::survey::End;

use super::end::{EndEvidence, word};
use super::output::{Class, Decision, Finding, FindingKind, NotScored, Outcome};
use super::{Ctx, Draft, at_least, key, millionths, rank, rules};

const DAY_MS: i64 = 86_400_000;
const HOUR_MS: i64 = 3_600_000;

pub(super) fn decide(
    ctx: &Ctx,
    need: Need,
    achieved: Option<f64>,
    mut drafts: Vec<Draft>,
    mut not_scored: Vec<NotScored>,
) -> Outcome {
    let input = ctx.input;
    let policy = &input.policy;
    not_scored.sort_by_key(|n| key(&n.channel));
    let order = rank::rank(ctx, &mut drafts);
    let mut assumed = Vec::new();
    for what in &input.assumed {
        name(&mut assumed, what);
    }
    if need.split_assumed() {
        name(&mut assumed, "the airtime split");
    }
    let mut outcome = Outcome {
        need: Some(need),
        achieved,
        current: None,
        candidates: Vec::new(),
        not_scored,
        decision: Decision::Stay,
        why: String::new(),
        best: None,
        base: None,
        gain: None,
        required: None,
        trial: false,
        held_by: Vec::new(),
        findings: coverage_findings(ctx),
        assumed,
        one_sided: ctx.blind(),
    };

    let Some(current) = drafts.iter().position(|draft| draft.is_current) else {
        let reason = outcome
            .not_scored
            .iter()
            .find(|n| n.channel == input.link.current)
            .map_or("", |n| n.reason.as_str());
        outcome.why = format!("the current channel cannot be scored: {reason}");
        finish(&mut outcome, drafts, &order);
        return outcome;
    };
    let (a_cur, k_cur) = (drafts[current].scored.a, drafts[current].scored.k_dfs);
    let base = achieved.map_or(a_cur, |qach| a_cur.max(k_cur * qach));
    outcome.base = Some(base);
    for draft in drafts.iter_mut().filter(|draft| !draft.is_current) {
        draft.scored.gain = Some(draft.scored.a - base);
    }
    let qualifies = |draft: &Draft| {
        draft
            .scored
            .gain
            .is_some_and(|gain| at_least(gain, draft.scored.required))
            && at_least(draft.scored.a, policy.min_ratio * base)
    };

    if let Some(qach) = achieved
        && over(qach - a_cur, policy.explained_within)
    {
        outcome.findings.push(Finding {
            kind: FindingKind::SurveysOverstate,
            text: format!(
                "the surveys predict {} {:.3} worse than the link achieves on it ({a_cur:.3} against \
                 {qach:.3}): they count something that is not hurting this link",
                drafts[current].scored.channel,
                qach - a_cur
            ),
        });
    }
    let bottleneck = bottleneck(ctx, &drafts[current]);
    if let Some(end) = bottleneck {
        outcome.findings.push(Finding {
            kind: FindingKind::BlindBottleneck,
            text: format!(
                "the worse direction is received at the {end}, which has no survey: no channel can \
                 be shown to serve it better than the present one, and the problem is at the end \
                 that cannot be seen",
                end = word(end)
            ),
        });
    }
    if let Some(finding) = top_not_offered(ctx, &drafts, current, base, &qualifies) {
        outcome.findings.push(finding);
    }

    let best = order.iter().copied().find(|&i| !drafts[i].is_current);
    for i in [Some(current), best].into_iter().flatten() {
        for what in &drafts[i].scored.assumed {
            name(&mut outcome.assumed, what);
        }
    }
    if let Some(b) = best {
        outcome.best = Some(drafts[b].scored.channel);
        outcome.gain = drafts[b].scored.gain;
        outcome.required = Some(drafts[b].scored.required);
    }

    let sufficient = achieved.filter(|qach| at_least(*qach, policy.sufficient));
    let (decision, why) = match (sufficient, bottleneck, best) {
        (Some(qach), _, _) => (
            Decision::Stay,
            format!(
                "the link has what it needs: it achieves {qach:.3} of its need in its busy hours"
            ),
        ),
        (None, Some(end), _) => (
            Decision::Stay,
            format!(
                "the worse direction is received at the {}, which has no survey",
                word(end)
            ),
        ),
        (None, None, None) => (
            Decision::Stay,
            "no channel but the present one is a possible target".to_string(),
        ),
        (None, None, Some(b)) if !qualifies(&drafts[b]) => {
            let best = &drafts[b].scored;
            (
                Decision::Stay,
                format!(
                    "{} would gain {:.3} over {base:.3}, where a move needs {:.2} and {:.2} times the baseline",
                    best.channel,
                    best.a - base,
                    best.required,
                    policy.min_ratio
                ),
            )
        }
        (None, None, Some(b)) => (
            Decision::Proposal,
            format!(
                "{} would gain {:.3} over {base:.3}{}",
                drafts[b].scored.channel,
                drafts[b].scored.a - base,
                if drafts[b].for_the_master {
                    "; set it on the master: Nocturne cannot write it"
                } else {
                    ""
                }
            ),
        ),
    };
    outcome.decision = decision;
    outcome.why = why;

    if let (Decision::Proposal, Some(b)) = (decision, best) {
        let held = rows(ctx, &drafts[current], &drafts[b], achieved);
        let held_as_trial = held.iter().any(|(row, _)| *row == 2 || *row == 3);
        outcome.held_by = held.into_iter().map(|(_, text)| text).collect();
        let channel = drafts[b].scored.channel;
        let slave_unseen = drafts[b].scored.slave_unseen;
        let for_the_master = drafts[b].for_the_master;
        if for_the_master {
            outcome.findings.push(Finding {
                kind: FindingKind::MasterCannotBeAsked,
                text: format!(
                    "Nocturne can read nothing of the master and cannot write it: {channel} is a \
                     recommendation for whoever controls the master. Set it on the master: Nocturne \
                     cannot write it. Whether the master may use {channel} (its own list, its radar \
                     marks, its power limit) could not be read, and is that person's to check{}",
                    if slave_unseen {
                        format!(
                            ", with that the slave looks on {} MHz: its list cannot be read either",
                            channel.control_mhz
                        )
                    } else {
                        String::new()
                    }
                ),
            });
        } else if slave_unseen {
            outcome.findings.push(Finding {
                kind: FindingKind::SlaveCannotFollow,
                text: format!(
                    "Nocturne cannot read the slave's list: approving states that the slave looks on {} MHz",
                    channel.control_mhz
                ),
            });
        }
        outcome.trial =
            held_as_trial || slave_unseen || for_the_master || !outcome.assumed.is_empty();
    }
    finish(&mut outcome, drafts, &order);
    outcome
}

/// Names an assumption once.
fn name(assumed: &mut Vec<String>, what: &str) {
    if !assumed.iter().any(|there| there == what) {
        assumed.push(what.to_string());
    }
}

/// `x > t`, in whole millionths.
fn over(x: f64, t: f64) -> bool {
    matches!((millionths(x), millionths(t)), (Some(x), Some(t)) if x > t)
}

/// The end that cannot be seen, where the direction it receives is the worse
/// one on the current channel and short of its need: no candidate can be
/// shown better than now there, so nothing beats the current channel.
fn bottleneck(ctx: &Ctx, current: &Draft) -> Option<End> {
    let (need_down, need_up) = ctx.need;
    let down = millionths(current.scored.down_bps.min(need_down) / need_down)?;
    let up = millionths(current.scored.up_bps.min(need_up) / need_up)?;
    if !ctx.slave.observed && down < 1_000_000 && down <= up {
        Some(End::Slave)
    } else if !ctx.master.observed && up < 1_000_000 && up <= down {
        Some(End::Master)
    } else {
        None
    }
}

/// Where the best-scoring channel is one Nocturne will not move to and it
/// would have qualified: the figures, and why it is shown and not offered.
fn top_not_offered(
    ctx: &Ctx,
    drafts: &[Draft],
    current: usize,
    base: f64,
    qualifies: &dyn Fn(&Draft) -> bool,
) -> Option<Finding> {
    let top = drafts
        .iter()
        .filter(|draft| !draft.is_current)
        .min_by(|x, y| {
            rank::a_millionths(y)
                .cmp(&rank::a_millionths(x))
                .then_with(|| key(&x.scored.channel).cmp(&key(&y.scored.channel)))
        })?;
    let scored = &top.scored;
    // Offered: a possible target, or the recommendation for whoever controls
    // a master that cannot be asked.
    if top.rankable || !qualifies(top) {
        return None;
    }
    let gain = scored.a - base;
    let width_now = drafts[current].scored.channel.width_mhz;
    // A master that cannot be asked makes every channel's status unknown,
    // which says nothing of this one: what the lists that were read say of
    // it decides whether radar is why it is not offered.
    let radar = if scored.master_unseen {
        rules::radar_status_read(ctx.input, &scored.channel)
    } else {
        scored.radar
    };
    if radar != Radar::NotRadar {
        // Unknown is treated as radar, and is never called radar.
        let what = if radar == Radar::Radar {
            "it is a radar channel"
        } else {
            "its radar status is not known, which counts as a radar channel"
        };
        Some(Finding {
            kind: FindingKind::BestIsRadar,
            text: format!(
                "{} scores {:.3} and would gain {gain:.3}, over the {:.2} a radar channel would have \
                 to clear: {what}, shown with what it would cost and never offered",
                scored.channel, scored.a, scored.required
            ),
        })
    } else if scored.channel.width_mhz < width_now {
        Some(Finding {
            kind: FindingKind::NarrowerWouldServe,
            text: format!(
                "{} scores {:.3} and would gain {gain:.3} at a ratio of {:.2}: it is {} MHz wide where \
                 the link is {width_now}, and no width is changed, so it is shown and not offered",
                scored.channel,
                scored.a,
                scored.a / base,
                scored.channel.width_mhz
            ),
        })
    } else if scored
        .not_a_target
        .iter()
        .any(|why| why.starts_with("the slave does not look on"))
    {
        Some(Finding {
            kind: FindingKind::SlaveCannotFollow,
            text: format!(
                "{} would gain {gain:.3}, and the slave does not look on {}: prepare the slave first",
                scored.channel, scored.channel.control_mhz
            ),
        })
    } else {
        None
    }
}

/// A survey of an observed end that covered one frequency, or whose
/// coverage cannot be shown: it can rank no channel but the one it walked.
fn coverage_findings(ctx: &Ctx) -> Vec<Finding> {
    let mut findings = Vec::new();
    for evidence in [&ctx.master, &ctx.slave] {
        if !evidence.observed {
            continue;
        }
        // Every narrow survey, each description once and in an order of its
        // own: the first in the input's order would name one survey or
        // another for the same evidence.
        let narrow: BTreeSet<String> = evidence
            .surveys
            .iter()
            .filter_map(|survey| {
                let walked: BTreeSet<u32> = survey.covered.control_mhz.iter().copied().collect();
                if !survey.covered.known {
                    Some("what it walked cannot be shown".to_string())
                } else if walked.len() > 1 {
                    None
                } else if let Some(only) = walked.first() {
                    Some(format!("it covered one channel ({only} MHz)"))
                } else {
                    Some("it covered no channel".to_string())
                }
            })
            .collect();
        if !narrow.is_empty() {
            let surveys = if narrow.len() == 1 {
                "a survey"
            } else {
                "surveys"
            };
            let what = narrow.into_iter().collect::<Vec<_>>().join("; ");
            let order = match evidence.end {
                End::Slave => "the order is: prepare the slave's list, survey, evaluate",
                End::Master => {
                    "a master's survey covers the plain frequencies of its list, or its effective \
                     list where that read is checked"
                }
            };
            findings.push(Finding {
                kind: FindingKind::SurveyCoveredOneChannel,
                text: format!("{surveys} of the {}: {what}; {order}", word(evidence.end)),
            });
        }
    }
    findings
}

/// Rows 2 to 7 for a proposal: each that does not hold, with its number.
fn rows(ctx: &Ctx, current: &Draft, best: &Draft, achieved: Option<f64>) -> Vec<(u8, String)> {
    let input = ctx.input;
    let policy = &input.policy;
    let at = input.at;
    let best_channel = best.scored.channel;
    let mut held = Vec::new();

    // 2. Measured, in the busy hours, at both ends, for both channels.
    let weak: Vec<String> = [current, best]
        .iter()
        .flat_map(|draft| {
            [
                (End::Master, draft.scored.evidence.master),
                (End::Slave, draft.scored.evidence.slave),
            ]
            .into_iter()
            .filter(|(_, class)| *class != Class::Measured)
            .map(move |(end, class)| {
                format!(
                    "{} at the {}: {}",
                    draft.scored.channel,
                    word(end),
                    class.words()
                )
            })
        })
        .collect();
    if !weak.is_empty() {
        held.push((2, format!("row 2 (measured): {}", weak.join("; "))));
    }

    // 3. Both ends seen.
    let blind: Vec<&str> = [&ctx.master, &ctx.slave]
        .iter()
        .filter(|evidence| !evidence.observed)
        .map(|evidence| word(evidence.end))
        .collect();
    if !blind.is_empty() {
        held.push((
            3,
            format!(
                "row 3 (both ends seen): no survey at the {}",
                blind.join(" or the ")
            ),
        ));
    }

    // 4. Explained, both ways.
    let a_cur = current.scored.a;
    match achieved {
        None => held.push((
            4,
            "row 4 (explained): what the link achieves on its current channel is not known".to_string(),
        )),
        Some(qach) if over(qach - a_cur, policy.explained_within) => held.push((
            4,
            format!(
                "row 4 (explained): the surveys predict {} {:.3} worse than the link achieves on it \
                 ({a_cur:.3} against {qach:.3}): they count something that does not hurt it",
                current.scored.channel,
                qach - a_cur
            ),
        )),
        Some(qach) if over(a_cur - qach, policy.explained_within) => held.push((
            4,
            format!(
                "row 4 (explained): the surveys predict {} {:.3} better than the link achieves on it \
                 ({a_cur:.3} against {qach:.3}): the cause is something they did not see, or is not \
                 the channel",
                current.scored.channel,
                a_cur - qach
            ),
        )),
        Some(_) => {}
    }

    // 5. Persistence: days with a fresh survey of `best` that qualified,
    // never evaluations.
    let best_bins: BTreeSet<u32> = best_channel.span().bins().into_iter().collect();
    let window = i64::from(policy.persistence.window_days) * DAY_MS;
    let persisted = |evidence: &EndEvidence| -> (usize, bool) {
        let counted: Vec<_> = evidence
            .surveys
            .iter()
            .filter(|survey| best_bins.is_subset(&survey.keys))
            .filter(|survey| age(at, survey.started_at) <= window)
            .filter(|survey| {
                // No verdict: this evaluation is the one made when it was
                // stored, and it qualifies with this best.
                survey
                    .verdict
                    .as_ref()
                    .is_none_or(|verdict| verdict.qualified && verdict.best == Some(best_channel))
            })
            .collect();
        let days: BTreeSet<i64> = counted
            .iter()
            .map(|survey| survey.started_at.div_euclid(DAY_MS))
            .collect();
        (
            days.len(),
            counted.iter().any(|survey| survey.in_busy_hours),
        )
    };
    let (master_days, master_busy) = persisted(&ctx.master);
    let (slave_days, slave_busy) = persisted(&ctx.slave);
    let needed = policy.persistence.days as usize;
    if master_days < needed || slave_days < needed || !master_busy || !slave_busy {
        held.push((
            5,
            format!(
                "row 5 (persistence): surveys of {best_channel} that qualified on {} at the master \
                 and {} at the slave within the last {} days, where {} are needed at each end, one of \
                 them taken in the busy hours{}",
                days(master_days),
                days(slave_days),
                policy.persistence.window_days,
                days(needed),
                match (master_busy, slave_busy) {
                    (true, true) => "",
                    (false, true) => "; none at the master was",
                    (true, false) => "; none at the slave was",
                    (false, false) => "; none was",
                }
            ),
        ));
    }

    // 6. Coverage of the current channel by passive observations.
    let (master_passive, slave_passive) = (
        input.link.master.passive_busy_days,
        input.link.slave.passive_busy_days,
    );
    if master_passive < policy.coverage_days || slave_passive < policy.coverage_days {
        held.push((
            6,
            format!(
                "row 6 (coverage): passive observations of {} in the busy hours on {master_passive} \
                 days at the master and {slave_passive} at the slave; {} are needed at each end",
                current.scored.channel, policy.coverage_days
            ),
        ));
    }

    // 7. Fresh: the newest survey of `best` at each end, and every survey the
    // gain rests on.
    let max_age = i64::from(policy.survey_max_age_h) * HOUR_MS;
    let mut stale = Vec::new();
    for (evidence, cur_bins, best_counting) in [
        (
            &ctx.master,
            &current.figured.master.counting,
            &best.figured.master.counting,
        ),
        (
            &ctx.slave,
            &current.figured.slave.counting,
            &best.figured.slave.counting,
        ),
    ] {
        let end = word(evidence.end);
        let newest = evidence
            .surveys
            .iter()
            .filter(|survey| best_bins.is_subset(&survey.keys))
            .map(|survey| survey.started_at)
            .max();
        match newest {
            None => stale.push(format!("no survey of {best_channel} at the {end}")),
            Some(started) if age(at, started) > max_age => stale.push(format!(
                "the newest survey of {best_channel} at the {end} is {} hours old",
                age(at, started) / HOUR_MS
            )),
            Some(_) => {}
        }
        let rests_on: BTreeSet<u32> = cur_bins.iter().chain(best_counting).copied().collect();
        let oldest = evidence
            .surveys
            .iter()
            .filter(|survey| !survey.keys.is_disjoint(&rests_on))
            .map(|survey| age(at, survey.started_at))
            .max();
        if let Some(oldest) = oldest.filter(|oldest| *oldest > window) {
            stale.push(format!(
                "a survey of the {end} the gain rests on is {} days old",
                oldest / DAY_MS
            ));
        }
    }
    if !stale.is_empty() {
        held.push((7, format!("row 7 (fresh): {}", stale.join("; "))));
    }
    held
}

/// "1 day", "3 different days".
fn days(n: usize) -> String {
    if n == 1 {
        "1 day".to_string()
    } else {
        format!("{n} different days")
    }
}

/// How long ago, never less than nothing.
fn age(at: i64, started: i64) -> i64 {
    at.saturating_sub(started).max(0)
}

/// Fills the scored channels into the answer: the current channel, the
/// possible targets in rank order, then the rest, highest `a` first.
fn finish(outcome: &mut Outcome, drafts: Vec<Draft>, order: &[usize]) {
    let mut slots: Vec<Option<Draft>> = drafts.into_iter().map(Some).collect();
    let mut candidates = Vec::new();
    for &i in order {
        if let Some(draft) = slots[i].take() {
            if draft.is_current {
                outcome.current = Some(draft.scored);
            } else {
                candidates.push(draft.scored);
            }
        }
    }
    let mut rest: Vec<Draft> = slots.into_iter().flatten().collect();
    rest.sort_by(|x, y| {
        rank::a_millionths(y)
            .cmp(&rank::a_millionths(x))
            .then_with(|| key(&x.scored.channel).cmp(&key(&y.scored.channel)))
    });
    candidates.extend(rest.into_iter().map(|draft| draft.scored));
    outcome.candidates = candidates;
}
