//! What is known about a MAC: its maker, its name, and the port it is on.
//!
//! A conflict that says "aa:bb:cc:12:34:56 and 02:9c:41:00:11:22" sends a
//! person to two other screens before they know which two machines to look
//! for. The maker and the name come from what this feature stores. The port
//! comes from the switches' MAC tables, which belong to another feature: it is
//! asked for by name, and where it is absent the answer says so.

use std::collections::{BTreeMap, HashMap};
use std::sync::Mutex;
use std::time::Instant;

use nocturne_app::store::Store;
use nocturne_app::util::now_ms;
use nocturne_app::{App, AppResult, collect, inventory};
use nocturne_drivers::model::{Facts, Kind};
use serde::Deserialize;
use serde_json::json;

use crate::conflicts::{CLUSTER, virtual_protocol};
use crate::holders::{self, Stay};
use crate::model::{Holder, NameFrom, ObservationKind, Port, SeenBy};
use crate::{collected, db};

/// The notation every screen shows: `aa:bb:cc:dd:ee:ff`. Anything that is not
/// twelve digits is shown as it came.
pub fn colon(bare: &str) -> String {
    if bare.len() != 12 || !bare.is_ascii() {
        return bare.to_string();
    }
    let pairs: Vec<&str> = (0..6).map(|at| &bare[at * 2..at * 2 + 2]).collect();
    pairs.join(":")
}

/// Made up by the machine that uses it: the second digit says so.
pub fn is_private(bare: &str) -> bool {
    bare.len() == 12 && matches!(bare.as_bytes()[1], b'2' | b'6' | b'a' | b'e')
}

/// Everything about one holder but the port, from what is stored here.
///
/// The name is the inventory's where the MAC is on an interface of one of its
/// devices, and otherwise the one somebody wrote beside the MAC in an address
/// record. Nothing else is taken for a name.
pub fn holder(store: &Store, stay: &Stay) -> AppResult<Holder> {
    let kind = stay.kind.unwrap_or(ObservationKind::Arp);
    let mac = &stay.mac;
    let mut name = None;
    let mut name_from = None;
    let mut device_id = None;
    if kind == ObservationKind::Interface {
        name = Some(stay.device.clone());
        name_from = Some(NameFrom::Inventory);
        device_id = Some(stay.device_id.clone());
    } else if let Some(owner) = holders::owner_of(store, &stay.scope, mac, Some(&stay.address))? {
        name = Some(owner.device);
        name_from = Some(NameFrom::Inventory);
        device_id = Some(owner.device_id);
    } else if let Some(record) = db::record_with_mac(store, &stay.scope, mac)? {
        name = Some(record.hostname);
        name_from = Some(NameFrom::Record);
        device_id = record.device_id;
    }
    // What it was called is still true of a device that has been deleted, but
    // there is no page of it left to open.
    if let Some(id) = &device_id
        && store
            .get::<serde::de::IgnoredAny>(nocturne_app::model::collections::DEVICES, id)?
            .is_none()
    {
        device_id = None;
    }
    let colon = (!mac.is_empty()).then(|| colon(mac));
    Ok(Holder {
        vendor: colon.as_deref().and_then(nocturne_tools::mac::vendor),
        private_mac: is_private(mac),
        shared_by: virtual_protocol(mac).map(str::to_string),
        mac: colon,
        name,
        name_from,
        device_id,
        kind,
        first_seen: stay.first_seen,
        last_seen: stay.last_seen,
        until: stay.until,
        current: stay.open,
        seen_by: vec![SeenBy {
            device_id: stay.device_id.clone(),
            device: stay.device.clone(),
            interface: stay.interface.clone(),
            kind,
            first_seen: stay.first_seen,
            last_seen: stay.last_seen,
            until: stay.until,
            current: stay.open,
        }],
        port: None,
        port_unknown: None,
    })
}

