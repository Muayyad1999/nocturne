//! What the device is and what it is made of (SNMPv2-MIB and ENTITY-MIB).
//!
//! ENTITY-MIB lists everything from the stack down to a temperature sensor,
//! each with what it is in. What a person asks for is at the top of it — the
//! make, model and serial number of the box, or of each box of a stack — and
//! the parts of it that can be ordered: the ones with a number of their own.

use std::sync::Arc;

use nocturne_drivers::detect::GENERIC;
use nocturne_drivers::model::{Facts, InventoryItem};
use nocturne_drivers::profile::Platform;
use nocturne_snmp::{Value, oids};

use super::ask::Row;
use super::{Answer, Reader, text, ticks};

/// The most parts one device may list. A big chassis has ten thousand with
/// every sensor in it.
const MOST_PARTS: usize = 32_768;

/// `entPhysicalClass`.
const CHASSIS: u32 = 3;
const STACK: u32 = 11;

/// What the device's type says of everything of that type.
#[derive(Clone, Debug, Default)]
pub struct Make {
    vendor: String,
    os: String,
}

impl Make {
    /// The type for a device nobody has one for says nothing about it.
    pub fn of(platform: Option<&Platform>) -> Make {
        platform
            .filter(|platform| platform.profile.id != GENERIC)
            .map(|platform| Make {
                vendor: platform.profile.vendor.clone(),
                os: platform.profile.os.clone(),
            })
            .unwrap_or_default()
    }
}

/// One row of `entPhysicalTable`, each text empty where the agent has none.
#[derive(Clone, Debug, Default)]
pub struct Part {
    class: Option<u32>,
    within: Option<u32>,
    name: String,
    description: String,
    model: String,
    serial: String,
    /// The MAC address of the box, where an agent gives that for a serial
    /// number.
    mac: String,
    maker: String,
    software: String,
}

impl Part {
    fn of(row: &Row<8>) -> Part {
        let said = |column| said(row.text(column));
        let serial = said(5);
        let mac = labelled_mac(&serial);
        Part {
            class: row.number(0),
            within: row.number(1),
            name: said(2),
            description: said(3),
            model: said(4),
            serial: if mac.is_some() { String::new() } else { serial },
            mac: mac.unwrap_or_default(),
            maker: said(6),
            software: said(7),
        }
    }

    /// Whether it has a number it could be ordered or told apart by.
    fn is_numbered(&self) -> bool {
        !(self.model.is_empty() && self.serial.is_empty())
    }

    /// Whether its maker has put something into it that is this box's own.
    fn is_filled_in(&self) -> bool {
        self.is_numbered() || !self.mac.is_empty()
    }
}

/// The address in a text that says itself that it is one: `System MAC:
/// 00-1b-21-aa-bb-cc`, which the kit in many makers' switches has for a
/// serial number. Nobody can order a switch or look up a warranty by it.
fn labelled_mac(text: &str) -> Option<String> {
    let (label, address) = text.split_once(':')?;
    label
        .split_whitespace()
        .any(|word| word.eq_ignore_ascii_case("mac"))
        .then(|| text::mac_of(&Value::from(address.trim())))?
}

/// What an agent writes, without the words for having nothing to write.
fn said(text: Option<String>) -> String {
    const NOTHING: [&str; 8] = [
        "n/a",
        "na",
        "none",
        "null",
        "unknown",
        "not specified",
        "not available",
        "not applicable",
    ];
    text.filter(|text| !NOTHING.contains(&text.to_ascii_lowercase().as_str()))
        .unwrap_or_default()
}

/// The boxes the device is: one, or the members of a stack. Agents that call
/// nothing a chassis have a stack, or whatever everything else is in.
///
/// One with neither a model nor a number is none of them, whatever else it
/// says. It is the row an agent's maker bought the agent with: a
/// dozen makes of switches are of a company that has never made one, and run
/// version 6.2.0.
fn boxes(parts: &[Part]) -> Vec<&Part> {
    let filled_in = || parts.iter().filter(|part| part.is_filled_in());
    for class in [CHASSIS, STACK] {
        let of_class: Vec<&Part> = filled_in()
            .filter(|part| part.class == Some(class))
            .collect();
        if !of_class.is_empty() {
            return of_class;
        }
    }
    filled_in()
        .find(|part| matches!(part.within, None | Some(0)))
        .into_iter()
        .collect()
}

