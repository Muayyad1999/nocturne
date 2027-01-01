//! Putting finds into the inventory — preview first, then import.
//!
//! Adding is the one thing discovery does that changes anything, so it is
//! shaped like the CSV import on the devices screen: `discovery.preview`
//! says exactly what would be created, with the evidence for every field and
//! a reason for every row it would skip, and `discovery.add` then does it.
//! Neither ever logs in anywhere: a device is created with the transport its
//! open ports suggest and the SNMP credential that already answered, and the
//! first login is the user's own doing.

use std::collections::{HashMap, HashSet};

use nocturne_app::inventory::{self, DeviceInput};
use nocturne_app::model::{Device, MonitorSpec, Transport, collections::DEVICES};
use nocturne_app::{App, AppError, AppResult, Router};
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::db;
use crate::identify;
use crate::model::{Evidence, Found};
use crate::scan::SNMP_PORT;

/// What the user wants every added device to have.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default)]
pub struct Defaults {
    pub site: Option<String>,
    pub role: Option<String>,
    pub tags: Option<Vec<String>>,
    /// The CLI credential to attach. Discovery does not test it — that is a login.
    pub credential_id: Option<String>,
    /// Override the transport the find suggests (`ssh`, `telnet`, `none`;
    /// empty = as suggested). Anything else is refused, never read as `none`.
    pub transport: Option<String>,
    /// Whether the added devices are monitored. Absent = yes. Off, a device
    /// joins with monitoring switched off but configured (ping, and SNMP with
    /// the credential that answered), ready for someone to switch it on.
    pub monitor: Option<bool>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct AddParams {
    pub scan_id: String,
    /// Addresses from that scan. An empty list asks for nothing and is
    /// refused: a selection filtered down to nothing must not become
    /// "everything".
    pub addresses: Vec<String>,
    /// Every find of the scan that is new, instead of naming addresses.
    pub all: bool,
    pub defaults: Defaults,
}

/// One device that would be created.
#[derive(Debug, Serialize)]
pub struct PreviewRow {
    pub address: String,
    pub name: String,
    pub profile: String,
    pub transport: String,
    pub site: String,
    pub role: String,
    pub tags: Vec<String>,
    /// Whether the device will be monitored once added.
    pub monitor: bool,
    /// Whether its monitoring will use SNMP (an agent answered the scan), with
    /// which credential, and on which UDP port when that is not the usual one.
    pub monitor_snmp: bool,
    pub snmp_credential_id: Option<String>,
    pub snmp_port: Option<u16>,
    pub credential_id: Option<String>,
    /// `new`, or `skip` with a reason.
    pub status: String,
    pub reason: Option<String>,
    /// Why each field says what it says.
    pub evidence: Vec<Evidence>,
}

#[derive(Debug, Serialize)]
pub struct Preview {
    pub scan_id: String,
    pub rows: Vec<PreviewRow>,
    pub new: usize,
    pub skipped: usize,
}

#[derive(Debug, Serialize)]
pub struct Skipped {
    pub address: String,
    pub reason: String,
}

#[derive(Debug, Serialize)]
pub struct Added {
    pub created: Vec<String>,
    pub skipped: Vec<Skipped>,
}

/// Work out what would be created, without creating anything.
pub async fn preview(app: &App, params: &AddParams) -> AppResult<Preview> {
    transport_override(&params.defaults)?;
    let hosts = chosen(app, params).await?;
    let joining = hosts.iter().filter(|found| left_out(found).is_none());
    let mut names = Names::of(app, joining)?;
    let rows: Vec<PreviewRow> = hosts
        .iter()
        .map(|found| row(found, &params.defaults, &mut names))
        .collect();
    Ok(Preview {
        scan_id: params.scan_id.clone(),
        new: rows.iter().filter(|row| row.status == "new").count(),
        skipped: rows.iter().filter(|row| row.status != "new").count(),
        rows,
    })
}

/// Create the devices. Every row the preview would skip is skipped here too,
/// with the same reason.
pub async fn add(app: &App, params: &AddParams) -> AppResult<Added> {
    let preview = preview(app, params).await?;
    let mut added = Added {
        created: Vec::new(),
        skipped: Vec::new(),
    };
    for row in preview.rows {
        if row.status != "new" {
            added.skipped.push(Skipped {
                address: row.address,
                reason: row.reason.unwrap_or_else(|| "skipped".into()),
            });
            continue;
        }
        let input = DeviceInput {
            name: Some(row.name.clone()),
            address: Some(row.address.clone()),
            profile: Some(row.profile.clone()),
            transport: Some(transport_of(&row.transport)),
            credential_id: row.credential_id.clone(),
            site: Some(row.site.clone()),
            role: Some(row.role.clone()),
            tags: Some(row.tags.clone()),
            notes: Some(notes_for(&row)),
            monitor: Some(MonitorSpec {
                enabled: row.monitor,
                icmp: true,
                snmp: row.monitor_snmp,
                snmp_credential_id: row.snmp_credential_id.clone(),
                snmp_port: row.snmp_port,
                ..MonitorSpec::default()
            }),
            ..DeviceInput::default()
        };
        match inventory::create(app, input) {
            Ok(created) => added.created.push(created.device.id),
            Err(error) => added.skipped.push(Skipped {
                address: row.address,
                reason: error.message,
            }),
        }
    }
    if !added.created.is_empty() {
        app.audit(
            "discovery.add",
            None,
            format!("Added {} device(s) found by discovery", added.created.len()),
            json!({"scan_id": params.scan_id, "device_ids": added.created}),
        );
        app.publish(
            "discovery.added",
            &json!({"scan_id": params.scan_id, "device_ids": added.created}),
        );
    }
    Ok(added)
}

/// The finds this call is about: the addresses asked for, or every new find
/// when that is what was asked — never because the list came out empty.
async fn chosen(app: &App, params: &AddParams) -> AppResult<Vec<Found>> {
    match (params.all, params.addresses.is_empty()) {
        (false, true) => {
            return Err(AppError::invalid(
                "no finds were named, so there is nothing to add: list their `addresses`, or ask for every new find of the scan with `all: true`",
            ));
        }
        (true, false) => {
            return Err(AppError::invalid(
                "name the `addresses` to add or ask for `all: true`, not both: they are different requests",
            ));
        }
        _ => {}
    }
    let mut hosts = db::hosts(app, &params.scan_id)?;
    if hosts.is_empty() {
        // Distinguish "no such scan" from "that scan found nothing".
        db::get_scan(app, &params.scan_id)?;
    }
    // The inventory and the ignore list may have moved since the scan ran, and
    // what is skipped must follow them rather than the scan's own memory.
    crate::scan::refresh(app, &mut hosts).await?;
    if params.all {
        hosts.retain(Found::is_new);
        return Ok(hosts);
    }
    let mut chosen = Vec::new();
    let mut named = HashSet::new();
    for address in &params.addresses {
        let wanted = address.trim();
        // Named twice is still one device.
        if !named.insert(wanted) {
            continue;
        }
        // A crawl across a lab and the real network can report one address in
        // both; only the one on the real network could ever be added.
        let host = hosts
            .iter()
            .find(|host| host.address == wanted && host.lab_id.is_none())
            .or_else(|| hosts.iter().find(|host| host.address == wanted));
        match host {
            Some(host) => chosen.push(host.clone()),
            None => {
                return Err(AppError::not_found(format!(
                    "`{wanted}` among the finds of scan `{}`",
                    params.scan_id
                )));
            }
        }
    }
    Ok(chosen)
}

/// The transport the import asks for, if it asks for one. A value nothing can
/// be made of is refused rather than quietly turned into `none`.
fn transport_override(defaults: &Defaults) -> AppResult<Option<&str>> {
    match defaults.transport.as_deref().map(str::trim) {
        None | Some("") => Ok(None),
        Some(transport @ ("ssh" | "telnet" | "none")) => Ok(Some(transport)),
        Some(other) => Err(AppError::invalid(format!(
            "`{other}` is not a transport a found device can be given: use `ssh`, `telnet` or `none`"
        ))),
    }
}

/// The names that the finds joining the inventory together get.
///
/// The inventory takes a name once, and a name that two devices would both
/// have says nothing about which of them is which. Wherever that would happen
/// the address goes in the name, for each of those that join: the first of
/// forty devices with the factory's name is no more *the* one than the last.
pub(crate) struct Names {
    /// Names nobody can have any more, in lower case: the inventory's, and the
    /// ones given out here.
    taken: HashSet<String>,
    /// How many of the finds that join would get each name, in lower case.
    wanted: HashMap<String, usize>,
}

impl Names {
    pub(crate) fn of<'a>(
        app: &App,
        joining: impl IntoIterator<Item = &'a Found>,
    ) -> AppResult<Names> {
        let devices: Vec<Device> = app.store().list(DEVICES)?;
        let mut wanted = HashMap::new();
        for found in joining {
            *wanted
                .entry(found.suggested.name.to_ascii_lowercase())
                .or_default() += 1;
        }
        Ok(Names {
            taken: devices
                .iter()
                .map(|device| device.name.to_ascii_lowercase())
                .collect(),
            wanted,
        })
    }

