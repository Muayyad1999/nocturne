//! The types the screens and the assistant are written against.
//!
//! The one distinction this feature exists for runs through every type here:
//!
//! * A **record** is what a person wrote down: a [`Prefix`], an
//!   [`AddressRecord`], a [`VlanRecord`]. It is only ever changed by somebody
//!   asking for it to be changed.
//! * An **observation** is what the network said: an [`Observation`], built
//!   from collected interface addresses and ARP tables. It always names the
//!   device, the interface and the moment it was collected, and nothing in
//!   this crate ever turns one into a record on its own.
//!
//! [`Address`] is the two put side by side for display — `documented` and
//! `observed` say which halves are present, and `observations` is the
//! evidence, so no screen has to guess whether a row is a plan or a fact.

use serde::{Deserialize, Serialize};

// ----------------------------------------------------------------- settings

/// Settings section `ipam`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// An ARP sighting older than this stops counting as occupancy and is
    /// forgotten at the next sync: the address becomes "not seen" again.
    pub arp_stale_days: u32,
    /// Re-read collected data when `collect.updated` arrives (debounced).
    pub sync_on_collect: bool,
    /// How long after the last collection the automatic sync waits for the
    /// dust to settle.
    pub sync_delay_ms: u32,
    /// The largest block `ipam.prefix.get` enumerates address by address (the
    /// classic grid). A larger prefix lists only the addresses it knows of.
    pub grid_max_addresses: u32,
    /// Recognise the well-known HSRP/VRRP virtual MAC ranges, so a shared
    /// virtual address is not reported as a duplicate.
    pub recognise_virtual_macs: bool,
    /// An address that goes to another MAC **and back** within this window has
    /// two holders. One that only moves on, or comes back after longer, is a
    /// lease doing what leases do.
    pub mac_change_window_minutes: u32,
    /// How long it is kept who had an address, and when its router was read.
    pub keep_holders_days: u32,
    /// The same for a private MAC that was around for less than a day. Phones
    /// make up a new one as they please: it names nobody, and a guest network
    /// has thousands of them a day.
    pub keep_private_days: u32,
    /// Raise an alert when an address has two holders, unless Insights has
    /// said it already.
    pub alert_on_duplicates: bool,
    /// Raise one alert when so many percent of a block's DHCP range are in use
    /// or kept for somebody, and clear it when they are not any more. 0: never.
    /// A block can have a limit of its own.
    pub dhcp_full_pct: u32,
    /// How long an address with two holders waits for Insights to say it first. Insights
    /// looks five seconds after a collection, unless it was told otherwise.
    pub alert_delay_ms: u32,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            arp_stale_days: 30,
            sync_on_collect: true,
            sync_delay_ms: 1_500,
            grid_max_addresses: 4096,
            recognise_virtual_macs: true,
            mac_change_window_minutes: 60,
            keep_holders_days: 400,
            keep_private_days: 2,
            alert_on_duplicates: true,
            dhcp_full_pct: 90,
            alert_delay_ms: 20_000,
        }
    }
}

// -------------------------------------------------------------------- enums

/// What a prefix is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Role {
    Lan,
    Wan,
    Loopback,
    Management,
    P2p,
    Dmz,
    Guest,
    Voice,
    Other,
}

/// Where a *record* came from. `discovered` means nobody has confirmed it: it
/// exists because an address was seen inside it, which is not the same as
/// somebody having planned it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    #[default]
    Manual,
    Discovered,
}

/// What filled in an [`Address`] row.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AddressSource {
    /// A record a person wrote.
    Manual,
    /// Configured on a device's interface.
    Interface,
    /// Answered an ARP request.
    Arp,
    /// Reserved by the contract for a name-service feeder; nothing in
    /// Nocturne produces one yet.
    Dns,
}

