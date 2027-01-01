//! What the feature holds while it runs, and how it keeps up with the rest
//! of Nocturne.
//!
//! One lock holds everything. The background task and every method go
//! through [`RadioState::current`]: whatever was announced since the last
//! look is taken in first, and only then is anything answered or changed. A
//! method that is called after a read was stored has therefore seen that
//! read, and no two of them ever work on two states of one link.
//!
//! An announcement is a reason to look again ([`Due`]) and is crossed off
//! when the look has succeeded. So a call that is dropped half way, an
//! answer that does not come and an announcement that was missed all end the
//! same way: the next look makes up for them.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::time::Duration;

use nocturne_app::collect::supported_kinds;
use nocturne_app::model::DeviceState;
use nocturne_app::util::now_ms;
use nocturne_app::{App, AppError, AppResult, Event, profiles};
use nocturne_drivers::model::Kind;
use serde_json::json;
use tokio::sync::broadcast::Receiver;
use tokio::sync::broadcast::error::{RecvError, TryRecvError};
use tokio::sync::{Mutex, MutexGuard};

use crate::air::{self, Air, Device, Failure, Found, Generations, Index, Spot};
use crate::calls::{self, Gap};
use crate::history::{self, Reason, Sighting, Step};
use crate::links::{self, LinkRecord, MASTER, Removed, SLAVE};
use crate::model::{RadioLink, Source};
use crate::pairing::{self, Judgement, Rules, Stand, Standing, Taken};
use crate::settings::{SECTION, Settings};

/// The background task waits this long after an announcement, so that one
/// round of reads is one look and not a hundred.
const SETTLE: Duration = Duration::from_millis(200);

/// The bus keeps 1024 announcements for a reader that is behind, and a busy
/// terminal sends that many in seconds. Taken in at least this often, none
/// of them is missed.
const TAKEN_IN_AT: usize = 256;

#[derive(Default)]
pub struct RadioState {
    hub: Mutex<Hub>,
}

impl RadioState {
    /// Everything, as of now. Held for as long as the answer is worked on.
    pub async fn current(&self, app: &App) -> AppResult<MutexGuard<'_, Hub>> {
        let mut hub = self.hub.lock().await;
        hub.catch_up(app).await?;
        Ok(hub)
    }
}

/// Keep up without being asked.
pub fn start(app: &App) {
    let listening = app.clone();
    app.spawn("radio links", async move {
        let app = listening;
        let state = app.state::<RadioState>();
        let mut bell = app.subscribe();
        loop {
            if let Err(err) = state.current(&app).await {
                tracing::warn!(%err, "the radio links are not up to date");
            }
            if !rung(&mut bell).await {
                return;
            }
            tokio::time::sleep(SETTLE).await;
        }
    });
}

/// Wait until something was announced that this feature goes by, or enough
/// else. `false`: nothing will be any more.
async fn rung(bell: &mut Receiver<Event>) -> bool {
    for _ in 0..TAKEN_IN_AT {
        match bell.recv().await {
            Ok(event) if concerns(&event.topic) => return true,
            Ok(_) => {}
            Err(RecvError::Lagged(_)) => return true,
            Err(RecvError::Closed) => return false,
        }
    }
    true
}

fn concerns(topic: &str) -> bool {
    matches!(
        topic,
        "collect.updated"
            | "devices.changed"
            | "devices.state"
            | "profiles.changed"
            | "settings.changed"
    )
}

// ------------------------------------------------------------ announcements

/// What has been announced and not been looked at yet.
#[derive(Debug, Default)]
struct Due {
    inventory: bool,
    settings: bool,
    types: bool,
    /// Every device's reads: nothing has been looked at yet, or something
    /// was announced that never arrived here.
    all_reads: bool,
    reads: BTreeSet<String>,
    interfaces: BTreeSet<String>,
}

impl Due {
    fn everything() -> Due {
        Due {
            inventory: true,
            settings: true,
            types: true,
            all_reads: true,
            ..Due::default()
        }
    }

