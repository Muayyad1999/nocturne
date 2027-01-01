//! Public data types: the lab file format, views, events and faults.
//!
//! Everything here is plain serialisable data; the behaviour lives in [`crate::Lab`].

use serde::{Deserialize, Serialize};

/// Stable for the life of the lab, never reused.
pub type NodeId = u32;
pub type LinkId = u32;
pub type ConsoleId = u32;
pub type FlowId = u32;
pub type FaultId = u32;
pub type TraceId = u32;
/// Simulated time in microseconds since the lab was created.
pub type SimTime = u64;

// ------------------------------------------------------------------ errors

/// Why a lab API call was refused.
#[derive(thiserror::Error, Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LabError {
    #[error("no node with id {0}")]
    UnknownNode(NodeId),
    #[error("no node named \"{0}\"")]
    UnknownNodeName(String),
    #[error("no link with id {0}")]
    UnknownLink(LinkId),
    #[error("unknown device model \"{0}\"")]
    UnknownModel(String),
    #[error("a node named \"{0}\" already exists")]
    DuplicateName(String),
    #[error("\"{0}\" is not a valid node name")]
    InvalidName(String),
    #[error("{node} has no interface \"{interface}\"")]
    UnknownInterface { node: String, interface: String },
    #[error("{node} {interface} is already cabled")]
    InterfaceInUse { node: String, interface: String },
    #[error("a link needs two different nodes")]
    SelfLink,
    #[error("{0} has no command line")]
    NoCli(String),
    #[error("{0} is powered off")]
    PoweredOff(String),
    #[error("{0} is not an end host")]
    NotAHost(String),
    #[error("invalid address: {0}")]
    InvalidAddress(String),
    #[error("invalid lab: {0}")]
    InvalidSpec(String),
    #[error("not supported: {0}")]
    Unsupported(String),
}

// ---------------------------------------------------------------- lab file

/// A complete, serialisable lab: what [`crate::Lab::from_spec`] loads and
/// [`crate::Lab::to_spec`] saves.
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
    /// Addition to the contract: what transmits in the air besides the lab's
    /// own radios, as each radio hears it. Left out of the saved lab while
    /// there is nothing, so older files load and save unchanged.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub rf: Vec<RfSource>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct NodeSpec {
    /// Unique; also the initial hostname.
    pub name: String,
    /// Key into [`crate::catalog`].
    pub model: String,
    pub x: f32,
    pub y: f32,
    /// Defaults to `true`.
    pub powered: bool,
    /// Network devices: CLI configuration text applied at boot.
    pub startup_config: Option<String>,
    /// End hosts: addressing and services.
    pub host: Option<HostConfig>,
    /// Addition to the contract: the switch's VLAN database (`flash:vlan.dat`), as
    /// `vlan N` / ` name X` lines. Real switches keep VLANs outside the startup
    /// configuration unless VTP is transparent; this field lets them survive a
    /// save/load. Hand-written labs can simply put `vlan` lines in `startup_config`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub vlan_dat: Option<String>,
    /// Addition to the contract: size of the device's RSA host key, if one was
    /// generated (`crypto key generate rsa`). Real devices keep the key outside
    /// the configuration; without it SSH to the device is refused.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rsa_key_bits: Option<u16>,
    /// Addition to the contract: options of the simulated node itself. Left out
    /// of the saved lab while every option is off, so older files load and
    /// save unchanged.
    #[serde(skip_serializing_if = "NodeOptions::is_default")]
    pub options: NodeOptions,
}

impl Default for NodeSpec {
    fn default() -> Self {
        NodeSpec {
            name: String::new(),
            model: String::new(),
            x: 0.0,
            y: 0.0,
            powered: true,
            startup_config: None,
            host: None,
            vlan_dat: None,
            rsa_key_bits: None,
            options: NodeOptions::default(),
        }
    }
}