/// The state of one address.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Status {
    /// In use: documented as in use, or seen on the network.
    #[default]
    Active,
    /// Held back on purpose.
    Reserved,
    /// Inside the prefix's DHCP range.
    Dhcp,
    /// Nobody wrote it down and nothing answers on it, and it is spoken for
    /// all the same: a stored configuration gives it to a redundancy group, a
    /// DHCP pool's gateway, an interface that is shut down or a NAT pool, or
    /// the plan names it as the gateway. [`Address::taken`] says which.
    Taken,
    /// **Not documented, not seen and not taken.** It is not a promise that
    /// the address is available — only that Nocturne has no record of it,
    /// nothing has ever answered on it and no stored configuration speaks for
    /// it. What was collected, and when, is in the reconciliation report's
    /// coverage.
    Free,
    /// Two devices, or a record and the network, disagree about it.
    Conflict,
}

/// Which table an observation came out of.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ObservationKind {
    /// An address configured on an interface of the device.
    Interface,
    /// An address that answered on the device's network.
    Arp,
}

impl ObservationKind {
    pub fn as_str(self) -> &'static str {
        match self {
            ObservationKind::Interface => "interface",
            ObservationKind::Arp => "arp",
        }
    }

    pub fn parse(text: &str) -> Option<ObservationKind> {
        match text {
            "interface" => Some(ObservationKind::Interface),
            "arp" => Some(ObservationKind::Arp),
            _ => None,
        }
    }
}

// ------------------------------------------------------------------ records

/// A DHCP range inside a prefix.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DhcpRange {
    pub start: String,
    pub end: String,
}

/// A block of addresses somebody is keeping track of.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Prefix {
    pub id: String,
    /// Canonical `network/length`, IPv4 or IPv6.
    pub cidr: String,
    pub name: String,
    pub description: String,
    /// The site this block belongs to. A lab's blocks live in their own
    /// namespace, `lab:<lab id>`, and never mix with production utilisation.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub site: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub vlan_id: Option<u16>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub role: Option<Role>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub gateway: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dhcp: Option<DhcpRange>,
    /// The name servers of the block.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub dns: Vec<String>,
    /// Who hands out its addresses, in the words of whoever wrote it.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub served_by: String,
    /// The limit at which this block's range counts as full, in percent: in
    /// place of the one of the settings. 0: no alert for this block.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dhcp_alert_pct: Option<u8>,
    pub tags: Vec<String>,
    pub source: Source,
    /// For a `discovered` prefix: the interfaces it was inferred from. This is
    /// evidence, not a record — a person editing the prefix makes it `manual`
    /// and this stays as the note of where it came from.
    pub discovered_from: Vec<Sighting>,
    pub created_at: i64,
    pub updated_at: i64,
}

/// A device and interface that showed something, with the time it was read.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Sighting {
    pub device_id: String,
    pub device: String,
    pub interface: String,
    /// The address, as configured (`10.1.10.1/24`).
    pub cidr: String,
    pub collected_at: i64,
}

/// An address a person wrote down. Nothing collected ever writes one of
/// these: that is what keeps a plan a plan.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AddressRecord {
    /// Canonical address text.
    pub ip: String,
    /// Production (`""`) or a lab (`lab:<lab id>`).
    pub scope: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub prefix_id: Option<String>,
    /// `active`, `reserved` or `dhcp` — a record cannot be `free` (there
    /// would be nothing to record), and cannot be `conflict` or `taken` (those
    /// are findings, not something anybody documents).
    pub status: Status,
    pub hostname: String,
    pub description: String,
    /// Whom the person says the address belongs to.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub device_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub interface: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mac: Option<String>,
    pub tags: Vec<String>,
    pub created_at: i64,
    pub updated_at: i64,
}

/// A VLAN a person wrote down.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct VlanRecord {
    pub id: String,
    pub vid: u16,
    pub name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub site: Option<String>,
    pub description: String,
    pub prefix_ids: Vec<String>,
    pub source: Source,
    pub created_at: i64,
    pub updated_at: i64,
}

// ------------------------------------------------------------- observations

