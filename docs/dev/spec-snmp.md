# Spec: `nocturne-snmp` — SNMP v1 / v2c / v3

Nocturne polls devices over SNMP for real-time monitoring (interface counters,
CPU, memory, sensors) and receives traps. This crate is a small, dependency-light,
pure-Rust SNMP implementation built on tokio.

## Public API (contract)

```rust
/// Object identifier. Displays and parses dotted form ("1.3.6.1.2.1.1.1.0", leading dot accepted).
#[derive(Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Debug)]
pub struct Oid(/* Vec<u32> */);
impl Oid {
    pub fn new(parts: impl Into<Vec<u32>>) -> Oid;
    pub fn parts(&self) -> &[u32];
    pub fn starts_with(&self, prefix: &Oid) -> bool;
    pub fn child(&self, sub: u32) -> Oid;
    /// The part of `self` after `prefix` (table index), if `self` is under it.
    pub fn suffix(&self, prefix: &Oid) -> Option<&[u32]>;
}
impl std::str::FromStr for Oid { /* … */ }
impl std::fmt::Display for Oid { /* … */ }
// Serialize/Deserialize as the dotted string.

#[derive(Clone, PartialEq, Debug, Serialize, Deserialize)]
#[serde(tag = "type", content = "value", rename_all = "snake_case")]
pub enum Value {
    Integer(i64),
    OctetString(Vec<u8>),
    Null,
    Oid(Oid),
    IpAddress([u8; 4]),
    Counter32(u32),
    Gauge32(u32),
    TimeTicks(u32),
    Opaque(Vec<u8>),
    Counter64(u64),
    NoSuchObject,
    NoSuchInstance,
    EndOfMibView,
}
impl Value {
    pub fn as_u64(&self) -> Option<u64>;      // Integer (≥0), Counter32/64, Gauge32, TimeTicks
    pub fn as_i64(&self) -> Option<i64>;
    pub fn as_text(&self) -> Option<String>;  // OctetString as UTF-8 (lossy) if printable, else None
    /// Human rendering: text if printable, MAC `aa:bb:…` for 6 bytes, hex otherwise; ticks as duration.
    pub fn display(&self) -> String;
    pub fn is_exception(&self) -> bool;       // NoSuch*/EndOfMibView
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct VarBind { pub oid: Oid, pub value: Value }

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "version", rename_all = "snake_case")]
pub enum Auth {
    V1 { community: String },
    V2c { community: String },
    V3 {
        user: String,
        #[serde(default)] auth: Option<(AuthProtocol, String)>,   // protocol + passphrase
        #[serde(default)] privacy: Option<(PrivProtocol, String)>,
        #[serde(default)] context_name: String,
    },
}
pub enum AuthProtocol { Md5, Sha1, Sha224, Sha256, Sha384, Sha512 }   // serde snake_case
pub enum PrivProtocol { Des, Aes128, Aes192, Aes256 }                 // AES-192/256 = the common Cisco/"Blumenthal" key-extension variant

#[derive(Clone, Debug)]
pub struct ClientConfig {
    pub target: std::net::SocketAddr,
    pub auth: Auth,
    pub timeout: std::time::Duration,   // per attempt, default 2 s
    pub retries: u32,                   // default 1
    pub max_repetitions: u32,           // GETBULK, default 25
}

pub struct Client { /* owns one UDP socket; usable from one task at a time; cheap to create */ }
impl Client {
    pub async fn connect(config: ClientConfig) -> Result<Client, SnmpError>;
    pub async fn get(&mut self, oids: &[Oid]) -> Result<Vec<VarBind>, SnmpError>;
    pub async fn get_next(&mut self, oids: &[Oid]) -> Result<Vec<VarBind>, SnmpError>;
    pub async fn get_bulk(&mut self, oids: &[Oid], non_repeaters: u32, max_repetitions: u32) -> Result<Vec<VarBind>, SnmpError>;
    /// Walk a subtree (GETBULK on v2c/v3, GETNEXT on v1). Stops at the subtree
    /// end, on a non-increasing OID (loop guard), or after `limit` varbinds.
    pub async fn walk(&mut self, root: &Oid, limit: usize) -> Result<Vec<VarBind>, SnmpError>;
    /// Walk several columns of one table and pivot by index:
    /// index suffix → column oid → value.
    pub async fn table(&mut self, columns: &[Oid], limit: usize)
        -> Result<indexmap::IndexMap<Vec<u32>, indexmap::IndexMap<Oid, Value>>, SnmpError>;
    /// Ask about another instance of the MIB from here on (see `Scope`).
    pub fn set_scope(&mut self, scope: &Scope) -> Result<(), SnmpError>;
    pub async fn set(&mut self, binds: &[VarBind]) -> Result<Vec<VarBind>, SnmpError>;
}

/// Which of an agent's instances of a MIB is asked about: a bridge table for each VLAN, say.
/// v1/v2c tell them apart by the community, v3 by the context name; both are given, the one of
/// the client's version is sent. What they are on a device is the caller's to know.
pub struct Scope { pub community_suffix: String /* "@10" */, pub context_name: String /* "vlan-10" */ }

/// A walk of several columns one request at a time, for a caller with something else to do
/// between two of them (share the client, watch the clock, give up) — and one that says how it
/// ended: a table that was cut short looks exactly like a small one.
pub struct TableWalk { /* … */ }
impl TableWalk {
    pub fn new(columns: &[Oid], limit: usize /* cells per column */) -> Result<TableWalk, SnmpError>;
    pub async fn step(&mut self, client: &mut Client) -> Result<bool /* more to ask */, SnmpError>;
    /// After a timeout: ask for fewer rows at a time. `false` when it cannot be fewer.
    pub fn ask_for_less(&mut self) -> bool;
    pub fn read(&self) -> usize;  pub fn octets(&self) -> usize;  pub fn is_done(&self) -> bool;
    pub fn ends(&self) -> &[Option<WalkEnd>];            // per column
    pub fn cut_short(&self) -> Option<WalkEnd>;          // the first end that is not `Complete`
    pub fn into_rows(self) -> Vec<WalkedRow>;            // {index: Vec<u32>, cells: Vec<Option<Value>>}, a cell per column
}
/// Only `Complete` means that everything the agent has of the column was read.
pub enum WalkEnd { Complete, Limit, Repeated(Oid), Silent }

#[derive(thiserror::Error, Debug)]
pub enum SnmpError {
    Timeout, Io(std::io::Error), Decode(String),
    /// error-status from the agent (tooBig, noSuchName, genErr, authorizationError, …) with error-index.
    Agent { status: u32, name: &'static str, index: u32 },
    /// SNMPv3 Report PDUs that are terminal: unknown user, wrong digest, unsupported sec level, decryption error…
    Auth(String),
    Unsupported(String),
}

// ---- traps / informs -------------------------------------------------------
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Trap {
    pub version: u8,                       // 1 or 2 (v2c). v3 traps: decode noAuthNoPriv only, else Unsupported.
    pub community: String,
    pub source: std::net::SocketAddr,
    pub uptime_ticks: Option<u32>,
    pub trap_oid: Option<Oid>,             // snmpTrapOID.0 (v2c) or enterprise + generic/specific mapped to the v2 form (RFC 3584)
    pub enterprise: Option<Oid>,           // v1
    pub agent_addr: Option<[u8; 4]>,       // v1
    pub generic: Option<u32>, pub specific: Option<u32>,   // v1
    pub varbinds: Vec<VarBind>,
    pub is_inform: bool,
}
pub fn decode_trap(datagram: &[u8], source: std::net::SocketAddr) -> Result<Trap, SnmpError>;
/// Build the acknowledgement datagram for an InformRequest.
pub fn inform_response(datagram: &[u8]) -> Result<Vec<u8>, SnmpError>;

// ---- names -----------------------------------------------------------------
/// A built-in dictionary of the MIB objects network engineers meet daily; no MIB compiler.
pub mod names {
    /// "1.3.6.1.2.1.2.2.1.10.3" → Some("ifInOctets.3")
    pub fn describe(oid: &super::Oid) -> Option<String>;
    /// "ifInOctets" / "IF-MIB::ifInOctets" / "sysName.0" → Oid
    pub fn resolve(name: &str) -> Option<super::Oid>;
    /// Well-known trap OIDs → short human name ("linkDown", "coldStart", "bgpBackwardTransition"…)
    pub fn trap_name(oid: &super::Oid) -> Option<&'static str>;
}
/// Constants for the OIDs Nocturne polls (system group, IF-MIB ifTable/ifXTable, HOST-RESOURCES,
/// ENTITY-MIB/ENTITY-SENSOR, BRIDGE/Q-BRIDGE, LLDP-MIB, IP-MIB arp, and the vendor CPU/memory/temperature
/// objects for Cisco, MikroTik, Juniper, Arista, Huawei, HPE/Aruba, Fortinet, Palo Alto, Ubiquiti, net-snmp/UCD).
pub mod oids { /* pub const SYS_DESCR: &str = "1.3.6.1.2.1.1.1.0"; … */ }

// ---- a small agent (responder) ---------------------------------------------
/// Serves v1/v2c GET/GETNEXT/GETBULK from an ordered map. Used by Nocturne to expose simulated lab
/// devices to SNMP, and by this crate's own tests so they run without an external daemon.
pub struct Agent { /* … */ }
impl Agent {
    pub async fn bind(addr: std::net::SocketAddr, community: &str) -> Result<Agent, SnmpError>;
    pub fn local_addr(&self) -> std::net::SocketAddr;
    /// Replace the whole MIB view atomically.
    pub fn set_view(&self, view: std::collections::BTreeMap<Oid, Value>);
    /// Another view for another community, as an agent with a bridge table per VLAN has.
    pub fn set_view_of(&self, community: &str, view: std::collections::BTreeMap<Oid, Value>);
    /// Serve until dropped/aborted.
    pub async fn run(self) -> Result<(), SnmpError>;
}
```

