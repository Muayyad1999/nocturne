//! The vendor-neutral data model every collector produces.
//!
//! Profiles map each platform's parsed output into these shapes, so the rest
//! of Nocturne (topology, monitoring, the AI's tools, the UI) never looks at
//! vendor-specific fields. Deserialisation is deliberately lenient — numbers
//! may arrive as strings, booleans as "up"/"yes" — because the values come
//! out of text parsers.

use indexmap::IndexMap;
use serde::{Deserialize, Serialize};

/// The kinds of structured data a profile can collect.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Facts,
    Interfaces,
    Neighbors,
    Vlans,
    MacTable,
    Arp,
    Routes,
    Health,
    Inventory,
    /// Per-class quality-of-service statistics.
    Qos,
    /// One row per radio interface ([`Radio`]).
    Radio,
    /// One row per peer registered on a radio interface ([`RadioPeer`]).
    // A kind of its own and not a list inside `Radio`: a profile's `map`
    // nests one level only, a master can hold several peers, and the two
    // reads fail independently.
    RadioPeers,
    /// Addresses a DHCP server on the device handed out or keeps for somebody,
    /// one row per client ([`Lease`]).
    Leases,
    /// Ranges the device hands addresses out from ([`AddressPool`]).
    AddressPools,
}

impl Kind {
    pub const ALL: [Kind; 14] = [
        Kind::Facts,
        Kind::Interfaces,
        Kind::Neighbors,
        Kind::Vlans,
        Kind::MacTable,
        Kind::Arp,
        Kind::Routes,
        Kind::Health,
        Kind::Inventory,
        Kind::Qos,
        Kind::Radio,
        Kind::RadioPeers,
        Kind::Leases,
        Kind::AddressPools,
    ];

    pub fn as_str(self) -> &'static str {
        match self {
            Kind::Facts => "facts",
            Kind::Interfaces => "interfaces",
            Kind::Neighbors => "neighbors",
            Kind::Vlans => "vlans",
            Kind::MacTable => "mac_table",
            Kind::Arp => "arp",
            Kind::Routes => "routes",
            Kind::Health => "health",
            Kind::Inventory => "inventory",
            Kind::Qos => "qos",
            Kind::Radio => "radio",
            Kind::RadioPeers => "radio_peers",
            Kind::Leases => "leases",
            Kind::AddressPools => "address_pools",
        }
    }

    /// Kinds that describe the device as a whole: one row, not a table.
    pub fn is_single_row(self) -> bool {
        matches!(self, Kind::Facts | Kind::Health)
    }

    /// A row of this kind with nothing in it. Its keys are the fields a
    /// profile's `map` may fill; a field that is itself an object lists its
    /// own fields (`counters`), or is empty when it takes any key (`extra`).
    pub fn empty_row(self) -> serde_json::Map<String, serde_json::Value> {
        let row = match self {
            Kind::Facts => serde_json::to_value(Facts::default()),
            Kind::Interfaces => serde_json::to_value(Interface::default()),
            Kind::Neighbors => serde_json::to_value(Neighbor::default()),
            Kind::Vlans => serde_json::to_value(Vlan::default()),
            Kind::MacTable => serde_json::to_value(MacEntry::default()),
            Kind::Arp => serde_json::to_value(ArpEntry::default()),
            Kind::Routes => serde_json::to_value(Route::default()),
            Kind::Health => serde_json::to_value(Health::default()),
            Kind::Inventory => serde_json::to_value(InventoryItem::default()),
            Kind::Qos => serde_json::to_value(QosClass::default()),
            Kind::Radio => serde_json::to_value(Radio::default()),
            Kind::RadioPeers => serde_json::to_value(RadioPeer::default()),
            Kind::Leases => serde_json::to_value(Lease::default()),
            Kind::AddressPools => serde_json::to_value(AddressPool::default()),
        };
        match row {
            Ok(serde_json::Value::Object(row)) => row,
            _ => serde_json::Map::new(),
        }
    }

    /// The fields of this kind that name one of the device's own interfaces.
    /// (A neighbour's `remote_interface` names a port of another device.)
    // A VLAN's parent, a bond's members, a MAC entry's bridge and the radio a
    // virtual one sits on are looked up among the interfaces by name, so they
    // are spelled the way `Interface.name` is. A radio's `default_name` is
    // not here: it is what the device's own export addresses it by, and is
    // kept as printed.
    pub fn interface_fields(self) -> &'static [&'static str] {
        match self {
            Kind::Interfaces => &["name", "parent", "members"],
            Kind::Neighbors => &["local_interface"],
            Kind::Vlans => &["interfaces", "parent", "tagged", "untagged"],
            Kind::MacTable => &["interface", "bridge"],
            Kind::Radio => &["interface", "virtual_of"],
            Kind::AddressPools => &["interfaces"],
            Kind::Arp | Kind::Routes | Kind::Qos | Kind::RadioPeers | Kind::Leases => {
                &["interface"]
            }
            Kind::Facts | Kind::Health | Kind::Inventory => &[],
        }
    }
}

