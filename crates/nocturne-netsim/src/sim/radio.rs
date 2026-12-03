//! The lab radio's medium: which radios are linked, and what each hears of
//! the other. The settings it acts on are `device/radio.rs`.
//!
//! A radio cable (`CableKind::Radio`) is the air between two radio ports. It
//! carries frames only while one end is associated with the other, and that is
//! decided here, by one rule (`docs/dev/spec-netsim.md`, *The lab radio*): a
//! non-root finds a root `2 s × (the position of the root's channel in the
//! non-root's effective list, from 1) + 3 s` after the later of "the root
//! began serving" and "the non-root began searching".
//!
//! Every instant is an exact function of the event that caused it. A find is
//! an event in the world's queue at its own instant, never something a
//! periodic check stumbles on, so one `advance` and a thousand that add up to
//! it give the same instants.

use std::collections::BTreeMap;

use crate::api::{LabEvent, LinkId, NodeId, SimTime};
use crate::device::radio::{RadioRole, RadioSettings, Regulatory};
use crate::ifname::{IfId, IfKind};
use crate::sim::{Event, World};
use crate::util::mac::Mac;

const SECOND: u64 = 1_000_000;

// ------------------------------------------------------------------ the air

/// The thermal floor of a channel, from 5 MHz bins at -101 dBm each (the
/// engine's `quiet_bin`): -101 + 10·log10(width / 5), in hundredths of a dB.
/// A table, so no logarithm is computed and every platform gets the same.
pub(crate) fn thermal_floor_cdb(width: u32) -> i64 {
    match width {
        40 => -9197,
        80 => -8896,
        _ => -9498,
    }
}

/// Signal-to-noise each modulation needs, dB (the engine's `snr_req`).
const SNR_REQ_DB: [i64; 10] = [4, 7, 9, 12, 16, 20, 21, 22, 27, 29];
/// Data bits per subcarrier per stream, in sixths (the engine's `bits`).
const BITS_SIXTHS: [u64; 10] = [3, 6, 9, 12, 18, 24, 27, 30, 36, 40];

/// The rate a received signal-to-noise carries, in tenths of Mbit/s: two
/// spatial streams, the highest modulation whose threshold is met, and none
/// (0) below the lowest. `nss · nsd · bits / 4 µs`.
pub(crate) fn rate_tenths(snr_cdb: i64, width: u32) -> u64 {
    let nsd: u64 = match width {
        40 => 108,
        80 => 234,
        _ => 52,
    };
    let Some(m) = SNR_REQ_DB.iter().rposition(|req| snr_cdb >= req * 100) else {
        return 0;
    };
    let bits = BITS_SIXTHS.get(m).copied().unwrap_or(0);
    // 2 streams × nsd × bits/6 / 4 µs, in tenths: nsd · bits · 10 / 12, rounded.
    (nsd * bits * 10 + 6) / 12
}

/// Hundredths of a dB to whole dB, rounded half up.
pub(crate) fn whole_db(cdb: i64) -> i64 {
    (cdb + 50).div_euclid(100)
}

fn loss_cdb(path_loss_db: f64) -> i64 {
    if path_loss_db.is_finite() {
        (path_loss_db * 100.0).round().clamp(0.0, 1e6) as i64
    } else {
        0
    }
}

// ---------------------------------------------------------------- runtime

/// What a radio was last started with. When it changes the radio starts
/// again: a root serves from that instant, a non-root searches from it.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Signature {
    Off,
    Root {
        ssid: String,
        key: String,
        country: &'static str,
        regulatory: Regulatory,
        serving: Option<u32>,
        width: u32,
        offset: i32,
    },
    NonRoot {
        ssid: String,
        key: String,
        country: &'static str,
        regulatory: Regulatory,
    },
}