/// One sighting of one address: which device, which interface, when it was
/// collected. Never merged with a record, never promoted to one.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Observation {
    pub ip: String,
    pub kind: ObservationKind,
    pub device_id: String,
    /// The device's name at the time of the sync, for display.
    pub device: String,
    pub interface: String,
    /// The mask the interface carried; `None` for an ARP sighting, which says
    /// nothing about the size of the subnet.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub prefix_len: Option<u8>,
    /// The address exactly as configured, `10.1.10.1/24`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cidr: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mac: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub vendor: Option<String>,
    /// The site of the device that saw it (`lab:<id>` for a lab device).
    pub scope: String,
    /// The first and the last reading that showed **this MAC** here. Who had
    /// the address before is in [`crate::holders`].
    pub first_seen: i64,
    pub last_seen: i64,
    /// ARP: when the holder was last heard from, where the table prints an
    /// age. A table keeps an entry for hours after its host has gone, so this
    /// and not `last_seen` is what tells a host from a memory of one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub answered_at: Option<i64>,
    /// ARP: the table says the entry never ages. It is the router's own
    /// address or one typed in by hand, and nobody's answer.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub fixed: bool,
    /// ARP: what the table remembers of an interface that has been shut down
    /// since it last answered. Tables keep that for hours.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub left_over: bool,
    /// Interface: switched on by its configuration, and working. `None` where
    /// the device did not say.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub admin_up: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub oper_up: Option<bool>,
    /// When the data behind this sighting was read from the device.
    pub collected_at: i64,
    /// `cli`, `lab`, `snmp`: how the collection was made.
    pub collector: String,
    /// The sighting is still in the device's latest table.
    pub current: bool,
}

impl Observation {
    /// Let all of it have happened later by so much, as far apart as it was.
    pub fn move_by(&mut self, ms: i64) {
        self.first_seen += ms;
        self.last_seen += ms;
        self.collected_at += ms;
        self.answered_at = self.answered_at.map(|at| at + ms);
    }
}

/// Where a MAC is plugged in, from the MAC tables of the switches.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Port {
    pub device_id: String,
    pub device: String,
    pub interface: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vlan: Option<u64>,
    /// `access`: the port it is on. Anything else is a port it is *behind*,
    /// the nearest one the tables know.
    pub kind: String,
    #[serde(default)]
    pub seen_at: i64,
}

/// Where a holder's name comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NameFrom {
    /// The device of the inventory whose own interface carries the MAC.
    Inventory,
    /// An address record somebody wrote that names the MAC.
    Record,
}

/// One holder of one address: a MAC, what is known about it, and from when
/// until when it was there. The same MAC in the tables of three routers is
/// one holder.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Holder {
    /// `None` when only the device that has the address configured is known.
    pub mac: Option<String>,
    pub vendor: Option<String>,
    /// A locally administered MAC, as phones and virtual machines make up:
    /// it has no maker to name.
    pub private_mac: bool,
    /// The redundancy protocol a shared, virtual MAC belongs to, or `cluster`
    /// for the MAC of a group of machines.
    pub shared_by: Option<String>,
    pub name: Option<String>,
    pub name_from: Option<NameFrom>,
    /// The device of the inventory this is. `None` as well once that device
    /// has been deleted, though its name is still known.
    pub device_id: Option<String>,
    /// `interface` when a device has the address configured, `arp` when it
    /// only answered.
    pub kind: ObservationKind,
    pub first_seen: i64,
    pub last_seen: i64,
    /// The first reading that no longer showed it. `None` while it is there,
    /// and `None` when nobody has looked since.
    pub until: Option<i64>,
    /// In the newest table of somebody who saw it.
    pub current: bool,
    pub seen_by: Vec<SeenBy>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub port: Option<Port>,
    /// Why there is no `port`, where it was looked for.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub port_unknown: Option<String>,
}

/// The device and interface that saw a holder, and when.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct SeenBy {
    pub device_id: String,
    pub device: String,
    pub interface: String,
    pub kind: ObservationKind,
    pub first_seen: i64,
    pub last_seen: i64,
    pub until: Option<i64>,
    pub current: bool,
}

/// Why an address is taken although nothing answers on it. In the order in
/// which somebody has to hear them, where there is more than one: who would
/// answer for it, what the network does with it, what hands it out, and last
/// what is only planned.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TakenBy {
    /// The shared address of a redundancy group.
    Hsrp,
    Vrrp,
    Glbp,
    /// One address on several routers on purpose.
    Anycast,
    /// On an interface, by the word of a configuration alone: the interface
    /// table that was read does not say so.
    Configured,
    /// On an interface that is shut down.
    ShutInterface,
    /// The far side of a fixed translation.
    StaticNat,
    /// Inside a pool a router translates to.
    NatPool,
    /// What a DHCP pool hands out as the gateway.
    DhcpGateway,
    /// Kept for one client by a DHCP server.
    DhcpReserved,
    /// The gateway the plan names for the block.
    PlannedGateway,
}