impl std::fmt::Display for Kind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Facts {
    #[serde(deserialize_with = "lenient::string")]
    pub hostname: String,
    #[serde(deserialize_with = "lenient::string")]
    pub vendor: String,
    #[serde(deserialize_with = "lenient::string")]
    pub model: String,
    /// Operating system family, e.g. "IOS-XE", "RouterOS", "Junos".
    #[serde(deserialize_with = "lenient::string")]
    pub os: String,
    #[serde(deserialize_with = "lenient::string")]
    pub os_version: String,
    #[serde(deserialize_with = "lenient::string")]
    pub serial: String,
    #[serde(deserialize_with = "lenient::opt_u64")]
    pub uptime_s: Option<u64>,
    /// Anything else worth keeping (image file, config register, stack members…).
    pub extra: IndexMap<String, String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Interface {
    #[serde(deserialize_with = "lenient::string")]
    pub name: String,
    #[serde(deserialize_with = "lenient::string")]
    pub description: String,
    #[serde(deserialize_with = "lenient::opt_bool")]
    pub admin_up: Option<bool>,
    #[serde(deserialize_with = "lenient::opt_bool")]
    pub oper_up: Option<bool>,
    #[serde(deserialize_with = "lenient::opt_u64")]
    pub speed_bps: Option<u64>,
    #[serde(deserialize_with = "lenient::string")]
    pub duplex: String,
    #[serde(deserialize_with = "lenient::opt_u64")]
    pub mtu: Option<u64>,
    #[serde(deserialize_with = "lenient::string")]
    pub mac: String,
    /// Addresses in CIDR form, e.g. "10.0.0.1/24".
    #[serde(deserialize_with = "lenient::strings")]
    pub ipv4: Vec<String>,
    #[serde(deserialize_with = "lenient::strings")]
    pub ipv6: Vec<String>,
    /// Addresses of either family that are configured here and not in use,
    /// where the profile reads them: switched off themselves, or on an
    /// interface that is. The device does not answer on them, so they are in
    /// neither of the two lists above; and nobody else may be given one. In
    /// CIDR form.
    #[serde(deserialize_with = "lenient::strings")]
    pub addresses_off: Vec<String>,
    /// "access", "trunk", "routed" or empty when unknown.
    #[serde(deserialize_with = "lenient::string")]
    pub mode: String,
    /// Access VLAN (or native VLAN on a trunk).
    #[serde(deserialize_with = "lenient::opt_u64")]
    pub vlan: Option<u64>,
    /// Hardware or media type as the device reports it.
    #[serde(deserialize_with = "lenient::string")]
    pub kind: String,
    pub counters: Counters,
    /// The interface a VLAN interface rides on, where the profile reads it
    /// (RouterOS: `interface=` of `/interface vlan`). Absent means it was not
    /// read, never "rides on nothing".
    #[serde(deserialize_with = "lenient::opt_string")]
    pub parent: Option<String>,
    /// A bond's members, where the profile reads them (RouterOS: `slaves=`
    /// of `/interface bonding`). Absent means they were not read, which is
    /// not a bond with no members. The collector keeps no blank value, so a
    /// bond whose listing names no member reads as not read too; the reach
    /// walk treats the two alike (`unknown`).
    #[serde(deserialize_with = "lenient::opt_strings")]
    pub members: Option<Vec<String>>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Counters {
    #[serde(deserialize_with = "lenient::opt_u64")]
    pub in_octets: Option<u64>,
    #[serde(deserialize_with = "lenient::opt_u64")]
    pub out_octets: Option<u64>,
    #[serde(deserialize_with = "lenient::opt_u64")]
    pub in_packets: Option<u64>,
    #[serde(deserialize_with = "lenient::opt_u64")]
    pub out_packets: Option<u64>,
    #[serde(deserialize_with = "lenient::opt_u64")]
    pub in_errors: Option<u64>,
    #[serde(deserialize_with = "lenient::opt_u64")]
    pub out_errors: Option<u64>,
    #[serde(deserialize_with = "lenient::opt_u64")]
    pub in_discards: Option<u64>,
    #[serde(deserialize_with = "lenient::opt_u64")]
    pub out_discards: Option<u64>,
    #[serde(deserialize_with = "lenient::opt_u64")]
    pub crc: Option<u64>,
    /// Rates as the device computes them (often a 5-minute average).
    #[serde(deserialize_with = "lenient::opt_u64")]
    pub in_rate_bps: Option<u64>,
    #[serde(deserialize_with = "lenient::opt_u64")]
    pub out_rate_bps: Option<u64>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Neighbor {
    #[serde(deserialize_with = "lenient::string")]
    pub local_interface: String,
    #[serde(deserialize_with = "lenient::string")]
    pub device: String,
    #[serde(deserialize_with = "lenient::string")]
    pub remote_interface: String,
    #[serde(deserialize_with = "lenient::string")]
    pub platform: String,
    #[serde(deserialize_with = "lenient::string")]
    pub address: String,
    /// What it was heard by: "cdp", "lldp", "mndp", …, several with a comma
    /// between them. Empty when the listing does not say.
    #[serde(deserialize_with = "lenient::string")]
    pub protocol: String,
    #[serde(deserialize_with = "lenient::string")]
    pub capabilities: String,
    /// The version of its software, as it tells it.
    #[serde(deserialize_with = "lenient::opt_string")]
    pub version: Option<String>,
    /// How long it had been running when it was last heard, where it tells.
    #[serde(deserialize_with = "lenient::opt_u64")]
    pub uptime_s: Option<u64>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Vlan {
    #[serde(deserialize_with = "lenient::opt_u64")]
    pub id: Option<u64>,
    #[serde(deserialize_with = "lenient::string")]
    pub name: String,
    #[serde(deserialize_with = "lenient::string")]
    pub status: String,
    /// Every interface the VLAN is on, as far as the listing says.
    #[serde(deserialize_with = "lenient::strings")]
    pub interfaces: Vec<String>,
    /// The bridge or interface whose tags these are, where a device keeps
    /// several sets of VLANs apart (RouterOS: VLAN 30 of one bridge has nothing
    /// to do with VLAN 30 of another). Absent means the listing did not say.
    #[serde(deserialize_with = "lenient::opt_string")]
    pub parent: Option<String>,
    /// Those of `interfaces` the VLAN is on with its tag, and those it is on
    /// without, where the listing tells them apart.
    #[serde(deserialize_with = "lenient::opt_strings")]
    pub tagged: Option<Vec<String>>,
    #[serde(deserialize_with = "lenient::opt_strings")]
    pub untagged: Option<Vec<String>>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct MacEntry {
    #[serde(deserialize_with = "lenient::opt_u64")]
    pub vlan: Option<u64>,
    #[serde(deserialize_with = "lenient::string")]
    pub mac: String,
    #[serde(deserialize_with = "lenient::string")]
    pub interface: String,
    /// "dynamic", "static", …
    #[serde(deserialize_with = "lenient::string")]
    pub kind: String,
    /// The bridge whose table holds the entry, where the listing says
    /// (RouterOS: `bridge=` of `/interface bridge host`). Two entries are
    /// only comparable within one bridge; absent means the listing did not
    /// say which.
    #[serde(deserialize_with = "lenient::opt_string")]
    pub bridge: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ArpEntry {
    #[serde(deserialize_with = "lenient::string")]
    pub ip: String,
    #[serde(deserialize_with = "lenient::string")]
    pub mac: String,
    #[serde(deserialize_with = "lenient::string")]
    pub interface: String,
    #[serde(deserialize_with = "lenient::string")]
    pub age: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Route {
    /// Destination in CIDR form.
    #[serde(deserialize_with = "lenient::string")]
    pub prefix: String,
    /// "connected", "static", "ospf", "bgp", … as the device labels it.
    #[serde(deserialize_with = "lenient::string")]
    pub protocol: String,
    #[serde(deserialize_with = "lenient::string")]
    pub next_hop: String,
    #[serde(deserialize_with = "lenient::string")]
    pub interface: String,
    #[serde(deserialize_with = "lenient::opt_u64")]
    pub distance: Option<u64>,
    #[serde(deserialize_with = "lenient::opt_u64")]
    pub metric: Option<u64>,
    #[serde(deserialize_with = "lenient::string")]
    pub vrf: String,
    /// Whether the device forwards by this route now, where the profile reads
    /// it (RouterOS's `A` flag). Absent means it was not read, never that the
    /// route is unused: where a profile does not fill it, every route listed
    /// counts.
    #[serde(deserialize_with = "lenient::opt_bool")]
    pub active: Option<bool>,
    /// What the device does with what it matches. Most send it on, and a
    /// listing that says nothing else means that.
    pub action: RouteAction,
    /// Somebody switched it off: it is configured and does nothing.
    pub disabled: bool,
}

impl Route {
    /// Whether traffic may follow this route now, or end at it: not one that is
    /// switched off, and not one that stands by while another is used.
    ///
    /// Whoever reasons about where traffic goes asks this first. A route the
    /// listing says nothing about counts.
    pub fn in_use(&self) -> bool {
        !self.disabled && self.active != Some(false)
    }
}

/// What a device does with what a route matches.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum RouteAction {
    /// Sends it to the next hop, or out of the interface.
    #[default]
    Forward,
    /// Throws it away and tells nobody (`blackhole`, a route to `Null0`).
    Blackhole,
    /// Throws it away and tells the sender that there is no way there.
    Unreachable,
    /// Throws it away and tells the sender that it is not allowed.
    Prohibit,
}

impl RouteAction {
    pub fn as_str(self) -> &'static str {
        match self {
            RouteAction::Forward => "forward",
            RouteAction::Blackhole => "blackhole",
            RouteAction::Unreachable => "unreachable",
            RouteAction::Prohibit => "prohibit",
        }
    }

    /// Nothing that matches the route gets any further.
    pub fn discards(self) -> bool {
        self != RouteAction::Forward
    }
}

/// What a DHCP server on the device knows of one client.
// No struct-level `#[serde(default)]`: nothing may be assumed of a row that
// does not say how things stand, so it is refused.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Lease {
    /// Empty where the client is kept no address in particular: a reservation
    /// that gives it any one of a `pool`.
    #[serde(default, deserialize_with = "lenient::string")]
    pub address: String,
    /// Empty where the client tells itself by something else (`client_id`).
    #[serde(default, deserialize_with = "lenient::string")]
    pub mac: String,
    #[serde(default, deserialize_with = "lenient::opt_string")]
    pub client_id: Option<String>,
    /// What the client calls itself. It may say anything.
    #[serde(default, deserialize_with = "lenient::opt_string")]
    pub name: Option<String>,
    /// What somebody wrote beside it on the device.
    #[serde(default, deserialize_with = "lenient::opt_string")]
    pub comment: Option<String>,
    pub state: LeaseState,
    /// Somebody wrote down that this client gets this address, whether it has
    /// it just now (`active`) or not (`reserved`).
    #[serde(default)]
    pub reserved: bool,
    /// Written down and switched off: the server acts as if it were not there.
    #[serde(default)]
    pub disabled: bool,
    /// The server is told to give this client nothing.
    #[serde(default)]
    pub blocked: bool,
    /// For how many seconds more the client has it, counted from the moment of
    /// the reading, where the listing says it so (RouterOS).
    #[serde(default, deserialize_with = "lenient::opt_u64")]
    pub expires_in_s: Option<u64>,
    /// Until when, as the listing prints it, where it prints a date: by the
    /// device's own clock, which no listing says the time zone of (IOS).
    #[serde(default, deserialize_with = "lenient::opt_string")]
    pub expires: Option<String>,
    /// The interface the client is behind.
    #[serde(default, deserialize_with = "lenient::string")]
    pub interface: String,
    /// The server on the device, where it can have several with a name.
    #[serde(default, deserialize_with = "lenient::opt_string")]
    pub server: Option<String>,
    /// The pool the address is taken from, where the listing says.
    #[serde(default, deserialize_with = "lenient::opt_string")]
    pub pool: Option<String>,
}

/// How things stand between a DHCP server and a client.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum LeaseState {
    /// The client has the address.
    Active,
    /// It was offered the address and has not taken it yet.
    Offered,
    /// The address is kept for it, and it does not have it now.
    #[default]
    Reserved,
    /// Its time is over.
    Expired,
    /// The server found the address in use by somebody it did not give it to.
    Busy,
}

/// A range, or several, that a device hands addresses out from: to the clients
/// of a DHCP server, or to whoever signs in from outside.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AddressPool {
    #[serde(deserialize_with = "lenient::string")]
    pub name: String,
    /// `10.0.0.100-10.0.0.200`, or a network in CIDR form.
    #[serde(deserialize_with = "lenient::strings")]
    pub ranges: Vec<String>,
    /// Where it goes on when this one is used up.
    #[serde(deserialize_with = "lenient::opt_string")]
    pub next_pool: Option<String>,
    /// The interfaces a DHCP server hands them out on. Empty where none that is
    /// switched on does.
    #[serde(deserialize_with = "lenient::strings")]
    pub interfaces: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Health {
    #[serde(deserialize_with = "lenient::opt_f64")]
    pub cpu_pct: Option<f64>,
    #[serde(deserialize_with = "lenient::opt_u64")]
    pub memory_used: Option<u64>,
    #[serde(deserialize_with = "lenient::opt_u64")]
    pub memory_total: Option<u64>,
    #[serde(deserialize_with = "lenient::opt_f64")]
    pub temperature_c: Option<f64>,
    #[serde(deserialize_with = "lenient::opt_u64")]
    pub uptime_s: Option<u64>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct InventoryItem {
    #[serde(deserialize_with = "lenient::string")]
    pub name: String,
    #[serde(deserialize_with = "lenient::string")]
    pub description: String,
    #[serde(deserialize_with = "lenient::string")]
    pub part_id: String,
    #[serde(deserialize_with = "lenient::string")]
    pub serial: String,
}

/// Which way the traffic of a QoS class flows, seen from the device.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum Direction {
    /// Arriving on the interface (an input policy; a simple queue's upload).
    // The default only exists so that `QosClass::default()` can list the
    // row's fields; a row read from a device must state its direction.
    #[default]
    In,
    /// Leaving through the interface (an output policy; a queue tree; a
    /// simple queue's download).
    Out,
}

impl Direction {
    pub fn as_str(self) -> &'static str {
        match self {
            Direction::In => "in",
            Direction::Out => "out",
        }
    }
}

/// One class of a QoS policy, in one direction, on one interface.
///
/// A policy is a tree: a class may hold a child policy, whose classes name
/// it as their `parent`. A parent's counters include its children's, so add
/// up the rows of one level, never the whole table.
///
/// Every number is optional, and absent means the platform does not print
/// it: an absent drop counter is not "no drops".
// No struct-level `#[serde(default)]`, unlike the other rows: `direction`
// has no sensible default, and a row without one must be refused, not filed
// under `in`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct QosClass {
    /// The interface the policy is attached to. Empty when the platform
    /// attaches it to something else (a RouterOS queue on an address).
    #[serde(default, deserialize_with = "lenient::string")]
    pub interface: String,
    #[serde(deserialize_with = "lenient::direction")]
    pub direction: Direction,
    /// The policy the class belongs to: an IOS policy-map; on RouterOS the
    /// queueing structure, `queue simple` or `queue tree`.
    #[serde(default, deserialize_with = "lenient::string")]
    pub policy: String,
    /// The class; on RouterOS the queue. `class-default` is a class like any other.
    #[serde(default, deserialize_with = "lenient::string")]
    pub class: String,
    /// The class, or queue, this one sits under.
    #[serde(default, deserialize_with = "lenient::opt_string")]
    pub parent: Option<String>,
    /// The configured rate: a shaper's, a policer's CIR, a priority rate, a
    /// bandwidth guarantee or a queue's max-limit.
    #[serde(default, deserialize_with = "lenient::opt_u64")]
    pub rate_bps: Option<u64>,
    /// Classified into this class.
    #[serde(default, deserialize_with = "lenient::opt_u64")]
    pub packets: Option<u64>,
    #[serde(default, deserialize_with = "lenient::opt_u64")]
    pub bytes: Option<u64>,
    /// Every drop, whatever the reason.
    #[serde(default, deserialize_with = "lenient::opt_u64")]
    pub dropped_packets: Option<u64>,
    #[serde(default, deserialize_with = "lenient::opt_u64")]
    pub dropped_bytes: Option<u64>,
    /// Dropped from the queue (tail drop, WRED): congestion.
    #[serde(default, deserialize_with = "lenient::opt_u64")]
    pub queue_dropped_packets: Option<u64>,
    /// Dropped by a policer: the policy doing what it was told to.
    #[serde(default, deserialize_with = "lenient::opt_u64")]
    pub police_dropped_packets: Option<u64>,
    /// Queue depth at the moment of the read.
    #[serde(default, deserialize_with = "lenient::opt_u64")]
    pub queued_packets: Option<u64>,
    /// Rates as the device averages them itself (IOS: over the load
    /// interval), kept apart from anything computed from the counters.
    #[serde(default, deserialize_with = "lenient::opt_u64")]
    pub offered_rate_bps: Option<u64>,
    #[serde(default, deserialize_with = "lenient::opt_u64")]
    pub drop_rate_bps: Option<u64>,
}

/// Which end of a point-to-point link a radio is, by the profile's table of
/// the platform's modes.
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum RadioRole {
    /// The end that owns the frequency: the access-point or bridge end.
    Master,
    /// The end that looks for the master: station, subscriber, client. It has
    /// no frequency of its own, only a list of places to look.
    Slave,
    /// A mode that is neither (a sniffer, an alignment mode, a WDS slave),
    /// never guessed into one of the two.
    // The default only exists so that `Radio::default()` can list the row's
    // fields; a row read from a device must state its role, and one that
    // does not is refused rather than called `other`.
    #[default]
    Other,
}

impl RadioRole {
    pub fn as_str(self) -> &'static str {
        match self {
            RadioRole::Master => "master",
            RadioRole::Slave => "slave",
            RadioRole::Other => "other",
        }
    }
}