    /// The name `found` joins with, and why it is not the suggested one when
    /// it is not. An error says why there is no name left for it.
    pub(crate) fn give(&mut self, found: &Found) -> Result<(String, Option<String>), String> {
        let wanted = &found.suggested.name;
        let key = wanted.to_ascii_lowercase();
        let sharing = self.wanted.get(&key).copied().unwrap_or_default();
        let (name, why) = if self.taken.contains(&key) {
            (
                identify::with_address(wanted, &found.address),
                Some(format!(
                    "a device named `{wanted}` already exists, so the address was appended"
                )),
            )
        } else if sharing > 1 {
            (
                identify::with_address(wanted, &found.address),
                Some(format!(
                    "{sharing} of the devices being added would be named `{wanted}`, so each has its address appended"
                )),
            )
        } else {
            (wanted.clone(), None)
        };
        if !self.taken.insert(name.to_ascii_lowercase()) {
            return Err(format!(
                "another device is already named `{name}`: rename that one first"
            ));
        }
        Ok((name, why))
    }
}

/// Why a find is not added, or `None` when it can be. In this order: being in
/// the inventory says more than being ignored.
fn left_out(found: &Found) -> Option<String> {
    if let Some(device) = &found.device_name {
        Some(format!("already in the inventory as `{device}`"))
    } else if found.lab_id.is_some() {
        Some(
            "it exists only inside a lab, where none of the lab's devices holds it: there is no device on the real network to add"
                .to_string(),
        )
    } else if found.ignored {
        Some("on the ignore list".to_string())
    } else {
        None
    }
}

