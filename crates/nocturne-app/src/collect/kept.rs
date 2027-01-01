//! What a read does not say and an earlier one, made the other way, did.
//!
//! A device is read over its command line and over SNMP, and neither says all
//! the other does: RouterOS serves no IPv6 address and no version over SNMP,
//! and `show interfaces` has no speed of a port that is down. A document is
//! replaced as a whole, so the second way would wipe what only the first can
//! say, and an address that is gone from a document is free for the address
//! plan. So it is kept, and the document says of what, from where and since
//! when ([`Kept`]).
//!
//! What a read *does* say it says by leaving out as well: where it has
//! addresses on some interfaces, the others have none. And nothing is kept of
//! an interface that is not there any more, or of what moves by itself: an old
//! state is worse than none.

use std::collections::{BTreeMap, HashMap};

use nocturne_drivers::model::Kind;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::Stored;

/// One column of a document that is older than the document.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Kept {
    /// The column, by its name in the model.
    pub field: String,
    /// What it was read over, and when.
    pub source: String,
    pub at: i64,
    /// The interfaces it was kept for. Absent in the facts, which are one row.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rows: Vec<String>,
}

impl Kept {
    /// Whether it is this column, of the row with this name.
    pub fn is_of(&self, field: &str, row: &str) -> bool {
        self.field == field && (self.rows.is_empty() || self.rows.iter().any(|name| name == row))
    }
}

/// Among which rows a new read has to say a column of one of them, for the
/// others to have none.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Among {
    All,
    /// Those of the same kind of interface. An agent that says which VLAN a
    /// port is in does not say which one a VLAN interface is.
    TheirLike,
}

/// What somebody has set up, and does not change by itself.
const OF_INTERFACES: [(&str, Among); 10] = [
    ("description", Among::All),
    ("mtu", Among::All),
    ("mac", Among::All),
    ("ipv4", Among::All),
    ("ipv6", Among::All),
    ("kind", Among::All),
    ("parent", Among::All),
    ("members", Among::All),
    ("mode", Among::TheirLike),
    ("vlan", Among::TheirLike),
];
const OF_FACTS: [(&str, Among); 5] = [
    ("vendor", Among::All),
    ("model", Among::All),
    ("serial", Among::All),
    ("os", Among::All),
    ("os_version", Among::All),
];

type Row = Map<String, Value>;

fn says(row: &Row, field: &str) -> bool {
    match row.get(field) {
        None | Some(Value::Null) => false,
        Some(Value::String(text)) => !text.trim().is_empty(),
        Some(Value::Array(list)) => !list.is_empty(),
        Some(_) => true,
    }
}

fn text<'a>(row: &'a Row, field: &str) -> &'a str {
    row.get(field).and_then(Value::as_str).unwrap_or_default()
}

/// Fill in `rows`, read over `source` at `at`, from the document `before` it.
pub(super) fn keep(
    kind: Kind,
    source: &str,
    at: i64,
    rows: &mut [Value],
    before: &Stored,
) -> Vec<Kept> {
    let (fields, name): (&[(&str, Among)], &str) = match kind {
        Kind::Interfaces => (&OF_INTERFACES, "name"),
        Kind::Facts => (&OF_FACTS, ""),
        _ => return Vec::new(),
    };
    // By name, unless two are called the same.
    let mut known: HashMap<&str, Option<&Row>> = HashMap::new();
    for row in before.rows.iter().filter_map(Value::as_object) {
        known
            .entry(text(row, name))
            .and_modify(|one| *one = None)
            .or_insert(Some(row));
    }
    // Which of it was not said by the read before either.
    let mut older: HashMap<(&str, &str), (&str, i64)> = HashMap::new();
    for kept in &before.kept {
        let names = kept.rows.iter().map(String::as_str);
        for row in names.chain(kept.rows.is_empty().then_some("")) {
            older.insert((kept.field.as_str(), row), (kept.source.as_str(), kept.at));
        }
    }

    let mut kept: BTreeMap<(usize, &str, i64), Vec<String>> = BTreeMap::new();
    for (order, (field, among)) in fields.iter().enumerate() {
        let said_of: Vec<String> = rows
            .iter()
            .filter_map(Value::as_object)
            .filter(|row| says(row, field))
            .map(|row| text(row, "kind").to_string())
            .collect();
        for row in rows.iter_mut().filter_map(Value::as_object_mut) {
            let covered = match among {
                Among::All => !said_of.is_empty(),
                Among::TheirLike => said_of.iter().any(|kind| kind == text(row, "kind")),
            };
            let Some(Some(was)) = known.get(text(row, name)) else {
                continue;
            };
            if covered || !says(was, field) {
                continue;
            }
            let (from, since) = older
                .get(&(*field, text(row, name)))
                .copied()
                .unwrap_or((before.source.as_str(), before.collected_at));
            // The same way to the device said it, and says it no more.
            if from == source || is_another(kind, row, was) || is_over(kind, field, row, at, since)
            {
                continue;
            }
            row.insert((*field).to_string(), was[*field].clone());
            let of = kept.entry((order, from, since)).or_default();
            if !name.is_empty() {
                of.push(text(row, name).to_string());
            }
        }
    }
    kept.into_iter()
        .map(|((order, source, at), rows)| Kept {
            field: fields[order].0.to_string(),
            source: source.to_string(),
            at,
            rows,
        })
        .collect()
}