/// One radio interface (`Kind::Radio`).
///
/// Every field but `interface`, `stack` and `role` is optional, and absent
/// means one thing: the read did not give it. A figure the platform does not print is absent, never
/// zero. Where a field answers a question, the profile maps the device's "no"
/// to a value too (`managed_by: none`, `virtual_of: none`, `auto_channel:
/// false`), so that an absent field is never read as "no".
// No struct-level `#[serde(default)]`, as for `QosClass`: a row that does not
// say which interface, which stack and which role it is must be refused, not
// filed under an empty name or a role nobody read.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Radio {
    #[serde(deserialize_with = "lenient::interface")]
    pub interface: String,
    /// The factory name the configuration export addresses the radio by.
    #[serde(default, deserialize_with = "lenient::opt_string")]
    pub default_name: Option<String>,
    /// Which of the platform's radio stacks produced the row (RouterOS:
    /// `wireless`, `wifi`, `w60g`).
    #[serde(deserialize_with = "lenient::stack")]
    pub stack: String,
    #[serde(deserialize_with = "lenient::radio_role")]
    pub role: RadioRole,
    /// The platform's own word for the mode.
    #[serde(default, deserialize_with = "lenient::opt_string")]
    pub mode: Option<String>,
    /// The master can serve one station only (its mode, or a cap of one read
    /// from the device). Absent when it cannot be told, or while the
    /// profile's rule for it is listed unverified; both are read as "many".
    #[serde(default, deserialize_with = "lenient::opt_bool")]
    pub single_peer: Option<bool>,
    /// The physical radio this virtual interface sits on, `none` for a
    /// physical one. Read, never changed.
    #[serde(default, deserialize_with = "lenient::opt_string")]
    pub virtual_of: Option<String>,
    #[serde(default, deserialize_with = "lenient::opt_bool")]
    pub enabled: Option<bool>,
    #[serde(default, deserialize_with = "lenient::opt_string")]
    pub mac: Option<String>,
    /// A slave's own statement of the master it is connected to.
    #[serde(default, deserialize_with = "lenient::opt_string")]
    pub bssid: Option<String>,
    #[serde(default, deserialize_with = "lenient::opt_string")]
    pub ssid: Option<String>,
    /// What the peer sees this radio as.
    #[serde(default, deserialize_with = "lenient::opt_string")]
    pub name: Option<String>,
    /// `802.11`, `nv2`, `nstreme`.
    #[serde(default, deserialize_with = "lenient::opt_string")]
    pub protocol: Option<String>,
    #[serde(default, deserialize_with = "lenient::opt_string")]
    pub band: Option<String>,
    /// The platform's live status word.
    #[serde(default, deserialize_with = "lenient::opt_string")]
    pub state: Option<String>,
    /// `state` is one of the profile's radar-wait words.
    #[serde(default, deserialize_with = "lenient::opt_bool")]
    pub radar_wait: Option<bool>,
    /// The control frequency in use now.
    #[serde(default, deserialize_with = "lenient::opt_u32")]
    pub frequency_mhz: Option<u32>,
    /// The width of the whole channel: a master's from its configured width,
    /// a slave's only where a recorded live read gives it.
    #[serde(default, deserialize_with = "lenient::opt_u32")]
    pub width_mhz: Option<u32>,
    /// The centre of the channel minus the control frequency.
    #[serde(default, deserialize_with = "lenient::opt_i32")]
    pub offset_mhz: Option<i32>,
    /// As written: a number, `auto`, a channel name. A revert restores it as
    /// written.
    #[serde(default, deserialize_with = "lenient::opt_string")]
    pub configured_frequency: Option<String>,
    #[serde(default, deserialize_with = "lenient::opt_string")]
    pub configured_width: Option<String>,
    /// A slave's list of places to look, as written (`default,5560`).
    #[serde(default, deserialize_with = "lenient::opt_string")]
    pub scan_list: Option<String>,
    /// The plain frequencies in `scan_list`, in MHz, comma separated, as the
    /// profile parsed them.
    #[serde(default, deserialize_with = "lenient::opt_string")]
    pub scan_numbers: Option<String>,
    /// The entries of `scan_list` that are not plain frequencies (`default`,
    /// a list name, a range): what they cover is not known.
    #[serde(default, deserialize_with = "lenient::opt_string")]
    pub scan_opaque: Option<String>,
    /// The list the device says it will walk, where it prints one.
    #[serde(default, deserialize_with = "lenient::opt_string")]
    pub scan_effective: Option<String>,
    #[serde(default, deserialize_with = "lenient::opt_string")]
    pub country: Option<String>,
    #[serde(default, deserialize_with = "lenient::opt_string")]
    pub regulatory_mode: Option<String>,
    #[serde(default, deserialize_with = "lenient::opt_string")]
    pub installation: Option<String>,
    /// Shown where the platform prints it; nothing is computed from it.
    #[serde(default, deserialize_with = "lenient::opt_i32")]
    pub tx_power_dbm: Option<i32>,
    /// On the working channel.
    #[serde(default, deserialize_with = "lenient::opt_i32")]
    pub noise_floor_dbm: Option<i32>,
    #[serde(default, deserialize_with = "lenient::opt_u32")]
    pub peers: Option<u32>,
    /// A master is choosing its own channel. False for a slave, whatever its
    /// width says: a slave has no channel of its own.
    #[serde(default, deserialize_with = "lenient::opt_bool")]
    pub auto_channel: Option<bool>,
    /// What else owns this radio's settings (`capsman`, `nv2-sync`), `none`
    /// when nothing does.
    #[serde(default, deserialize_with = "lenient::opt_string")]
    pub managed_by: Option<String>,
}