/// How a sentence calls a holder: by name with the MAC behind it, or by the
/// MAC and what is known of it.
pub fn label(holder: &Holder) -> String {
    match (&holder.name, &holder.mac) {
        (Some(name), Some(mac)) => format!("{name} ({mac})"),
        (Some(name), None) => name.clone(),
        (None, Some(mac)) => match (&holder.shared_by, &holder.vendor) {
            (Some(shared), _) if shared == CLUSTER => {
                format!("the shared address of a cluster ({mac})")
            }
            (Some(protocol), _) => format!("the shared {protocol} address ({mac})"),
            (None, Some(vendor)) => format!("{mac} ({vendor})"),
            (None, None) => mac.clone(),
        },
        (None, None) => "somebody".to_string(),
    }
}

// ---------------------------------------------- what a device says it is

/// What a device says of itself, as far as it tells one box from another.
#[derive(Clone, Debug, PartialEq)]
pub struct Nameplate {
    pub serial: String,
    /// The MAC the whole box goes by, where its type prints one.
    base_mac: String,
    model: String,
    hostname: String,
}

impl Nameplate {
    /// `None` without a serial number that could tell two devices apart.
    fn of(facts: &Facts) -> Option<Nameplate> {
        let folded = |text: &str| text.trim().to_lowercase();
        let base_mac = facts
            .extra
            .get("base_mac")
            .map(|mac| holders::bare(Some(mac)))
            .filter(|mac| mac.len() == 12 && mac.contains(|digit| digit != '0'))
            .unwrap_or_default();
        Some(Nameplate {
            serial: serial(&facts.serial)?,
            base_mac,
            model: folded(&facts.model),
            hostname: folded(&facts.hostname),
        })
    }

    #[cfg(test)]
    pub fn told(serial: &str, model: &str, hostname: &str) -> Nameplate {
        Nameplate {
            serial: serial.into(),
            base_mac: String::new(),
            model: model.into(),
            hostname: hostname.into(),
        }
    }

    /// What tells this box from the others in an id that has to stay the same.
    pub fn sign(&self) -> String {
        let rest = if self.base_mac.is_empty() {
            &self.hostname
        } else {
            &self.base_mac
        };
        format!("{}:{rest}", self.serial)
    }

    /// Is this the same box, and not another one with the same number?
    ///
    /// Virtual machines and cheap switches come with one made-up serial number
    /// for all of them, so the number alone is not enough. Of two boxes said to
    /// be one, the outage they cause each other is never shown.
    pub fn is_same(&self, other: &Nameplate) -> bool {
        let told = |one: &str, other: &str| !one.is_empty() && one == other;
        self.serial == other.serial
            && if self.base_mac.is_empty() || other.base_mac.is_empty() {
                told(&self.model, &other.model) && told(&self.hostname, &other.hostname)
            } else {
                self.base_mac == other.base_mac
            }
    }
}

/// What the devices said of themselves, looked up as it is asked for: only the
/// few that share an address are ever wanted.
pub struct Nameplates<'a> {
    app: &'a App,
    known: HashMap<String, Option<Nameplate>>,
}

impl<'a> Nameplates<'a> {
    pub fn new(app: &'a App) -> Nameplates<'a> {
        Nameplates {
            app,
            known: HashMap::new(),
        }
    }

    /// That of each of these devices that has one.
    pub fn of<'d>(
        &mut self,
        device_ids: impl Iterator<Item = &'d String>,
    ) -> AppResult<BTreeMap<String, Nameplate>> {
        let mut found = BTreeMap::new();
        for id in device_ids {
            let plate = match self.known.get(id) {
                Some(known) => known.clone(),
                None => {
                    let facts = inventory::state_of(self.app, id)?.facts;
                    let plate = facts.as_ref().and_then(Nameplate::of);
                    self.known.insert(id.clone(), plate.clone());
                    plate
                }
            };
            if let Some(plate) = plate {
                found.insert(id.clone(), plate);
            }
        }
        Ok(found)
    }
}

