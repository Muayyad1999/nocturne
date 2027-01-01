//! Subtree walking and table pivoting.
//!
//! A walk follows one or more subtrees at once. With GETBULK every subtree is a repeater, so
//! a response interleaves them — `a1 b1 c1 a2 b2 c2 …` — and each subtree forms its own stream
//! of successive OIDs. For a table that means a response carries whole rows, and a walk of N
//! columns costs about as many round trips as a walk of one. SNMPv1 does the same with one
//! multi-varbind GETNEXT per row.
//!
//! [`TableWalk`] is that walk one request at a time, for a caller that has something else to do
//! between two of them (share the client, watch the clock, give up), and it says how the walk
//! ended: a table that was cut short looks exactly like a small one.

use std::collections::{BTreeMap, HashSet};
use std::time::Duration;

use indexmap::IndexMap;
use tokio::time::Instant;

use super::Client;
use crate::ber;
use crate::error::status;
use crate::{Oid, SnmpError, Value, VarBind};

/// The fewest rows per request [`TableWalk::ask_for_less`] goes down to.
const FEWEST_REPETITIONS: u32 = 2;

/// How long a [`Client`] knows a question its agent garbles the answer to. What makes it do so
/// (a long comment on a port) stays for months, and now and then is taken away.
const REMEMBER_GARBLED: Duration = Duration::from_secs(60 * 60);

/// How many such questions it knows at once.
const MOST_GARBLED: usize = 64;

/// The questions an agent answered a GETBULK about with something that cannot be decoded.
#[derive(Default)]
pub(super) struct Garbled(Vec<(Vec<Oid>, Instant)>);

impl Garbled {
    fn add(&mut self, asked: &[Oid]) {
        self.0.retain(|(known, _)| known != asked);
        if self.0.len() >= MOST_GARBLED {
            self.0.remove(0);
        }
        self.0.push((asked.to_vec(), Instant::now()));
    }

    fn has(&mut self, asked: &[Oid]) -> bool {
        self.0
            .retain(|(_, since)| since.elapsed() < REMEMBER_GARBLED);
        self.0.iter().any(|(known, _)| known == asked)
    }
}

/// How the walk of one column ended.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum WalkEnd {
    /// The agent went on to another subtree, or said that its MIB ends there: everything it
    /// has of the column was read.
    Complete,
    /// The limit the caller set was reached. The agent may have more.
    Limit,
    /// The agent gave an OID it had already given. Asked on, it would never finish.
    Repeated(Oid),
    /// The agent answered without a single variable binding, which says neither "here is
    /// more" nor "that was all".
    Silent,
}

impl WalkEnd {
    pub fn is_complete(&self) -> bool {
        *self == WalkEnd::Complete
    }
}

/// One row of a walked table.
#[derive(Clone, Debug, PartialEq)]
pub struct WalkedRow {
    /// What followed the column in the OID.
    pub index: Vec<u32>,
    /// One cell per column asked for, in that order; `None` where the agent has none.
    pub cells: Vec<Option<Value>>,
}

/// A column that is still being walked.
struct Stream {
    /// Which of the walk's columns this stream reads.
    column: usize,
    /// The last OID seen; the next request continues after it.
    cursor: Oid,
    /// Every OID given so far, kept from the moment the agent gives one out of order.
    ///
    /// Some agents do not serve a table in lexicographic order although GETNEXT is defined by
    /// it (routing tables, neighbour tables, now and then ifTable). They are not looping, and
    /// the only thing that tells them from an agent that is, is whether an OID comes back.
    seen: Option<HashSet<Oid>>,
}

/// A walk of several columns of one table (or of any subtrees), one request at a time.
///
/// ```no_run
/// # async fn demo(client: &mut nocturne_snmp::Client) -> Result<(), nocturne_snmp::SnmpError> {
/// use nocturne_snmp::{TableWalk, oids};
///
/// let columns = [oids::DOT1Q_TP_FDB_PORT.parse()?, oids::DOT1Q_TP_FDB_STATUS.parse()?];
/// let mut walk = TableWalk::new(&columns, 50_000)?;
/// while walk.step(client).await? {
///     // Something else may use the client here.
/// }
/// assert!(walk.cut_short().is_none(), "not all of it: {:?}", walk.ends());
/// for row in walk.into_rows() {
///     println!("{:?} is on port {:?}", row.index, row.cells[0]);
/// }
/// # Ok(()) }
/// ```
pub struct TableWalk {
    columns: Vec<Oid>,
    limit: usize,
    streams: Vec<Stream>,
    found: Vec<Vec<VarBind>>,
    ends: Vec<Option<WalkEnd>>,
    /// Rows asked for per GETBULK. `None` until the first request: the client's own setting.
    repetitions: Option<u32>,
    /// Ask about one column at a time: this agent gets several in one request wrong.
    alone: bool,
    /// How many more rows to ask for one by one, by GETNEXT: this agent garbles the GETBULK
    /// answer that has them together.
    singly: u32,
    octets: usize,
}

