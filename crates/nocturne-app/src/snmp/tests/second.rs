//! The mapping written down a second time, from the other end: a switch is
//! made up first — which host is behind which port, in which VLAN — and then
//! said in the words of the MIBs, with every number the MIBs leave to the
//! agent drawn by lot. What the reader makes of it has to be the switch again.

use pretty_assertions::assert_eq;

use super::*;
use crate::testing::snmp::Announces;

/// Numbers that look drawn by lot and are the same on every run (an LCG with
/// the constants of Knuth's MMIX).
struct Lot(u64);

impl Lot {
    fn below(&mut self, limit: usize) -> usize {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        usize::try_from(self.0 >> 33).unwrap() % limit
    }

    /// `1..=count`, in any order.
    fn order(&mut self, count: u32) -> Vec<u32> {
        let mut left: Vec<u32> = (1..=count).collect();
        let mut order = Vec::new();
        while !left.is_empty() {
            let at = self.below(left.len());
            order.push(left.swap_remove(at));
        }
        order
    }
}

/// How an agent numbers its filtering databases.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Databases {
    AsTheVlans,
    Counted,
    OneForAll,
}

#[tokio::test]
async fn a_switch_made_up_and_told_in_any_numbering_is_read_back_as_it_was() {
    let setup = known_by_snmp(&switch()).await;
    for round in 0..80 {
        let mut lot = Lot(round);
        let count = u32::try_from(2 + lot.below(11)).unwrap();
        let from_nought = lot.below(2) == 0;
        let name = |port: u32| match from_nought {
            true => format!("ge-0/0/{}", port - 1),
            false => format!("Gi1/0/{port}"),
        };
        // The interfaces in the order of the front, from a number of the
        // agent's own; the bridge ports in any order at all.
        let offset = [0, 1_000_000, 10_100][lot.below(3)];
        let bridge = lot.order(count);
        let mut mib = Mib::named("SW1", "Synthetic, its numbers drawn by lot");
        for port in 1..=count {
            mib.port(offset + port, &name(port), &name(port));
        }
        let pairs: Vec<(u32, u32)> = (1..=count)
            .map(|port| (bridge[port as usize - 1], offset + port))
            .collect();
        mib.bridge(&pairs);

        // Fewer VLANs than numbers, and none of those a count would give.
        let vlans: Vec<u32> = lot.order(6).iter().map(|vlan| vlan * 100 + 7).collect();
        let databases = [
            Databases::AsTheVlans,
            Databases::Counted,
            Databases::OneForAll,
        ][lot.below(3)];
        let database = |at: usize| match databases {
            Databases::AsTheVlans => vlans[at],
            Databases::Counted => at as u32 + 1,
            Databases::OneForAll => 1,
        };
        for (at, vlan) in vlans.iter().enumerate() {
            mib.vlan_database(*vlan, database(at));
        }
        let mut hosts = Vec::new();
        for host in 0..lot.below(30) {
            let (port, at) = (lot.below(count as usize) as u32 + 1, lot.below(vlans.len()));
            let mac = format!("02:00:5e:{round:02x}:00:{host:02x}");
            mib.learned(database(at), &mac, bridge[port as usize - 1]);
            let vlan = (databases != Databases::OneForAll).then(|| u64::from(vlans[at]));
            hosts.push(entry(vlan, &mac, &name(port)));
        }
        hosts.sort();

        // LLDP-MIB numbers the ports of a bridge as the bridge does, and
        // says what each is called.
        let mut heard = Vec::new();
        for neighbour in 0..lot.below(6) {
            let port = lot.below(count as usize) as u32 + 1;
            let number = bridge[port as usize - 1];
            let (mac, who) = (
                format!("02:00:5e:{round:02x}:01:{neighbour:02x}"),
                format!("NB{neighbour}"),
            );
            let says = Announces {
                mac: &mac,
                name: &who,
                port: "eth0",
                ..Announces::default()
            };
            mib.neighbour(&[neighbour as u32 * 7, number, neighbour as u32 + 1], &says)
                .announced(number, &name(port));
            heard.push((name(port), who));
        }
        heard.sort();

        // The ports of the power table are bridge ports or, where that can
        // be told from everything else, ifIndexes.
        let by_index = offset != 0 && lot.below(2) == 0;
        for port in 1..=count {
            let number = match by_index {
                true => offset + port,
                false => bridge[port as usize - 1],
            };
            mib.powers(1, number, true, if port % 2 == 1 { 3 } else { 2 });
        }

        setup.host.show(&mib);
        let what = format!("round {round}: {databases:?}, {offset}, {from_nought}, {bridge:?}");
        setup
            .collect(json!(["mac_table", "neighbors", "poe"]))
            .await;
        assert_eq!(
            on(&setup.stored("mac_table").await["rows"]),
            hosts,
            "{what}"
        );
        let stored = setup.stored("neighbors").await;
        let mut read: Vec<(String, String)> = stored["rows"]
            .as_array()
            .unwrap_or(&Vec::new())
            .iter()
            .map(|row| {
                let text = |key: &str| row[key].as_str().unwrap().to_string();
                (text("local_interface"), text("device"))
            })
            .collect();
        read.sort();
        // Without a neighbour there is no LLDP on this switch at all, and
        // what the last one said stays.
        if !heard.is_empty() {
            assert_eq!(read, heard, "{what}");
        }

        // Power may be refused a port, and is never given to another one.
        let failed = setup.failures().await;
        let in_order = bridge.iter().copied().eq(1..=count);
        let told = by_index || from_nought || in_order;
        assert_eq!(
            failed.as_array().unwrap().is_empty(),
            told,
            "{what}: {failed}"
        );
        if told {
            let stored = setup.stored("poe").await;
            let rows = stored["rows"].as_array().unwrap();
            assert_eq!(rows.len(), count as usize, "{what}");
            for (row, port) in rows.iter().zip(1..) {
                assert_eq!(row["interface"], name(port).as_str(), "{what}");
                assert_eq!(row["delivering"], port % 2 == 1, "{what}");
            }
        }
    }
}