/// A serial number that tells two devices apart. A machine without one prints
/// a word or zeros in its place, and every other one like it prints the same.
fn serial(text: &str) -> Option<String> {
    let text = text.trim();
    text.bytes()
        .any(|byte| (b'1'..=b'9').contains(&byte))
        .then(|| text.to_ascii_uppercase())
}

// --------------------------------------------------------------- the port

/// How long a port that was looked up is used again. Finding one MAC reads
/// every switch's table, and a page with ten conflicts asks for twenty.
const FRESH_MS: i64 = 30_000;

/// The ports looked up lately. The key is the namespace and the MAC.
#[derive(Default)]
pub struct Ports {
    known: Mutex<HashMap<(String, String), (i64, Result<Port, String>)>>,
}

/// What `locate.host` answers, as far as it is needed here.
#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Located {
    /// The lab that answered; none for the real network.
    network: Option<serde_json::Value>,
    locations: Vec<Place>,
    best: Option<usize>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct Place {
    device_id: String,
    device: String,
    interface: String,
    vlan: Option<u64>,
    kind: String,
    seen_at: i64,
}

/// Look for the switch port of each holder, and say why where there is none.
/// After the deadline only what is still known from a look before is given.
pub async fn find_ports(app: &App, scope: &str, holders: &mut [Holder], deadline: Option<Instant>) {
    for holder in holders {
        let Some(mac) = holder.mac.clone() else {
            continue;
        };
        if holder.shared_by.is_some() {
            holder.port_unknown = Some(
                "a shared address belongs to several machines and has no port of its own".into(),
            );
            continue;
        }
        let found = match port_known(app, scope, &mac) {
            Some(found) => found,
            None if deadline.is_some_and(|deadline| Instant::now() >= deadline) => {
                Err("its port was not looked for yet: open the address to see it".to_string())
            }
            None => {
                let found = locate(app, scope, &mac).await;
                remember_port(app, scope, &mac, &found);
                found
            }
        };
        match found {
            Ok(port) => holder.port = Some(port),
            Err(why) => holder.port_unknown = Some(why),
        }
    }
}

/// What was found out about this MAC a moment ago.
fn port_known(app: &App, scope: &str, mac: &str) -> Option<Result<Port, String>> {
    let state = app.state::<Ports>();
    let known = state
        .known
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    known
        .get(&(scope.to_string(), mac.to_string()))
        .filter(|(at, _)| (0..FRESH_MS).contains(&(now_ms() - at)))
        .map(|(_, found)| found.clone())
}

fn remember_port(app: &App, scope: &str, mac: &str, found: &Result<Port, String>) {
    let now = now_ms();
    let state = app.state::<Ports>();
    let mut known = state
        .known
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    known.retain(|_, (at, _)| (0..FRESH_MS).contains(&(now - *at)));
    known.insert((scope.to_string(), mac.to_string()), (now, found.clone()));
}

async fn locate(app: &App, scope: &str, mac: &str) -> Result<Port, String> {
    // Two labs may hold the same MAC, and a lab's may be a real one's.
    let mut params = json!({"query": mac});
    if let Some(lab_id) = scope.strip_prefix("lab:") {
        params["lab_id"] = json!(lab_id);
    }
    let answer = match app.rpc("locate.host", params).await {
        Ok(answer) => answer,
        Err(err) if err.code == "unknown_method" => {
            return Err("this installation has no map to look for its port on".to_string());
        }
        Err(err) if err.code == "not_found" => return Err(on_no_switch(app, scope)),
        Err(err) => return Err(format!("its port could not be looked up: {}", err.message)),
    };
    let located: Located = serde_json::from_value(answer).unwrap_or_default();
    // Without a lab named, a lab answers where no real device is left to ask.
    // Its port is not where somebody of the real network is.
    if scope.is_empty() && located.network.is_some() {
        return Err(on_no_switch(app, scope));
    }
    let place = located
        .best
        .and_then(|best| located.locations.get(best))
        .or_else(|| {
            located
                .locations
                .iter()
                .find(|place| place.kind == "access")
        })
        .or_else(|| located.locations.first());
    match place {
        Some(place) if !place.interface.is_empty() => Ok(Port {
            device_id: place.device_id.clone(),
            device: place.device.clone(),
            interface: place.interface.clone(),
            vlan: place.vlan,
            kind: place.kind.clone(),
            seen_at: place.seen_at,
        }),
        _ => Err(on_no_switch(app, scope)),
    }
}

