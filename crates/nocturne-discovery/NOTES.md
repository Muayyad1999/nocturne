# nocturne-discovery — build notes

Spec: `docs/dev/features/discovery.md`. Conventions: `docs/dev/features/README.md`.

## State: complete

128 tests, `cargo clippy -p nocturne-discovery --all-targets -- -D warnings`
clean, `cargo fmt -p nocturne-discovery --check` clean, no `unsafe`, no new
third-party dependency (`ipnet`, already in the workspace, was added to this
crate for CIDR containment and block sizes). `nocturne-transport`, a workspace
engine the core already depends on, is a **dev**-dependency: the core's fake
devices are lab devices, and a crawl treats those differently from a device
on the real network, so the tests serve a fake over real SSH on loopback.

Tried by hand against real software as well (1 January 2027): MikroTik's Cloud
Hosted Router, RouterOS 7.16.2 and 6.49.17, in virtual machines. Both were
identified, over SNMP (`RouterOS CHR`) and by the SSH banner alone
(`SSH-2.0-ROSSSH`), added, and crawled; a second address given to each was
afterwards recognised as the same device.

```
src/
  lib.rs       init(): settings, state, routers; the rules of engagement in prose
  settings.rs  the `discovery` section — the leash: max_hosts, rate, concurrency,
               timeout, ports, allow_public, never_scan, keep_scans, max_crawl_depth
  model.rs     ScanRequest, Found, Evidence, Suggested, ToldBy, Scan, Ignored (contract shapes)
  targets.rs   target expansion and every refusal a sweep makes before it sends
  probe.rs     Probes trait (echo / ports / snmp / names / local tables),
               RealProbes over netprobe + snmp, Rate (token schedule), ProbeLayer
  snmp.rs      the scan's SNMP credentials, resolved once, secrets kept in Auth
  identify.rs  the per-address pipeline, the profile-registry match, the suggestion,
               the evidence, `Consoles` (lab consoles served on this machine) and
               `Known` (inventory match by address or collected IP, the real
               network and each lab kept apart)
  db.rs        scans and finds as documents, the live set of a running scan,
               the ignore list, retention, restart clean-up
  scan.rs      discovery.scan / .scans / .scan_get / .scan_delete, the sweep job
  crawl.rs     discovery.crawl: neighbour, ARP and route tables of managed devices
  add.rs       discovery.preview / .add / .ignore / .unignore / .ignored
  suggest.rs   discovery.suggest — this machine's own networks and gateways
  tests/       targets, suggesting, sweeping, naming, adding, crawling, records,
               live (real packets)
```

## Rules of engagement (the point of the crate)

Written in full at the top of `lib.rs`; in short:

* Nothing scans unless a person asks. No background task, nothing at start-up.
* The settings bound every scan and a request may only ask for less.
  `never_scan` blocks are dropped from the plan whatever the request says.
* Multicast, broadcast and unspecified addresses are never probed. Public
  address space needs `allow_public` on the request **and** in the settings,
  and the job log says so.
* A scan is a job: visible, logged, cancellable; cancelling stops the sending
  instead of draining the queue (`tests::sweeping::cancelling_a_scan_…`).
* No login anywhere in the crate. SNMP uses only the credentials the request
  names; the SSH banner is what the server volunteers; the only CLI sessions
  are to devices already in the inventory, through `collect::run`, during a
  crawl the user asked for.
* `discovery.add` is the one mutation, it goes through `inventory::create`,
  and it still logs in nowhere.
* A lab address is not a real address: a crawl sends nothing to what a lab
  device's tables name, and matches it only to that lab's devices.

## Decisions worth remembering

* **`ScanRequest.ports` is `Option<String>`**, not `String`. The contract
  wants "absent = the usual ports, `""` = none", and serde cannot tell an
  absent `String` from an empty one. Absent now means "the ports in the
  settings", which is also how the default moved from a constant in the
  request to a setting a person can change.
