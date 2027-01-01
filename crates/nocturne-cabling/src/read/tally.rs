//! What a list will make, counted over the rows that are written.

use std::collections::{BTreeMap, HashMap, HashSet};

use crate::model::GearKind;
use crate::op::{CableOp, ContactOp, GearOp, Op, PortOp, Side};

use super::role::{Plain, Role};
use super::types::{Keep, NewSecrets, NewThings, Reading, RowStatus, WillMake, count};

/// So many names say what sort of things they are.
const NAMES: usize = 5;

/// The things and people that several rows need, in the order they have to be
/// made: what one of them needs itself comes first.
pub(super) fn needed(reading: &Reading, needs: &[String]) -> Vec<String> {
    let mut all: Vec<String> = Vec::new();
    for tmp in needs {
        let mut chain = vec![tmp.clone()];
        let mut at = tmp.clone();
        while let Some(next) = reading
            .shared
            .get(&at)
            .and_then(|shared| shared.needs.first())
        {
            if chain.contains(next) {
                break;
            }
            chain.push(next.clone());
            at.clone_from(next);
        }
        for tmp in chain.into_iter().rev() {
            if !all.contains(&tmp) {
                all.push(tmp);
            }
        }
    }
    all
}

pub(super) fn will_make(reading: &Reading) -> WillMake {
    let mut will = WillMake::default();
    let mut things: BTreeMap<&'static str, (GearKind, u32, Vec<String>)> = BTreeMap::new();
    let mut secrets: BTreeMap<Role, u32> = BTreeMap::new();
    let mut shared: HashSet<String> = HashSet::new();
    let mut rows_of: HashMap<String, (u32, u32)> = HashMap::new();
    let sides = |side: &Side| match side {
        Side::Many(all) => count(all.len()),
        _ => 1,
    };
    let mut counts = |op: &Op, will: &mut WillMake| match op {
        Op::Gear(GearOp::Save(save)) if save.of.is_none() => {
            let kind = save
                .set
                .text("kind")
                .and_then(GearKind::from_word)
                .unwrap_or_default();
            let (_, all, names) = things
                .entry(kind.word())
                .or_insert_with(|| (kind, 0, Vec::new()));
            *all += 1;
            if names.len() < NAMES
                && let Some(name) = save.set.text("name")
            {
                names.push(name.to_owned());
            }
        }
        Op::Contact(ContactOp::Save(save)) if save.of.is_none() => will.contacts += 1,
        Op::Cable(CableOp::Connect(connect)) => {
            will.cables += sides(&connect.a).max(sides(&connect.b));
        }
        Op::Port(PortOp::Write(write)) => will.ports += sides(&write.ports),
        _ => {}
    };
    for row in &reading.rows {
        // A place somebody still has to answer a question about is shown as
        // soon as its row can be written, not before.
        if !matches!(row.status, RowStatus::New | RowStatus::Changed) {
            continue;
        }
        for tmp in needed(reading, &row.needs) {
            let (rows, _) = rows_of.entry(tmp.clone()).or_insert((0, row.n));
            *rows += 1;
            if shared.insert(tmp.clone())
                && let Some(one) = reading.shared.get(&tmp)
            {
                counts(&one.op, &mut will);
            }
        }
        for op in row.ops.iter().chain(&row.after) {
            counts(op, &mut will);
        }
        for held in &row.held {
            let role = match &held.to {
                Keep::Vault(name) => Role::Vault(name.clone()),
                Keep::Credentials { .. } => Plain::Credentials.into(),
            };
            *secrets.entry(role).or_default() += 1;
        }
    }
    will.places = reading
        .places
        .iter()
        .filter_map(|(tmp, place)| {
            let (rows, first) = *rows_of.get(tmp)?;
            let mut place = place.clone();
            place.rows = rows;
            place.first = first;
            Some(place)
        })
        .collect();
    will.things = things
        .into_values()
        .map(|(kind, count, names)| NewThings {
            kind,
            label: kind.label(),
            count,
            names,
        })
        .collect();
    will.things
        .sort_by_key(|things| std::cmp::Reverse(things.count));
    will.secrets = secrets
        .into_iter()
        .map(|(role, count)| NewSecrets { role, count })
        .collect();
    will
}
