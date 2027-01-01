//! Counting a flow once, whatever number of versions it is sent in.
//!
//! After its version has been changed, RouterOS 7.16.2 goes on sending the
//! one before beside the new one: one stream more with every change — the
//! same version twice, when it is changed there and back — until
//! traffic-flow is switched off and on. Added up, every byte on the screen
//! would be two or three.
//!
//! What gives it away is the clock: all those datagrams leave together, from
//! one port, and say the same time and the same uptime. Two programs behind
//! one address, or a device whose version was changed and which sends only
//! the new one, never do that, and everything they send is counted.
//!
//! So one version is followed. What another one reports beside it, at the
//! same moment, was in the first already. Which records stand in which
//! datagram says nothing: a version-1 datagram holds twenty-four, a
//! version-5 one thirty, a version-9 one fifteen, the streams are sent
//! interleaved, and what is left of one goes out with the next flush.
//!
//! IPv4 and IPv6 are followed apart: NetFlow v1 and v5 cannot carry IPv6,
//! and what only another stream reports has not been counted.

use std::collections::HashSet;
use std::hash::{DefaultHasher, Hash, Hasher};

use nocturne_netprobe::flow::{ExportClock, FlowBatch, FlowRecord};

/// How long an exporter is taken to send its flows more than once after it
/// last did.
const REMEMBERED_MS: i64 = 600_000;
/// How long records wait for the version that is followed to turn up beside
/// them. The datagrams of one flush arrive within a few milliseconds.
const WAIT_MS: i64 = 2_000;
/// The most records that wait, of one family of one exporter. A flush that
/// long without the version that is followed is one that no longer comes —
/// and if it does, the version that waited is the one followed by then.
const MAX_WAITING: usize = 512;
/// The records remembered to know one of the same version again, in each of
/// two generations.
const MAX_SEEN: usize = 1_024;

/// What one exporter's flows are counted by.
#[derive(Debug, Default)]
pub struct Once {
    /// IPv4 and IPv6.
    families: [Family; 2],
    /// Fingerprints of the records counted last, the newer half first.
    seen: [HashSet<u64>; 2],
    /// When a flow last came again, and the versions that took part since
    /// that began.
    repeated_at: Option<i64>,
    versions: Vec<u8>,
}

#[derive(Debug, Default)]
struct Family {
    /// The version that is followed.
    version: Option<u8>,
    /// The flush it was last heard in.
    heard: ExportClock,
    waiting: Option<Waiting>,
}

/// Records of another version from an exporter known to send several, before
/// the followed one was heard in that flush: repeats if it still comes, and
/// news if it does not.
#[derive(Debug)]
struct Waiting {
    version: u8,
    sent: ExportClock,
    since: i64,
    /// Never an empty one.
    datagrams: Vec<Vec<FlowRecord>>,
}

impl Waiting {
    fn len(&self) -> usize {
        self.datagrams.iter().map(Vec::len).sum()
    }
}

/// What of a datagram is to be counted.
#[derive(Debug, Default)]
pub struct Admitted<'a> {
    /// Records of earlier datagrams that turned out to be news.
    pub waited: Vec<Waited>,
    pub new: Vec<&'a FlowRecord>,
    /// How many, of this datagram and of those that waited, were counted
    /// before in another version.
    pub repeated: u64,
}

/// Records that waited and are news after all.
#[derive(Debug, PartialEq)]
pub struct Waited {
    /// When they were received: that is the minute they belong to, however
    /// long it took until somebody asked.
    pub since: i64,
    pub records: Vec<FlowRecord>,
    /// How many that waited with them were the same ones again.
    pub repeated: u64,
}

fn family_of(record: &FlowRecord) -> usize {
    usize::from(record.src.contains(':') || record.dst.contains(':'))
}

/// A record by everything it says about its flow, its times among it: no two
/// flows of one exporter agree in all of that. `None` when it does not say
/// when the flow was: two questions to a name server may then look the same
/// and be two.
fn fingerprint(record: &FlowRecord) -> Option<u64> {
    if (record.start_ms, record.end_ms) == (0, 0) {
        return None;
    }
    let mut hasher = DefaultHasher::new();
    (
        (record.version, &record.src, &record.dst),
        (record.src_port, record.dst_port, record.protocol),
        (record.input_if, record.output_if, record.tos),
        (record.bytes, record.packets),
        (record.start_ms, record.end_ms, record.tcp_flags),
    )
        .hash(&mut hasher);
    Some(hasher.finish())
}

