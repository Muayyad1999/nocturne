//! Is this still the same device? Before anything is signed by itself.
//!
//! An address is not a device. A camera moves to another one when its lease
//! ends, and the next thing to get its old address may be anybody's: a login
//! offered there is given to a stranger, and counts at it as a wrong try. So
//! the first sign-in at an address is a person's, and after that the program
//! signs in by itself only where the device is recognised.

use std::collections::{BTreeMap, HashMap};
use std::net::IpAddr;

use nocturne_drivers::model::ArpEntry;
use nocturne_drivers::model::Kind;
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use serde_json::json;

use super::Way;
use super::book::{By, Realms, names_one_device};
use crate::app::App;
use crate::connect::canonical_host;
use crate::error::{AppError, AppResult};
use crate::model::Device;
use crate::{collect, inventory};

/// A table older than this says nothing about who has an address now.
const TABLE_GOOD_FOR: i64 = 24 * 60 * 60_000;

/// How a device is reached: inside TLS or in clear, and at which port.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reach {
    pub tls: bool,
    pub port: u16,
}

/// By what a device is recognised.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Known {
    /// Where somebody signed in to it, or where a switch showed it since.
    pub host: Option<String>,
    pub since: i64,
    pub mac: Option<String>,
    /// What it called itself when it asked for the login that worked.
    pub realms: Realms,
    /// What it called itself the last time it asked, whatever came of that.
    pub named: Realms,
    /// How it was reached. One that answered over HTTPS is never asked over
    /// HTTP because something else answers there today.
    pub reached: BTreeMap<Way, Reach>,
    /// A person's yes to sending this device the password itself.
    pub basic: Option<i64>,
}

impl Known {
    pub fn asked_by(&mut self, way: Way, realm: &str) {
        self.named.insert(way, realm.to_string());
    }

    /// A login was taken. `afresh` when a person said that whatever is here
    /// now is this device: nothing of the one before is kept.
    pub fn signed_in(&mut self, at: SignedIn<'_>) {
        let another = self
            .realms
            .get(&at.way)
            .is_some_and(|known| at.realm.is_some_and(|realm| realm != known));
        if at.afresh || another {
            self.realms.clear();
            self.reached.clear();
        }
        if at.afresh || self.host.as_deref() != Some(at.host.as_str()) {
            self.mac = at.shown.or(self.mac.take().filter(|_| !at.afresh));
            self.since = at.now;
        } else if self.mac.is_none() {
            self.mac = at.shown;
        }
        self.host = Some(at.host);
        if let Some(realm) = at.realm {
            self.realms.insert(at.way, realm.to_string());
        }
        self.reached.insert(at.way, at.reach);
    }

    fn names(&self) -> impl Iterator<Item = (&Way, &String)> {
        self.realms.iter().chain(&self.named)
    }
}

pub(super) struct SignedIn<'r> {
    pub way: Way,
    /// `None` where the login travels inside the message and nothing was asked.
    pub realm: Option<&'r str>,
    pub reach: Reach,
    pub host: String,
    /// The MAC address a switch shows there.
    pub shown: Option<String>,
    pub afresh: bool,
    pub now: i64,
}

/// Are two entries of the list one device? `None` when nothing says so or
/// says otherwise.
pub(super) fn same(one: &Known, other: &Known) -> Option<bool> {
    if let (Some(one), Some(other)) = (&one.mac, &other.mac) {
        return Some(one == other);
    }
    let mut differ = false;
    for (way, realm) in one.names().filter(|(_, realm)| names_one_device(realm)) {
        for (theirs, name) in other.names().filter(|(_, realm)| names_one_device(realm)) {
            if realm == name {
                return Some(true);
            }
            differ |= way == theirs;
        }
    }
    differ.then_some(false)
}

/// An address and the network it is in. A lab has the same addresses as the
/// network it is a twin of, and two sites behind two jump hosts may share one.
pub(super) fn host(device: &Device) -> String {
    format!(
        "{}|{}|{}",
        device.network().unwrap_or_default(),
        device.jump_device_id.as_deref().unwrap_or_default(),
        canonical_host(&device.address)
    )
}

