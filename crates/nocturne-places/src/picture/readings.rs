//! The half with what others say: the inventory, the monitor, the collected
//! lists of ports, the map.
//!
//! Nothing here can write a record. A device is read again only when an event
//! names it, so one reading of one switch costs one switch.

use std::collections::HashMap;
use std::sync::Arc;

use nocturne_app::collect;
use nocturne_app::model::collections::{DEVICE_STATE, DEVICES};
use nocturne_app::model::{Device, DeviceState, Transport};
use nocturne_app::{App, AppResult, inventory, profiles};
use nocturne_cabling::ident::{By, PortName, Ports, Sockets, is_virtual, port_key, port_number};
use nocturne_cabling::model::{Alias, GearKind};
use nocturne_drivers::model::{Interface, Kind};
use nocturne_drivers::profile::InterfaceNames;
use rusqlite::params;

use super::records::NameOf;
use super::shards::{Lists, Shards};

/// A device of the inventory, and what it last said about itself.
#[derive(Clone, Debug)]
pub struct Seen {
    pub id: String,
    pub name: String,
    pub address: String,
    pub site: String,
    pub lab: Option<String>,
    pub transport: Transport,
    /// What the inventory has as its role, as somebody typed it.
    pub role: String,
    /// Since when it is in the inventory.
    pub made: i64,
    /// There is a way to ask it for its tables: a login, or SNMP.
    pub readable: bool,
    /// The monitor polls it: a ping counts.
    pub asked: bool,
    /// How often, in milliseconds.
    pub every: i64,
    pub state: DeviceState,
    /// Its ports have the names that are abbreviated: `Gi1/0/5`.
    pub long: bool,
    pub model: Option<String>,
    pub serial: Option<String>,
    pub ports: Ports,
    /// Since when it is no longer in the inventory.
    pub gone: Option<i64>,
    /// What it was called before, there.
    pub earlier: Vec<Alias>,
    names: Arc<[NameOf]>,
}

impl Seen {
    pub fn names(&self) -> &[NameOf] {
        &self.names
    }

    fn name_it(&mut self, macs: Vec<String>) {
        let mut names = vec![NameOf::new(By::Name, &self.name, None)];
        if self.gone.is_none() && !self.address.is_empty() {
            names.push(NameOf::new(By::Address, &self.address, None));
        }
        names.extend(
            self.serial
                .iter()
                .map(|serial| NameOf::new(By::Serial, serial, None)),
        );
        names.extend(macs.iter().map(|mac| NameOf::new(By::Mac, mac, None)));
        names.extend(
            self.earlier
                .iter()
                .map(|old| NameOf::new(By::Old, &old.name, old.until)),
        );
        self.names = names.into();
    }
}

#[derive(Clone, Default)]
pub struct Readings {
    devices: Shards<Box<str>, Arc<Seen>>,
    /// Which devices a folded text may mean.
    names: Lists<Box<str>, Box<str>>,
    /// What the map works out a device to be.
    kinds: Arc<HashMap<String, GearKind>>,
}

impl Readings {
    pub fn device(&self, id: &str) -> Option<&Arc<Seen>> {
        self.devices.get(id)
    }

    /// Every device there is or was, in no order.
    pub fn devices(&self) -> impl Iterator<Item = &Arc<Seen>> {
        self.devices.iter().map(|(_, seen)| seen)
    }

    pub fn called(&self, key: &str) -> &[Box<str>] {
        self.names.of(key)
    }

    /// The kind the map gives a device, where it has one.
    pub fn kind(&self, id: &str) -> Option<GearKind> {
        self.kinds.get(id).copied()
    }

    pub(super) fn set_kinds(&mut self, kinds: impl Into<Arc<HashMap<String, GearKind>>>) {
        self.kinds = kinds.into();
    }

    pub(super) fn kinds(&self) -> Arc<HashMap<String, GearKind>> {
        self.kinds.clone()
    }

    /// Whether the map has not said yet what some device is.
    pub(super) fn lacks_kinds(&self) -> bool {
        self.devices()
            .any(|seen| seen.gone.is_none() && !self.kinds.contains_key(&seen.id))
    }

    fn put(&mut self, seen: Seen) {
        let id: Box<str> = seen.id.as_str().into();
        let seen = Arc::new(seen);
        let old = self.devices.insert(id.clone(), seen.clone());
        for key in old
            .iter()
            .flat_map(|old| old.names.iter())
            .flat_map(NameOf::keys)
        {
            self.names.take(key, &id);
        }
        for key in seen.names.iter().flat_map(NameOf::keys) {
            self.names.add(key.into(), id.clone());
        }
    }