impl Once {
    /// Take in one datagram received at `now`.
    pub fn admit<'a>(&mut self, batch: &'a FlowBatch, now: i64) -> Admitted<'a> {
        let mut admitted = Admitted::default();
        for family in 0..2 {
            let records: Vec<&FlowRecord> = batch
                .records
                .iter()
                .filter(|record| family_of(record) == family)
                .collect();
            if !records.is_empty() {
                self.admit_family(family, batch, records, now, &mut admitted);
            }
        }
        admitted
    }

    fn admit_family<'a>(
        &mut self,
        family: usize,
        batch: &FlowBatch,
        records: Vec<&'a FlowRecord>,
        now: i64,
        admitted: &mut Admitted<'a>,
    ) {
        if self.families[family]
            .waiting
            .as_ref()
            .is_some_and(|waiting| !waiting.sent.same_moment(&batch.sent))
        {
            admitted.waited.extend(self.settle(family));
        }
        let several = self.several(now);
        let followed = &mut self.families[family];
        let version = *followed.version.get_or_insert(batch.version);
        if version == batch.version {
            followed.heard = batch.sent;
            if let Some(waiting) = followed.waiting.take() {
                admitted.repeated += waiting.len() as u64;
                self.note(now, [version, waiting.version]);
            }
            let again = self.seen_before(&records);
            for (record, again) in records.into_iter().zip(again) {
                if again && several {
                    admitted.repeated += 1;
                    self.note(now, [version, version]);
                } else {
                    admitted.new.push(record);
                }
            }
        } else if followed.heard.same_moment(&batch.sent) {
            admitted.repeated += records.len() as u64;
            self.note(now, [version, batch.version]);
        } else if !several {
            // Its version was changed, as far as anybody can tell.
            followed.version = Some(batch.version);
            followed.heard = batch.sent;
            self.seen_before(&records);
            admitted.new.extend(records);
        } else {
            let waiting = followed.waiting.get_or_insert_with(|| Waiting {
                version: batch.version,
                sent: batch.sent,
                since: now,
                datagrams: Vec::new(),
            });
            if waiting.version != batch.version {
                // One of them is enough to wait for.
                admitted.repeated += records.len() as u64;
                return;
            }
            waiting
                .datagrams
                .push(records.into_iter().cloned().collect());
            if waiting.len() > MAX_WAITING {
                admitted.waited.extend(self.settle(family));
            }
        }
    }

    /// The followed version did not come beside what waits: what waits is
    /// news, and its version is followed from now on.
    fn settle(&mut self, family: usize) -> Option<Waited> {
        let followed = &mut self.families[family];
        let waiting = followed.waiting.take()?;
        followed.version = Some(waiting.version);
        followed.heard = waiting.sent;
        let mut waited = Waited {
            since: waiting.since,
            records: Vec::new(),
            repeated: 0,
        };
        for datagram in waiting.datagrams {
            let again = self.seen_before(&datagram.iter().collect::<Vec<_>>());
            for (record, again) in datagram.into_iter().zip(again) {
                match again {
                    true => waited.repeated += 1,
                    false => waited.records.push(record),
                }
            }
        }
        Some(waited)
    }

    /// Records that have waited long enough to be news.
    pub fn overdue(&mut self, now: i64) -> Vec<Waited> {
        let mut overdue = Vec::new();
        for family in 0..2 {
            if self.families[family]
                .waiting
                .as_ref()
                .is_some_and(|waiting| !(0..WAIT_MS).contains(&(now - waiting.since)))
            {
                overdue.extend(self.settle(family));
            }
        }
        overdue
    }

    /// How many records wait to be told apart.
    pub fn waiting(&self) -> usize {
        self.families
            .iter()
            .filter_map(|family| family.waiting.as_ref())
            .map(Waiting::len)
            .sum()
    }

    /// The versions the exporter sends at once, ascending; empty when it
    /// does not.
    pub fn at_once(&self, now: i64) -> &[u8] {
        match self.several(now) {
            true => &self.versions,
            false => &[],
        }
    }

    fn several(&self, now: i64) -> bool {
        self.repeated_at.is_some_and(|at| now - at <= REMEMBERED_MS)
    }

    fn note(&mut self, now: i64, versions: [u8; 2]) {
        if !self.several(now) {
            self.versions.clear();
        }
        for version in versions {
            if let Err(place) = self.versions.binary_search(&version) {
                self.versions.insert(place, version);
            }
        }
        self.repeated_at = Some(now);
    }

    /// Which records of one datagram stood in an earlier one, and remember
    /// them all.
    ///
    /// Two that are alike in the *same* datagram are two flows: a stream
    /// that is sent twice over comes in datagrams of its own.
    fn seen_before(&mut self, records: &[&FlowRecord]) -> Vec<bool> {
        let prints: Vec<Option<u64>> = records.iter().map(|record| fingerprint(record)).collect();
        let again = prints
            .iter()
            .map(|print| {
                print.is_some_and(|print| self.seen.iter().any(|half| half.contains(&print)))
            })
            .collect();
        for print in prints.into_iter().flatten() {
            if self.seen[0].len() >= MAX_SEEN {
                self.seen.swap(0, 1);
                self.seen[0].clear();
            }
            self.seen[0].insert(print);
        }
        again
    }
}
