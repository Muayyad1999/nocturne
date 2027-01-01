//! Every channel a link has been on, as far as the reads show it.
//!
//! A move is written down when a read shows another channel than the read
//! before it, with the time of that read: it happened no later than that,
//! and nobody can say how much earlier. Two moves between two reads are one,
//! because the channel in between was never seen.
//!
//! Who moved it is worked out from facts and is `unknown` when they do not
//! decide it. A radio whose configuration did not change moved by itself; a
//! configuration that changed was changed by Nocturne when one of its own
//! channel changes ran at that time, and otherwise by somebody else.

use nocturne_app::{App, AppError, AppResult};
use nocturne_drivers::model::{Radio, RadioRole};
use nocturne_rf::Channel;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::air::Air;
use crate::calls::{self, Change, Gap};
use crate::documents::Collection;
use crate::links::{LinkRecord, MASTER, SLAVE};
use crate::model::{HistoryPage, Move, MovedBy};

/// How many moves of one link are kept. A radio that dodges radar all day
/// must not fill the disk; the oldest go first.
const KEPT: usize = 1_000;

/// How many of a device's changes are opened, the last to run first, to find
/// the one that explains a move.
const OPENED: usize = 20;

/// The channel a link was seen on.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Sighting {
    /// The first read that saw it there.
    pub since: i64,
    /// The latest one that did. The stored copy may be older: a link that
    /// stays where it is does not write to the database at every read.
    pub last: i64,
    pub frequency_mhz: u32,
    /// `None` when the width or the place of the control channel in it was
    /// not read.
    #[serde(default)]
    pub channel: Option<Channel>,
    /// The frequency and the width its master was configured for when it
    /// came to this channel, `None` where not read.
    #[serde(default)]
    pub configured_frequency: Option<String>,
    #[serde(default)]
    pub configured_width: Option<String>,
    /// Read from the master, which owns the channel, and not from the slave,
    /// which follows it.
    pub from_master: bool,
}

/// A step from one channel to the next.
#[derive(Clone, Debug, PartialEq)]
pub struct Step {
    pub link_id: String,
    /// Which row of the link's history it is.
    pub number: u64,
    /// When the link was first seen there.
    pub at: i64,
    pub from: Option<Sighting>,
    pub to: Sighting,
}

/// The channel a radio row states.
pub fn channel(radio: &Radio) -> Option<Channel> {
    Some(Channel::new(
        radio.frequency_mhz?,
        radio.width_mhz?,
        radio.offset_mhz?,
    ))
}

fn sighting(radio: &Radio, at: i64, from_master: bool) -> Option<Sighting> {
    // What a slave is configured for moves nothing.
    let configured = |text: &Option<String>| text.clone().filter(|_| from_master);
    Some(Sighting {
        since: at,
        last: at,
        frequency_mhz: radio.frequency_mhz?,
        channel: channel(radio),
        configured_frequency: configured(&radio.configured_frequency),
        configured_width: configured(&radio.configured_width),
        from_master,
    })
}

/// Between two reads of its master a slave is read twice at most, where one
/// round takes it last and the next one first. A third read says that the
/// master was left out.
const LEFT_OUT: usize = 3;