    /// Everything, at the start and when events were lost.
    pub(super) fn all(app: &App) -> AppResult<Readings> {
        let mut readings = Readings::default();
        for last in last_seen(app)? {
            readings.put(last);
        }
        let states: HashMap<String, DeviceState> = app
            .store()
            .list::<DeviceState>(DEVICE_STATE)?
            .into_iter()
            .map(|state| (state.device_id.clone(), state))
            .collect();
        let mut ports: HashMap<String, Vec<Interface>> =
            collect::latest_all(app, Kind::Interfaces)?
                .iter()
                .map(|stored| (stored.device_id.clone(), stored.typed()))
                .collect();
        let devices = app.store().list::<Device>(DEVICES)?;
        let there: std::collections::HashSet<&str> =
            devices.iter().map(|device| device.id.as_str()).collect();
        let gone: Vec<String> = readings
            .devices()
            .filter(|seen| seen.gone.is_none() && !there.contains(seen.id.as_str()))
            .map(|seen| seen.id.clone())
            .collect();
        let mut changed = Vec::new();
        for device in &devices {
            let state = states.get(&device.id).cloned().unwrap_or_default();
            let ports = ports.remove(&device.id);
            changed.extend(readings.take_in(app, device, state, ports));
        }
        for id in gone {
            changed.extend(readings.lose(app, &id));
        }
        keep(app, &changed)?;
        Ok(readings)
    }

    /// These devices again: what the inventory, the monitor and the last
    /// collection say about them now.
    pub(super) fn again<'a>(
        &mut self,
        app: &App,
        ids: impl IntoIterator<Item = &'a str>,
    ) -> AppResult<()> {
        let mut changed = Vec::new();
        for id in ids {
            match app.store().get::<Device>(DEVICES, id)? {
                Some(device) => {
                    let state = inventory::state_of(app, id)?;
                    let ports = collect::latest(app, id, Kind::Interfaces)?
                        .map(|stored| stored.typed::<Interface>());
                    changed.extend(self.take_in(app, &device, state, ports));
                }
                None => changed.extend(self.lose(app, id)),
            }
        }
        keep(app, &changed)
    }

    /// Answers with the device where its last name, model or serial is a new
    /// one, to be kept.
    fn take_in(
        &mut self,
        app: &App,
        device: &Device,
        state: DeviceState,
        interfaces: Option<Vec<Interface>>,
    ) -> Option<Arc<Seen>> {
        let before = self.devices.get(device.id.as_str()).cloned();
        let facts = state.facts.as_ref();
        let said = |text: Option<&String>, before: Option<&String>| {
            text.filter(|text| !text.trim().is_empty())
                .or(before)
                .cloned()
        };
        let model = said(
            facts.map(|facts| &facts.model),
            before.as_ref().and_then(|before| before.model.as_ref()),
        );
        let serial = said(
            facts.map(|facts| &facts.serial),
            before.as_ref().and_then(|before| before.serial.as_ref()),
        );
        let mut earlier = before
            .as_ref()
            .map(|before| before.earlier.clone())
            .unwrap_or_default();
        if let Some(before) = before.as_ref().filter(|before| before.name != device.name) {
            // It goes on being found by it. The inventory says when it was
            // changed, not what; the name is one of the things it may be.
            earlier.retain(|old| old.name != device.name && old.name != before.name);
            earlier.push(Alias {
                name: before.name.clone(),
                until: Some(device.updated_at),
            });
        }
        let long = profiles::platform(app, &device.profile)
            .map(|platform| platform.profile.interface_names == InterfaceNames::Cisco)
            .unwrap_or(false);
        let macs = interfaces
            .iter()
            .flatten()
            // A tunnel has an address of zeros, and so has everybody's.
            .filter(|interface| {
                interface
                    .mac
                    .contains(|ch: char| ch.is_ascii_hexdigit() && ch != '0')
            })
            .map(|interface| interface.mac.clone())
            .collect::<std::collections::BTreeSet<_>>();
        let mut seen = Seen {
            id: device.id.clone(),
            name: device.name.clone(),
            address: device.address.clone(),
            site: device.site.clone(),
            lab: device.lab.as_ref().map(|lab| lab.lab_id.clone()),
            transport: device.transport,
            role: device.role.trim().to_owned(),
            made: device.created_at,
            readable: device.transport != Transport::None || device.monitor.snmp,
            asked: device.monitor.enabled
                && (device.monitor.icmp || device.monitor.snmp)
                && (device.transport == Transport::Sim || !device.address.trim().is_empty()),
            every: i64::from(device.monitor.interval_s) * 1_000,
            state,
            long,
            model,
            serial,
            ports: ports_of(interfaces, long),
            gone: None,
            earlier,
            names: Arc::default(),
        };
        seen.name_it(macs.into_iter().collect());
        let new = before.as_ref().is_none_or(|before| {
            before.gone.is_some()
                || before.name != seen.name
                || before.lab != seen.lab
                || before.model != seen.model
                || before.serial != seen.serial
        });
        self.put(seen);
        new.then(|| self.devices.get(device.id.as_str()).cloned())
            .flatten()
    }

    /// It is no longer in the inventory.
    fn lose(&mut self, _app: &App, id: &str) -> Option<Arc<Seen>> {
        let before = self.devices.get(id).filter(|seen| seen.gone.is_none())?;
        let mut seen = Seen::clone(before);
        seen.gone = Some(nocturne_app::util::now_ms());
        seen.asked = false;
        seen.readable = false;
        seen.name_it(Vec::new());
        self.put(seen);
        self.devices.get(id).cloned()
    }
}