impl Reader {
    /// What the device says of itself.
    pub async fn facts(&mut self) -> Answer<Vec<Facts>> {
        let [
            name,
            descr,
            object_id,
            location,
            agent_up,
            host_up,
            engine_up,
        ] = self
            .agent
            .get([
                oids::SYS_NAME,
                oids::SYS_DESCR,
                oids::SYS_OBJECT_ID,
                oids::SYS_LOCATION,
                oids::SYS_UP_TIME,
                oids::HR_SYSTEM_UPTIME,
                oids::SNMP_ENGINE_TIME,
            ])
            .await?;
        // A table cut short is a failed read and not a device without a
        // serial number: what was known of it stays.
        let parts = self.parts().await?;
        if name.is_none() && descr.is_none() && object_id.is_none() && parts.is_empty() {
            return Ok(None);
        }
        let boxes = boxes(&parts);
        let first = boxes.first();
        if first.is_none() {
            self.missing(if parts.is_empty() {
                "the agent does not say which model the device is, nor its serial number: it does not serve ENTITY-MIB".into()
            } else {
                "the agent lists the parts of the device, and says of none that it is the device itself with a model or a serial number".into()
            });
        }
        let of_first = |field: fn(&Part) -> &String| first.map(|part| field(part).clone());

        let mut facts = Facts {
            hostname: name.as_ref().and_then(text::line).unwrap_or_default(),
            vendor: Some(self.make.vendor.clone())
                .filter(|vendor| !vendor.is_empty())
                .or_else(|| of_first(|part| &part.maker))
                .unwrap_or_default(),
            model: of_first(|part| &part.model).unwrap_or_default(),
            os: self.make.os.clone(),
            os_version: boxes
                .iter()
                .map(|part| &part.software)
                .find(|software| !software.is_empty())
                .cloned()
                .unwrap_or_default(),
            serial: of_first(|part| &part.serial).unwrap_or_default(),
            uptime_s: uptime_s(agent_up.as_ref(), host_up.as_ref(), engine_up.as_ref()),
            ..Facts::default()
        };
        // A stack lists every member, under the names the command lines of
        // stacks are read into.
        let every = |field: fn(&Part) -> &String| {
            let said: Vec<&str> = boxes
                .iter()
                .map(|part| field(part).as_str())
                .filter(|text| !text.is_empty())
                .collect();
            (said.len() > 1).then(|| said.join(", "))
        };
        for (key, value) in [
            ("description", descr.as_ref().and_then(text::line)),
            ("location", location.as_ref().and_then(text::line)),
            (
                "object_id",
                object_id
                    .as_ref()
                    .and_then(Value::as_oid)
                    .map(ToString::to_string),
            ),
            (
                "base_mac",
                of_first(|part| &part.mac).filter(|mac| !mac.is_empty()),
            ),
            ("stack_models", every(|part| &part.model)),
            ("stack_serials", every(|part| &part.serial)),
        ] {
            if let Some(value) = value {
                facts.extra.insert(key.to_string(), value);
            }
        }
        Ok(Some(vec![facts]))
    }

    /// The parts that have a number of their own.
    pub async fn inventory(&mut self) -> Answer<Vec<InventoryItem>> {
        let parts = self.parts().await?;
        let numbered: Vec<InventoryItem> = parts
            .iter()
            .filter(|part| part.is_numbered())
            .map(|part| InventoryItem {
                name: part.name.clone(),
                description: part.description.clone(),
                part_id: part.model.clone(),
                serial: part.serial.clone(),
            })
            .collect();
        if numbered.is_empty() {
            if !parts.is_empty() {
                self.missing(format!(
                    "the agent lists {} parts and gives neither a model nor a serial number for any",
                    parts.len()
                ));
            }
            return Ok(None);
        }
        Ok(Some(numbered))
    }