/// Where the link is now, by the latest read of the end that knows.
///
/// The master owns the channel, whoever is registered on it. A slave has
/// none of its own, and while it looks for its master it walks through
/// other people's, so it is only believed while it is connected. And it is
/// heard after its master for as long as that is read: a move that was seen
/// from the slave first could not be put down to anybody.
pub fn seen(air: &Air, link: &LinkRecord, slave_connected: bool) -> Option<Sighting> {
    let read = |end: usize, role: RadioRole| {
        let record = &link.ends[end];
        let spot = record.spot()?;
        let radio = air.radio(&spot)?;
        let at = air.reads(&spot.device_id)?.radios.as_ref()?.at;
        // What this end said before the link was last seen from the other
        // one is not where it is now.
        let overtaken = |on: &Sighting| on.from_master != (end == MASTER) && at < on.last;
        if link.on.as_ref().is_some_and(overtaken) {
            return None;
        }
        // An address that was not read this time is not another address.
        let is = air.mac_of(&spot);
        let same = is.zip(record.mac).is_none_or(|(is, was)| is == was);
        let working = radio.role == role && radio.enabled != Some(false) && same;
        Some((working, radio, at))
    };
    let from_slave = || {
        let (working, radio, at) = read(SLAVE, RadioRole::Slave)?;
        (working && slave_connected)
            .then(|| sighting(radio, at, false))
            .flatten()
    };
    let Some((working, radio, at)) = read(MASTER, RadioRole::Master) else {
        return from_slave();
    };
    let own = working.then(|| sighting(radio, at, true)).flatten();
    let there = own.as_ref().map(|own| own.frequency_mhz);
    match from_slave() {
        Some(elsewhere)
            if there != Some(elsewhere.frequency_mhz)
                && elsewhere.last > at
                && left_out(air, link, at) =>
        {
            Some(elsewhere)
        }
        _ => own,
    }
}

/// Whether the slave has gone on being read, and naming its master, since
/// that was read for the last time.
fn left_out(air: &Air, link: &LinkRecord, last: i64) -> bool {
    let named = || {
        let (master, slave) = (link.ends[MASTER].mac?, link.ends[SLAVE].spot()?);
        Some(
            air.reads(&slave.device_id)?
                .naming(&slave.interface, master),
        )
    };
    let since = named().unwrap_or_default().iter().filter(|at| **at > last);
    since.count() >= LEFT_OUT
}

/// Whether a sighting is on another channel than the one before it.
pub fn is_step(before: Option<&Sighting>, seen: &Sighting) -> bool {
    before.is_none_or(|before| {
        // A width that was not read this time is not a width that changed.
        before.frequency_mhz != seen.frequency_mhz
            || matches!((before.channel, seen.channel), (Some(was), Some(is)) if was != is)
    })
}

/// The same channel, seen again.
pub fn again(before: &Sighting, seen: Sighting) -> Sighting {
    // The configuration is kept as it was at the beginning: one that has
    // changed since and shows its effect only now is what moved it.
    Sighting {
        // Where the machine's clock was put back in between, what ran from
        // here on is dated by the clock as it is now.
        since: before.since.min(seen.since),
        channel: seen.channel.or(before.channel),
        configured_frequency: before
            .configured_frequency
            .clone()
            .or(seen.configured_frequency),
        configured_width: before.configured_width.clone().or(seen.configured_width),
        ..seen
    }
}

/// Whether the radio's configuration is another one than it was on the
/// channel before. `None` when it was not read well enough to tell.
fn reconfigured(from: &Sighting, to: &Sighting) -> Option<bool> {
    let was = from.configured_frequency.as_ref()?;
    let is = to.configured_frequency.as_ref()?;
    if was != is {
        return Some(true);
    }
    match (&from.configured_width, &to.configured_width) {
        (Some(was), Some(is)) => Some(was != is),
        // The width decides nothing about a frequency that moved while the
        // configured one stayed.
        _ => (from.frequency_mhz != to.frequency_mhz).then_some(false),
    }
}

// ------------------------------------------------------------------ who did it

/// What decided `by`, and the change that explains it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Reason {
    pub by: MovedBy,
    pub change_id: Option<String>,
    pub note: Option<String>,
}

impl Reason {
    fn unknown(note: impl Into<String>) -> Reason {
        Reason {
            by: MovedBy::Unknown,
            change_id: None,
            note: Some(note.into()),
        }
    }

    /// Of the first row, which is where the link was found and not a move.
    pub fn first() -> Reason {
        Reason::unknown("the first read that shows this link's channel")
    }

    /// Of a move until it is explained, and for good when Nocturne stops
    /// before it is.
    pub fn not_yet() -> Reason {
        Reason::unknown("Nocturne stopped before it had worked out who moved it")
    }
}

