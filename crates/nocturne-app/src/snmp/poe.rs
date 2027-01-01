//! Power over Ethernet: which port gives power, how much, and out of what.
//!
//! POWER-ETHERNET-MIB says of every port whether it may give power and does,
//! and of the supply how many watts it has left. What one port draws is in
//! the makers' own tables, which a profile describes (`snmp.poe`). Both are
//! read, and a figure neither of them gives is unknown: a switch that does
//! not measure is not a switch whose cameras draw nothing.
//!
//! The standard table numbers its ports by group, and what the numbers mean
//! is the maker's affair. Somebody is going to switch one of these ports off
//! and on again to restart what hangs on it, so a port is tied to an
//! interface on evidence or not at all ([`place`]).

use std::collections::{BTreeMap, BTreeSet};

use nocturne_drivers::model::{PoeBudget, PoePort, PoeRow};
use nocturne_drivers::profile::{
    SnmpEntry, SnmpPoe, SnmpPoeRows, SnmpPoeState, SnmpPoeSupply, SnmpPoeWord,
};
use nocturne_snmp::{Oid, Value, WalkedRow, oids};

use super::ask::{Asked, Row, Trouble};
use super::interfaces::{Interface, Interfaces};
use super::{Answer, Reader, session, text};

const MOST_PORTS: usize = 16_384;
const MOST_SUPPLIES: usize = 1_024;
/// `entAliasMappingTable` has a row for every logical thing in a chassis.
const MOST_ALIASES: usize = 65_536;

/// A port as a table of ports numbers it: the group, where it says one, and
/// the port in it.
type Number = (Option<u32>, u32);

/// What a row about a port says it is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum At {
    Port(Number),
    /// An ifIndex.
    Interface(u32),
}

/// What one table says of one port.
#[derive(Clone, Debug, Default, PartialEq)]
struct Said {
    /// It cannot give power at all.
    never: bool,
    enabled: Option<bool>,
    delivering: Option<bool>,
    fault: &'static str,
    class: Option<u32>,
    drawn_w: Option<f64>,
    allotted_w: Option<f64>,
    /// Where the standard table says it, which is the one that is written to.
    row: Option<PoeRow>,
}

impl Said {
    fn word(&mut self, word: SnmpPoeWord) {
        let (enabled, delivering, fault) = word.says();
        self.never |= word == SnmpPoeWord::None;
        self.enabled = self.enabled.or(enabled);
        self.delivering = self.delivering.or(delivering);
        if self.fault.is_empty() {
            self.fault = fault;
        }
    }

    /// What `other` says of what nothing was said of yet.
    fn and(&mut self, other: Said) {
        self.never |= other.never;
        self.enabled = self.enabled.or(other.enabled);
        self.delivering = self.delivering.or(other.delivering);
        if self.fault.is_empty() {
            self.fault = other.fault;
        }
        self.class = self.class.or(other.class);
        self.drawn_w = self.drawn_w.or(other.drawn_w);
        self.allotted_w = self.allotted_w.or(other.allotted_w);
        self.row = self.row.or(other.row);
    }

    /// The row of an interface, with what the figures cannot mean left out.
    fn of(self, interface: &str, group: Option<u32>) -> PoePort {
        // Watts that flow say that power is given, where no column does.
        let flows = self.drawn_w.is_some_and(|watts| watts > 0.0);
        let delivering = self.delivering.or(flows.then_some(true));
        let given = delivering == Some(true);
        PoePort {
            interface: interface.to_string(),
            enabled: self.enabled.or(given.then_some(true)),
            delivering,
            // An agent has a class for every port, and for one that powers
            // nothing it is the default and not somebody's.
            class: self.class.filter(|_| given),
            // What is powered must draw some current or its power is cut
            // (IEEE 802.3af): nought there is an agent that does not measure.
            drawn_w: self.drawn_w.filter(|watts| !given || *watts > 0.0),
            allotted_w: self.allotted_w.filter(|watts| !given || *watts > 0.0),
            group: group.map(|group| group.to_string()).unwrap_or_default(),
            // Power that flows is not refused, whatever was wrong before.
            fault: if given {
                String::new()
            } else {
                self.fault.to_string()
            },
            row: self.row,
        }
    }
}

