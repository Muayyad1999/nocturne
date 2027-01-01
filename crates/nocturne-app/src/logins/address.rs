//! Is this still the same device? Before anything is signed by itself.
//!
//! An address is not a device. A camera moves to another one when its lease
//! ends, and the next thing to get its old address may be anybody's: a login
//! offered there is given to a stranger, and counts at it as a wrong try. So
//! the first sign-in at an address is a person's, and after that the program
//! signs in by itself only where the device is recognised.

use std::collections::{BTreeMap, HashMap};
use std::net::IpAddr;
use std::time::Duration;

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
/// A name server that does not answer holds up a sign-in for no longer.
const LOOKED_UP_WITHIN: Duration = Duration::from_secs(3);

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
    /// Where its name led the last time, where its address is a name.
    pub leads_to: Option<String>,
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

/// By what one device is told from the others. Worked out once for a look at
/// all of them: there are two thousand, and every sign-in looks.
pub(super) struct Marks<'k> {
    mac: Option<&'k str>,
    /// Its names for itself that are those of one device.
    names: Vec<(Way, &'k str)>,
}

impl<'k> Marks<'k> {
    pub fn of(known: &'k Known) -> Marks<'k> {
        Marks {
            mac: known.mac.as_deref(),
            names: known
                .names()
                .filter(|(_, realm)| names_one_device(realm))
                .map(|(way, realm)| (*way, realm.as_str()))
                .collect(),
        }
    }

    /// Is this entry of the list the same device? `None` when nothing says so
    /// or says otherwise.
    pub fn same(&self, other: &Known) -> Option<bool> {
        if let (Some(one), Some(other)) = (self.mac, other.mac.as_deref()) {
            return Some(one == other);
        }
        if self.names.is_empty() {
            return None;
        }
        let known = |realm: &str| self.names.iter().any(|(_, name)| *name == realm);
        if other.names().any(|(_, realm)| known(realm)) {
            return Some(true);
        }
        let differ = other.names().any(|(way, realm)| {
            self.names.iter().any(|(ours, _)| ours == way) && names_one_device(realm)
        });
        differ.then_some(false)
    }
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

/// The address a name leads to now, in the same form: the same camera stands in
/// the list by its name and by its address as well. `None` where there is no
/// name, or where it is looked up by somebody else, the jump host or the lab.
pub(super) async fn leads_to(device: &Device) -> Option<String> {
    let name = canonical_host(&device.address);
    if device.network().is_some()
        || device.jump_device_id.is_some()
        || name.trim_matches(['[', ']']).parse::<IpAddr>().is_ok()
    {
        return None;
    }
    let found = tokio::net::lookup_host((name.as_str(), 0));
    let found = tokio::time::timeout(LOOKED_UP_WITHIN, found).await;
    // Of several the same one each time, whatever order they come in.
    let ip = found.ok()?.ok()?.map(|found| found.ip()).min()?;
    Some(format!("||{ip}"))
}

/// Whether a wrong try at the one may have been one at the other. The address
/// behind a jump host is another network in most cases, and the same one where
/// somebody wrote a camera down twice: as long as nothing tells the two apart
/// it is taken for one. Behind two jump hosts there are two sites.
fn one_place(one: &str, other: &str) -> bool {
    let parts = |host: &str| {
        let mut parts = host.splitn(3, '|').map(str::to_string);
        (parts.next(), parts.next(), parts.next())
    };
    let ((net, jump, host), (other_net, other_jump, other_host)) = (parts(one), parts(other));
    let direct = |jump: &Option<String>| jump.as_deref() == Some("");
    net == other_net
        && host == other_host
        && (jump == other_jump || direct(&jump) || direct(&other_jump))
}

/// Whether a try that went to this place counts for the device, as far as the
/// place alone can say.
pub(super) fn is_at(device: &Device, known: &Known, place: &str) -> bool {
    one_place(place, &host(device))
        || known
            .leads_to
            .as_deref()
            .is_some_and(|there| one_place(place, there))
}

/// Which MAC address every switch and router last showed for each address. A
/// poller asks for it at every sign-in, and two hundred switches have hundreds
/// of thousands of entries: only the tables that were read anew since are
/// looked at again.
#[derive(Default)]
pub(super) struct Tables(Mutex<Option<HashMap<String, Table>>>);

struct Table {
    network: Option<String>,
    at: i64,
    shown: HashMap<IpAddr, String>,
}

impl Tables {
    /// The MAC address a switch or a router last showed for the address of
    /// this device, and when.
    pub fn shown(&self, app: &App, device: &Device, now: i64) -> Option<(String, i64)> {
        let address: IpAddr = canonical_host(&device.address).parse().ok()?;
        let mut tables = self.0.lock();
        // Taken before they are read: one that is stored meanwhile is read
        // once more the next time.
        let changed = collect::changed_arp(app);
        let tables = match &mut *tables {
            Some(tables) => {
                for whose in changed {
                    match collect::latest(app, &whose, Kind::Arp) {
                        Ok(Some(table)) => read(app, &table, tables),
                        // Gone, or not to be read: no word of it is used.
                        _ => drop(tables.remove(&whose)),
                    }
                }
                tables
            }
            none => {
                let mut all = HashMap::new();
                // Not to be read now: looked at again the next time.
                for table in collect::latest_all(app, Kind::Arp).ok()? {
                    read(app, &table, &mut all);
                }
                none.insert(all)
            }
        };
        let network = device.network();
        tables
            .values()
            .filter(|table| table.at + TABLE_GOOD_FOR > now && table.network == network)
            .filter_map(|table| Some((table.at, table.shown.get(&address)?)))
            .max()
            .map(|(at, mac)| (mac.clone(), at))
    }
}

fn read(app: &App, table: &collect::Stored, tables: &mut HashMap<String, Table>) {
    // The table of a lab speaks of the devices of that lab.
    let Ok(whose) = inventory::get(app, &table.device_id) else {
        tables.remove(&table.device_id);
        return;
    };
    let mut shown = HashMap::new();
    for entry in table.typed::<ArpEntry>() {
        let mac = plain_mac(&entry.mac);
        // An entry without one is a question nobody answered.
        if let (Ok(ip), 12) = (entry.ip.parse::<IpAddr>(), mac.len()) {
            shown.entry(ip).or_insert(mac);
        }
    }
    let table_read = Table {
        network: whose.network(),
        at: table.collected_at,
        shown,
    };
    tables.insert(table.device_id.clone(), table_read);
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
