//! The ranking of the possible targets and the current channel
//! (`docs/dev/spec-radio.md`, "The operator's other links"); on a link whose
//! master cannot be asked, of the channels only that keeps from being
//! possible targets.
//!
//! By `A`, highest first. Among channels within 0.001 of each other the
//! current channel comes first; then the lower `harm`; then a channel on
//! which this link's own history shows it achieved its need; then the wider
//! gap to the nearest network any survey heard and to the nearest of the
//! operator's own radios; and only then the lower frequency. A tie among
//! channels on which nothing was decoded is "equal as far as the scan can
//! tell": with a `networks` survey every such channel scores the same, and a
//! rule that sent each such tie to the lowest frequency would propose one
//! channel to every link in a town.
//!
//! The order depends on the figures alone, never on the order the channels
//! were given in: ties are grouped from the highest `A` down, each group
//! anchored on its first, and every key is total.

use std::cmp::{Ordering, Reverse};

use super::output::Class;
use super::{Ctx, Draft, key, millionths};

/// Within 0.001 of each other, in whole millionths.
const TIE_MILLIONTHS: i64 = 1_000;

/// The tie-breakers, in order: the current channel, the lower harm, the
/// link's own history, the wider gap, the lower frequency.
type TieKey = (
    Reverse<bool>,
    i64,
    Reverse<bool>,
    Reverse<i64>,
    (i64, u32, u32),
);

fn tie_key(ctx: &Ctx, draft: &Draft) -> TieKey {
    let c = &draft.scored.channel;
    let history = ctx
        .input
        .achieved_need_on
        .iter()
        .any(|done| done.span() == c.span());
    (
        Reverse(draft.is_current),
        millionths(draft.scored.harm).unwrap_or(i64::MAX),
        Reverse(history),
        Reverse(ctx.gap_khz(c).unwrap_or(i64::MAX)),
        key(c),
    )
}

/// Ranks the drafts that may be moved to and the current channel, filling
/// each one's `rank` and `scan_cannot_tell`, and returns their indices in rank
/// order.
pub(super) fn rank(ctx: &Ctx, drafts: &mut [Draft]) -> Vec<usize> {
    let keys: Vec<TieKey> = drafts.iter().map(|draft| tie_key(ctx, draft)).collect();
    // In whole millionths, as every share is held: two channels equal on
    // paper whose figures differ in the last digit must not choose the
    // anchor of a tie, or whether a third joins it, by that digit.
    let a: Vec<i64> = drafts.iter().map(a_millionths).collect();
    let mut ranked: Vec<usize> = (0..drafts.len())
        .filter(|&i| drafts[i].is_current || drafts[i].rankable)
        .collect();
    ranked.sort_by(|&x, &y| a[y].cmp(&a[x]).then_with(|| keys[x].cmp(&keys[y])));

    let mut groups: Vec<Vec<usize>> = Vec::new();
    for i in ranked {
        match groups.last_mut() {
            Some(group) if a[group[0]].saturating_sub(a[i]) <= TIE_MILLIONTHS => group.push(i),
            _ => groups.push(vec![i]),
        }
    }

    let mut order = Vec::new();
    for mut group in groups {
        group.sort_by(|&x, &y| keys[x].cmp(&keys[y]));
        let undecoded: Vec<usize> = group
            .iter()
            .copied()
            .filter(|&i| !drafts[i].is_current && nothing_decoded(ctx, &drafts[i]))
            .collect();
        if undecoded.len() > 1 {
            let channels: Vec<_> = undecoded
                .iter()
                .map(|&i| drafts[i].scored.channel)
                .collect();
            for (n, &i) in undecoded.iter().enumerate() {
                drafts[i].scored.scan_cannot_tell = channels
                    .iter()
                    .enumerate()
                    .filter(|(m, _)| *m != n)
                    .map(|(_, channel)| *channel)
                    .collect();
            }
        }
        order.extend(group);
    }
    for (place, &i) in order.iter().enumerate() {
        drafts[i].scored.rank = Some(u32::try_from(place + 1).unwrap_or(u32::MAX));
    }
    order
}

/// `A` in whole millionths: the order of every list of channels by `A`.
/// `A` is finite wherever a channel was scored.
fn a_millionths(draft: &Draft) -> i64 {
    millionths(draft.scored.a).unwrap_or(i64::MIN)
}

/// Highest `A` first; of equal ones, the lowest channel.
pub(super) fn by_a(x: &Draft, y: &Draft) -> Ordering {
    a_millionths(y)
        .cmp(&a_millionths(x))
        .then_with(|| key(&x.scored.channel).cmp(&key(&y.scored.channel)))
}

/// Whether `lower` is as good as `higher`, which scores no less: no order by
/// `A` tells them apart.
pub(super) fn ties(higher: &Draft, lower: &Draft) -> bool {
    a_millionths(higher).saturating_sub(a_millionths(lower)) <= TIE_MILLIONTHS
}

/// Nothing was decoded on it at every end that was surveyed, and some end
/// was.
fn nothing_decoded(ctx: &Ctx, draft: &Draft) -> bool {
    let ends = [
        (ctx.master.observed, draft.scored.evidence.master),
        (ctx.slave.observed, draft.scored.evidence.slave),
    ];
    ends.iter().any(|(observed, _)| *observed)
        && ends
            .iter()
            .filter(|(observed, _)| *observed)
            .all(|(_, class)| *class == Class::NothingDecoded)
}
