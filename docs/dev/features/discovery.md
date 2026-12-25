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
| `discovery.scans` | `{limit?}` → `[{id, kind, targets, note, job_id, started_at, finished_at?, state, error?, planned, probed, found, identified, new, probes_sent, allow_public}]` |
| `discovery.scan_get` | `{scan_id, only_new?, query?, limit?: 1000 (≤ 5000), cursor?}` → `{scan, hosts: [Found], total}` (also while running — hosts appear as they answer; event `discovery.found`). `cursor` is the number of finds already received, as a decimal string; `total` counts what matched the filters before paging, and a page shorter than `limit` is the last. `only_new` keeps the finds that are *new* (see below) |
| `discovery.preview` | the params of `discovery.add` → `{scan_id, rows: [{address, name, profile, transport, site, role, tags, monitor, monitor_snmp, snmp_credential_id?, credential_id?, status: new\|skip, reason?, evidence}], new, skipped}` — exactly what `discovery.add` would do, creating nothing |
| `discovery.add` | `{scan_id, addresses: [..] \| all: true, defaults: {site?, role?, tags?, credential_id?, transport?: ssh\|telnet\|none, monitor?: bool}}` → `{created: [device_id], skipped: [{address, reason}]}` |
| `discovery.ignore` | `{addresses}` / `discovery.ignored` / `discovery.unignore` — addresses the user never wants offered again |
| `discovery.scan_delete` | `{scan_ids}` → `{deleted}` — stops a scan that still runs, then forgets it and its finds |
| `discovery.crawl` | `{seed_device_ids?: all, depth?: 2, credential_ids?: [..], add?: false, use_arp?: true, use_routes?: false, ports?, allow_public?: false, note?}` → `{job_id, scan_id}` |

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
    snmp: Option<{credential_id, credential_name, sys_name, sys_descr, sys_object_id, uptime_s?}>,
    ssh_banner?,
    profile?: {id, name, method: snmp|banner, evidence},   // detected device type, if any
    suggested: {name, transport: ssh|telnet|none, role, profile, site, snmp_credential_id?},  // what `discovery.add` would create
    device_id?, device_name?,                         // already in the inventory (matched by address or by a collected interface IP)
    ignored: bool,
    path: [device name],                              // crawl: the managed devices that led here, seed first
    told_by?: {device_id, device_name, protocol, local_interface, remote_interface, reported_name, capabilities},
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
`inventory`, `lab`, `settings`, `user` (the import's choice), `address` (a
name that is only the address) or `default` (nothing was measured: a port
nobody tried is not a closed port).

A find is **new** — counted in `Scan.new`, kept by `only_new`, added by
`all: true` — when it is not in the inventory, not ignored, and not an
address that exists only inside a lab.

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
  Role suggestion from sysDescr/profile where honest (a profile may say what
  it is; do not guess from open ports).
* `discovery.add`: creates devices through `inventory::create` (name =
  sysName, else reverse-DNS short name, else the address; duplicates by
  name get the address appended), sets `profile`, `monitor.snmp` + the SNMP
  credential that answered, transport `ssh` when 22 is open else `telnet`
  when 23 is open else `none`. It does not log in anywhere. It acts on the
  `addresses` named, or on every new find with `all: true`; an empty list
  without `all` (or both at once) is refused as `invalid`, so a selection
  filtered down to nothing adds nothing. `defaults.monitor: false` adds the
  devices with monitoring switched off (still configured: ping, and SNMP
  with the credential that answered); absent or `true`, they are monitored.
  `defaults.transport` other than `ssh`, `telnet`, `none` (or empty) is
  refused. A find already in the inventory, inside a lab, or ignored is
  skipped with its reason, in that order.
* `discovery.scan_delete` writes an audit entry (`discovery.scan_delete`)
  naming the scans deleted — their ids and what they covered — when at least
  one was.
* **Crawl**: for each seed device, `collect::run` neighbours (and
  `arp` when `depth > 1` is asked for edge devices only if cheap); each
  neighbour's management address not yet in the inventory becomes a
  candidate, probed like a scan host; with `add: true` candidates that are
  positively identified as network devices are added (with the seed's
  credential and site) and crawled in turn until `depth`. Never crawls into
  a device it could not identify, never tries credentials the user did not
  list, records the path (`path: [seed, …]`, and `told_by`: the device, the
  table and the interfaces) for every found device. An address is reported
  once per crawl (per lab, see below).
* **A lab device's neighbours are inside its lab.** A candidate a lab device
  (`lab` set, transport `sim`) reported gets `lab_id` and is never sent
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
* **The leash holds for a crawl too.** A candidate on the real network inside
  the settings' `never_scan` list, or in public address space unless the
  crawl asks for `allow_public` and the settings allow it (otherwise
  `forbidden`), is reported but sent nothing, with the reason as evidence
  (`address`/`settings`).
* Results are stored per scan (documents; keep the last 20 scans).
* Events: `discovery.found {scan_id, host: Found}` (throttled),
  `discovery.finished {scan_id, summary}`.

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
latter sending no packet at all; the leash on crawl candidates; cancellation
mid-scan; rate limiting (count probes per second with an injected probe
layer); the audit entry of `scan_delete`.
