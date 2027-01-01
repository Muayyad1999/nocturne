# nocturne-ipam — working notes

Spec: `docs/dev/features/ipam.md` (conventions: `docs/dev/features/README.md`).

Build / test (shared target directory, always scoped to this crate):

```bash
export CARGO_TARGET_DIR=/home/user/.cache/nocturne-target/main
cargo test -p nocturne-ipam
cargo clippy -p nocturne-ipam --all-targets -- -D warnings
cargo fmt -p nocturne-ipam
# the measurements, printed by the test itself:
cargo test --release -p nocturne-ipam --test performance -- --nocapture
```

## Status: complete

```
src/model.rs       the record types, the observation type, the result types, the settings
src/net.rs         the numeric form of what `nocturne-tools` returns (keys, host ranges, counts)
src/db.rs          two tables: `ipam_address` (records) and `ipam_observation` (the newest evidence)
src/holders.rs     two more: who had an address from when until when, and when each router was read
src/clock.rs       whether this computer's clock can be believed, and what nobody decides while it cannot
src/history.rs     `ipam.address.history`: the stays as an answer to a person's question
src/identity.rs    a MAC's maker, its name, and the port it is on (`locate.host`, by name)
src/taken.rs       what stored configurations speak for although nothing answers on it
src/labs.rs        what labs are called, and what goes when one is deleted
src/prefixes.rs    the tree, utilisation, free runs, free child space, save/delete, splits
src/addresses.rs   `compose` (the one place a record and its evidence meet), the grid, next free
src/collected.rs   collected interfaces and ARP tables -> observations, with per-device coverage
src/conflicts.rs   duplicate address, overlap, outside its prefix, gateway; putting one aside
src/alerts.rs      the one alert for an address with two holders
src/reread.rs      `ipam.reread`: ask the devices, then `sync`, as a job that says who answered
src/sync.rs        sync (evidence only), reconcile (reports, decides nothing), learn (preview first)
src/vlans.rs       VLAN records merged with what the devices report, per device name
src/portability.rs CSV import (preview then commit) and export
src/api.rs         the 28 methods, the `ipam.changed` event, the debounced watcher
tests/common/mod.rs      a real campus: the simulator's devices, collected through the real profile
tests/common/network.rs  routers whose tables were read at a time the test chooses
tests/rpc.rs         the surface and its failure modes (15)
tests/arithmetic.rs  /31, /32, /30, /126, /127, /64, /0, splits, VLSM, next free (5)
tests/reconcile.rs   reconciliation against genuinely configured devices (20)
tests/holders.rs     hand-overs, quarrels, gaps, a wrong clock, who had it when, the alert, putting aside (32)
tests/clock.rs       an empty battery, an hour back, a year ahead, confirmed and taken back (7)
tests/taken.rs       HSRP, shut interfaces, pools, translations, reserving several, all at once, gone labs (16)
tests/reread.rs      devices that answer, that do not, and that are not asked (7)
tests/performance.rs 50,000 addresses in 200 prefixes, and the holders of a year, timed (2)
ui/src/api/types/ipam.ts
```

88 unit tests and 104 through `App::rpc`; no `unsafe`.

## The one distinction

A **record** is what a person wrote (`ipam_address`, the `ipam_prefixes` and `ipam_vlans`
documents). An **observation** is what a device said (`ipam_observation`: device, interface,
`collected_at`, `first_seen`, `last_seen`, `current`). They are separate tables, separate types
and separate fields on the wire; `addresses::compose` is the only place they meet, and it keeps
`documented`, `observed`, `observations[]` and `disagreements[]` so no screen has to guess.

* `ipam.sync` writes **evidence only**. The one record it creates is a prefix with
  `source: discovered`, which says in itself that nobody has confirmed it.
* `ipam.reread` is the only call that has a device asked. It goes through the core's collection
  like every other read, and works the tables through afterwards.
* `ipam.reconcile` **reports** and writes nothing. Its `refused` field lists, in words, the
  decisions it will not make.
* `ipam.learn` is the only call that turns evidence into records, and `dry_run` defaults to
  `true`.

What a **configuration** says is a third thing and is kept apart as well: a claim (`Taken`) is
neither a record nor a sighting. It makes an address `taken`, never `active`.

The automatic sync after `collect.updated` is debounced by `sync_delay_ms` (1.5 s) and can be
turned off with `sync_on_collect`; both are settings so the tests can drive it, which is also why
the reconciliation tests disable it and one test turns it back on to check it works. Two syncs
never run at once: the second waits, and then finds the work done.

