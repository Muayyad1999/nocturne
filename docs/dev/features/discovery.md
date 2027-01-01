# Feature: discovery (`nocturne-discovery`)

Turn "we have a network" into an inventory: sweep address ranges, identify
what answers (SNMP, SSH banner, open ports), crawl outwards from known
devices through their LLDP/CDP neighbours, and add what the user picks.

Engines: `nocturne-netprobe` (`sweep`, `tcp`, `dns`, `local`),
`nocturne-snmp`, `nocturne-tools` (MAC vendor lookup), `nocturne-drivers`
(`detect::{from_snmp, from_banner}` or `Registry::detect_*`), core
`collect`, `inventory`, `jobs`.

Scanning is intrusive on someone else's network. Nothing scans unless a user
(or a schedule a user created) asks; targets are validated; rates are bounded.

## RPC (contract)

| Method | Params → Result |
|---|---|
| `discovery.suggest` | → `{networks: [{cidr, interface, hosts, address, too_large, needs_allow_public}], gateways: [..], local, max_hosts}` — the workstation's own connected subnets, as starting points, smallest first (local access only; server mode returns the server's). Left out: loopback, interfaces that are down, a block of this machine's own address and no other (a VPN's `/32`), and IPv6 networks wider than any scan may cover |
| `discovery.scan` | `ScanRequest` → `{job_id, scan_id}` |
| `discovery.scans` | `{limit?: 50 (≤ 500)}` → `[{id, kind: sweep\|crawl, targets, note, job_id, started_at, finished_at?, state: running\|finished\|cancelled\|failed, error?, planned, probed, found, identified, new, probes_sent, no_echo?, allow_public, devices_read?, devices_failed?}]`, newest first |
| `discovery.scan_get` | `{scan_id, only_new?, query?, limit?: 1000 (≤ 5000), cursor?}` → `{scan, hosts: [Found], total}` (also while running — hosts appear as they answer; event `discovery.found`). `cursor` is the number of finds already received, as a decimal string; `total` counts what matched the filters before paging, and a page shorter than `limit` is the last. `only_new` keeps the finds that are *new* (see below). `query` is words that must all appear in a find: in its address, any of its names (its own, reverse DNS, the inventory's, its neighbour's), who told us about it, its hardware, device type, ports or banners |
| `discovery.preview` | the params of `discovery.add` → `{scan_id, rows: [{address, name, profile, transport, site, role, tags, monitor, monitor_snmp, snmp_credential_id?, snmp_port?, credential_id?, status: new\|skip, reason?, evidence}], new, skipped}` — exactly what `discovery.add` would do, creating nothing |
| `discovery.add` | `{scan_id, addresses: [..] \| all: true, defaults: {site?, role?, tags?, credential_id?, transport?: ssh\|telnet\|none, monitor?: bool}}` → `{created: [device_id], skipped: [{address, reason}]}` |
| `discovery.ignore` | `{addresses, note?}` → `{ignored: [address]}` — addresses the user never wants offered again. All of them or none: one entry that is not an IP address refuses the call |
| `discovery.unignore` | `{addresses}` → `{unignored: [address]}` |
| `discovery.ignored` | → `[{address, note, at}]` |
| `discovery.scan_delete` | `{scan_ids}` → `{deleted}` — stops a scan that still runs, then forgets it and its finds |
| `discovery.crawl` | `{seed_device_ids?: all, depth?: 2, credential_ids?: [..], add?: false, use_arp?: true, use_routes?: false, ports?, allow_public?: false, note?}` → `{job_id, scan_id}`. Left out, `seed_device_ids` means every device in the inventory; an empty list is refused |