impl Reader {
    /// The ports that can give power. `None` when the agent has no table of
    /// them.
    pub async fn poe(&mut self) -> Answer<Vec<PoePort>> {
        let standard = self
            .agent
            .table(
                [
                    oids::PETH_PSE_PORT_ADMIN_ENABLE,
                    oids::PETH_PSE_PORT_DETECTION_STATUS,
                    oids::PETH_PSE_PORT_POWER_CLASSIFICATIONS,
                ],
                MOST_PORTS,
            )
            .await?;
        // The makers' come first: they say why a port gives no power where
        // the standard only says that it does not.
        let mut rows: Vec<(At, Said)> = Vec::new();
        let mut entities: BTreeMap<Number, u32> = BTreeMap::new();
        let mut by_interface = false;
        for table in self.makers_tables(of_ports).await? {
            let read = self.ports_of(&table).await?;
            by_interface |= table.rows == SnmpPoeRows::IfIndex && !read.is_empty();
            for (at, said, entity) in read {
                if let (At::Port(number), Some(entity)) = (at, entity) {
                    entities.insert(number, entity);
                }
                rows.push((at, said));
            }
        }
        rows.extend(standard.iter().filter_map(|row| {
            let (group, port) = numbered(&row.index)?;
            let mut said = standard_port(row);
            said.row = group.map(|group| PoeRow { group, port });
            Some((At::Port((group, port)), said))
        }));
        if rows.is_empty() {
            return Ok(None);
        }

        let numbers: BTreeSet<Number> = rows
            .iter()
            .filter_map(|(at, _)| match at {
                At::Port(number) => Some(*number),
                At::Interface(_) => None,
            })
            .collect();
        let placed = self.places(&numbers, &entities).await?;
        let mut ports: BTreeMap<u32, (Option<u32>, Said)> = BTreeMap::new();
        let mut nowhere: BTreeSet<Number> = BTreeSet::new();
        for (at, said) in rows {
            let (index, group) = match at {
                At::Port(number) => match placed.get(&number) {
                    Some(index) => (*index, number.0),
                    None => {
                        nowhere.insert(number);
                        continue;
                    }
                },
                At::Interface(index) if self.interfaces.get(index).is_some() => (index, None),
                At::Interface(index) => {
                    nowhere.insert((None, index));
                    continue;
                }
            };
            let port = ports.entry(index).or_default();
            port.0 = port.0.or(group);
            port.1.and(said);
        }
        // A table that names its interfaces says it all by itself: what the
        // other one has no place for is the same ports once more.
        let lost = nowhere.len();
        if ports.is_empty() && lost > 0 {
            return Err(Trouble::Bad(format!(
                "the agent says of {lost} ports what power they give, and nothing it says ties one of them to an interface"
            )));
        }
        if lost > 0 && !by_interface {
            self.missing(format!(
                "{} left out, because nothing the agent says ties it to an interface",
                text::there_are(lost, "power port")
            ));
        }
        Ok(Some(
            ports
                .into_iter()
                .filter(|(_, (_, said))| !said.never)
                .filter_map(|(index, (group, said))| {
                    Some(said.of(self.interfaces.name(index)?, group))
                })
                .collect(),
        ))
    }