/// A non-root's association with a root.
#[derive(Clone, Debug)]
pub(crate) struct Assoc {
    pub(crate) root: (NodeId, IfId),
    pub(crate) link: LinkId,
    pub(crate) channel: u32,
    pub(crate) width: u32,
    /// The root's start it was made with: a root that starts again loses it.
    epoch: u32,
    pub(crate) since: SimTime,
}

/// One registered peer, as `show radio peers` prints it. Levels in hundredths
/// of a dB, rates in tenths of Mbit/s.
#[derive(Clone, Debug)]
pub(crate) struct Peer {
    pub(crate) mac: Mac,
    pub(crate) name: String,
    pub(crate) signal_cdb: i64,
    pub(crate) remote_cdb: i64,
    pub(crate) noise_cdb: i64,
    pub(crate) tx_tenths: u64,
    pub(crate) rx_tenths: u64,
    pub(crate) since: SimTime,
}

/// A radio's live state. Cleared when its node restarts.
#[derive(Clone, Debug, Default)]
pub(crate) struct RadioRun {
    sig: Option<Signature>,
    epoch: u32,
    /// A root: when it began serving. A non-root: when its present search began.
    pub(crate) started: SimTime,
    /// A root: since when it has had room for one more station.
    open_since: SimTime,
    full: bool,
    pub(crate) assoc: Option<Assoc>,
    /// The list it walks, as last worked out.
    list: Vec<u32>,
    /// The instant a find of this radio is due, while one is.
    next_find: Option<SimTime>,
    /// `up`, `searching` or `down`.
    pub(crate) state: &'static str,
    /// The control frequency it is on now.
    pub(crate) channel: Option<u32>,
    /// Width of the channel it is on now (a root's own; a non-root's root's).
    pub(crate) width: Option<u32>,
    pub(crate) peers: Vec<Peer>,
    /// A root with several stations: the station a source address was last
    /// heard from, so that a frame for it goes to that station only.
    pub(crate) heard: BTreeMap<Mac, LinkId>,
}

impl RadioRun {
    pub(crate) fn root_address(&self) -> Option<Mac> {
        self.assoc
            .as_ref()
            .and_then(|_| self.peers.first())
            .map(|p| p.mac)
    }
}

/// The best root a searching non-root can find: when, which, over what.
/// Ordered by instant, then by the channel's place in the non-root's list
/// (two roots found at once: the first in its list order), then by root.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct Find {
    at: SimTime,
    position: usize,
    root: (NodeId, IfId),
    link: LinkId,
    channel: u32,
}

impl World {
    /// Radio ports of every node that has radio settings.
    fn radios(&self) -> Vec<(NodeId, IfId)> {
        self.nodes
            .iter()
            .flat_map(|(id, node)| node.cfg.radios.keys().map(move |port| (*id, *port)))
            .collect()
    }

    /// Radio cables touching a radio port.
    pub(crate) fn air_links(&self, node: NodeId, port: IfId) -> Vec<LinkId> {
        self.links
            .iter()
            .filter(|(_, l)| l.is_radio() && (l.a == (node, port) || l.b == (node, port)))
            .map(|(id, _)| *id)
            .collect()
    }

    /// Does any radio wait for a find that is due?
    pub(crate) fn radio_converging(&self) -> bool {
        self.nodes
            .values()
            .any(|n| n.radio_run.values().any(|run| run.next_find.is_some()))
    }

    fn signature(&self, node: NodeId, port: IfId) -> Option<(Signature, Vec<u32>)> {
        let n = self.nodes.get(&node)?;
        let settings = n.cfg.radios.get(&port)?;
        let enabled = n.powered
            && settings.role != RadioRole::Off
            && n.cfg.iface(port).is_some_and(|c| !c.shutdown);
        if !enabled {
            return Some((Signature::Off, Vec::new()));
        }
        let (ssid, key, country, regulatory) = (
            settings.ssid.clone(),
            settings.key.clone(),
            settings.country,
            settings.regulatory,
        );
        let sig = match settings.role {
            RadioRole::Root => Signature::Root {
                ssid,
                key,
                country,
                regulatory,
                serving: settings.serving_channel(),
                width: settings.width,
                offset: settings.offset,
            },
            RadioRole::NonRoot => Signature::NonRoot {
                ssid,
                key,
                country,
                regulatory,
            },
            RadioRole::Off => Signature::Off,
        };
        Some((sig, settings.effective_list()))
    }