    fn note(&mut self, event: &Event) {
        let said = |key: &str| event.payload[key].as_str();
        match event.topic.as_str() {
            "devices.changed" => self.inventory = true,
            "profiles.changed" => self.types = true,
            "settings.changed" if said("section") == Some(SECTION) => self.settings = true,
            "collect.updated" => {
                let kinds = event.payload["kinds"].as_array();
                let (Some(id), Some(kinds)) = (said("device_id"), kinds) else {
                    return;
                };
                let carries = |kind: Kind| kinds.iter().any(|name| *name == *kind.as_str());
                if carries(Kind::Radio) || carries(Kind::RadioPeers) {
                    self.reads.insert(id.to_string());
                }
                if carries(Kind::Interfaces) {
                    self.interfaces.insert(id.to_string());
                }
            }
            _ => {}
        }
    }
}

// ---------------------------------------------------------------------- hub

/// A link as it is answered, with what the reads say of it.
#[derive(Clone, Debug, PartialEq)]
pub struct Shown {
    pub link: RadioLink,
    pub judged: Judgement,
}

#[derive(Default)]
pub struct Hub {
    /// `None` until the first look.
    events: Option<Receiver<Event>>,
    due: Due,
    /// Something was taken in that no [`pass`](Self::pass) has looked at.
    stale: bool,
    /// The inventory has been read at least once.
    knows_devices: bool,
    knows_links: bool,

    pub air: Air,
    pub settings: Settings,
    links: BTreeMap<String, LinkRecord>,
    /// The links as the database has them.
    stored: HashMap<String, LinkRecord>,
    /// Stored links this build cannot read.
    unreadable: usize,
    removed: Vec<Removed>,
    /// Pairs a person took apart that this build cannot read.
    unreadable_removed: usize,
    shown: BTreeMap<String, Shown>,
    /// Every radio that is no end of a link, and every sector.
    pub stands: Vec<Stand>,
    /// Moves nobody has explained yet.
    steps: Vec<Step>,
    /// What the latest look could not find out.
    missed: Vec<String>,
}

impl Hub {
    // ------------------------------------------------------------- keeping up

    async fn catch_up(&mut self, app: &App) -> AppResult<()> {
        self.hear(app);
        self.look(app).await?;
        if self.stale {
            self.pass(app)?;
            self.stale = false;
        }
        self.explain(app).await
    }

    /// Take in what was announced.
    fn hear(&mut self, app: &App) {
        let Some(events) = &mut self.events else {
            // Listening starts before the first look: what changes during it
            // is then announced to somebody.
            self.events = Some(app.subscribe());
            self.due = Due::everything();
            return;
        };
        loop {
            match events.try_recv() {
                // The whole state is in the announcement, and there is one
                // at every check of every device.
                Ok(event) if event.topic == "devices.state" => {
                    let Ok(state) = serde_json::from_value::<DeviceState>(event.payload) else {
                        continue;
                    };
                    if let Some(device) = self.air.devices.get_mut(&state.device_id)
                        && device.take(&state)
                    {
                        self.stale = true;
                    }
                }
                Ok(event) => self.due.note(&event),
                Err(TryRecvError::Lagged(_)) => self.due = Due::everything(),
                Err(TryRecvError::Empty | TryRecvError::Closed) => return,
            }
        }
    }

    /// Look at what is due.
    async fn look(&mut self, app: &App) -> AppResult<()> {
        self.missed.clear();
        if !self.knows_links {
            let (links, unreadable) = links::load(app)?;
            (self.removed, self.unreadable_removed) = links::load_removed(app)?;
            self.unreadable = unreadable;
            for link in links {
                self.stored.insert(link.id.clone(), link.clone());
                self.links.insert(link.id.clone(), link);
            }
            self.knows_links = true;
            self.stale = true;
        }
        if self.due.settings {
            self.settings = Settings::load(app);
            self.due.settings = false;
            self.stale = true;
        }
        if self.due.types {
            self.air.radio_types = radio_types(app);
            self.due.types = false;
            self.stale = true;
        }
        if self.due.inventory || self.due.all_reads {
            self.look_at_the_inventory(app).await?;
        }
        self.look_at_the_reads(app).await;
        self.look_at_the_interfaces(app).await;
        Ok(())
    }