* **`Found` carries `evidence: Vec<{field, source, detail}>`** beyond the
  contract's shape, and `suggested` carries `profile`, `site` and
  `snmp_credential_id`. The feature's whole claim is "here is why I think
  this", and a `profile.evidence` string alone could not carry it. The
  evidence also becomes the created device's notes.
* **`via` stayed a string** (`icmp`, `tcp/22`, `arp`, `snmp`, `neighbor`) as
  the contract says; the crawl's path went into **`path: Vec<String>`** and
  **`told_by`** instead, which say which device told us and through which
  table and interface.
* **A role is only ever suggested from a neighbour's reported capabilities**
  (`ToldBy.capabilities`, from CDP/LLDP). Nothing is inferred from open ports
  or from `sysDescr` — the profile has no role field, so there was nothing
  honest to read there, and port 8291 is a hint, not a fact.
* **Why nothing was sent is evidence too.** A candidate the leash refuses
  gets an `address` line whose source is `settings` (the never-scan list, or
  public space the settings do not allow) or `user` (public space the settings
  allow and this crawl did not ask for): two different things to do about it.
* **An already-managed crawl candidate is still reported as a find** (with
  `device_id` set) and becomes a seed for the next level. "That is SW2, which
  you already have" is what makes a crawl's coverage readable, and nothing is
  sent to it.
* **A crawl reads the interface addresses of the devices it goes through**
  (`crawl::read_tables`, when nothing has collected them yet). IOS lists its
  own interfaces in its ARP table, and a neighbour over a routed link names the
  address on that link, so a core switch with thirty VLANs was thirty new finds
  of a device that was managed already, and a crawl with `add` made thirty
  devices of it. What is left is a *new* device met at several addresses within
  one level: nothing has read its interfaces, so it is one find per address,
  as in a sweep, and `add` adds each.
* **With `add: false` a crawl can only read devices already in the
  inventory**, so that is as deep as it goes; `depth` beyond that needs
  `add: true`. Reading a device Nocturne has not been allowed to add would
  mean logging into something the user never approved.
* **ARP and route tables are capped per device** (256 ARP entries, 128 next
  hops), and a crawl probes at most `max_hosts` addresses, the leash of every
  scan (it had a number of its own, 4096, whatever the settings said). The job
  log says when a cap bit, and `Scan.planned` counts the addresses named, so
  the difference from `found` is what was left out. The cap leaves out one
  address, not what follows it in the tables: a managed device costs no probe
  and is read all the same. A distribution switch knows thousands of
  workstations; a crawl is for finding the network.
* **The rate limit wraps the call sites, not the probe implementation**, so it
  bounds the real probes and anything a test injects, and it is scheduled on
  tokio's clock — which is how
  `tests::sweeping::the_probe_rate_is_what_the_scan_was_given` measures the
  pacing exactly under `start_paused`. One permit = one echo, one TCP
  connection or one SNMP GET; reverse DNS is not counted (it goes to the
  resolver, not to the target) and `Scan.probes_sent` is the permit count.
* **A long list of ports goes out in parts** (`identify::try_ports`). Ports may
  be `1-65535`, and all of a host's ports used to be opened at once after
  waiting for all of their permits: one burst at no rate at all, and more
  sockets than a process may have, where an open port that cannot be tried
  reads as a closed one.
* **`discovery.found` is capped at 200 events per scan**; after that the job
  log says so and `discovery.progress {probed, found, streaming: false}`
  carries the counters while the finds stay in `discovery.scan_get`. The
  event bus is shared with every other window.
* **The neighbour table's finds are finds like any other.** They go the same
  way as the sweep's (`scan::report`: live set, events, the cap on them); a
  /22 of machines that drop every probe used to send a thousand events at
  once. Their names are asked for as many at a time as the scan probes,
  because a resolver that does not know an address may only let the time run
  out (1.5 s each, one after another, was 25 minutes for that /22), and the
  asking ends when the scan is stopped.