/// One peer registered on a radio interface (`Kind::RadioPeers`).
///
/// Every figure is optional: one the platform does not print is absent,
/// never zero.
// No struct-level `#[serde(default)]`: a row that does not say which radio
// and which peer it is can be paired with nothing, and is refused.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct RadioPeer {
    /// The radio interface the peer is registered on.
    #[serde(deserialize_with = "lenient::interface")]
    pub interface: String,
    #[serde(deserialize_with = "lenient::peer_mac")]
    pub peer_mac: String,
    #[serde(default, deserialize_with = "lenient::opt_string")]
    pub peer_name: Option<String>,
    /// What this end receives from the peer.
    #[serde(default, deserialize_with = "lenient::opt_i32")]
    pub signal_dbm: Option<i32>,
    /// Per chain, `-61,-63`.
    #[serde(default, deserialize_with = "lenient::opt_string")]
    pub signal_chains: Option<String>,
    /// What the peer says it receives from this end, where the platform
    /// passes it on.
    #[serde(default, deserialize_with = "lenient::opt_i32")]
    pub remote_signal_dbm: Option<i32>,
    #[serde(default, deserialize_with = "lenient::opt_i32")]
    pub noise_floor_dbm: Option<i32>,
    #[serde(default, deserialize_with = "lenient::opt_i32")]
    pub snr_db: Option<i32>,
    #[serde(default, deserialize_with = "lenient::opt_u64")]
    pub tx_rate_bps: Option<u64>,
    #[serde(default, deserialize_with = "lenient::opt_u64")]
    pub rx_rate_bps: Option<u64>,
    #[serde(default, deserialize_with = "lenient::opt_u32")]
    pub tx_mcs: Option<u32>,
    #[serde(default, deserialize_with = "lenient::opt_u32")]
    pub rx_mcs: Option<u32>,
    /// The platform's own link-quality figure; `quality_kind` says which.
    #[serde(default, deserialize_with = "lenient::opt_f32")]
    pub tx_quality_pct: Option<f32>,
    #[serde(default, deserialize_with = "lenient::opt_f32")]
    pub rx_quality_pct: Option<f32>,
    /// `ccq`, where 100 is good, or `per`, an error rate, where 0 is good.
    #[serde(default, deserialize_with = "lenient::opt_string")]
    pub quality_kind: Option<String>,
    #[serde(default, deserialize_with = "lenient::opt_u64")]
    pub tx_frames: Option<u64>,
    /// Retransmitted frames, as the profile derives them from the platform's
    /// counters; absent where the protocol gives those counters no such
    /// meaning.
    #[serde(default, deserialize_with = "lenient::opt_u64")]
    pub tx_retries: Option<u64>,
    /// Starts again when the link drops.
    #[serde(default, deserialize_with = "lenient::opt_u64")]
    pub uptime_s: Option<u64>,
    #[serde(default, deserialize_with = "lenient::opt_u32")]
    pub distance_m: Option<u32>,
}

