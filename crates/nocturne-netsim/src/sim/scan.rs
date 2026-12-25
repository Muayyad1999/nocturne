//! A lab radio's `scan` (`docs/dev/spec-netsim.md`, *The scan*): a job that
//! takes the radio off the air, listens for a second on each channel of its
//! list, and prints what it decoded when it ends.
//!
//! The job is the node's; what it hears is the world's to say, because a node
//! sees neither the air nor the other radios.

use std::fmt::Write as _;

use crate::api::{Fault, NodeId, SimTime};
use crate::device::radio::Span;
use crate::ifname::IfId;
use crate::sim::World;
use crate::sim::air::{DECODES_ABOVE_CDBM, Second, whole_db};
use crate::sim::fx::{Fx, Timer};
use crate::sim::node::Node;
use crate::sim::radio::loss_cdb;
use crate::util::mac::Mac;

const LISTENS_FOR: u64 = 1_000_000;

/// One transmitter a scan decoded, as it was last heard.
#[derive(Clone, Debug)]
pub(crate) struct Decoded {
    address: Mac,
    ssid: String,
    channel: u32,
    width: u32,
    signal_cdb: i64,
    noise_cdb: i64,
    name: String,
}

/// A scan under way.
#[derive(Clone, Debug)]
pub(crate) struct Scan {
    pub(crate) port: IfId,
    /// What it walks: the radio's list when it began, never empty.
    list: Vec<u32>,
    /// `None`: until it is stopped.
    rounds: Option<u32>,
    /// How many channels it has listened on, over all its rounds.
    listened: u64,
    /// In the order first heard.
    decoded: Vec<Decoded>,
}

impl Scan {
    pub(crate) fn new(port: IfId, list: Vec<u32>, rounds: Option<u32>) -> Scan {
        Scan {
            port,
            list,
            rounds,
            listened: 0,
            decoded: Vec::new(),
        }
    }

    /// The channel it has been listening on.
    fn channel(&self) -> Option<u32> {
        let at = self.listened.checked_rem(self.list.len() as u64)?;
        self.list.get(at as usize).copied()
    }

    /// It has listened on its channel, and this is what was there.
    fn hears(&mut self, there: Vec<Decoded>) {
        self.listened += 1;
        for new in there {
            match self.decoded.iter_mut().find(|d| d.address == new.address) {
                Some(known) => *known = new,
                None => self.decoded.push(new),
            }
        }
    }

    fn rounds_done(&self) -> bool {
        self.rounds
            .is_some_and(|rounds| self.listened >= u64::from(rounds) * self.list.len() as u64)
    }

    /// What it prints when it ends.
    pub(crate) fn table(&self) -> String {
        let ssid_width = self
            .decoded
            .iter()
            .map(|d| d.ssid.len())
            .max()
            .unwrap_or(0)
            .max(8)
            + 2;
        let mut out = String::new();
        let _ = writeln!(
            out,
            "{:<19}{:<ssid_width$}{:<9}{:<7}{:<8}{:<7}Name",
            "Address", "SSID", "Channel", "Width", "Signal", "Noise"
        );
        for d in &self.decoded {
            let _ = writeln!(
                out,
                "{:<19}{:<ssid_width$}{:<9}{:<7}{:<8}{:<7}{}",
                d.address.colon(),
                d.ssid,
                d.channel,
                d.width,
                whole_db(d.signal_cdb),
                whole_db(d.noise_cdb),
                d.name
            );
        }
        out
    }
}

impl Node {
    /// Start a scan of a radio that is on. It walks the list the radio has
    /// now, whatever is set while it runs.
    pub(crate) fn start_scan(
        &mut self,
        fx: &mut Fx,
        port: IfId,
        list: Vec<u32>,
        rounds: Option<u32>,
    ) -> u32 {
        let id = self.procs.spawn_scan(Scan::new(port, list, rounds));
        fx.arm(LISTENS_FOR, Timer::Scan { id });
        // The radio leaves its link this very moment.
        fx.dirty = true;
        id
    }
}

