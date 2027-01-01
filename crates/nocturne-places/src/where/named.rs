//! What it is called, by whoever has a name for it: written here, the
//! inventory, itself, IPAM, its lease, the name service; else its maker.

use std::collections::HashMap;
use std::net::IpAddr;

use nocturne_app::App;
use nocturne_cabling::ident::{Known, Names, Ref, same_name};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

use super::Asked;
use super::answer::{ItsName, NameFrom, Where, Word};
use super::judge::{Judge, Target};
use super::look::Look;
use super::ports::one_line;
use crate::picture::View;

/// So many at once is what IPAM answers.
const AT_ONCE: usize = 1_000;

#[derive(Clone, Debug, Deserialize)]
struct Named {
    ip: String,
    mac: Option<String>,
    name: Option<String>,
    from: Option<String>,
    at: Option<i64>,
    network: Option<Network>,
}

#[derive(Clone, Debug, Deserialize)]
struct Network {
    cidr: String,
    site: Option<String>,
}

/// Another feature's answer. Without that feature, or when it fails, there are
/// no names from there; the failure is in the log.
async fn ask<T: DeserializeOwned>(app: &App, method: &str, params: Value) -> Option<T> {
    match app.rpc(method, params).await {
        Ok(answer) => serde_json::from_value(answer)
            .inspect_err(|err| tracing::warn!("{method} answered in an unknown form: {err}"))
            .ok(),
        Err(err) => {
            if err.code != "unknown_method" {
                tracing::warn!("{method} has no names for places: {err}");
            }
            None
        }
    }
}

/// Nothing here is called that. IPAM may have an address of that name.
pub(super) async fn by_others(app: &App, target: Target, near: Vec<Known>) -> Asked {
    #[derive(Deserialize)]
    struct Found {
        addresses: Vec<Address>,
    }
    #[derive(Deserialize)]
    struct Address {
        ip: String,
        hostname: Option<String>,
    }
    let query = target.query.clone().unwrap_or_default();
    if query.trim().is_empty() {
        return Asked::Nobody(target, near);
    }
    let found: Option<Found> = ask(app, "ipam.search", json!({ "query": query })).await;
    let is_it = |name: &str| {
        let short = |name: &str| name.split('.').next().unwrap_or_default().to_owned();
        same_name(name, &query) || !query.contains('.') && same_name(&short(name), &query)
    };
    let mut ips: Vec<String> = found
        .into_iter()
        .flat_map(|found| found.addresses)
        .filter(|address| address.hostname.as_deref().is_some_and(is_it))
        .map(|address| address.ip)
        .collect();
    ips.sort();
    ips.dedup();
    if ips.is_empty() {
        return Asked::Nobody(target, near);
    }
    // The search looks through the labs as well, so the name is asked for once
    // more on the side that is meant.
    let here = names_of(app, &ips, &[], target.lab.as_deref()).await;
    let mut here: Vec<String> = here
        .into_iter()
        .filter(|row| row.name.as_deref().is_some_and(is_it))
        .map(|row| row.ip)
        .collect();
    match here.len() {
        0 => Asked::Nobody(target, near),
        1 => Asked::One(Target {
            ip: here.pop(),
            ..target
        }),
        // Which of them is meant only whoever asked can say.
        _ => Asked::Several(
            Target {
                called: here,
                ..target
            },
            Vec::new(),
        ),
    }
}

async fn names_of(app: &App, ips: &[String], macs: &[String], lab: Option<&str>) -> Vec<Named> {
    let mut params = json!({ "ips": ips, "macs": macs });
    if let Some(lab) = lab {
        params["lab_id"] = json!(lab);
    }
    ask(app, "ipam.names", params).await.unwrap_or_default()
}

