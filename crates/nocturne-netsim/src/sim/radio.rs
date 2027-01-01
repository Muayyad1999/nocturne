//! The lab radio's medium: which radios are linked, on which channel each root
//! is, and what each end hears of the other. The settings it acts on are
//! `device/radio.rs`; what else is in the air is `sim/air.rs`.
//!
//! A radio cable (`CableKind::Radio`) is the air between two radio ports. It
//! carries frames only while one end is associated with the other, and that is
//! decided here, by one rule (`docs/dev/spec-netsim.md`, *The lab radio*): a
//! non-root looks at a root's channel `2 s × (its position in the non-root's
//! effective list, from 1) + 3 s` after the later of "the root began serving"
//! and "the non-root began searching", and once in every round of its list
//! after that. The first look at which both can understand each other finds.
//!
//! Every instant is an exact function of the event that caused it. A find, a
//! link that drops for noise, the end of a wait for radar and a root's leaving
//! are events in the world's queue at their own instants, never something a
//! periodic check stumbles on, so one `advance` and a thousand that add up to
//! it give the same instants.

use std::collections::BTreeMap;

use crate::api::{Fault, LabEvent, LinkId, NodeId, SimTime};
use crate::device::radio::{Mark, RadioRole, RadioSettings, Regulatory, Span};
use crate::ifname::{IfId, IfKind};
use crate::sim::air::{Look, Path, Reception, Second, Watch, look};
use crate::sim::node::Node;
use crate::sim::{Event, World};
use crate::util::mac::Mac;

const SECOND: u64 = 1_000_000;
/// How long a radio listens on each channel of its list while it searches.
const DWELL: u64 = 2 * SECOND;
/// What a root takes to leave a channel once radar is heard on it, and how
/// long nothing brings it back there.
const RADAR_LEAVES_AFTER: u64 = 10 * SECOND;
const RADAR_BARS_FOR: u64 = 1800 * SECOND;

pub(crate) fn loss_cdb(path_loss_db: f64) -> i64 {
    if path_loss_db.is_finite() {
        (path_loss_db * 100.0).round().clamp(0.0, 1e6) as i64
    } else {
        0
    }
}

// ---------------------------------------------------------------- runtime

/// What a radio was last started with. When it changes the radio starts
/// again: a root goes to its channel at that instant, a non-root searches from
/// it.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Signature {
    Off,
    /// Off the air for a scan. Whatever is set meanwhile is started with when
    /// the scan ends.
    Scanning,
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
    /// What the air does to it, and when it has had enough.
    watch: Watch,
}

/// One registered peer, as `show radio peers` prints it.
#[derive(Clone, Debug)]
pub(crate) struct Peer {
    pub(crate) mac: Mac,
    pub(crate) name: String,
    pub(crate) link: LinkId,
    /// What this radio receives of the peer, and the peer of this radio.
    pub(crate) here: Reception,
    pub(crate) there: Reception,
    pub(crate) since: SimTime,
}

/// Spectrum a root heard radar in and keeps off. It outlives a restart: the
/// time runs for the channel, not for the radio.
#[derive(Clone, Debug)]
pub(crate) struct RadarBar {
    port: IfId,
    span: Span,
    until: SimTime,
}

/// A radio's live state. Cleared when its node restarts.
#[derive(Clone, Debug, Default)]
pub(crate) struct RadioRun {
    sig: Option<Signature>,
    epoch: u32,
    /// A root: when it went to the channel it is on. A non-root: when its
    /// present search began.
    started: SimTime,
    /// A root: the channel it is on. Not the one it is set to once radar has
    /// sent it elsewhere; `None` when there is none it may use.
    on: Option<u32>,
    /// A root: from when on it serves there, its wait for radar over.
    serves_from: SimTime,
    /// A root: since when it has had room for one more station.
    open_since: SimTime,
    full: bool,
    pub(crate) assoc: Option<Assoc>,
    /// The list it walks, as last worked out.
    list: Vec<u32>,
    /// It starts again although nothing it was started with changed: what a
    /// node option makes of a setting.
    restart: bool,
    /// A root that has answered a `set channel` and stays on its old channel
    /// until then (`NodeOptions::retune_after_ms`).
    stays_until: Option<SimTime>,
    /// The instant a find of this radio is due, while one is.
    next_find: Option<SimTime>,
    /// `up`, `searching`, `radar-wait`, `scanning` or `down`.
    pub(crate) state: &'static str,
    /// The control frequency it is on now.
    pub(crate) channel: Option<u32>,
    /// Width of the channel it is on now (a root's own; a non-root's root's).
    pub(crate) width: Option<u32>,
    pub(crate) peers: Vec<Peer>,
    /// A root with several stations: the station a source address was last
    /// heard from, so that a frame for it goes to that station only.
    pub(crate) heard: BTreeMap<Mac, LinkId>,
    /// A root whose node has the option: the number of each station's own port,
    /// the lowest that was free when it joined.
    station_ports: BTreeMap<LinkId, u32>,
}

