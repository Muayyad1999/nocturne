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
/// The most records that wait. A flush that long without the version that
/// is followed is one that no longer comes.
const MAX_WAITING: usize = 2_048;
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
    records: Vec<FlowRecord>,
}

/// What of a datagram is to be counted.
#[derive(Debug, Default)]
pub struct Admitted<'a> {
    /// Records of earlier datagrams that turned out to be news.
    pub waited: Vec<FlowRecord>,
    pub new: Vec<&'a FlowRecord>,
    /// How many, of this datagram and of those that waited, were counted
    /// before in another version.
    pub repeated: u64,
}

fn family_of(record: &FlowRecord) -> usize {
    usize::from(record.src.contains(':') || record.dst.contains(':'))
}

/// A record by everything it says about its flow, its times among it: no two
/// flows of one exporter agree in all of that.
fn fingerprint(record: &FlowRecord) -> u64 {
    let mut hasher = DefaultHasher::new();
    (
        (record.version, &record.src, &record.dst),
        (record.src_port, record.dst_port, record.protocol),
        (record.input_if, record.output_if, record.tos),
        (record.bytes, record.packets),
        (record.start_ms, record.end_ms, record.tcp_flags),
    )
        .hash(&mut hasher);
    hasher.finish()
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
            admitted.waited.append(&mut self.settle(family));
        }
        let several = self.several(now);
        let followed = &mut self.families[family];
        let version = *followed.version.get_or_insert(batch.version);
        if version == batch.version {
            followed.heard = batch.sent;
            if let Some(waiting) = followed.waiting.take() {
                admitted.repeated += waiting.records.len() as u64;
                self.note(now, [version, waiting.version]);
            }
            for record in records {
                if self.is_new(record) || !several {
                    admitted.new.push(record);
                } else {
                    admitted.repeated += 1;
                    self.note(now, [version, version]);
                }
            }
        } else if followed.heard.same_moment(&batch.sent) {
            admitted.repeated += records.len() as u64;
            self.note(now, [version, batch.version]);
        } else if !several {
            // Its version was changed, as far as anybody can tell.
            followed.version = Some(batch.version);
            followed.heard = batch.sent;
            for record in records {
                self.is_new(record);
                admitted.new.push(record);
            }
        } else {
            let waiting = followed.waiting.get_or_insert_with(|| Waiting {
                version: batch.version,
                sent: batch.sent,
                since: now,
                records: Vec::new(),
            });
            if waiting.version != batch.version {
                // One of them is enough to wait for.
                admitted.repeated += records.len() as u64;
                return;
            }
            waiting.records.extend(records.into_iter().cloned());
            if waiting.records.len() > MAX_WAITING {
                admitted.waited.append(&mut self.settle(family));
            }
        }
    }

    /// The followed version did not come beside what waits: what waits is
    /// news, and its version is followed from now on.
    fn settle(&mut self, family: usize) -> Vec<FlowRecord> {
        let followed = &mut self.families[family];
        let Some(waiting) = followed.waiting.take() else {
            return Vec::new();
        };
        followed.version = Some(waiting.version);
        followed.heard = waiting.sent;
        waiting
            .records
            .into_iter()
            .filter(|record| self.is_new(record))
            .collect()
    }

    /// Records that have waited long enough to be news.
    pub fn overdue(&mut self, now: i64) -> Vec<FlowRecord> {
        let mut overdue = Vec::new();
        for family in 0..2 {
            if self.families[family]
                .waiting
                .as_ref()
                .is_some_and(|waiting| !(0..WAIT_MS).contains(&(now - waiting.since)))
            {
                overdue.append(&mut self.settle(family));
            }
        }
        overdue
    }

    /// How many records wait to be told apart.
    pub fn waiting(&self) -> usize {
        self.families
            .iter()
            .filter_map(|family| family.waiting.as_ref())
            .map(|waiting| waiting.records.len())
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

    /// Whether a record of the followed version has not been seen, and
    /// remember it.
    fn is_new(&mut self, record: &FlowRecord) -> bool {
        let fingerprint = fingerprint(record);
        if self.seen.iter().any(|half| half.contains(&fingerprint)) {
            return false;
        }
        if self.seen[0].len() >= MAX_SEEN {
            self.seen.swap(0, 1);
            self.seen[0].clear();
        }
        self.seen[0].insert(fingerprint);
        true
    }
}
