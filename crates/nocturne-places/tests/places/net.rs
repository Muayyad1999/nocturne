//! A network for the questions where something is: switches with tables, and
//! whoever answers `locate.host` from them.
//!
//! The map itself is another feature, which this one may not link. What stands
//! here in its place reads the same collected tables and answers in the form
//! of `nocturne-topology/src/locate.rs`; the two are tried together in the
//! running application.

use std::collections::BTreeMap;

use nocturne_app::collect::{self, Stored};
use nocturne_app::inventory;
use nocturne_app::{App, AppBuilder, AppError, AppResult};
use nocturne_cabling::ident;
use nocturne_drivers::ifname;
use nocturne_drivers::model::{ArpEntry, Kind, MacEntry};
use serde_json::{Value, json};

use super::common::{World, rows};

pub fn map(builder: &mut AppBuilder) {
    builder
        .router
        .add("locate.host", |app: App, params: Value| async move {
            locate(&app, &params)
        });
}

fn lab_of(app: &App, id: &str) -> Option<String> {
    inventory::get(app, id).unwrap().lab.map(|lab| lab.lab_id)
}

pub fn locate(app: &App, params: &Value) -> AppResult<Value> {
    let query = params["query"].as_str().unwrap();
    let asked = params["lab_id"].as_str();
    let on = |kind: Kind, lab: Option<&str>| -> Vec<Stored> {
        collect::latest_all(app, kind)
            .unwrap()
            .into_iter()
            .filter(|stored| lab_of(app, &stored.device_id).as_deref() == lab)
            .collect()
    };
    // As soon as the real network has a device it is the one that is asked, and
    // a lab that has the address is only named.
    let real_first = asked.is_none()
        && inventory::list(app, &Default::default())
            .unwrap()
            .iter()
            .any(|row| row.device.lab.is_none());
    let also_in = |what: &str| -> Value {
        let lab = Some("lab-1");
        let has = on(Kind::MacTable, lab)
            .iter()
            .flat_map(Stored::typed::<MacEntry>)
            .any(|row| ident::mac(&row.mac).as_deref() == Some(what))
            || on(Kind::Arp, lab)
                .iter()
                .flat_map(Stored::typed::<ArpEntry>)
                .any(|row| row.ip == what);
        if real_first && has {
            json!([{"lab_id": "lab-1", "name": "lab-1"}])
        } else {
            json!([])
        }
    };
    let nowhere = |step: &str| {
        Err(AppError::new("not_found", "no collected table has it")
            .with_details(json!({"query": query, "step": step, "also_in": also_in(query)})))
    };
    let (mac, ip) = match ident::mac(query) {
        Some(mac) => (mac, None),
        None if query.parse::<std::net::IpAddr>().is_ok() => {
            let mac = on(Kind::Arp, asked)
                .iter()
                .flat_map(Stored::typed::<ArpEntry>)
                .find(|row| row.ip == query)
                .and_then(|row| ident::mac(&row.mac));
            match mac {
                Some(mac) => (mac, Some(query)),
                None => return nowhere("arp"),
            }
        }
        None => return nowhere("name"),
    };
    let mut lab = asked.map(str::to_owned);
    let mut found = Vec::new();
    let labs: Vec<Option<String>> = match asked {
        Some(lab) => vec![Some(lab.to_owned())],
        None if real_first => vec![None],
        None => vec![Some("lab-1".into())],
    };
    for side in labs {
        found = sightings(&on(Kind::MacTable, side.as_deref()), &mac, app);
        if !found.is_empty() {
            lab = side;
            break;
        }
    }
    Ok(json!({
        "network": lab.map(|id| json!({"lab_id": id, "name": id})),
        "also_in": also_in(&mac), "mac": mac, "ip": ip, "vendor": null,
        "locations": found, "how": [],
    }))
}

fn sightings(tables: &[Stored], mac: &str, app: &App) -> Vec<Value> {
    let mut found = Vec::new();
    for stored in tables {
        let entries: Vec<MacEntry> = stored.typed();
        for entry in &entries {
            if ident::mac(&entry.mac).as_deref() != Some(mac) {
                continue;
            }
            found.push(json!({
                "device_id": stored.device_id,
                "device": inventory::get(app, &stored.device_id).unwrap().name,
                "interface": ifname::long(&entry.interface), "vlan": entry.vlan,
                "kind": "access", "seen_at": stored.collected_at,
                "macs_on_port": entries.iter().filter(|other| other.interface == entry.interface).count(),
                "entry_kind": "dynamic", "why": "",
            }));
        }
    }
    found
}

/// A switch somebody can read, with what it last said.
pub struct Switch<'a> {
    world: &'a World,
    pub id: String,
    macs: Vec<Value>,
    neighbors: Vec<Value>,
    interfaces: Vec<Value>,
}