/// Forgiving deserialisers for values that came out of text.
pub(crate) mod lenient {
    use serde::{Deserialize, Deserializer};
    use serde_json::Value;

    pub fn string<'de, D: Deserializer<'de>>(deserializer: D) -> Result<String, D::Error> {
        Ok(match Value::deserialize(deserializer)? {
            Value::String(text) => text.trim().to_string(),
            Value::Null => String::new(),
            Value::Array(items) => items
                .iter()
                .map(plain)
                .filter(|item| !item.is_empty())
                .collect::<Vec<_>>()
                .join(", "),
            other => plain(&other),
        })
    }

    /// Text, or `None` when there is none.
    pub fn opt_string<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Option<String>, D::Error> {
        Ok(Some(string(deserializer)?).filter(|text| !text.is_empty()))
    }

    /// `in` or `out`, also in the words devices use for them. Anything else
    /// is an error: a counter filed under the wrong direction is worse than
    /// a row that is refused.
    pub fn direction<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<super::Direction, D::Error> {
        use serde::de::Error;
        let text = string(deserializer)?.to_ascii_lowercase();
        match text.as_str() {
            "in" | "input" | "ingress" => Ok(super::Direction::In),
            "out" | "output" | "egress" => Ok(super::Direction::Out),
            other => Err(D::Error::custom(format!(
                "direction must be `in` or `out`, not `{other}`"
            ))),
        }
    }