/// Give every row its name.
pub(super) async fn name_them(
    app: &App,
    view: &View<'_>,
    looked: &[(Asked, Option<Look>)],
    rows: &mut [Where],
) {
    let lab_of = |asked: &Asked| {
        let (Asked::One(target) | Asked::Several(target, _) | Asked::Nobody(target, _)) = asked;
        target.lab.clone()
    };
    // Once a side: an address in a lab is another machine's.
    let mut wanted: HashMap<Option<String>, (Vec<String>, Vec<String>)> = HashMap::new();
    for ((asked, _), row) in looked.iter().zip(&*rows) {
        let Some(thing) = &row.thing else { continue };
        let (ips, macs) = wanted.entry(lab_of(asked)).or_default();
        match (&thing.ip, &thing.mac) {
            (Some(ip), _) if ip.parse::<IpAddr>().is_ok() => ips.push(ip.clone()),
            (_, Some(mac)) => macs.push(mac.clone()),
            _ => {}
        }
    }
    let mut by: HashMap<(Option<String>, String), Named> = HashMap::new();
    for (lab, (ips, macs)) in wanted {
        let halves = ips
            .chunks(AT_ONCE)
            .map(|ips| (ips, &[][..]))
            .chain(macs.chunks(AT_ONCE).map(|macs| (&[][..], macs)));
        for (ips, macs) in halves {
            for named in names_of(app, ips, macs, lab.as_deref()).await {
                if let Some(mac) = &named.mac {
                    by.entry((lab.clone(), mac.clone()))
                        .or_insert_with(|| named.clone());
                }
                by.insert((lab.clone(), named.ip.clone()), named);
            }
        }
    }
    for ((asked, _), row) in looked.iter().zip(rows) {
        let lab = lab_of(asked);
        let Some(thing) = &mut row.thing else {
            continue;
        };
        let named = [&thing.ip, &thing.mac]
            .into_iter()
            .flatten()
            .find_map(|key| by.get(&(lab.clone(), key.clone())));
        if let Some(named) = named
            && thing.ip.is_none()
        {
            thing.ip = Some(named.ip.clone());
        }
        let theirs = named.and_then(|named| {
            let from = match named.from.as_deref()? {
                "written" => NameFrom::Ipam,
                "lease" => NameFrom::Lease,
                _ => NameFrom::Dns,
            };
            Some(ItsName {
                text: one_line(named.name.as_deref()?),
                from,
                at: named.at,
            })
        });
        let own = thing.of.as_ref().and_then(|of| own_name(view, of));
        let maker = || {
            let end = thing.mac.as_deref().map(|mac| {
                let end = mac.get(mac.len().saturating_sub(5)..).unwrap_or(mac);
                format!("…{end}")
            })?;
            let maker = thing.maker.as_deref().unwrap_or("Unknown maker");
            Some(ItsName {
                text: format!("{} {end}", one_line(maker)),
                from: NameFrom::Maker,
                at: None,
            })
        };
        let mut all = [own, thing.name.take(), theirs.clone()]
            .into_iter()
            .flatten();
        let first = all.next();
        for other in all {
            let known = first
                .as_ref()
                .is_some_and(|first| same_name(&first.text, &other.text))
                || thing.also.iter().any(|also| same_name(also, &other.text));
            if !known {
                thing.also.push(other.text);
            }
        }
        thing.name = first.or_else(maker);
        if let Some(network) = named.and_then(|named| named.network.as_ref())
            && let Some(site) = &network.site
            && row.word != Word::Itself
        {
            Judge::hint(row, &network.cidr, site);
        }
    }
}

/// As somebody wrote it here, or as the inventory has it.
fn own_name(view: &View<'_>, of: &Ref) -> Option<ItsName> {
    let written = view
        .records
        .row(of)
        .and_then(|row| row.body.rec())
        .filter(|rec| !rec.name.trim().is_empty());
    if written.is_some() {
        return Some(ItsName {
            text: view.name(of),
            from: NameFrom::Written,
            at: None,
        });
    }
    view.device(of).map(|device| ItsName {
        text: device.name.clone(),
        from: NameFrom::Inventory,
        at: None,
    })
}