    fn run(&self, radio: (NodeId, IfId)) -> Option<&RadioRun> {
        self.nodes.get(&radio.0)?.radio_run.get(&radio.1)
    }

    fn run_mut(&mut self, radio: (NodeId, IfId)) -> Option<&mut RadioRun> {
        self.nodes.get_mut(&radio.0)?.radio_run.get_mut(&radio.1)
    }

    /// Bring the radio medium up to date: start radios whose settings
    /// changed, drop associations that no longer hold, make the finds that
    /// are due, schedule the next ones, and show the result on the links and
    /// ports. Idempotent: run twice at one instant, the second run changes
    /// nothing.
    pub(crate) fn radio_solve(&mut self) {
        let radios = self.radios();
        if radios.is_empty() && !self.links.values().any(|l| l.is_radio()) {
            return;
        }
        let now = self.now;

        // A radio whose settings or power changed starts again now.
        for radio in &radios {
            let Some((sig, list)) = self.signature(radio.0, radio.1) else {
                continue;
            };
            let Some(node) = self.nodes.get_mut(&radio.0) else {
                continue;
            };
            let run = node.radio_run.entry(radio.1).or_default();
            if run.sig.as_ref() != Some(&sig) {
                run.sig = Some(sig);
                run.epoch = run.epoch.wrapping_add(1);
                run.started = now;
                run.open_since = now;
                run.full = false;
                run.assoc = None;
                run.list = list;
                run.next_find = None;
                run.heard.clear();
            } else if run.list != list {
                run.list = list;
                // A search walks its new list from now; an association stays.
                if run.assoc.is_none() {
                    run.started = now;
                    run.next_find = None;
                }
            }
        }

        // The air between two radios clears: they hear each other from now.
        for link in self.links.values_mut().filter(|l| l.is_radio()) {
            let blocked = link.fault_down || link.flap_down;
            if link.air_blocked && !blocked {
                link.air_since = now;
            }
            link.air_blocked = blocked;
        }

        // Associations that no longer hold.
        for radio in &radios {
            let Some(assoc) = self.run(*radio).and_then(|r| r.assoc.clone()) else {
                continue;
            };
            if !self.association_holds(*radio, &assoc) {
                self.drop_association(*radio, now);
            }
        }

        // A root holds no more stations than it takes: the latest go first.
        for root in &radios {
            let Some(max) = self.root_capacity(*root) else {
                continue;
            };
            let mut stations = self.stations_of(*root);
            stations.sort_by_key(|(radio, since)| (*since, *radio));
            while stations.len() > max {
                if let Some((radio, _)) = stations.pop() {
                    self.drop_association(radio, now);
                }
            }
            self.update_room(*root, now);
        }

        // Finds that are due, earliest first; a root that fills turns the
        // later ones away.
        loop {
            let mut due: Vec<((NodeId, IfId), Find)> = radios
                .iter()
                .filter_map(|radio| self.best_find(*radio).map(|find| (*radio, find)))
                .filter(|(_, find)| find.at <= now)
                .collect();
            due.sort_by_key(|(radio, find)| (find.at, *radio));
            let Some((radio, find)) = due.first().copied() else {
                break;
            };
            self.associate(radio, find, now);
            self.update_room(find.root, now);
        }

        // The next find of every radio still searching.
        for radio in &radios {
            let next = self.best_find(*radio).map(|find| find.at);
            let Some(run) = self.run_mut(*radio) else {
                continue;
            };
            if run.next_find == next {
                continue;
            }
            run.next_find = next;
            if let Some(at) = next
                && self.radio_wakeups.insert(at)
            {
                self.schedule(at, Event::Radio { at });
            }
        }

        self.show_radios(&radios, now);
    }

