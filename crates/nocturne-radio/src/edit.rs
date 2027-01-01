//! `radio.link.save` and `radio.link.delete`: what a person says about a
//! link.
//!
//! A person may know better than the reads, so a link that the reads do not
//! support is taken and says what speaks against it. What is refused is what
//! cannot be a link whatever the radios say (two ends in two worlds, on one
//! device, or of another link), and what could only be a slip: a radio the
//! device does not have, an address it does not carry, the two ends the
//! wrong way round.

use nocturne_app::util::now_ms;
use nocturne_app::{App, AppError, AppResult};
use nocturne_drivers::model::{Radio, RadioRole};
use serde::{Deserialize, Deserializer};
use serde_json::{Value, json};

use crate::air::{self, Air, Device, Found, Index, Spot, Table, World, physical};
use crate::calls;
use crate::links::{EndRecord, LinkRecord, MASTER, SLAVE};
use crate::mac::Mac;
use crate::model::{LinkPolicy, RadioLink, Source};
use crate::pairing;
use crate::state::{Hub, RadioState};
use crate::text::LONGEST;

/// Tells a key that is `null` (take it away) from one that is not there
/// (leave it as it is).
fn said<'de, T, D>(deserializer: D) -> Result<Option<Option<T>>, D::Error>
where
    T: Deserialize<'de>,
    D: Deserializer<'de>,
{
    Option::<T>::deserialize(deserializer).map(Some)
}

/// What is not given stays as it is; on a new link it is empty.
#[derive(Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct SaveParams {
    /// `None` makes a new link.
    id: Option<String>,
    /// Empty or `null`: the names of its two ends.
    #[serde(deserialize_with = "said")]
    name: Option<Option<String>>,
    /// The master first.
    ends: Option<[EndInput; 2]>,
    #[serde(deserialize_with = "said")]
    sync_group: Option<Option<String>>,
    policy: Option<PolicyInput>,
}

/// One end, as a person names it: a device of the inventory and its radio
/// interface, or the address of a radio and what to call it.
#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct EndInput {
    device_id: Option<String>,
    interface: Option<String>,
    mac: Option<String>,
    seen_as: Option<String>,
}

impl EndInput {
    /// It names no device.
    fn is_an_address(&self) -> bool {
        let device = self.device_id.as_deref().unwrap_or_default();
        device.trim().is_empty()
    }
}

#[derive(Clone, Debug, Default, Deserialize)]
#[serde(default, deny_unknown_fields)]
struct PolicyInput {
    #[serde(deserialize_with = "said")]
    committed_down_bps: Option<Option<u64>>,
    #[serde(deserialize_with = "said")]
    committed_up_bps: Option<Option<u64>>,
    #[serde(deserialize_with = "said")]
    exclude_mhz: Option<Option<Vec<(u32, u32)>>>,
    evaluate: Option<bool>,
}

/// More excluded ranges than any band plan has gaps.
const MOST_RANGES: usize = 64;

/// One line of text a person typed, or `None` when it is empty.
fn text(what: &str, given: Option<&str>) -> AppResult<Option<String>> {
    let given = given.unwrap_or_default().trim();
    if given.chars().count() > LONGEST {
        return Err(AppError::invalid(format!(
            "{what} is longer than {LONGEST} characters"
        )));
    }
    if given.chars().any(char::is_control) {
        return Err(AppError::invalid(format!(
            "{what} has to be one line of text"
        )));
    }
    Ok((!given.is_empty()).then(|| given.to_string()))
}

impl PolicyInput {
    fn over(self, policy: &mut LinkPolicy) -> AppResult<()> {
        let bits = |given: Option<Option<u64>>, which: &str, kept: &mut Option<u64>| {
            match given {
                Some(Some(0)) => {
                    return Err(AppError::invalid(format!(
                        "a link that has to carry nothing {which} has no commitment: leave it empty"
                    )));
                }
                Some(given) => *kept = given,
                None => {}
            }
            Ok(())
        };
        bits(
            self.committed_down_bps,
            "down",
            &mut policy.committed_down_bps,
        )?;
        bits(self.committed_up_bps, "up", &mut policy.committed_up_bps)?;
        if let Some(given) = self.exclude_mhz {
            let ranges = given.unwrap_or_default();
            if ranges.len() > MOST_RANGES {
                return Err(AppError::invalid(format!(
                    "no more than {MOST_RANGES} ranges can be excluded"
                )));
            }
            if let Some((from, to)) = ranges.iter().find(|(from, to)| *from == 0 || from > to) {
                return Err(AppError::invalid(format!(
                    "an excluded range runs from its lower frequency to its higher one, in MHz: \
                     {from} to {to} does not"
                )));
            }
            policy.exclude_mhz = ranges;
        }
        if let Some(evaluate) = self.evaluate {
            policy.evaluate = evaluate;
        }
        Ok(())
    }
}