    /// Text a row cannot do without: absent or blank, the row is refused.
    fn required<'de, D: Deserializer<'de>>(
        deserializer: D,
        field: &str,
        why: &str,
    ) -> Result<String, D::Error> {
        use serde::de::Error;
        let text = string(deserializer)?;
        if text.is_empty() {
            return Err(D::Error::custom(format!("`{field}` is empty: {why}")));
        }
        Ok(text)
    }

    pub fn interface<'de, D: Deserializer<'de>>(deserializer: D) -> Result<String, D::Error> {
        required(deserializer, "interface", "the row must name its interface")
    }

    pub fn stack<'de, D: Deserializer<'de>>(deserializer: D) -> Result<String, D::Error> {
        required(
            deserializer,
            "stack",
            "the row must say which radio stack it was read from",
        )
    }

    pub fn peer_mac<'de, D: Deserializer<'de>>(deserializer: D) -> Result<String, D::Error> {
        required(
            deserializer,
            "peer_mac",
            "a peer is known by its MAC address",
        )
    }

    /// `master`, `slave` or `other`. The platform's own words for its modes
    /// are the profile's to translate; anything else here is an error, so a
    /// row whose role was not read is refused, not filed under `other`.
    pub fn radio_role<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<super::RadioRole, D::Error> {
        use serde::de::Error;
        let text = string(deserializer)?.to_ascii_lowercase();
        match text.as_str() {
            "master" => Ok(super::RadioRole::Master),
            "slave" => Ok(super::RadioRole::Slave),
            "other" => Ok(super::RadioRole::Other),
            "" => Err(D::Error::custom(
                "`role` is empty: it must be `master`, `slave` or `other`",
            )),
            other => Err(D::Error::custom(format!(
                "`role` must be `master`, `slave` or `other`, not `{other}`"
            ))),
        }
    }

    /// A list, or `None` when nothing was said (absent, null, blank). Unlike
    /// [`strings`], a list nobody read stays apart from an empty one.
    pub fn opt_strings<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Option<Vec<String>>, D::Error> {
        Ok(match Value::deserialize(deserializer)? {
            Value::Null => None,
            Value::Array(items) => Some(
                items
                    .iter()
                    .map(plain)
                    .filter(|item| !item.is_empty())
                    .collect(),
            ),
            other => {
                let text = plain(&other);
                if text.is_empty() {
                    None
                } else {
                    Some(vec![text])
                }
            }
        })
    }

    /// As [`opt_u64`]; a number beyond 32 bits is absent, not the largest
    /// one that fits.
    pub fn opt_u32<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<u32>, D::Error> {
        Ok(opt_u64(deserializer)?.and_then(|number| u32::try_from(number).ok()))
    }

    /// As [`opt_u64`], for figures that go below zero (dBm, an offset).
    pub fn opt_i32<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<i32>, D::Error> {
        let number = match Value::deserialize(deserializer)? {
            Value::Number(number) => number.as_i64().or_else(|| number.as_f64().and_then(whole)),
            Value::String(text) => {
                let digits: String = text
                    .trim()
                    .chars()
                    .filter(|c| *c != ',' && *c != '_')
                    .collect();
                digits
                    .parse::<i64>()
                    .ok()
                    .or_else(|| digits.parse::<f64>().ok().and_then(whole))
            }
            _ => None,
        };
        Ok(number.and_then(|number| i32::try_from(number).ok()))
    }

    /// A float as a whole number, cut toward zero as [`count`] cuts one, where
    /// it is within what 64 bits hold.
    fn whole(number: f64) -> Option<i64> {
        const BEYOND: f64 = 9_223_372_036_854_775_808.0; // 2^63
        (-BEYOND..BEYOND).contains(&number).then_some(number as i64)
    }

    /// As [`opt_f64`]; a value no `f32` holds (beyond its range, or not a
    /// number) is absent.
    pub fn opt_f32<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<f32>, D::Error> {
        Ok(opt_f64(deserializer)?
            .filter(|number| number.is_finite() && number.abs() <= f64::from(f32::MAX))
            .map(|number| number as f32))
    }

    pub fn strings<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<String>, D::Error> {
        Ok(match Value::deserialize(deserializer)? {
            Value::Array(items) => items
                .iter()
                .map(plain)
                .filter(|item| !item.is_empty())
                .collect(),
            Value::Null => Vec::new(),
            other => {
                let text = plain(&other);
                if text.is_empty() {
                    Vec::new()
                } else {
                    vec![text]
                }
            }
        })
    }

    pub fn opt_u64<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<u64>, D::Error> {
        Ok(match Value::deserialize(deserializer)? {
            Value::Number(number) => number.as_u64().or_else(|| number.as_f64().and_then(count)),
            Value::String(text) => {
                let digits: String = text
                    .trim()
                    .chars()
                    .filter(|c| *c != ',' && *c != '_')
                    .collect();
                digits
                    .parse::<u64>()
                    .ok()
                    .or_else(|| digits.parse::<f64>().ok().and_then(count))
            }
            _ => None,
        })
    }

    /// A float as a count, where it is one: not negative, and not beyond
    /// what 64 bits hold. A plain cast would turn anything larger into
    /// `u64::MAX`, which is a number nobody printed.
    fn count(number: f64) -> Option<u64> {
        const BEYOND: f64 = 18_446_744_073_709_551_616.0; // 2^64
        (0.0..BEYOND).contains(&number).then_some(number as u64)
    }

    pub fn opt_f64<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<f64>, D::Error> {
        Ok(match Value::deserialize(deserializer)? {
            Value::Number(number) => number.as_f64(),
            Value::String(text) => text.trim().trim_end_matches('%').trim().parse::<f64>().ok(),
            _ => None,
        })
    }

    pub fn opt_bool<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<bool>, D::Error> {
        Ok(match Value::deserialize(deserializer)? {
            Value::Bool(flag) => Some(flag),
            Value::Number(number) => number.as_i64().map(|n| n != 0),
            Value::String(text) => match text.trim().to_ascii_lowercase().as_str() {
                "true" | "yes" | "up" | "on" | "enabled" | "1" | "connected" | "running" => {
                    Some(true)
                }
                "false" | "no" | "down" | "off" | "disabled" | "0" | "notconnect" => Some(false),
                _ => None,
            },
            _ => None,
        })
    }