    async fn look_at_the_reads(&mut self, app: &App) {
        let mut missed: Option<Gap> = None;
        for id in self.due.reads.clone() {
            match last_said(app, &id).await {
                Ok(held) => {
                    self.air.absorb(&id, held);
                    self.stale = true;
                }
                // It was deleted since, which is announced as well.
                Err(gap) if gap.is_not_found() => {}
                // What is wrong with one device's reads must not hide those
                // of all the others. It stays due.
                Err(gap) => {
                    let hopeless = gap.is_lasting();
                    missed.get_or_insert(gap);
                    if hopeless {
                        break;
                    }
                    continue;
                }
            }
            self.due.reads.remove(&id);
        }
        if let Some(gap) = missed {
            self.missed.push(format!(
                "some radios are shown as they were read before, or are missing: {}",
                gap.sentence()
            ));
        }
    }

    async fn look_at_the_inventory(&mut self, app: &App) -> AppResult<()> {
        let rows = match calls::devices(app).await {
            Ok(rows) => rows,
            // Without the inventory every device would look gone.
            Err(gap) if !self.knows_devices => return Err(gap.into()),
            Err(gap) => {
                self.missed.push(format!(
                    "the devices are shown as they were before: {}",
                    gap.sentence()
                ));
                return Ok(());
            }
        };
        let new = self
            .air
            .set_devices(rows.into_iter().map(Device::of).collect());
        self.due.reads.extend(new.iter().cloned());
        self.due.interfaces.extend(new);
        if self.due.all_reads {
            self.due.reads.extend(self.air.devices.keys().cloned());
            self.due.interfaces.extend(self.air.devices.keys().cloned());
        }
        self.due.inventory = false;
        self.due.all_reads = false;
        self.knows_devices = true;
        self.stale = true;
        Ok(())
    }

    /// The interface tables, once a radio cannot be found without them.
    async fn look_at_the_interfaces(&mut self, app: &App) {
        if !self.air.knows_interfaces() {
            if !self.stale || !self.air.needs_interfaces() {
                self.due.interfaces.clear();
                return;
            }
            self.start_interfaces();
        }
        let mut missed: Option<Gap> = None;
        for id in self.due.interfaces.clone() {
            match calls::collected(app, &id, Kind::Interfaces, false).await {
                Ok(table) => {
                    if let Some(table) = table {
                        self.air.set_interfaces(&id, &table.rows);
                        self.stale = true;
                    }
                }
                Err(gap) if gap.is_not_found() => {}
                Err(gap) => {
                    let hopeless = gap.is_lasting();
                    missed.get_or_insert(gap);
                    if hopeless {
                        break;
                    }
                    continue;
                }
            }
            self.due.interfaces.remove(&id);
        }
        if let Some(gap) = missed {
            self.missed.push(format!(
                "whose some addresses are may not be known: {}",
                gap.sentence()
            ));
        }
    }

    fn start_interfaces(&mut self) {
        self.air.start_interfaces();
        self.due.interfaces = self.air.devices.keys().cloned().collect();
    }

    /// A person names a radio by its address, which may be on a device whose
    /// radios cannot be read: its interface table knows it then.
    pub async fn look_everywhere(&mut self, app: &App) {
        if !self.air.knows_interfaces() {
            self.start_interfaces();
            self.look_at_the_interfaces(app).await;
        }
    }

    // ------------------------------------------------------------------ a pass

