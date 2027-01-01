# Feature: IP address management (`nocturne-ipam`)

The spreadsheet every network team keeps, kept by the network itself:
prefixes, addresses and VLANs, filled in from what devices report, with the
arithmetic done for you — what is free, what overlaps, what is nearly full,
who has this address, and who had it on Christmas Eve at 14:20.

Engines: `nocturne-tools` (subnet maths: read `docs/dev/spec-tools.md` —
parsing, containment, VLSM, next-free), `nocturne-drivers` (`hier::ConfigTree`
for the stored configurations), core `collect` (interfaces, arp, vlans),
`store` (configuration versions), `inventory`, `jobs`. Devices are read in one
place, `ipam.reread`, and there through the core's `collect::run`; nothing here
changes a device.

Other features are asked by name and may be absent: `locate.host` (the switch
port of a MAC), `labs.list` (what a lab is called), `insights.list`,
`alerts.raise` and `alerts.clear`.

## Four things that are kept apart

* A **record** is what a person wrote down. An **observation** is what a device
  said, with the device, the interface and the time its table was read. A
  **stay** is one MAC on one address, from when until when. A **claim** is what
  a stored configuration says about an address that never answers. No one of
  them is ever turned into another by itself.

## Model (contract)

```rust
struct Prefix { id, cidr /* canonical: network address/len, v4 or v6 */, name, description,
    site?, vlan_id?: u16, role?: lan|wan|loopback|management|p2p|dmz|guest|voice|other,
    gateway?, dhcp?: {start, end}, dns: [addr], served_by, dhcp_alert_pct?: u8, // the last three only where somebody wrote them
    tags, source: manual|discovered,
    discovered_from: [Sighting], created_at, updated_at }
struct PrefixRow { ..Prefix, parent_id?, depth, children: u32,
    usable: u64, usable_text, used: u32, reserved: u32,
    taken: u32,                                    // spoken for without a record and without answering
    free: u64,                                     // usable - used - reserved - taken
    util_pct: f32, util_known, documented, observed, child_coverage_pct,
    devices: [{device_id, device, interface, ip, prefix_len?, collected_at, lab}],
    fill?: {pct, over, says},                      // of its DHCP range, where somebody has looked
    lab: LabName? }
struct LabName { id, name?, gone }                 // `gone`: deleted, and what a person documented for it is still here
struct Address { ip, scope, prefix_id?, status: active|reserved|dhcp|taken|free|conflict,
    hostname?, description?, device_id?, interface?, mac?, vendor?,
    source: manual|interface|arp|dns,
    first_seen?, last_seen?,                       // of the holder this row shows, not of the address
    documented_at?, tags, documented, observed,
    observations: [Observation], disagreements: [Disagreement],
    holders: [Holder],                             // everybody who has it, when that is more than one
    taken: [Taken] }
struct Observation { ip, kind: interface|arp, device_id, device, interface, prefix_len?, cidr?, mac?, vendor?,
    scope, first_seen, last_seen, answered_at?, fixed?, left_over?, admin_up?, oper_up?,
    collected_at, collector, current }
struct Disagreement { field: device|interface|mac, documented, observed,
    documented_name?, observed_name?,              // for `device` the two sides are ids: these are their names
    device_id, device, interface, collected_at }
struct Holder { mac?, vendor?, private_mac, shared_by?, name?, name_from?: inventory|record, device_id?,
    kind: interface|arp, first_seen, last_seen,
    until?,                                        // the first reading that no longer showed it
    current, seen_by: [{device_id, device, interface, kind, first_seen, last_seen, until?, current}],
    port?: {device_id, device, interface, vlan?, kind, seen_at}, port_unknown? }
struct Taken { why: hsrp|vrrp|glbp|anycast|dhcp_gateway|dhcp_reserved|configured|shut_interface|nat_pool|static_nat|planned_gateway,
    first, last, device_id?, device?, interface?, group?, pool?, read_at?, says }
struct NotRead { device_id, device, reason, can_be_stored } // whose configuration could not be asked
struct DhcpServed { device_id, device, pool?, cidr,  // a network a device hands out addresses in
    ranges?: [{start, end}],                       // null: not known from where to where; empty: only to clients it knows
    gateways: [addr], dns: [addr], lease: {seconds?, from: stated|usual|endless|not_read},
    interface?, vrf?, not_understood: [words], read_at }
struct Facts { range?: Filled<[{start, end}]>, gateway?: Filled<[addr]>, vlan?: Filled<{vid, name?}>,
    dns?: Filled<[addr]>, served_by?: Filled<text>, // null: not known
    servers: [DhcpServed], relays: [{device_id, device, interface, to, to_device?, read_at}], fill?: Fill,
    within: [{cidr, range?: [{start, end}], servers: [DhcpServed], fill?}] } // smaller networks without a block of their own
struct Filled<T> { value: T, from: plan|configuration,
    read_from: [ReadFrom],                         // who says this; of a typed value, who agrees
    differs: [{value: T, read_from: [ReadFrom]}] }
struct ReadFrom { device_id, device, place /* the pool or the interface */, read_at }
struct Fill { size: u64, seen?: u32, kept: u32, pct?: f32, basis: arp, window_s?, lease, // seen, pct null: nobody has looked
    as_of?, tables_of: [device], unknown?, says, estimate, limit_pct?: u8 }
struct Conflict { id, kind: duplicate_ip|overlap|outside_any_prefix|gateway_mismatch|entered_twice
        |dhcp_gives_gateway|dhcp_overlap|helper_nowhere|pool_nowhere, subject, detail,
    involved: [{kind: record|observation|configuration, pool?, device_id?, device?, interface?, ip?, cidr?, prefix_id?, mac?,
        collected_at?, holder?: Holder}],
    scope, lab?: LabName, prefix_id?, changes?, last_change_at?,
    dismissed?: {at, until?, by?, note} }
struct Vlan { id /* doc id, "" when only observed */, vid: u16, name, site?, description, prefix_ids: [..],
    devices: [{device_id, device, name /* as named on that device */, status, ports, collected_at, lab}],
    prefixes: [{id, cidr}], source, documented, observed, lab?: LabName, created_at, updated_at }
```