    fn association_holds(&self, radio: (NodeId, IfId), assoc: &Assoc) -> bool {
        let Some(link) = self.links.get(&assoc.link) else {
            return false;
        };
        let joins =
            (link.a == radio && link.b == assoc.root) || (link.b == radio && link.a == assoc.root);
        if !link.is_radio() || !joins || link.fault_down || link.flap_down {
            return false;
        }
        let (Some(own), Some(root)) = (self.run(radio), self.run(assoc.root)) else {
            return false;
        };
        match (&own.sig, &root.sig) {
            (
                Some(Signature::NonRoot { ssid, key, .. }),
                Some(Signature::Root {
                    ssid: root_ssid,
                    key: root_key,
                    serving: Some(channel),
                    ..
                }),
            ) => {
                ssid == root_ssid
                    && key == root_key
                    && *channel == assoc.channel
                    && root.epoch == assoc.epoch
            }
            _ => false,
        }
    }

    /// A non-root loses its root and searches again from now.
    fn drop_association(&mut self, radio: (NodeId, IfId), now: SimTime) {
        if let Some(run) = self.run_mut(radio) {
            run.assoc = None;
            run.started = now;
            run.next_find = None;
        }
    }

    /// How many stations a serving root takes; `None` for anything else.
    fn root_capacity(&self, root: (NodeId, IfId)) -> Option<usize> {
        let run = self.run(root)?;
        if !matches!(
            run.sig,
            Some(Signature::Root {
                serving: Some(_),
                ..
            })
        ) {
            return None;
        }
        let settings = self.nodes.get(&root.0)?.cfg.radios.get(&root.1)?;
        Some(settings.max_stations as usize)
    }

    /// The radios associated with a root, with the instant each joined.
    fn stations_of(&self, root: (NodeId, IfId)) -> Vec<((NodeId, IfId), SimTime)> {
        self.nodes
            .iter()
            .flat_map(|(id, node)| {
                node.radio_run.iter().filter_map(move |(port, run)| {
                    run.assoc
                        .as_ref()
                        .filter(|assoc| assoc.root == root)
                        .map(|assoc| ((*id, *port), assoc.since))
                })
            })
            .collect()
    }

    /// Note when a root that was full has room again.
    fn update_room(&mut self, root: (NodeId, IfId), now: SimTime) {
        let Some(max) = self.root_capacity(root) else {
            return;
        };
        let full = self.stations_of(root).len() >= max;
        if let Some(run) = self.run_mut(root) {
            if run.full && !full {
                run.open_since = now;
            }
            run.full = full;
        }
    }

    /// The root a searching non-root finds first, and when: for every root it
    /// hears with its name and key, serving on a channel of its list and with
    /// room, `2 s × position + 3 s` after the later of the root's opening, the
    /// search's start and the moment the two could hear each other.
    fn best_find(&self, radio: (NodeId, IfId)) -> Option<Find> {
        let run = self.run(radio)?;
        let Some(Signature::NonRoot { ssid, key, .. }) = &run.sig else {
            return None;
        };
        if run.assoc.is_some() {
            return None;
        }
        let mut best: Option<Find> = None;
        for link_id in self.air_links(radio.0, radio.1) {
            let Some(link) = self.links.get(&link_id) else {
                continue;
            };
            if link.fault_down || link.flap_down {
                continue;
            }
            let Some(root) = link.other_end(radio.0, radio.1) else {
                continue;
            };
            let Some(root_run) = self.run(root) else {
                continue;
            };
            let Some(Signature::Root {
                ssid: root_ssid,
                key: root_key,
                serving: Some(channel),
                ..
            }) = &root_run.sig
            else {
                continue;
            };
            if root_ssid != ssid || root_key != key || root_run.full {
                continue;
            }
            let Some(position) = run.list.iter().position(|mhz| mhz == channel) else {
                continue;
            };
            let since = run.started.max(root_run.open_since).max(link.air_since);
            let walk = (2 * (position as u64 + 1) + 3) * SECOND;
            let find = Find {
                at: since.saturating_add(walk),
                position,
                root,
                link: link_id,
                channel: *channel,
            };
            if best.is_none_or(|b| find < b) {
                best = Some(find);
            }
        }
        best
    }

