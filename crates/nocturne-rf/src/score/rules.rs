//! Scored, and not a possible target: rules 1 to 9 of "Three kinds of
//! candidate" (`docs/dev/spec-radio.md`), and the two figures they share
//! with the arithmetic: a channel's radar status, and the power its
//! transmitter gives up there.
//!
//! Where the slave cannot be asked, nothing is known of its list: rules 1, 2
//! and 4 judge the master alone and the candidate carries
//! `radio_slave_unseen`; rule 8 takes the slave's power mode as one that does
//! not lower its power, because unknown is not "no"; and rule 9 cannot find
//! both radios saying they are installed indoors.
//!
//! Where the master cannot be asked, rules 1 and 2 make no channel a
//! possible target: nothing of the master's list, radar marks or power is
//! known, and Nocturne changes nothing on a master it cannot read. The other
//! rules judge the slave as they always do, and a channel that only the
//! master's being unseen keeps from being a possible target is what the
//! specification calls a recommendation "to whoever controls the master"
//! (`Judged::only_the_master_unseen`).

use crate::channel::{Channel, Radar, Span, rows_spanned};
use crate::level::meets;
use crate::survey::End;

use super::end::{Figured, word};
use super::input::{EndInput, EngineInput, RadioFacts};
use super::output::Class;

/// The rows of a radio's list that may be read: a list that has not met a
/// real device is treated exactly as one that could not be read.
pub(super) fn checked_rows(facts: &RadioFacts) -> Option<&[crate::channel::ListRow]> {
    facts
        .allowed
        .as_ref()
        .filter(|list| list.checked)
        .map(|list| list.rows.as_slice())
}

/// The radio status of `c` from the lists that can be read: radar where any
/// says so; unknown where any row carries no mark, a stretch lies on no row,
/// or a list that counts could not be read; clear only where every list that
/// counts says so. The slave's counts only where it can be asked.
pub(super) fn radar_status(input: &EngineInput, c: &Channel) -> Radar {
    let link = &input.link;
    let mut status = Radar::NotRadar;
    for (end, input) in [(End::Master, &link.master), (End::Slave, &link.slave)] {
        let here = match (&input.radio, end) {
            // The master owns the frequency: without its list nothing is
            // known. A slave that cannot be asked leaves the master alone.
            (None, End::Master) => Radar::Unknown,
            (None, End::Slave) => continue,
            (Some(facts), _) => match checked_rows(facts) {
                Some(rows) => rows_spanned(c, rows).radar(),
                None => Radar::Unknown,
            },
        };
        status = match (status, here) {
            (Radar::Radar, _) | (_, Radar::Radar) => Radar::Radar,
            (Radar::Unknown, _) | (_, Radar::Unknown) => Radar::Unknown,
            _ => Radar::NotRadar,
        };
    }
    status
}

/// What the lists that were read say of `c`: as [`radar_status`], with an
/// end that cannot be asked left out rather than read as unknown. Only for
/// saying why a channel is not offered, never for pricing or choosing one.
pub(super) fn radar_status_read(input: &EngineInput, c: &Channel) -> Radar {
    let link = &input.link;
    let mut status = Radar::NotRadar;
    for end in [&link.master, &link.slave] {
        let Some(facts) = &end.radio else {
            continue;
        };
        let here = match checked_rows(facts) {
            Some(rows) => rows_spanned(c, rows).radar(),
            None => Radar::Unknown,
        };
        status = match (status, here) {
            (Radar::Radar, _) | (_, Radar::Radar) => Radar::Radar,
            (Radar::Unknown, _) | (_, Radar::Unknown) => Radar::Unknown,
            _ => Radar::NotRadar,
        };
    }
    status
}

/// What the transmitter `end` gives up on `c` against the channel in use, dB:
/// `max(0, row(o, cur) - row(o, c))`. Only less power: a higher limit is a
/// limit, not a setting. A device that does not lower its own power keeps
/// it (rule 8 decides). Where the transmitter's list cannot be read, or a
/// row has no figure, the term is 0 and an assumption, which is named.
pub(super) fn power_term(
    transmitter: &EndInput,
    end: End,
    current: &Channel,
    c: &Channel,
) -> (f64, Option<String>) {
    if c == current {
        return (0.0, None);
    }
    let assumed = || Some(format!("the {}'s permitted power on {c}", word(end)));
    let Some(rows) = transmitter.radio.as_ref().and_then(checked_rows) else {
        return (0.0, assumed());
    };
    if transmitter
        .radio
        .as_ref()
        .and_then(|facts| facts.bounds_power)
        != Some(true)
    {
        return (0.0, None);
    }
    match (
        rows_spanned(current, rows).power_dbm(),
        rows_spanned(c, rows).power_dbm(),
    ) {
        (Some(now), Some(there)) => (((i64::from(now) - i64::from(there)).max(0)) as f64, None),
        _ => (0.0, assumed()),
    }
}