* **An answer to ARP is evidence of a host only where it is the host's own.**
  A router with proxy ARP and many a VPN's adapter answer for every address of
  a network, so a sweep over one would have listed all 254 addresses of a
  block as hosts that "ignored every probe", ready to be added and then
  monitored as down. A silent address whose hardware address answered for
  another IPv4 address too is therefore no find (`identify::Neighbours`), and
  the job log counts them. The price is a filtered host with two addresses,
  which cannot be told from that. An entry somebody typed in is no answer at
  all.
* **A scan is announced when it starts** (`discovery.scans_changed`), because
  the assistant and other windows start scans too: one that is only listed
  when it ends cannot be stopped by whoever did not start it.
* **A running scan keeps its finds in memory and flushes them every 750 ms**;
  `scan_get` serves the live set while it runs and the stored document after,
  so a reader cannot tell the difference. Rewriting one document per
  answering host would be quadratic.
* **`scan_get` pages** (`limit`, `cursor` as "rows already received", plus
  `total`), because a /16 can answer tens of thousands of times. The contract
  named no paging; the defaults are generous enough that a caller written
  against it still works.
* **`device_id`, `ignored` and the suggested name are re-evaluated on every
  read** of a scan, and on `preview`/`add`. A find is a record of what
  answered, not of what Nocturne managed at the time.
* **A scan deleted while it runs stays deleted**: the job updates its record
  in place (`db::update_scan`) and drops its results when the record is gone.
  Scans left `running` by a killed process are marked `failed` at start-up,
  the way the core does with jobs.
* Scans are documents, 20 kept (`keep_scans`), and deleting a scan deletes
  its finds with it. A delete that removed anything is audited with the ids
  and what each scan covered (`discovery.scan_delete`).
* **A crawl from a lab device probes nothing.** A lab device's tables name
  addresses that exist only inside its lab; probing them would send real
  packets to whoever owns that address on the real network — and on a
  machine whose egress proxy answers TCP 80/443 for any address, the find
  then claimed a simulated switch was "alive via tcp/80". Such a candidate
  carries `lab_id`, is matched only to the same lab's devices (whose
  interfaces are read through the simulator once per crawl when nothing has
  read them), and otherwise is reported from the table alone: `alive:
  false`, no `alive` evidence line (that line means "probed and silent"),
  and an evidence line under `lab_id` instead. Finds stored before the rule
  (told by a lab device, no `lab_id`) get `lab_id` when read
  (`scan::refresh`), so `discovery.add` never turns one into a real device
  that monitoring would then ping.
* **`Known` keeps the real network and each lab apart.** Matching a sweep's
  find against a lab device's interface marked a real host as a lab device
  (and so never offered it), and matching a lab candidate against a real
  device's address made the crawl log into that real device on the word of a
  simulated table. `lab_of` (lab set, or transport `sim`) decides the world,
  and `Consoles::lab_of` for a device whose record does not say it.
* **One find per address and world in a crawl.** Before, a managed device
  met again at a later level was reported twice. A crawl whose seeds span a
  lab and the real network can still report one address twice — once per
  world — which is why `discovery.add` prefers the real-network find when an
  address is named.
* **A crawl's candidates on the real network have the sweep's leash**: the
  never-scan list, and public space only with `allow_public` on the request
  and in the settings (added to `CrawlRequest` for that). Refused candidates
  are reported with an `address` evidence line that says why, and sent nothing.
* **A lab console served over SSH is still a lab device.** `labs.expose`
  puts a node's console on a real TCP port, and it can be joined to the
  inventory like any SSH device; its record then names no lab, but its tables
  name simulated addresses all the same. A crawl asks `labs.exposed` (by name;
  a build without labs has none) and treats a seed that reaches a served
  console as the lab's device (`identify::Consoles`): at the address and port
  it is served on, at every address of this machine when that is `0.0.0.0`,
  as `localhost`, or by a name that leads there, which the crawl looks up as
  the connection after it will. (Through a jump host, loopback is that host's
  own and matches nothing here.) Matched by address and port, so it ends when
  the console is no longer served there, and one that another installation
  serves is not recognised at all. A build that has labs and cannot say what
  they serve gets no crawl: not knowing which seeds are simulated is not
  knowing what may be sent packets. The same answer decides whose addresses
  the console's interfaces hold: the lab's, or a real host that a sweep finds
  at one of them would read as "already in the inventory". A stored find keeps
  the world its scan found it in: what is served at an address today says
  nothing about what was read there then.