    /// The supplies the ports are fed from. `None` when the agent has no
    /// table of them.
    pub async fn poe_budget(&mut self) -> Answer<Vec<PoeBudget>> {
        let mut supplies: BTreeMap<Option<u32>, Supply> = BTreeMap::new();
        for table in self.makers_tables(of_supply).await? {
            for (list, entries) in table.supply.iter().flat_map(SnmpPoeSupply::lists) {
                for (group, watts) in self.watts_of(entries).await? {
                    let supply = supplies.entry(group).or_default();
                    let slot = match list {
                        "capacity_w" => &mut supply.capacity_w,
                        "allotted_w" => &mut supply.allotted_w,
                        _ => &mut supply.drawn_w,
                    };
                    *slot = slot.or(Some(watts));
                }
            }
        }
        for row in self
            .agent
            .table(
                [
                    oids::PETH_MAIN_PSE_POWER,
                    oids::PETH_MAIN_PSE_OPER_STATUS,
                    oids::PETH_MAIN_PSE_CONSUMPTION_POWER,
                ],
                MOST_SUPPLIES,
            )
            .await?
        {
            let Some(group) = row.one() else { continue };
            let supply = supplies.entry(Some(group)).or_default();
            // No supply gives nothing at all: that is one not looked at yet.
            let capacity = row.number(0).filter(|watts| *watts > 0).map(f64::from);
            supply.capacity_w = supply.capacity_w.or(capacity);
            supply.drawn_w = supply.drawn_w.or(row.number(2).map(f64::from));
            supply.state = match row.number(1) {
                Some(1) => "on",
                Some(2) => "off",
                Some(3) => "faulty",
                _ => "",
            };
        }
        supplies.retain(|_, supply| *supply != Supply::default());
        // An object by itself is about the one supply there is, whichever
        // number the other table gives that.
        if supplies.len() == 2
            && let Some(unnumbered) = supplies.remove(&None)
            && let Some(only) = supplies.values_mut().next()
        {
            only.capacity_w = unnumbered.capacity_w.or(only.capacity_w);
            only.allotted_w = unnumbered.allotted_w.or(only.allotted_w);
            only.drawn_w = unnumbered.drawn_w.or(only.drawn_w);
        }
        if supplies.is_empty() {
            return Ok(None);
        }
        let mut budgets = Vec::with_capacity(supplies.len());
        for (group, mut supply) in supplies {
            // Twice what a supply can give is not drawn from it. Agents that
            // say so count in something else than watts.
            if let (Some(capacity), Some(drawn)) = (supply.capacity_w, supply.drawn_w)
                && drawn > capacity * 2.0
            {
                self.missing(format!(
                    "the agent says that {drawn} W are drawn from a supply of {capacity} W, which cannot be, so what is drawn is left out"
                ));
                supply.drawn_w = None;
            }
            budgets.push(PoeBudget {
                group: group.map(|group| group.to_string()).unwrap_or_default(),
                capacity_w: supply.capacity_w,
                allotted_w: supply.allotted_w,
                drawn_w: supply.drawn_w,
                state: supply.state.to_string(),
            });
        }
        Ok(Some(budgets))
    }

    /// The profile's tables that this agent has any of `columns` of. What a
    /// profile lists for makes nobody knows is mostly not there, and is not
    /// asked for one table at a time.
    async fn makers_tables(&mut self, columns: fn(&SnmpPoe) -> Vec<Oid>) -> Asked<Vec<SnmpPoe>> {
        let tables = self.spec.poe.clone();
        let wanted: Vec<(usize, Oid)> = tables
            .iter()
            .enumerate()
            .flat_map(|(at, table)| columns(table).into_iter().map(move |oid| (at, oid)))
            .collect();
        let (of, wanted): (Vec<usize>, Vec<Oid>) = wanted.into_iter().unzip();
        let have = self.agent.have_rows(&wanted).await?;
        let there: BTreeSet<usize> = of
            .into_iter()
            .zip(have)
            .filter_map(|(at, have)| have.then_some(at))
            .collect();
        Ok(tables
            .into_iter()
            .enumerate()
            .filter_map(|(at, table)| there.contains(&at).then_some(table))
            .collect())
    }

    /// What a maker's table says of each port, and the `entPhysicalIndex` of
    /// the port where it has that.
    async fn ports_of(&mut self, table: &SnmpPoe) -> Asked<Vec<(At, Said, Option<u32>)>> {
        let mut columns = of_ports(table);
        columns.extend(table.entity.as_deref().map(session::oid));
        let rows = self.agent.columns(&columns, MOST_PORTS).await?;
        Ok(rows
            .iter()
            .filter_map(|row| {
                let at = match table.rows {
                    SnmpPoeRows::Port => At::Port(numbered(&row.index)?),
                    SnmpPoeRows::IfIndex => At::Interface(*row.index.last()?),
                };
                let (said, entity) = makers_port(table, row);
                Some((at, said, entity))
            })
            .collect())
    }

    /// Watts by group: of the first entry that has any for the group.
    async fn watts_of(&mut self, entries: &[SnmpEntry]) -> Asked<BTreeMap<Option<u32>, f64>> {
        let mut found = BTreeMap::new();
        for entry in entries {
            let Some(target) = entry.target() else {
                continue;
            };
            if !entry.is_column() {
                let [value] = self.agent.get([target]).await?;
                if let Some(watts) = value.as_ref().and_then(|value| figure(entry, value)) {
                    found.entry(None).or_insert(watts);
                }
                continue;
            }
            for row in self
                .agent
                .columns(&[session::oid(target)], MOST_SUPPLIES)
                .await?
            {
                if let Some(watts) = row
                    .cells
                    .first()
                    .and_then(Option::as_ref)
                    .and_then(|value| figure(entry, value))
                {
                    found.entry(row.index.last().copied()).or_insert(watts);
                }
            }
        }
        Ok(found)
    }