pub async fn save(app: &App, params: SaveParams) -> AppResult<RadioLink> {
    let state = app.state::<RadioState>();
    let mut hub = state.current(app).await?;
    if params.ends.iter().flatten().any(EndInput::is_an_address) {
        hub.look_everywhere(app).await;
    }
    // From here to the end nothing waits: what is checked is what is saved.
    let now = now_ms();
    let before = match &params.id {
        Some(id) => Some(hub.link(id)?.0.clone()),
        None => None,
    };
    let mut link = match (&before, &params.ends) {
        (Some(before), None) => before.clone(),
        (Some(before), Some(ends)) => {
            let (world, ends) = resolve(&hub, ends, Some(&before.id))?;
            with_ends(before, &world, ends, now)
        }
        (None, Some(ends)) => {
            let (world, ends) = resolve(&hub, ends, None)?;
            LinkRecord::new(&world, ends, now)
        }
        (None, None) => {
            return Err(AppError::invalid(
                "a new link needs its two ends, the master first",
            ));
        }
    };
    if let Some(name) = &params.name {
        link.name = text("the name", name.as_deref())?;
    }
    if let Some(group) = &params.sync_group {
        link.sync_group = text("the name of the synchronised group", group.as_deref())?;
    }
    if let Some(policy) = params.policy {
        policy.over(&mut link.policy)?;
    }
    // Whoever saves a link has looked at it: what was seen of its master
    // until now has been answered, also by a clock that was put back since.
    link.accepted_at = link.seen_many_at.unwrap_or(now).max(now);
    let id = link.id.clone();
    let saved = hub.save(app, link)?;
    let record = hub.link(&id)?.0;
    app.audit(
        "radio.link.save",
        device_of(record),
        match before {
            None => format!("Created radio link `{}`", saved.name),
            Some(_) => format!("Saved radio link `{}`", saved.name),
        },
        json!({
            "link_id": id,
            "created": before.is_none(),
            "ends": record.ends.each_ref().map(|end| end.title(&hub.air)),
            "ends_changed": before.as_ref().is_some_and(|before| before.paired_at != record.paired_at),
            "name": record.name,
            "sync_group": record.sync_group,
            "policy": record.policy,
        }),
    );
    Ok(saved)
}

/// The device an audit entry about a link is filed under.
fn device_of(link: &LinkRecord) -> Option<&str> {
    link.ends.iter().find_map(|end| end.device_id.as_deref())
}

/// The link with its ends as a person now names them. The same two radios
/// named again are the same link, and one that was made by itself stays so.
fn with_ends(before: &LinkRecord, world: &World, ends: [EndRecord; 2], now: i64) -> LinkRecord {
    let same = |was: &EndRecord, is: &EndRecord| match (was.spot(), is.spot()) {
        (Some(was), Some(is)) => was == is,
        _ => was.mac.is_some() && was.mac == is.mac,
    };
    let mut link = before.clone();
    if before.world() == *world && before.ends.iter().zip(&ends).all(|(a, b)| same(a, b)) {
        for (kept, given) in link.ends.iter_mut().zip(ends) {
            *kept = std::mem::take(kept).named_as(given);
        }
        return link;
    }
    // Two other radios: what was seen of the two before says nothing about
    // them. The history of the link goes on.
    let fresh = LinkRecord::new(world, ends, now);
    link.lab_id = fresh.lab_id;
    link.ends = fresh.ends;
    link.source = Source::Manual;
    link.paired_after = None;
    link.evidence = Vec::new();
    link.confirmed_at = None;
    link.seen_many_at = None;
    link.paired_at = now;
    link.on = None;
    link
}

// ---------------------------------------------------------------- the ends