/// An address, or a run of them, that is spoken for without answering.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Taken {
    pub why: TakenBy,
    /// The two are the same for a single address.
    pub first: String,
    pub last: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub interface: Option<String>,
    /// The number of a redundancy group.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<String>,
    /// The name of a DHCP or NAT pool.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pool: Option<String>,
    /// When the configuration that says so was read from the device. `None`
    /// for what the plan says.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub read_at: Option<i64>,
    /// One sentence: "the HSRP address of group 30 on DS1 (Vlan30)".
    #[serde(default)]
    pub says: String,
}

/// Where the length of a lease is known from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LeaseFrom {
    /// The configuration says it.
    Stated,
    /// It says nothing, and then it is what such a server does by itself.
    Usual,
    /// It never ends: an address once given away does not come back.
    Endless,
    /// It is not known.
    NotRead,
}

/// For how long an address is given away.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Lease {
    pub seconds: Option<u64>,
    pub from: LeaseFrom,
}

impl Lease {
    pub const ENDLESS: Lease = Lease {
        seconds: None,
        from: LeaseFrom::Endless,
    };
    pub const NOT_READ: Lease = Lease {
        seconds: None,
        from: LeaseFrom::NotRead,
    };

    pub fn stated(seconds: u64) -> Lease {
        Lease {
            seconds: Some(seconds),
            from: LeaseFrom::Stated,
        }
    }

    pub fn usual(seconds: u64) -> Lease {
        Lease {
            seconds: Some(seconds),
            from: LeaseFrom::Usual,
        }
    }
}

/// A network a router hands out addresses in, by its stored configuration.
/// Which of them are leased stands in no table that is read here.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DhcpServed {
    pub device_id: String,
    pub device: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pool: Option<String>,
    pub cidr: String,
    /// From where to where it hands out, without what it leaves out. Empty:
    /// only to the clients it knows. `None`: that is not known, because the
    /// form of this configuration is not read that far.
    #[serde(default)]
    pub ranges: Option<Vec<DhcpRange>>,
    /// The gateways and the name servers its clients are told.
    #[serde(default)]
    pub gateways: Vec<String>,
    #[serde(default)]
    pub dns: Vec<String>,
    pub lease: Lease,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub interface: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vrf: Option<String>,
    /// The first words of the lines about it that were not understood.
    #[serde(default)]
    pub not_understood: Vec<String>,
    /// When the configuration that says so was read from the device.
    pub read_at: i64,
}

/// A network an interface is in, by the stored configuration of its device.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ConfiguredNetwork {
    pub device_id: String,
    pub device: String,
    pub interface: String,
    /// The address the interface has in it.
    pub address: String,
    pub cidr: String,
    #[serde(default)]
    pub vlan: Option<u16>,
    #[serde(default)]
    pub vlan_name: Option<String>,
    #[serde(default)]
    pub shut: bool,
    #[serde(default)]
    pub vrf: Option<String>,
    /// To whom the DHCP questions that arrive here are sent on.
    #[serde(default)]
    pub relays: Vec<String>,
    pub read_at: i64,
}

// --------------------------------------------------------- facts of a block

/// Who says a value shown for a block.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FilledFrom {
    /// A person wrote it down. That wins.
    Plan,
    /// It was read out of stored configurations.
    Configuration,
}

/// The configuration a value was read from.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ReadFrom {
    pub device_id: String,
    pub device: String,
    /// The pool, the interface or whatever else of it says so.
    pub place: String,
    /// When that configuration was read from the device.
    pub read_at: i64,
}

/// What somebody else says instead.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Otherwise<T> {
    pub value: T,
    pub read_from: Vec<ReadFrom>,
}