/// What one binding of a response did to the stream it belongs to.
enum Took {
    /// It is a cell; the stream goes on.
    Cell,
    /// The stream ends here.
    End(WalkEnd),
    /// It does not belong to this stream, and says nothing about where the stream ends. What
    /// the response has left for it is not to be trusted either.
    Stray,
}

/// Whether a binding says that there is no such object, which answers a GET and nothing else.
fn is_no_answer(bind: &VarBind) -> bool {
    matches!(bind.value, Value::NoSuchObject | Value::NoSuchInstance)
}

impl TableWalk {
    /// A walk of `columns`, collecting at most `limit` cells of each. Nothing is sent yet.
    pub fn new(columns: &[Oid], limit: usize) -> Result<TableWalk, SnmpError> {
        for column in columns {
            ber::check_oid(column)?;
        }
        let nothing_wanted = limit == 0;
        Ok(TableWalk {
            limit,
            streams: columns
                .iter()
                .enumerate()
                .filter(|_| !nothing_wanted)
                .map(|(column, oid)| Stream {
                    column,
                    cursor: oid.clone(),
                    seen: None,
                })
                .collect(),
            found: vec![Vec::new(); columns.len()],
            ends: vec![nothing_wanted.then_some(WalkEnd::Limit); columns.len()],
            columns: columns.to_vec(),
            repetitions: None,
            alone: false,
            singly: 0,
            octets: 0,
        })
    }

    pub fn columns(&self) -> &[Oid] {
        &self.columns
    }

    /// The most cells of one column this walk collects.
    pub fn limit(&self) -> usize {
        self.limit
    }

    /// Cells read so far, in the column that is furthest ahead.
    pub fn read(&self) -> usize {
        self.found.iter().map(Vec::len).max().unwrap_or(0)
    }

    /// How much the values read so far take up, in octets: what bounds a table is the number of
    /// its rows, and an agent can put sixty kilobytes into each.
    pub fn octets(&self) -> usize {
        self.octets
    }

    /// Whether every column has ended, one way or another.
    pub fn is_done(&self) -> bool {
        self.streams.is_empty()
    }

    /// Ask for half as many rows per request from here on. `false` when the walk is already
    /// down to the smallest page, so asking again would change nothing.
    ///
    /// For a request that was not answered in time: an agent that needs longer than the
    /// timeout to put twenty-five rows together often manages five, and the walk carries on
    /// from where it was.
    pub fn ask_for_less(&mut self) -> bool {
        match self.repetitions {
            Some(repetitions) if repetitions > FEWEST_REPETITIONS => {
                self.repetitions = Some((repetitions / 2).max(FEWEST_REPETITIONS));
                true
            }
            _ => false,
        }
    }

    /// Ask about one column at a time from here on. `false` when that is how they are asked
    /// for already.
    ///
    /// For a request about several that is not answered at all, by an agent that answers others
    /// (RouterOS says nothing to a GETBULK that has some columns of Q-BRIDGE-MIB beside others).
    pub fn ask_one_by_one(&mut self) -> bool {
        let changes = !self.alone && self.streams.len() > 1;
        self.alone |= changes;
        changes
    }

