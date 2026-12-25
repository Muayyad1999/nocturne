//! One end of a link as last read.

use nocturne_drivers::model::{Radio, RadioPeer};

use crate::air::Air;
use crate::links::{LinkRecord, MASTER, SLAVE};
use crate::mac::Mac;

/// What the latest reads hold of one end. Everything is `None` for an end
/// that is only an address.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct EndReads<'a> {
    pub radio: Option<&'a Radio>,
    pub radio_at: Option<i64>,
    /// The end's own row about the other end.
    pub peer: Option<&'a RadioPeer>,
    pub peers_at: Option<i64>,
    /// One of the two reads has not been checked against a real device.
    pub unverified: bool,
}

impl<'a> EndReads<'a> {
    pub fn both(air: &'a Air, link: &LinkRecord) -> [EndReads<'a>; 2] {
        [MASTER, SLAVE].map(|end| EndReads::of(air, link, end).unwrap_or_default())
    }

    fn of(air: &'a Air, link: &LinkRecord, end: usize) -> Option<EndReads<'a>> {
        let spot = link.ends[end].spot()?;
        let reads = air.reads(&spot.device_id)?;
        let other = link.ends[1 - end].mac;
        Some(EndReads {
            radio: reads.radio(&spot.interface),
            radio_at: reads.radios.as_ref().map(|table| table.at),
            peer: reads
                .peers_on(&spot.interface)
                .find(|peer| other.is_some() && Mac::parse(&peer.peer_mac) == other),
            peers_at: reads.peers.as_ref().map(|table| table.at),
            unverified: reads.unverified(),
        })
    }

    /// The signal this end receives from the other, by its own account or by
    /// the other's, which is told how it is heard; and when that was read.
    pub fn signal(&self, other: &EndReads) -> Option<(i32, Option<i64>)> {
        let own = self.peer.and_then(|peer| peer.signal_dbm);
        let told = || other.peer.and_then(|peer| peer.remote_signal_dbm);
        own.map(|signal| (signal, self.peers_at))
            .or_else(|| told().map(|signal| (signal, other.peers_at)))
    }

    /// The device's own quality figure for what this end sends, only where
    /// 100 is good: an error rate is another figure and never stands in.
    pub fn quality(&self) -> Option<f32> {
        let peer = self.peer?;
        (peer.quality_kind.as_deref() == Some("ccq"))
            .then_some(peer.tx_quality_pct)
            .flatten()
    }
}
