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
//! rules judge the slave as they always do, rule 8 takes the master's power
//! mode as it takes an unseen slave's, and a channel that only the master's
//! being unseen keeps from being a possible target is what the specification
//! calls a recommendation "to whoever controls the master"
//! (`Judged::only_the_master_unseen`).

use crate::channel::{Channel, ListRow, Radar, Span, rows_spanned};
use crate::level::meets;
use crate::survey::End;

use super::end::{Figured, word};
use super::input::{EndInput, EngineInput, RadioFacts};
use super::output::Class;
use super::shown;

/// The rows of a radio's list that may be read: a list that has not met a
/// real device is treated exactly as one that could not be read.
pub(super) fn checked_rows(facts: &RadioFacts) -> Option<&[ListRow]> {
    facts
        .allowed
        .as_ref()
        .filter(|list| list.checked)
        .map(|list| list.rows.as_slice())
}

/// The radar status of `c`: radar where any list that can be read says so;
/// unknown where any row carries no mark, a stretch lies on no row, or a list
/// that counts could not be read; clear only where every list that counts
/// says so. The master owns the frequency, so without its list nothing is
/// known; a slave that cannot be asked leaves the master's alone.
pub(super) fn radar_status(input: &EngineInput, c: &Channel) -> Radar {
    match radar_status_read(input, c) {
        Radar::NotRadar if input.link.master.radio.is_none() => Radar::Unknown,
        read => read,
    }
}

/// What the lists that were read say of `c`: as [`radar_status`], with a
/// master that cannot be asked left out rather than read as unknown. Such a
/// master makes every channel's status unknown, the present one's too, which
/// says nothing of this one: so this is what a gain on such a link is held
/// against, and what says why a channel is not offered. Never what a channel
/// is priced by. Where neither end can be asked nothing was read, and
/// nothing says that a channel is clear.
pub(super) fn radar_status_read(input: &EngineInput, c: &Channel) -> Radar {
    let link = &input.link;
    let mut read: Option<Radar> = None;
    for facts in [&link.master.radio, &link.slave.radio]
        .into_iter()
        .flatten()
    {
        let here = match checked_rows(facts) {
            Some(rows) => rows_spanned(c, rows).radar(),
            None => Radar::Unknown,
        };
        read = Some(match (read, here) {
            (Some(Radar::Radar), _) | (_, Radar::Radar) => Radar::Radar,
            (Some(Radar::Unknown), _) | (_, Radar::Unknown) => Radar::Unknown,
            _ => Radar::NotRadar,
        });
    }
    read.unwrap_or(Radar::Unknown)
}

/// What the transmitter `end` gives up on `c` against the channel in use, dB:
/// `max(0, row(o, cur) - row(o, c))`. Only less power: a higher limit is a
/// limit, not a setting. A device that does not lower its own power keeps
/// it (rule 8 decides). Where the transmitter's list cannot be read, a row has
/// no figure, or the limit is lower and nobody read whether the device keeps
/// to it, the term is 0 and an assumption, which is named.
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
    let Some(facts) = &transmitter.radio else {
        return (0.0, assumed());
    };
    let Some(rows) = checked_rows(facts) else {
        return (0.0, assumed());
    };
    let limits = (
        rows_spanned(current, rows).power_dbm(),
        rows_spanned(c, rows).power_dbm(),
    );
    match (facts.bounds_power, limits) {
        (Some(false), _) => (0.0, None),
        (_, (None, _) | (_, None)) => (0.0, assumed()),
        (Some(true), (Some(now), Some(there))) => {
            (((i64::from(now) - i64::from(there)).max(0)) as f64, None)
        }
        (None, (Some(now), Some(there))) if there < now => (0.0, assumed()),
        (None, _) => (0.0, None),
    }
}

/// Why a channel is not a possible target.
pub(super) struct Judged {
    /// Rule by rule; empty where it is a possible target.
    pub reasons: Vec<String>,
    /// The master cannot be asked, the slave can, and that is all that keeps
    /// the channel from being a possible target: Nocturne cannot change such
    /// a link, and the channel is recommended to whoever controls the
    /// master. Where the slave cannot be asked either, no list says that
    /// anybody may use the channel, and it is recommended to nobody.
    pub only_the_master_unseen: bool,
    /// The slave's list does not hold the channel's control frequency, and
    /// beside a master that cannot be asked that is all that keeps it from
    /// being offered: preparing the slave is the cure. Where another rule
    /// refuses the channel too, preparing the slave for it would cure
    /// nothing.
    pub only_unprepared: bool,
}

impl Judged {
    /// The channel in use is the baseline: no rule judges it.
    pub fn current() -> Judged {
        Judged {
            reasons: Vec::new(),
            only_the_master_unseen: false,
            only_unprepared: false,
        }
    }
}

/// Why `c` is not a possible target, rule by rule. `master`, `slave`: its
/// figures at each end.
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
    let (others, unprepared) = judged(input, c, master, slave, lowest_snr_db);
    Judged {
        only_the_master_unseen: !unseen.is_empty()
            && link.slave.radio.is_some()
            && others.is_empty(),
        only_unprepared: unprepared && others.len() == 1,
        reasons: unseen.into_iter().chain(others).collect(),
    }
}