/// A fact of a block, with whoever says it. A fact nobody says is not there
/// at all, which reads "not known" and never "none".
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Filled<T> {
    pub value: T,
    pub from: FilledFrom,
    /// The configurations that say this; of a value somebody wrote down,
    /// those that agree.
    pub read_from: Vec<ReadFrom>,
    /// Those that say something else.
    pub differs: Vec<Otherwise<T>>,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct VlanFact {
    pub vid: u16,
    /// What the VLAN is called, where anybody gives it a name.
    pub name: Option<String>,
}

/// An interface that sends DHCP questions on to somebody else.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Relay {
    pub device_id: String,
    pub device: String,
    pub interface: String,
    pub to: String,
    /// The device that has that address, where it is one of the inventory's.
    pub to_device: Option<String>,
    pub read_at: i64,
}

/// What a count of a DHCP range is made from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FillBasis {
    /// ARP tables: who was there within the time of a lease. An estimate. A
    /// count of real leases will be a second word here.
    Arp,
}

/// How full a block's DHCP range is.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Fill {
    /// The addresses of the range: without those its server leaves out.
    pub size: u64,
    /// Of those, the ones seen now or within `window_s`. `None`: nobody has
    /// looked, and `unknown` says why.
    pub seen: Option<u32>,
    /// Kept for one client each and not seen.
    pub kept: u32,
    /// `seen` and `kept` of `size`, in percent.
    pub pct: Option<f32>,
    pub basis: FillBasis,
    /// How far back a sighting still counts: the time of a lease, which is a
    /// guess of one day where `lease` is `not_read`. `None` where a lease
    /// never ends: then whoever was seen has theirs still.
    pub window_s: Option<u64>,
    pub lease: LeaseFrom,
    /// When the newest of the tables behind it was read, and whose they are.
    pub as_of: Option<i64>,
    pub tables_of: Vec<String>,
    pub unknown: Option<String>,
    /// "2 of 2 seen in use: nobody new will get an address".
    pub says: String,
    /// What that rests on, in one sentence.
    pub estimate: String,
    /// At how many percent there is an alert; `None`: never.
    pub limit_pct: Option<u8>,
}

/// As little of a [`Fill`] as a row of the tree needs.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct FillMark {
    pub pct: f32,
    /// At or over the limit of the block.
    pub over: bool,
    pub says: String,
}

/// What is known about a block besides its addresses: what somebody wrote
/// down, and where nobody did, what the stored configurations say.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Facts {
    /// Empty: only to clients the server knows.
    pub range: Option<Filled<Vec<DhcpRange>>>,
    pub gateway: Option<Filled<Vec<String>>>,
    pub vlan: Option<Filled<VlanFact>>,
    pub dns: Option<Filled<Vec<String>>>,
    pub served_by: Option<Filled<String>>,
    pub servers: Vec<DhcpServed>,
    pub relays: Vec<Relay>,
    pub fill: Option<Fill>,
    /// The smaller networks in here that somebody hands out addresses in and
    /// that have no block of their own. None of the facts above is theirs.
    pub within: Vec<Within>,
}

/// A network with DHCP inside a block that is planned no finer.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Within {
    pub cidr: String,
    /// `None`: not known from where to where.
    pub range: Option<Vec<DhcpRange>>,
    pub servers: Vec<DhcpServed>,
    pub fill: Option<Fill>,
}

/// One MAC that answers for so many addresses that it is no holder of them.
///
/// A router or a firewall does that for the hosts behind it. So does a machine
/// that pretends to be all of them, and from the tables alone nobody can tell
/// the two apart: that is why it is shown.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct OneForMany {
    /// Who it is, as far as it is known. The times are those of one of the
    /// addresses.
    pub who: Holder,
    /// For how many addresses it answers in the table of that router, and for
    /// how many of this block.
    pub addresses: u32,
    pub here: u32,
}

/// The lab a namespace belongs to, by its name.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LabName {
    pub id: String,
    /// `None` when nothing that is left knows what it was called.
    pub name: Option<String>,
    /// The lab was deleted; what a person documented for it is still here.
    pub gone: bool,
}

impl Observation {
    /// An ARP sighting that is no longer in the device's table but has not
    /// yet aged out. An interface address is never stale: it is configured or
    /// it is gone.
    pub fn is_stale(&self) -> bool {
        !self.current && self.kind == ObservationKind::Arp
    }

