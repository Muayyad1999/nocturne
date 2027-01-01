//! What an address is called, and who says so: `ipam.names`.
//!
//! For whoever shows a list of addresses and has nothing better to call them:
//! a thousand at once, each with the name, where it comes from and when that
//! was. A name somebody wrote here comes before one a server gave out, and
//! that before one the name service has; an address nobody has a name for is
//! no row, unless its network says something about it.
//!
//! Nothing is asked of the network for it. The names of the name service are
//! those Discovery found while it looked, which is the only place in Nocturne
//! that asks one.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;

use nocturne_app::{App, AppBuilder, AppError, AppResult};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::db;
use crate::model::ObservationKind;
use crate::net;
use crate::prefixes;

/// So many at once, of addresses and of network cards together.
const MOST: usize = 1_000;
/// How many finished scans are looked through for names, the youngest first.
const SCANS: usize = 20;
/// What `discovery.scan_get` answers with at once.
const HOSTS: usize = 5_000;

#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct NamesParams {
    pub ips: Vec<String>,
    pub macs: Vec<String>,
    /// The addresses of this lab. Missing: those of the real network.
    pub lab_id: Option<String>,
}

/// Who calls it that.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum From {
    /// Somebody wrote it in IPAM.
    Written,
    /// The name service has it, as of the scan that asked.
    Dns,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Named {
    pub ip: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mac: Option<String>,
    /// Missing where nobody has a name for it: then the row is there for its
    /// network.
    #[serde(flatten)]
    pub name: Option<Name>,
    /// The smallest network on record that it is in.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub network: Option<OfNetwork>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Name {
    pub name: String,
    pub from: From,
    /// When it was written, or when the name service said it.
    pub at: i64,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct OfNetwork {
    pub cidr: String,
    /// The site it is noted for.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub site: Option<String>,
}

/// The names one scan found. A finished scan does not change.
type OfScan = Arc<Vec<(String, Name)>>;

#[derive(Default)]
struct Scans(Mutex<HashMap<String, OfScan>>);

pub fn init(builder: &mut AppBuilder) {
    builder.state(Scans::default());
    builder
        .router
        .add("ipam.names", |app: App, params: NamesParams| async move {
            names(&app, &params).await
        });
}

async fn names(app: &App, params: &NamesParams) -> AppResult<Vec<Named>> {
    let asked = params.ips.len() + params.macs.len();
    if asked > MOST {
        return Err(AppError::invalid(format!(
            "{asked} addresses at once are more than {MOST}"
        )));
    }
    let scope = match params.lab_id.as_deref().map(str::trim) {
        Some(lab) if !lab.is_empty() => format!("lab:{lab}"),
        _ => String::new(),
    };
    let mut ips: Vec<net::Addr> = Vec::with_capacity(asked);
    let mut taken: BTreeSet<String> = BTreeSet::new();
    for ip in &params.ips {
        let ip = net::addr(ip)?;
        if taken.insert(ip.text.clone()) {
            ips.push(ip);
        }
    }
    let macs: BTreeSet<String> = params
        .macs
        .iter()
        .map(|mac| db::bare_mac(mac).to_lowercase())
        .collect();
    for ip in db::ips_of_macs(app.store(), &scope, &macs)? {
        if taken.insert(ip.clone()) {
            ips.push(net::addr(&ip)?);
        }
    }
    let keys: Vec<(String, String)> = ips
        .iter()
        .map(|ip| (scope.clone(), ip.text.clone()))
        .collect();
    let records = db::records_of(app.store(), &keys)?;
    let seen = db::observations_of(app.store(), &keys)?;
    let entries = prefixes::load(app)?;
    let served = if scope.is_empty() {
        name_service(app).await
    } else {
        // A lab has no name service anybody asked.
        BTreeMap::new()
    };
    let mut rows = Vec::new();
    for (ip, key) in ips.iter().zip(&keys) {
        let record = records.get(key);
        let name = record
            .filter(|record| !record.hostname.trim().is_empty())
            .map(|record| Name {
                name: record.hostname.trim().to_owned(),
                from: From::Written,
                at: record.updated_at,
            })
            .or_else(|| served.get(&ip.text).cloned());
        let network = prefixes::containing(&entries, &scope, ip).map(|entry| OfNetwork {
            cidr: entry.prefix.cidr.clone(),
            site: entry
                .prefix
                .site
                .clone()
                .filter(|site| scope.is_empty() && !site.trim().is_empty()),
        });
        if name.is_none() && network.is_none() {
            continue;
        }
        let answered = seen
            .get(key)
            .into_iter()
            .flatten()
            .filter(|one| one.kind == ObservationKind::Arp && one.mac.is_some())
            .max_by_key(|one| one.last_seen)
            .and_then(|one| one.mac.clone());
        rows.push(Named {
            ip: ip.text.clone(),
            mac: answered.or_else(|| record.and_then(|record| record.mac.clone())),
            name,
            network,
        });
    }
    Ok(rows)
}

/// The names the name service gave the last scans, by address; the youngest
/// of each. Without Discovery there are none.
async fn name_service(app: &App) -> BTreeMap<String, Name> {
    let mut names: BTreeMap<String, Name> = BTreeMap::new();
    for scan in scans(app).await {
        for (ip, name) in scan.iter() {
            match names.get(ip) {
                Some(other) if other.at >= name.at => {}
                _ => {
                    names.insert(ip.clone(), name.clone());
                }
            }
        }
    }
    names
}

async fn scans(app: &App) -> Vec<OfScan> {
    #[derive(Deserialize)]
    struct Scan {
        id: String,
        finished_at: Option<i64>,
    }
    let finished: Vec<String> =
        match ask::<Vec<Scan>>(app, "discovery.scans", json!({"limit": SCANS})).await {
            Some(all) => all
                .into_iter()
                .filter(|scan| scan.finished_at.is_some())
                .map(|scan| scan.id)
                .collect(),
            None => return Vec::new(),
        };
    let kept = app.state::<Scans>();
    let mut all = Vec::new();
    for id in &finished {
        let before = kept.0.lock().get(id).cloned();
        let scan = match before {
            Some(scan) => scan,
            None => match read_scan(app, id).await {
                Some(names) => {
                    let names = Arc::new(names);
                    kept.0.lock().insert(id.clone(), names.clone());
                    names
                }
                // Not kept: the next question tries again.
                None => continue,
            },
        };
        all.push(scan);
    }
    kept.0.lock().retain(|id, _| finished.contains(id));
    all
}

async fn read_scan(app: &App, id: &str) -> Option<Vec<(String, Name)>> {
    #[derive(Deserialize)]
    struct Found {
        address: String,
        hostname: Option<String>,
        lab_id: Option<String>,
        found_at: i64,
    }
    #[derive(Deserialize)]
    struct Hosts {
        hosts: Vec<Found>,
        total: usize,
    }
    let mut names: Vec<(String, Name)> = Vec::new();
    let mut got = 0;
    loop {
        let page: Hosts = ask(
            app,
            "discovery.scan_get",
            json!({"scan_id": id, "limit": HOSTS, "cursor": got.to_string()}),
        )
        .await?;
        let here = page.hosts.len();
        names.extend(
            page.hosts
                .into_iter()
                // An address inside a lab is not that address out here.
                .filter(|host| host.lab_id.is_none())
                .filter_map(|host| {
                    let name = host
                        .hostname
                        .filter(|name| is_a_name(name, &host.address))?;
                    Some((
                        host.address,
                        Name {
                            name,
                            from: From::Dns,
                            at: host.found_at,
                        },
                    ))
                }),
        );
        got += here;
        if here == 0 || got >= page.total {
            break;
        }
    }
    // One name for several addresses is what a pool is called, and none of
    // them.
    let mut count: HashMap<String, usize> = HashMap::new();
    for (_, name) in &names {
        *count.entry(name.name.to_lowercase()).or_default() += 1;
    }
    names.retain(|(_, name)| count[&name.name.to_lowercase()] == 1);
    Some(names)
}

/// Whether the name service gave it a name of its own. `localhost` is what
/// every machine calls itself, and `10-0-7-6.pool.example` is the address
/// once more.
fn is_a_name(name: &str, address: &str) -> bool {
    let first = name.split('.').next().unwrap_or_default();
    if first.is_empty()
        || first.eq_ignore_ascii_case("localhost")
        || first.bytes().all(|byte| byte.is_ascii_digit())
    {
        return false;
    }
    let Ok(std::net::IpAddr::V4(ip)) = address.parse() else {
        return true;
    };
    let digits: Vec<String> = name
        .split(|ch: char| !ch.is_ascii_digit())
        .filter(|part| !part.is_empty())
        .map(|part| part.trim_start_matches('0').to_owned())
        .collect();
    let octets = ip.octets();
    let spelled = |octets: [u8; 4]| {
        let octets = octets.map(|octet| octet.to_string().trim_start_matches('0').to_owned());
        digits.windows(4).any(|window| window == octets)
    };
    let [a, b, c, d] = octets;
    !spelled(octets) && !spelled([d, c, b, a])
}

/// Another feature's answer; `None` where it is not there or has none.
async fn ask<T: serde::de::DeserializeOwned>(
    app: &App,
    method: &str,
    params: serde_json::Value,
) -> Option<T> {
    match app.rpc(method, params).await {
        Ok(answer) => serde_json::from_value(answer)
            .inspect_err(|err| tracing::warn!("{method} answered in a form not known here: {err}"))
            .ok(),
        Err(err) => {
            if err.code != "unknown_method" {
                tracing::warn!("{method} has no names: {err}");
            }
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_spelled_as_a_name_is_no_name() {
        for name in [
            "10-0-7-6.pool.example",
            "6.7.0.10.pool.example",
            "host-010-000-007-006.example",
            "localhost",
            "LocalHost.localdomain",
            "5.pool.example",
            "",
        ] {
            assert!(!is_a_name(name, "10.0.7.6"), "{name}");
        }
        for name in [
            "hr-pc-12.campus.example",
            "sw10.example",
            "cam-10-0-7.example",
        ] {
            assert!(is_a_name(name, "10.0.7.6"), "{name}");
        }
    }
}