/// The two radios a person names, checked against the inventory and the
/// reads. `own` is the link they are of already.
fn resolve(
    hub: &Hub,
    given: &[EndInput; 2],
    own: Option<&str>,
) -> AppResult<(World, [EndRecord; 2])> {
    let air = &hub.air;
    let index = air.index();
    let mut named = [None, None];
    for (named, given) in named.iter_mut().zip(given) {
        *named = by_device(air, given)?;
    }
    let world = match &named {
        [Some((one, _)), Some((other, _))] if one.world != other.world => {
            return Err(AppError::invalid(two_worlds(one, other)));
        }
        [Some((device, _)), _] | [_, Some((device, _))] => device.world.clone(),
        [None, None] => {
            return Err(AppError::invalid(
                "name at least one end by its device and radio interface: the same address can be \
                 in the network and in a lab",
            ));
        }
    };
    let mut ends = [EndRecord::default(), EndRecord::default()];
    for ((end, named), given) in ends.iter_mut().zip(named).zip(given) {
        *end = match named {
            Some((_, end)) => end,
            None => by_address(air, &index, &world, given)?,
        };
    }
    let [master, slave] = &ends;
    if master.device_id.is_some() && master.device_id == slave.device_id {
        return Err(AppError::invalid(format!(
            "both ends are on {}: a link is between two devices",
            master.place(air)
        )));
    }
    if master.mac.is_some() && master.mac == slave.mac {
        return Err(AppError::invalid(format!(
            "both ends have the address {}: a link is between two radios",
            master.mac.map(|mac| mac.to_string()).unwrap_or_default()
        )));
    }
    let role = |end: &EndRecord| Some(air.radio(&end.spot()?)?.role);
    if role(master) == Some(RadioRole::Slave) && role(slave) == Some(RadioRole::Master) {
        return Err(AppError::invalid(format!(
            "{} is the slave and {} the master: name the master first",
            master.title(air),
            slave.title(air)
        )));
    }
    let taken = hub.taken();
    for end in &ends {
        if let Some(link) = taken.end(&world, end)
            && own != Some(link.id.as_str())
        {
            return Err(AppError::conflict(format!(
                "{} is an end of the link {}: delete that one first",
                end.title(air),
                link.title
            )));
        }
    }
    Ok((world, ends))
}

fn two_worlds(one: &Device, other: &Device) -> String {
    let of = |device: &Device| match &device.world {
        World::Real => format!("{} is a device of the network", device.name),
        World::Lab(_) => format!("{} is a device of a lab", device.name),
    };
    let both_labs = one.world.lab_id().is_some() && other.world.lab_id().is_some();
    let which = if both_labs {
        format!("{} and {} are in two different labs", one.name, other.name)
    } else {
        format!("{} and {}", of(one), of(other))
    };
    format!("{which}: the two radios of a link are in one world")
}

/// An end that is named by its device.
fn by_device<'a>(air: &'a Air, given: &EndInput) -> AppResult<Option<(&'a Device, EndRecord)>> {
    let Some(reference) = text("the device", given.device_id.as_deref())? else {
        return Ok(None);
    };
    let device = air
        .find_device(&reference)
        .ok_or_else(|| AppError::not_found(format!("device `{reference}`")))?;
    let interface = radio_of(air, device, given.interface.as_deref())?;
    let spot = Spot::new(&device.id, &interface);
    let read = air.mac_of(&spot);
    let stated = address(given)?;
    if let (Some(read), Some(stated)) = (read, stated)
        && read != stated
    {
        return Err(AppError::invalid(format!(
            "{} {interface} has the address {read}, not {stated}",
            device.name
        )));
    }
    let end = EndRecord {
        device_id: Some(device.id.clone()),
        device_name: Some(device.name.clone()),
        interface: Some(interface),
        mac: read.or(stated),
        // What the other end calls it is read, not said.
        ..EndRecord::default()
    };
    Ok(Some((device, end)))
}

/// The radio interface of a device a person means. One that is not named is
/// taken when there is only one it can be.
fn radio_of(air: &Air, device: &Device, given: Option<&str>) -> AppResult<String> {
    let name = &device.name;
    let given = text("the interface", given)?;
    let read = air
        .reads(&device.id)
        .and_then(|reads| reads.radios.as_ref());
    let Some(table) = read else {
        // Nothing to check it against, which is what naming it by hand is
        // for.
        return given.ok_or_else(|| {
            AppError::invalid(format!(
                "name the radio interface of {name}: its radios have not been read"
            ))
        });
    };
    if air.has_no_radio(&device.id) {
        return Err(AppError::invalid(format!(
            "{name} had no radio when it was last read: name this end by its address (MAC) if it \
             has one all the same"
        )));
    }
    match given {
        Some(given) => {
            let radios = table.rows.iter().map(|radio| radio.interface.as_str());
            match air::named(radios, &given) {
                Some(interface) => Ok(interface.to_string()),
                // The very one may be the one that could not be understood.
                None if table.unreadable > 0 => Ok(given),
                None => Err(AppError::invalid(format!(
                    "{name} has no radio `{given}`: it has {}",
                    listed(table)
                ))),
            }
        }
        None => {
            let own: Vec<&Radio> = table
                .rows
                .iter()
                .filter(|radio| physical(radio) == radio.interface)
                .collect();
            match own.as_slice() {
                [only] if table.unreadable == 0 => Ok(only.interface.clone()),
                _ => Err(AppError::invalid(format!(
                    "name the radio interface of {name}: it has {}",
                    listed(table)
                ))),
            }
        }
    }
}