impl RadioRun {
    pub(crate) fn root_address(&self) -> Option<Mac> {
        self.assoc
            .as_ref()
            .and_then(|_| self.peers.first())
            .map(|p| p.mac)
    }

    /// A root: the channel it serves on now. While it listens for radar it is
    /// on its channel and serves nobody.
    pub(crate) fn serving(&self, now: SimTime) -> Option<u32> {
        self.on.filter(|_| self.serves_from <= now)
    }

    /// What this radio can send in one second, in tenths of Mbit/s. A root
    /// with several stations is taken by its fastest: how they share the air
    /// is not modelled.
    pub(crate) fn sends_tenths(&self, at: Second) -> Option<u64> {
        self.peers.iter().map(|p| p.there.rate_tenths(at)).max()
    }
}

impl Signature {
    /// Does only the channel lie between the two?
    fn retunes_to(&self, other: &Signature) -> bool {
        match (self.clone(), other) {
            (
                Signature::Root {
                    ssid,
                    key,
                    country,
                    regulatory,
                    width,
                    offset,
                    ..
                },
                Signature::Root { serving, .. },
            ) => {
                *other
                    == Signature::Root {
                        ssid,
                        key,
                        country,
                        regulatory,
                        serving: *serving,
                        width,
                        offset,
                    }
            }
            _ => false,
        }
    }
}