    /// Look at every link and every radio with what is known now: make the
    /// pairs, check the links, and store and announce what is different.
    fn pass(&mut self, app: &App) -> AppResult<()> {
        let now = now_ms();
        self.forget_what_is_gone(app)?;
        let Hub {
            air,
            settings,
            links,
            stored,
            removed,
            shown,
            stands,
            steps,
            ..
        } = self;
        let air: &Air = air;
        let index = air.index();
        let mut taken = Taken::by(air, links.values());
        if settings.enabled {
            for link in links.values_mut() {
                if settle(air, &index, &taken, link) {
                    taken.add(air, link);
                }
            }
        }
        *stands = loop {
            let rules = Rules {
                taken: &taken,
                removed,
                reads: settings.pair_after_reads,
            };
            let found = pairing::standings(air, &index, &rules);
            if !settings.enabled {
                break found;
            }
            // Every pair takes two radios out of the reckoning, so the rest
            // is worked out again until there is none left to make.
            let mut made = false;
            for stand in &found {
                if let Standing::Pair(pair) = &stand.standing
                    && !pair
                        .ends
                        .iter()
                        .any(|end| taken.end(&pair.world, end).is_some())
                {
                    let link = LinkRecord::paired(pair, now);
                    taken.add(air, &link);
                    links.insert(link.id.clone(), link);
                    made = true;
                }
            }
            if !made {
                break found;
            }
        };
        for link in links.values_mut() {
            let judged = pairing::judge(air, &index, link, settings.pair_after_reads);
            if settings.enabled {
                learn(link, &judged, now);
                if let Some(seen) = history::seen(air, link, judged.connected) {
                    steps.extend(sight(app, link, seen)?);
                }
            }
            let before = stored.get(&link.id);
            if before.is_some_and(|before| !link.is_still(before)) {
                link.updated_at = now;
            }
            let view = link.view(air, &judged);
            link.state = view.state;
            link.held_by.clone_from(&view.held_by);
            if before.is_none_or(|before| !link.is_stored_as(before)) {
                links::put(app, link)?;
            }
            announce(app, air, before, shown.get(&link.id), link, &view);
            stored.insert(link.id.clone(), link.clone());
            shown.insert(link.id.clone(), Shown { link: view, judged });
        }
        Ok(())
    }

    /// Whatever was kept about devices that have left the inventory and
    /// cannot mean anything any more.
    fn forget_what_is_gone(&mut self, app: &App) -> AppResult<()> {
        let air = &self.air;
        let gone: Vec<String> = self
            .removed
            .iter()
            .filter(|removed| air.device(&removed.master.device_id).is_none())
            .map(|removed| removed.id.clone())
            .collect();
        for id in gone {
            links::delete_removed(app, &id)?;
            self.removed.retain(|removed| removed.id != id);
        }
        // A real link whose devices are gone is held and says so. One of a
        // lab goes with it: the world it was in is not there any more.
        let gone: Vec<String> = self
            .links
            .values()
            .filter(|link| link.lab_id.is_some())
            .filter(|link| link.ends.iter().all(|end| end.device(air).is_none()))
            .map(|link| link.id.clone())
            .collect();
        for id in gone {
            let title = self.links.get(&id).map(|link| link.title(&self.air));
            self.drop_link(app, &id)?;
            app.audit(
                "radio.link.delete",
                None,
                format!(
                    "Deleted radio link `{}` with the lab devices it was between",
                    title.unwrap_or_default()
                ),
                json!({"link_id": id}),
            );
        }
        Ok(())
    }

    /// Find out who made the moves that were seen.
    async fn explain(&mut self, app: &App) -> AppResult<()> {
        let mut silent: Option<Gap> = None;
        while let Some(step) = self.steps.first().cloned() {
            let link = self.links.get(&step.link_id).cloned();
            if let (Some(link), Some(from)) = (link, &step.from) {
                let reason = history::explain(app, &link, from, &step.to, &mut silent).await;
                let row = history::record(app, &step, reason)?;
                app.publish(
                    "radio.moved",
                    &json!({
                        "link_id": step.link_id,
                        "at": row.at,
                        "from": row.from,
                        "to": row.to,
                        "from_mhz": row.from_mhz,
                        "to_mhz": row.to_mhz,
                        "by": row.by,
                        "change_id": row.change_id,
                    }),
                );
                if let Some(link) = self.links.get_mut(&step.link_id) {
                    link.last_move = Some(row);
                    links::put(app, link)?;
                    self.stored.insert(link.id.clone(), link.clone());
                }
            }
            self.steps.remove(0);
        }
        Ok(())
    }

    // ----------------------------------------------------- what is asked of it

    /// Every link, with how it is answered.
    pub fn links(&self) -> impl Iterator<Item = (&LinkRecord, &Shown)> {
        self.links
            .values()
            .filter_map(|link| Some((link, self.shown.get(&link.id)?)))
    }