/// How a simulated node behaves where nobody knows how the real platform it
/// stands for behaves, so that a test can try each answer. Every option is off
/// by default. Only the lab radio (`radio_catalog`) reads them; other nodes
/// keep them and ignore them.
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq, Eq)]
#[serde(default)]
pub struct NodeOptions {
    /// A `radio ... set` the radio's country does not allow is accepted, and
    /// the radio goes `down` instead of refusing it: the worst outcome the
    /// RouterOS manual describes for a disallowed frequency.
    pub accepts_disallowed: bool,
    /// Setting the scan list of an associated non-root to another one ends the
    /// association and starts its search again. Off, the association holds and
    /// the new list is walked when it is lost.
    pub list_change_restarts: bool,
    /// Setting a property to the value it has starts the radio again. Off, it
    /// changes nothing.
    pub same_value_restarts: bool,
    /// How long a root goes on serving on its old channel after it has
    /// answered a `set channel`, in simulated milliseconds: a real radio is
    /// remembered to return its prompt before it retunes.
    pub retune_after_ms: u32,
    /// The version the node reports in place of its model's.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub software: Option<String>,
    /// A control frequency the channel list prints without a mark and the
    /// radio treats as a radar channel all the same: a root waits 60 s on it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unmarked_radar: Option<u32>,
    /// The mast the node stands on. The simulator only keeps it: whoever maps
    /// the lab reads it, and takes a radio without one for a site of its own.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub site: Option<String>,
    /// A root learns what is behind a station on a port of that station's own
    /// (`Dot11Radio0.1`) and not on the radio. The port is named in the bridge
    /// table and nowhere else.
    pub station_ports: bool,
}