    /// Sends one request and takes in what it brings. `true` while there is more to ask for.
    ///
    /// An error leaves the walk where it was, so the same step can be tried again.
    pub async fn step(&mut self, client: &mut Client) -> Result<bool, SnmpError> {
        if self.streams.is_empty() {
            return Ok(false);
        }
        let width = if self.alone { 1 } else { self.streams.len() };
        let cursors: Vec<Oid> = self.streams[..width]
            .iter()
            .map(|stream| stream.cursor.clone())
            .collect();
        // How many rows were asked for.
        let mut rounds = 1;
        let bulk = !client.is_v1();
        if bulk && self.singly == 0 && client.garbled.has(&cursors) {
            self.singly = *self.repetitions.get_or_insert(client.max_repetitions);
        }
        let mut binds = if !bulk || self.singly > 0 {
            self.singly = self.singly.saturating_sub(1);
            match client.successors(&cursors).await {
                Ok(binds) => binds,
                // SNMPv1 has no endOfMibView: running off the end fails the request with
                // noSuchName, and error-index names the stream that fell off.
                Err(SnmpError::Agent { status, index, .. }) if status == status::NO_SUCH_NAME => {
                    match (index as usize).checked_sub(1) {
                        Some(slot) if slot < width => self.end(slot, WalkEnd::Complete),
                        // No usable index. Alone, it can only be the one that was asked for;
                        // among several, each has to be asked on its own to find out.
                        _ if width == 1 => self.end(0, WalkEnd::Complete),
                        _ => self.alone = true,
                    }
                    return Ok(!self.streams.is_empty());
                }
                Err(error)
                    if width > 1
                        && (error.is_too_big() || matches!(error, SnmpError::Decode(_))) =>
                {
                    self.alone = true;
                    return Ok(true);
                }
                Err(e) => return Err(e),
            }
        } else {
            // Never ask for more rows than the fullest stream may still take.
            let room = self.streams[..width]
                .iter()
                .map(|stream| self.limit - self.found[stream.column].len())
                .max()
                .unwrap_or(1);
            let wanted = *self.repetitions.get_or_insert(client.max_repetitions);
            let asked = wanted.min(u32::try_from(room).unwrap_or(u32::MAX));
            let mut granted = asked;
            let binds = match client.bulk(&cursors, 0, &mut granted).await {
                // Not one row of this many columns fits into an answer of this agent, which
                // says nothing about one column of it.
                Err(error) if error.is_too_big() && width > 1 => {
                    self.alone = true;
                    return Ok(true);
                }
                // RouterOS 6.49.17 leaves out the last octet of an interface comment of 255 or
                // more and counts it all the same, so that nothing after it is where it should
                // be. Its answers to GETNEXT are in order: these rows are read that way, and
                // what comes after them as before. An agent that garbles those too has no
                // third way to be asked, and its error stands.
                Err(SnmpError::Decode(_)) => {
                    client.garbled.add(&cursors);
                    self.singly = granted.max(1);
                    return Ok(true);
                }
                outcome => outcome?,
            };
            if granted < asked {
                // The agent found the request tooBig; stay at the size it could answer.
                self.repetitions = Some(granted);
            }
            rounds = granted as usize;
            binds
        };
        if binds.is_empty() {
            self.end_all(&WalkEnd::Silent);
            return Ok(false);
        }
        // An answer to GETNEXT or GETBULK has no "no such object" in it: whatever was asked
        // about, there is something after it or the end of the MIB. RouterOS puts one in front
        // of the answer for columns it does not have under their own number, and by then no
        // binding stands where its question did.
        let misplaced = binds.iter().any(is_no_answer);
        if width > 1 && (misplaced || binds.len() > width * rounds.max(1)) {
            self.alone = true;
            return Ok(true);
        }
        if misplaced && !binds.iter().all(is_no_answer) {
            binds.retain(|bind| !is_no_answer(bind));
        }

        // Per stream asked about: whether the rest of this response is still for it.
        let mut listening = vec![true; width];
        let mut ended: Vec<Option<WalkEnd>> = vec![None; self.streams.len()];
        for (position, bind) in binds.iter().enumerate() {
            let slot = position % width;
            if !listening[slot] {
                continue;
            }
            match self.take(slot, bind, &binds, width) {
                Took::Cell => {}
                Took::End(end) => {
                    listening[slot] = false;
                    ended[slot] = Some(end);
                }
                Took::Stray => {
                    listening[slot] = false;
                    self.alone = true;
                }
            }
        }
        let mut slot = 0;
        let (ends, streams) = (&mut self.ends, &mut self.streams);
        streams.retain(|stream| {
            let end = ended[slot].take();
            slot += 1;
            match end {
                Some(end) => {
                    ends[stream.column] = Some(end);
                    false
                }
                None => true,
            }
        });
        Ok(!self.streams.is_empty())
    }