impl World {
    /// A scan has listened on one of its channels for a second. It goes on to
    /// the next one, or prints and gives the radio back.
    pub(crate) fn scan_listened(&mut self, node: NodeId, id: u32) {
        let Some(n) = self.nodes.get(&node) else {
            return;
        };
        let Some(scan) = n.procs.scan(id) else {
            return;
        };
        let port = scan.port;
        if !n.radio_enabled(port) {
            // What it heard so far is not what was asked for: say so, and in
            // the form that every refusal has.
            self.end_scan(node, id, "% the radio was turned off during the scan\n");
            return;
        }
        let there = scan
            .channel()
            .map(|channel| self.decodable(node, port, channel))
            .unwrap_or_default();
        let endless = self
            .faults
            .values()
            .any(|fault| matches!(fault, Fault::ScanNeverEnds { node: at } if *at == node));
        let Some(scan) = self
            .nodes
            .get_mut(&node)
            .and_then(|n| n.procs.scan_mut(id))
        else {
            return;
        };
        scan.hears(there);
        if scan.rounds_done() && !endless {
            self.end_scan(node, id, "");
        } else {
            self.with_node(node, |_, fx| fx.arm(LISTENS_FOR, Timer::Scan { id }));
        }
    }

    fn end_scan(&mut self, node: NodeId, id: u32, remark: &str) {
        self.with_node(node, |n, fx| {
            n.procs.finish_scan(id, remark);
            // The radio starts again.
            fx.dirty = true;
        });
    }

    /// Stop a job the way the abort key does, and let go of what it held: a
    /// radio that was scanning starts again.
    pub(crate) fn stop_job(&mut self, node: NodeId, id: u32) {
        let Some(n) = self.nodes.get_mut(&node) else {
            return;
        };
        let scanning = n.procs.scan(id).is_some();
        n.proc_abort(id);
        if scanning {
            self.mark_dirty(node);
            self.reconcile();
        }
    }

    /// Every transmitter a radio decodes while it listens on one 20 MHz
    /// channel: the sources of its air whose network is found there, whether
    /// or not they are busy, and the roots of the lab that serve there. A
    /// station announces nothing and is never decoded.
    fn decodable(&self, node: NodeId, port: IfId, channel: u32) -> Vec<Decoded> {
        let second = Second::until(self.seed, self.now);
        let row = Span::row(channel);
        let noise = |except: Option<Mac>| self.ear(node, row, 20, except).noise_cdb(second);
        let mut there: Vec<Decoded> = self
            .sources_at(node)
            .iter()
            .filter(|source| source.decodable && source.control_mhz == channel)
            .map(|source| Decoded {
                address: source.address,
                ssid: source.ssid.clone(),
                channel,
                width: source.width_mhz,
                signal_cdb: source.level_cdb,
                noise_cdb: noise(Some(source.address)),
                name: source.name.clone(),
            })
            .collect();
        for link in self.air_links(node, port) {
            let root = self
                .links
                .get(&link)
                .filter(|l| !l.fault_down && !l.flap_down)
                .and_then(|l| Some((l.other_end(node, port)?, l.path_loss_db())));
            let Some((root, loss)) = root else {
                continue;
            };
            let serves = self.root_serves(root, self.now) == Some(channel);
            let (true, Some(settings), Some((address, name))) =
                (serves, self.radio_settings(root), self.peer_side(root))
            else {
                continue;
            };
            there.push(Decoded {
                address,
                ssid: settings.ssid.clone(),
                channel,
                width: settings.width,
                signal_cdb: settings.power_cdb(channel) - loss_cdb(loss),
                noise_cdb: noise(None),
                name,
            });
        }
        there.retain(|d| d.signal_cdb > DECODES_ABOVE_CDBM);
        there.sort_by_key(|d| d.address);
        there
    }

    /// The channel a root serves on at an instant.
    fn root_serves(&self, root: (NodeId, IfId), at: SimTime) -> Option<u32> {
        self.nodes.get(&root.0)?.radio_run.get(&root.1)?.serving(at)
    }
}