`scope` is `""` for the real network and `lab:<lab id>` for a lab, by the
core's one answer to which network a device is in (`Device::network`). A
simulated device that names no lab is a network of its own.

## RPC (contract)

| Method | Params → Result |
|---|---|
| `ipam.prefixes` | `{site?, query?, parent_id?, flat?: false}` → `[PrefixRow]` as a containment tree in address order |
| `ipam.prefix.get` | `{id, addresses?: true}` → `{prefix: PrefixRow, addresses: [Address], free_ranges: [{start, end, count, count_text}], free_child_prefixes: [cidr], grid, note, facts: Facts, taken: [Taken], not_read: [NotRead], dhcp_not_read: [DhcpServed] (those whose range is not known), one_for_many: [{who: Holder, addresses, here}] (at most 8), coverage: [DeviceCoverage]}` — for a /24 or smaller (`grid_max_addresses`) the list is the whole block with unused ones as `free` (the classic grid, `grid: true`); larger prefixes list only known addresses |
| `ipam.prefix.save` | `{id?, cidr?, name?, description?, site?, vlan_id?, role?, gateway?, dhcp?, dns?, served_by?, dhcp_alert_pct?, tags?}` → `{prefix, warnings, created, adopted}`. A field left out keeps its value; `gateway: ""`, `vlan_id: 0`, `dhcp: {start: "", end: ""}`, `dns: []`, `served_by: ""` and `dhcp_alert_pct: null` take it back. What is refused names its `details.field`. Validates the CIDR (host bits set → `invalid` with the network in `details.corrected`), refuses exact duplicates within a site, warns (not refuses) on overlap that is not containment. Saving a discovered block adopts it |
| `ipam.prefix.delete` | `{id}` → `{deleted, cidr, children_reparented, addresses_repointed}` |
| `ipam.prefix.split` | `{id, new_len}` or `{id, sizes: [hosts..], p2p31?}` (VLSM), `dry_run?: false` → child prefixes created |
| `ipam.next_prefix` | `{parent_id, len}` → the first free child subnet of that size (does not create it) |
| `ipam.next_address` | `{prefix_id, count?: 1, skip_first?: n, together?: false}` → `{addresses, exhausted, skipped: {network, broadcast, anycast, gateway, dhcp_range, documented, seen_on_an_interface, seen_in_arp, taken, too_few_together, asked_to_skip}, taken: [Taken], widest?: FreeRange, not_read: [NotRead], handed_out: [{start, end}], dhcp_not_read: [DhcpServed], basis, seen_until?}`. Skips the network, the broadcast, the gateway, everything that DHCP hands out by the plan or by a server (`handed_out`), anything documented, anything seen in ARP within the last 30 days (setting) and **everything taken**. `together`: all of them side by side or none, and `widest` is then the widest gap there is. `basis` says in words what the answer rests on; the time is `seen_until`, not a number in a sentence |
| `ipam.address.get` | `{ip, scope?: ""}` → `{address: Address, prefix?: PrefixRow, conflicts: [Conflict], handed_out_by: [text]}` ("the DHCP pool STAFF on DS1"); `not_found` for an address nothing is known about and no block holds |
| `ipam.address.history` | `{address, scope?: "", at?: ms, limit?: 50 (≤ 500)}` → `{ip, scope, lab?, prefix_id?, cidr?, holders: [Holder] (newest first), total, before?: {from, to, device_id, device}, kept_since?, keep_days, private_kept_since?, keep_private_days, read_by: [{device_id, device, first, last, readings}], at?: Moment}`; see "Who had it" |
| `ipam.address.save` / `.delete` | `{ip, prefix_id?, status?, hostname?, description?, device_id?, interface?, mac?, tags?, scope?}` → `{address, created, warnings}` / `{ip, scope?}`. A status that is a finding (`taken`, `free`, `conflict`), a device the inventory does not have and a MAC that is none are refused with `details.field` |
| `ipam.address.reserve` | `{prefix_id, ip?, count?: 1, hostname?, description?}` → `{address, addresses, created, warnings}`. Several are side by side, all of them or none, from `ip` on or in the first gap wide enough, and are called `<hostname>-1`, `<hostname>-2`, …. An address that is recorded or in use is a `conflict` naming who has it (`details.kind: duplicate_ip`), one that is taken a `conflict` saying by what (`details.kind: taken`), too narrow a block a `conflict` with `details: {field: "count", widest}` |
| `ipam.search` | `{query, limit?: 200}` → `{prefixes, addresses, vlans}` — an IP finds its address record **and** the prefix containing it; a MAC or hostname fragment finds addresses. Each address carries its `scope` and its `prefix_id` |
| `ipam.sync` | `{device_ids?}` → `{at, clock?, tables_new, oldest_table?, newest_table?, prefixes_added, prefixes_refreshed, addresses_updated, addresses_changed_hands, addresses_aged_out, addresses_withdrawn, vlans_updated, skipped_addresses, devices: [DeviceCoverage], conflicts}` — works through what was collected before (also runs, debounced, on `collect.updated`). It reads no device: `tables_new: 0` says that nothing in it is news, and the two times how old the tables are |
| `ipam.reread` | `{device_ids?}` → `{job_id}`; see "Reading the devices again" |
| `ipam.reconcile` | `{site?}` → the plan and the network compared, with its coverage and with what it will not decide (`refused`). Writes nothing |
| `ipam.learn` | `{device_ids?, dry_run?: true, include_arp?: false}` → what the network shows, as records: the one call that turns evidence into records, and a preview unless told otherwise. An address of an interface that is shut down is learned as `reserved` |
| `ipam.conflicts` | `{include_dismissed?: false}` → `[Conflict]` |
| `ipam.conflict.dismiss` | `{id, days?: 1–3650 (for good when left out), note?, by?}` → `Conflict` |
| `ipam.conflict.reopen` | `{id}` → `{reopened}` |
| `ipam.clock.confirm` | → `{at, by_ms, holders, readings, detail}`: "the clock is right now, the later times were wrong". `conflict` when no time on record is later, or when the clock is earlier than this version; see "A clock that is wrong" |
| `ipam.clock.undo` | → the same, taken back; `not_found` when nothing was moved lately |
| `ipam.vlans` / `ipam.vlan.save` / `.delete` | `{site?, query?}` → `[Vlan]` / `{id?, vid, name, site?, description?, prefix_ids?}` / `{id}` |
| `ipam.import` | `{format: csv, text, kind: prefixes|addresses|vlans, dry_run?: true}` → preview/commit (same pattern as the device import in the core) |
| `ipam.export` | `{kind, format: csv, include_observed?: false}` → `{text}` |
| `ipam.summary` | → `{prefixes, prefixes_discovered, addresses, observations, vlans, utilisation: [{prefix, util_pct, …}] top 10, conflicts, conflicts_dismissed, oldest_table?, newest_table?, devices_never_collected, devices_total, clock?: {says, on_record?, can_confirm, detail}, clock_moved?}` |