/// Not in any MAC table, or in none because none was ever read. The first
/// sends somebody looking for the device, the second for the table.
fn on_no_switch(app: &App, scope: &str) -> String {
    let read = collected::devices(app).and_then(|devices| {
        for device in devices.iter().filter(|device| device.scope == scope) {
            if collect::latest(app, &device.id, Kind::MacTable)?.is_some() {
                return Ok(true);
            }
        }
        Ok(false)
    });
    match read {
        Ok(false) => "no switch's MAC table has been read yet".to_string(),
        _ => "no switch's MAC table shows it".to_string(),
    }
}

/// The MAC tables are other ones now.
pub fn forget_ports(app: &App) {
    app.state::<Ports>()
        .known
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .clear();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mac_is_shown_the_way_every_screen_shows_it() {
        assert_eq!(colon("aabbccddeeff"), "aa:bb:cc:dd:ee:ff");
        assert_eq!(colon("aabbcc"), "aabbcc", "too short to be one: as it came");
    }

    #[test]
    fn a_word_or_zeros_in_place_of_a_serial_number_is_none() {
        assert_eq!(serial(" foc1234x5yz ").as_deref(), Some("FOC1234X5YZ"));
        for none in ["", "  ", "Not Specified", "unknown", "0", "0000000"] {
            assert_eq!(serial(none), None, "{none:?}");
        }
    }

    #[test]
    fn one_serial_number_alone_does_not_make_two_boxes_one() {
        let plate = |base_mac: &str, model: &str, hostname: &str| {
            let mut facts = Facts {
                serial: "1234567890".into(),
                model: model.into(),
                hostname: hostname.into(),
                ..Facts::default()
            };
            if !base_mac.is_empty() {
                facts.extra.insert("base_mac".into(), base_mac.into());
            }
            Nameplate::of(&facts).expect("a serial number")
        };
        let known = plate("0011.2233.4455", "X-24", "sw1");
        // The MAC of the box decides where both print one, whatever somebody
        // has called it since.
        assert!(known.is_same(&plate("00:11:22:33:44:55", "X-24", "sw1-new")));
        assert!(!known.is_same(&plate("00:11:22:33:44:56", "X-24", "sw1")));
        // Without it, both the model and the name have to agree, and an empty
        // one agrees with nothing.
        assert!(known.is_same(&plate("", "x-24", "SW1")));
        assert!(!known.is_same(&plate("", "X-24", "sw2")));
        assert!(!known.is_same(&plate("", "X-48", "sw1")));
        assert!(!plate("", "", "sw1").is_same(&plate("", "", "sw1")));
        assert!(!plate("", "X-24", "").is_same(&plate("", "X-24", "")));
        // Zeros in place of a MAC are none.
        assert!(!plate("0000.0000.0000", "a", "b").is_same(&plate("0000.0000.0000", "c", "d")));
    }

    #[test]
    fn a_made_up_mac_is_told_from_a_makers() {
        for private in [
            "02aabbccddee",
            "6e0000000001",
            "da0000000001",
            "a60000000001",
        ] {
            assert!(is_private(private), "{private}");
        }
        for bought in ["00000c123456", "d4ca6d000001", ""] {
            assert!(!is_private(bought), "{bought}");
        }
    }
}