/// A list of interfaces as the ports of a thing.
fn ports_of(interfaces: Option<Vec<Interface>>, long: bool) -> Ports {
    let Some(interfaces) = interfaces else {
        return Ports::NotKnown { long };
    };
    let mut ports: Vec<PortName> = Vec::with_capacity(interfaces.len());
    for interface in interfaces {
        let name = interface.name.trim();
        if name.is_empty() {
            continue;
        }
        let key = port_key(name, long);
        ports.push(PortName {
            number: port_number(&key),
            is_virtual: is_virtual(name) || made_up(&interface.kind),
            shown: name.to_owned(),
            printed: None,
            key,
        });
    }
    Ports::Listed(ports.into())
}

/// What a device calls the type of an interface that is no socket. Only words
/// that leave no doubt; for the others its name decides.
fn made_up(kind: &str) -> bool {
    let kind = kind.trim().to_ascii_lowercase();
    [
        "vlan",
        "bridge",
        "loopback",
        "bond",
        "tunnel",
        "virtual",
        "ethersvi",
        "etherchannel",
    ]
    .iter()
    .any(|word| kind.contains(word))
}

/// The ports somebody wrote a thing has: `8p+2c` is 1 to 10.
pub fn written_ports(text: &str) -> Option<Ports> {
    let sockets = Sockets::parse(text)?;
    let ports: Vec<PortName> = (1..=sockets.total())
        .map(|n| PortName {
            key: n.to_string(),
            shown: n.to_string(),
            number: Some(n),
            printed: None,
            is_virtual: false,
        })
        .collect();
    Some(Ports::Listed(ports.into()))
}

/// The devices as they were last known.
fn last_seen(app: &App) -> AppResult<Vec<Seen>> {
    app.store().with(|conn| {
        let mut statement = conn.prepare(
            "SELECT device_id, name, model, serial, gone_at, body, lab_id FROM places_seen_device",
        )?;
        let rows = statement.query_map([], |row| {
            let id: String = row.get(0)?;
            let body: String = row.get(5)?;
            let mut seen = Seen {
                name: row.get(1)?,
                model: row.get(2)?,
                serial: row.get(3)?,
                gone: row.get(4)?,
                // A list that cannot be read is no list of names; the names
                // are for finding a thing, and nothing rests on them.
                earlier: serde_json::from_str(&body).unwrap_or_default(),
                state: DeviceState {
                    device_id: id.clone(),
                    ..DeviceState::default()
                },
                id,
                address: String::new(),
                site: String::new(),
                lab: row.get(6)?,
                transport: Transport::None,
                role: String::new(),
                made: 0,
                readable: false,
                asked: false,
                every: 0,
                long: false,
                ports: Ports::NotKnown { long: false },
                names: Arc::default(),
            };
            seen.name_it(Vec::new());
            Ok(seen)
        })?;
        rows.collect()
    })
}

fn keep(app: &App, changed: &[Arc<Seen>]) -> AppResult<()> {
    if changed.is_empty() {
        return Ok(());
    }
    let at = nocturne_app::util::now_ms();
    app.store().transaction(|tx| {
        let mut statement = tx.prepare(
            "INSERT INTO places_seen_device
                 (device_id, name, model, serial, lab_id, at, gone_at, body)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
             ON CONFLICT (device_id) DO UPDATE SET name = excluded.name, model = excluded.model,
                 serial = excluded.serial, lab_id = excluded.lab_id, at = excluded.at,
                 gone_at = excluded.gone_at, body = excluded.body",
        )?;
        for seen in changed {
            statement.execute(params![
                seen.id,
                seen.name,
                seen.model,
                seen.serial,
                seen.lab,
                at,
                seen.gone,
                serde_json::to_string(&seen.earlier).unwrap_or_else(|_| "[]".into()),
            ])?;
        }
        Ok(())
    })
}