    /// The device and its interface, for a sentence. A host lists whom it
    /// knows without saying on which interface.
    pub fn place(&self) -> String {
        if self.interface.is_empty() {
            self.device.clone()
        } else {
            format!("{} ({})", self.device, self.interface)
        }
    }

    /// Configured on an interface that is switched off.
    pub fn is_shut(&self) -> bool {
        self.kind == ObservationKind::Interface && self.admin_up == Some(false)
    }

    /// Evidence of the address, and none that anybody uses it: an interface
    /// that is switched off, or what a neighbour remembers of one.
    pub fn is_silent(&self) -> bool {
        self.is_shut() || self.left_over
    }

    /// The last moment its holder is known to have been there: when it last
    /// answered, where the table says so, and otherwise when it was read.
    pub fn heard_at(&self) -> i64 {
        self.answered_at.unwrap_or(self.last_seen)
    }
}

// ------------------------------------------------------------------ results

/// A prefix with everything computed from what is inside it.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct PrefixRow {
    #[serde(flatten)]
    pub prefix: Prefix,
    pub parent_id: Option<String>,
    pub depth: u32,
    /// Direct children.
    pub children: u32,
    /// Addresses a host can have (IPv4 minus network and broadcast above a
    /// `/31`; IPv6 minus the Subnet-Router anycast address).
    pub usable: u64,
    /// The same number, exactly, for IPv6 blocks that outgrow 64 bits.
    pub usable_text: String,
    /// Addresses in use: documented as in use, or seen on the network.
    pub used: u32,
    pub reserved: u32,
    /// Spoken for without answering and without a record: shared addresses,
    /// a pool's gateway, interfaces that are shut down, NAT pools.
    pub taken: u32,
    /// `usable - used - reserved - taken`, saturated like `usable`.
    pub free: u64,
    /// Percentage used, `0.0` when `util_known` is false.
    pub util_pct: f32,
    /// False when the block is too large for a percentage to mean anything
    /// (IPv6 `/64` and larger): the number is then not unknown-as-zero, it is
    /// simply not a thing that can be said.
    pub util_known: bool,
    /// How many of `used` have a record.
    pub documented: u32,
    /// How many of `used` were seen on the network.
    pub observed: u32,
    /// Share of the block covered by child prefixes.
    pub child_coverage_pct: f32,
    /// Interfaces configured inside this block, newest collection first.
    pub devices: Vec<PrefixDevice>,
    /// How full the block's DHCP range is, where it has one and somebody has
    /// looked.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fill: Option<FillMark>,
    /// The lab whose block this is; `None` for production.
    pub lab: Option<LabName>,
}

/// An interface configured inside a prefix — an observation, so it carries
/// when it was collected.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct PrefixDevice {
    pub device_id: String,
    pub device: String,
    pub interface: String,
    pub ip: String,
    /// The mask the interface carried, which is not always the prefix's own.
    pub prefix_len: Option<u8>,
    pub collected_at: i64,
    pub lab: bool,
}

/// One address, with the record and the evidence kept apart.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Address {
    pub ip: String,
    /// Production (`""`) or a lab (`lab:<lab id>`): one address may be in
    /// both, and they have nothing to do with each other.
    pub scope: String,
    pub prefix_id: Option<String>,
    pub status: Status,
    pub hostname: Option<String>,
    pub description: Option<String>,
    /// From the record when there is one, otherwise from the strongest
    /// observation; `documented` says which.
    pub device_id: Option<String>,
    pub interface: Option<String>,
    pub mac: Option<String>,
    pub vendor: Option<String>,
    pub source: AddressSource,
    /// Since when the holder shown here has had it, and when it was last seen.
    /// `None` when nothing has shown it. Who had it before is
    /// `ipam.address.history`.
    pub first_seen: Option<i64>,
    pub last_seen: Option<i64>,
    /// When the record was last written, if there is one. Never a sighting.
    pub documented_at: Option<i64>,
    pub tags: Vec<String>,
    /// A person wrote a record for this address.
    pub documented: bool,
    /// The network has shown this address at least once.
    pub observed: bool,
    /// Every sighting, with device, interface and collection time.
    pub observations: Vec<Observation>,
    /// Where the record and the network say different things. Reported, never
    /// resolved on its own.
    pub disagreements: Vec<Disagreement>,
    /// Everybody who has it, when that is more than one. The fields above
    /// have room for one MAC, and a row that shows one of two is wrong.
    pub holders: Vec<Holder>,
    /// Why it is spoken for although nothing may answer on it.
    pub taken: Vec<Taken>,
}