/// Every reason but the two that a master that cannot be asked gives, and
/// whether one of them is that the slave's list wants preparing.
fn judged(
    input: &EngineInput,
    c: &Channel,
    master: &Figured,
    slave: &Figured,
    lowest_snr_db: f64,
) -> (Vec<String>, bool) {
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

    // 4. The slave looks there. Where its effective list has a checked read,
    // that decides: a frequency the configured list names and the slave does
    // not walk is a place it never looks, and a master sent there is found by
    // nobody. Otherwise the frequency is a plain number in the configured
    // list, and in the slave's own allowed list, which rule 2 asks for.
    let mut unprepared = false;
    if let Some(facts) = &link.slave.radio {
        let mhz = c.control_mhz;
        match &facts.scan {
            None => why.push("the slave's list of places to look could not be read".to_string()),
            Some(scan) => {
                let named = scan.plain_mhz.contains(&mhz);
                let walked = scan.effective_mhz.as_ref().map(|list| list.contains(&mhz));
                match (walked, named) {
                    (Some(true), _) | (None, true) => {}
                    // Adding what the list already names changes nothing.
                    (Some(false), true) => why.push(format!(
                        "the slave's list names {mhz}, and the slave says it does not look there"
                    )),
                    (_, false) => {
                        unprepared = true;
                        why.push(format!(
                            "the slave does not look on {mhz}: prepare it first"
                        ));
                    }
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

    // 7. The link might not stay up there. At an end nobody surveyed the
    // figures are its present ones, which the link lives with now whatever
    // they are; what the channel itself takes away from them (its transmitter
    // must give up power there, another of the operator's radios is beside it)
    // is a prediction like any other.
    let floor = lowest_snr_db + input.policy.fade_margin_db;
    for (end, evidence, figured) in [
        (End::Master, &link.master, master),
        (End::Slave, &link.slave, slave),
    ] {
        let figures = &figured.figures;
        let now = evidence
            .present
            .filter(|_| figured.class == Class::NoBetterThanNow);
        for (which, snr, now) in [
            ("quiet", figures.quiet_snr_db, now.map(|p| p.quiet_snr_db)),
            ("busy", figures.busy_snr_db, now.map(|p| p.busy_snr_db)),
        ] {
            let lives_with_it = now.is_some_and(|now| meets(snr, now));
            if !meets(snr, floor) && !lives_with_it {
                why.push(format!(
                    "{which} SNR {} dB at the {}",
                    shown(snr, 1),
                    word(end)
                ));
            }
        }
    }

    // 8. Its permitted power is known, and a radio that does not lower its
    // own power is not sent to a lower limit. A power mode nobody read is
    // taken as one that does not, and is not called one.
    let limits = |rows: &[ListRow]| {
        (
            rows_spanned(current, rows).power_dbm(),
            rows_spanned(c, rows).power_dbm(),
        )
    };
    for (end, facts) in &asked {
        let Some(rows) = checked_rows(facts) else {
            continue;
        };
        let name = word(*end);
        let (now, there) = limits(rows);
        let Some(there) = there else {
            why.push(format!("its permitted power is not known at the {name}"));
            continue;
        };
        let keeps = match facts.bounds_power {
            Some(true) => continue,
            Some(false) => format!("the {name} does not lower its own power"),
            None => format!("whether the {name} lowers its own power is not known"),
        };
        match now {
            Some(now) if there >= now => {}
            Some(now) => why.push(format!(
                "{keeps}, and its limit here ({there} dBm) is under the present channel's ({now} dBm)"
            )),
            None => why.push(format!(
                "{keeps}, and the present channel's limit is not known"
            )),
        }
    }
    // Of an end that cannot be asked neither the mode nor the list is known:
    // it is taken as one that does not lower its power, and the one list that
    // can be read, the other end's, says whether the limit there is lower.
    for (unseen, seen) in [
        (End::Slave, &link.master.radio),
        (End::Master, &link.slave.radio),
    ] {
        if link.end(unseen).radio.is_none()
            && let Some(rows) = seen.as_ref().and_then(checked_rows)
        {
            match limits(rows) {
                (Some(now), Some(there)) if there >= now => {}
                // Said above, of the end that can be asked.
                (_, None) => {}
                _ => why.push(format!(
                    "the {}'s power mode and its list cannot be read",
                    word(unseen)
                )),
            }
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

    (why, unprepared)
}

/// Whether the span lies on any part of the stretch between two frequencies,
/// MHz, both ends included, whichever of the two was written first: an
/// exclusion whose ends were swapped would otherwise exclude nothing, and
/// offer the very channels it was written against.
fn lies_on(span: &Span, from: u32, to: u32) -> bool {
    let (lo, hi) = (
        i64::from(from.min(to)) * 1000,
        i64::from(from.max(to)) * 1000,
    );
    !span.is_empty() && span.lo_khz <= hi && lo < span.hi_khz
}