* **A next hop has no name.** Its route's prefix used to sit in
  `told_by.reported_name`, and the evidence said a device was "listed as
  `10.20.0.0/16`". It has a field of its own (`told_by.prefix`) and a sentence
  of its own; finds stored the old way are put right when read
  (`scan::refresh`).
* **A crawl ends like a sweep.** `run` closes the record around `walk`, so
  that a crawl the user stops keeps its finds and says `cancelled`. (The walk
  used to leave by `?`, and a stopped crawl stayed `running` until the next
  start.) Each probe is raced against the cancel token too.
* **A crawl probes like a sweep.** Up to `concurrency` candidates at a time:
  an ARP table is mostly machines that answer nothing, and one after another
  each costs every probe's timeout. `buffered`, not `buffer_unordered`: the
  answers are taken in the order of the tables, so the same network gives the
  same finds, paths and order of adding.
* **A crawl says what it could not read.** `Scan.devices_read` and
  `.devices_failed`: what an unreadable device knows is missing from the
  finds, and a record that only said "finished" hid that. A login that worked
  is no reading: a router with CDP and LLDP switched off, asked for nothing
  else, counted as read, and the screen said that it named nobody.
* **`discovery.found` for every find of a crawl, up to the sweep's cap.**
  Managed devices used not to be announced, and the screen learned of them
  only at the end; and finds nothing is sent to come as fast as a table is
  read, so a crawl through a lab needs the cap even more than a sweep.
* **One lock for a scan's documents** (`DiscoveryState::records`). The call
  that starts a scan writes the job's id into a record the job may already be
  closing, and a person may delete it meanwhile; every change goes through
  `db::update_scan`, `put_hosts` and `delete_scan` under that lock. The
  sweep's ticker is stopped *and waited for* before the final write.
* **`probes_sent` counts a permit when its turn has come**, not when a task
  queued up for one: a sweep stopped after two seconds at three probes a
  second said it had sent 21.
* **SNMP is asked of every swept address** when the request names
  credentials, not only of those that answered an echo or a port: a host
  that filters both and answers SNMP is common (printers, UPSes, switches
  behind an ACL). `probe_address` therefore always returns the record, with
  `alive` saying whether anything answered, and the neighbour-table pass
  only asks the resolver: SNMP already went unanswered there.
* **Evidence never cites a probe that was not sent.** A name nothing gave
  rests on `address`; a transport rests on the ports that were tried
  (`tcp/22`, `tcp/23`, `tcp`) or is the `default` when neither 22 nor 23 was
  tried; a profile matched on a banner rests on `tcp/22` (its `method` stays
  `banner`); the `device_id` line says whether the address is the one the
  device is managed at or one of its collected interfaces.
* **`discovery.add` acts on what is named.** An empty `addresses` used to
  mean "every new find" — so a caller that filtered its list to nothing
  added everything. Now it is refused, and everything new is `all: true`.
  `defaults.monitor: false` is honoured (the device joins with monitoring
  off but configured), the preview row says `monitor`, and a transport
  other than `ssh`/`telnet`/`none` is refused instead of becoming `none`.
  `discovery.crawl` has the same rule for its seeds: left out means every
  device, an empty list is refused (`Option<Vec<String>>`, because serde
  cannot tell the two apart otherwise). And what is named twice is added, or
  crawled from, once.