Events (contract): `ipam.changed {kinds: [prefixes|addresses|vlans|conflicts]}`.

Audit: `ipam.prefix.save`, `.delete`, `.split`, `ipam.address.save`,
`.delete`, `.reserve`, `ipam.vlan.save`, `.delete`, `ipam.import`,
`ipam.learn`, `ipam.sync` (only when it found a block), `ipam.lab.gone`,
`ipam.conflict.dismiss`, `ipam.conflict.reopen`.

Settings (section `ipam`):

| Key | Default | |
|---|---|---|
| `arp_stale_days` | 30 | an ARP sighting nobody refreshed for so long is forgotten |
| `sync_on_collect` | true | work through every new table by itself, `sync_delay_ms` (1500) after the last one arrived |
| `grid_max_addresses` | 4096 | the largest block listed address by address |
| `recognise_virtual_macs` | true | an HSRP, VRRP or GLBP MAC is one address shared on purpose |
| `mac_change_window_minutes` | 60 | an address that goes to another MAC **and back** within it has two holders |
| `keep_holders_days` | 400 | how long it is kept who had an address |
| `keep_private_days` | 2 | the same for a made-up MAC that was there for less than a day |
| `alert_on_duplicates` | true | raise an alert for an address with two holders |
| `dhcp_full_pct` | 90 | one alert when so many percent of a DHCP range are in use; 0 never. A block's `dhcp_alert_pct` goes before it |
| `alert_delay_ms` | 20000 | how long that waits for Insights to say it first |