/// Who moved a link, from what was read before and after and from what
/// Nocturne did to its master in between.
///
/// `silent` is that the change engine did not come back to an earlier
/// question of the same round. It is then not asked again: a hundred links
/// that moved at once would otherwise wait for it a hundred times.
pub async fn explain(
    app: &App,
    link: &LinkRecord,
    from: &Sighting,
    to: &Sighting,
    silent: &mut Option<Gap>,
) -> Reason {
    const FROM_THE_SLAVE: &str = "seen from the slave, which only follows its master";
    let master = &link.ends[MASTER];
    let (Some(device_id), Some(interface)) = (&master.device_id, &master.interface) else {
        return Reason::unknown(FROM_THE_SLAVE);
    };
    let reconfigured = reconfigured(from, to);
    if reconfigured == Some(false) {
        return Reason {
            by: MovedBy::Device,
            change_id: None,
            note: Some("the radio's configuration did not change".to_string()),
        };
    }
    // Which of Nocturne's changes ran between two reads is told by their
    // times, and these two are not of one clock.
    if to.last < from.last {
        return Reason::unknown(
            "the clock of this machine was put back between the two reads that show it",
        );
    }
    let changes = match silent.clone() {
        Some(gap) => Err(gap),
        None => own_changes(app, device_id, from).await,
    };
    match changes {
        Ok((changes, more)) => {
            if let Some(reason) = own_doing(&changes, device_id, interface, from, to) {
                return reason;
            }
            if more {
                return Reason::unknown(
                    "more of Nocturne's changes ran on this device at the time than were looked at",
                );
            }
        }
        // Without a change engine there is nothing of Nocturne's that could
        // have done it.
        Err(gap) if gap.is_absent() => {}
        Err(gap) => {
            let why = gap.sentence();
            // An answer that failed is about this one move.
            if gap.is_lasting() {
                *silent = Some(gap);
            }
            return Reason::unknown(format!("whether Nocturne did it is not known: {why}"));
        }
    }
    match reconfigured {
        Some(_) => Reason {
            by: MovedBy::Outside,
            change_id: None,
            note: Some("its configuration changed, and not through Nocturne".to_string()),
        },
        None if !to.from_master => Reason::unknown(FROM_THE_SLAVE),
        None => Reason::unknown("its configured channel was not read before and after"),
    }
}

/// The changes that sent something to a device, or may have, since the link
/// came to a channel: the last to run first, each opened. And whether there
/// were more that may have run since it was last seen there.
async fn own_changes(
    app: &App,
    device_id: &str,
    from: &Sighting,
) -> Result<(Vec<Change>, bool), Gap> {
    let mut sent = calls::changes(app, device_id, None).await?;
    sent.retain(|change| {
        let ran = matches!(
            change.state.as_str(),
            "applying" | "applied" | "failed" | "rolled_back" | "partially_applied"
        );
        ran && change.updated_at >= from.since
    });
    // They are listed by when they were made, and one can wait for weeks
    // before somebody approves it.
    sent.sort_by_key(|change| std::cmp::Reverse(change.updated_at));
    let next = sent.get(OPENED);
    let more = next.is_some_and(|change| change.updated_at >= from.last);
    let mut opened = Vec::new();
    for change in sent.iter().take(OPENED) {
        opened.push(calls::change(app, &change.id).await?);
    }
    Ok((opened, more))
}

