# Spec: `nocturne-netsim` — the lab simulator

`nocturne-netsim` is the engine behind Nocturne's **Lab**: a Packet-Tracer-style
network simulator. Users drag routers, switches and hosts onto a canvas, cable
them, and configure them through a realistic industry-standard ("IOS-style")
CLI. The same simulated devices are also registered in the NOC inventory, so
every other feature (terminal, discovery, monitoring, backups, change pipeline,
AI agent) can be exercised end to end without touching real hardware.

That second use is why fidelity matters: Nocturne's *real* device driver logs in
to a simulated device over an in-process transport and treats it exactly like a
physical switch — prompt detection, `terminal length 0`, `show` output parsed
with the public ntc-templates TextFSM library, `configure terminal`, error
detection, `write memory`.

## Hard constraints

* **Pure, synchronous, deterministic.** No threads, no tokio, no wall clock, no
  file or network IO. All randomness comes from one seeded PRNG stored in the
  lab (write a tiny xorshift; do not add a `rand` dependency). Same inputs ⇒
  byte-identical outputs. The host drives time with `Lab::advance`.
* **`Lab: Send`.** The host wraps it in an actor. No `Rc`/`RefCell` in the public
  surface (index-based arenas internally are ideal).
* **Never panics** on any console input or API call sequence: no `unwrap` on
  user-controlled data, no slicing by unchecked indices, checked arithmetic on
  parsed numbers. There is a fuzz-style test (below) that enforces this.
* Dependencies: `serde`, `serde_json`, `indexmap`, `thiserror` only (already in
  `Cargo.toml`). Ask before adding anything else — prefer writing the 30 lines.
* No trademarks in emitted text: the CLI is "IOS-style", the software banner is
  Nocturne's own (see *show version*).

## Public API (contract — the app crate is written against this)

Everything below is re-exported from the crate root. Names and shapes are fixed;
you may add fields/variants/helpers, but do not rename or remove.

```rust
pub type NodeId = u32;      // stable for the life of the lab, never reused
pub type LinkId = u32;
pub type ConsoleId = u32;
pub type FlowId = u32;
pub type FaultId = u32;
pub type TraceId = u32;
/// Simulated time in microseconds since the lab was created.
pub type SimTime = u64;

// ---------------------------------------------------------------- lab file
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct LabSpec {
    pub name: String,
    pub description: String,
    pub nodes: Vec<NodeSpec>,
    pub links: Vec<LinkSpec>,
    pub notes: Vec<NoteSpec>,
    pub flows: Vec<FlowSpec>,
    pub seed: u64,
    pub rf: Vec<RfSource>,          // what else is in the lab's air; left out of the file when empty
}
#[serde(default)]
pub struct NodeSpec {
    pub name: String,               // unique; also the initial hostname
    pub model: String,              // key into `catalog()`
    pub x: f32, pub y: f32,
    pub powered: bool,              // default true
    pub startup_config: Option<String>,  // network devices: CLI config text
    pub host: Option<HostConfig>,        // end hosts
    pub options: NodeOptions,            // left out of the file while all are off
}
#[serde(default)]
pub struct NodeOptions {          // how the node behaves where the real platform is not known;
    pub accepts_disallowed: bool, // read by the lab radio only (see *The lab radio*, its options)
    pub list_change_restarts: bool, pub same_value_restarts: bool, pub retune_after_ms: u32,
    pub software: Option<String>, pub unmarked_radar: Option<u32>, pub site: Option<String>,
    pub station_ports: bool,
}
#[serde(default)]
pub struct HostConfig {
    pub dhcp: bool,
    pub ip: Option<String>,         // "192.168.1.10"
    pub mask: Option<String>,       // "255.255.255.0"
    pub gateway: Option<String>,
    pub dns: Option<String>,
    pub extra_ips: Vec<String>,     // "8.8.8.8/32" style extra addresses (for `internet`)
    pub services: Vec<String>,      // "http", "dns", "dhcp", "tftp", "syslog", "ntp", "ssh", "telnet"
}
pub struct LinkSpec { pub a: Endpoint, pub b: Endpoint, pub cable: CableKind }
pub struct Endpoint { pub node: String, pub interface: String }   // by node *name*
pub enum CableKind { Auto, Copper, Fiber, Console,                 // serde: lowercase
                     Radio { path_loss_db: f64 } }                 // {"radio": {"path_loss_db": 78.0}}
pub struct NoteSpec { pub x: f32, pub y: f32, pub w: f32, pub h: f32, pub text: String, pub color: String }
pub struct FlowSpec {             // background traffic that moves interface counters
    pub name: String,
    pub src: String,              // node name
    pub dst_ip: String,
    pub bps: u64,                 // average rate
    pub pattern: FlowPattern,     // Constant | Sine { period_s } | Burst { on_s, off_s }
    pub enabled: bool,
    pub dscp: Option<u8>,         // the marking the traffic carries, 0-63; None = none stated,
                                  // and the traffic goes out unmarked: DSCP 0. Not written to
                                  // the lab file when None, so older files load and save
                                  // unchanged (see *Quality of service*)
}
pub struct RfSource {             // a transmitter one lab radio hears (see *The air*)
    pub node: String,             // the radio node it is heard at; required, as are centre and level
    pub centre_mhz: u32,          // 1000 to 100000
    pub width_mhz: u32,           // 5 | 10 | 20 | 40 | 80 | 160; default 20
    pub level_dbm: f64,           // -120 to 0, over its whole width
    pub decodable: bool,          // a scan can read its name; default true
    pub busy: RfBusy,             // default always
    pub penalty: Option<f64>,     // 0 to 60 dB off the signal-to-noise, in no printed figure
    pub control_mhz: Option<u32>, // the 20 MHz a scan finds it on; default the lowest of its width
    pub address: Option<String>, pub ssid: Option<String>, pub name: Option<String>,
                                  // what a scan prints; the seventh of the list is by default
                                  // "02:00:5e:20:00:07", "NEIGHBOR", "nb-7"
}
pub enum RfBusy {                 // the share of the seconds it transmits in, 0 to 1
    Constant(f64),                // {"constant": 0.6}
    Weekly(Vec<f64>),             // {"weekly": [168 shares]}, from Monday 00:00 to 01:00 on
}

// ---------------------------------------------------------------- catalog
pub struct ModelInfo {
    pub id: String,               // "router", "switch", "switch-l3", "pc", ...
    pub kind: NodeKind,
    pub label: String,            // "Router (4 × GE)"
    pub description: String,
    pub interfaces: Vec<String>,  // full interface names in display order
    pub cli: CliKind,             // Ios | Host | None
}
pub enum NodeKind { Router, Switch, L3Switch, Firewall, AccessPoint, Pc, Laptop, Server, Printer, Phone, Cloud, Nms }
pub fn catalog() -> Vec<ModelInfo>;        // every model but the lab radio
pub fn radio_catalog() -> Vec<ModelInfo>;  // the lab radio's model, which catalog() leaves out

// ---------------------------------------------------------------- the lab
impl Lab {
    pub fn new(name: &str) -> Lab;
    pub fn from_spec(spec: &LabSpec) -> Result<Lab, LabError>;
    /// Round-trips: `Lab::from_spec(&lab.to_spec())` behaves identically.
    /// `startup_config` in the result is the device's *startup* config.
    pub fn to_spec(&self) -> LabSpec;
    pub fn name(&self) -> &str;

    // -- editing ----------------------------------------------------------
    pub fn add_node(&mut self, model: &str, name: Option<&str>, x: f32, y: f32) -> Result<NodeId, LabError>;
    pub fn remove_node(&mut self, id: NodeId) -> Result<(), LabError>;      // also removes its links
    pub fn rename_node(&mut self, id: NodeId, name: &str) -> Result<(), LabError>;
    pub fn move_node(&mut self, id: NodeId, x: f32, y: f32);
    pub fn set_power(&mut self, id: NodeId, on: bool);                     // off: running config lost, on: boots startup
    pub fn node_options(&self, id: NodeId) -> Option<NodeOptions>;
    pub fn set_node_options(&mut self, id: NodeId, options: NodeOptions) -> Result<(), LabError>;
    pub fn set_host_config(&mut self, id: NodeId, cfg: HostConfig) -> Result<(), LabError>;
    pub fn host_config(&self, id: NodeId) -> Option<HostConfig>;
    pub fn add_link(&mut self, a: NodeId, a_if: &str, b: NodeId, b_if: &str, cable: CableKind) -> Result<LinkId, LabError>;
    pub fn remove_link(&mut self, id: LinkId) -> Result<(), LabError>;
    pub fn free_interfaces(&self, id: NodeId) -> Vec<String>;
    pub fn node_by_name(&self, name: &str) -> Option<NodeId>;
    pub fn node_by_ip(&self, ip: std::net::Ipv4Addr) -> Option<NodeId>;
    pub fn set_notes(&mut self, notes: Vec<NoteSpec>);
    /// What transmits in the lab's air besides its own radios, as given and
    /// with every address and name written out.
    pub fn rf_sources(&self) -> Vec<RfSource>;
    /// Replace it from this instant on: all of it, or nothing when one cannot be.
    pub fn set_rf_sources(&mut self, sources: Vec<RfSource>) -> Result<(), LabError>;

    // -- time -------------------------------------------------------------
    pub fn now(&self) -> SimTime;
    /// Run the simulation forward by `micros`. Cheap when idle.
    pub fn advance(&mut self, micros: u64);
    /// Advance until the control plane is quiescent (STP/OSPF/DHCP settled),
    /// bounded by `max_micros`. Used after loading a lab and by tests.
    pub fn settle(&mut self, max_micros: u64);

    // -- interactive consoles (raw terminal bytes, like a serial console) --
    pub fn console_open(&mut self, node: NodeId) -> Result<ConsoleId, LabError>;
    pub fn console_input(&mut self, console: ConsoleId, data: &[u8]);
    pub fn console_output(&mut self, console: ConsoleId) -> Vec<u8>;       // drains pending output
    pub fn console_resize(&mut self, console: ConsoleId, cols: u16, rows: u16);
    pub fn console_close(&mut self, console: ConsoleId);

    // -- automation helpers (no terminal emulation) -------------------------
    /// Run one privileged-EXEC command with paging off and return its output.
    /// Long-running commands (ping, traceroute) are run to completion by
    /// advancing simulated time internally, for ten simulated minutes at most;
    /// one that is stopped then ends its output with
    /// `% stopped after ten simulated minutes: the command was still running`.
    pub fn exec(&mut self, node: NodeId, command: &str) -> Result<String, LabError>;
    /// Apply configuration lines in global config mode.
    pub fn configure(&mut self, node: NodeId, lines: &[String]) -> Result<ConfigOutcome, LabError>;
    pub fn running_config(&self, node: NodeId) -> Result<String, LabError>;
    pub fn startup_config(&self, node: NodeId) -> Result<String, LabError>;

    // -- inspection ---------------------------------------------------------
    pub fn snapshot(&self) -> LabSnapshot;
    pub fn node_tables(&self, node: NodeId) -> Result<NodeTables, LabError>;
    pub fn metrics(&self, node: NodeId) -> Result<NodeMetrics, LabError>;

    // -- instant probes (no simulated time passes, no trace events) ---------
    pub fn probe_ping(&mut self, from: NodeId, dst: std::net::Ipv4Addr) -> ProbeResult;
    pub fn probe_tcp(&mut self, from: NodeId, dst: std::net::Ipv4Addr, port: u16) -> ProbeResult;

    // -- simulation mode ------------------------------------------------------
    pub fn set_capture(&mut self, on: bool);          // record PacketEvents
    pub fn start_trace(&mut self, from: NodeId, dst: std::net::Ipv4Addr, pdu: PduKind) -> Result<TraceId, LabError>;
    pub fn take_events(&mut self) -> Vec<LabEvent>;   // drains

    // -- traffic and faults ---------------------------------------------------
    pub fn add_flow(&mut self, flow: FlowSpec) -> Result<FlowId, LabError>;
    pub fn remove_flow(&mut self, id: FlowId);
    pub fn flows(&self) -> Vec<(FlowId, FlowSpec, FlowState)>;
    pub fn inject(&mut self, fault: Fault) -> Result<FaultId, LabError>;
    pub fn clear_fault(&mut self, id: FaultId);
    pub fn faults(&self) -> Vec<(FaultId, Fault)>;
}

pub struct ConfigOutcome { pub lines: Vec<ConfigLineResult>, pub ok: bool }
pub struct ConfigLineResult { pub line: String, pub output: String, pub error: bool }

pub struct LabSnapshot {
    pub name: String, pub description: String, pub now: SimTime,
    pub nodes: Vec<NodeView>, pub links: Vec<LinkView>, pub notes: Vec<NoteSpec>,
}
pub struct NodeView {
    pub id: NodeId, pub name: String, pub hostname: String, pub model: String, pub kind: NodeKind,
    pub x: f32, pub y: f32, pub powered: bool, pub cli: CliKind,
    pub interfaces: Vec<IfView>,
    pub mgmt_ip: Option<String>,      // best address to manage the device on
}
pub struct IfView {
    pub name: String, pub short: String,          // "GigabitEthernet0/1", "Gi0/1"
    pub link: Option<LinkId>, pub admin_up: bool, pub oper_up: bool,
    pub light: Light,                              // Green | Amber | Red | Off
    pub ip: Option<String>,                        // "10.0.0.1/24"
    pub mode: String,                              // "access 10" | "trunk" | "routed" | "host" | ""
    pub description: String,
}
pub struct LinkView { pub id: LinkId, pub a: NodeId, pub a_if: String, pub b: NodeId, pub b_if: String,
                      pub cable: CableKind, pub up: bool, pub a_light: Light, pub b_light: Light,
                      pub bps_ab: u64, pub bps_ba: u64 }          // current simulated rate each way

pub struct NodeTables {           // all rows are plain structs with String/number fields, Serialize
    pub routes: Vec<RouteRow>,    // code ("C","S","O","O IA","R","S*"), prefix, ad, metric, next_hop, interface
    pub arp: Vec<ArpRow>,         // ip, mac, interface, age_s
    pub mac: Vec<MacRow>,         // vlan, mac, kind, port
    pub vlans: Vec<VlanRow>,      // id, name, status, ports
    pub stp: Vec<StpRow>,         // vlan, interface, role, state, cost, root_id, bridge_id, is_root
    pub neighbors: Vec<NeighborRow>, // protocol, local_if, device, remote_if, platform, mgmt_ip
    pub ospf_neighbors: Vec<OspfNeighborRow>,
    pub dhcp_bindings: Vec<DhcpRow>,
    pub nat: Vec<NatRow>,
}
pub struct NodeMetrics {
    pub hostname: String, pub uptime_s: u64, pub cpu_pct: f32,
    pub mem_used: u64, pub mem_total: u64, pub temperature_c: f32,
    pub interfaces: Vec<IfCounters>,
}
pub struct IfCounters {
    pub name: String, pub description: String, pub admin_up: bool, pub oper_up: bool,
    pub speed_bps: u64, pub mtu: u32,
    pub in_octets: u64, pub out_octets: u64, pub in_pkts: u64, pub out_pkts: u64,
    pub in_errors: u64, pub out_errors: u64, pub in_discards: u64, pub out_discards: u64,
    pub crc: u64, pub last_change: SimTime,
}

pub struct ProbeResult { pub ok: bool, pub rtt_us: u64, pub hops: Vec<ProbeHop>, pub reason: String }
pub struct ProbeHop { pub node: NodeId, pub name: String, pub in_if: String, pub out_if: String, pub note: String }
pub enum PduKind { Icmp, Tcp { port: u16 }, Udp { port: u16 } }

pub enum LabEvent {
    LinkState { link: LinkId, up: bool },
    Syslog { node: NodeId, time: SimTime, severity: u8, facility: String, mnemonic: String, message: String, line: String },
    Packet(PacketEvent),
    NodeChanged { node: NodeId },         // config or tables changed: host should refresh views
    TraceDone { trace: TraceId, ok: bool, summary: String },
}
pub struct PacketEvent {
    pub trace: Option<TraceId>, pub pdu: u64, pub seq: u32, pub time: SimTime,
    pub kind: PacketEventKind,            // Created | Forwarded | Received | Delivered | Dropped
    pub at: NodeId, pub from: Option<NodeId>, pub link: Option<LinkId>,
    pub protocol: String,                 // "ARP", "ICMP", "DHCP", "OSPF", "STP", "TCP", "UDP", "CDP"
    pub summary: String,                  // "ICMP echo request 10.0.0.2 → 10.0.1.5"
    pub layers: Vec<LayerInfo>,           // OSI-style breakdown for the inspector
    pub decision: String,                 // plain-English: what this device did and why
}
pub struct LayerInfo { pub layer: u8, pub title: String, pub lines: Vec<String> }

pub enum Fault {
    LinkDown { link: LinkId },
    InterfaceErrors { node: NodeId, interface: String, crc_per_s: u32 },
    PacketLoss { link: LinkId, percent: u8 },
    Flapping { link: LinkId, period_s: u32 },
    HighCpu { node: NodeId, percent: u8 },
    PowerOff { node: NodeId },
    DuplexMismatch { link: LinkId },
    Radar { node: NodeId, control_mhz: u32 },   // the lab radio's, as are the two below
    ScanNeverEnds { node: NodeId },
    Interferer { source: RfSource },
    // the lab radio's schedule, settings and clock (see its *Faults*)
    GuardRunsAtOnce { node: NodeId },
    GuardRunsLate { node: NodeId, by_s: u32 },
    GuardDueEarly { node: NodeId },
    GuardNoNextRun { node: NodeId },
    GuardKeepsEntry { node: NodeId },
    GuardRemoveKeepsEntry { node: NodeId },
    GuardStopsAfterRemove { node: NodeId },
    SettingNotTaken { node: NodeId, property: String },
    SetAlsoChanges { node: NodeId, property: String },
    ClockStep { node: NodeId, by_s: i64 },
}

pub mod air_tables;               // the tables the lab's air is worked out from (see *The air*)
```

