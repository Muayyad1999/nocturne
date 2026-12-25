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
| `discovery.suggest` | → `{networks: [{cidr, interface, hosts, address, too_large, needs_allow_public}], gateways: [..], local, max_hosts}` — the workstation's own connected subnets, as starting points (local access only; server mode returns the server's) |
| `discovery.scan` | `ScanRequest` → `{job_id, scan_id}` |
| `discovery.scans` | `{limit?: 50 (≤ 500)}` → `[{id, kind: sweep\|crawl, targets, note, job_id, started_at, finished_at?, state: running\|finished\|cancelled\|failed, error?, planned, probed, found, identified, new, probes_sent, allow_public, devices_read?, devices_failed?}]`, newest first |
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
    concurrency: u32,                // addresses in flight, default 64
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
*now* is `discovery.scan_get`'s to say: `device_id` and `ignored` are
re-evaluated on every read. `planned` is the addresses a sweep set out to
probe, or the addresses the devices a crawl read had in their tables;
`probes_sent` counts what was sent, not what was still queued when the scan
was stopped; `devices_read` and `devices_failed` are a crawl's coverage — what
a device that could not be read knows is missing from the finds.

## Behaviour

* `targets` are expanded with `sweep::expand_targets` and refused when they
  exceed `max_hosts`, include multicast/broadcast/unspecified addresses, or
  are not private/link-local **unless** `allow_public: true` is passed
  explicitly (and the job log says so): sweeping the Internet from a NOC
  workstation is never what the user meant.
* Pipeline per address, bounded concurrency: echo → port check → SNMP with
  every credential the request names, in order, until one answers
  (`sysDescr/sysObjectID/sysName/sysUpTime`) — asked of **every** address,
  so a host that filters ICMP and TCP but answers SNMP (printers, UPSes,
  switches behind an ACL) is found, `via: "snmp"`; each GET is a probe under
  the scan's rate → SSH identification string when 22 is open → reverse DNS
  for what answered → MAC from the workstation's neighbour table + OUI
  vendor. Each step failing is normal; the record says what is known and how.
  A scan with no echo requests, no ports and no SNMP credential is refused.
* Device type: `detect::from_snmp` then `from_banner`. No match → no profile
  (the UI shows "unknown device", the terminal still works with `generic`).
  A role is suggested only from the capabilities a managed device's
  neighbour table reported (a crawl); never from open ports or `sysDescr`.
* `discovery.add`: creates devices through `inventory::create` (name =
  sysName, else reverse-DNS short name, else the address; a name that a
  device or an earlier row of the same import has gets the address appended,
  with that reason as evidence), sets `profile`, `monitor.snmp` + the SNMP
  credential that answered, transport `ssh` when 22 is open else `telnet`
  when 23 is open else `none`. It does not log in anywhere. It acts on the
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
  its routes' next hops (`use_routes`; the first 128). Each address not yet
  in the inventory becomes a candidate, probed like a scan host (at most 4096
  per crawl, up to `concurrency` at the same time, reported in the order of
  the tables); with `add: true` candidates that are positively identified as
  network devices are added (with the seed's credential and site) and crawled
  in turn until `depth`. Never crawls into a device it could not identify,
  never tries credentials the user did not list, records the path (`path:
  [seed, …]`, and `told_by`: the device, the table and the interfaces) for
  every found device. Only a neighbour table names the device at the other
  end (`reported_name`); a route says which network lies behind its next hop
  (`prefix`). An address is reported once per crawl (per lab, see
  below). A device that cannot be read is said in the log and counted
  (`devices_failed`); the crawl carries on.
* **A stopped scan keeps what it found.** Cancelling the job of a sweep or a
  crawl stops the sending at once, in the middle of a probe too; the record
  closes as `cancelled` with its finds and counters, and
  `discovery.finished` says so.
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
| `discovery.scans_changed` | `{deleted}` |

Settings (section `discovery`), the leash on every scan — a request may ask
for less and never for more (only a longer timeout: that sends nothing more),
and each value is brought into range when it is read: `max_hosts` 4096
(≤ 65536), `rate` 500 (≤ 20000), `concurrency` 64 (≤ 512), `timeout_ms` 800
(50–30000), `ports` `"22,23,80,443,161,8291"`, `allow_public` false,
`never_scan` [], `keep_scans` 20 (≤ 200), `max_crawl_depth` 3 (≤ 8).

## Tests

Target validation (ranges, caps, public refusal, IPv6 literal); the pipeline
against local fixtures: a TCP listener that prints an SSH banner, the
in-crate SNMP `Agent` answering sysDescr of a known platform (register a test
profile with `detect:` rules), a dead address; a host that answers SNMP
only; `device_id` matching by address and by collected interface IP, and
never across the lab/real-network line; `discovery.add` naming, duplicates,
transport choice, monitor/SNMP wiring (and `monitor: false`), ignored
addresses, an empty selection refused and `all: true`; evidence sources that
never cite a probe that was not sent; crawl over three fake devices whose
collected neighbours point at each other (depth limits, no loops, path
recording, `add: false` vs `true`) — give the fakes canned `show cdp
neighbors detail` / `show lldp neighbors detail` outputs and a test profile
that parses them; a crawl from devices on the real network (fakes served over
SSH on loopback) and from lab devices (fakes behind the simulator), the
latter sending no packet at all, also when a lab console is reached over SSH
like any device; the leash on crawl candidates; cancellation mid-scan, of a
sweep and of a crawl; how many candidates a crawl probes at once; the cap on
`discovery.found`; rate limiting (count probes per second with an injected
probe layer) and the count of what was really sent; the audit entry of
`scan_delete`; a scan interrupted by a restart.