## Reading the devices again

`ipam.reread` is the button a person means by "read the devices": it asks every
device that can answer for its interfaces, ARP table and VLANs, and then works
the tables in. It answers with a job (kind `ipam.reread`) that has its progress
and a line in its log for each device; pressing it again while it reads the
same devices gives the same job. The job's result:

```rust
{ asked, answered,                                 // asked = answered + not_answered
  partly:       [{device_id, device, reason}],     // of those that answered: one of its tables is missing
  not_answered: [{device_id, device, reason}],
  not_asked:    [{device_id, device, reason}],
  sync: {prefixes_added, addresses_updated, addresses_changed_hands,
         addresses_withdrawn, addresses_aged_out, conflicts} }
```

A device whose type has no command for addresses, one with no way to log in
and one of a lab that is stopped are not asked, and are listed with that
reason: a list of errors that could not be otherwise hides the one device that
did not answer. A router that has no VLAN table is not missing one. When
nothing at all can be read the call itself is refused (`invalid`, with
`details.not_asked`) instead of starting a job that does nothing.
The result counts whatever state the job ends in, short of stopped: a job that
no device answered still says which ones were silent and why.

## Who had it

An ARP table says who has an address now, and the next one overwrites it. So
every reading of a table is worked into the **stays**: one row a stay — scope,
address, MAC, router, interface, first and last reading that had it, and the
first that no longer did. A new holder is a new row, and *its* "first seen" is
when it was first seen. A MAC that comes back within four hours to an address
nobody else had in between was there all the time (a sleeping phone); after
that, or after somebody else, it is a second stay.

* What does not change is not written: an entry that is still there costs
  nothing at the next reading. The readings of each router are kept as runs,
  so that a time without readings can be told from a time without hosts.
* A computer's clock can be wrong; what that does to all this is in "A clock
  that is wrong" below.
* Kept for 400 days (setting). A made-up ("private") MAC that was there for
  less than a day is kept for two: a phone that changes its MAC every visit
  would otherwise fill the table with holders nobody can ever name. What a
  person documented, and what is in a lab, is kept in full. An answer about a
  time from which such a phone is struck off is never "nobody": it is
  `not_kept`, says for how many days they are kept and names the setting, and
  the list says since when nobody is missing (`private_kept_since`, with
  `keep_private_days`). Keeping them for longer brings back nobody who is gone.
* **Size and speed**, measured: 129 bytes a stay with its indexes. Two thousand
  clients that come and go twice a day for 400 days are 1.6 million stays,
  206 MB; an office of two hundred is 21 MB. With 5,000 addresses that each
  go to somebody else every day for 400 days (two million stays, 250 MB) an
  optimised build takes 0.02 s for `ipam.address.history`, 2.9 s for a sync,
  1.3 s for `ipam.conflicts` (all 5,000 had two holders within a day, and each
  is judged), and opens the application in 1 ms. `tests/performance.rs` does
  it again with ten days, and with all 400 in a release build; other tests
  hold the size of a row, and that an address is found by its key.