    pub fn link(&self, id: &str) -> AppResult<(&LinkRecord, &Shown)> {
        self.links
            .get(id)
            .zip(self.shown.get(id))
            .ok_or_else(|| AppError::not_found(format!("radio link `{id}`")))
    }

    pub fn taken(&self) -> Taken {
        Taken::by(&self.air, self.links.values())
    }

    /// What could not be found out, and what is therefore not up to date.
    pub fn gaps(&self) -> Vec<String> {
        let mut gaps = self.missed.clone();
        match self.unreadable {
            0 => {}
            1 => gaps.push(
                "one stored link cannot be read by this version of Nocturne and is not shown"
                    .to_string(),
            ),
            several => gaps.push(format!(
                "{several} stored links cannot be read by this version of Nocturne and are not shown"
            )),
        }
        match self.unreadable_removed {
            0 => {}
            1 => gaps.push(
                "one pair a person took apart cannot be read by this version of Nocturne and may \
                 be made again"
                    .to_string(),
            ),
            several => gaps.push(format!(
                "{several} pairs a person took apart cannot be read by this version of Nocturne \
                 and may be made again"
            )),
        }
        if !self.settings.enabled {
            gaps.push(
                "radio links are switched off in the settings: none is made or followed by itself"
                    .to_string(),
            );
        }
        gaps
    }

    /// A read of a device's radios did not work. Nothing else keeps that: a
    /// read that failed is stored nowhere.
    pub fn failed(&mut self, device_id: &str, failure: Failure) {
        self.air.failed(device_id, failure);
        self.stale = true;
    }

    /// Bring the links up to date with what this feature itself has added.
    pub fn look_again(&mut self, app: &App) -> AppResult<()> {
        self.pass(app)?;
        self.stale = false;
        Ok(())
    }

    /// Take over a link a person made or edited, and look at it at once.
    pub fn save(&mut self, app: &App, link: LinkRecord) -> AppResult<RadioLink> {
        let id = link.id.clone();
        // Named by a person, a pair is not one that a person took apart.
        if let Some(pair) = Removed::of(&link, 0) {
            let back: Vec<String> = self
                .removed
                .iter()
                .filter(|removed| removed.is(&pair.master, pair.master_mac, pair.slave))
                .map(|removed| removed.id.clone())
                .collect();
            for id in back {
                links::delete_removed(app, &id)?;
                self.removed.retain(|removed| removed.id != id);
            }
        }
        let before = self.links.insert(id.clone(), link);
        if let Err(err) = self.pass(app) {
            self.take_back(app, &id, before);
            return Err(err);
        }
        Ok(self.link(&id)?.1.link.clone())
    }

    /// What could not be saved has not happened, whatever of it was written
    /// down before that was found out.
    fn take_back(&mut self, app: &App, id: &str, before: Option<LinkRecord>) {
        self.stale = true;
        if let Some(before) = before {
            self.links.insert(id.to_string(), before);
            return;
        }
        if let Err(err) = self.drop_link(app, id) {
            tracing::error!(%err, id, "a part of a radio link that was not saved was left behind");
        }
        if !self.stored.contains_key(id) {
            self.links.remove(id);
        }
    }

    /// Take a link apart. The pair is remembered, so that it does not come
    /// back at the next read.
    pub fn remove(&mut self, app: &App, id: &str) -> AppResult<()> {
        if let Some(removed) = Removed::of(self.link(id)?.0, now_ms()) {
            links::put_removed(app, &removed)?;
            self.removed.retain(|it| it.id != removed.id);
            self.removed.push(removed);
        }
        self.drop_link(app, id)?;
        // Its two radios are nobody's now. That is worked out at the next
        // look, which cannot fail the deletion that has happened.
        self.stale = true;
        Ok(())
    }

    fn drop_link(&mut self, app: &App, id: &str) -> AppResult<()> {
        links::delete(app, id)?;
        self.links.remove(id);
        self.shown.remove(id);
        self.steps.retain(|step| step.link_id != id);
        // Nobody has heard of one that was never stored.
        if self.stored.remove(id).is_some() {
            app.publish(
                "radio.link.changed",
                &json!({"id": id, "change": "deleted"}),
            );
        }
        if let Err(err) = history::forget(app, id) {
            // The link is gone either way, and nothing reads these any more.
            tracing::error!(%err, id, "the history of a deleted radio link was left behind");
        }
        Ok(())
    }
}