/// The radios a device was read with, those among them that nobody
/// understood counted.
fn listed(table: &Table<Radio>) -> String {
    let radios = table.rows.iter().map(|radio| radio.interface.clone());
    let unread = (table.unreadable > 0)
        .then(|| format!("{} that could not be understood", table.unreadable));
    radios.chain(unread).collect::<Vec<_>>().join(", ")
}

fn address(given: &EndInput) -> AppResult<Option<Mac>> {
    let Some(stated) = text("the address", given.mac.as_deref())? else {
        return Ok(None);
    };
    match Mac::parse(&stated) {
        Some(mac) => Ok(Some(mac)),
        None => Err(AppError::invalid(format!(
            "`{stated}` is not the address (MAC) of a radio"
        ))),
    }
}

/// An end that is named by its address. When a device of the link's world
/// has it, it is that device's radio.
fn by_address(air: &Air, index: &Index, world: &World, given: &EndInput) -> AppResult<EndRecord> {
    if let Some(interface) = text("the interface", given.interface.as_deref())? {
        return Err(AppError::invalid(format!(
            "say which device `{interface}` is on, or name this end by its address (MAC)"
        )));
    }
    let mac = address(given)?.ok_or_else(|| {
        AppError::invalid(
            "an end is a device of the inventory with its radio interface, \
             or the address (MAC) of a radio that is not in it",
        )
    })?;
    let seen_as = text("the name of the radio", given.seen_as.as_deref())?;
    let bare = EndRecord {
        mac: Some(mac),
        named: seen_as.is_some(),
        seen_as,
        ..EndRecord::default()
    };
    match pairing::place(air, index, world, mac) {
        Found::Nowhere => Ok(bare),
        Found::At {
            device_id,
            interface,
        } => Ok(EndRecord {
            device_name: air.device(&device_id).map(|device| device.name.clone()),
            device_id: Some(device_id),
            interface,
            ..bare
        }),
        Found::Several(devices) => {
            let names: Vec<&str> = devices
                .iter()
                .filter_map(|id| Some(air.device(id)?.name.as_str()))
                .collect();
            Err(AppError::invalid(format!(
                "{mac} is on several devices ({}): name the one this end is",
                names.join(", ")
            )))
        }
    }
}

// ------------------------------------------------------------------ delete

pub async fn delete(app: &App, id: &str) -> AppResult<Value> {
    let state = app.state::<RadioState>();
    let mut hub = state.current(app).await?;
    let record = hub.link(id)?.0.clone();
    let name = record.title(&hub.air);
    if let Some(change) = being_changed(app, &record).await? {
        return Err(AppError::conflict(format!(
            "a radio change of this link is being applied: {change}. Delete the link when it has ended"
        )));
    }
    hub.remove(app, id)?;
    app.audit(
        "radio.link.delete",
        device_of(&record),
        format!("Deleted radio link `{name}`"),
        json!({
            "link_id": id,
            "ends": record.ends.each_ref().map(|end| end.title(&hub.air)),
        }),
    );
    Ok(json!({"deleted": true}))
}

/// The radio change that is at work on one of the link's two radios.
async fn being_changed(app: &App, link: &LinkRecord) -> AppResult<Option<String>> {
    for end in [MASTER, SLAVE] {
        let record = &link.ends[end];
        let Some(device_id) = &record.device_id else {
            continue;
        };
        let applying = match calls::changes(app, device_id, Some("applying")).await {
            Ok(applying) => applying,
            // Without a change engine there is no change.
            Err(gap) if gap.is_absent() => return Ok(None),
            // The device has left the inventory, and its changes with it.
            Err(gap) if gap.is_not_found() => continue,
            Err(gap) => return Err(gap.into()),
        };
        for change in applying {
            let change = match calls::change(app, &change.id).await {
                Ok(change) => change,
                // It is not there any more, so it is not being applied.
                Err(gap) if gap.is_not_found() => continue,
                Err(gap) => return Err(gap.into()),
            };
            let on_this_radio = change.targets.iter().any(|target| {
                let kind = target.intent["type"].as_str().unwrap_or_default();
                // The removal of a leftover names no radio, only the device.
                let radio = target.intent["interface"].as_str();
                target.device_id == *device_id
                    && kind.starts_with("radio_")
                    && radio.is_none_or(|radio| Some(radio) == record.interface.as_deref())
            });
            if on_this_radio {
                return Ok(Some(change.title));
            }
        }
    }
    Ok(None)
}