All public structs derive `Serialize, Deserialize, Clone, Debug` (enums as
`snake_case` strings / externally tagged with `snake_case`), because the app
forwards them straight to the UI as JSON.

## Model catalog (minimum)

| id | kind | interfaces | notes |
|---|---|---|---|
| `router` | Router | `GigabitEthernet0/0`–`0/3` | routed ports only |
| `router-8` | Router | `GigabitEthernet0/0`–`0/7` | |
| `switch` | Switch | `FastEthernet0/1`–`0/24`, `GigabitEthernet0/1`–`0/2` | L2 only, mgmt via `interface Vlan1` + `ip default-gateway` |
| `switch-l3` | L3Switch | `GigabitEthernet1/0/1`–`1/0/24`, `TenGigabitEthernet1/1/1`–`1/1/4` | `ip routing`, SVIs, `no switchport` |
| `firewall` | Firewall | `GigabitEthernet0/0`–`0/3` | router personality (ACL/NAT focus), different icon |
| `ap` | AccessPoint | `GigabitEthernet0` + `Dot11Radio0` | transparent bridge; no CLI |
| `radio-bridge` | AccessPoint | `GigabitEthernet0` + `Dot11Radio0` (+ `BVI1`) | the lab radio (below); IOS-style CLI; **not in `catalog()`**, offered by `radio_catalog()` |
| `pc`, `laptop`, `printer`, `phone` | hosts | `Ethernet0` | host shell (not printer/phone) |
| `server` | Server | `Ethernet0` | host shell + services |
| `cloud` | Cloud | `Ethernet0`–`Ethernet3` | "the Internet": answers for its `extra_ips`, routes between its ports |
| `nms` | Nms | `Ethernet0` | the Nocturne management station itself |

## Dataplane (what must really be simulated)

Frames are simulated hop by hop through an event queue (link latency ~ tens of
microseconds; devices process in ~1 µs steps). The *same forwarding functions*
must back both the timed simulation and the instant `probe_*` walkers, so the
two can never disagree.

**Layer 1/2**
* Link state: up only if both nodes powered, both interfaces `no shutdown`, no
  fault. Speed/duplex config; a `DuplexMismatch` fault produces late-collision
  style input errors under load.
* Ethernet switching with per-VLAN MAC learning and aging (300 s), flooding of
  unknown unicast/broadcast, access ports, 802.1Q trunks (`allowed vlan` list
  incl. `add`/`remove`/`except`/`all`/`none`, native VLAN, VLAN must exist and
  be active to forward), `switchport mode access|trunk|dynamic auto|desirable`
  with a simple DTP outcome, `switchport nonegotiate`.
* Spanning tree (PVST-style, per VLAN): root election by priority+MAC, path
  cost by speed, root/designated/alternate roles, blocking of redundant links,
  `spanning-tree vlan N priority|root primary|root secondary`, `portfast`,
  `bpduguard` (err-disable). New links go Amber (listening/learning) before
  Green; make the forward delay short by default (2 s total) with
  `Lab::set_realistic_timers(bool)` to opt into 30 s.