fn row(found: &Found, defaults: &Defaults, names: &mut Names) -> PreviewRow {
    let mut evidence = found.evidence.clone();
    let site = defaults
        .site
        .clone()
        .filter(|site| !site.is_empty())
        .unwrap_or_else(|| found.suggested.site.clone());
    let role = defaults
        .role
        .clone()
        .filter(|role| !role.is_empty())
        .unwrap_or_else(|| found.suggested.role.clone());
    // Checked by `preview` before any row is made.
    let asked = transport_override(defaults).ok().flatten();
    let transport = asked
        .map(str::to_string)
        .unwrap_or_else(|| found.suggested.transport.clone());
    if let Some(asked) = asked {
        evidence.push(Evidence::new(
            "suggested.transport",
            "user",
            format!("the import asked for `{asked}` for every device"),
        ));
    }
    let monitor = defaults.monitor.unwrap_or(true);
    if let Some(asked) = defaults.monitor {
        evidence.push(Evidence::new(
            "monitor",
            "user",
            if asked {
                "the import asked for the devices to be monitored"
            } else {
                "the import asked for the devices to join with monitoring off"
            },
        ));
    }

    // Only a find that joins needs a name of its own; one that is left out is
    // shown by the name it has.
    let mut name = found.suggested.name.clone();
    let mut reason = left_out(found);
    if reason.is_none() {
        match names.give(found) {
            Ok((given, why)) => {
                name = given;
                if let Some(why) = why {
                    evidence.push(Evidence::new("suggested.name", "inventory", why));
                }
            }
            Err(taken) => reason = Some(taken),
        }
    }

    let snmp_credential_id = found
        .snmp
        .as_ref()
        .map(|snmp| snmp.credential_id.clone())
        .filter(|id| !id.is_empty());
    // The device is asked where it answered: a scan of agents on another port
    // than 161 must not leave devices behind that are polled on 161 and so
    // reported down.
    let snmp_port = found
        .snmp
        .as_ref()
        .and_then(|snmp| snmp.port)
        .filter(|port| *port != SNMP_PORT);
    PreviewRow {
        address: found.address.clone(),
        name,
        profile: found.suggested.profile.clone(),
        transport,
        site,
        role,
        tags: defaults.tags.clone().unwrap_or_default(),
        monitor,
        monitor_snmp: snmp_credential_id.is_some(),
        snmp_credential_id,
        snmp_port,
        credential_id: defaults.credential_id.clone(),
        status: if reason.is_none() { "new" } else { "skip" }.to_string(),
        reason,
        evidence,
    }
}