/// The device types that read radios. One that reads only the peers would
/// say who is registered and never on what.
fn radio_types(app: &App) -> BTreeSet<String> {
    profiles::registry(app)
        .platforms()
        .filter(|platform| supported_kinds(platform).contains(&Kind::Radio))
        .map(|platform| platform.profile.id.clone())
        .collect()
}

/// What a device's radios last said, and the time before.
async fn last_said(app: &App, device_id: &str) -> Result<Generations, Gap> {
    let radios = calls::collected(app, device_id, Kind::Radio, false).await?;
    if radios.is_none() {
        // Peers without the radio they are on belong to nothing, and most
        // devices of most networks have neither.
        return Ok(Generations::default());
    }
    Ok(Generations {
        radios,
        radios_before: calls::collected(app, device_id, Kind::Radio, true).await?,
        peers: calls::collected(app, device_id, Kind::RadioPeers, false).await?,
        peers_before: calls::collected(app, device_id, Kind::RadioPeers, true).await?,
    })
}

// ------------------------------------------------------------------- a link

/// Fill in what the reads say about where a link's radios are and what they
/// are called, without making it another link. Answers whether one of them
/// has another place now.
fn settle(air: &Air, index: &Index, taken: &Taken, link: &mut LinkRecord) -> bool {
    let mut moved = false;
    for end in [MASTER, SLAVE] {
        if let Some(interface) = as_written(air, taken, link, end) {
            link.ends[end].interface = Some(interface);
            moved = true;
        }
        if let Some((device_id, interface)) = found_at(air, index, taken, link, end) {
            link.ends[end].device_id = Some(device_id);
            link.ends[end].interface = interface;
            moved = true;
        }
        let record = &mut link.ends[end];
        if record.mac.is_none() {
            record.mac = record.spot().and_then(|spot| air.mac_of(&spot));
        }
        if let Some(device) = record.device(air) {
            record.device_name = Some(device.name.clone());
        }
    }
    for end in [MASTER, SLAVE] {
        // The name a person gave a bare address is theirs, for as long as it
        // is one.
        let theirs = link.ends[end].named && link.ends[end].device_id.is_none();
        if !theirs && let Some(name) = pairing::reported(air, link, end) {
            link.ends[end].seen_as = Some(name);
            link.ends[end].named = false;
        }
    }
    moved
}

/// How the device itself writes the interface of an end, where the link has
/// it in another spelling: a person named it before its radios had been
/// read. Named afterwards, it would have been looked up like this.
fn as_written(air: &Air, taken: &Taken, link: &LinkRecord, end: usize) -> Option<String> {
    let named = link.ends[end].spot()?;
    let table = air.reads(&named.device_id)?.radios.as_ref()?;
    let radios = table.rows.iter().map(|radio| radio.interface.as_str());
    let is = Spot::new(&named.device_id, air::named(radios, &named.interface)?);
    let elsewhere = taken.spot(&is).is_some_and(|owner| owner.id != link.id);
    (is != named && !elsewhere).then_some(is.interface)
}

/// Where an end's radio has turned up, when the link does not know its place
/// or has lost it.
///
/// A link that was made by itself follows its radios by itself: a device
/// that was deleted and added again, an interface that was renamed. What a
/// person named is only ever completed.
fn found_at(
    air: &Air,
    index: &Index,
    taken: &Taken,
    link: &LinkRecord,
    end: usize,
) -> Option<(String, Option<String>)> {
    let record = &link.ends[end];
    let Found::At {
        device_id,
        interface,
    } = pairing::place(air, index, &link.world(), record.mac?)
    else {
        return None;
    };
    let lost = match &record.device_id {
        None => true,
        Some(id) if air.device(id).is_none() => link.source == Source::Auto,
        Some(id) if *id != device_id => false,
        Some(id) => match (&record.interface, &interface) {
            (_, None) => false,
            (None, Some(_)) => true,
            (Some(was), Some(is)) => {
                let radios = air.reads(id).and_then(|reads| reads.radios.as_ref());
                let renamed = radios.is_some_and(|table| {
                    table.unreadable == 0 && table.rows.iter().all(|radio| radio.interface != *was)
                });
                link.source == Source::Auto && was != is && renamed
            }
        },
    };
    let elsewhere = interface
        .as_deref()
        .and_then(|interface| taken.spot(&Spot::new(&device_id, interface)))
        .is_some_and(|owner| owner.id != link.id);
    let same_device = link.ends[1 - end].device_id.as_deref() == Some(device_id.as_str());
    (lost && !elsewhere && !same_device).then_some((device_id, interface))
}