* EtherChannel: `channel-group N mode on|active|passive|desirable|auto` →
  `Port-channelN`; bundle forms only if both sides are compatible; STP and
  switchport config live on the Port-channel.
* Port security (max MACs, sticky, violation shutdown/restrict/protect) with
  `err-disabled` state and `errdisable recovery` not required (manual
  `shutdown`/`no shutdown` recovers).
* CDP and LLDP neighbor tables (CDP on by default, `lldp run` to enable LLDP;
  `no cdp run`, per-interface `no cdp enable`).

**Layer 3**
* IPv4 only (accept and store IPv6 config lines so configs round-trip, but do
  not forward IPv6).
* ARP with cache + timeout; the first packet to an unresolved next hop is
  dropped while ARP resolves (so the first `ping` shows `.!!!!`). Proxy ARP off.
* Routed interfaces, loopbacks, 802.1Q subinterfaces (`encapsulation dot1Q N
  [native]`), SVIs (`interface VlanN`, up only when the VLAN exists and has an
  up port in it), L3 switch `ip routing` / `no switchport`.
* Routing table with longest-prefix match, administrative distance, recursive
  static routes, `ip route … <next-hop|interface> [distance]`, default route,
  floating statics, `ip default-gateway` for L2 switches and hosts.
* OSPFv2: `router ospf <pid>`, `router-id`, `network … area`, `passive-interface
  [default]`, `default-information originate [always]`, `redistribute static|
  connected [subnets]`, interface `ip ospf cost|priority|hello-interval|
  dead-interval`, `ip ospf <pid> area <a>`, reference bandwidth; multi-area with
  inter-area (`O IA`) routes through ABRs. Adjacency requires L2 adjacency on
  the same subnet, matching area/timers/MTU and a non-passive interface.
  Computing adjacencies + SPF analytically on every topology/config change is
  fine (you do not need to exchange real LSAs), but neighbor state must move
  through timed states so `show ip ospf neighbor` and the `%OSPF-5-ADJCHG`
  syslog look right and dead-interval expiry takes time.
* RIP v2 (`router rip`, `version 2`, `network`, `no auto-summary`,
  `passive-interface`, `default-information originate`).
* Static + OSPF + RIP coexist with correct administrative distances.
* ACLs: numbered and named, standard and extended (`permit|deny
  ip|icmp|tcp|udp`, `host`, `any`, wildcard masks, `eq|gt|lt|range` ports,
  `established`, `log`), sequence numbers, hit counters, `ip access-group …
  in|out`, `access-class` on vty lines, implicit deny.
* NAT: `ip nat inside|outside`, static `ip nat inside source static`, dynamic
  pool, PAT `overload` on an interface, translation table with timeouts.
* DHCP: server pools (`network`, `default-router`, `dns-server`, `lease`,
  `ip dhcp excluded-address`), bindings; `ip helper-address` relay; DHCP client
  on hosts and on router interfaces (`ip address dhcp`).
* ICMP echo, unreachable (net/host/admin-prohibited), TTL exceeded; TTL
  decrement; traceroute works (UDP probes on network devices, ICMP on hosts).
* HSRP v1/v2 basics (`standby <g> ip|priority|preempt`): virtual IP/MAC,
  active/standby election, failover.
* TCP is modelled only as "can a SYN reach an open port and the SYN-ACK get
  back" (for `probe_tcp`, `telnet`/`ssh` from a host or device to a vty, ACL
  `established`).

**Flows.** A `FlowSpec` does not emit packets. Each tick the simulator resolves
(and caches until the topology/config changes) the forwarding path with the
instant walker and adds `rate × dt` to every interface counter on the path,
both directions (assume 10 % return traffic). Broken path ⇒ counters stop and
the dropping interface counts discards. `LinkView::bps_*` and
`show interfaces` 5-minute rates derive from this.

On the way the traffic meets what holds real traffic back: an interface sends
no more than its speed (without a policy the excess is tail-dropped from every
flow alike and counted as output drops), and a service policy polices, shapes
and queues it (*Quality of service* below). What is dropped at one point is not
offered to the points behind it, and the return traffic answers what arrived:
a tenth of the delivered rate, not of the offered one.
`FlowState` says both: `current_bps` is what the flow offers in this tick, and
`delivered_bps` what of it reaches its destination.

When the last flow is removed the tick goes on until nothing shows its traffic
any more: link rates and queue depths are zero a tick later, and the smoothed
rates run down as they would on a device whose traffic has stopped, instead of
standing at their last value. Then the tick stops.

**Device health.** CPU = small seeded noise + a term proportional to forwarded
traffic + `HighCpu` faults; memory mostly static; `uptime` = time since boot.

## Quality of service

The modular QoS command line, so that a lab has per-class statistics to read,
chart and alert on, and a QoS change can be rehearsed. Contract across crates:
`docs/dev/spec-qos.md`.