/// A record and the network disagreeing about one field of one address.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Disagreement {
    /// `device`, `interface` or `mac`.
    pub field: String,
    /// What the record says, and what the network showed — in the terms of
    /// `field`.
    ///
    /// For `interface` and `mac` these are the values themselves. **For
    /// `device` they are inventory ids**, not names: they are produced by
    /// `addresses::compose`, which is a pure function of a record and its
    /// sightings and has no inventory to look a name up in. The two names
    /// stand beside them, in the two fields below.
    pub documented: String,
    pub observed: String,
    /// The names of the two devices of a `device` disagreement. The documented
    /// one is `None` when the inventory no longer has it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub documented_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub observed_name: Option<String>,
    pub device_id: String,
    pub device: String,
    pub interface: String,
    pub collected_at: i64,
}

/// A run of addresses inside a prefix with neither a record nor a sighting.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct FreeRange {
    pub start: String,
    pub end: String,
    /// Addresses in the run, saturated at `u64::MAX` for IPv6.
    pub count: u64,
    /// Exact count, as decimal text.
    pub count_text: String,
}

/// A VLAN record, the collected VLANs that match it, or both.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct VlanRow {
    #[serde(flatten)]
    pub vlan: VlanRecord,
    /// Where it exists on the network, with the name each device gives it.
    pub devices: Vec<VlanDevice>,
    /// The prefixes tied to it: `prefix_ids` plus any prefix whose
    /// `vlan_id` is this VLAN.
    pub prefixes: Vec<VlanPrefix>,
    pub documented: bool,
    pub observed: bool,
    /// The lab whose VLAN this is; `None` for production.
    pub lab: Option<LabName>,
}

/// A VLAN as one device reports it.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct VlanDevice {
    pub device_id: String,
    pub device: String,
    /// The name on that device, which is not always the documented one.
    pub name: String,
    pub status: String,
    pub ports: u32,
    pub collected_at: i64,
    pub lab: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct VlanPrefix {
    pub id: String,
    pub cidr: String,
}

// ---------------------------------------------------------------- conflicts

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ConflictKind {
    /// One address on two devices, or two MACs on one address at once.
    DuplicateIp,
    /// Two prefixes that overlap without one containing the other.
    Overlap,
    /// A documented address that is not inside the prefix it claims.
    OutsideAnyPrefix,
    /// The gateway a prefix documents is not the one configured in it.
    GatewayMismatch,
    /// Entries of the inventory that are one device. Its addresses are no
    /// conflict, and this says so where somebody would look for one.
    EnteredTwice,
    /// A DHCP server hands out the address its clients get as their gateway.
    DhcpGivesGateway,
    /// Two DHCP servers hand out the same addresses.
    DhcpOverlap,
    /// DHCP questions are sent on to an address nobody has, or to a device
    /// that hands out nothing for their network.
    HelperNowhere,
    /// A DHCP pool for a network no known interface is in.
    PoolNowhere,
}

/// Something that cannot be true at the same time. A conflict is a finding:
/// it is reported with everything it was decided from and never fixed by
/// guessing which side is right.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Conflict {
    /// The same trouble has the same id in every answer, so that it can be
    /// put aside and be found put aside.
    pub id: String,
    pub kind: ConflictKind,
    /// The address, the prefix or the VLAN the conflict is about.
    pub subject: String,
    /// One sentence a person can act on.
    pub detail: String,
    pub involved: Vec<Involved>,
    /// Production (`""`) or a lab (`lab:<lab id>`).
    pub scope: String,
    pub lab: Option<LabName>,
    /// The block to open to see it.
    pub prefix_id: Option<String>,
    /// How often the address changed hands within a day, and when it last
    /// did, for the conflict that is made of nothing but that.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub changes: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub last_change_at: Option<i64>,
    /// Somebody has seen it and put it aside: who, why, and until when.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dismissed: Option<Dismissed>,
}