fn transport_of(name: &str) -> Transport {
    match name {
        "ssh" => Transport::Ssh,
        "telnet" => Transport::Telnet,
        _ => Transport::None,
    }
}

/// What the device's notes say about where it came from. A person opening it
/// in six months should be able to see that it was found, not typed in.
fn notes_for(row: &PreviewRow) -> String {
    let mut lines = vec!["Added by discovery.".to_string()];
    for evidence in &row.evidence {
        lines.push(format!(
            "- {} ({}): {}",
            evidence.field, evidence.source, evidence.detail
        ));
    }
    lines.join("\n")
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
pub struct IgnoreParams {
    pub addresses: Vec<String>,
    pub note: String,
}

pub fn register(router: &mut Router) {
    router.add(
        "discovery.preview",
        |app: App, params: AddParams| async move { preview(&app, &params).await },
    );
    router.add("discovery.add", |app: App, params: AddParams| async move {
        add(&app, &params).await
    });
    router.add(
        "discovery.ignore",
        |app: App, params: IgnoreParams| async move {
            let stored = db::ignore(&app, &params.addresses, &params.note)?;
            // Nothing named, nothing changed: nothing to put on record.
            if !stored.is_empty() {
                app.audit(
                    "discovery.ignore",
                    None,
                    format!("Ignored {} address(es) in discovery", stored.len()),
                    json!({"addresses": stored}),
                );
                app.publish("discovery.ignored_changed", &json!({"ignored": stored}));
            }
            Ok(json!({"ignored": stored}))
        },
    );
    router.add(
        "discovery.unignore",
        |app: App, params: IgnoreParams| async move {
            let removed = db::unignore(&app, &params.addresses)?;
            if !removed.is_empty() {
                app.audit(
                    "discovery.unignore",
                    None,
                    format!(
                        "Stopped ignoring {} address(es) in discovery",
                        removed.len()
                    ),
                    json!({"addresses": removed}),
                );
                app.publish("discovery.ignored_changed", &json!({"unignored": removed}));
            }
            Ok(json!({"unignored": removed}))
        },
    );
    router.add(
        "discovery.ignored",
        |app: App, _: nocturne_app::NoParams| async move { db::ignored(&app) },
    );
}