impl<'a> Switch<'a> {
    pub async fn new(world: &'a World, name: &str) -> Switch<'a> {
        Switch::with(world, json!({ "name": name })).await
    }

    pub async fn with(world: &'a World, mut input: Value) -> Switch<'a> {
        input["transport"] = json!("ssh");
        input["profile"] = json!("cisco_ios");
        if input.get("role").is_none() {
            input["role"] = json!("switch");
        }
        let id = world.device_with(input).await;
        Switch {
            world,
            id,
            macs: Vec::new(),
            neighbors: Vec::new(),
            interfaces: Vec::new(),
        }
    }

    /// These addresses are on a copper port.
    pub fn has(self, port: u32, macs: &[&str]) -> Self {
        self.of(port, "10/100/1000BaseTX", macs)
    }

    /// The same, where the port says what it is made of.
    pub fn of(mut self, port: u32, medium: &str, macs: &[&str]) -> Self {
        let name = format!("Gi1/0/{port}");
        self.macs.extend(
            macs.iter()
                .map(|mac| json!({"vlan": 10, "mac": mac, "interface": name, "kind": "dynamic"})),
        );
        self.interfaces.push(json!({
            "name": format!("GigabitEthernet1/0/{port}"), "kind": medium, "mac": "",
        }));
        self
    }

    /// Several ports used as one have these, and it does not say which ports:
    /// as the command line of a Cisco switch has it.
    pub fn bundle(mut self, number: u32, macs: &[&str]) -> Self {
        let name = format!("Port-channel{number}");
        self.macs.extend(
            macs.iter()
                .map(|mac| json!({"vlan": 10, "mac": mac, "interface": name, "kind": "dynamic"})),
        );
        self.interfaces
            .push(json!({"name": name, "kind": "EtherChannel", "mac": "", "members": null}));
        self
    }

    /// A port with an IP address and no table of addresses.
    pub fn routes(mut self, port: u32) -> Self {
        self.interfaces.push(json!({
            "name": format!("GigabitEthernet1/0/{port}"), "kind": "10/100/1000BaseTX", "mac": "",
            "ipv4": ["10.0.0.1/30"],
        }));
        self
    }

    /// An address of its own.
    pub fn is(mut self, mac: &str) -> Self {
        self.interfaces
            .push(json!({"name": "Vlan1", "kind": "", "mac": mac}));
        self
    }

    pub fn hears(mut self, port: u32, name: &str, capabilities: &str) -> Self {
        self.neighbors.push(json!({
            "local_interface": format!("Gi1/0/{port}"), "device": name,
            "remote_interface": "Gi1/0/48", "platform": "", "address": "",
            "protocol": "cdp", "capabilities": capabilities,
        }));
        self
    }

    /// Its ports are as they were, and nobody is on them.
    pub fn empty(mut self) -> Self {
        self.macs.clear();
        self
    }

    /// It is read, and says all that.
    pub fn read(self) -> Self {
        collect::store_many(
            &self.world.app,
            &self.id,
            vec![
                (Kind::MacTable, self.macs.clone()),
                (Kind::Neighbors, self.neighbors.clone()),
                (Kind::Interfaces, self.interfaces.clone()),
            ],
            "cli",
        )
        .unwrap();
        self
    }

    /// As it was read that long ago.
    pub fn ago(&self, hours: i64) {
        for kind in ["mac_table", "neighbors", "interfaces"] {
            let (collection, store) = (format!("collected.{kind}"), self.world.app.store());
            let mut stored: Stored = store.get(&collection, &self.id).unwrap().unwrap();
            stored.collected_at -= hours * 3_600_000;
            store.put(&collection, &self.id, &stored).unwrap();
        }
        self.world
            .app
            .publish("collect.updated", &json!({"device_id": self.id}));
    }
}

/// A router that knows which card has which address.
pub async fn router(world: &World, name: &str, arp: &[(&str, &str)]) -> String {
    let id = world
        .device_with(
            json!({"name": name, "transport": "ssh", "profile": "cisco_ios", "role": "router"}),
        )
        .await;
    let rows = arp
        .iter()
        .map(|(ip, mac)| json!({"ip": ip, "mac": mac, "interface": "Vlan10"}))
        .collect();
    collect::store(&world.app, &id, Kind::Arp, rows, "cli").unwrap();
    id
}

impl World {
    /// With a map in it.
    pub fn mapped() -> World {
        World::with(map)
    }

    #[track_caller]
    pub fn whereis(&self, query: &str) -> impl Future<Output = Value> {
        let asked = self.ask("places.where", json!({ "queries": [query] }));
        async move { rows(&asked.await).remove(0) }
    }
}

/// The names of the way down to where it is, and whether that is sure.
pub fn place(row: &Value) -> Option<(String, bool)> {
    let place = row.get("place")?;
    let names: Vec<&str> = place["path"]
        .as_array()
        .unwrap()
        .iter()
        .map(|part| part["name"].as_str().unwrap())
        .collect();
    Some((names.join(" / "), place["sure"].as_bool().unwrap()))
}

pub fn offers(row: &Value) -> BTreeMap<String, String> {
    row["offers"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|offer| {
            (
                offer["do"].as_str().unwrap().to_owned(),
                offer["label"].as_str().unwrap().to_owned(),
            )
        })
        .collect()
}