/// Why a channel is not a possible target.
pub(super) struct Judged {
    /// Rule by rule; empty where it is a possible target.
    pub reasons: Vec<String>,
    /// The master cannot be asked, and that is all that keeps the channel
    /// from being a possible target: Nocturne cannot change such a link, and
    /// the channel is recommended to whoever controls the master.
    pub only_the_master_unseen: bool,
}

/// Why `c` is not a possible target, rule by rule.
/// `figures`: its scored figures at the master and at the slave.
pub(super) fn not_a_target(
    input: &EngineInput,
    c: &Channel,
    master: &Figured,
    slave: &Figured,
    lowest_snr_db: f64,
) -> Judged {
    let link = &input.link;
    // Rules 1 and 2 hold the master's own list, which nobody could read: no
    // channel is a target of a change, and none of it is the channel's
    // fault. Every other reason is.
    let unseen: Vec<String> = if link.master.radio.is_none() {
        vec![
            "radar status unknown: the master cannot be asked".to_string(),
            "the master cannot be asked: its own list is not known".to_string(),
        ]
    } else {
        Vec::new()
    };
    let others = judged(input, c, master, slave, lowest_snr_db);
    Judged {
        only_the_master_unseen: !unseen.is_empty() && others.is_empty(),
        reasons: unseen.into_iter().chain(others).collect(),
    }
}