impl NodeOptions {
    pub fn is_default(&self) -> bool {
        *self == NodeOptions::default()
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct HostConfig {
    pub dhcp: bool,
    /// `"192.168.1.10"`.
    pub ip: Option<String>,
    /// `"255.255.255.0"`.
    pub mask: Option<String>,
    pub gateway: Option<String>,
    pub dns: Option<String>,
    /// Extra addresses the node answers for, `"8.8.8.8/32"` style. On a multi-port
    /// node (`cloud`) an entry may be bound to a port: `"203.0.113.1/30@Ethernet1"`.
    pub extra_ips: Vec<String>,
    /// `"http"`, `"dns"`, `"dhcp"`, `"tftp"`, `"syslog"`, `"ntp"`, `"ssh"`, `"telnet"`.
    pub services: Vec<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct LinkSpec {
    pub a: Endpoint,
    pub b: Endpoint,
    #[serde(default)]
    pub cable: CableKind,
}

/// One end of a link, by node *name*.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct Endpoint {
    pub node: String,
    pub interface: String,
}

// Not `Eq`: a radio cable carries its loss as a float.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum CableKind {
    #[default]
    Auto,
    Copper,
    Fiber,
    /// Out-of-band console cable between the well-known ports `Console` (network
    /// device) and `RS232` (host). Never carries frames.
    Console,
    /// Addition to the contract: the air between two radio ports of lab radios
    /// (`{"radio": {"path_loss_db": 78.0}}`). The signal at one end is the other
    /// end's transmit power less `path_loss_db`. It carries frames only while
    /// one of its ends is associated with the other; a radio port may have
    /// several, one for each radio it can hear.
    Radio {
        #[serde(default = "default_path_loss_db")]
        path_loss_db: f64,
    },
}

/// A few kilometres between two dish antennas: -55 dBm at 23 dBm of power.
pub const DEFAULT_PATH_LOSS_DB: f64 = 78.0;

fn default_path_loss_db() -> f64 {
    DEFAULT_PATH_LOSS_DB
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
#[serde(default)]
pub struct NoteSpec {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub text: String,
    pub color: String,
}

/// A transmitter in the air that is not one of the lab's radios, as one of
/// them hears it. A transmitter two radios hear is two entries with the same
/// `address`: they transmit in the same seconds.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct RfSource {
    /// Name of the radio node it is heard at.
    pub node: String,
    /// The middle of the channel it transmits on, MHz (1000 to 100000).
    pub centre_mhz: u32,
    /// 5, 10, 20, 40, 80 or 160; 20 where it is left out.
    #[serde(default = "default_rf_width_mhz")]
    pub width_mhz: u32,
    /// What the node's radio receives of it, over its whole width (-120 to 0).
    pub level_dbm: f64,
    /// A scan reads its name and address; so where it is left out. `false` for
    /// what is not a network of the radio's own kind: it raises the noise and
    /// is never listed. A channel narrower than 20 MHz cannot be decoded.
    #[serde(default = "default_true")]
    pub decodable: bool,
    /// How often it transmits: always, where it is left out.
    #[serde(default)]
    pub busy: RfBusy,
    /// Decibels taken off the signal-to-noise a rate is chosen by, in every
    /// second it transmits on or beside the radio's channel, whatever its own
    /// level: the link then carries less than its printed figures promise.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub penalty: Option<f64>,
    /// The 20 MHz channel a scan finds it on. Left out: the lowest one of its
    /// width.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub control_mhz: Option<u32>,
    /// What a scan prints of it. Left out, the network is `NEIGHBOR`, and the
    /// address and the name follow its place in the list: `02:00:5e:20:00:07`
    /// and `nb-7` for the seventh, or a number no source has where another one
    /// has that address. The lab writes these two out when it takes the list,
    /// so that they stay with the source.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub address: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ssid: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

impl Default for RfSource {
    /// For code that fills in the rest: the node, the centre and the level are
    /// nobody's to assume, and a lab file has to state them.
    fn default() -> Self {
        RfSource {
            node: String::new(),
            centre_mhz: 0,
            width_mhz: default_rf_width_mhz(),
            level_dbm: 0.0,
            decodable: default_true(),
            busy: RfBusy::default(),
            penalty: None,
            control_mhz: None,
            address: None,
            ssid: None,
            name: None,
        }
    }
}

fn default_rf_width_mhz() -> u32 {
    20
}

fn default_true() -> bool {
    true
}

/// The share of the seconds a source transmits in, 0 to 1. Which seconds they
/// are follows from the lab's seed, the source and the second.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum RfBusy {
    Constant(f64),
    /// One share for each hour of the simulated week, 168 of them. The first
    /// is Monday 00:00 to 01:00, which is when a lab's clock starts.
    Weekly(Vec<f64>),
}

impl Default for RfBusy {
    /// Always transmitting.
    fn default() -> Self {
        RfBusy::Constant(1.0)
    }
}

/// Background traffic that moves interface counters without emitting packets.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct FlowSpec {
    pub name: String,
    /// Source node name.
    pub src: String,
    pub dst_ip: String,
    /// Average rate in bits per second.
    pub bps: u64,
    pub pattern: FlowPattern,
    pub enabled: bool,
    /// Addition to the contract: the DSCP marking the traffic carries, 0 to 63
    /// (46 = EF). `None`, the default, states no marking, and the traffic goes
    /// out unmarked as on a real network: DSCP 0, which `match dscp default`
    /// matches. Left out of the saved lab when unset, so labs saved before
    /// the field existed load and save unchanged.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dscp: Option<u8>,
}