    fn associate(&mut self, radio: (NodeId, IfId), find: Find, now: SimTime) {
        let Some(root) = self.run(find.root) else {
            return;
        };
        let epoch = root.epoch;
        let width = self
            .nodes
            .get(&find.root.0)
            .and_then(|n| n.cfg.radios.get(&find.root.1))
            .map_or(20, |s| s.width);
        if let Some(run) = self.run_mut(radio) {
            run.assoc = Some(Assoc {
                root: find.root,
                link: find.link,
                channel: find.channel,
                width,
                epoch,
                since: now,
            });
            run.next_find = None;
        }
    }

    /// Links, ports and reads from the associations: a radio link is up while
    /// it carries one; a root's radio is up while it serves, a non-root's
    /// while it is associated.
    fn show_radios(&mut self, radios: &[(NodeId, IfId)], now: SimTime) {
        let mut carrying: BTreeMap<LinkId, ((NodeId, IfId), (NodeId, IfId))> = BTreeMap::new();
        for radio in radios {
            if let Some(assoc) = self.run(*radio).and_then(|r| r.assoc.as_ref()) {
                carrying.insert(assoc.link, (*radio, assoc.root));
            }
        }
        let radio_links: Vec<LinkId> = self
            .links
            .iter()
            .filter(|(_, l)| l.is_radio())
            .map(|(id, _)| *id)
            .collect();
        for id in radio_links {
            let up = carrying.contains_key(&id);
            let Some(link) = self.links.get_mut(&id) else {
                continue;
            };
            if link.up != up {
                link.up = up;
                let (a, b) = (link.a.0, link.b.0);
                self.events.push(LabEvent::LinkState { link: id, up });
                self.touch();
                self.mark_dirty(a);
                self.mark_dirty(b);
            }
        }

        // What each end hears of the other, for the reads.
        let mut peers: BTreeMap<(NodeId, IfId), Vec<Peer>> = BTreeMap::new();
        for (link_id, (station, root)) in &carrying {
            let (Some(s), Some(r)) = (self.peer_side(*station), self.peer_side(*root)) else {
                continue;
            };
            let Some(assoc) = self.run(*station).and_then(|run| run.assoc.clone()) else {
                continue;
            };
            let loss = self
                .links
                .get(link_id)
                .map_or(0, |l| loss_cdb(l.path_loss_db()));
            let noise = thermal_floor_cdb(assoc.width);
            let at_station = r.settings.power_cdb(assoc.channel) - loss;
            let at_root = s.settings.power_cdb(assoc.channel) - loss;
            let down = rate_tenths(at_station - noise, assoc.width);
            let up = rate_tenths(at_root - noise, assoc.width);
            peers.entry(*station).or_default().push(Peer {
                mac: r.mac,
                name: r.name.clone(),
                signal_cdb: at_station,
                remote_cdb: at_root,
                noise_cdb: noise,
                tx_tenths: up,
                rx_tenths: down,
                since: assoc.since,
            });
            peers.entry(*root).or_default().push(Peer {
                mac: s.mac,
                name: s.name,
                signal_cdb: at_root,
                remote_cdb: at_station,
                noise_cdb: noise,
                tx_tenths: down,
                rx_tenths: up,
                since: assoc.since,
            });
        }

        for radio in radios {
            let (state, channel, width) = match self.run(*radio).and_then(|r| r.sig.clone()) {
                Some(Signature::Root {
                    serving: Some(channel),
                    width,
                    ..
                }) => ("up", Some(channel), Some(width)),
                Some(Signature::NonRoot { .. }) => {
                    match self.run(*radio).and_then(|r| r.assoc.as_ref()) {
                        Some(assoc) => ("up", Some(assoc.channel), Some(assoc.width)),
                        None => ("searching", None, None),
                    }
                }
                _ => ("down", None, None),
            };
            let mut list = peers.remove(radio).unwrap_or_default();
            list.sort_by_key(|p| (p.since, p.mac));
            let carrier = state == "up";
            let Some(node) = self.nodes.get_mut(&radio.0) else {
                continue;
            };
            if let Some(run) = node.radio_run.get_mut(&radio.1) {
                run.state = state;
                run.channel = channel;
                run.width = width;
                run.peers = list;
                if !carrier || run.peers.len() < 2 {
                    run.heard.clear();
                }
            }
            let changed = node
                .ifs
                .get_mut(&radio.1)
                .filter(|s| s.carrier != carrier)
                .map(|s| {
                    s.carrier = carrier;
                    s.last_change = now;
                })
                .is_some();
            if changed {
                self.mark_dirty(radio.0);
            }
        }
    }