    /// Takes one binding of a response to a request about `width` streams.
    fn take(&mut self, slot: usize, bind: &VarBind, binds: &[VarBind], width: usize) -> Took {
        let column = &self.columns[self.streams[slot].column];
        if bind.value.is_exception() {
            return Took::End(WalkEnd::Complete);
        }
        let forwards = bind.oid > self.streams[slot].cursor;
        if !bind.oid.starts_with(column) {
            // What follows a column's last cell lies after it. An OID from before it, or the
            // cell one of the other columns is waiting for, is what an agent that skipped or
            // swapped a binding leaves behind: taken for the end, it would cut the column
            // short without a word. (Asked about this column alone, an agent that starts over
            // at the end of its MIB answers the first way, and then it is the end.) Nor has a
            // column ended of which the same answer has more in another place.
            let has_more = || {
                let cursor = &self.streams[slot].cursor;
                let mut others = binds.iter();
                others.any(|other| other.oid > *cursor && other.oid.starts_with(column))
            };
            let misplaced = width > 1
                && (!forwards
                    || self.streams[..width].iter().any(|other| {
                        bind.oid > other.cursor && bind.oid.starts_with(&self.columns[other.column])
                    })
                    || has_more());
            return if misplaced {
                Took::Stray
            } else {
                Took::End(WalkEnd::Complete)
            };
        }
        let stream = &mut self.streams[slot];
        if bind.oid == stream.cursor {
            // The OID it was asked to go on from (at the start, the column itself).
            return Took::End(WalkEnd::Repeated(bind.oid.clone()));
        }
        let collected = &mut self.found[stream.column];
        if !forwards && stream.seen.is_none() {
            stream.seen = Some(collected.iter().map(|given| given.oid.clone()).collect());
        }
        if let Some(seen) = &mut stream.seen
            && !seen.insert(bind.oid.clone())
        {
            return Took::End(WalkEnd::Repeated(bind.oid.clone()));
        }
        stream.cursor = bind.oid.clone();
        self.octets += bind.value.as_bytes().map_or(8, <[u8]>::len);
        collected.push(bind.clone());
        if collected.len() >= self.limit {
            Took::End(WalkEnd::Limit)
        } else {
            Took::Cell
        }
    }

    fn end(&mut self, slot: usize, end: WalkEnd) {
        let stream = self.streams.remove(slot);
        self.ends[stream.column] = Some(end);
    }

    fn end_all(&mut self, end: &WalkEnd) {
        for stream in self.streams.drain(..) {
            self.ends[stream.column] = Some(end.clone());
        }
    }

    /// Take `rows` — index suffix, and the cell of each column that has one — for everything
    /// there is, and end the walk. For a stand-in that has the whole table at hand and no
    /// agent to step through; the limit counts as it does for one.
    pub fn answer(&mut self, rows: impl IntoIterator<Item = (Vec<u32>, Vec<(Oid, Value)>)>) {
        for (index, cells) in rows {
            for (column, value) in cells {
                let Some(position) = self.columns.iter().position(|asked| *asked == column) else {
                    continue;
                };
                if self.found[position].len() < self.limit {
                    self.found[position].push(VarBind::new(column.join(&index), value));
                }
            }
        }
        for (found, end) in self.found.iter().zip(&mut self.ends) {
            *end = Some(if found.len() >= self.limit {
                WalkEnd::Limit
            } else {
                WalkEnd::Complete
            });
        }
        self.streams.clear();
    }

    /// How each column ended, in the order they were asked for; `None` for one that has not.
    pub fn ends(&self) -> &[Option<WalkEnd>] {
        &self.ends
    }

    /// Why what was read is not the whole table: the first column's end that is not
    /// [`WalkEnd::Complete`], a column that has not ended counting as [`WalkEnd::Silent`].
    /// `None` for a walk that read everything.
    pub fn cut_short(&self) -> Option<WalkEnd> {
        self.ends
            .iter()
            .map(|end| end.clone().unwrap_or(WalkEnd::Silent))
            .find(|end| !end.is_complete())
    }

    /// The cells read, column by column.
    pub(super) fn into_columns(self) -> Vec<Vec<VarBind>> {
        self.found
    }

    /// What was read, as rows in index order — whether or not that is all there is, which
    /// [`cut_short`](Self::cut_short) says.
    pub fn into_rows(self) -> Vec<WalkedRow> {
        let width = self.columns.len();
        let mut rows: BTreeMap<Vec<u32>, Vec<Option<Value>>> = BTreeMap::new();
        for (position, (column, binds)) in self.columns.iter().zip(self.found).enumerate() {
            for bind in binds {
                if let Some(index) = bind.oid.suffix(column) {
                    rows.entry(index.to_vec())
                        .or_insert_with(|| vec![None; width])[position] = Some(bind.value);
                }
            }
        }
        rows.into_iter()
            .map(|(index, cells)| WalkedRow { index, cells })
            .collect()
    }
}