`at` asks about one moment, and there are five answers:

| `state` | |
|---|---|
| `held` | somebody had it (`holders`), and a table that shows it was being read |
| `changing` | the reading before and the one after say different things: `holders` before, `after` after. Either may be nobody: when somebody came to a free address is as unknown as when they left |
| `nobody` | tables that would show it were read around then, and showed nobody, and nobody has been struck off since |
| `nobody_looking` | no such table was read around then: `read_before` and `read_after` are the ends of the gap, `before` and `after` the neighbours. Also a time after the last reading |
| `not_kept` | before the first reading that is kept, before `keep_holders_days`, or nobody on record in a time from which made-up MACs are struck off |

`detail` is one sentence without a time in it; the times are the fields. A
moment in the future is `invalid` with `details.field: "at"`.

**What was stored before this.** An older version kept one "first seen" for an
address, whoever held it. The migration keeps that time as what it is — "in use
since then, and it was not kept by whom" (`before`) — and starts the newest
holder at the last reading that showed it. Nothing is lost, and nobody is
given a past.

## A clock that is wrong

An empty battery sends a computer to an old year, a mistyped date to a coming
one. What is kept for some time is measured with that clock.

* **Surely wrong** is a clock that says a time before this version was made
  (`clock::MADE`, moved on with every release, as `docs/dev/spec-desktop.md`
  says; a test holds it to the version number), or more than a day before the newest reading on record. Until it is
  right nothing is added to the history, moved in it or struck off, no stay
  ends, no sighting grows old, no conflict that was put aside comes back and no
  alert is raised or cleared. Tables read meanwhile say who is there and not
  since when, also after the clock is right: their addresses are in use, and
  their holders have no history until the next table. `ipam.sync` and
  `ipam.summary` say it in one sentence (`clock`), and so does the screen.
* **Up to a day back** (a correction over the network, a wrong time zone)
  changes nothing and says nothing. The history goes on when the clock has
  passed its newest reading again.
* **More than a week ahead** of the last time it was believed is a jump. An
  application that was closed for a month looks the same, so nothing grows old
  by the new time until it has lasted a week: what is kept for some time goes
  on as of the time before the jump.
* **Behind now, or ahead before?** Both leave the same rows, and only a person
  knows. Nothing moves by itself. `ipam.clock.confirm` says that the clock is
  right and the later times were wrong: they move to before the next true
  reading, or to now, as far apart as they were. What was there before is kept
  for a week in which the clock runs on without another jump, and
  `ipam.clock.undo` puts it back to the letter; what was read in between had
  wrong times and goes. A clock earlier than this version cannot be confirmed.
  A table of that year that nobody has read again since counts as its moved
  reading: nobody is "seen in a year".
  Both are audited and neither is for the assistant.
* **A hard stop in the middle** leaves a way back. What is about to move, and
  the note of it, are on record before anything moves; the note goes last when
  it is taken back, and every step of either can be done twice. So a power cut
  while times are moved is undone by *Take it back*, and confirming once more
  undoes the half first.

## One address, two holders

`duplicate_ip` is any of these, and nothing else:

* two devices have it configured on interfaces that are up;
* two MACs answer for it at the same time in the tables of two routers, or one
  answers while a device has it configured;
* it goes from one MAC to another **and back** within
  `mac_change_window_minutes` — behind a single router too. In a table that is
  read less often than that, back and forth twice within a day says the same.

A single hand-over is no conflict: an address that a laptop gave back at 04:32
and a reader got at 04:40 is a lease doing what leases do. Virtual MACs (HSRP,
VRRP, GLBP) and addresses a configuration shares on purpose are no conflict
either. An entry that no longer answers counts for as long as the router keeps
it, by its age where the table prints one.

The MAC of a group of machines (multicast) on a host's address is a cluster
whose machines all listen to it, as load balancers and firewalls do. The
address is in use, the holder is `shared_by: "cluster"`, and it is treated like
a virtual MAC.

A MAC that answers for sixteen addresses or more in one router's table is a
router or a firewall that answers for the hosts behind it (proxy ARP), whether
it is in the inventory or not, and no holder of any of them. The same holds for
a managed device with several addresses of its own that does not have this one.
Somebody who pretends to be a whole network looks the same in every table, so
it is not passed over in silence: `ipam.prefix.get` names each such MAC in
`one_for_many`, with its maker or name, its port, for how many addresses it
answers in that router's table and for how many of the block. Addresses it has
itself do not count, so a router is not listed for its own. Nor is a virtual
MAC: routers that use one group number in every VLAN answer with it for all
their gateways.