## Protocol requirements

* BER: definite lengths (short + long form), correct minimal INTEGER encoding
  incl. negatives, unsigned application types (a 32-bit counter with the top
  bit set needs the leading zero octet), OID sub-identifier base-128 with the
  40×X+Y first octet, Counter64. Decoder must be strict about lengths but
  tolerant of the quirks seen in the field (non-minimal integer encodings,
  zero-length integers). Never panic on malformed input — there is a test that
  throws random and truncated datagrams at every decoder.
* Request-id matching; ignore stray/late datagrams; retries with the same
  request id; v1 has no GETBULK (walk falls back) and no Counter64.
* `tooBig` on GETBULK ⇒ halve `max_repetitions` and retry.
* A walk goes on past an OID that is not greater than the last one, because
  there are agents that do not serve their tables in order (routes,
  neighbours, now and then `ifTable`), and stops at one it has seen before:
  that agent is going round in a circle. `walk` and `table` give what they
  have by then; only `TableWalk` says that it was not all.
* **SNMPv3 / USM (RFC 3412/3414/3826, RFC 7860 for SHA-2):** engine-ID discovery
  via the Report PDU, time synchronisation (engineBoots/engineTime), automatic
  one-shot resync on `usmStatsNotInTimeWindows`, password-to-key and key
  localisation, HMAC truncation lengths (MD5/SHA-1: 12, SHA-224: 16, SHA-256:
  24, SHA-384: 32, SHA-512: 48), DES-CBC and AES-CFB-128 privacy with correct
  IV/salt construction, key extension for AES-192/256 (and when a short digest
  must feed a longer cipher key). Map the usmStats report OIDs to clear
  `SnmpError::Auth` messages ("unknown user name", "wrong digest
  (authentication passphrase or protocol mismatch)", "decryption error
  (privacy passphrase or protocol mismatch)", "unsupported security level").
  Cache localised keys per engine ID.
* Use the RustCrypto crates already in `Cargo.toml` (`sha1`, `sha2`, `md-5`,
  `hmac`, `aes`, `cfb-mode`, `des`, `cbc`) and `getrandom` for salts/ids.

## Validation you must do

1. Unit tests: BER vectors (hand-checked hex for each type, boundary lengths),
   the RFC 3414 Appendix A key-localisation test vectors (MD5 and SHA-1), a
   known-good captured v2c GET/response pair, trap decoding for a v1 linkDown
   and a v2c linkUp/coldStart, `names` round-trips.
2. Loopback tests against the in-crate `Agent` (get, get_next, bulk walk across
   several hundred OIDs, `table` pivot, tooBig handling, timeout + retry).
3. **Interoperability with net-snmp** (installed in this environment:
   `/usr/sbin/snmpd`, `snmpget`, `snmpwalk`, `snmptrap`). Write
   `tests/netsnmp_interop.rs` that, when `snmpd` is found on `PATH`/`/usr/sbin`,
   launches a private instance on a high UDP port with a temp config
   (`rocommunity`, `createUser` entries for every auth/priv combination,
   `rouser … priv`, and `-C -c <conf>` so the system config is not read) and
   checks: v1 + v2c get/walk of the system and interfaces groups; v3
   noAuthNoPriv, authNoPriv and authPriv for **every** supported auth × priv
   pair net-snmp accepts; wrong passphrase ⇒ `SnmpError::Auth` naming the
   cause; unknown user; a full `walk` of `1.3.6.1.2.1` compared against
   `snmpwalk` output count. Also send traps/informs with the `snmptrap` CLI
   (v1, v2c trap, v2c inform) to a UDP socket in the test and assert
   `decode_trap`/`inform_response`. Skip (do not fail) when net-snmp is
   absent. Report exactly which combinations passed.
4. `cargo clippy -p nocturne-snmp -- -D warnings` clean; no `unsafe`.

## Constraints

* tokio UDP only; no extra network crates. `indexmap` may be added to the
  crate's `Cargo.toml` (`indexmap.workspace = true`).
* Keep the public surface as specified; add helpers freely.

## The tables of a device

The engine knows objects; what they say of a device is read by the core
(`nocturne-app/src/snmp/`) into the documents the command line fills, with
`source: "snmp"`. Any managed device serves these, so nothing here depends on
its type beyond what a profile's `snmp:` block says (`docs/profiles.md`).

| Kind | Read from | What no agent says, or is left out |
|---|---|---|
| `mac_table` | `dot1qTpFdbTable`, its database tied to a VLAN by `dot1qVlanCurrentTable`; else `dot1dTpFdbTable`, once per VLAN where the profile says so | The switch's own addresses; the VLAN, where several share a database or nothing says which one a database is |
| `arp` | `ipNetToPhysicalTable`; else, or where that has IPv6 alone, `ipNetToMediaTable` | Entries that are not valid |
| `interfaces` | `ifTable`, `ifXTable`, EtherLike-MIB (duplex, checksum errors), the addresses, the VLANs, `dot3adAggPortTable` and `ifStackTable` (members) | `parent`; why a port was shut down |
| `neighbors` | `lldpRemTable`, `lldpRemManAddrTable`, LLDP-EXT-MED, `cdpCacheTable` | |
| `vlans` | `dot1qVlanStaticTable`; else `dot1qVlanCurrentTable`; `dot1qPvid` | |
| `routes` | `inetCidrRouteTable`; where that has no IPv4 `ipCidrRouteTable`, and then `ipRouteTable` | The administrative distance, VRFs, whether a route is active; loopback, multicast and IPv6 link-local destinations |
| `facts` | SNMPv2-MIB, `entPhysicalTable`, `hrSystemUptime`, `snmpEngineTime` | A serial number that says itself to be a MAC address (`extra.base_mac` has it). Vendor and system come from the device's type, or the maker ENTITY-MIB names |
| `inventory` | `entPhysicalTable` | Parts with neither a model nor a serial number |
| `poe`, `poe_budget` | `pethPsePortTable`, `pethMainPseTable`, the makers' tables of the profile | Watts per port, where only the standard tables are |

Rules they share:

* **Whole or not at all.** A walk that the agent, a limit or the clock cut
  short is a failed read with its reason, and what was stored before stays
  with its age. The number of routes is asked first: above 10,000 the table is
  not asked for.
* **A table costs its own kind.** An agent that says nothing to one table and
  still answers for its clock (`sysUpTime`) has failed at the kinds that need
  it, and is asked for the others; where the table is beside the matter (the
  VLANs of `interfaces`) the rows come without it and say so. After three such
  tables in a row, or when the clock is not answered either, the agent is gone
  and is asked for nothing more.
* **Asked together, then one by one.** The columns of a table are asked for in
  one request. An agent that does not answer that, has no room for the answer
  or mixes up its bindings is asked for one column at a time, and what comes
  back is taken by the object it names and not by its place. RouterOS (seen on
  CHR 7.16.2 and 6.49.17) needs it: below `1.3.6.1.2.1.17.7.1.4` it puts
  `…4.5.1.<column> = noSuchObject` in front of its answer about any column from
  the fourth on, and does not answer a GETBULK at all that asks for such a
  column beside an earlier one. `Agent::stumble_over` does the same, for tests.
* **An address table is given time to fill.** RouterOS 7.16.2 and 6.49.17 forget
  `dot1qTpFdbTable` when nobody has asked about it for a quarter of a minute,
  which is every time the monitor comes round, and for a fifth of a second
  after the first question they answer from the part that is filled: the
  addresses of one VLAN and the end of the table, or rows in no order. So its
  first page is asked for, half a second left, and the table read once it has
  begun with the same row twice; if it begins earlier when it has been read, it
  is read again. `Agent::doze_over` does the same, for tests, and
  `nocturne-app/src/snmp/tests/fixtures/` has what the two answered.
* **What the other way said is kept.** A read replaces the document before it,
  and neither way to a device says all that the other does: RouterOS serves no
  IPv6 address and no version over SNMP. So a column this read says of no row
  at all (`mode` and `vlan`: of no interface of the same kind) is taken over
  from the document before, if that was read another way, in both directions:
  of `interfaces` the description, MTU, MAC, addresses, kind, parent, members,
  mode and VLANs, of `facts` the vendor, model, serial number and system. The
  document says which, for which interfaces, from where and when (`kept`), and
  that time stays as it goes from one document to the next. Whoever dates a
  value or compares it with another device's goes by its own read: the address
  plan for when an address was seen, the checks for versions and MTUs
  (`Stored::read_of`). Nothing is kept of
  an interface that is gone or has another MAC, of a device with another serial
  number, of two interfaces of one name, of what the same way no longer says,
  or of what moves by itself (states, speed); nor the version over a restart.
* **A page that cannot be read is asked for again by the row.** RouterOS
  6.49.17 leaves the last octet of an interface comment of 255 or more out of
  its answer to GETBULK and counts it all the same, so that nothing behind it
  can be decoded. Those rows are asked for by GETNEXT, and the next ones by
  GETBULK again; the client knows such a question for an hour and does not ask
  it meanwhile. An agent that garbles GETNEXT too has failed.
  `Agent::miscount` does the same, for tests.
* **Three answers.** A table with nothing in it is a document without rows; an
  agent without the table is `unsupported`; a read that broke off is `failed`.
  The second is kept with its reason and its time (`collect.absent`) until the
  kind is read after all, with `over_cli` where the device's command line could
  say it.
  Rows that could not be read into a document are counted in its `missing`,
  and a table in which none can be read is a failed read, not an empty one.
* **By the names of today.** Every read takes the interface table with it and
  is thrown away if the device restarted meanwhile, because an ifIndex means
  nothing after that. A port number that could mean two interfaces is tied to
  neither.
* **A database is a VLAN on evidence.** Without `dot1qVlanCurrentTable`, and
  without a word of the profile (`mac_database`), its
  number is taken for a VLAN's if the device has those VLANs and the numbers
  cannot be a count: they go higher than it has VLANs, or counting gives the
  same one. An address on one port in several VLANs nobody can tell is one
  row.
* **A port's power is tied twice over.** Group and port (`pethPsePortTable`)
  and a maker's own numbering are each tied by themselves, and meet at the
  interface. Where names on the front and bridge ports disagree, or the names
  leave a choice and the bridge port is none of them, the port is left out.
* **Ports up to 16,384.** A list of ports that goes on after that is read as far
  as that, and the document says so.
* **Connected is local and learned locally.** A route out of an interface that
  a person or a protocol put there keeps its own word without a next hop too.
* **What is not said is empty.** net-snmp calls every route `local`, so a
  route with a next hop and that word has no `protocol`. A box without a model,
  a serial number or an address is an agent kit's own row, and its maker and version are
  not taken for the device's.
* **One session per agent,** shared with the monitor's polls and given back
  after every page, and opened anew when the credential has been saved since:
  a device may take the old community for as long as the new one.
* **Of the device as it is now.** Before every page the inventory is asked
  whether the device is still there, still has SNMP switched on and still has
  the address that is being read. If not, the read ends and nothing of it is
  kept.
* **As old as its own reading.** `collected_at` is when the reading of the
  kind began, not when the last table of a long read was in. What somebody
  has read by another way since then is kept instead.