/// Every reason but the two that a master that cannot be asked gives.
fn judged(
    input: &EngineInput,
    c: &Channel,
    master: &Figured,
    slave: &Figured,
    lowest_snr_db: f64,
) -> Vec<String> {
    let link = &input.link;
    let current = &link.current;
    let ends = [(End::Master, &link.master), (End::Slave, &link.slave)];
    let asked: Vec<(End, &RadioFacts)> = ends
        .iter()
        .filter_map(|(end, input)| input.radio.as_ref().map(|facts| (*end, facts)))
        .collect();
    let mut why = Vec::new();

    // 1. Radar: never the target of a change through this feature.
    for (end, facts) in &asked {
        match checked_rows(facts).map(|rows| rows_spanned(c, rows).radar()) {
            Some(Radar::NotRadar) => {}
            Some(Radar::Radar) => why.push(format!("radar channel at the {}", word(*end))),
            Some(Radar::Unknown) | None => {
                why.push(format!("radar status unknown at the {}", word(*end)))
            }
        }
    }

    // 2. In each list that can be asked, with its width.
    for (end, facts) in &asked {
        let name = word(*end);
        match &facts.allowed {
            None => why.push(format!("the {name}'s own list could not be read")),
            Some(list) if !list.checked => why.push(format!(
                "the {name}'s own list has not been checked against a real device"
            )),
            Some(list) => {
                let listed = list.rows.iter().any(|row| {
                    row.control_mhz == c.control_mhz && row.widths.contains(&c.width_mhz)
                });
                if !listed {
                    why.push(format!(
                        "not in the {name}'s own list at {} MHz",
                        c.width_mhz
                    ));
                }
            }
        }
    }

    // 3. Countries, and the states the profile refuses.
    for (end, facts) in &asked {
        if facts.country.is_none() {
            why.push(format!("the {} reports no country", word(*end)));
        }
        for sentence in &facts.refused {
            why.push(format!("the {}: {sentence}", word(*end)));
        }
    }
    if let [(_, master), (_, slave)] = asked.as_slice()
        && let (Some(m), Some(s)) = (&master.country, &slave.country)
        && m != s
    {
        why.push(format!("the ends report different countries ({m} and {s})"));
    }

    // 4. The slave looks there: a plain number in its list, or in its
    // effective list where that read is checked.
    if let Some(facts) = &link.slave.radio {
        match &facts.scan {
            None => why.push("the slave's list of places to look could not be read".to_string()),
            Some(scan) => {
                let looks = scan.plain_mhz.contains(&c.control_mhz)
                    || scan
                        .effective_mhz
                        .as_ref()
                        .is_some_and(|effective| effective.contains(&c.control_mhz));
                if !looks {
                    why.push(format!(
                        "the slave does not look on {}: prepare it first",
                        c.control_mhz
                    ));
                }
            }
        }
    }

    // 5. No change of width or of layout.
    if c.width_mhz != current.width_mhz {
        why.push(format!(
            "another width ({} MHz) than the link's {} MHz",
            c.width_mhz, current.width_mhz
        ));
    } else if c.offset_mhz != current.offset_mhz {
        why.push("another layout than the link's: its control channel sits elsewhere".to_string());
    }

    // 6. The operator's exclusions, quarantine, licensed spectrum.
    let span = c.span();
    for (lo, hi) in &input.exclude_mhz {
        if lies_on(&span, *lo, *hi) {
            why.push(format!("excluded by the operator ({lo}-{hi} MHz)"));
        }
    }
    if input.quarantined.iter().any(|q| q.span() == span) {
        why.push("in quarantine: this link was sent home from it".to_string());
    }
    for (lo, hi) in &input.licensed_mhz {
        if lies_on(&span, *lo, *hi) {
            why.push(format!("licensed spectrum ({lo}-{hi} MHz)"));
        }
    }

    // 7. The link might not stay up there, at an end that was surveyed:
    // a blind end's figures are its present ones, not a prediction.
    let floor = lowest_snr_db + input.policy.fade_margin_db;
    for (end, figured) in [(End::Master, master), (End::Slave, slave)] {
        if figured.class == Class::NoBetterThanNow {
            continue;
        }
        let figures = &figured.figures;
        for (which, snr) in [
            ("quiet", figures.quiet_snr_db),
            ("busy", figures.busy_snr_db),
        ] {
            if !meets(snr, floor) {
                why.push(format!("{which} SNR {snr:.1} dB at the {}", word(end)));
            }
        }
    }

    // 8. Its permitted power is known, and a radio that does not lower its
    // own power is not sent to a lower limit.
    for (end, facts) in &asked {
        let Some(rows) = checked_rows(facts) else {
            continue;
        };
        let name = word(*end);
        let (now, there) = (
            rows_spanned(current, rows).power_dbm(),
            rows_spanned(c, rows).power_dbm(),
        );
        match (now, there) {
            (_, None) => why.push(format!("its permitted power is not known at the {name}")),
            _ if facts.bounds_power == Some(true) => {}
            (Some(now), Some(there)) if there < now => why.push(format!(
                "the {name} does not lower its own power, and its limit here ({there} dBm) is \
                 under the present channel's ({now} dBm)"
            )),
            (None, Some(_)) => why.push(format!(
                "the {name} does not lower its own power, and the present channel's limit is not known"
            )),
            _ => {}
        }
    }
    if link.slave.radio.is_none()
        && let Some(rows) = link.master.radio.as_ref().and_then(checked_rows)
    {
        let (now, there) = (
            rows_spanned(current, rows).power_dbm(),
            rows_spanned(c, rows).power_dbm(),
        );
        match (now, there) {
            (Some(now), Some(there)) if there >= now => {}
            (_, None) => {}
            _ => why.push("the slave's power mode and its list cannot be read".to_string()),
        }
    }

    // 9. Indoor only, unless both radios say they are installed indoors.
    let indoors = asked.len() == 2 && asked.iter().all(|(_, facts)| facts.installed_indoors);
    if !indoors {
        for (end, facts) in &asked {
            let Some(rows) = checked_rows(facts) else {
                continue;
            };
            let marked = rows_spanned(c, rows).rows.iter().any(|row| {
                row.restrictions
                    .iter()
                    .any(|restriction| facts.indoor_only.contains(restriction))
            });
            if marked {
                why.push(format!(
                    "marked indoor-only at the {}, and the radios do not both say they are installed indoors",
                    word(*end)
                ));
            }
        }
    }

    why
}

/// Whether the span lies on any part of `[lo, hi]` MHz, both ends included.
fn lies_on(span: &Span, lo: u32, hi: u32) -> bool {
    let (lo, hi) = (i64::from(lo) * 1000, i64::from(hi) * 1000);
    !span.is_empty() && span.lo_khz <= hi && lo < span.hi_khz
}