## Decisions

- **Own tables, not documents.** A campus has a quarter of a million addresses: a prefix's
  addresses are a `BETWEEN` on `(scope, family, ip_key)` where `ip_key` is fixed-width hex, so
  SQLite's string order *is* address order and a range is one index scan. Prefixes and VLANs stay
  documents — there are thousands, not millions, and the tree is built in memory anyway.
- **Namespaces.** `scope` is `""` for production and `lab:<lab id>` for a lab, from
  the core's `Device::network`; a lab prefix carries it as its `site`.
  Nothing in a lab can be counted towards a production prefix, which the tests check. A production
  `site` is only a filter — containment is containment, so a branch's /24 still nests inside the
  estate-wide /8.
- **`free` is "not seen".** `Status::Free` means no record and nothing has ever answered. Every
  answer that rests on absence carries its coverage: `ipam.prefix.get` has `coverage` and a
  `note`, `ipam.next_address` has `basis` and a breakdown of what it skipped, `ipam.reconcile`
  has `coverage` and, per unobserved address, `had_coverage` — "nobody looked" and "nothing is
  there" are different sentences.
- **An interface table is authoritative, an ARP table ages.** An interface address that is no
  longer reported is *withdrawn* at the next sync (the whole kind is replaced per device, keeping
  `first_seen`); an ARP sighting that leaves the table keeps its `last_seen`, stops being
  `current`, and is forgotten once it is older than `arp_stale_days`. A device that was never
  collected has nothing replaced: a failed read is not an empty table.