```rust
struct ScanRequest {                               // #[serde(default)]
    targets: String,                 // "10.0.0.0/24, 10.0.1.5-10.0.1.40, core-sw.example"
    icmp: bool,                      // default true
    ports: Option<String>,           // TCP ports to try; absent = the settings' list ("22,23,80,443,161,8291"), "" = none
    snmp_credential_ids: Vec<String>,// communities / v3 users to try, in order, on every address
    identify_ssh: bool,              // read the SSH identification string (no login) — default true
    resolve_names: bool,             // reverse DNS — default true
    max_hosts: u32,                  // default 4096, hard cap 65536
    rate: u32,                       // probes per second, default 500
    concurrency: u32,                // addresses in flight, default 64, on Windows 400
    timeout_ms: u64,                 // per probe, default 800
    snmp_port: u16,                  // default 161
    allow_public: bool,              // see Behaviour
    note: String,
}
struct Found {
    address, alive: bool, rtt_ms?, via,               // "icmp" | "tcp/22" | "snmp" | "arp" | "neighbor"
    hostname?, mac?, vendor?,                         // vendor from the MAC OUI
    open_ports: [{port, service, banner?}],
    snmp: Option<{credential_id, credential_name, port?, sys_name, sys_descr, sys_object_id, uptime_s?}>,
    ssh_banner?,
    profile?: {id, name, method: snmp|banner, evidence},   // detected device type, if any
    suggested: {name, transport: ssh|telnet|none, role, profile, site, snmp_credential_id?},  // what `discovery.add` would create
    device_id?, device_name?,                         // already in the inventory (matched by address or by a collected interface IP)
    ignored: bool,
    path: [device name],                              // crawl: the managed devices that led here, seed first
    told_by?: {device_id, device_name, protocol, local_interface, remote_interface, reported_name, capabilities, prefix},
    lab_id?,                                          // crawl from a lab device: the address exists only inside that lab
    found_at,                                         // ms since the epoch
    evidence: [{field, source, detail}],              // why each field says what it says
}
```

`via` is what proved the host there. `neighbor` means only a managed
device's table knows it: then `alive` is false, and an `alive` evidence line
says whether it was probed and stayed silent; without one, nothing was sent
to it (already managed, inside a lab, or refused by the leash below).

Evidence `source` is what the value rests on, and never a probe that was not
sent: `icmp`, `tcp/<port>` (or `tcp` for 22 and 23 together), `snmp`, `arp`
(this machine's table), `neighbor` (a managed device's table), `dns`, `oui`,
`inventory`, `lab`, `settings`, `user` (what a person asked for or did not:
an import's choices, a crawl not asked to probe public space), `address` (a
name that is only the address) or `default` (nothing was measured: a port
nobody tried is not a closed port).

A find is **new** — counted in `Scan.new`, kept by `only_new`, added by
`all: true` — when it is not in the inventory, not ignored, and not an
address that exists only inside a lab.

The counters on a scan's record are what the scan saw **when it ran**. They
are written about once a second while it runs (so a scan the process did not
live to finish still says how far it got, and closes as `failed` at the next
start with its finds counted) and are final when it ends. Where a find stands
*now* is `discovery.scan_get`'s to say: `device_id`, `ignored` and the name
it would get are re-evaluated on every read. `planned` is the addresses a
sweep set out to probe, or the addresses the devices a crawl read named:
more than its finds when there were more of them than it may probe;
`probes_sent` counts what was sent, not what was still queued when the scan
was stopped; `devices_read` and `devices_failed` are a crawl's coverage — what
a device that could not be read knows is missing from the finds. A device that
showed none of the tables asked for was not read, though a login worked.
`no_echo` is why this machine could not send the echo requests that were asked
for, to some or all of the addresses: what answers nothing else is missing from
a sweep's finds, and stands among a crawl's without an answer.

## Behaviour

* `targets` are expanded with `sweep::expand_targets` and refused when they
  exceed `max_hosts`, include multicast/broadcast/unspecified addresses, or
  are not private/link-local **unless** `allow_public: true` is passed
  explicitly (and the job log says so): sweeping the Internet from a NOC
  workstation is never what the user meant. An IPv4 address in IPv6 spelling
  (`::ffff:10.0.0.1`) is that IPv4 address, in a target, on the never-scan
  and the ignore list and in a device's tables alike: it is the same host.