    /// `entPhysicalTable`, walked once for both of the above.
    async fn parts(&mut self) -> super::ask::Asked<Arc<Vec<Part>>> {
        if let Some(parts) = &self.parts {
            return parts.clone();
        }
        let read = self
            .agent
            .table(
                [
                    oids::ENT_PHYSICAL_CLASS,
                    oids::ENT_PHYSICAL_CONTAINED_IN,
                    oids::ENT_PHYSICAL_NAME,
                    oids::ENT_PHYSICAL_DESCR,
                    oids::ENT_PHYSICAL_MODEL_NAME,
                    oids::ENT_PHYSICAL_SERIAL_NUM,
                    oids::ENT_PHYSICAL_MFG_NAME,
                    oids::ENT_PHYSICAL_SOFTWARE_REV,
                ],
                MOST_PARTS,
            )
            .await
            .map(|rows| Arc::new(rows.iter().map(Part::of).collect()));
        self.parts = Some(read.clone());
        read
    }
}

/// How long the device has been up, in seconds.
///
/// `sysUpTime` is how long the agent has, which on a server is another thing
/// (`hrSystemUptime` is the server's), and it begins again from nothing after
/// 497 days. `snmpEngineTime` does not, and is believed where the two are the
/// same but for those turns.
fn uptime_s(agent: Option<&Value>, host: Option<&Value>, engine: Option<&Value>) -> Option<u64> {
    /// How far apart two objects of one answer may be: agents count them on
    /// different clocks.
    const SLACK_S: u64 = 120;
    const TURN_S: u64 = (1 << 32) / 100;
    let agent = agent.and_then(ticks).map(|ticks| u64::from(ticks) / 100);
    let host = host.and_then(ticks).map(|ticks| u64::from(ticks) / 100);
    if let (Some(agent), Some(engine)) = (agent, engine.and_then(Value::as_u64))
        && engine > agent + SLACK_S
    {
        let beyond = (engine - agent) % TURN_S;
        if beyond <= SLACK_S || TURN_S - beyond <= SLACK_S {
            return Some(engine);
        }
    }
    agent.max(host)
}

#[cfg(test)]
mod tests {
    use super::*;
    use pretty_assertions::assert_eq;

    #[test]
    fn uptime_is_the_devices_and_goes_on_after_the_counter_has_turned_over() {
        let ticks = |seconds: u64| Some(Value::TimeTicks((seconds * 100) as u32));
        let seconds = |seconds: u32| Some(Value::Integer(seconds.into()));
        let up = |agent: Option<Value>, host: Option<Value>, engine: Option<Value>| {
            uptime_s(agent.as_ref(), host.as_ref(), engine.as_ref())
        };
        const DAY: u64 = 86_400;
        assert_eq!(up(None, None, None), None);
        assert_eq!(up(ticks(DAY), None, None), Some(DAY));
        // A server whose agent was started yesterday.
        assert_eq!(up(ticks(DAY), ticks(90 * DAY), None), Some(90 * DAY));
        // Up for 500 days, of which the agent's counter has lost 497.
        let long = 500 * DAY;
        let turned = long - (1u64 << 32) / 100;
        assert_eq!(
            up(ticks(turned), None, seconds(long as u32 + 1)),
            Some(long + 1)
        );
        // An engine that counts from something else is no witness.
        assert_eq!(up(ticks(DAY), None, seconds(200 * DAY as u32)), Some(DAY));
        assert_eq!(up(None, None, seconds(5)), None);
    }

    #[test]
    fn the_device_is_its_chassis_then_its_stack_then_what_everything_is_in() {
        let part = |class: u32, within: u32, model: &str| Part {
            class: Some(class),
            within: Some(within),
            model: model.to_string(),
            ..Part::default()
        };
        let models = |parts: &[Part]| -> Vec<String> {
            boxes(parts).iter().map(|part| part.model.clone()).collect()
        };
        // A stack of two with room for a third, and a module in the first.
        let stack = [
            part(STACK, 0, "STACK"),
            part(CHASSIS, 1, "SW-48"),
            part(9, 2, "UPLINK"),
            part(CHASSIS, 1, "SW-24"),
            part(CHASSIS, 1, ""),
        ];
        assert_eq!(models(&stack), ["SW-48", "SW-24"]);
        assert_eq!(
            models(&[part(STACK, 0, "SW-48"), part(9, 1, "UPLINK")]),
            ["SW-48"]
        );
        assert_eq!(
            models(&[part(9, 1, "UPLINK"), part(9, 0, "BOARD"), part(6, 0, "PSU")]),
            ["BOARD"]
        );
        assert_eq!(models(&[part(9, 1, "UPLINK")]), [""; 0]);
    }
}