impl Client {
    /// Walks every subtree in `roots`, collecting at most `limit` bindings for each.
    pub(super) async fn walk_subtrees(
        &mut self,
        roots: &[Oid],
        limit: usize,
    ) -> Result<Vec<Vec<VarBind>>, SnmpError> {
        let mut walk = TableWalk::new(roots, limit)?;
        while walk.step(self).await? {}
        Ok(walk.into_columns())
    }
}

/// Turns walked columns into rows: index suffix → column OID → value.
///
/// Rows are ordered by index (the order the agent serves them in) and cut to the first
/// `limit`; cells keep the order of `columns`.
pub(super) fn pivot(
    columns: &[Oid],
    walked: Vec<Vec<VarBind>>,
    limit: usize,
) -> IndexMap<Vec<u32>, IndexMap<Oid, Value>> {
    let mut rows: BTreeMap<Vec<u32>, IndexMap<Oid, Value>> = BTreeMap::new();
    for (column, binds) in columns.iter().zip(walked) {
        for bind in binds {
            if let Some(index) = bind.oid.suffix(column) {
                rows.entry(index.to_vec())
                    .or_default()
                    .insert(column.clone(), bind.value);
            }
        }
    }
    rows.into_iter().take(limit).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    fn oid(s: &str) -> Oid {
        s.parse().unwrap()
    }

    fn bind(s: &str, value: i64) -> VarBind {
        VarBind::new(oid(s), Value::Integer(value))
    }

    #[test]
    fn pivot_orders_rows_by_index_and_cells_by_column() {
        let columns = [oid("1.3.6.1.2.1.2.2.1.2"), oid("1.3.6.1.2.1.2.2.1.8")];
        let walked = vec![
            // Deliberately out of order, with a row (10) the second column lacks.
            vec![
                bind("1.3.6.1.2.1.2.2.1.2.10", 110),
                bind("1.3.6.1.2.1.2.2.1.2.2", 102),
                bind("1.3.6.1.2.1.2.2.1.2.1", 101),
            ],
            vec![
                bind("1.3.6.1.2.1.2.2.1.8.1", 801),
                bind("1.3.6.1.2.1.2.2.1.8.2", 802),
                bind("1.3.6.1.2.1.2.2.1.8.3", 803),
            ],
        ];
        let table = pivot(&columns, walked.clone(), usize::MAX);
        let indexes: Vec<&Vec<u32>> = table.keys().collect();
        assert_eq!(indexes, [&vec![1], &vec![2], &vec![3], &vec![10]]);
        assert_eq!(
            table[&vec![1u32]].iter().collect::<Vec<_>>(),
            [
                (&columns[0], &Value::Integer(101)),
                (&columns[1], &Value::Integer(801)),
            ]
        );
        // Sparse rows only hold the cells that exist.
        assert_eq!(table[&vec![3u32]].len(), 1);
        assert_eq!(table[&vec![3u32]][&columns[1]], Value::Integer(803));
        assert_eq!(
            table[&vec![10u32]].keys().collect::<Vec<_>>(),
            [&columns[0]]
        );

        // The limit keeps the first rows in index order, complete.
        let limited = pivot(&columns, walked, 2);
        assert_eq!(limited.keys().collect::<Vec<_>>(), [&vec![1], &vec![2]]);
        assert_eq!(limited[&vec![2u32]].len(), 2);
    }

    #[test]
    fn pivot_handles_multi_part_indexes_and_foreign_bindings() {
        let columns = [oid("1.3.6.1.2.1.4.22.1.2")];
        let walked = vec![vec![
            bind("1.3.6.1.2.1.4.22.1.2.2.10.0.0.9", 1),
            bind("1.3.6.1.2.1.4.22.1.2.2.10.0.0.10", 2),
            bind("1.3.6.1.2.1.4.22.1.2.1.192.168.1.1", 3),
            // Not under the column at all: ignored.
            bind("1.3.6.1.2.1.4.22.1.3.1.192.168.1.1", 4),
        ]];
        let table = pivot(&columns, walked, usize::MAX);
        let indexes: Vec<Vec<u32>> = table.keys().cloned().collect();
        assert_eq!(
            indexes,
            [
                vec![1, 192, 168, 1, 1],
                vec![2, 10, 0, 0, 9],
                vec![2, 10, 0, 0, 10],
            ]
        );
        assert!(pivot(&columns, vec![vec![]], usize::MAX).is_empty());
        assert!(pivot(&[], vec![], 5).is_empty());
    }
}