**Configuration** (syntax from Cisco's command reference, below):

* `class-map [match-all | match-any] NAME` → `(config-cmap)#`: `match [ip]
  dscp V [V …]` (up to eight names or numbers), `match access-group {N | name
  NAME}`, `match any`, `description`.
* `policy-map NAME` → `(config-pmap)#`: `class {NAME | class-default}` →
  `(config-pmap-c)#`, `description`. In a class: `priority [KBPS | percent
  N]`, `bandwidth {KBPS | percent N}`, `police [cir] BPS [conform-action
  transmit exceed-action drop]`, `shape average BPS` (1 000 to
  1 000 000 000 bit/s: "The value must be between 1,000 and 1,000,000,000
  bits per second" from IOS 15.2(1)T on, command reference, `shape
  (policy-map class)`; the lab's routers run 15.9(3)M), `set dscp V`,
  `service-policy CHILD` (three levels at most). `exit` from a class returns
  to the policy map; `class OTHER` from inside a class moves to it.
* `service-policy {input | output} NAME` on a physical interface.
* On a switch (`switch`, `switch-l3`): `mls qos`, QoS globally on (off by
  default), and on a physical port `mls qos trust {dscp | cos}`. A router
  has neither. What they do is under *Classification*. `mls qos` is written
  just before the spanning-tree lines, a port's trust in its section.
* Rendered in `show running-config` between spanning tree and the interfaces:
  class maps, `!`, policy maps (a policy applied inside another is written
  before it, so the text can be typed back), `!`. `class-default` is always the
  last class. A configuration without QoS renders exactly as before.

Refused, like any other line the model has nothing behind (the change pipeline
relies on that): every other MQC command (`random-detect`, `fair-queue`,
`queue-limit`, `bandwidth remaining`, `shape peak`, policer actions other than
transmit/drop, `match protocol`, `set cos` …); a class whose class map is not
defined (`% class map NAME not configured`, as the reference quotes it); a
policy map that is not defined; a second policy in the same
direction; queueing in an input policy; `priority` together with `bandwidth`
or `shape` in one class, or on `class-default`; removing a class map or policy
map that is in use; a policy that would contain itself; a service policy on a
logical interface (loopback, SVI, port-channel, sub-interface) — flow traffic
is accounted on the physical ports it crosses, and a policy there would count
nothing; a class or a child policy that would bring a policy to more than
1024 classes, those of its child policies counted under every class they are
applied in (`% policy map NAME cannot be extended: a policy holds 1024
classes at most, those of its child policies included` — three levels
multiply, and a policy is written out in full whenever traffic is sorted
through it; a class refused for this is not entered, so the lines after it
are refused too instead of landing on the class before).

And what IOS refuses of what the model does have (Cisco, "Low Latency
Queueing with Priority Percentage Support", unless said otherwise):

* `priority percent` and `bandwidth percent` that bring a policy's
  percentages above 99 — they "cannot exceed 99 percent of the total
  bandwidth available on the interface" (`% bandwidth percent 60 cannot be
  configured in policy map P: its classes would reserve 120 percent, and 99
  percent is the most`); a class's new share takes the place of its old one;
* `bandwidth` in kbit/s where another class of the policy gives it in
  percent, or the other way round — "The bandwidth units within the same
  policy map must be identical"; a priority class may use either unit;
* what does not fit where the policy applies: at an output attachment the
  classes' `priority` and `bandwidth` (kbit/s, or their percentage worked
  out) may reserve 99 percent of the interface's `bandwidth`, else of its
  configured `speed`, else of what a port of its kind runs at; under a
  shaped class, of the shape rate. The refusal is the one the command
  reference quotes (`max-reserved-bandwidth`): `I/f GigabitEthernet0/2 class
  B requested bandwidth 400000 (kbps) Available only 390000 (kbps)`. It is
  checked when a policy is attached and whenever something it depends on
  changes (a class's share or shaper, a child policy, the interface's
  `bandwidth` or `speed`), and the change is refused, so every
  configuration the device holds fits and is taken again when it is typed
  back. Only configuration counts, not what the link negotiated;
* `mls qos` on a router, and `mls qos trust` anywhere but on a switch's
  physical port ("Valid interfaces include physical ports", the 3750
  guide).

Apart from the two quoted ones, the refusal texts are the simulator's own.

A refusal only counts if the driver that typed the line sees it. The
simulator's own wordings are chosen to be caught by the error patterns of the
`cisco_ios` profile (`not configured`, `not supported`, `cannot be`). The
documented `I/f … requested bandwidth … Available only …` has no leading
`%`, and the profile learned it (with the other QoS refusals Cisco's
documentation quotes that way: its `cli.errors_extra` names each page).
Three are worded after what IOS is remembered to print, which no document at
hand confirms, and the profile does not learn wording it cannot cite:
`%Policy map NAME is being used`, `%Class-map NAME is being used` (removing
one in use) and `Policy map NAME is already attached` (a second policy in
one direction). The change planner refuses those situations before anything
is sent (`nocturne_drivers::hier::qos_refusal`); a change that runs into one
on a lab device all the same is refused by the device and noticed when it
is verified — as it would be on hardware, if that is what hardware prints.

**Classification.** A flow is plain IP from the address it leaves its source
with to its destination, carrying its `dscp`. It falls into the first class
of the policy whose class map matches, else `class-default`:

* `match dscp` matches a flow whose `dscp` is one of the values. Every IPv4
  packet carries a DSCP, and one nobody marked carries 0: a flow with no
  `dscp` goes out unmarked, so `match dscp default` (or 0) matches it like a
  flow marked 0 (`default` "Matches packets with the default DSCP", command
  reference, `match dscp`). The lab file still says only what was stated:
  the field stays absent.
* `match access-group` matches when the list would permit it. Only entries
  that look at addresses alone can match a flow (it has no protocol or
  ports); a list that does not exist matches nothing. NAT on the path is not
  followed: classify by address where the traffic comes in, as on real routers.
* A class map with no `match` statement matches nothing.
* `set dscp` re-marks the traffic for every policy behind it, on the same
  device and on the next. The return traffic carries the flow's own marking.
* A switch follows the Catalyst 3750 Software Configuration Guide, 12.2(55)SE,
  "Configuring QoS". With QoS off (no `mls qos`, the default) "no
  classification occurs" and the packets "are not modified": its policies
  count nothing, mark nothing, police and queue nothing, and every marking
  passes. With it on, what arrives on a port that does not trust DSCP is
  labelled 0 ("traffic is classified as best effort (the DSCP and CoS value
  is set to 0)"; "The default port trust state on all ports is untrusted"),
  and `mls qos trust dscp` keeps it. The port's input policy comes first
  ("The policy-map is applied before the port trust state"): a class that
  sets a marking sets it whatever the port trusts, so a port told to trust
  goes on re-marking while its marking policy is on. `mls qos trust cos`
  takes the marking from the frame's CoS through the CoS-to-DSCP map; a lab
  frame carries no CoS, so the port's default CoS, 0, makes it DSCP 0.

**The drop model** is analytic and deterministic — no clock, no generator;
every counter is a function of the flows, the configuration and simulated
time, and the same simulated time gives the same counters however the host
slices it. Per one-second tick, at every interface the traffic crosses:

1. A class is offered the octets of the flows in it.
2. `police` passes its rate and drops the rest (`exceeded`). A policer drop is
   the policy working and is not an interface drop.
3. `shape average` passes its rate. The excess has nowhere to wait for a whole
   tick and is dropped from the class's queue.
4. Output only: when a level is offered more than it can carry — the
   interface speed, or under a shaped class its shape rate — `priority`
   classes are served first, each held to its rate if it has one (`b/w
   exceed drops`); classes with `bandwidth` keep their guarantee and share
   what is left over in proportion to it; classes without a guarantee,
   `class-default` among them, live on what nobody reserved plus what the
   others leave unused, and are the first to lose. When nothing is short, a
   priority class may exceed its rate.
5. A percentage is of the interface's `bandwidth` (its speed unless
   configured); in a child policy, of the nearest shape rate above it.
6. A class that only marks or polices has no queue: in a queueing policy its
   packets wait in `class-default`'s queue, whose counters show their drops,
   as on real devices. In a policy that does not queue at all, what the
   interface cannot carry is lost in the interface's own queue. A `priority`
   class with a policy inside it counts what it loses as `b/w exceed drops`,
   like one without (its line has no other drop counter).
7. Queue drops, and only those, also count as the interface's output drops.

Nothing is lost between the counters: in every class, classified = sent +
dropped (by its policer, from its queue, or as `b/w exceed drops`; for a
class with a policy inside, its classes' drops are its own), with the one
shift point 6 describes, and what a policy did not let through is the sum of
its policer drops and its queue drops. A test holds 4000 generated policies
to that.

Counters are kept as fractions of octets and printed whole; packets are octets
/ 800. The two rates on a class's second line are exponentially smoothed like
an interface's 5-minute rates and printed to the kilobit below. `queue depth`
is the queue limit (64 packets, not configurable) while the class dropped in
the last tick, else 0. `clear counters [IF]`, attaching a policy and a reload
start the counters over.

**`show policy-map`, `show policy-map interface [IF] [input | output]`.** A
device with nothing attached answers `show policy-map interface` with nothing.
The layout is Cisco's, taken line by line from the sample output in the *Cisco
IOS Quality of Service Solutions Command Reference*, chapter "show mls qos
through wrr-queue threshold":
<https://www.cisco.com/c/en/us/td/docs/ios-xml/ios/qos/command/qos-cr-book/qos-s4.html>
(configuration syntax from the other chapters of the same book). Nothing here
was checked against a device: a capture of this output is **synthetic** and
must be marked so wherever it is used as a fixture.

| Line | From the reference's example for |
|---|---|
| ` GigabitEthernet0/1`, `  Service-policy output: NAME`, `    Class-map: NAME (match-all)`, `N packets, N bytes`, `5 minute offered rate N bps, drop rate N bps`, `Match: any`, blank line before each policy and class | `show policy-map interface`, the HQF example (`FastEthernet0/0`, policies `test1`/`test2`) and the `serial2/0` policing example |
| `Match: dscp ef (46)`, one line per statement | the `port-channel 1.1` example (`Match: dscp cs1 (8)` / `af11 (10)` / `af12 (12)`); `Match: ip dscp ef (46)` from the HQF example |
| `Match: access-group 101`, `Match: access-group name NAME` | the `serial3/0` and `port-channel 1.1` examples |
| `police:` / `cir N bps, bc N bytes` / `conformed N packets, N bytes; actions:` / `transmit` / `exceeded …` / `drop` / `conformed N bps, exceed N bps` | the single-rate example (`FastEthernet0/0.1`, class `class1`), indented as in the `serial2/0` example |
| `Queueing` / `queue limit 64 packets` / `(queue depth/total drops/no-buffer drops) D/T/0` / `(pkts output/bytes output) P/B` / `shape (average) cir N, bc N, be N` / `target shape rate N` / `bandwidth 40% (614 kbps)` | the HQF example and the `serial4/3` example |
| `Service-policy : CHILD`, `queue stats for all priority classes:` and its three lines, `Priority: 32 kbps, burst bytes 1500, b/w exceed drops: N`, `Priority: 20% (307 kbps), …`, `class-default`'s queue lines without a `Queueing` heading | the HQF and `serial4/3` examples |
| `QoS Set` / `dscp af11` / `Packets marked N` | `show policy-map session`, class `customer1234` |
| `  Policy Map NAME` / `    Class NAME` / `priority 20 (%)` / `bandwidth 40 (%)` / `Average Rate Traffic Shaping` / `cir N (bps)` / `service-policy CHILD` / `police cir N bc N` + `conform-action transmit` + `exceed-action drop` | `show policy-map`, the examples for `test1`, `test2` and `policy1`; indentation as in the two real IOS captures in the ntc-templates corpus |

The reference's own hierarchical example (`FastEthernet0/0`, policies `test1`
and `test2`) is configured in a test and compared with the sample text line by
line; the differences (counters, the interface, `queue-limit` and WRED, which
are not modelled, and empty lines the samples do not agree on among
themselves) are listed there.

Lines the reference has no example of in this layout, built by analogy and to
be replaced the day a real capture says otherwise:

* a `match dscp` statement with several values: `Match: dscp cs5 (40) ef (46)`
  (the single-value form, repeated). The reference does show such a statement,
  but only in the older layout, without the numbers and two spaces apart
  (`Match: ip dscp cs1  cs2  cs3  cs4`, under `show policy-map session`);
* a class's `bandwidth` given in kbit/s: `bandwidth 500 kbps` under
  `show policy-map interface` (after `Priority: 32 kbps`) and `bandwidth 500
  (kbps)` / `priority 128 (kbps)` under `show policy-map` (after `priority 20
  (%)`);
* `priority` with no rate: `Priority: 0 kbps, burst bytes 1500, b/w exceed
  drops: N`, which the reference shows for `priority level` without a rate.

Bursts are display only (the model works in whole ticks) and follow the same
book: a shaper's `bc` and `be` are what the rate sends in 4 ms and a priority
queue's burst is 200 ms at its rate (both stated as the defaults; the
priority samples never show less than 1500 bytes); a policer's `bc` is `cir /
32` bytes as in the samples (`cir 1000000 bps, bc 31250 bytes`) and in the
real `show policy-map` captures, and not below the stated default of 1500.
Two places where the samples and the stated rule part:

* the priority burst is printed in steps of 50 bytes, which the book does not
  say: 20 % of 1536000 bit/s is `(307 kbps), burst bytes 7650` in the sample,
  where 200 ms would be 7675 or 7680. Rounding down to 50 gives every
  priority burst the book prints (250 for 10 kbit/s, 3200 for 128, 7650 for
  307); it is read off those samples, not known;
* the `serial4/3` sample prints `shape (average) cir 128000, bc 1000, be
  1000`, which is not 4 ms (512). Its configuration is not shown, so it may
  have set the burst; the simulator prints 512 there. The `FastEthernet0/0`
  sample (`cir 1536000, bc 6144`) and the `GigabitEthernet1/0/0.10` one (`cir
  1000000, bc 4000`) are 4 ms.

Not modelled: WRED, fair queueing, queue-limit tuning, two-rate policers and
re-marking policers, `match protocol` (NBAR), CoS/precedence, control-plane
policing, policies on logical interfaces, the effect of NAT or tunnels on
classification, and anything sub-second (bursts inside a tick). Of the
Catalyst's own QoS, only the global switch and port trust are: no `mls qos
map`, `srr-queue`, `mls qos trust ip-precedence` or `device cisco-phone`,
no `show mls qos`.

A known difference, left as it is: a Catalyst attaches a policy map to an
ingress port or an SVI ("Only one policy map per ingress port is
supported") and queues what leaves a port with its own SRR commands, not
with `priority`, `bandwidth` and `shape` in a policy map. A lab switch
takes an output policy with those on its ports the way a router does, so a
WAN or uplink policy rehearsed on a lab switch passes where a Catalyst
refuses it. Rehearse those on a lab router.

## The lab radio

A point-to-point radio bridge, built to be the same kind of thing as the radio
platform the radio-link feature serves first, so that passing in a lab says
something about it (`docs/dev/spec-radio.md`, *The lab*, is the contract this
section builds). None of it was checked against a real radio.

**The model.** `radio-bridge`: an `AccessPoint` with an IOS-style command
line (`cli: ios`) and a role of the simulator's own, so that code matching
every kind of node needs no new arm for it. It is **not in `catalog()`**: the
lab's palette, the model chooser of a twin and its mapping of nodes to
inventory devices read that list, and the chooser breaks ties toward the model
with the fewest ports, so a two-port radio there would become the twin of any
device whose ports match nothing. `radio_catalog()` offers it, and a lab file
that names it builds it like any other model. New nodes are named `RB1`,
`RB2`, ...

* `GigabitEthernet0` and `Dot11Radio0` are the two ports of one transparent
  bridge (no spanning tree, tags untouched, learning per tag, entries forgotten
  after 300 s). The radio is managed on the bridge's own interface `BVI1`
  (`Hardware is BVI`, its own MAC, distinct from both ports'), which takes
  `ip address`; `ip default-gateway` gives it a default route. The bridge,
  not a port under it, is what the radio sends its own traffic by, so its
  ARP entries are on `BVI1` and the radios it talks across learn the BVI's
  MAC: the one the reach walk looks for. `no interface BVI1` removes it and
  `interface BVI1` makes it again; there is no other BVI.
* Configuration mode has what a bridge has: hostname, enable, users, lines,
  banners, SSH keys, logging, NTP and SNMP servers, `ip default-gateway`,
  `cdp`/`lldp run`, and on an interface `description`, `shutdown`, `cdp`/`lldp`
  and (on `BVI1` only) `ip address`. Nothing of switching, routing
  protocols, NAT, DHCP, access lists or QoS; `clock set` and `clock timezone`
  neither (its clock is the lab's).
* Reads: `show version` (`NVOS-RADIO-K9`, version `1.4(2)R`, the uptime of the
  last boot), `show interfaces`, `show ip interface [brief]`, `show arp`,
  `show ip route` (its table: the connected subnet of `BVI1` and the default
  route; it routes nothing), `show mac address-table` (untagged frames under
  VLAN 1), `show running-config`, `show startup-config`, `show clock`, `show
  cdp`/`lldp`, the health reads, `show radio ...`, `show schedule` and `show
  log marks` below.

**Settings.** One exec line each, at the privileged prompt; a success prints
nothing:

```
radio <if> set role {root|non-root|off}
radio <if> set ssid <word>                   # 1-32 of A-Z a-z 0-9 . _ -
radio <if> set key <word>                    # 1-63 of the same
radio <if> set channel {<MHz>|auto}          # the control frequency; stored and ignored on a non-root
radio <if> set width {20|40|80}
radio <if> set offset {0|10|-10|30|-30}      # centre minus control
radio <if> set scan-list {default|<MHz>}[,{default|<MHz>}...]   # up to 64 entries; <MHz> is four or five digits
radio <if> set country {zz|zx}
radio <if> set regulatory {normal|test}
radio <if> set max-stations <1-2007>
radio <if> set tx-power <0-30>               # dBm
```

`<if>` is any spelling of the radio's interface (`Dot11Radio0`, `do0`).
Refusals are the dialect's and change nothing: `% unknown radio` (not a radio
of this node), `% invalid value` (not a value the property takes), and `%
channel 5123 is not allowed in country zz` when a change of the channel, the
width, the country or the regulatory mode would put the radio on a channel
its country does not list at its width (any other setting is never refused
for the channel). The node option `accepts_disallowed` makes the radio take
such a change instead, and go `down`: the worst outcome the RouterOS manual
describes. A width and an offset
that make no channel (an offset other than 0 at 20 MHz, other than ±10 at 40,
other than ±10 or ±30 at 80) are taken, and a root on them is `down` until
they do. `default` may stand among frequencies in a scan list
(`default,5745,5795`), as on the platform the lab radio stands for: it is
what preparing a station whose list is `default` writes.

A setting takes effect and is **stored the moment it is accepted**: there is
no configuration mode to enter and nothing to save. The radio's line in the
startup configuration is rewritten at once (created where there was none) and
every other line of it is left as it was, so an unsaved hostname is still
lost at a reload while the radio keeps its settings. `erase startup-config`
and a reload give a factory radio: `role=off ssid=nocturne key=nocturne
channel=auto width=20 offset=0 scan-list=default country=zz regulatory=normal
max-stations=1 tx-power=20`. A device loads what it stored: a channel its
country does not allow (taken while the node accepted it, or written so in a
lab file) comes back after a restart with every other setting of the line,
and the radio is `down` on it; booting refuses no radio line for its channel.

**The export line.** `show running-config` prints one line per radio, before
the interfaces, every property in this order, as `name=value` pairs after the
interface:

```
radio Dot11Radio0 role=root ssid=TOWERS key=7Q2xLab channel=5745 width=40 offset=10 scan-list=default country=zz regulatory=normal max-stations=1 tx-power=23
```

No value is ever empty or holds a space, so a find-all of
`(?P<key>[a-z-]+)=(?P<value>\S+)` takes it apart, as the lab profile's
`line_parser` does. The line is also a configuration-mode command: a device
boots from it, and typed in configuration mode it sets every property it
names at once (all or nothing, refused as above; a property named twice is
`% invalid value`). **The key is printed in the configuration (`show
running-config`, `show startup-config`, `write terminal`) and in no other
read, refusal or event.** A startup line the device rejects at boot is
handed back as it was written by `Lab::startup_errors`, key and all: it is
the lab's own configuration text.

**Reads.**

```
NAME#show radio brief
Interface    Role      State      Channel  Width
Dot11Radio0  root      up         5745     40

NAME#show radio Dot11Radio0
interface: Dot11Radio0
role: root
state: up
ssid: TOWERS
address: 02:4e:43:cd:b0:02
channel: 5745
width: 40
offset: 10
configured-channel: 5745
scan-list: default
country: zz
regulatory: normal
tx-power: 23
noise-floor: -92
stations: 1
max-stations: 1
root-address:

NAME#show radio peers
Interface    Address            Name     Signal  Remote  Noise  SNR  TxRate  RxRate  Uptime
Dot11Radio0  02:4e:43:cd:b1:02  TOWER-B  -58     -55     -92    34   360.0   360.0   603

NAME#show radio channels Dot11Radio0
Channel  Widths    MaxPower  Flags
5180     20,40,80  20        indoor
...
5825     20        30        -

NAME#show radio scan-list Dot11Radio0
5745,5765,5785

NAME#show clock
00:10:08 UTC Mon Jan 1 2024
```

* `state` is `up` (a root serving, a non-root associated), `searching` (a
  non-root not associated), `radar-wait` (a root on its channel that listens
  for radar and does not serve yet), `scanning` (off the air for a `scan`) or
  `down` (off, shut down, powered off, or a root that cannot serve).
  `channel` is the control frequency the radio is on now (`-` in the brief,
  empty in the detail, when it is on none); `width` and `offset` are its
  settings, on a non-root too; `configured-channel` and `scan-list` are as
  set, and stay so when radar has sent the root elsewhere; `root-address` is
  the root of an associated non-root; `stations` counts its registered peers;
  `noise-floor` is the quiet level of the channel it is on, whatever is
  transmitting there, empty when it is on none.
* `show radio peers` lists every registered peer, with no peer the header
  only. `Name` is the peer's hostname; `Signal` what this end receives,
  `Remote` what the peer receives from it; `Noise`, `SNR`, and the rates
  `TxRate` and `RxRate` in Mbit/s, are those of the second it is read in
  (*The air*); `Uptime` in seconds since the association.
* `show radio channels` lists what the radio's country allows, with the
  widths each control channel may be used at, its power limit and its mark
  (`indoor`, `radar`, or `-`; nothing says that some radar channels take
  longer than others). The countries are the lab's own and invented:
  `zz` (5180-5240 indoor at 20 dBm; 5260-5320 radar at 23; 5500-5700 radar
  at 27; 5745-5805 at 30; 5825 at 30, 20 MHz only) and `zx` (5180-5240
  indoor at 17; 5745-5825 at 24, 5825 20 MHz only). In `regulatory=test` the
  list is every 5 MHz from 4900 to 6100 at 30 dBm with no marks: a
  conformance-testing mode tunes whatever the card can.
* `show radio scan-list` prints the list the radio walks: the entries in the
  order written, `default` standing for every channel of the table in the
  table's order and a frequency kept only where the table allows it; each
  channel once, where it first comes. Nothing when no entry is left.
* `show clock` is the lab's simulated time counted from Monday 1 January
  2024, 00:00:00, in this form and no other (not IOS's, not ISO), moved by
  what `Fault::ClockStep` says. A restart does not reset it, and the radio's
  log lines carry the same time.
* The key is in none of these, nor in any other read but the configuration.
  On a node without a radio (a router, a switch) every `show radio ...`
  answers `% no radio`, which a profile reads as the radio being absent
  rather than the read failing.

**The schedule.** Exec lines the radio runs by itself, with no console: what
a change that may cut it off is taken back by.

```
schedule add <name> startup interval <seconds> run "<text>"
schedule remove <name>
show schedule [<name>]
log mark "<text>"
show log marks
```

`<text>` is exec lines separated by `;`. In it `\"` stands for a quote and
`\\` for a backslash, and a `;` between quotes of its own separates nothing.
Armed at 02:33:00 with 100 s, `show schedule` prints (one line)

```
name=nocturne-guard-k3xmtq7mw2abzcde interval=100 next-run=2024/01/01-02:34:40 run-count=0 run="schedule remove nocturne-guard-k3xmtq7mw2abzcde; radio Dot11Radio0 set channel 5745; log mark \"nocturne-guard-k3xmtq7mw2abzcde ran\""
```

and, once it ran, `show log marks` prints

```
Jan  1 02:34:40: nocturne-guard-k3xmtq7mw2abzcde ran
```

* An entry runs for the first time `<seconds>` (1 to 31536000) after it was
  added, or after the node last started with the entry there, and then again
  every `<seconds>`, each run an event at its own instant. `run-count` is how
  often it ran since the node last started. `next-run` is worked out when the
  entry is armed and after each run, and printed in a form of its own
  (`2024/01/01-02:34:40`), which is not that of `show clock`; entries are
  listed by name.
* So the first run is never earlier than `<seconds>` after the entry was
  added, however long the node has been up; a restart begins the wait again
  from the node's start. RouterOS does neither of its two forms this way
  (seen on 7.16.2 and 6.49.17, not on a radio): with `start-time=startup` an
  entry first runs at the router's start plus a whole number of intervals,
  which can be at once after it was added; without `start-time` it first runs
  one interval after it was added, and a restart does not move that. A guard
  tried in a lab is tried against the lab's rule, not against either of these.
* Like a setting of the radio, an entry is configuration and is **stored the
  moment it is accepted**, and so is its removal. Its line stands after the
  radio's: `schedule <name> startup interval <seconds> run "<text>"`. In
  configuration mode that line adds the entry, puts it in the place of
  another one of that name (timed anew), and changes nothing where it is what
  the entry is already; `no schedule <name>` removes it.
  In a lab file written by hand the line of an entry or of the radio may be
  indented, abbreviated, in capitals or behind a `do`; the first change
  rewrites it as the radio prints it, so what was removed or set anew does not
  come back. A `no schedule <name>` there has done its work when the radio has
  started, and goes with the first change too. What stands in a banner is text
  and stays, and nothing is stored behind a line that ends the reading of the
  file (`end`, or an `exit` outside an interface).
* At the prompt a name that is taken is refused (`% schedule <name> exists`);
  removing one that is not there prints nothing. Names are 1 to 64 letters,
  digits, `.`, `_` and `-`, otherwise `% invalid value`; a text that is not
  between quotes, is empty or has control characters in it is `% the text
  goes between double quotes, with \" for a quote in it`.
* A line the radio refuses ends the run, not the entry. So does a line that
  needs somebody at a console: one that waits (`ping`, a `scan`, `telnet`),
  asks (`reload`) or leaves (`exit`). It does nothing. An entry that removes
  itself runs on to the end of its text.
* A mark is kept with the time of the clock, in memory only: a restart and a
  power cut clear them, and the newest 500 are kept. Marks are in no other
  read (not in `show logging`, which `show log` still means) and in no event.
* An entry's text is configuration and may hold a key, so `show schedule` is
  there only at the privileged prompt, where the configuration is.
* `settle` does not wait for a schedule.

**Node options.** How the node behaves where the real platform is not known,
so that whatever works with the lab radio can be tried both ways. All are off
unless a lab file or `set_node_options` says otherwise; one that cannot be is
refused with the reason (`LabError::InvalidSpec`).

| Option | What it does |
|---|---|
| `accepts_disallowed` | a channel the country does not list is taken, and the radio goes `down` |
| `list_change_restarts` | setting an associated non-root's scan list to another one ends the association, and it searches again |
| `same_value_restarts` | setting any property to the value it has starts the radio again |
| `retune_after_ms` | a root goes on serving on its old channel for so long after it answered a `set channel`. Set to yet another channel meanwhile, it begins the time again and goes to the last one; set back to the channel it is on, it never leaves. Any other setting that starts the radio applies at once, the channel with it |
| `software` | the version in `show version` and CDP (1 to 64 letters, digits and `._-+()`) |
| `unmarked_radar` | a control channel (4900 to 6100) on which a root waits 60 s although the list prints it unmarked |
| `site` | the name of the mast (1 to 64 characters). The simulator only keeps it, for whoever maps the lab |
| `station_ports` | a root learns what is behind each station on a port of its own, `Dot11Radio0.1`, printed `Do0.1` (each station the lowest number free when it joins). Such a port is in the bridge table and nowhere else, and its entries go with its station |

**Faults** of the schedule, the settings and the clock, each while it stands:

| Fault | What it does |
|---|---|
| `GuardRunsAtOnce` | an entry's first run comes the moment it is added (or the node starts), the next ones at its interval |
| `GuardRunsLate {by_s}` | an entry runs `by_s` seconds after the `next-run` it prints |
| `GuardDueEarly` | an entry prints `next-run` three quarters of its interval too early, and runs when it should |
| `GuardNoNextRun` | an entry's line has no `next-run=` |
| `GuardKeepsEntry` | an entry that removes itself stays, without a word; removed at the prompt or by another entry, it goes |
| `GuardRemoveKeepsEntry` | `schedule remove` at a prompt leaves the entry, without a word; an entry's own works |
| `GuardStopsAfterRemove` | an entry that removes itself stops there, and the rest of its text does not run |
| `SettingNotTaken {property}` | a setting of that property is accepted and not stored; what is refused is refused still |
| `SetAlsoChanges {property}` | every accepted setting of another property changes this one too, to another value each time |
| `ClockStep {by_s}` | the clock is that far from the lab's time, as a time server would move it (several add up, and clearing one takes it back). A `next-run` that is printed already stays as it was, and the entry still runs when its seconds are over: nothing is timed by the clock |

A property is one of the names of the export line; another one, and a node
without a radio, is refused (`LabError::Unsupported`).

**The radio medium.** `CableKind::Radio { path_loss_db }` (0 to 200 dB; 78 when
a lab file leaves it out) is the air between two radio ports of lab radios,
and joins nothing else: a wired cable never reaches such a port, and a radio
cable never reaches another. A radio port can take any number of radio
cables, one for each radio it can hear, but not two to the same radio. A
radio cable carries frames only while one of its ends is associated with the
other (`LinkView.up`, `LinkState` events); `LinkDown`, `Flapping` and
`PacketLoss` act on it as on a wire (a faulted cable is out of hearing),
`DuplexMismatch` is refused.

**Association**, every instant an exact function of the event that caused it:

* A root **serves** on its channel (`auto`: the first channel of its list its
  table allows at its width) from the instant it last started, or from the
  end of its radar wait where it has one: power-on, `no shutdown`, the end of
  a `scan`, or a change of role, name, key, channel, width, offset, country
  or regulatory mode. A non-root **searches** from the instant it last
  started, or lost its root, or (while it searches) had its walked list
  changed.
* A non-root finds a root that it hears, that has its name and key, that
  serves on a channel of its walked list and that has room for one more
  station, `2 s × (the channel's position in the list, from 1) + 3 s` after
  the latest of: the root began serving (or had room again after being
  full), the non-root began searching, and the two began to hear each other
  (the cable was laid, or a fault on it cleared). Where the noise lets
  neither or only one of the two understand the other in that second, it
  looks again in every round of its list (`2 s` for each channel of it), and
  finds at the first look at which both do. A non-root whose list does not
  hold the channel never finds it. Of several roots it takes the one it finds
  first; found at one instant, the one whose channel is earlier in its list.
* An association holds while both radios stay as they were, the cable is not
  faulted and something gets through (the ten-second rule below). When the
  root starts again (a retune is a start), every
  station searches again from that instant, and **follows** the root when its
  walk reaches the new channel: `2 s × position + 3 s` later. A scan-list
  change does not drop an association that holds.
* A root takes at most `max-stations` stations; when the setting is lowered
  the stations that joined last leave first.
* Each find, each drop, each end of a wait and each root's leaving for radar
  is an event in the world's queue at its own instant, never a check that
  runs on a tick, so one `advance` and a thousand that add up to it give the
  same instants. `settle` waits while a find is due or a root listens for
  radar.

**The scan.** `radio <if> scan [rounds <1-100>]`, at the privileged prompt:

```
NAME#radio Dot11Radio0 scan rounds 1
Address            SSID      Channel  Width  Signal  Noise  Name
02:00:5e:20:00:07  NEIGHBOR  5745     20     -70     -95    nb-7
```

It takes the radio off the air from the moment it is typed (`scanning`, on no
channel, its link down) until it ends, and prints its table then, the header
only when it heard nothing. It listens for one second on each channel of the
list the radio walks (`show radio scan-list`, as it was when the scan began),
`rounds` times over; without `rounds` until the console closes or the command
is interrupted, which prints what it has heard so far. Afterwards the radio
starts again as after any other start: a station searches, a root goes to the
channel it is set to and listens for radar once more where it has to.

* It lists what announces itself on the channel it listens on, above -90 dBm:
  the sources of the lab's air that are `decodable` and have their control
  channel there, busy or idle, and the roots of the lab it has a radio cable
  to that serve there. A station announces nothing, so a root's scan does not
  show its own stations. What it cannot decode it still hears as `Noise`.
* One row for each address, in the order first heard (by address within one
  channel), with the figures of the last time. `Signal` is the level over the
  transmitter's whole width; `Noise` is that of the 20 MHz listened on in
  that second (*The air*), the row's own transmitter left out of it.
* Refused, with nothing changed: `% unknown radio`, `% radio is off`, `% a
  scan is running on this radio`, `% the scan list holds no channel this
  radio may use`. A radio that is off when one of these seconds is over ends
  its scan there, with what it heard before and `% the radio was turned off
  during the scan`.
* `Fault::ScanNeverEnds {node}`: the scans of the node go on after their last
  round until the fault is cleared (or the console closes).
* `Lab::exec` returns when the scan ends; one without `rounds` it stops, as it
  does every command, after ten simulated minutes, and says so below the
  table.

**Radar.** A root whose channel lies on a 20 MHz channel its country marks
`radar` listens before it serves: it is on its channel, in `radar-wait`, its
link down, for 60 s, or for 600 s where one of the 20 MHz channels under it is
a long one (5600, 5620 and 5640 in `zz`). The device prints neither figure
and does not tell the two kinds of channel apart. In `regulatory=test`
nothing is marked and nothing is waited for.

* `Fault::Radar {node, control_mhz}` puts radar on those 20 MHz at that radio
  for as long as the fault stands, whatever the table marks. A root whose
  channel lies on them leaves exactly 10 s after the later of the radar and
  the root got there, during its wait as well, for the next channel down
  **its own** effective list, from its end round to its top, that its table
  allows at its width. A station finds it there only if its own list holds
  the channel. Radar at a station's radio changes nothing: only a root
  listens for it.
* The channel it left, over its whole width, is barred to that radio for
  1800 s: it goes to nothing that shares spectrum with it, whether the fault
  still stands or not, and a restart does not make it forget. It stays where
  it went until it next starts, and then goes to the channel it is set to if
  that one is free again.
* With nowhere left to go it is `down`, until the first bar ends or its list
  is given a channel it may use.
* The root's log says `%RADIO-4-RADAR: Interface Dot11Radio0, radar on 5500,
  moving to 5765` (or `no other channel to go to`).

**The air.** What a radio receives, in integer hundredths of a dB. It is the
simulator's own reckoning and simpler than the engine's (`nocturne-rf`), which
it neither links nor copies: a rate a lab achieves must come from something
other than what predicted it.

* **The signal** at one end is the other end's power on the channel (its
  `tx-power`, lowered to the channel's limit in its own table) less the path
  loss.
* **The sources** are `LabSpec.rf`: transmitters that are not radios of the
  lab, each as one radio hears it. One that two radios hear is two entries
  with the same `address`. Whether a source transmits in a given second is a
  pure function of the lab's seed, its address and that second, against its
  busy share, so a lab replays the same air, and a source keeps its seconds
  when another is added or taken away. The lab's own radios are not sources
  for one another: where one should disturb another, the lab lists it.
* **The noise** at a radio in a second is the largest of the quiet level of
  the channel's width (-101 dBm in every 5 MHz: -94.98, -91.97 and -88.96 dBm
  at 20, 40 and 80 MHz); every source transmitting inside the channel, less
  `10 log10(16 / n)` where `n` sixteenths of the source's width, rounded up,
  lie inside; and every source transmitting beside it, less 20 dB when the
  gap between the two is under 10 MHz, 28 dB under 20, 40 dB under 40 (from
  40 MHz on it is not heard). Never their sum.
* **The rate** of a direction in a second is that of the highest modulation
  whose threshold its signal-to-noise meets at the receiving end (two
  streams, 4 µs symbols), 0 below the lowest, 4 dB. A source's `penalty` is
  taken off the signal-to-noise for this and nothing else, in every second it
  transmits on the channel or within 40 MHz of it (of several, the largest):
  the link then does less than any figure it prints promises.
* **Flows** over a radio link get what their direction carries in each second.
  The two directions do not share the air, and of a root with several
  stations each second's best direction counts. A single frame (a ping, ARP)
  is lost in a second in which its direction carries nothing; of one that a
  root sends to all its stations each copy for itself, and a probe goes by the
  copy that gets there. The radio
  port's speed (`show interfaces`, `speed_bps`) is the best rate any link of
  the same root reaches in quiet air, in whole Mbit/s rounded up, the same on
  all its radios; 54 while there is no link.
* **A link drops** when in each second of ten on end one of its directions,
  not always the same one, has carried nothing: what holds a link is that each
  end hears the other. It goes exactly ten seconds after the first of them
  began. The station logs `%RADIO-4-LOST: Interface Dot11Radio0, link to
  TOWER-A lost: nothing got through for 10 seconds` and searches from there.
* `Fault::Interferer {source}` adds a source while it stands. One with the
  node and the `address` of a source that is there takes its place: with
  `busy` 0 that source falls silent (a scan still finds it, idle), and with
  `decodable` false as well it is gone. One that gives no `address` or no
  `name` gets them from the number of its fault: the seventh is
  `02:5e:00:00:00:07`, `fault-7`.
* A source that gives no `address` or no `name` gets them from its place in
  the list, or from a number that no source has where another one has the
  address of that place, and both are written into the list when it is taken.
  So the saved lab says what a scan prints, and a source keeps its address,
  and with it its seconds, whatever is added to the list or taken from it.
* A source is refused, with the reason, when its node has no radio, when one
  of its figures is out of the ranges above, or when it gives an `address`
  that another source at the same node has; `Lab::from_spec` and
  `Lab::set_rf_sources` then take none of them. A source goes with its node
  when that is renamed or removed.

The tables (`QUIET_CDBM`, `SNR_REQ_DB`, `BITS_SIXTHS`, `DATA_SUBCARRIERS`,
`STREAMS`, `SYMBOL_US`, `SHARE_CDB`, `LEAK_CDB`, with `modulation` and
`rate_tenths` over them) are public in `air_tables`, so that a crate that has
both can pin them against the engine's defaults. **None of it is measured
from real air**: a lab shows that the control loop works, not that the model
fits a mast.

A root with several stations sends a frame to the station its destination was
last heard from (or to all of them), and relays nothing between two of its
stations. Flows through such a root are not counted on its radio cables.

## CLI: line discipline

The console is a raw byte stream, exactly like a serial console or an SSH shell:
* Echo printable characters; `\r` or `\n` executes; backspace (`0x08`/`0x7f`)
  erases; `Ctrl-A`/`Ctrl-E`/`Ctrl-U`/`Ctrl-W`; left/right arrows; up/down
  history (per mode, 20 entries); `Ctrl-C` aborts the line and long-running
  commands; `Ctrl-Z` = `end`; `Ctrl-Shift-6` (0x1e) aborts ping/traceroute.
  A console that closes ends the command that runs on it.
* `?` (immediate, no Enter) prints context help: at a word boundary the list of
  valid next words with descriptions; mid-word the matching completions; then
  the prompt and the partial line are redrawn. `Tab` completes a unique prefix.
  `Ctrl-V` makes the next key a letter: `Ctrl-V ?` puts a `?` into the line.
* Any unambiguous abbreviation is accepted (`sh ip int br`, `conf t`, `int
  g0/1`, `wr`, `no sh`). Ambiguous → `% Ambiguous command:  "…"`. Unknown →
  the classic caret marker line plus `% Invalid input detected at '^' marker.`
  Incomplete → `% Incomplete command.`
* Interface names accept every usual short form and optional space
  (`g0/1`, `gi0/1`, `gig 0/1`, `GigabitEthernet0/1`, `fa0/1`, `te1/1/1`,
  `po1`, `vl10`, `lo0`, `do0`, `Dot11Radio 0`, `bvi1`) and are normalised to
  the full name.
* Output lines end with `\r\n`. Paging: with `terminal length N` > 0 (default
  24), long output stops at ` --More-- `; space = next page, Enter = next line,
  `q` = quit, and the `--More--` text is erased the way IOS does it
  (`\x08` × 9, spaces, `\x08` × 9). `terminal length 0` disables paging.
* Output modifiers: `| include`, `| exclude`, `| begin`, `| section`,
  `| count` (regex, case-sensitive like IOS).
* Prompts: `Router>`, `Router#`, `Router(config)#`, `Router(config-if)#`,
  `(config-if-range)#`, `(config-subif)#`, `(config-vlan)#`, `(config-line)#`,
  `(config-router)#`, `(dhcp-config)#`, `(config-std-nacl)#`,
  `(config-ext-nacl)#`, `(config-cmap)#`, `(config-pmap)#`,
  `(config-pmap-c)#`.
* Console and vty sessions honour `enable secret/password`, `line con 0` /
  `line vty` `password` + `login` / `login local`, `username … privilege …
  secret|password`, `exec-timeout`. A fresh device has no passwords (console
  drops straight to `>`; `enable` succeeds without a password).
* Unsolicited log messages interleave on the console the way IOS does
  (`logging synchronous` re-prints the prompt+line).

## CLI: command coverage (IOS-style personality)

EXEC: `enable`, `disable`, `exit`/`logout`, `configure terminal`, `show …`,
`ping <ip> [repeat N] [timeout S] [size N] [source IF|IP]` (also the bare
extended form is not required), `traceroute <ip>`, `telnet <ip>`, `ssh -l user
<ip>` (opens a nested session on the target's vty if reachable and permitted),
`copy running-config startup-config`, `write [memory|erase]`, `erase
startup-config`, `reload` (confirm prompt), `reload in MMM | in HHH:MM` and
`reload cancel` (below), `clear arp-cache | mac
address-table dynamic | ip nat translation * | counters | ip ospf process |
access-list counters | port-security`, `terminal length|width|monitor`,
`clock set`, `debug`/`undebug all` (accepted), `do <exec cmd>` from any config
mode, `delete`/`dir` (tiny fake flash: `dir` lists `vlan.dat`,
`config.text`).

**The saved configuration.** A device that boots from text somebody else
wrote (a lab file, the backup of a real device) and refuses no line of it holds
that configuration in its own writing afterwards, as after `write memory`:
`show startup-config`, `Lab::startup_config` and the size in `dir` are of that,
so a device nobody has touched is never "not saved". A restart starts from it,
so a password given in words keeps the hash the device made of it. The text
itself stays with the device for `Lab::to_spec`, because a lab file and a copy
of the lab need the password that the hash no longer tells; the first save
replaces it. A device that refused a line goes on showing the text it was
given: it does not run what it was told to start with, and that must be seen.

**The scheduled reload** is the dead-man switch the `cisco_ios` device type
arms before a change it rates high risk (`reload in {minutes}`) and takes
away once the change is good (`reload cancel`); without it no such change
could be applied to a lab device. It asks what IOS asks, in the order the
device type answers (`nocturne-drivers`,
`tests/profiles/cisco_ios/session/reload-guard.yml`): `System configuration
has been modified. Save? [yes/no]:` while the running configuration is
unsaved, then `Reload scheduled for 00:12:20 UTC Mon Mar 1 1993 (in 5
minutes) by console` / `Reload reason: Reload Command` / `Proceed with
reload? [confirm]`. The delay is `mmm` (1 to 999 minutes) or `hhh:mm`.
Confirmed, the reload is due on the simulated clock — no wall clock is read
— and when it comes the device logs `%SYS-5-RELOAD` and restarts from its
saved configuration, as after `reload`. A later `reload in` takes the place
of an earlier one, any restart takes the schedule with it, and `reload
cancel` takes it away (`*** --- SHUTDOWN ABORTED ---` between two `***`
lines; nothing at all when nothing is scheduled). `show reload` says `No
reload is scheduled.` or when it comes and who asked. The lab radio has
none of the three.

SHOW (formats must match real IOS closely enough for the ntc-templates
`cisco_ios_*` TextFSM templates to parse them — see *Validation*):
`running-config [interface X | | section …]`, `startup-config`, `version`,
`inventory`, `clock`, `users`, `history`, `flash:`, `ip interface brief`,
`interfaces [X]`, `interfaces status`, `interfaces description`,
`interfaces trunk`, `interfaces X switchport`, `interfaces counters [errors]`,
`ip interface [X]`, `vlan [brief|id N]`, `mac address-table [dynamic|vlan N|
interface X|address M]`, `arp`, `ip arp`, `ip route [prefix|static|ospf|
connected|summary]`, `ip protocols`, `ip ospf`, `ip ospf neighbor [detail]`,
`ip ospf interface [brief]`, `ip ospf database` (summary form), `ip rip
database`, `cdp neighbors [detail]`, `lldp neighbors [detail]`,
`spanning-tree [vlan N|summary|root|interface X]`, `etherchannel summary`,
`reload`,
`port-security [interface X|address]`, `access-lists`, `ip access-lists`,
`policy-map [NAME]`, `policy-map interface [X] [input|output]`,
`ip nat translations`, `ip nat statistics`, `ip dhcp binding|pool|conflict`,
`standby [brief]`, `logging`, `ntp status|associations`, `snmp`, `ssh`,
`ip ssh`, `line`, `processes cpu [history|sorted]`, `memory statistics`,
`environment` (temperature/fans/psu, simple), `errdisable recovery`,
`vtp status`, `privilege`, `sessions`, `protocols`, `controllers` (minimal),
`tech-support` (concatenation of the main shows).

CONFIG: `hostname`, `enable secret|password`, `service password-encryption`
(type 7 obfuscation, real algorithm), `service timestamps`, `no ip
domain-lookup`, `ip domain-name`, `ip name-server`, `username`, `banner
motd|login` (delimiter handling, multi-line), `line con 0|vty 0 4|vty 5 15`
(`password`, `login [local]`, `transport input`, `exec-timeout`, `logging
synchronous`, `access-class`), `crypto key generate rsa [modulus N]`, `ip ssh
version 2`, `ip routing`, `ip route`, `ip default-gateway`, `ip
default-network` (accept), `vlan N` (+`name`, `state`, ranges `vlan 10,20,30-35`),
`no vlan N`, `vtp mode|domain` (mode transparent/off/server/client stored and
shown; no propagation; VLAN 1 keeps its name), `spanning-tree mode pvst|rapid-pvst`, `spanning-tree
vlan N priority|root`, `spanning-tree portfast default`, `interface X`,
`interface range X-Y, Z`, `default interface X`, interface subcommands
(`description`, `shutdown`, `ip address A M [secondary]`, `ip address dhcp`,
`ipv6 address` (stored), `speed`, `duplex`, `mtu`, `bandwidth`, `delay`,
`switchport …` (mode, access vlan, trunk encapsulation dot1q, trunk allowed
vlan, trunk native vlan, nonegotiate, voice vlan, port-security …), `no
switchport`, `channel-group`, `spanning-tree portfast|bpduguard|cost|
port-priority`, `encapsulation dot1Q`, `ip helper-address`, `ip access-group`,
`ip nat inside|outside`, `ip ospf …`, `standby …`, `cdp enable`, `lldp
transmit|receive`, `storm-control` (stored), `power inline` (stored),
`negotiation auto` (stored)), `router ospf|rip` + subcommands, `ip
access-list standard|extended NAME` + numbered `access-list`, `class-map`,
`policy-map` and interface `service-policy`, `mls qos` and interface `mls
qos trust dscp|cos` on switches (see *Quality of service*), `ip nat …`, `ip
dhcp pool` + `ip dhcp excluded-address`, `ip dhcp snooping` (stored), `logging
host|buffered|console|trap`, `ntp server`, `clock timezone`, `snmp-server
community|location|contact|host|enable traps`, `lldp run`, `cdp run`, `ip
http server`/`secure-server` (stored), `aaa new-model` + `aaa …` (stored),
`archive`, `errdisable recovery` (stored), `end`, `exit`, `do`.

**Unknown but plausible configuration** must not be silently accepted — reject
it with the caret error like a real device. (The change pipeline relies on this
to catch typos.) Lines that are accepted-and-stored must appear in
`show running-config`.

**`show running-config` round-trip is a hard requirement:** booting a device
from the text of its own `show running-config` must reproduce exactly the same
running-config, in real IOS ordering (version/services, hostname, boot,
enable, usernames, aaa, clock, ip settings, vlans (only in vlan-transparent
style when `vtp mode transparent` or `off`; otherwise VLANs live in `vlan.dat` and still
persist with the lab), spanning-tree, class maps, policy maps, interfaces in
natural order, routers,
`ip route`s, ACLs, NAT, snmp, banner, lines, ntp, `end`), `!` separators and
single-space indentation.

**show version** uses Nocturne's own identity but IOS layout, e.g.

```
Nocturne Virtual Software (NVOS-L3-UNIVERSALK9), Version 15.9(3)M, RELEASE SOFTWARE (fc1)
Lab device simulated by Nocturne - not a vendor image
ROM: Bootstrap program is NVOS boot loader

R1 uptime is 2 hours, 14 minutes
System returned to ROM by power-on
System image file is "flash:nvos-l3-universalk9.15.9-3.M.bin"

nocturne NV-ROUTER-4GE (revision 1.0) with 524288K/65536K bytes of memory.
Processor board ID NV00000101
4 Gigabit Ethernet interfaces
255K bytes of non-volatile configuration memory.
250880K bytes of flash memory at flash:.

Configuration register is 0x2102
```

Serial numbers / base MACs derive deterministically from the lab seed + node id
(locally administered MAC range `02:4e:43:…`).

## Host shell (pc / laptop / server / nms)

Prompt `C:\>`. Commands: `ipconfig [/all|/release|/renew]`, `ping <ip|name>
[-n N] [-t]`, `tracert <ip>`, `arp -a`, `nslookup <name>` (if a DNS service is
reachable; servers with the `dns` service answer for lab hostnames),
`telnet <ip>`, `ssh -l <user> <ip>`, `netstat`, `hostname`, `cls`, `help`,
`ip <addr> <mask> [gateway]` (quick static config), `dhcp`. Windows-style
output (`Reply from 10.0.0.1: bytes=32 time<1ms TTL=255`, `Request timed
out.`, `Destination host unreachable.`).

## Syslog

Devices emit IOS-format messages as `LabEvent::Syslog` and on the console:
`%LINK-3-UPDOWN`, `%LINEPROTO-5-UPDOWN`, `%LINK-5-CHANGED` (administratively
down), `%SYS-5-CONFIG_I` (on leaving config mode: `Configured from console by
console`), `%SYS-5-RESTART`, `%OSPF-5-ADJCHG`, `%SPANTREE-2-BLOCK_BPDUGUARD`,
`%PM-4-ERR_DISABLE`, `%PORT_SECURITY-2-PSECURE_VIOLATION`, `%DHCPD-4-PING_CONFLICT`
(not required), `%HSRP-5-STATECHANGE`, `%SEC-6-IPACCESSLOGP` (ACL `log`),
`%CDP-4-NATIVE_VLAN_MISMATCH`, `%CDP-4-DUPLEX_MISMATCH`. `line` is the fully
formatted message (`*Mar  1 00:02:11.003: %LINK-3-UPDOWN: Interface
GigabitEthernet0/1, changed state to up`).

## Packet tracing (simulation mode)

With capture on, every hop of every frame yields a `PacketEvent` with an
OSI-style layer breakdown and a plain-English `decision`, e.g. *"The switch
looks up 0050.7966.6801 in the MAC table for VLAN 10: not found, so it floods
the frame out of every other port in VLAN 10 (Fa0/2, Gi0/1)."* or *"The
router's inbound ACL 101 on Gi0/0 matches line 10 `deny icmp any any`: the
packet is dropped."* These explanations are a product feature — make them
genuinely instructive. `start_trace` injects one PDU and its events carry the
`TraceId`; `TraceDone` reports success or the reason it died. Both a trace and
a probe give the last word as the reason: a device that turned the PDU down,
then what the far end answered (or did not), and only then what held it up on
the way. Of a frame sent out of several ports at once, one copy lost on a
faulty cable is no reason once another copy arrived; a probe tries again after
such a loss, and says so only when no try got through.

## Validation you must do

1. Unit + scenario tests (`cargo test -p nocturne-netsim`), at least:
   two hosts on a switch (first ping `.!!!!` then `!!!!!`); VLAN isolation and
   trunking incl. native VLAN and allowed-list pruning; router-on-a-stick;
   L3-switch SVIs; three-router static routing + traceroute hop list; OSPF
   triangle incl. link failure reconvergence and multi-area; RIP; STP triangle
   (one blocked port, root by priority, failover); EtherChannel; DHCP direct
   and via relay; NAT overload to the `cloud`; standard + extended ACLs with
   counters; HSRP failover; port security err-disable; CDP/LLDP tables;
   power-cycle keeps startup only; flows move counters and stop on a cut;
   every `Fault`; `to_spec`/`from_spec` round-trip; running-config round-trip
   for a config that touches every supported feature; determinism (two runs,
   identical transcripts and event logs).
2. **Fuzz-style robustness test:** feed several hundred thousand
   pseudo-random bytes and several thousand random-but-plausible command lines
   (random words from the grammar with random args) to consoles in every mode;
   no panics, no unbounded output, lab invariants still hold.
3. **Real-parser validation:** `pip install textfsm` and use the templates in
   `/home/user/.cache/vendor/ntc-templates/ntc_templates/templates/` to parse
   your output for: `show ip interface brief`, `show interfaces`, `show
   interfaces status`, `show interfaces switchport`, `show interfaces trunk`
   (if a template exists), `show vlan`, `show mac address-table`, `show ip
   arp`, `show ip route`, `show cdp neighbors`, `show cdp neighbors detail`,
   `show lldp neighbors`, `show lldp neighbors detail`, `show spanning-tree`,
   `show etherchannel summary`, `show ip ospf neighbor`, `show inventory`,
   `show access-lists`, `show ip dhcp binding` (where templates exist; they
   are named `cisco_ios_<command with underscores>.textfsm`). Every one must
   parse into sensible, complete records. Keep the harness as
   `crates/nocturne-netsim/tests/ntc_validate.py` plus a small Rust example
   binary (`examples/dump.rs`) that builds a reference lab and prints the
   command outputs for it; record the final results in your report. `show
   version` is exempt (own banner).
4. A reference lab builder `pub fn demo_campus() -> LabSpec` (in a `demo`
   module): one `cloud`, an edge router doing NAT + default route, two L3
   distribution switches running OSPF + HSRP for the user VLANs, three access
   switches with redundant uplinks (STP blocking visible), VLANs 10 (Staff),
   20 (Guest), 30 (Voice), 99 (Management), a server, ~6 hosts on DHCP, an
   `nms` in VLAN 99, every network device with a management SVI/loopback, vty
   `login local` + `username admin privilege 15 secret nocturne`, and four
   background flows, two of them marked (voice EF, the backup CS1). The edge
   router carries a small real QoS configuration, so that whoever opens the
   lab sees QoS at work in `show policy-map interface`: the uplink is shaped
   to 6 Mbit/s with voice in a priority class, and guests are recognised by
   address on the inside interfaces, policed to 3 Mbit/s and marked CS1,
   which on the uplink is the class that loses when staff browsing peaks.
   After `settle`, every host can reach `8.8.8.8` on the
   cloud and the `nms` can `probe_ping` every device's `mgmt_ip`. Also ship
   five small teaching labs as `pub fn examples() -> Vec<LabSpec>` (basic
   switching; VLANs + trunk; router-on-a-stick; OSPF triangle; DHCP + NAT).

## Suggested module layout (not binding)

`lib.rs` (public types) · `lab.rs` (arena, links, time, events) · `dataplane/`
(`ethernet.rs`, `switching.rs`, `stp.rs`, `ip.rs`, `arp.rs`, `routing.rs`,
`ospf.rs`, `rip.rs`, `acl.rs`, `nat.rs`, `dhcp.rs`, `hsrp.rs`, `walker.rs`) ·
`device/` (`model.rs` config model, `ios/` (`parser.rs`, `exec.rs`,
`config.rs`, `show/*.rs`, `runcfg.rs`, `help.rs`), `host.rs`, `line.rs` line
editor) · `flows.rs` · `faults.rs` · `demo.rs`.

Keep the device configuration model separate from the IOS command front end:
a RouterOS-style personality will be added on the same model later.