    fn plain(value: &Value) -> String {
        match value {
            Value::String(text) => text.trim().to_string(),
            Value::Null => String::new(),
            other => other.to_string(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn interface_accepts_values_as_text() {
        let interface: Interface = serde_json::from_value(json!({
            "name": " GigabitEthernet0/1 ",
            "admin_up": "up",
            "oper_up": false,
            "speed_bps": "1,000,000,000",
            "mtu": 1500,
            "ipv4": "10.0.0.1/24",
            "ipv6": [],
            "vlan": "30",
            "counters": {"in_errors": "12", "crc": null, "in_octets": 1.0e9}
        }))
        .unwrap();
        assert_eq!(interface.name, "GigabitEthernet0/1");
        assert_eq!(
            (interface.admin_up, interface.oper_up),
            (Some(true), Some(false))
        );
        assert_eq!(interface.speed_bps, Some(1_000_000_000));
        assert_eq!(interface.ipv4, vec!["10.0.0.1/24"]);
        assert_eq!(interface.vlan, Some(30));
        assert_eq!(interface.counters.in_errors, Some(12));
        assert_eq!(interface.counters.crc, None);
        assert_eq!(interface.counters.in_octets, Some(1_000_000_000));
    }

    #[test]
    fn kinds_describe_their_rows() {
        assert!(Kind::Facts.is_single_row() && Kind::Health.is_single_row());
        assert!(!Kind::Interfaces.is_single_row());
        let interface = Kind::Interfaces.empty_row();
        assert!(interface.contains_key("name") && interface.contains_key("speed_bps"));
        assert!(interface["counters"].get("in_octets").is_some());
        let facts = Kind::Facts.empty_row();
        assert_eq!(facts["extra"], json!({}), "extra takes any key");
        for kind in Kind::ALL {
            let row = kind.empty_row();
            assert!(!row.is_empty(), "{kind}");
            for field in kind.interface_fields() {
                assert!(row.contains_key(*field), "{kind}.{field}");
            }
        }
    }

    #[test]
    fn a_qos_number_the_device_did_not_print_is_absent_not_zero() {
        let class: QosClass = serde_json::from_value(json!({
            "interface": "GigabitEthernet0/1",
            "direction": "out",
            "policy": "WAN-EDGE",
            "class": "VOICE",
            "parent": "class-default",
            "packets": "1,250",
            "dropped_packets": 0,
            "queued_packets": "",
        }))
        .unwrap();
        assert_eq!(class.direction, Direction::Out);
        assert_eq!(class.parent.as_deref(), Some("class-default"));
        assert_eq!(class.packets, Some(1250));
        assert_eq!(class.dropped_packets, Some(0), "a printed zero is a zero");
        assert_eq!(class.queued_packets, None, "an empty value is not a zero");
        assert_eq!(class.bytes, None);
        assert_eq!(class.queue_dropped_packets, None);
        assert_eq!(class.police_dropped_packets, None);
        assert_eq!(class.rate_bps, None);

        // Written out, the absent numbers are null and the direction is a word.
        let written = serde_json::to_value(&class).unwrap();
        assert_eq!(written["direction"], "out");
        assert_eq!(written["bytes"], json!(null));
        assert_eq!(written["dropped_packets"], 0);

        // A top-level class has no parent, however the profile spells "none".
        let top: QosClass =
            serde_json::from_value(json!({"direction": "input", "class": "c", "parent": " "}))
                .unwrap();
        assert_eq!((top.direction, top.parent), (Direction::In, None));
    }

    #[test]
    fn a_qos_row_without_a_direction_is_refused() {
        let missing = serde_json::from_value::<QosClass>(json!({"class": "VOICE"})).unwrap_err();
        assert!(missing.to_string().contains("direction"), "{missing}");
        let unknown =
            serde_json::from_value::<QosClass>(json!({"class": "VOICE", "direction": "both"}))
                .unwrap_err();
        assert!(unknown.to_string().contains("`both`"), "{unknown}");
    }

    #[test]
    fn a_number_beyond_64_bits_is_absent_not_the_largest_number_there_is() {
        let read = |packets: serde_json::Value| {
            serde_json::from_value::<QosClass>(json!({"direction": "out", "packets": packets}))
                .unwrap()
                .packets
        };
        assert_eq!(read(json!("18446744073709551615")), Some(u64::MAX));
        // One more than fits, as text and as the float an expression makes of it.
        assert_eq!(read(json!("18446744073709551616")), None);
        assert_eq!(read(json!(1.8446744073709552e19)), None);
        assert_eq!(read(json!("99999999999999999999999")), None);
        assert_eq!(read(json!(-1)), None);
        // What a float can hold exactly is still read.
        assert_eq!(read(json!(4294967296.0)), Some(4_294_967_296));
    }

    #[test]
    fn a_radio_row_that_does_not_say_which_radio_and_role_it_is_is_refused() {
        let radio = |row: serde_json::Value| serde_json::from_value::<Radio>(row);
        let read =
            radio(json!({"interface": " wlan1 ", "stack": "wireless", "role": "Master"})).unwrap();
        assert_eq!(
            (read.interface.as_str(), read.stack.as_str(), read.role),
            ("wlan1", "wireless", RadioRole::Master)
        );
        assert_eq!(
            radio(json!({"interface": "wlan1", "stack": "wireless", "role": "other"}))
                .unwrap()
                .role,
            RadioRole::Other,
            "`other` is a role a profile may state"
        );

        // A role nobody read is not `other`, and the platform's own word for
        // a mode is the profile's to translate.
        for (row, says) in [
            (json!({"interface": "wlan1", "stack": "wireless"}), "role"),
            (
                json!({"interface": "wlan1", "stack": "wireless", "role": " "}),
                "`role` is empty",
            ),
            (
                json!({"interface": "wlan1", "stack": "wireless", "role": "ap-bridge"}),
                "not `ap-bridge`",
            ),
            (json!({"stack": "wireless", "role": "slave"}), "interface"),
            (
                json!({"interface": "", "stack": "wireless", "role": "slave"}),
                "`interface` is empty",
            ),
            (json!({"interface": "wlan1", "role": "slave"}), "stack"),
            (
                json!({"interface": "wlan1", "stack": " ", "role": "slave"}),
                "`stack` is empty",
            ),
        ] {
            let refused = radio(row.clone()).unwrap_err().to_string();
            assert!(refused.contains(says), "{row}: {refused}");
        }

        // A peer is known by its MAC, and by the radio it is registered on.
        let peer = |row: serde_json::Value| serde_json::from_value::<RadioPeer>(row);
        assert_eq!(
            peer(json!({"interface": "wlan1", "peer_mac": "4C:5E:0C:11:22:33"}))
                .unwrap()
                .peer_mac,
            "4C:5E:0C:11:22:33"
        );
        for row in [
            json!({"interface": "wlan1"}),
            json!({"interface": "wlan1", "peer_mac": "  "}),
            json!({"peer_mac": "4C:5E:0C:11:22:33"}),
            json!({"interface": " ", "peer_mac": "4C:5E:0C:11:22:33"}),
        ] {
            assert!(peer(row.clone()).is_err(), "{row}");
        }
    }

    #[test]
    fn a_radio_figure_the_device_did_not_print_is_absent_not_zero() {
        let peer: RadioPeer = serde_json::from_value(json!({
            "interface": "wlan1",
            "peer_mac": "4C:5E:0C:11:22:33",
            "signal_dbm": "-61",
            "remote_signal_dbm": -63.0,
            "snr_db": "n/a",
            "noise_floor_dbm": "",
            "tx_rate_bps": "130,000,000",
            "tx_quality_pct": "95%",
            "rx_quality_pct": "NaN",
            "tx_mcs": 7,
            "rx_mcs": "4294967296",
            "tx_retries": 0,
            "distance_m": 1.0e12,
        }))
        .unwrap();
        assert_eq!(peer.signal_dbm, Some(-61), "a figure below zero is read");
        assert_eq!(peer.remote_signal_dbm, Some(-63));
        assert_eq!(peer.snr_db, None, "text that is no number is no figure");
        assert_eq!(peer.noise_floor_dbm, None, "an empty value is not a zero");
        assert_eq!(peer.tx_rate_bps, Some(130_000_000));
        assert_eq!(peer.tx_quality_pct, Some(95.0));
        assert_eq!(peer.rx_quality_pct, None, "not a number is not a figure");
        assert_eq!(peer.tx_mcs, Some(7));
        assert_eq!(
            (peer.rx_mcs, peer.distance_m),
            (None, None),
            "a number beyond what the field holds is absent, not the largest that fits"
        );
        assert_eq!(peer.tx_retries, Some(0), "a printed zero is a zero");
        assert_eq!(
            (peer.tx_frames, peer.uptime_s, peer.quality_kind.as_deref()),
            (None, None, None)
        );

        let radio: Radio = serde_json::from_value(json!({
            "interface": "wlan1", "stack": "wireless", "role": "master",
            "frequency_mhz": "5180", "offset_mhz": "-10", "tx_power_dbm": "2147483648",
            "managed_by": "none", "auto_channel": "false",
        }))
        .unwrap();
        assert_eq!(radio.frequency_mhz, Some(5180));
        assert_eq!(radio.offset_mhz, Some(-10));
        assert_eq!(radio.tx_power_dbm, None);
        // "No" is an answer, and stays apart from no answer.
        assert_eq!(radio.managed_by.as_deref(), Some("none"));
        assert_eq!(radio.auto_channel, Some(false));
        assert_eq!((radio.virtual_of, radio.country), (None, None));

        // Written out, an absent figure is null, so a stored row says it.
        let written = serde_json::to_value(&peer).unwrap();
        assert_eq!(written["snr_db"], json!(null));
        assert_eq!(written["tx_retries"], 0);
        assert_eq!(serde_json::to_value(RadioRole::Slave).unwrap(), "slave");
    }

    #[test]
    fn what_the_reach_walk_needs_is_absent_until_a_profile_reads_it() {
        // Rows stored before these fields existed read as "not read".
        let interface: Interface = serde_json::from_value(json!({"name": "vlan10"})).unwrap();
        assert_eq!((&interface.parent, &interface.members), (&None, &None));
        let entry: MacEntry =
            serde_json::from_value(json!({"mac": "aa:bb:cc:00:00:01", "interface": "ether2"}))
                .unwrap();
        assert_eq!(entry.bridge, None);
        let route: Route = serde_json::from_value(json!({"prefix": "0.0.0.0/0"})).unwrap();
        assert_eq!(
            route.active, None,
            "not read is neither active nor inactive"
        );

        // What a profile maps is read leniently, like the rest of the row.
        let vlan: Interface = serde_json::from_value(
            json!({"name": "vlan10", "parent": " ether1 ", "members": "ether2"}),
        )
        .unwrap();
        assert_eq!(vlan.parent.as_deref(), Some("ether1"));
        assert_eq!(vlan.members, Some(vec!["ether2".to_string()]));
        let bond: Interface = serde_json::from_value(
            json!({"name": "bond1", "members": ["ether1", "", "ether2"], "parent": ""}),
        )
        .unwrap();
        assert_eq!(
            bond.members,
            Some(vec!["ether1".to_string(), "ether2".to_string()])
        );
        assert_eq!(bond.parent, None, "an empty value is not a parent");
        let none: Interface =
            serde_json::from_value(json!({"name": "bond2", "members": []})).unwrap();
        assert_eq!(
            none.members,
            Some(vec![]),
            "said to have none is not unread"
        );
        let bridged: MacEntry = serde_json::from_value(json!({"bridge": "bridge1"})).unwrap();
        assert_eq!(bridged.bridge.as_deref(), Some("bridge1"));
        for (flag, active) in [("true", Some(true)), ("no", Some(false)), ("", None)] {
            let route: Route = serde_json::from_value(json!({"active": flag})).unwrap();
            assert_eq!(route.active, active, "{flag:?}");
        }

        // Written out, "not read" is null, and it reads back as "not read",
        // never as a bond with no members.
        let stored = serde_json::to_value(&interface).unwrap();
        assert_eq!(
            (&stored["parent"], &stored["members"]),
            (&json!(null), &json!(null))
        );
        let again: Interface = serde_json::from_value(stored).unwrap();
        assert_eq!((again.parent, again.members), (None, None));
        // So a row stored before the upgrade and the same row stored after it
        // are the same row to everything that reads them typed.
        let before: Route =
            serde_json::from_value(json!({"prefix": "0.0.0.0/0", "next_hop": "10.0.0.1"})).unwrap();
        let after: Route = serde_json::from_value(serde_json::to_value(&before).unwrap()).unwrap();
        assert_eq!(serde_json::to_value(&after).unwrap()["active"], json!(null));
        assert_eq!(before, after);
        // Being in an empty row is what lets a profile's `map` fill them.
        for (kind, field) in [
            (Kind::Interfaces, "parent"),
            (Kind::Interfaces, "members"),
            (Kind::MacTable, "bridge"),
            (Kind::Routes, "active"),
            (Kind::RadioPeers, "tx_retries"),
        ] {
            assert!(kind.empty_row().contains_key(field), "{kind}.{field}");
        }
    }

    #[test]
    fn unknown_text_becomes_none_not_an_error() {
        let health: Health = serde_json::from_value(
            json!({"cpu_pct": "17%", "temperature_c": "n/a", "uptime_s": ""}),
        )
        .unwrap();
        assert_eq!(health.cpu_pct, Some(17.0));
        assert_eq!(health.temperature_c, None);
        assert_eq!(health.uptime_s, None);
        let facts: Facts = serde_json::from_value(
            json!({"model": ["WS-C3750X-48P", "WS-C3750X-24"], "serial": null}),
        )
        .unwrap();
        assert_eq!(facts.model, "WS-C3750X-48P, WS-C3750X-24");
        assert_eq!(facts.serial, "");
    }
}