impl Node {
    /// What the node's options make of settings that were just accepted for
    /// one of its radios. What the settings themselves bring about,
    /// `World::radio_solve` sees.
    pub(crate) fn start_again(
        &mut self,
        now: SimTime,
        port: IfId,
        old: &RadioSettings,
        new: &RadioSettings,
        named: &[&'static str],
    ) {
        let options = &self.options;
        let same_value = options.same_value_restarts
            && named
                .iter()
                .any(|property| old.value(property) == new.value(property));
        let new_list = options.list_change_restarts
            && new.role == RadioRole::NonRoot
            && old.scan_list != new.scan_list;
        // Only what follows a `set channel` waits; anything else that starts a
        // radio does so at once, and takes a retune that was waiting with it.
        let retunes =
            new.role == RadioRole::Root && named.contains(&"channel") && (
                old.channel != new.channel || same_value
            );
        let wait = u64::from(options.retune_after_ms) * 1000;
        if !(same_value || new_list || retunes) {
            return;
        }
        let run = self.radio_run.entry(port).or_default();
        run.restart |= same_value || new_list;
        run.stays_until = (retunes && wait > 0).then(|| now.saturating_add(wait));
    }

    /// Where a bridge learns what is behind a source it heard over the air: on
    /// the radio, or on the port of the station it came from.
    pub(crate) fn learns_on(&self, port: IfId, src: Mac) -> IfId {
        let station = self.radio_run.get(&port).and_then(|run| {
            let link = run.heard.get(&src)?;
            run.station_ports.get(link)
        });
        station.map_or(port, |number| port.with_sub(*number))
    }

    /// The ports of the stations its roots have now.
    pub(crate) fn station_ports(&self) -> Vec<IfId> {
        self.radio_run
            .iter()
            .flat_map(|(port, run)| run.station_ports.values().map(|n| port.with_sub(*n)))
            .collect()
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

/// What a non-root's search comes to, as far as the air has been read.
#[derive(Clone, Copy, Debug, Default)]
struct Search {
    find: Option<Find>,
    /// A root it cannot understand yet: when to read on.
    look_again_at: Option<SimTime>,
}

/// The first of two instants, where there is any.
fn earlier(a: Option<SimTime>, b: Option<SimTime>) -> Option<SimTime> {
    match (a, b) {
        (Some(a), Some(b)) => Some(a.min(b)),
        (a, b) => a.or(b),
    }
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

    /// Is a radio on its way to something: a find that is due, the end of a
    /// root's wait for radar, or a retune it has answered for?
    pub(crate) fn radio_converging(&self) -> bool {
        self.nodes.values().any(|n| {
            n.radio_run.values().any(|run| {
                run.next_find.is_some()
                    || (run.on.is_some() && run.serves_from > self.now)
                    || run.stays_until.is_some_and(|at| at > self.now)
            })
        })
    }

    fn signature(&self, node: NodeId, port: IfId) -> Option<(Signature, Vec<u32>)> {
        let n = self.nodes.get(&node)?;
        let settings = n.cfg.radios.get(&port)?;
        if !n.radio_enabled(port) {
            return Some((Signature::Off, Vec::new()));
        }
        if n.procs.scan_on(port).is_some() {
            return Some((Signature::Scanning, Vec::new()));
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

    pub(crate) fn radio_settings(&self, radio: (NodeId, IfId)) -> Option<&RadioSettings> {
        self.nodes.get(&radio.0)?.cfg.radios.get(&radio.1)
    }

    /// Look at the medium again at this instant.
    fn wake_radios(&mut self, at: Option<SimTime>) {
        if let Some(at) = at
            && at > self.now
            && self.radio_wakeups.insert(at)
        {
            self.schedule(at, Event::Radio { at });
        }
    }

    /// Bring the radio medium up to date: start radios whose settings
    /// changed, let roots leave radar, drop associations that no longer hold,
    /// make the finds that are due, see to it that the medium is looked at
    /// again when the next thing happens in it, and show the result on the
    /// links and ports. Idempotent: run twice at one instant, the second run
    /// changes nothing.
    pub(crate) fn radio_solve(&mut self) {
        let radios = self.radios();
        if radios.is_empty() && !self.links.values().any(|l| l.is_radio()) {
            return;
        }
        let now = self.now;

        // A radio whose settings or power changed, or whose scan is over,
        // starts again now.
        for radio in &radios {
            let Some((sig, list)) = self.signature(radio.0, radio.1) else {
                continue;
            };
            let Some(node) = self.nodes.get_mut(&radio.0) else {
                continue;
            };
            let run = node.radio_run.entry(radio.1).or_default();
            // A radio that stays on its channel a little longer is left alone
            // until then, unless something else starts it again.
            let stays = run.stays_until.is_some_and(|at| at > now)
                && run.sig.as_ref().is_some_and(|old| old.retunes_to(&sig));
            if stays {
                continue;
            }
            run.stays_until = None;
            if std::mem::take(&mut run.restart) || run.sig.as_ref() != Some(&sig) {
                run.sig = Some(sig);
                run.assoc = None;
                run.list = list;
                run.next_find = None;
                run.heard.clear();
                self.take_channel(*radio, None);
            } else if run.list != list {
                run.list = list;
                // A search walks its new list from now; an association stays.
                // A root is where it is: its list says where it goes next.
                if run.assoc.is_none() && matches!(run.sig, Some(Signature::NonRoot { .. })) {
                    run.started = now;
                    run.next_find = None;
                }
            }
        }

        for root in &radios {
            self.heed_radar(*root);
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
            let path = self
                .path(*radio, assoc.root, assoc.link, assoc.channel)
                .filter(|_| self.association_holds(*radio, &assoc));
            let Some(path) = path else {
                self.drop_association(*radio);
                continue;
            };
            let watch = assoc
                .watch
                .renewed(&path, self.seed, now)
                .unwrap_or(assoc.watch);
            if watch.drops_at.is_some_and(|at| at <= now) {
                self.drop_association(*radio);
                self.log_lost(*radio, assoc.root);
            } else if let Some(held) = self.run_mut(*radio).and_then(|r| r.assoc.as_mut()) {
                held.watch = watch;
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
                    self.drop_association(radio);
                }
            }
            self.update_room(*root);
        }

        // Finds that are due, earliest first; a root that fills turns the
        // later ones away.
        loop {
            let mut due: Vec<((NodeId, IfId), Find)> = radios
                .iter()
                .filter_map(|radio| self.search(*radio).find.map(|find| (*radio, find)))
                .filter(|(_, find)| find.at <= now)
                .collect();
            due.sort_by_key(|(radio, find)| (find.at, *radio));
            let Some((radio, find)) = due.first().copied() else {
                break;
            };
            if !self.associate(radio, find) {
                break;
            }
            self.update_room(find.root);
        }

        // When anything happens next that nobody has to do.
        for radio in &radios {
            let search = self.search(*radio);
            let find = search.find.map(|find| find.at);
            if let Some(run) = self.run_mut(*radio) {
                run.next_find = find;
            }
            self.wake_radios(find);
            self.wake_radios(search.look_again_at);
            self.wake_radios(self.radar_leaves_at(*radio));
            self.wake_radios(self.radar_lets_back_at(*radio));
            let Some(run) = self.run(*radio) else {
                continue;
            };
            let serves_from = run.on.map(|_| run.serves_from);
            let (drops_at, look_again_at) = run.assoc.as_ref().map_or((None, None), |assoc| {
                (assoc.watch.drops_at, assoc.watch.look_again_at)
            });
            let stays_until = run.stays_until;
            self.wake_radios(stays_until);
            self.wake_radios(serves_from);
            self.wake_radios(drops_at);
            self.wake_radios(look_again_at);
        }

        self.show_radios(&radios);
    }

    /// Start a radio, or move a root that is `leaving` its channel. A root goes
    /// to the channel it is set to, or to the next of its own list where radar
    /// is or has lately been; there it listens for as long as its country
    /// asks, and then serves.
    fn take_channel(&mut self, radio: (NodeId, IfId), leaving: Option<u32>) {
        let now = self.now;
        let barred = self.barred(radio);
        let serves = matches!(
            self.run(radio).and_then(|run| run.sig.as_ref()),
            Some(Signature::Root { .. })
        );
        let settings = self.radio_settings(radio).filter(|_| serves);
        let on = settings.and_then(|s| s.channel_to_serve(leaving, &barred));
        let wait = match (settings, on) {
            (Some(settings), Some(mhz)) => settings.radar_wait_s(mhz) * SECOND,
            _ => 0,
        };
        let wait = wait.max(self.unmarked_wait(radio, on));
        if let Some(run) = self.run_mut(radio) {
            run.epoch = run.epoch.wrapping_add(1);
            run.started = now;
            run.on = on;
            run.serves_from = now.saturating_add(wait);
            run.open_since = run.serves_from;
            run.full = false;
        }
    }

    /// How long a root waits on a channel because its node treats a frequency
    /// as a radar channel that the list does not mark.
    fn unmarked_wait(&self, radio: (NodeId, IfId), on: Option<u32>) -> u64 {
        let unmarked = self
            .nodes
            .get(&radio.0)
            .and_then(|node| node.options.unmarked_radar);
        let (Some(unmarked), Some(on), Some(settings)) = (unmarked, on, self.radio_settings(radio))
        else {
            return 0;
        };
        if settings.span(on).overlaps(Span::row(unmarked)) {
            Mark::Radar.wait_s() * SECOND
        } else {
            0
        }
    }

    /// The spectrum radar keeps a radio off now.
    fn barred(&self, radio: (NodeId, IfId)) -> Vec<Span> {
        self.bars(radio).map(|bar| bar.span).collect()
    }

    fn bars(&self, radio: (NodeId, IfId)) -> impl Iterator<Item = &RadarBar> {
        let now = self.now;
        self.nodes
            .get(&radio.0)
            .into_iter()
            .flat_map(|n| &n.radar_bars)
            .filter(move |bar| bar.port == radio.1 && bar.until > now)
    }

    /// When a root leaves the channel it is on because of radar: ten seconds
    /// after the later of the radar and the root got there.
    fn radar_leaves_at(&self, root: (NodeId, IfId)) -> Option<SimTime> {
        let run = self.run(root)?;
        let span = self.radio_settings(root)?.span(run.on?);
        self.faults
            .iter()
            .filter_map(|(id, fault)| match fault {
                Fault::Radar { node, control_mhz }
                    if *node == root.0 && span.overlaps(Span::row(*control_mhz)) =>
                {
                    let heard = self.fault_clock.get(id).copied().unwrap_or(run.started);
                    Some(heard.max(run.started) + RADAR_LEAVES_AFTER)
                }
                _ => None,
            })
            .min()
    }

    /// When a root that has no channel left because of radar may have one
    /// again.
    fn radar_lets_back_at(&self, root: (NodeId, IfId)) -> Option<SimTime> {
        let run = self.run(root)?;
        let stranded = run.on.is_none()
            && matches!(
                run.sig,
                Some(Signature::Root {
                    serving: Some(_),
                    ..
                })
            );
        if !stranded {
            return None;
        }
        self.bars(root).map(|bar| bar.until).min()
    }

    /// Let a root leave the channel radar is on, and let one that had nowhere
    /// to go start again once it has.
    fn heed_radar(&mut self, root: (NodeId, IfId)) {
        let now = self.now;
        if let Some(node) = self.nodes.get_mut(&root.0) {
            node.radar_bars.retain(|bar| bar.until > now);
        }
        let Some(run) = self.run(root) else {
            return;
        };
        let Some(old) = run.on else {
            let is_root = matches!(run.sig, Some(Signature::Root { .. }));
            let settings = self.radio_settings(root).filter(|_| is_root);
            let somewhere = settings.and_then(|s| s.channel_to_serve(None, &self.barred(root)));
            if somewhere.is_some() {
                self.take_channel(root, None);
            }
            return;
        };
        if self.radar_leaves_at(root).is_none_or(|at| at > now) {
            return;
        }
        let Some(span) = self.radio_settings(root).map(|s| s.span(old)) else {
            return;
        };
        if let Some(node) = self.nodes.get_mut(&root.0) {
            node.radar_bars.push(RadarBar {
                port: root.1,
                span,
                until: now.saturating_add(RADAR_BARS_FOR),
            });
        }
        self.take_channel(root, Some(old));
        let next = self.run(root).and_then(|run| run.on);
        self.with_node(root.0, |node, fx| {
            let to = next.map_or("no other channel to go to".to_string(), |mhz| {
                format!("moving to {mhz}")
            });
            node.log(
                fx,
                4,
                "RADIO",
                "RADAR",
                format!("Interface {}, radar on {old}, {to}", root.1.name()),
            );
        });
    }

    /// Both directions of the air between a station and a root, on a channel
    /// of the root's.
    fn path(
        &self,
        station: (NodeId, IfId),
        root: (NodeId, IfId),
        link: LinkId,
        channel: u32,
    ) -> Option<Path> {
        let (s, r) = (self.radio_settings(station)?, self.radio_settings(root)?);
        let loss = loss_cdb(self.links.get(&link)?.path_loss_db());
        let end = |at: NodeId, from: &RadioSettings| Reception {
            signal_cdb: from.power_cdb(channel) - loss,
            width_mhz: r.width,
            ear: self.ear(at, r.span(channel), r.width),
        };
        Some(Path {
            at_station: end(station.0, r),
            at_root: end(root.0, s),
        })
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
                    ..
                }),
            ) => {
                ssid == root_ssid
                    && key == root_key
                    && root.serving(self.now) == Some(assoc.channel)
                    && root.epoch == assoc.epoch
            }
            _ => false,
        }
    }