impl Default for FlowSpec {
    fn default() -> Self {
        FlowSpec {
            name: String::new(),
            src: String::new(),
            dst_ip: String::new(),
            bps: 0,
            pattern: FlowPattern::Constant,
            enabled: true,
            dscp: None,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum FlowPattern {
    #[default]
    Constant,
    /// Rate swings between 0 and 2 × `bps` over `period_s` seconds.
    Sine { period_s: u32 },
    /// `on_s` seconds at a rate that averages to `bps`, then `off_s` seconds idle.
    Burst { on_s: u32, off_s: u32 },
}

/// Live state of a flow, as returned by [`crate::Lab::flows`].
#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct FlowState {
    /// The forwarding path currently delivers the traffic.
    pub active: bool,
    /// Rate being offered right now (pattern applied), bits per second.
    pub current_bps: u64,
    /// Octets delivered end to end since the flow was added.
    pub delivered_octets: u64,
    /// Addition to the contract: what reaches the destination of it right now,
    /// bits per second, after what the devices and the cables on the way held
    /// back. Worked out once a second of simulated time, like the offered rate.
    #[serde(default)]
    pub delivered_bps: u64,
    /// Node names along the resolved path, source first.
    pub path: Vec<String>,
    /// Why the flow is not delivering, empty when `active`.
    pub reason: String,
}

// ---------------------------------------------------------------- catalog

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct ModelInfo {
    /// `"router"`, `"switch"`, `"switch-l3"`, `"pc"`, ...
    pub id: String,
    pub kind: NodeKind,
    /// `"Router (4 × GE)"`.
    pub label: String,
    pub description: String,
    /// Full interface names in display order.
    pub interfaces: Vec<String>,
    pub cli: CliKind,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum NodeKind {
    Router,
    Switch,
    L3Switch,
    Firewall,
    AccessPoint,
    Pc,
    Laptop,
    Server,
    Printer,
    Phone,
    Cloud,
    Nms,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum CliKind {
    Ios,
    Host,
    None,
}

// ------------------------------------------------------------ automation

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct ConfigOutcome {
    pub lines: Vec<ConfigLineResult>,
    /// No line was rejected.
    pub ok: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct ConfigLineResult {
    pub line: String,
    /// What the device printed in response (often empty).
    pub output: String,
    /// The device rejected the line.
    pub error: bool,
}

// ------------------------------------------------------------- inspection

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct LabSnapshot {
    pub name: String,
    pub description: String,
    pub now: SimTime,
    pub nodes: Vec<NodeView>,
    pub links: Vec<LinkView>,
    pub notes: Vec<NoteSpec>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct NodeView {
    pub id: NodeId,
    pub name: String,
    pub hostname: String,
    pub model: String,
    pub kind: NodeKind,
    pub x: f32,
    pub y: f32,
    pub powered: bool,
    pub cli: CliKind,
    pub interfaces: Vec<IfView>,
    /// Best address to manage the device on.
    pub mgmt_ip: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct IfView {
    /// `"GigabitEthernet0/1"`.
    pub name: String,
    /// `"Gi0/1"`.
    pub short: String,
    pub link: Option<LinkId>,
    pub admin_up: bool,
    pub oper_up: bool,
    pub light: Light,
    /// `"10.0.0.1/24"`.
    pub ip: Option<String>,
    /// `"access 10"` | `"trunk"` | `"routed"` | `"host"` | `""`.
    pub mode: String,
    pub description: String,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum Light {
    /// Up and forwarding.
    Green,
    /// Up but not (yet) forwarding: spanning tree listening/learning/blocking.
    Amber,
    /// Cabled but down (shutdown, err-disabled, far end down).
    Red,
    /// No cable, or the device is powered off.
    Off,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct LinkView {
    pub id: LinkId,
    pub a: NodeId,
    pub a_if: String,
    pub b: NodeId,
    pub b_if: String,
    pub cable: CableKind,
    pub up: bool,
    pub a_light: Light,
    pub b_light: Light,
    /// Current simulated rate from `a` to `b`, bits per second.
    pub bps_ab: u64,
    pub bps_ba: u64,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct NodeTables {
    pub routes: Vec<RouteRow>,
    pub arp: Vec<ArpRow>,
    pub mac: Vec<MacRow>,
    pub vlans: Vec<VlanRow>,
    pub stp: Vec<StpRow>,
    pub neighbors: Vec<NeighborRow>,
    pub ospf_neighbors: Vec<OspfNeighborRow>,
    pub dhcp_bindings: Vec<DhcpRow>,
    pub nat: Vec<NatRow>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct RouteRow {
    /// `"C"`, `"S"`, `"S*"`, `"O"`, `"O IA"`, `"O E2"`, `"R"`.
    pub code: String,
    /// `"10.0.0.0/24"`.
    pub prefix: String,
    pub ad: u32,
    pub metric: u32,
    /// Empty for directly connected routes.
    pub next_hop: String,
    pub interface: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct ArpRow {
    pub ip: String,
    /// `"0050.7966.6801"`.
    pub mac: String,
    pub interface: String,
    /// Zero for the device's own addresses.
    pub age_s: u64,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct MacRow {
    pub vlan: u16,
    pub mac: String,
    /// `"DYNAMIC"` or `"STATIC"`.
    pub kind: String,
    pub port: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct VlanRow {
    pub id: u16,
    pub name: String,
    /// `"active"` or `"suspended"`.
    pub status: String,
    /// Short names of the access ports in the VLAN.
    pub ports: Vec<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct StpRow {
    pub vlan: u16,
    pub interface: String,
    /// `"Root"`, `"Desg"`, `"Altn"`, `"Back"`.
    pub role: String,
    /// `"FWD"`, `"BLK"`, `"LIS"`, `"LRN"`.
    pub state: String,
    pub cost: u32,
    /// `"32778 0050.7966.6801"` (priority and address).
    pub root_id: String,
    pub bridge_id: String,
    /// This bridge is the root of the VLAN.
    pub is_root: bool,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct NeighborRow {
    /// `"CDP"` or `"LLDP"`.
    pub protocol: String,
    pub local_if: String,
    pub device: String,
    pub remote_if: String,
    pub platform: String,
    pub mgmt_ip: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct OspfNeighborRow {
    pub neighbor_id: String,
    pub priority: u8,
    /// `"FULL/DR"`, `"2WAY/DROTHER"`, `"INIT/DROTHER"`, ...
    pub state: String,
    pub dead_time_s: u64,
    pub address: String,
    pub interface: String,
    pub area: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct DhcpRow {
    pub ip: String,
    pub mac: String,
    pub pool: String,
    /// Seconds until the lease expires.
    pub expires_s: u64,
    /// `"Automatic"`.
    pub kind: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct NatRow {
    /// `"icmp"`, `"tcp"`, `"udp"` or `"---"` for a static entry.
    pub protocol: String,
    pub inside_global: String,
    pub inside_local: String,
    pub outside_local: String,
    pub outside_global: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct NodeMetrics {
    pub hostname: String,
    pub uptime_s: u64,
    pub cpu_pct: f32,
    pub mem_used: u64,
    pub mem_total: u64,
    pub temperature_c: f32,
    pub interfaces: Vec<IfCounters>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct IfCounters {
    pub name: String,
    pub description: String,
    pub admin_up: bool,
    pub oper_up: bool,
    pub speed_bps: u64,
    pub mtu: u32,
    pub in_octets: u64,
    pub out_octets: u64,
    pub in_pkts: u64,
    pub out_pkts: u64,
    pub in_errors: u64,
    pub out_errors: u64,
    pub in_discards: u64,
    pub out_discards: u64,
    pub crc: u64,
    pub last_change: SimTime,
}

// ------------------------------------------------------------------ probes

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct ProbeResult {
    pub ok: bool,
    /// Round-trip time of the successful exchange, microseconds.
    pub rtt_us: u64,
    /// The forward path, source first. On failure: as far as the probe got.
    pub hops: Vec<ProbeHop>,
    /// Why the probe failed; empty on success.
    pub reason: String,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default, PartialEq)]
pub struct ProbeHop {
    pub node: NodeId,
    pub name: String,
    /// Empty on the source.
    pub in_if: String,
    /// Empty on the destination.
    pub out_if: String,
    /// What the device did with the packet.
    pub note: String,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum PduKind {
    Icmp,
    Tcp { port: u16 },
    Udp { port: u16 },
}

// ------------------------------------------------------------------ events

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum LabEvent {
    LinkState {
        link: LinkId,
        up: bool,
    },
    Syslog {
        node: NodeId,
        time: SimTime,
        severity: u8,
        facility: String,
        mnemonic: String,
        message: String,
        /// The fully formatted line, timestamp included.
        line: String,
    },
    Packet(PacketEvent),
    /// Configuration or tables changed: the host should refresh its views.
    NodeChanged {
        node: NodeId,
    },
    TraceDone {
        trace: TraceId,
        ok: bool,
        summary: String,
    },
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct PacketEvent {
    pub trace: Option<TraceId>,
    /// Identity of the PDU; stays the same while it is forwarded, routed or translated.
    pub pdu: u64,
    /// Lab-wide, strictly increasing event number.
    pub seq: u32,
    pub time: SimTime,
    pub kind: PacketEventKind,
    pub at: NodeId,
    /// `Received` only: the node the frame came from.
    pub from: Option<NodeId>,
    /// `Received` only: the link the frame crossed.
    pub link: Option<LinkId>,
    /// `"ARP"`, `"ICMP"`, `"DHCP"`, `"OSPF"`, `"STP"`, `"TCP"`, `"UDP"`, `"CDP"`, ...
    pub protocol: String,
    /// `"ICMP echo request 10.0.0.2 → 10.0.1.5"`.
    pub summary: String,
    /// OSI-style breakdown for the inspector.
    pub layers: Vec<LayerInfo>,
    /// Plain English: what this device did and why.
    pub decision: String,
    /// Addition to the contract: the interface involved at `at` (ingress for
    /// `Received`/`Dropped` on input, egress for `Forwarded` out of one port), or empty.
    #[serde(default)]
    pub interface: String,
    /// Addition to the contract: `seq` of the event this one follows from (0 = none),
    /// so a flooded frame's branches can be told apart.
    #[serde(default)]
    pub parent: u32,
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum PacketEventKind {
    Created,
    Forwarded,
    Received,
    Delivered,
    Dropped,
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub struct LayerInfo {
    /// OSI layer number: 2, 3, 4 or 7.
    pub layer: u8,
    pub title: String,
    pub lines: Vec<String>,
}

// ------------------------------------------------------------------ faults

// Not `Eq`: an interferer carries its level as a float.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "snake_case")]
pub enum Fault {
    LinkDown {
        link: LinkId,
    },
    InterfaceErrors {
        node: NodeId,
        interface: String,
        crc_per_s: u32,
    },
    PacketLoss {
        link: LinkId,
        percent: u8,
    },
    Flapping {
        link: LinkId,
        period_s: u32,
    },
    HighCpu {
        node: NodeId,
        percent: u8,
    },
    PowerOff {
        node: NodeId,
    },
    DuplexMismatch {
        link: LinkId,
    },
    /// Addition to the contract: radar is heard at a lab radio on the 20 MHz
    /// channel of this control frequency, for as long as the fault stands. A
    /// root whose channel lies on it leaves 10 s later for the next channel of
    /// its own list, and keeps off the old one for 1800 s; clearing the fault
    /// ends the radar and not that time.
    Radar {
        node: NodeId,
        control_mhz: u32,
    },
    /// Addition to the contract: a scan of this lab radio goes on after its
    /// last round, until the fault is cleared or its console stops it.
    ScanNeverEnds {
        node: NodeId,
    },
    /// Addition to the contract: one more source in the air
    /// ([`LabSpec::rf`]), gone when the fault is cleared. One with the node
    /// and the address of a listed source takes its place meanwhile, so that
    /// a source can be silenced as well as added.
    Interferer {
        source: RfSource,
    },
    /// Addition to the contract, as are all that follow; each acts on a lab
    /// radio's node. An entry of the schedule runs for the first time the
    /// moment it is added (or the node starts), and then at its interval.
    GuardRunsAtOnce {
        node: NodeId,
    },
    /// An entry prints its next run as it should be and runs `by_s` seconds
    /// after it.
    GuardRunsLate {
        node: NodeId,
        by_s: u32,
    },
    /// An entry prints its next run three quarters of its interval too early,
    /// and runs when it should.
    GuardDueEarly {
        node: NodeId,
    },
    /// An entry prints no next run at all.
    GuardNoNextRun {
        node: NodeId,
    },
    /// An entry that removes itself is still there, and says nothing.
    GuardKeepsEntry {
        node: NodeId,
    },
    /// `schedule remove` typed at a prompt leaves the entry, and says nothing.
    GuardRemoveKeepsEntry {
        node: NodeId,
    },
    /// The lines of an entry after the one that removes it do not run.
    GuardStopsAfterRemove {
        node: NodeId,
    },
    /// A setting of this property is accepted and not stored: it keeps its old
    /// value.
    SettingNotTaken {
        node: NodeId,
        property: String,
    },
    /// Every setting of another property changes this one too, each time to
    /// another value.
    SetAlsoChanges {
        node: NodeId,
        property: String,
    },
    /// The node's clock is this far from where it was, as a time server would
    /// move it; clearing the fault moves it back. Nothing else is timed by it.
    ClockStep {
        node: NodeId,
        by_s: i64,
    },
}