    fn peer_side(&self, radio: (NodeId, IfId)) -> Option<PeerSide> {
        let node = self.nodes.get(&radio.0)?;
        Some(PeerSide {
            settings: node.cfg.radios.get(&radio.1)?.clone(),
            mac: node.ifs.get(&radio.1)?.mac,
            name: node.cfg.hostname.clone(),
        })
    }

    /// A frame arrived over the air at a root: remember which station its
    /// source is behind.
    pub(crate) fn radio_heard(&mut self, node: NodeId, port: IfId, src: Mac, link: LinkId) {
        if src.is_multicast() {
            return;
        }
        let Some(run) = self.run_mut((node, port)) else {
            return;
        };
        if run.peers.len() < 2 {
            return;
        }
        // Bounded: a flood of invented source addresses must not grow it.
        if run.heard.len() >= 4096 && !run.heard.contains_key(&src) {
            run.heard.clear();
        }
        run.heard.insert(src, link);
    }

    /// The radio links a frame out of a radio port goes over: the station
    /// its destination was heard from, or every link the radio carries.
    pub(crate) fn air_targets(&self, node: NodeId, port: IfId, dst: Mac) -> Vec<LinkId> {
        let up: Vec<LinkId> = self
            .air_links(node, port)
            .into_iter()
            .filter(|id| self.links.get(id).is_some_and(|l| l.up))
            .collect();
        if up.len() > 1
            && !dst.is_multicast()
            && let Some(link) = self.run((node, port)).and_then(|run| run.heard.get(&dst))
            && up.contains(link)
        {
            return vec![*link];
        }
        up
    }
}

struct PeerSide {
    settings: RadioSettings,
    mac: Mac,
    name: String,
}

/// Is this a radio port of a lab radio (one that takes radio cables)?
pub(crate) fn is_radio_port(node: &crate::sim::node::Node, port: IfId) -> bool {
    port.kind == IfKind::Dot11Radio && node.cfg.radios.contains_key(&port)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rates_follow_the_engines_default_table() {
        // The top of each width: 173.3, 360 and 780 Mbit/s with two streams.
        assert_eq!(rate_tenths(2900, 20), 1733);
        assert_eq!(rate_tenths(2900, 40), 3600);
        assert_eq!(rate_tenths(2900, 80), 7800);
        // A threshold met exactly is met; just under it is not.
        assert_eq!(rate_tenths(400, 20), 130);
        assert_eq!(rate_tenths(399, 20), 0);
        assert_eq!(whole_db(-5550), -55);
        assert_eq!(whole_db(-5551), -56);
        assert_eq!(whole_db(-5549), -55);
    }
}
