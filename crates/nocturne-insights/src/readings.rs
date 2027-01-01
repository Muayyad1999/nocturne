//! When what a check judged was read from the devices.
//!
//! Scans come far more often than readings: every collection of a device
//! starts one, and so does everybody who presses the button. A finding that
//! is gone is over after two *readings* that do not show it. Two scans of one
//! listing that was cut short are one look at the network, and the alert about
//! trouble that goes on would end with the second.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::catalogue;
use crate::model::Insight;
use crate::world::{DeviceData, World};

/// A document a check goes by.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    Facts,
    Interfaces,
    Neighbors,
    Vlans,
    MacTable,
    Arp,
    Routes,
    /// The running configuration, and the startup one a backup reads with it.
    Config,
}

/// When each document of each device was read.
pub(crate) type ReadAt = BTreeMap<String, BTreeMap<Source, i64>>;

pub(crate) fn of(world: &World) -> ReadAt {
    let backed_up = |data: &DeviceData| {
        world
            .backups
            .as_ref()
            .and_then(|backups| backups.get(data.id()))
            .copied()
    };
    world
        .devices
        .iter()
        .map(|data| {
            let config = data.config.as_ref().map(|config| {
                // A backup that finds the same text stores nothing new, and is
                // a reading all the same.
                config
                    .taken_at
                    .max(backed_up(data).unwrap_or(config.taken_at))
            });
            let read = [
                (Source::Facts, data.facts.as_ref().map(|read| read.at)),
                (
                    Source::Interfaces,
                    data.interfaces.as_ref().map(|read| read.at),
                ),
                (
                    Source::Neighbors,
                    data.neighbors.as_ref().map(|read| read.at),
                ),
                (Source::Vlans, data.vlans.as_ref().map(|read| read.at)),
                (
                    Source::MacTable,
                    data.mac_table.as_ref().map(|read| read.at),
                ),
                (Source::Arp, data.arp.as_ref().map(|read| read.at)),
                (Source::Routes, data.routes.as_ref().map(|read| read.at)),
                (Source::Config, config),
            ];
            let read = read
                .into_iter()
                .filter_map(|(source, at)| Some((source, at?)))
                .collect();
            (data.id().to_string(), read)
        })
        .collect()
}

/// What one scan judged a finding from. Empty where nothing that was collected
/// has a part in it: samples and log lines are about now.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct Reading(BTreeMap<String, BTreeMap<Source, i64>>);

impl Reading {
    /// `devices` are all that the finding is about: both ends of a link.
    pub fn new<'a>(
        read_at: &ReadAt,
        sources: &[Source],
        devices: impl Iterator<Item = &'a str>,
    ) -> Reading {
        let mut reading = BTreeMap::new();
        for device_id in devices {
            let read: BTreeMap<Source, i64> = read_at
                .get(device_id)
                .into_iter()
                .flatten()
                .filter(|(source, _)| sources.contains(source))
                .map(|(source, at)| (*source, *at))
                .collect();
            if !read.is_empty() {
                reading.insert(device_id.to_string(), read);
            }
        }
        Reading(reading)
    }

    /// What a finding was judged from. Of one about two devices, both: a port
    /// that was read again proves nothing while what the far one was read to be
    /// is from before.
    pub fn behind(insight: &Insight, read_at: &ReadAt) -> Reading {
        let sources = catalogue::get(&insight.check).map_or(&[][..], |check| check.judges);
        let related = insight.related.iter().map(|other| other.device_id.as_str());
        let devices = std::iter::once(insight.device_id.as_str()).chain(related);
        Reading::new(read_at, sources, devices)
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    fn at(&self, device_id: &str, source: Source) -> Option<i64> {
        self.0.get(device_id)?.get(&source).copied()
    }

    /// The documents it is made of, on whichever device.
    pub fn sources(&self) -> Vec<Source> {
        let all: BTreeSet<Source> = self.0.values().flat_map(BTreeMap::keys).copied().collect();
        all.into_iter().collect()
    }

    /// The oldest of its documents: as of when it says what it says.
    pub fn oldest(&self) -> Option<i64> {
        self.0.values().flat_map(BTreeMap::values).min().copied()
    }

    /// Every document that both went by was read again since, and there is
    /// one. A document only one of them had — neighbours that are collected
    /// from today on — says nothing about which came first.
    pub fn is_after(&self, earlier: &Reading) -> bool {
        let mut both = earlier.0.iter().flat_map(|(device_id, read)| {
            read.iter()
                .filter_map(|(source, before)| Some((*before, self.at(device_id, *source)?)))
        });
        let mut any = false;
        both.all(|(before, now)| {
            any = true;
            now > before
        }) && any
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testdata::{NOW, device, iface, neighbor, world};

    fn reading(times: &[(&str, Source, i64)]) -> Reading {
        let mut read_at = ReadAt::new();
        for (device_id, source, at) in times {
            read_at
                .entry(device_id.to_string())
                .or_default()
                .insert(*source, *at);
        }
        let sources: Vec<Source> = times.iter().map(|(_, source, _)| *source).collect();
        Reading::new(&read_at, &sources, ["a", "b"].into_iter())
    }

    #[test]
    fn a_reading_is_after_another_when_every_document_of_both_was_read_again() {
        use Source::{Config, Interfaces};
        let first = reading(&[
            ("a", Interfaces, 10),
            ("a", Config, 5),
            ("b", Interfaces, 10),
        ]);
        assert_eq!(first.oldest(), Some(5));
        assert!(!first.is_after(&first), "the same data scanned again");
        for (again, is_after) in [
            ([11, 6, 11], true),
            ([11, 5, 11], false),
            ([11, 6, 10], false),
            ([10, 6, 11], false),
        ] {
            let second = reading(&[
                ("a", Interfaces, again[0]),
                ("a", Config, again[1]),
                ("b", Interfaces, again[2]),
            ]);
            assert_eq!(second.is_after(&first), is_after, "{again:?}");
        }
        // A document that only one of them had decides nothing, and two that
        // have none in common are not one after the other.
        let more = reading(&[
            ("a", Interfaces, 11),
            ("a", Config, 6),
            ("b", Interfaces, 11),
            ("b", Config, 1),
        ]);
        assert!(more.is_after(&first));
        assert!(!reading(&[("b", Config, 99)]).is_after(&reading(&[("a", Config, 1)])));
    }

    #[test]
    fn a_backup_that_found_the_configuration_unchanged_has_read_it() {
        let data = device("a", "SW1")
            .config_at("hostname SW1\nend\n", NOW - 5_000)
            .interfaces(vec![iface("GigabitEthernet0/1")])
            .neighbors(vec![neighbor("Gi0/1", "SW2", "Gi0/2")]);
        let mut world = world(vec![data]);
        let config = |world: &World| of(world)["a"][&Source::Config];
        assert_eq!(config(&world), NOW - 5_000);
        world.backups = Some([("a".to_string(), NOW - 1_000)].into());
        assert_eq!(config(&world), NOW - 1_000);
        // The change pipeline stored it after the last backup.
        world.backups = Some([("a".to_string(), NOW - 9_000)].into());
        assert_eq!(config(&world), NOW - 5_000);
    }
}