/// A conflict somebody has put aside.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Dismissed {
    pub at: i64,
    /// `None`: for good, until somebody takes it up again.
    #[serde(default)]
    pub until: Option<i64>,
    /// Whoever pressed the button, by the name this machine knows them by.
    #[serde(default)]
    pub by: Option<String>,
    #[serde(default)]
    pub note: String,
}

/// One side of a conflict, and whether it is a record, a sighting, or a line
/// of a stored configuration.
#[derive(Clone, Debug, Default, PartialEq, Serialize)]
pub struct Involved {
    /// `record`, `observation` or `configuration`. For a configuration
    /// `collected_at` is when it was read.
    pub kind: String,
    /// The DHCP pool, for a configuration that says it in one.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pool: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub device_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub device: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub interface: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ip: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cidr: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub prefix_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mac: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub collected_at: Option<i64>,
    /// Whose MAC it is, for a conflict about who has an address. `device`
    /// above is the one that saw it; this is the one that has it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub holder: Option<Holder>,
}

impl Involved {
    pub fn record() -> Involved {
        Involved {
            kind: "record".to_string(),
            ..Involved::default()
        }
    }

    pub fn observation(observation: &Observation) -> Involved {
        Involved {
            kind: "observation".to_string(),
            device_id: Some(observation.device_id.clone()),
            device: Some(observation.device.clone()),
            interface: Some(observation.interface.clone()),
            ip: Some(observation.ip.clone()),
            cidr: observation.cidr.clone(),
            mac: observation.mac.clone(),
            collected_at: Some(observation.collected_at),
            ..Involved::default()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn sighting() -> Observation {
        Observation {
            ip: "10.1.10.5".into(),
            kind: ObservationKind::Arp,
            device_id: "d1".into(),
            device: "SW1".into(),
            interface: "Vlan10".into(),
            prefix_len: None,
            cidr: None,
            mac: Some("00:11:22:33:44:55".into()),
            vendor: None,
            scope: String::new(),
            first_seen: 10,
            last_seen: 20,
            answered_at: None,
            fixed: false,
            left_over: false,
            admin_up: None,
            oper_up: None,
            collected_at: 20,
            collector: "cli".into(),
            current: false,
        }
    }

    #[test]
    fn a_host_that_does_not_say_on_which_interface_has_no_empty_brackets() {
        let mut heard = Observation {
            device: "PC2".into(),
            interface: "Vlan10".into(),
            ..sighting()
        };
        assert_eq!(heard.place(), "PC2 (Vlan10)");
        heard.interface.clear();
        assert_eq!(heard.place(), "PC2");
    }

    #[test]
    fn a_record_and_an_observation_never_share_a_shape() {
        // The wire forms are different types with different fields, which is
        // what stops a screen from showing one as the other.
        let observation = sighting();
        let value = serde_json::to_value(&observation).unwrap();
        assert_eq!(value["kind"], "arp");
        assert!(
            value.get("status").is_none(),
            "an observation has no status to state"
        );
        assert!(
            observation.is_stale(),
            "an ARP sighting that left the table is stale"
        );
        assert!(
            !Observation {
                kind: ObservationKind::Interface,
                ..observation.clone()
            }
            .is_stale(),
            "an interface address is configured or gone, never stale"
        );

        let record = AddressRecord {
            ip: "10.1.10.5".into(),
            status: Status::Reserved,
            ..AddressRecord::default()
        };
        let value = serde_json::to_value(&record).unwrap();
        assert_eq!(value["status"], "reserved");
        assert!(
            value.get("collected_at").is_none(),
            "a record was not collected"
        );
        assert_eq!(serde_json::to_value(Status::Free).unwrap(), json!("free"));
    }

    #[test]
    fn settings_round_trip_with_their_defaults() {
        let value = serde_json::to_value(Settings::default()).unwrap();
        assert_eq!(value["arp_stale_days"], 30);
        let patched: Settings =
            serde_json::from_value(json!({"arp_stale_days": 7})).expect("partial settings");
        assert_eq!(patched.arp_stale_days, 7);
        assert!(patched.sync_on_collect, "the rest keep their defaults");
    }
}