/// Whether it is another interface, or another device, that is called the same.
fn is_another(kind: Kind, row: &Row, was: &Row) -> bool {
    let proof = match kind {
        Kind::Facts => "serial",
        _ => "mac",
    };
    says(row, proof)
        && says(was, proof)
        && !text(row, proof)
            .trim()
            .eq_ignore_ascii_case(text(was, proof).trim())
}

/// Whether something in the new read says that the old value may not hold now.
fn is_over(kind: Kind, field: &str, row: &Row, at: i64, since: i64) -> bool {
    match (kind, field) {
        // A new version comes with a restart, and only with one.
        (Kind::Facts, "os_version") => row
            .get("uptime_s")
            .and_then(Value::as_i64)
            .is_some_and(|up| at.saturating_sub(up.saturating_mul(1_000)) > since),
        // The VLAN of an access port is not that of the trunk it is now.
        (Kind::Interfaces, "vlan") => says(row, "mode") && !text(row, "mode").eq("access"),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;
    use serde_json::json;

    use super::*;

    fn stored(kind: Kind, source: &str, at: i64, rows: Value) -> Stored {
        serde_json::from_value(json!({
            "device_id": "d", "kind": kind, "collected_at": at, "source": source, "rows": rows,
        }))
        .unwrap()
    }

    /// Read `rows` after `before`, and give the document that makes.
    fn after(before: &Stored, source: &str, at: i64, rows: Value) -> Stored {
        let mut next = stored(before.kind, source, at, rows);
        next.kept = keep(before.kind, source, at, &mut next.rows, before);
        next
    }

    fn kept(field: &str, source: &str, at: i64, rows: &[&str]) -> Kept {
        Kept {
            field: field.into(),
            source: source.into(),
            at,
            rows: rows.iter().map(ToString::to_string).collect(),
        }
    }

    #[test]
    fn what_only_one_way_can_say_survives_the_other_and_says_how_old_it_is() {
        let line = stored(
            Kind::Interfaces,
            "cli",
            1_000,
            json!([
                {"name": "ether1", "kind": "ether", "ipv4": ["10.0.0.1/24"], "ipv6": ["2001:db8::1/64"]},
                {"name": "ether2", "kind": "ether", "ipv4": ["10.0.9.1/24"]},
                {"name": "vlan10", "kind": "vlan", "vlan": 10, "parent": "bridge1", "ipv4": []},
                {"name": "gone", "kind": "ether", "ipv6": ["2001:db8:9::1/64"]},
            ]),
        );
        // An agent that serves IPv4 alone, and the VLANs of ports.
        let agents = json!([
            {"name": "ether1", "kind": "ethernetCsmacd", "vlan": 1, "ipv4": ["10.0.0.1/24"], "ipv6": []},
            {"name": "ether2", "kind": "ethernetCsmacd", "vlan": null, "ipv4": [], "ipv6": []},
            {"name": "vlan10", "kind": "l2vlan", "vlan": null, "ipv4": [], "ipv6": []},
        ]);
        let expected = json!([
            {"name": "ether1", "kind": "ethernetCsmacd", "vlan": 1, "ipv4": ["10.0.0.1/24"], "ipv6": ["2001:db8::1/64"]},
            // It lists addresses, and none of this one: it has none now.
            {"name": "ether2", "kind": "ethernetCsmacd", "vlan": null, "ipv4": [], "ipv6": []},
            {"name": "vlan10", "kind": "l2vlan", "vlan": 10, "parent": "bridge1", "ipv4": [], "ipv6": []},
        ]);
        let of_the_line = [
            kept("ipv6", "cli", 1_000, &["ether1"]),
            kept("parent", "cli", 1_000, &["vlan10"]),
            kept("vlan", "cli", 1_000, &["vlan10"]),
        ];
        let first = after(&line, "snmp", 2_000, agents.clone());
        assert_eq!(json!(first.rows), expected);
        assert_eq!(first.kept, of_the_line);
        // And a round later, when it is the agent's own document before it.
        let second = after(&first, "snmp", 3_000, agents);
        assert_eq!(json!(second.rows), expected);
        assert_eq!(second.kept, of_the_line, "as old as they are");

        // The command line again, which has no address on ether1 any more.
        let line = after(
            &second,
            "cli",
            4_000,
            json!([{"name": "ether1", "kind": "ether", "ipv4": ["10.0.0.1/24"]}]),
        );
        assert_eq!(line.rows[0].get("ipv6"), None);
        assert_eq!(line.kept, [kept("vlan", "snmp", 3_000, &["ether1"])]);
    }

    #[test]
    fn nothing_is_kept_of_a_state_or_of_another_thing_of_the_same_name() {
        let before = stored(
            Kind::Interfaces,
            "cli",
            1_000,
            json!([
                {"name": "a", "oper_up": true, "speed_bps": 1_000, "duplex": "full", "mtu": 1500},
                {"name": "b", "mac": "02:00:00:00:00:01", "parent": "x"},
                {"name": "c", "mode": "access", "vlan": 20},
                {"name": "twice", "parent": "x"},
                {"name": "twice", "parent": "y"},
            ]),
        );
        let next = json!([
            {"name": "a", "oper_up": null, "speed_bps": null, "duplex": ""},
            {"name": "b", "mac": "02:00:00:00:00:02"},
            {"name": "c", "mode": "trunk", "vlan": null},
            {"name": "twice"},
        ]);
        let after = after(&before, "snmp", 2_000, next.clone());
        assert_eq!(after.kept, [kept("mtu", "cli", 1_000, &["a"])]);
        assert_eq!(after.rows[1..], next.as_array().unwrap()[1..]);
        assert_eq!(after.rows[0]["speed_bps"], Value::Null);
    }

    #[test]
    fn a_version_is_kept_until_the_device_has_been_started_again() {
        let before = stored(
            Kind::Facts,
            "cli",
            600_000,
            json!([{"hostname": "r", "model": "RB5009", "serial": "S1", "os_version": "7.16.2"}]),
        );
        let agent = |up: u64| json!([{"hostname": "r", "model": "", "serial": "", "os_version": "", "uptime_s": up}]);
        let running = after(&before, "snmp", 900_000, agent(900));
        assert_eq!(running.rows[0]["os_version"], "7.16.2");
        assert_eq!(running.kept.len(), 3);
        assert_eq!(running.kept[0], kept("model", "cli", 600_000, &[]));
        // Five minutes ago it ran what was read ten minutes ago; now it has
        // been up for one.
        let restarted = after(&running, "snmp", 1_200_000, agent(60));
        assert_eq!(restarted.rows[0]["os_version"], "");
        assert_eq!(restarted.rows[0]["serial"], "S1");
        // A box with a number of its own is another one.
        let other = json!([{"hostname": "r", "serial": "S2"}]);
        assert_eq!(after(&running, "snmp", 1_200_000, other).kept, []);
    }
}