    /// Say why a link went that nobody touched.
    fn log_lost(&mut self, station: (NodeId, IfId), root: (NodeId, IfId)) {
        let Some((_, name)) = self.peer_side(root) else {
            return;
        };
        self.with_node(station.0, |node, fx| {
            node.log(
                fx,
                4,
                "RADIO",
                "LOST",
                format!(
                    "Interface {}, link to {name} lost: nothing got through for 10 seconds",
                    station.1.name()
                ),
            );
        });
    }

    /// A non-root loses its root and searches again from now.
    fn drop_association(&mut self, radio: (NodeId, IfId)) {
        let now = self.now;
        if let Some(run) = self.run_mut(radio) {
            run.assoc = None;
            run.started = now;
            run.next_find = None;
        }
    }

    /// How many stations a root on a channel takes; `None` for anything else.
    fn root_capacity(&self, root: (NodeId, IfId)) -> Option<usize> {
        self.run(root)?.on?;
        Some(self.radio_settings(root)?.max_stations as usize)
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
    fn update_room(&mut self, root: (NodeId, IfId)) {
        let now = self.now;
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
    /// hears with its name and key, on a channel of its list and with room, a
    /// first look `2 s × position + 3 s` after the latest of the root's
    /// opening, the search's start and the moment the two could hear each
    /// other, and one more in every round of the list. A look finds when both
    /// understand each other at that instant.
    fn search(&self, radio: (NodeId, IfId)) -> Search {
        let mut search = Search::default();
        let Some(run) = self.run(radio).filter(|run| run.assoc.is_none()) else {
            return search;
        };
        let Some(Signature::NonRoot { ssid, key, .. }) = &run.sig else {
            return search;
        };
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
            let Some(root_run) = self.run(root).filter(|run| !run.full) else {
                continue;
            };
            // A root that still listens for radar opens when its wait is
            // over, and what is looked for is there from then on.
            let (
                Some(Signature::Root {
                    ssid: root_ssid,
                    key: root_key,
                    ..
                }),
                Some(channel),
            ) = (&root_run.sig, root_run.on)
            else {
                continue;
            };
            if root_ssid != ssid || root_key != key {
                continue;
            }
            let Some(position) = run.list.iter().position(|mhz| *mhz == channel) else {
                continue;
            };
            let Some(path) = self.path(radio, root, link_id, channel) else {
                continue;
            };
            let since = run.started.max(root_run.open_since).max(link.air_since);
            let first = since.saturating_add(DWELL * (position as u64 + 1) + 3 * SECOND);
            let round = DWELL * run.list.len() as u64;
            match look(&path, self.seed, first, round, self.now) {
                Look::Finds(at) => {
                    let find = Find {
                        at,
                        position,
                        root,
                        link: link_id,
                        channel,
                    };
                    if search.find.is_none_or(|best| find < best) {
                        search.find = Some(find);
                    }
                }
                Look::NotBefore(at) => {
                    search.look_again_at = earlier(search.look_again_at, Some(at));
                }
                Look::Never => {}
            }
        }
        search
    }

    /// `false` when the root is not there after all, which nothing brings
    /// about: the caller must not ask for the same find for ever.
    fn associate(&mut self, radio: (NodeId, IfId), find: Find) -> bool {
        let (seed, now) = (self.seed, self.now);
        let (Some(root), Some(width), Some(path)) = (
            self.run(find.root),
            self.radio_settings(find.root).map(|s| s.width),
            self.path(radio, find.root, find.link, find.channel),
        ) else {
            return false;
        };
        let assoc = Assoc {
            root: find.root,
            link: find.link,
            channel: find.channel,
            width,
            epoch: root.epoch,
            since: now,
            watch: Watch::new(path, seed, now),
        };
        let Some(run) = self.run_mut(radio) else {
            return false;
        };
        run.assoc = Some(assoc);
        run.next_find = None;
        true
    }

    /// Links, ports and reads from the associations: a radio link is up while
    /// it carries one; a root's radio is up while it serves, a non-root's
    /// while it is associated.
    fn show_radios(&mut self, radios: &[(NodeId, IfId)]) {
        let now = self.now;
        let mut carrying: BTreeMap<LinkId, ((NodeId, IfId), Assoc)> = BTreeMap::new();
        for radio in radios {
            if let Some(assoc) = self.run(*radio).and_then(|r| r.assoc.as_ref()) {
                carrying.insert(assoc.link, (*radio, assoc.clone()));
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

        // What each end hears of the other, for the reads and for what is
        // sent; and the best rate any link of a root reaches in quiet air.
        let mut peers: BTreeMap<(NodeId, IfId), Vec<Peer>> = BTreeMap::new();
        let mut best: BTreeMap<(NodeId, IfId), u64> = BTreeMap::new();
        for (link, (station, assoc)) in &carrying {
            let root = assoc.root;
            let (Some(s), Some(r)) = (self.peer_side(*station), self.peer_side(root)) else {
                continue;
            };
            let Path {
                at_station,
                at_root,
            } = assoc.watch.path().clone();
            let rate = at_station
                .quiet_rate_tenths()
                .max(at_root.quiet_rate_tenths());
            let top = best.entry(root).or_default();
            *top = rate.max(*top);
            for (radio, other, here, there) in [
                (*station, r, at_station.clone(), at_root.clone()),
                (root, s, at_root, at_station),
            ] {
                peers.entry(radio).or_default().push(Peer {
                    mac: other.0,
                    name: other.1,
                    link: *link,
                    here,
                    there,
                    since: assoc.since,
                });
            }
        }

        for radio in radios {
            let Some(run) = self.run(*radio) else {
                continue;
            };
            let (state, channel, width) = match &run.sig {
                Some(Signature::Root { width, .. }) if run.on.is_some() => {
                    let state = if run.serving(now).is_some() {
                        "up"
                    } else {
                        "radar-wait"
                    };
                    (state, run.on, Some(*width))
                }
                Some(Signature::NonRoot { .. }) => match &run.assoc {
                    Some(assoc) => ("up", Some(assoc.channel), Some(assoc.width)),
                    None => ("searching", None, None),
                },
                Some(Signature::Scanning) => ("scanning", None, None),
                _ => ("down", None, None),
            };
            // Every port on one root shows the same speed, so that the two
            // ends of a link never seem to disagree about it.
            let cell = run.assoc.as_ref().map_or(*radio, |assoc| assoc.root);
            let speed = best
                .get(&cell)
                .map(|tenths| tenths.div_ceil(10) as u32)
                .filter(|mbps| *mbps > 0)
                .unwrap_or(radio.1.kind.max_mbps());
            let mut list = peers.remove(radio).unwrap_or_default();
            list.sort_by_key(|p| (p.since, p.mac));
            let carrier = state == "up";
            let Some(node) = self.nodes.get_mut(&radio.0) else {
                continue;
            };
            if let Some(run) = node.radio_run.get_mut(&radio.1) {
                if (run.state, run.channel, run.width) != (state, channel, width) {
                    self.changed.insert(radio.0);
                }
                run.state = state;
                run.channel = channel;
                run.width = width;
                run.peers = list;
                if !carrier || run.peers.len() < 2 {
                    run.heard.clear();
                }
                let has_ports = node.options.station_ports
                    && matches!(run.sig, Some(Signature::Root { .. }));
                let gone = number_stations(run, has_ports);
                // The next station to take the number has other things behind it.
                for number in gone {
                    node.macs.flush_port(radio.1.with_sub(number));
                }
            }
            let Some(port) = node.ifs.get_mut(&radio.1) else {
                continue;
            };
            if port.speed != speed {
                port.speed = speed;
                self.changed.insert(radio.0);
            }
            if port.carrier != carrier {
                port.carrier = carrier;
                port.last_change = now;
                self.mark_dirty(radio.0);
            }
        }
    }

    /// A radio's address and name, as its peer registers them.
    pub(crate) fn peer_side(&self, radio: (NodeId, IfId)) -> Option<(Mac, String)> {
        let node = self.nodes.get(&radio.0)?;
        Some((node.ifs.get(&radio.1)?.mac, node.cfg.hostname.clone()))
    }

    /// Does the air carry anything from a radio over one of its links in the
    /// second it is now?
    pub(crate) fn air_carries(&self, radio: (NodeId, IfId), link: LinkId) -> bool {
        self.run(radio)
            .and_then(|run| run.peers.iter().find(|peer| peer.link == link))
            .is_none_or(|peer| peer.there.carries(Second::at(self.seed, self.now)))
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
        if run.peers.len() < 2 && run.station_ports.is_empty() {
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

/// Number the ports of a root's stations: one that stays keeps its number, a
/// new one gets the lowest that is free. Returns the numbers that are not any
/// station's now and were before.
fn number_stations(run: &mut RadioRun, has_ports: bool) -> Vec<u32> {
    let links: Vec<LinkId> = if has_ports {
        run.peers.iter().map(|peer| peer.link).collect()
    } else {
        Vec::new()
    };
    let gone = run
        .station_ports
        .iter()
        .filter(|(link, _)| !links.contains(link))
        .map(|(_, number)| *number)
        .collect();
    run.station_ports.retain(|link, _| links.contains(link));
    for link in links {
        let taken: Vec<u32> = run.station_ports.values().copied().collect();
        let free = (1..).find(|n| !taken.contains(n)).unwrap_or(u32::MAX);
        run.station_ports.entry(link).or_insert(free);
    }
    gone
}

/// Is this a radio port of a lab radio (one that takes radio cables)?
pub(crate) fn is_radio_port(node: &Node, port: IfId) -> bool {
    port.kind == IfKind::Dot11Radio && node.cfg.radios.contains_key(&port)
}