- **An ARP row says when the host last answered, not only when the table was read** (`answered_at`,
  from the row's own age). Every "since when" and "until when" uses it.
- **A holder is a stay, not a row that is overwritten.** One row a router, address and MAC, from the
  first reading that had it to the last. Two tables, because "nobody had it" and "nobody was
  looking" are different answers: `ipam_holder` has the stays, `ipam_look` the readings of each
  router as merged runs. An entry that is still in the newest table is written once and not
  touched again, whatever the interval: a quiet network costs nothing.
- **What an older version kept is carried over and says so.** It had one "first seen" for an
  address, whoever held it. That time becomes a span before the history begins (`before`), and
  nobody is named for it.
- **A conflict of holders is a change back.** A before *and* after B within the window (60 minutes),
  or two at once in one reading of two routers that agree on nobody. One hand-over is news, not a
  conflict. It is over when the table has shown one holder for the window, or for four hours where
  the table is read rarely.
- **What the neighbours remember of a shut interface is nobody.** An ARP entry with the MAC of an
  interface that has been shut down since is marked `left_over`: the table is right about the past.
- **Entered twice takes more than a serial number.** The same base MAC as well or, where one of the
  two told none, the same model and host name (`identity::Nameplate::is_same`): boxes with one
  made-up serial number exist, and calling two of them one hides an outage. `conflicts::Same` maps
  the entries of a device to one of them, and everything that asks "who" goes through it. Only the
  devices of an address that looks disputed are looked up.
- **A MAC that answers for a crowd is nobody's.** From sixteen addresses on in one router's table it
  is a router or a firewall answering for others (proxy ARP), managed or not, and no second holder.
- **"Nobody" is said only when it is known.** Who came since a reading that did not have them
  (`absent_at`) may have come at any time in between, a phone with a made-up MAC may have been
  struck off, and further back nothing is kept: those answers are `changing` and `not_kept`.
- **Taken is read from the grammar.** `taken.rs` knows line forms (`standby N ip`, `vrrp N ip`,
  `glbp N ip`, `default-router`, `ip nat pool`, `/interface vrrp` with its address, …) of the two
  configuration grammars a profile can name, and never a make of device. A device without a stored
  configuration is named in the answer (`not_read`), because one of its addresses may be offered.
  The addresses a device has itself are claimed too (`configured`): an interface table read over
  SNMP may lack them. The claim goes with the next configuration, and is left out while the table
  shows the address.
- **DHCP leases are not read, and that is said.** A network a stored configuration hands out
  addresses in (`ipam_served`) stands beside the free addresses as `dhcp_not_read`.
- **What a deleted lab leaves behind goes with it,** at the event and at the next start, and only
  when `labs.list` says the lab is not there: no answer is no permission to delete. A lab's name is
  noted while there is somebody to ask.
- **Whoever speaks first speaks.** A duplicate raises one alert, 20 s after it opened, unless
  Insights has a finding about the same address by then.
- **Adoption instead of a duplicate.** Documenting a block a sync discovered updates that record
  and makes it `manual` (`adopted: true` in the result) rather than refusing as a duplicate. The
  `discovered_from` note is kept as provenance and is never refreshed again, because a sync only
  refreshes prefixes whose `source` is still `discovered`.
- **Conflicts are findings.** Nothing is ever resolved by picking a side, and putting one aside
  (`ipam.conflict.dismiss`) hides it, for those parties and until a day, without deciding anything:
  a third holder brings it back. The well-known HSRP/VRRP/GLBP virtual MAC ranges are recognised
  and excluded. `gateway_mismatch` is only raised where something *is* configured in the prefix —
  claiming a mismatch in a block nobody has read would be inventing a fault.
- **An interface mask that disagrees with its prefix** (`/25` configured inside a documented
  `/24`) is reported by `ipam.reconcile` as `mask_mismatches`, not as a `Conflict`: the contract
  fixes the four conflict kinds and the UI switches on them.
- **A reservation never writes over anything.** An address that already has a record, that a
  device has configured or has answered on, or that a configuration speaks for is a `conflict` error
  naming who has it, with the sightings in `details`. Several are reserved side by side in one
  transaction, or not at all.
- **A refusal names its field** (`details.field`), so that a form can say it where it was typed.
- **Lists scale.** A whole prefix tree is two queries per namespace, not two per row: the record
  and sighting keys are read once and each row's range is found by binary search
  (`prefixes::Bulk`). A search composes its rows from two batched queries. Both were written after
  the 50,000-address test showed half-second answers.
- **No records are invented from text.** An interface address with no mask yields an observation
  with `prefix_len: None` and no prefix is discovered from it; `/32` would have been a guess.
  Link-local, loopback and unspecified addresses are skipped and counted in `skipped_addresses`.

## How the tests get their evidence

`tests/common/mod.rs` builds `nocturne_netsim::demo_campus()` — the reference campus: an edge
router with NAT, two layer-3 distribution switches with SVIs, HSRP, OSPF and DHCP, three access
switches, and hosts that really take leases — lets it settle, and then puts each device in the
inventory with the real `cisco_ios` profile. Each collection takes what the simulated device
prints for `show interfaces`, `show ip arp`, `show vlan` and `show version` and runs it through
the real collectors and ntc-templates. So the "collected" rows the reconciliation tests read are
what a device said about itself, and `Campus::configure` changes a device through its own CLI
(a duplicate address, a /25 mask, a loopback that goes away) and reads it again.

A question about 04:32 needs a table of 04:32, which a live campus cannot give. Those tests
(`tests/common/network.rs`) store the tables themselves, as a collection does, with a time they
choose; nothing below the tables is replaced.

`nocturne-netsim` is an engine, so this breaks no layering rule; it is a dev-dependency only.

## Measurements in this workspace

50,000 address records in 200 prefixes under one /16, 5,000 of them also seen in ARP, debug
build on a shared machine:

| call | time |
|---|---|
| `ipam.prefixes` (201 rows, utilisation each) | 43 ms |
| `ipam.search` by host name / partial address / MAC | 12 / 57 / 13 ms |
| `ipam.prefix.get` (a /24 grid of 254 rows) | 9 ms |
| `ipam.next_address` | 4 ms |
| `ipam.summary` | 88 ms |

Before the two batching changes above the same calls were 65 / 515 / 789 / 517 / 4 / 495 ms.

## Wants from the core

* `collect::Stored` has no per-row timestamp, so an observation's `collected_at` is the time of
  the whole table. An ARP entry's own age is read from the text of its `age` column where that is a
  number of minutes or a clock; a profile that normalised it would save the guessing.
* A collection does not say whether a device type has a command for a kind before it is asked;
  `reread.rs` looks at the profile's steps itself to know whom not to ask.
* Nothing in the core says a device's interface addresses were read but came back empty versus the
  device having none — `Snapshot` says it per run, but it is not persisted, so coverage here is
  "the table was read at T and carried no address".
* A simulated device can only be reached as a lab device (`Transport::Sim` requires a `LabRef`),
  so every test that collects real output works in the `lab:` namespace. Production-namespace
  behaviour is covered by records and by unit tests.
* `nocturne-netsim` sends no gratuitous ARP: after an address has moved in a lab, its routers go on
  naming the old holder until their entry is cleared or runs out. A real host announces itself.
* `nocturne_tools::subnet` is string-in, string-out (its `ip` module is `pub(crate)`), so
  `net.rs` converts canonical output to numbers for the hot paths. Its tests check every edge
  against `subnet::info` so the two cannot drift.