    /// The interface of each of `numbers` that can be told.
    async fn places(
        &mut self,
        numbers: &BTreeSet<Number>,
        entities: &BTreeMap<Number, u32>,
    ) -> Asked<BTreeMap<Number, u32>> {
        if numbers.is_empty() {
            return Ok(BTreeMap::new());
        }
        let mut placed = BTreeMap::new();
        if !entities.is_empty() {
            let aliases = self.interfaces_by_entity().await?;
            placed = entities
                .iter()
                .filter_map(|(number, entity)| Some((*number, *aliases.get(entity)?)))
                .collect();
            keep_apart(&mut placed);
        }
        let left: BTreeSet<Number> = numbers
            .iter()
            .filter(|number| !placed.contains_key(number))
            .copied()
            .collect();
        if !left.is_empty() {
            let base = self.ports(None).await?.sound_base(&self.interfaces);
            placed.extend(place(&left, &base, &self.interfaces));
            // Two ports of one numbering are two ports. A maker's table that
            // counts them without groups beside the standard one, which has
            // groups, is about the same ports once more.
            let (mut grouped, mut plain): (BTreeMap<_, _>, BTreeMap<_, _>) = placed
                .into_iter()
                .partition(|((group, _), _)| group.is_some());
            keep_apart(&mut grouped);
            keep_apart(&mut plain);
            placed = grouped;
            placed.extend(plain);
        }
        Ok(placed)
    }

    /// `entAliasMappingIdentifier`: the ifIndex of each physical entity that
    /// is an interface.
    async fn interfaces_by_entity(&mut self) -> Asked<BTreeMap<u32, u32>> {
        let if_index = session::oid(oids::IF_INDEX);
        Ok(self
            .agent
            .table([oids::ENT_ALIAS_MAPPING_IDENTIFIER], MOST_ALIASES)
            .await?
            .iter()
            .filter_map(|row| {
                let index = match row.cells[0].as_ref()?.as_oid()?.suffix(&if_index)? {
                    [index] => *index,
                    _ => return None,
                };
                self.interfaces.get(index)?;
                Some((*row.index.first()?, index))
            })
            .collect())
    }
}

/// What is known of one supply.
#[derive(Clone, Debug, Default, PartialEq)]
struct Supply {
    capacity_w: Option<f64>,
    allotted_w: Option<f64>,
    drawn_w: Option<f64>,
    state: &'static str,
}

/// The columns that say something of a port: the states, and then the
/// figures in the order of [`SnmpPoe::lists`].
fn of_ports(table: &SnmpPoe) -> Vec<Oid> {
    let states = table.state.iter().map(|state| state.oid.as_str());
    let figures = table.lists().into_iter().flat_map(|(_, entries)| entries);
    states
        .chain(figures.filter_map(SnmpEntry::target))
        .map(session::oid)
        .collect()
}

/// The columns about supplies. An object by itself (`….0`) is given as the
/// column it is the only row of.
fn of_supply(table: &SnmpPoe) -> Vec<Oid> {
    let supply = table.supply.iter().flat_map(SnmpPoeSupply::lists);
    supply
        .flat_map(|(_, entries)| entries)
        .filter_map(SnmpEntry::target)
        .map(|oid| session::oid(oid.strip_suffix(".0").unwrap_or(oid)))
        .collect()
}

/// `group.port`, or a port by itself.
fn numbered(index: &[u32]) -> Option<Number> {
    match index {
        [group, port] => Some((Some(*group), *port)),
        [port] => Some((None, *port)),
        _ => None,
    }
}

/// A row of `pethPsePortTable`: may it, does it, for what class.
fn standard_port(row: &Row<3>) -> Said {
    let mut said = Said::default();
    // The first column is what somebody has configured, and comes first; the
    // second is what came of it.
    let words = [
        match row.number(0) {
            Some(1) => Some(SnmpPoeWord::Enabled),
            Some(2) => Some(SnmpPoeWord::Disabled),
            _ => None,
        },
        match row.number(1) {
            Some(1) => Some(SnmpPoeWord::Disabled),
            Some(2) => Some(SnmpPoeWord::Idle),
            Some(3) => Some(SnmpPoeWord::Delivering),
            // fault, otherFault
            Some(4 | 6) => Some(SnmpPoeWord::Fault),
            // A test somebody is running says nothing of what is on the port.
            _ => None,
        },
    ];
    for word in words.into_iter().flatten() {
        said.word(word);
    }
    // class0(1), class1(2), …
    said.class = row
        .number(2)
        .and_then(|value| value.checked_sub(1))
        .filter(|class| *class <= 8);
    said
}