**A device entered twice** is one holder. Two entries of one network that share
an address are one device when they report the same serial number **and** the
same base MAC; where one of them has no base MAC, the same model and host name.
The serial number alone is not enough: virtual routers and cheap switches come
with one made-up number for all of them, and taking two of those for one would
hide the outage they cause each other. When in doubt it stays a conflict. The
list says `entered_twice` instead (the serial number and every entry, each a
link; one finding a device, no alert). A word or zeros in place of a serial
number is none. `ipam.reread` asks a device for its serial number when nobody
has yet.

It is over when the table has shown one holder for the window without a change
(`detail` says so), or four hours in a table that is rarely read.

A conflict names every holder: MAC, maker, name (the inventory's, or the one
somebody wrote beside that MAC), since when, and the switch and port from
`locate.host`, or the reason why there is none. A port in a lab is never given
for a holder of the real network.

**Who says it.** One alert for each conflict (rule `ipam: duplicate_ip`,
`critical` when both have it configured, else `high`), raised once when it
opens and cleared when it is over. Insights finds some of the same: ours waits
20 seconds and keeps quiet when Insights has a finding about that address by
then. The dedup key is the conflict's id, `ipam:duplicate_ip:<ip>`, and in a
lab `ipam:duplicate_ip:lab:<id>:<ip>`; whatever else hears of the same trouble
— a router's own `%IP-4-DUPADDR` — uses the same key, so that nobody hears it
twice. The ids of the other kinds: `ipam:overlap:<id>:<id>`,
`ipam:outside:<scope>:<ip>`, `ipam:gateway:<prefix id>`,
`ipam:entered_twice:<scope>:<serial>:<base MAC or host name>`, and those of
DHCP, below.

**Put aside.** A conflict can be dismissed until a day or for good, with a name
and a reason. It stays in the list that asks for everything and in the
address's own answer, closes its alert, and counts again when the time is up —
or at once when somebody else turns up in it: a dismissal is about those who
were in it.

## Taken without answering

The most dangerous addresses of a network never answer in the table that was
read. They stand in the stored configurations, and `ipam.next_address` and
`ipam.address.reserve` never give one away:

* the shared address of HSRP, VRRP and GLBP groups (`standby 30 ip`, `hsrp` and
  `vrrp` blocks, RouterOS `/interface vrrp` with its address), and anycast
  gateways;
* the gateway a DHCP pool hands out, right or wrong;
* an address a server keeps for one client (`host`, a static lease);
* the address of an interface that is shut down;
* any address the configuration gives an interface, while the interface table
  that was read does not show it: a poll over another protocol can list the
  interfaces and leave their addresses out, and the plan would offer the
  router's own. When the router has another address by now, the next backup of
  its configuration says so;
* NAT pools and the outside address of a fixed translation;
* the gateway the plan names.

`says` is one sentence — "the shared HSRP address of group 30 on DS1 (Vlan30)" — and
`read_at` the age of the configuration it comes from. The grammar is what is
read, never the maker: the platform's profile says which one its configurations
have.

A device of the block whose configuration is not stored, or cannot be
read, is in `not_read`: a free address may be one of its. The claims follow
`config.first_backup` and `config.changed` by themselves, and leave with their
device. Where an address has more than one reason, the first is the one to hear
first: who would answer for it, then what hands it out, last what is planned.

What a neighbour's table still remembers of an interface that has been shut
down since — its MAC, last heard no later than the reading that shows it shut —
is marked (`left_over`), shown, and counted as nobody: a table keeps an entry
for hours, and this feature a sighting for `arp_stale_days`.

An ARP entry nobody answered on — a word such as `Incomplete` where the MAC
would be, a MAC of zeros, or the one that means everybody (broadcast) — is no
sighting and no holder, and neither is an entry for the address of a group
(`224.0.0.5`, `ff02::1`). One an older version kept is dropped when its
database is taken over.

## What hands out addresses

Nobody types an address plan in full, and nobody has to: the stored
configurations of the routers say what is handed out, by whom, which VLAN it is
and who the gateway and the name servers are. They are read when they are
stored (`handed.rs`); no device is asked for anything more.

**What is read**, by grammar and never by maker:

| | IOS-like | RouterOS | the other grammars |
|---|---|---|---|
| network, gateway, DNS | `ip dhcp pool` with `network` (also `secondary`), `default-router`, `dns-server`; `dhcp server` / `subnet`; `ip pool` | `/ip dhcp-server network` | `set … dhcp …`, `set access address-assignment` |
| range | the network without `ip dhcp excluded-address`, without the router's own addresses, without its edges | the `/ip pool` of each `/ip dhcp-server`, through `next-pool` | not known |
| lease | `lease`, else a day | `lease-time`, else half an hour | not known |
| kept for one client | `host`, `address … client-id` | `/ip dhcp-server lease` | |
| sent on | `ip helper-address`, `ip dhcp relay address` | `/ip dhcp-relay` | |
| VLAN of the network | the interface: `Vlan10`, `encapsulation dot1Q 10`; its name from `vlan 10` | `/interface vlan` | the unit or `vif` |

* A line that is not understood is **named by its first words**
  (`not_understood`) and never guessed. Where it narrows what is handed out (a
  `class`, an `address range`) the range is *not known* rather than the whole
  network. Values are not repeated: only the words of the grammar.
* A server that is switched off hands out nothing (`no service dhcp`,
  `disabled=yes`). RouterOS 6 prints `disabled=no` for one that runs and 7 says
  nothing; without a version and without such a word the range is shown, and
  "whether the server is switched on" is among what was not understood.
* The size of a range is the network **without** what is excluded and without
  the router itself. IOS's own "Total addresses: 254" counts both.

**What a person typed wins**, and nothing that was read is ever written into a
record. `Facts` keeps the two apart: `from: plan` or `from: configuration`, the
devices that say so with the time their configuration was read, and in
`differs` whoever says something else. A fact nobody says is null: "not known",
never "none". What is no difference: the order of name servers; a range that
differs in nothing but a router's own addresses; two servers that hand out a
part of it each. A block inside a served network shows its part of the range.
What is handed out in a *smaller* network says nothing about the block: its
gateway is not the gateway of a /16. Such a network, when nobody has made a
block of it, is in `within` with its own range and its own room, and the screen
offers to make one.

**How full it is** is an estimate until leases are read, and says so
(`basis: arp`, `estimate`). It counts the addresses of the range that were seen
within the time of a lease, counted back from the newest ARP table of the
routers in front of the block — a table of last week says who was there last
week — and those kept for a client that is not there. A lease of unknown length
counts as a day and says that it is not known; one that never ends counts
whoever is still on record. Who has an address without a lease is counted too;
who was switched off for longer than the router keeps an ARP entry between two
readings is not. Without any table `seen` and `pct` are null, and `unknown`
says whose was never read. When leases are read one day their number takes the
estimate's place, `basis` gets a second word, and the page says which of the
two it shows.