/// Whether one of Nocturne's own changes moved the radio.
///
/// The change that names the new channel explains it whenever it ran since
/// the link came to the old one. Any other counts only when it was at work
/// between the two reads.
fn own_doing(
    changes: &[Change],
    device_id: &str,
    interface: &str,
    from: &Sighting,
    to: &Sighting,
) -> Option<Reason> {
    let at_work = |change: &Change, since: i64| {
        change.targets.iter().any(|target| {
            let result = target.result.as_ref();
            target.device_id == device_id && result.is_some_and(|it| it.between(since, to.last))
        })
    };
    let retunes = |change: &Change, channel: Option<u32>| {
        change.targets.iter().any(|target| {
            let meant = channel.is_none_or(|mhz| target.intent["to"]["control_mhz"] == mhz);
            target.device_id == device_id
                && target.intent["type"] == "radio_retune"
                && target.intent["interface"] == *interface
                && meant
        })
    };
    let ours = |change: &Change, note: &str| Reason {
        by: MovedBy::Person,
        change_id: Some(change.id.clone()),
        note: Some(format!("{note}: {}", change.title)),
    };
    let meant =
        |change: &&Change| retunes(change, Some(to.frequency_mhz)) && at_work(change, from.since);
    if let Some(change) = changes.iter().find(meant) {
        return Some(ours(change, "a channel change approved in Nocturne"));
    }
    let meanwhile: Vec<&Change> = changes
        .iter()
        .filter(|change| at_work(change, from.last))
        .collect();
    if let Some(change) = meanwhile.iter().find(|change| retunes(change, None)) {
        // One that is not confirmed is put back, by Nocturne or by the
        // revert it armed on the radio.
        return Some(ours(
            change,
            "a channel change of Nocturne's that did not stay",
        ));
    }
    let other = meanwhile.first()?;
    Some(Reason::unknown(format!(
        "another change of Nocturne's ran on this device at the time: {}",
        other.title
    )))
}

// ----------------------------------------------------------------- the store

/// A move as it is kept; the ids sort in the order the rows were written.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct Entry {
    id: String,
    #[serde(flatten)]
    step: Move,
}

/// Rows go by their number and not by their time: the machine's clock can be
/// put back, and what was seen last is listed first all the same. A step that
/// is found a second time, because Nocturne stopped before the link
/// remembered it, has the same number. It is then written over itself and not
/// listed twice.
fn entry_id(number: u64) -> String {
    format!("{number:013}")
}

/// Write a step down, or write it again with what explains it.
pub fn record(app: &App, step: &Step, reason: Reason) -> AppResult<Move> {
    let from = step.from.as_ref();
    let row = Move {
        at: step.at,
        from: from.and_then(|from| from.channel),
        to: step.to.channel,
        from_mhz: from.map(|from| from.frequency_mhz),
        to_mhz: step.to.frequency_mhz,
        by: reason.by,
        change_id: reason.change_id,
        note: reason.note,
        predicted_gain: None,
        realised_gain: None,
        outcome: None,
    };
    let moves = Collection::Moves(&step.link_id);
    let entry = Entry {
        id: entry_id(step.number),
        step: row.clone(),
    };
    moves.put(app, &entry.id, &entry)?;
    if moves.count(app)? > KEPT as u64 {
        for (old, _) in entries(app, &step.link_id)?.split_off(KEPT) {
            moves.delete(app, &old)?;
        }
    }
    Ok(row)
}

/// Every move of a link by its id, newest first. They are left as they are
/// stored: only a page has to understand them, and one that this build
/// cannot read must not keep the next move from being written down.
fn entries(app: &App, link_id: &str) -> AppResult<Vec<(String, Value)>> {
    let mut entries: Vec<(String, Value)> = Collection::Moves(link_id)
        .list(app)?
        .into_iter()
        .map(|entry| (entry["id"].as_str().unwrap_or_default().to_string(), entry))
        .collect();
    entries.sort_by(|(a, _), (b, _)| b.cmp(a));
    Ok(entries)
}

pub fn page(
    app: &App,
    link_id: &str,
    limit: usize,
    cursor: Option<&str>,
) -> AppResult<HistoryPage> {
    let mut found = entries(app, link_id)?;
    if let Some(cursor) = cursor {
        found.retain(|(id, _)| id.as_str() < cursor);
    }
    let more = found.len() > limit;
    found.truncate(limit);
    let next_cursor = found.last().filter(|_| more).map(|(id, _)| id.clone());
    let read = |(id, entry): (String, Value)| {
        serde_json::from_value(entry).map_err(|err| {
            AppError::internal(format!("the stored move `{id}` cannot be read: {err}"))
        })
    };
    Ok(HistoryPage {
        rows: found.into_iter().map(read).collect::<AppResult<_>>()?,
        next_cursor,
    })
}

pub fn forget(app: &App, link_id: &str) -> AppResult<()> {
    for (id, _) in entries(app, link_id)? {
        Collection::Moves(link_id).delete(app, &id)?;
    }
    Ok(())
}