/// A row of a maker's table: its cells are those of [`of_ports`], and the
/// `entPhysicalIndex` last.
fn makers_port(table: &SnmpPoe, row: &WalkedRow) -> (Said, Option<u32>) {
    let mut cells = row.cells.iter();
    let mut said = Said::default();
    for state in &table.state {
        let Some(Some(value)) = cells.next() else {
            continue;
        };
        for word in words(state, value) {
            said.word(word);
        }
    }
    let mut first_of = |entries: &[SnmpEntry]| {
        let mut found = None;
        for entry in entries {
            // Every entry has a cell, whichever of them is the one.
            if let Some(Some(value)) = cells.next() {
                found = found.or_else(|| figure(entry, value));
            }
        }
        found
    };
    said.class = first_of(&table.class)
        .filter(|class| (0.0..=8.0).contains(class) && class.fract() == 0.0)
        .map(|class| class as u32);
    said.drawn_w = first_of(&table.drawn_w);
    said.allotted_w = first_of(&table.allotted_w);
    let entity = cells
        .next()
        .and_then(Option::as_ref)
        .and_then(Value::as_u64)
        .and_then(|entity| u32::try_from(entity).ok())
        .filter(|entity| *entity != 0);
    (said, entity)
}

/// What a column says of a port, in the profile's words.
fn words(state: &SnmpPoeState, value: &Value) -> Vec<SnmpPoeWord> {
    if !state.bits.is_empty() {
        let octets = value.as_bytes().unwrap_or_default();
        return state
            .bits
            .iter()
            .filter(|(bit, _)| {
                octets
                    .get(usize::from(**bit / 8))
                    // BITS count from the left of the first octet.
                    .is_some_and(|octet| octet & (0x80 >> (**bit % 8)) != 0)
            })
            .map(|(_, word)| *word)
            .collect();
    }
    let Some(text) = text::plain(value) else {
        return Vec::new();
    };
    state
        .values
        .iter()
        .find(|(value, _)| value.eq_ignore_ascii_case(&text))
        .map(|(_, word)| *word)
        .into_iter()
        .collect()
}

/// A cell as the figure its entry says it is.
fn figure(entry: &SnmpEntry, value: &Value) -> Option<f64> {
    let raw = match value {
        Value::Counter32(bits) | Value::Gauge32(bits) | Value::TimeTicks(bits) if entry.signed => {
            f64::from(*bits as i32)
        }
        _ => value.as_i64()? as f64,
    };
    if entry.absent.contains(&raw) {
        return None;
    }
    // Milliwatts are the finest any agent counts in, and a tenth of 91 is
    // 9.1 and not 9.100000000000001.
    let watts = (raw * entry.scale.unwrap_or(1.0) * 1_000.0).round() / 1_000.0;
    (watts >= 0.0).then_some(watts)
}

/// Leave out interfaces that two ports of one numbering were tied to: one of
/// the two is wrong, and which is not known.
fn keep_apart(placed: &mut BTreeMap<Number, u32>) {
    let mut bearers: BTreeMap<u32, usize> = BTreeMap::new();
    for index in placed.values() {
        *bearers.entry(*index).or_default() += 1;
    }
    placed.retain(|_, index| bearers[index] == 1);
}