**One alert**: at `dhcp_alert_pct` of the block, else at `dhcp_full_pct`
(90 %), `medium`; once more, `high`, when nothing is left. It is cleared when
the range falls five points below the limit, when the limit or the range is
gone, and says which. A network in `within` has its alert under its own address
with the limit of the block it is in, so the room around a full network does not
hide it, and making a block of it changes nothing about a running alert. The
block's row in the tree (`fill`) shows the fullest of them that is over. One that somebody closed by hand is not raised again
until the range had room in between. A part of a network leaves it to the
network's own block. Nothing is raised or cleared while nobody has looked or
the clock is wrong. Its key is part of the contract, so that whoever learns of
it in another way (the router's own log line) raises the same alert:
`ipam:dhcp_full:<cidr>`, in a lab `ipam:dhcp_full:lab:<lab id>:<cidr>`.

**A fixed address** is given from outside everything that is handed out.
`handed_out` of `ipam.next_address` says what was passed over for that; whoever
reserves one inside a range by name gets it, with the warning that the server
has to leave it out.

**What contradicts itself** is a conflict like the others: listed, never
resolved, put aside by whoever knows better.

| Kind | Id | |
|---|---|---|
| `dhcp_gives_gateway` | `ipam:dhcp_gives_gateway:<device id>:<cidr>:<ip>` | a pool hands out the gateway: the one it tells its clients, one that routers share, or the one of the plan. A router never gives away its own address, so that is none |
| `dhcp_overlap` | `ipam:dhcp_overlap:<device id>:<device id>:<cidr>` | two servers hand out the same addresses. Not one device entered twice, and not two routers with the same address, which are two networks numbered alike |
| `helper_nowhere` | `ipam:helper_nowhere:<device id>:<interface>:<ip>` | questions are sent on to a device whose configuration hands out nothing for that network, or to an address that nobody has in a network whose router was asked. An address nobody knows anything about is no conflict: it may be any server |
| `pool_nowhere` | `ipam:pool_nowhere:<device id>:<cidr>` | a pool for a network no known interface is in |

Pools in a VRF are shown and take no part in these. A lab is told from the real
network and from every other lab in all of it.

## Labs

Lab devices' addresses live in a namespace of their own: prefixes carry
`site = "lab:<lab id>"` and never mix with production utilisation. A lab is
called by its name (`lab` of a row, a VLAN and a conflict), never by its id.

A lab that is deleted takes its discovered blocks, its sightings, its stays,
its claims and its conflicts along, at the event and — for what was left behind
while the application was closed, or by an older version — at the next start.
What a person documented for it stays and says whose it was (`lab.gone`). When
`labs.list` cannot be asked nothing is cleared: not finding a lab is not the
same as a lab that is gone.

## Sync rules

* Every collected interface address creates/refreshes an observation
  (`source: interface`, `status: active`, device and interface set) and —
  when no prefix contains it — a `discovered` prefix for its network
  (site from the device). Discovered prefixes never overwrite manual
  fields; a user edit turns a prefix `manual`. The address of an interface
  that is shut down is `taken`, and holds nothing against somebody who
  answers.
* ARP entries create/refresh `source: arp` observations with MAC + vendor;
  they never override an `interface` or `manual` record's identity.
  ARP-only addresses not seen for 30 days (setting) become `free` again; who
  had them stays in the history.
* An interface address that is no longer configured is withdrawn at the next
  reading. A device that could not be read withdraws nothing.
* One sync at a time: two at once would each make the block that is missing.
* Collected VLANs merge by (site, vid); differing names across devices are
  kept per device in `devices[].name`.

## Tests

Tree building (nesting, ordering, v4 and v6, siblings, a /31 and /32),
utilisation numbers checked by hand, `free_ranges`, next-free with every
exclusion, split and VLSM against hand-computed plans, CIDR validation
messages, sync from hand-built collected rows (interfaces with secondary
addresses, ARP ageing, conflicts, virtual MACs, lab separation, manual
fields surviving a sync), search by IP / partial IP / MAC / name, import
preview/commit and export round trip, 50,000 addresses stay fast (list and
search under 100 ms).

Through the methods, with tables written at a chosen time (`tests/holders.rs`):
the next MAC gets its own first-seen and the one before keeps its own; back and
forth is a conflict and one hand-over is not, behind one router; two routers
that disagree; the five answers about a moment; what an older version stored;
one alert, cleared when it is over, and none when Insights has said it; a
dismissal and who else turns up. With devices that really are configured and
read (`tests/taken.rs`, `tests/reread.rs`): the shared address, the pool's
gateway, the NAT pool and the interface that is shut down are never offered;
several addresses side by side or none; a lab that is deleted, one left behind
and one nobody can ask about; who answered the re-reading and who was silent,
not asked, or already being read.

The cases that are easily told wrongly have a test each: a phone whose MAC was
struck off is *not kept* and never *nobody*; a serial alone does not make two
devices one; a firewall that answers for a whole network is no second holder; a
router's own address stays its own although its interface was never read; a
block whose DHCP server is configured in words nobody taught it says that the
range is not known; two
reservations at the same moment get two addresses, and none asked for is
refused. The exports that are read were recorded from RouterOS 7.16.2 and
6.49.17.
`tests/performance.rs` keeps 5,000 addresses that change hands every day.

With a clock that is wrong (`tests/clock.rs`): three syncs in the year 2000 and
then the right year again, an hour back, a year ahead and confirmed, confirmed
by mistake and taken back to the letter, a router read for the first time
meanwhile, and an alert that waits its moment and is not hurried by it.; and the power going
while the times are moved and while they are moved back.

What hands out addresses (`tests/ranges.rs`, `handed.rs`): the demo campus, whose
DS1 hands out 155 addresses and not 254; the same server from both versions of a
RouterOS; a typed value beside a configured one; who was there in the last lease
time; a range nobody has looked at; one alert, a second when nothing is left,
and its end; each of the four contradictions, and the same network without it.
In the browser (`ui/tests/ipam.spec.ts`, `ipam.clock.spec.ts`): the facts with
whose word they are, typing one in, a reservation that says what it passed
over, and the strip of a wrong clock with both its buttons.