/// Keep what a look at the reads has shown about a link.
fn learn(link: &mut LinkRecord, judged: &Judgement, now: i64) {
    if let Some((_, at)) = judged.many {
        link.seen_many_at = link.seen_many_at.max(Some(at));
    }
    // While something contradicts it, what was known when nothing did stays.
    if !judged.against.is_empty() {
        return;
    }
    if judged.mutual && link.confirmed_at.is_none() {
        link.confirmed_at = Some(now);
    }
    if !judged.evidence.is_empty() {
        link.evidence.clone_from(&judged.evidence);
    }
}

/// Take in where a link was seen. Answers a move, for somebody to explain.
fn sight(app: &App, link: &mut LinkRecord, seen: Sighting) -> AppResult<Option<Step>> {
    let before = link.on.as_ref();
    // The same read, looked at twice.
    if before.is_some_and(|before| seen.last == before.last) {
        return Ok(None);
    }
    if let Some(before) = before
        && !history::is_step(Some(before), &seen)
    {
        link.on = Some(history::again(before, seen));
        return Ok(None);
    }
    let at = match (before, &link.last_move) {
        // A person has put the link between two other radios. Where those
        // were before that is not in its past.
        (None, Some(_)) => seen.since.max(link.paired_at),
        _ => seen.since,
    };
    let step = Step {
        link_id: link.id.clone(),
        number: link.moves,
        at,
        from: before.cloned(),
        to: seen.clone(),
    };
    let reason = match before {
        Some(_) => Reason::not_yet(),
        None => Reason::first(),
    };
    // Written down before the link remembers it: whatever goes wrong in
    // between, the move is found again, and is the same row.
    link.last_move = Some(history::record(app, &step, reason)?);
    link.moves += 1;
    link.on = Some(seen);
    Ok(step.from.is_some().then_some(step))
}

/// Tell what is different about a link: `before` is what was last stored,
/// `shown` what was last answered (nothing yet after a start).
fn announce(
    app: &App,
    air: &Air,
    before: Option<&LinkRecord>,
    shown: Option<&Shown>,
    link: &LinkRecord,
    view: &RadioLink,
) {
    let id = &link.id;
    let same = |last: &Shown| {
        // The state has an announcement of its own, and the moment a sector
        // was last seen as one moves with every read.
        let last = RadioLink {
            state: view.state,
            held_by: view.held_by.clone(),
            updated_at: view.updated_at,
            ..last.link.clone()
        };
        let mut is = view.clone();
        if last.pairing.seen_many_at.is_some() {
            is.pairing.seen_many_at = is.pairing.seen_many_at.and(last.pairing.seen_many_at);
        }
        last == is
    };
    let change = match (before, shown) {
        (None, _) => Some("created"),
        (Some(_), Some(last)) if !same(last) => Some("updated"),
        _ => None,
    };
    if let Some(change) = change {
        app.publish("radio.link.changed", &json!({"id": id, "change": change}));
    }
    if change == Some("created") && link.source == Source::Auto {
        app.audit(
            "radio.link.pair",
            link.ends[MASTER].device_id.as_deref(),
            format!("Paired radio link `{}`", link.title(air)),
            json!({"link_id": id, "evidence": view.pairing.evidence}),
        );
    }
    let was = before.map(|before| (before.state, before.held_by.as_slice()));
    let is = (link.state, link.held_by.as_slice());
    if was.unwrap_or_default() != is {
        app.publish(
            "radio.state",
            &json!({"link_id": id, "state": link.state, "held_by": link.held_by}),
        );
    }
}