* **A name that several addresses share names none of them.** Resolvers give
  whole ranges one name (a wildcard PTR, a provider's generic one), and answer
  `localhost` for all of 127.0.0.0/8. The first such find used to join as
  `localhost` and the others as `localhost (address)`, so which one had the
  bare name was an accident of order. Now the finds of a scan are named
  together (`identify::name_together`, on every read, because which names are
  shared shows only among all of them): a shared reverse-DNS name carries the
  address on every one, so does a number alone (`5`, where a provider spells
  the address backwards: `5.7.0.10.pool.example`), and `localhost` is not a
  name, nor is it as a sysName (net-snmp on a Linux machine nobody named says
  `localhost.localdomain`). What else a device calls itself stays the
  suggestion as it is; two devices that call themselves the same are told
  apart when they join.
* **Only a find that is added takes a name** (`add::Names`, for an import and
  for a crawl that adds). Names in the inventory are unique, so one that
  exists gets the address appended, and so does each of several that would
  join under one name; a find the import skips takes none. A crawl therefore
  adds at the end of a level, when it has seen all of them. The evidence says
  who has the name: a device that exists, or others of the same import.
* **What an agent says is text of its choosing.** A sysName may hold line
  breaks and be as long as a datagram, and it becomes a device's name and a
  line of its notes: `identify::one_line`.
* **One host, one spelling.** `::ffff:10.0.0.1` is 10.0.0.1 to the socket that
  is opened to it, so it is on the never-scan list, on the ignore list and in
  the finds as well (`targets::canonical`). A device's table, or a target,
  written the long way used to walk past the list.
* **Settings that cannot be read stop a scan.** One value of the wrong kind in
  the section used to mean the defaults for all of it, and the default
  never-scan list is empty. `settings::check_write` keeps such a value out;
  `DiscoverySettings::load` refuses to start on one that is there already.
* **A place to start is a network a sweep could find something on.** Nearly
  every machine has an `fe80::/64` on each link and many have a VPN's `/32`:
  the first can never be swept, the second is this machine itself, and
  `discovery.suggest` offers neither (`suggest::worth_sweeping`). An IPv4
  network too large for the settings is offered and says so: whoever works
  there knows which part of it to type.
* **The search looks through what the rows show**, the inventory's name of a
  managed device, its neighbour's word for it and who told us included: in a
  crawl's finds those are the names there are.
* **A device is asked where it answered.** The find keeps the UDP port its
  agent answered on, and a port other than 161 becomes the device's
  `monitor.snmp_port`. Without it a device found by SNMP alone on 1161 was
  polled on 161 and reported down.

## Needed from the core (worked around for now)

* **`nocturne_app::testing` has no device that can be reached at an arbitrary
  address.** `FakeDevice` is served through the simulator hook, which matches
  on `LabRef.node` — so every fake the core makes is a *lab* device, whose
  neighbours a crawl must not probe. The real-network crawl tests therefore
  serve a `FakeDevice` over SSH on loopback (`nocturne_transport::serve`) and
  manage it at `127.0.0.1:<port>` (`tests::support::on_the_network`). A
  device *discovery created* is managed at the address it was found at and
  still cannot be read, so the crawl's "go through what you added" path is
  tested by pre-creating the intermediate device (managed on loopback, its
  found address on a collected interface:
  `tests::crawling::a_crawl_goes_through_the_devices_it_reaches…`); the
  "added, then crawled" sequence is covered only one level deep. A fake that
  the connect layer resolves by address would close the gap.
* **`FakeDevice.drop_on` only applies to configuration lines**, so there is no
  way to make a fake device fail a *read*. The "a seed that cannot be read is
  reported and the crawl carries on" test uses a device whose profile does not
  exist instead, which exercises the same error path but for a different
  reason than a dying session would.
* `FakeDevice` renders `Capabilities: Switch IGMP` with no way to set it, so
  the crawl tests patch the canned `show cdp neighbors detail` output to get
  a router's capabilities. A settable `capabilities` on `FakeNeighbor` would
  be tidier.
* No core API lists "every address Nocturne knows about": `identify::Known`
  reads the device list plus `collect::latest_all(Interfaces)` and builds the
  map itself. That is cheap at campus scale and wrong at ten thousand
  devices; an indexed lookup in the core would serve the topology and IPAM
  features too.