/// Which MAC address each network last showed for each address: every ARP
/// table there is, made into one. A poller asks for it at every sign-in, so it
/// is worked out again only when a table changed.
#[derive(Default)]
pub(super) struct Tables(Mutex<Option<Index>>);

struct Index {
    stamp: u64,
    shown: HashMap<(Option<String>, IpAddr), (String, i64)>,
}

impl Tables {
    /// The MAC address a switch or a router last showed for the address of
    /// this device, and when.
    pub fn shown(&self, app: &App, device: &Device, now: i64) -> Option<(String, i64)> {
        let address: IpAddr = canonical_host(&device.address).parse().ok()?;
        let stamp = collect::generation(app);
        let mut index = self.0.lock();
        if index.as_ref().is_none_or(|index| index.stamp != stamp) {
            *index = Some(Index {
                stamp,
                shown: read(app),
            });
        }
        index
            .as_ref()?
            .shown
            .get(&(device.network(), address))
            .filter(|(_, at)| at + TABLE_GOOD_FOR > now)
            .cloned()
    }
}

fn read(app: &App) -> HashMap<(Option<String>, IpAddr), (String, i64)> {
    let mut shown: HashMap<_, (String, i64)> = HashMap::new();
    for table in collect::latest_all(app, Kind::Arp).unwrap_or_default() {
        // The table of a lab speaks of the devices of that lab.
        let Ok(whose) = inventory::get(app, &table.device_id) else {
            continue;
        };
        for entry in table.typed::<ArpEntry>() {
            let mac = plain_mac(&entry.mac);
            let Ok(ip) = entry.ip.parse::<IpAddr>() else {
                continue;
            };
            // An entry without one is a question nobody answered.
            if mac.len() != 12 {
                continue;
            }
            let place = shown.entry((whose.network(), ip)).or_default();
            if place.1 < table.collected_at {
                *place = (mac, table.collected_at);
            }
        }
    }
    shown
}

/// Only the digits: every maker writes them in another way.
pub(super) fn plain_mac(mac: &str) -> String {
    mac.chars()
        .filter(char::is_ascii_hexdigit)
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

/// What was found when a device was about to be signed in to.
#[derive(Debug, PartialEq)]
pub(super) enum Here {
    /// It is where it was.
    Same,
    /// It is at another address, and a switch or a router shows it there.
    Moved { mac: String },
    /// Nobody signed in to it so far.
    New,
    /// Something else may be there.
    Other(&'static str),
}

pub(super) fn look(tables: &Tables, app: &App, device: &Device, known: &Known, now: i64) -> Here {
    let Some(before) = &known.host else {
        return Here::New;
    };
    let same = *before == host(device);
    match (tables.shown(app, device, now), &known.mac) {
        (Some((mac, at)), Some(known_mac)) => {
            if mac == *known_mac {
                return if same {
                    Here::Same
                } else {
                    Here::Moved { mac }
                };
            }
            // A table from before a person said "this is the one" is old news.
            if same && at <= known.since {
                return Here::Same;
            }
            Here::Other("mac")
        }
        _ if same => Here::Same,
        _ => Here::Other("address"),
    }
}

/// May anything be signed here by this caller?
pub(super) fn check(device: &Device, here: &Here, by: By, this_one: bool) -> AppResult<()> {
    let refuse = |reason: &str, message: String| {
        Err(AppError::conflict(message).with_details(json!({
            "reason": reason, "device_id": device.id, "address": device.address,
        })))
    };
    match here {
        Here::Same | Here::Moved { .. } => Ok(()),
        // A person who just typed the address of a new device means this one.
        Here::New if by == By::Hand => Ok(()),
        Here::Other(_) if by == By::Hand && this_one => Ok(()),
        Here::New => refuse(
            "first_sign_in",
            format!(
                "nobody has signed in to `{}` at {} yet, and Nocturne does not do that by itself: try the login once by hand",
                device.name, device.address
            ),
        ),
        Here::Other(_) => refuse("other_device", other_device(device)),
    }
}

pub(super) fn other_device(device: &Device) -> String {
    format!(
        "Something else may be at {} now. Nothing was signed in to. If it is `{}`, say so once under Settings → Security",
        device.address, device.name
    )
}