* Pipeline per address, bounded concurrency: echo → port check → SNMP with
  every credential the request names, in order, until one answers
  (`sysDescr/sysObjectID/sysName/sysUpTime`) — asked of **every** address,
  so a host that filters ICMP and TCP but answers SNMP (printers, UPSes,
  switches behind an ACL) is found, `via: "snmp"`; each GET is a probe under
  the scan's rate, and so is each connection of the port check, where a long
  list of ports goes out in parts, never more than 256 connections open to one
  address → SSH identification string when 22 is open → reverse DNS
  for what answered → MAC from the workstation's neighbour table + OUI
  vendor. Each step failing is normal; the record says what is known and how.
  A scan with no echo requests, no ports and no SNMP credential is refused.
* A machine that can send no echo request at all (every way is closed to this
  program: `ProbeError::Unsupported`) is no empty network. The first address
  shows it, for IPv4 and IPv6 apart; from then on none is tried and none is
  counted in `probes_sent`, the job log says why, once, the scan keeps the
  reason in `no_echo`, and the search goes on with its ports and SNMP. Nothing
  found that way is said to have ignored an echo request. Where echo requests
  were the only way the scan had, it fails with the reason, and what the
  neighbour table knew is kept with it; a crawl has read its devices all the
  same, and the addresses they named are reported as sent nothing (an
  `address` line of evidence, no `alive` one). An address this machine may not send
  to (a firewall's rule, a broadcast address) is not told from one that does
  not answer.
* On a segment this machine is attached to, a host that ignores every probe
  still answers ARP: one that the neighbour table has an answer from is a find
  as well, `via: "arp"`. Not so an entry somebody typed in, nor an address
  whose hardware address answered for others too: a router that does proxy
  ARP, or a VPN's adapter, answers for whole networks, whether or not a host
  is there. The job log says how many were left out for that.
* Device type: `detect::from_snmp` then `from_banner`. No match → no profile
  (the UI shows "unknown device", the terminal still works with `generic`).
  A role is suggested only from the capabilities a managed device's
  neighbour table reported (a crawl); never from open ports or `sysDescr`.
* A find's **name** (`suggested.name`) is what the device calls itself
  (sysName), else the first label of its reverse-DNS name, else its address;
  always one line of at most 255 characters, whatever an agent says. A
  resolver may give many addresses one name (a wildcard record, a provider's
  generic name): one that several finds of a scan have in reverse DNS gets the
  address appended on each of them, so does a number alone (the first label
  of `5.7.0.10.pool.example`), and `localhost`, which every machine calls
  itself, is no name at all, in DNS or as a sysName. The evidence says which
  it was.
* `discovery.add`: creates devices through `inventory::create`, under the
  names above. Names in the inventory are unique: one that a device already
  has gets the address appended, and of several rows that would join under one
  name each does, with that reason as evidence; a row that is skipped takes
  no name. (Nothing left to call it, because another device has the name with
  the address too: skipped, and the reason says which to rename.) It sets
  `profile`, `monitor.snmp` + the SNMP credential that answered, transport
  `ssh` when 22 is open else `telnet` when 23 is open else `none`. It does not
  log in anywhere. It acts on the
  `addresses` named, or on every new find with `all: true`; an empty list
  without `all` (or both at once) is refused as `invalid`, so a selection
  filtered down to nothing adds nothing. `defaults.monitor: false` adds the
  devices with monitoring switched off (still configured: ping, and SNMP
  with the credential that answered); absent or `true`, they are monitored.
  An agent that answered on another UDP port than 161 is monitored on that
  port (`monitor.snmp_port`). `defaults.transport` other than `ssh`,
  `telnet`, `none` (or empty) is refused. A find already in the inventory,
  inside a lab, or ignored is skipped with its reason, in that order.
* `discovery.scan_delete` writes an audit entry (`discovery.scan_delete`)
  naming the scans deleted — their ids and what they covered — when at least
  one was.
* **Crawl**: for each seed device, `collect::run` neighbours, its ARP cache
  (`use_arp`, on unless switched off; the first 256 entries) and on request
  its routes' next hops (`use_routes`; the first 128, and not those of a route
  that is switched off); the job log says when a
  table was longer. The addresses of the device's own interfaces are read with
  them when nothing has read them yet: its ARP cache lists them beside the
  hosts, and its neighbours name the one that faces them, and none of them is
  a new device. (A device that does not show them is said in the log: it may
  be listed as new at another of its addresses.) Each address not yet in the
  inventory becomes a
  candidate, probed like a scan host (up to `concurrency` at the same time,
  reported in the order of the tables). A crawl probes at most as many as a
  scan may cover, the settings' `max_hosts`: past that a candidate is sent
  nothing and is not among the finds, the job log and `planned` say how many
  there were, and what is managed is still read. With `add: true` candidates
  that are positively identified as network devices are added (with the
  seed's credential and site) once their level is probed — only then does it
  show which of them share a name — and crawled in turn until `depth`. Never
  crawls into a device it could not identify, never tries credentials the user
  did not list, records the path (`path: [seed, …]`, and `told_by`: the
  device, the table and the interfaces) for every found device. Only a
  neighbour table names the device at the other end (`reported_name`); a
  route says which network lies behind its next hop (`prefix`). An address is
  reported once per crawl (per lab, see below). A device that cannot be read
  is said in the log and counted (`devices_failed`), and so is one that shows
  none of those tables; the job log names each table a device did not show, for
  one that could not be read is not an empty one. The crawl carries on.
* **A stopped scan keeps what it found.** Cancelling the job of a sweep or a
  crawl stops the sending at once, in the middle of a probe too, and the
  asking of the resolver after it; the record closes as `cancelled` with its
  finds and counters, and `discovery.finished` says so.
* **A lab device's neighbours are inside its lab.** A candidate a lab device
  (`lab` set, transport `sim`; or an inventory device that reaches a console
  the lab feature serves, see below) reported gets `lab_id` and is never sent
  anything on the real network — no echo, connection, SNMP GET or reverse
  lookup — whatever the probe layer would answer. It is matched only to the
  devices of the same lab, whose interface addresses are read through the
  simulator (`collect::run`, interfaces) when nothing has read them yet; a
  match is reported as managed and crawled through like any managed device.
  One that no lab device holds is reported from the table alone (`via:
  "neighbor"`, `alive: false`, evidence `lab_id`/`lab`), never added and
  never crawled into. Conversely a find on the real network (a sweep, or a
  crawl from a device that is not a lab's) is never matched to a lab device.
  A find stored before this rule — told by a lab device, without `lab_id` —
  is given `lab_id` (and an evidence line saying its answers came from the
  real network) whenever it is read, so it is never added either.
* **A served lab console is a lab device.** `labs.expose` puts one on a real
  port of this machine, and the inventory may hold it as an ordinary SSH or
  Telnet device. It is recognised by the address and port `labs.exposed`
  (asked by name) gives: at that address, at any address of this machine when
  it is served on all of them, as `localhost`, and in a crawl by any name that
  leads there (looked up only on a port where one is served); loopback behind
  a jump host is that host's own and matches none. Its tables and the
  addresses on its interfaces are then the lab's, so a crawl sends nothing to
  them and they hide no host of the real network; only the address it is
  managed at is a real one. A build without the lab feature serves none; when
  the feature is there and answers with an error, a crawl does not start:
  which of its seeds are simulated is not known, so neither is what may be
  sent packets. A console that another installation serves cannot be
  recognised.
* **The leash holds for a crawl too.** A candidate on the real network inside
  the settings' `never_scan` list, or in public address space unless the
  crawl asks for `allow_public` and the settings allow it (otherwise
  `forbidden`), is reported but sent nothing, with the reason as evidence:
  `address`/`settings`, or `address`/`user` when the settings allow public
  space and the crawl did not ask for it.
* A long list of targets, or of devices to crawl from, is named in short in
  the job's title and the audit entry's sentence. The audit entry and the
  scan's record have all the targets; a crawl's record names the first 20
  devices and says how many more there were.
* Results are stored per scan (documents; keep the last 20 scans).
* Every mutation is audited when it changed something: `discovery.scan`,
  `.crawl`, `.add`, `.ignore`, `.unignore`, `.scan_delete`.

Events:

| Topic | Payload |
|---|---|
| `discovery.found` | `{scan_id, host: Found}` — each find as it is made, by sweep and crawl alike, managed or not; at most 200 per scan, which the job log then says |
| `discovery.progress` | `{scan_id, probed, found, streaming: false}` — about once a second after that cap: read the finds with `discovery.scan_get` |
| `discovery.finished` | `{scan_id, summary: {scan_id, state, probed, planned?, found, identified, new, probes_sent, seeds_read?, error?}}` — however it ended; also the job's result |
| `discovery.added` | `{scan_id, device_ids}` |
| `discovery.ignored_changed` | `{ignored: [..]}` or `{unignored: [..]}` |
| `discovery.scans_changed` | `{started: scan_id}` when a sweep or a crawl starts, or `{deleted: n}` |

Settings (section `discovery`), the leash on every scan — a request may ask
for less and never for more (only a longer timeout: that sends nothing more),
and each value is brought into range when it is read: `max_hosts` 4096
(≤ 65536), `rate` 500 (≤ 20000), `concurrency` 64, on Windows 400 (≤ 512),
`timeout_ms` 800 (50–30000), `ports` `"22,23,80,443,161,8291"` (`""`: none),
`allow_public` false, `never_scan` [], `keep_scans` 20 (≤ 200),
`max_crawl_depth` 3 (≤ 8).
`settings.set` refuses (`invalid`) what a scan could not read: a value of the
wrong kind, a `never_scan` entry that is no address or block, ports that are
no ports. Should the section hold such a value all the same, no scan starts
and none is pruned until it is put right: a leash that cannot be read is not
the same as none. At 500 probes a second that each wait 800 ms, 400 are out at
any moment: that is as many addresses at a time as the rate can use, and on
Windows no more than that holds a search back. Elsewhere each probe is a socket
of this process, of which a system may allow as few as 256. A `concurrency`
somebody has set stays, on every system. Of names, one scan asks the resolver
for at most 64 at a time, however many addresses it probes together: that is
one machine, and no rate holds these questions back.

## Tests

Target validation (ranges, caps, public refusal, IPv6 literal); the pipeline
against local fixtures: a TCP listener that prints an SSH banner, the
in-crate SNMP `Agent` answering sysDescr of a known platform (register a test
profile with `detect:` rules), a dead address; a host that answers SNMP
only; `device_id` matching by address and by collected interface IP, and
never across the lab/real-network line; hosts known from ARP alone, and what
answers ARP for a whole network; naming when a resolver gives many
addresses one name, or `localhost`, and in a scan kept from before; limits
that cannot be read; a long list of ports, tried in parts; `discovery.add` naming, duplicates,
transport choice, monitor/SNMP wiring (and `monitor: false`), ignored
addresses, an empty selection refused and `all: true`; evidence sources that
never cite a probe that was not sent; crawl over three fake devices whose
collected neighbours point at each other (depth limits, no loops, path
recording, `add: false` vs `true`) — give the fakes canned `show cdp
neighbors detail` / `show lldp neighbors detail` outputs and a test profile
that parses them; a device that shows one of its tables or none; what is
ignored, and tables longer than a crawl follows; a device met again at another
of its addresses, and one that does not show them; a crawl from devices on the
real network (fakes served over SSH on loopback) and from lab devices (fakes
behind the simulator), the latter sending no packet at all, also when a lab
console is reached over SSH like any device; the leash on crawl candidates;
cancellation mid-scan, of a sweep (while it asks the resolver too) and of a
crawl; how many candidates a crawl probes at once and in all; the cap on
`discovery.found`; rate limiting (count probes per second with an injected
probe layer) and the count of what was really sent; the audit entry of
`scan_delete`; a scan interrupted by a restart.