/// The interface of each numbered port, where what the agent says of its
/// interfaces leaves one reading of the numbers.
///
/// RFC 3621 only wants a number to be unique within its group. Agents use the
/// one on the front of the switch, the bridge port or the ifIndex:
///
/// * a port called `…2/0/7` is port 7 of group 2, as long as there is an
///   interface so called for every port of the group;
/// * `base`, the bridge's own table, says which interface a bridge port is.
///   There are switches that count their fast ports first there while the
///   names on the front start with the slow ones, so where names and bridge
///   ports say two different things neither is believed. That goes for names
///   that leave a choice too: with port 1 of eight slow ones and port 1 of
///   eight fast ones, a bridge port 1 that is neither is not the one meant;
/// * and where neither says anything, numbers that are ifIndexes are meant as
///   such if they can be nothing else: they go higher than ports are counted
///   on this switch, or there is one for every port it has. Otherwise port 1
///   may just as well be the second interface, after the one for management.
fn place(
    numbers: &BTreeSet<Number>,
    base: &BTreeMap<u32, u32>,
    interfaces: &Interfaces,
) -> BTreeMap<Number, u32> {
    // A table without groups beside one that has them numbers its ports its
    // own way, and is read by itself.
    let (plain, grouped): (BTreeSet<Number>, BTreeSet<Number>) =
        numbers.iter().partition(|(group, _)| group.is_none());
    if !plain.is_empty() && !grouped.is_empty() {
        let mut placed = place(&grouped, base, interfaces);
        placed.extend(place(&plain, base, interfaces));
        return placed;
    }
    let mut groups: BTreeMap<Option<u32>, BTreeSet<u32>> = BTreeMap::new();
    for (group, port) in numbers {
        groups.entry(*group).or_default().insert(*port);
    }
    // Neither bridge ports nor ifIndexes know groups, so they can only be
    // meant where no two groups have a port of the same number.
    let apart = numbers
        .iter()
        .map(|(_, port)| port)
        .collect::<BTreeSet<_>>()
        .len()
        == numbers.len();
    let ethernet = |index: u32| interfaces.get(index).is_some_and(Interface::is_ethernet);
    let count = interfaces.iter().filter(|(_, it)| it.is_ethernet()).count();
    let only_indexes = numbers.len() == count
        || numbers
            .iter()
            .any(|(_, port)| usize::try_from(*port).is_ok_and(|port| port > count));
    let several = groups.len() > 1;
    let mut placed = BTreeMap::new();
    for (group, ports) in &groups {
        let named = called_by_number(*group, ports, several, interfaces);
        let all = |reading: &dyn Fn(u32) -> Option<u32>| -> Option<BTreeMap<u32, u32>> {
            ports
                .iter()
                .map(|port| {
                    let index = reading(*port).filter(|index| ethernet(*index))?;
                    Some((*port, index))
                })
                .collect::<Option<BTreeMap<u32, u32>>>()
                .filter(|_| apart)
        };
        let bridged = all(&|port| base.get(&port).copied());
        let found = match (named.as_slice(), bridged) {
            ([], Some(bridged)) => Some(bridged),
            (named, Some(bridged)) => named.contains(&bridged).then_some(bridged),
            ([named], None) => Some(named.clone()),
            (_, None) => all(&Some).filter(|_| only_indexes),
        };
        placed.extend(
            found
                .into_iter()
                .flatten()
                .map(|(port, index)| ((*group, port), index)),
        );
    }
    placed
}

/// The Ethernet interfaces whose names differ in their last number only and
/// have one for every port of a group: each such set that the group's number
/// does not rule out. Not one that counts from nought, whose first port may
/// be either.
fn called_by_number(
    group: Option<u32>,
    ports: &BTreeSet<u32>,
    several: bool,
    interfaces: &Interfaces,
) -> Vec<BTreeMap<u32, u32>> {
    let mut families: BTreeMap<&str, BTreeMap<u32, u32>> = BTreeMap::new();
    for (index, interface) in interfaces.iter().filter(|(_, it)| it.is_ethernet()) {
        if let Some((family, number)) = super::bridge::numbered(&interface.name) {
            families.entry(family).or_default().insert(number, index);
        }
    }
    let mut fitting: Vec<(&str, BTreeMap<u32, u32>)> = families
        .into_iter()
        .filter(|(_, members)| !members.contains_key(&0))
        .filter_map(|(family, members)| {
            let of_the_group = ports
                .iter()
                .map(|port| Some((*port, *members.get(port)?)))
                .collect::<Option<BTreeMap<u32, u32>>>()?;
            Some((family, of_the_group))
        })
        .collect();
    if several || fitting.len() > 1 {
        fitting.retain(|(family, _)| group.is_some() && member_of(family) == group);
    }
    // One set and one group, and still not each other's: the ports of member
    // 2, whose interfaces are gone with it, are not the ones of member 1.
    fitting.retain(|(family, _)| match (group, member_of(family)) {
        (Some(group), Some(member)) => member == 0 || member == group,
        _ => true,
    });
    fitting.into_iter().map(|(_, members)| members).collect()
}

/// The number of the switch or the module that interfaces so called are in:
/// 2 of `GigabitEthernet2/0/`. The 10 of `10GE1/0/` is a speed.
fn member_of(family: &str) -> Option<u32> {
    let name = family.trim_start_matches(|c: char| c.is_ascii_digit() || c == '.');
    let name = if name.starts_with(|c: char| c.is_ascii_alphabetic()) {
        name
    } else {
        family
    };
    name.split(|c: char| !c.is_ascii_digit())
        .find(|digits| !digits.is_empty())?
        .parse()
        .ok()
}
