/**
 * IP address management (`nocturne-ipam`): prefixes, addresses and VLANs,
 * with the arithmetic done and the record checked against what the devices
 * actually report.
 *
 * These types mirror the backend's parameter and result structs exactly:
 * field names are the backend's (`snake_case`), timestamps are milliseconds
 * since the epoch, `?` marks a field the backend may leave out (or a
 * parameter it defaults) and `| null` a field it always sends and that may be
 * null. Backend source: `crates/nocturne-ipam`. Specification:
 * `docs/dev/features/ipam.md`.
 *
 * Four things about this surface are worth building the screens around.
 *
 * 1. **A record is not an observation.** A {@link Prefix}, an address with
 *    `documented: true` and a {@link VlanRow} with `documented: true` are
 *    what a person wrote down. An {@link Observation} is what a device said,
 *    and it always carries the device, the interface and the time its table
 *    was collected. An {@link Address} shows both halves side by side:
 *    `documented` and `observed` say which exist, `observations` is the
 *    evidence, and `disagreements` is where the two do not match. Nothing in
 *    the backend turns one into the other on its own.
 * 2. **`free` means "not seen", not "available".** `Status.free` is "no
 *    record, nothing has ever answered on it, and no stored configuration
 *    speaks for it". How much was looked at is in the coverage of
 *    {@link Reconciliation} and {@link PrefixDetail}, and `ipam.next_address`
 *    says in `basis` what its answer rests on. A screen that calls it
 *    "available" is making a claim the backend did not.
 * 3. **`source: "discovered"` means nobody documented it.** A prefix a sync
 *    created because an address was seen inside it is not part of anybody's
 *    plan until somebody saves it (which adopts that record and makes it
 *    `manual`).
 * 4. **An address has holders, not a MAC.** The rows show who has it now;
 *    `ipam.address.history` says who had it when, and keeps "nobody had it"
 *    apart from "nobody was looking".
 */

// ---------------------------------------------------------------- vocabulary

export type Role =
  | 'lan'
  | 'wan'
  | 'loopback'
  | 'management'
  | 'p2p'
  | 'dmz'
  | 'guest'
  | 'voice'
  | 'other';

/** Where a *record* came from. `discovered` = nobody has confirmed it. */
export type Source = 'manual' | 'discovered';

/** What filled in an {@link Address} row. */
export type AddressSource = 'manual' | 'interface' | 'arp' | 'dns';

/**
 * The state of one address. `free` is the absence of a record, a sighting and
 * a claim — never a promise that the address can be used. `taken` is the
 * claim without the other two: a shared address, a pool, an interface that is
 * shut down; {@link Address.taken} says which.
 */
export type Status = 'active' | 'reserved' | 'dhcp' | 'taken' | 'free' | 'conflict';

/** Which collected table a sighting came out of. */
export type ObservationKind = 'interface' | 'arp';

export type ConflictKind =
  | 'duplicate_ip'
  | 'overlap'
  | 'outside_any_prefix'
  | 'gateway_mismatch'
  /** Entries of the inventory that are one device; its addresses are no conflict. */
  | 'entered_twice'
  /** A DHCP server hands out the address its clients get as their gateway. */
  | 'dhcp_gives_gateway'
  /** Two DHCP servers hand out the same addresses. */
  | 'dhcp_overlap'
  /** DHCP questions are sent on to somebody who cannot answer them. */
  | 'helper_nowhere'
  /** A DHCP pool for a network no known interface is in. */
  | 'pool_nowhere';

/** Settings section `ipam` (`settings.get {section: "ipam"}`). */
export interface IpamSettings {
  /** An ARP sighting older than this stops counting and is forgotten. */
  arp_stale_days: number;
  /** Re-read collected data when `collect.updated` arrives (debounced). */
  sync_on_collect: boolean;
  /** How long that sync waits for the collections to stop arriving. */
  sync_delay_ms: number;
  /** The largest block listed address by address (the classic grid). */
  grid_max_addresses: number;
  /** Recognise HSRP/VRRP/GLBP virtual MACs, so a shared address is not a duplicate. */
  recognise_virtual_macs: boolean;
  /**
   * An address that goes to another MAC and back within this window has two
   * holders. One that only moves on is a lease doing what leases do.
   */
  mac_change_window_minutes: number;
  /** How long it is kept who had an address. */
  keep_holders_days: number;
  /** The same for a made-up MAC that was there for less than a day. */
  keep_private_days: number;
  /** Raise an alert for an address with two holders, unless Insights has. */
  alert_on_duplicates: boolean;
  /** One alert when so many percent of a DHCP range are in use; 0 = never. */
  dhcp_full_pct: number;
  /** How long such a conflict waits for Insights to say it first. */
  alert_delay_ms: number;
}

/** The lab a block, a VLAN or a conflict belongs to. */
export interface LabName {
  id: string;
  /** null when nothing that is left knows what it was called. Never show the id. */
  name: string | null;
  /** The lab was deleted; what a person documented for it is still here. */
  gone: boolean;
}

// -------------------------------------------------------------------- model

export interface DhcpRange {
  start: string;
  end: string;
}

/** A device and interface that showed something, with the time it was read. */
export interface Sighting {
  device_id: string;
  device: string;
  interface: string;
  /** The address as configured, `10.1.10.1/24`. */
  cidr: string;
  collected_at: number;
}

/** A block of addresses somebody is keeping track of. */
export interface Prefix {
  id: string;
  /** Canonical `network/length`, IPv4 or IPv6. */
  cidr: string;
  name: string;
  description: string;
  /** A lab's blocks carry `lab:<lab id>` and never mix with production. */
  site?: string;
  vlan_id?: number;
  role?: Role;
  gateway?: string;
  dhcp?: DhcpRange;
  /** The name servers of the block. */
  dns?: string[];
  /** Who hands out its addresses, in the words of whoever wrote it. */
  served_by?: string;
  /** This block's own limit for the alert about a full range; 0 = none. */
  dhcp_alert_pct?: number;
  tags: string[];
  source: Source;
  /** For a `discovered` prefix: the interfaces it was inferred from. */
  discovered_from: Sighting[];
  created_at: number;
  updated_at: number;
}

/** An interface configured inside a prefix. An observation, so it is timed. */
export interface PrefixDevice {
  device_id: string;
  device: string;
  interface: string;
  ip: string;
  /** The mask the interface carries, which is not always the prefix's own. */
  prefix_len: number | null;
  collected_at: number;
  lab: boolean;
}

/** A prefix with everything computed from what is inside it. */
export interface PrefixRow extends Prefix {
  parent_id: string | null;
  depth: number;
  /** Direct children. */
  children: number;
  /** Addresses a host can have (IPv4 less network and broadcast above a /31). */
  usable: number;
  /** The same number exactly, for IPv6 blocks that outgrow 64 bits. */
  usable_text: string;
  /** In use: documented as in use, or seen on the network. */
  used: number;
  reserved: number;
  /** Spoken for without a record and without answering: see {@link Taken}. */
  taken: number;
  /** `usable - used - reserved - taken`. */
  free: number;
  /** `0` when `util_known` is false. */
  util_pct: number;
  /** False for a block too large for a percentage to mean anything (IPv6 /64 and up). */
  util_known: boolean;
  /** How many addresses inside have a record. */
  documented: number;
  /** How many have been seen on the network. */
  observed: number;
  /** Share of the block covered by child prefixes. */
  child_coverage_pct: number;
  devices: PrefixDevice[];
  /** How full its DHCP range is. Absent: it has none, or nobody has looked. */
  fill?: FillMark;
  /** The lab whose block this is; null for the real network. */
  lab: LabName | null;
}

/** One sighting of one address. Never merged with a record. */
export interface Observation {
  ip: string;
  kind: ObservationKind;
  device_id: string;
  device: string;
  interface: string;
  /** The mask the interface carried; absent for an ARP sighting. */
  prefix_len?: number;
  cidr?: string;
  mac?: string;
  vendor?: string;
  /** `""` (production) or `lab:<lab id>`. */
  scope: string;
  /** The first and the last reading that showed *this MAC* here. */
  first_seen: number;
  last_seen: number;
  /** ARP: when its holder last answered, where the table prints an age. */
  answered_at?: number;
  /** ARP: an entry that never ages, so nobody's answer. */
  fixed?: boolean;
  /** ARP: remembered of an interface that has been shut down since. */
  left_over?: boolean;
  /** Interface: switched on by its configuration, and working. */
  admin_up?: boolean;
  oper_up?: boolean;
  /** When the table behind this sighting was read from the device. */
  collected_at: number;
  /** `cli`, `lab`, `snmp`. */
  collector: string;
  /** Still in the device's latest table. */
  current: boolean;
}

/** Where a MAC is plugged in, from the MAC tables of the switches. */
export interface Port {
  device_id: string;
  device: string;
  interface: string;
  vlan?: number;
  /** `access`: the port it is on. Anything else is a port it is somewhere behind. */
  kind: string;
  seen_at: number;
}

/** The device and interface that saw a holder, and when. */
export interface SeenBy {
  device_id: string;
  device: string;
  interface: string;
  kind: ObservationKind;
  first_seen: number;
  last_seen: number;
  until: number | null;
  current: boolean;
}

/**
 * One holder of one address, from when until when. The same MAC in the tables
 * of three routers is one holder.
 */
export interface Holder {
  /** null when only the device that has the address configured is known. */
  mac: string | null;
  vendor: string | null;
  /** Made up by the machine itself, as phones do: it has no maker to name. */
  private_mac: boolean;
  /** The redundancy protocol a shared, virtual MAC belongs to, or `cluster` for the MAC of a group. */
  shared_by: string | null;
  name: string | null;
  /** The inventory, or an address record somebody wrote. */
  name_from: 'inventory' | 'record' | null;
  /** The device of the inventory this is. */
  device_id: string | null;
  kind: ObservationKind;
  first_seen: number;
  last_seen: number;
  /**
   * The first reading that no longer showed it. null while it is there, and
   * null when nobody has looked since: `current` tells the two apart.
   */
  until: number | null;
  current: boolean;
  seen_by: SeenBy[];
  port?: Port;
  /** Why there is no `port`, where it was looked for. */
  port_unknown?: string;
}

export type TakenBy =
  | 'hsrp'
  | 'vrrp'
  | 'glbp'
  | 'anycast'
  | 'dhcp_gateway'
  /** Kept for one client by a DHCP server. */
  | 'dhcp_reserved'
  /** On an interface by the configuration alone: the table does not show it. */
  | 'configured'
  | 'shut_interface'
  | 'nat_pool'
  | 'static_nat'
  | 'planned_gateway';

/** An address, or a run of them, that is spoken for without answering. */
export interface Taken {
  why: TakenBy;
  /** The two are the same for a single address. */
  first: string;
  last: string;
  device_id?: string;
  device?: string;
  interface?: string;
  /** The number of a redundancy group. */
  group?: string;
  /** The name of a DHCP or NAT pool. */
  pool?: string;
  /** When the configuration that says so was read; absent for what the plan says. */
  read_at?: number;
  /** One sentence: "the HSRP address of group 30 on DS1 (Vlan30)". */
  says: string;
}

/** A device whose stored configuration could not be asked what it takes. */
export interface NotRead {
  device_id: string;
  device: string;
  reason: string;
  /** A backup of its configuration would tell. An end host has none to store. */
  can_be_stored: boolean;
}

/**
 * Where the length of a lease is known from: the configuration says it, or says
 * nothing and it is what such a server does by itself, or it never ends, or
 * nobody knows.
 */
export type LeaseFrom = 'stated' | 'usual' | 'endless' | 'not_read';

/** A network a router hands out addresses in, by its stored configuration. */
export interface DhcpServed {
  device_id: string;
  device: string;
  /** The name of the pool, where it has one. */
  pool?: string;
  cidr: string;
  /** Empty: only to clients it knows. null: not known from where to where. */
  ranges: DhcpRange[] | null;
  gateways: string[];
  dns: string[];
  lease: { seconds: number | null; from: LeaseFrom };
  interface?: string;
  vrf?: string;
  /** The first words of the lines about it that were not understood. */
  not_understood: string[];
  /** When the configuration that says so was read. */
  read_at: number;
}

/** The stored configuration a value was read from. */
export interface ReadFrom {
  device_id: string;
  device: string;
  /** The pool or the interface that says so; `""` when it has no name. */
  place: string;
  /** When that configuration was read from the device. */
  read_at: number;
}

/** What somebody else says instead. */
export interface Otherwise<T> {
  value: T;
  read_from: ReadFrom[];
}

/** A fact of a block with whoever says it. One that nobody says is null. */
export interface Filled<T> {
  value: T;
  /** `plan`: a person wrote it down, and that wins. */
  from: 'plan' | 'configuration';
  /** The configurations that say this; of a typed value, those that agree. */
  read_from: ReadFrom[];
  /** Those that say something else. */
  differs: Otherwise<T>[];
}

export interface VlanFact {
  vid: number;
  name: string | null;
}

/** An interface that sends DHCP questions on to somebody else. */
export interface Relay {
  device_id: string;
  device: string;
  interface: string;
  to: string;
  to_device: string | null;
  read_at: number;
}

/** How full a DHCP range is. */
export interface Fill {
  /** The addresses of the range, without those its server leaves out. */
  size: number;
  /** Of those, the ones seen within `window_s`. null: nobody has looked. */
  seen: number | null;
  /** Kept for one client each and not seen. */
  kept: number;
  pct: number | null;
  /** `arp`: an estimate from ARP tables. Real leases will be a second word. */
  basis: 'arp';
  /** The time of a lease; null where a lease never ends. */
  window_s: number | null;
  lease: LeaseFrom;
  /** When the newest table behind it was read, and whose tables they are. */
  as_of: number | null;
  tables_of: string[];
  /** Why `seen` is null. */
  unknown: string | null;
  /** "2 of 2 seen in use: nobody new will get an address". */
  says: string;
  /** What that rests on, in a sentence. */
  estimate: string;
  /** At how many percent there is an alert; null = never. */
  limit_pct: number | null;
}

/** As little of a {@link Fill} as a row of the tree needs. */
export interface FillMark {
  pct: number;
  /** At or over the limit of the block. */
  over: boolean;
  says: string;
}

/**
 * What is known about a block besides its addresses: what somebody wrote down,
 * and where nobody did, what the stored configurations say. null = not known.
 */
export interface PrefixFacts {
  /** Empty: only to clients the server knows. */
  range: Filled<DhcpRange[]> | null;
  gateway: Filled<string[]> | null;
  vlan: Filled<VlanFact> | null;
  dns: Filled<string[]> | null;
  served_by: Filled<string> | null;
  servers: DhcpServed[];
  relays: Relay[];
  fill: Fill | null;
  /**
   * The smaller networks in here that somebody hands out addresses in and that
   * have no block of their own. None of the facts above is theirs.
   */
  within: ServedWithin[];
}

/** A network with DHCP inside a block that is planned no finer. */
export interface ServedWithin {
  cidr: string;
  /** null: not known from where to where. Empty: only to clients the server knows. */
  range: DhcpRange[] | null;
  servers: DhcpServed[];
  fill: Fill | null;
}

/** One MAC that answers for so many addresses that it is no holder of them. */
export interface OneForMany {
  /** Who it is. The times are those of one of the addresses. */
  who: Holder;
  /** For how many addresses in one router's table, and for how many of the block. */
  addresses: number;
  here: number;
}

/** A record and the network disagreeing about one field of one address. */
export interface Disagreement {
  /** `device`, `interface` or `mac`. */
  field: string;
  /** For `device` these two are ids; their names are the two after them. */
  documented: string;
  observed: string;
  /** Absent when the inventory no longer has that device. */
  documented_name?: string;
  observed_name?: string;
  device_id: string;
  device: string;
  interface: string;
  collected_at: number;
}

/** One address, with the record and the evidence kept apart. */
export interface Address {
  ip: string;
  /** `""` (the real network) or `lab:<lab id>`: one address may be in both. */
  scope: string;
  prefix_id: string | null;
  status: Status;
  hostname: string | null;
  description: string | null;
  /** From the record when there is one, else from the strongest sighting. */
  device_id: string | null;
  interface: string | null;
  mac: string | null;
  vendor: string | null;
  source: AddressSource;
  /** Since when the holder shown here has had it; null = nothing has shown it. */
  first_seen: number | null;
  last_seen: number | null;
  /** When the record was last written, if there is one. */
  documented_at: number | null;
  tags: string[];
  /** A person wrote a record for this address. */
  documented: boolean;
  /** The network has shown it at least once. */
  observed: boolean;
  observations: Observation[];
  /** Reported, never resolved by the backend. */
  disagreements: Disagreement[];
  /** Everybody who has it, when that is more than one; empty otherwise. */
  holders: Holder[];
  /** Why it is spoken for although nothing may answer on it. */
  taken: Taken[];
}

/** A run of addresses with no record, no sighting and nothing that takes them. */
export interface FreeRange {
  start: string;
  end: string;
  /** Saturated at 2^64-1 for IPv6; `count_text` is exact. */
  count: number;
  count_text: string;
}

export interface VlanRecord {
  /** The document id; `""` for a VLAN that is only observed. */
  id: string;
  vid: number;
  name: string;
  site?: string;
  description: string;
  prefix_ids: string[];
  source: Source;
  created_at: number;
  updated_at: number;
}

/** A VLAN as one device reports it. */
export interface VlanDevice {
  device_id: string;
  device: string;
  /** The name on that device, which is not always the documented one. */
  name: string;
  status: string;
  ports: number;
  collected_at: number;
  lab: boolean;
}

export interface VlanPrefix {
  id: string;
  cidr: string;
}

/** A VLAN record, the collected VLANs that match it, or both. */
export interface VlanRow extends VlanRecord {
  devices: VlanDevice[];
  prefixes: VlanPrefix[];
  documented: boolean;
  observed: boolean;
  /** The lab whose VLAN this is; null for the real network. */
  lab: LabName | null;
}

/** One side of a conflict, and whether it is a record or a sighting. */
export interface Involved {
  /** `record`, `observation` or `configuration`. */
  kind: string;
  /** The DHCP pool, for a configuration that says it in one. */
  pool?: string;
  device_id?: string;
  device?: string;
  interface?: string;
  ip?: string;
  cidr?: string;
  prefix_id?: string;
  mac?: string;
  collected_at?: number;
  /** Who has the address. `device` above is the one that saw it. */
  holder?: Holder;
}

/** A conflict somebody has put aside: who, why, and until when. */
export interface Dismissed {
  at: number;
  /** null = for good, until somebody takes it up again. */
  until: number | null;
  by: string | null;
  note: string;
}

/** Something that cannot be true at the same time, with its evidence. */
export interface Conflict {
  /** The same trouble has the same id in every answer. */
  id: string;
  kind: ConflictKind;
  /** The address, prefix or VLAN it is about. */
  subject: string;
  /** One sentence a person can act on. */
  detail: string;
  involved: Involved[];
  /** `""` (the real network) or `lab:<lab id>`. */
  scope: string;
  lab: LabName | null;
  /** The block to open to see it. */
  prefix_id: string | null;
  /** How often the address changed hands within a day, and when it last did. */
  changes?: number;
  last_change_at?: number;
  dismissed?: Dismissed;
}

/** What one device contributed — including when it is nothing, and why. */
export interface DeviceCoverage {
  device_id: string;
  device: string;
  site: string;
  lab: boolean;
  /** When the interface table was read; null = it never was. */
  interfaces_at: number | null;
  arp_at: number | null;
  addresses_configured: number;
  arp_entries: number;
  /** Why this device says nothing about addresses. */
  reason: string | null;
}

// -------------------------------------------------------- prefixes: methods

/** `ipam.prefixes` params. Result: {@link PrefixRow}[] — a containment tree in address order. */
export interface PrefixesParams {
  site?: string;
  query?: string;
  /** Only the prefixes inside this one. */
  parent_id?: string;
  /** `true`: only the matches. Default keeps the ancestors of a match. */
  flat?: boolean;
}

/** `ipam.prefix.get` params. Result: {@link PrefixDetail}. */
export interface GetPrefixParams {
  id: string;
  /** Default `true`. */
  addresses?: boolean;
}

export interface PrefixDetail {
  prefix: PrefixRow;
  addresses: Address[];
  free_ranges: FreeRange[];
  /** Child blocks no child prefix covers. */
  free_child_prefixes: string[];
  /** True when `addresses` is every address of the block. */
  grid: boolean;
  /** What the free space does and does not mean. */
  note: string;
  /** What is spoken for in here without answering, each with its reason. */
  taken: Taken[];
  /** The devices of this block whose configuration could not be asked for more. */
  not_read: NotRead[];
  facts: PrefixFacts;
  /** The networks in here with DHCP where nobody knows from where to where. */
  dhcp_not_read: DhcpServed[];
  one_for_many: OneForMany[];
  /** The devices that could have seen anything in this block. */
  coverage: DeviceCoverage[];
}

/**
 * `ipam.prefix.save` params. Result: {@link SavedPrefix}. Every field but
 * `cidr` is optional; one left out keeps the value it had.
 */
export interface PrefixInput {
  /** Absent creates; present updates (and makes a discovered prefix manual). */
  id?: string;
  cidr?: string;
  name?: string;
  description?: string;
  site?: string;
  /** 0 clears it. */
  vlan_id?: number;
  role?: Role;
  /** `""` clears it. */
  gateway?: string;
  /** Both `""` clears it. */
  dhcp?: DhcpRange;
  /** `[]` clears it. */
  dns?: string[];
  /** `""` clears it. */
  served_by?: string;
  /** 0 to 100; 0 = no alert for this block, null = as the settings say. */
  dhcp_alert_pct?: number | null;
  tags?: string[];
}

export interface SavedPrefix {
  prefix: PrefixRow;
  /** An overlap that is not containment, and the like: said, never refused. */
  warnings: string[];
  created: boolean;
  /** The block was there as `discovered` and this save adopted it. */
  adopted: boolean;
}

/** `ipam.prefix.delete` params: `{id}`. Result: {@link DeletedPrefix}. */
export interface DeletedPrefix {
  deleted: boolean;
  cidr: string;
  /** Children that now hang off this prefix's parent. */
  children_reparented: number;
  /** Address records that claimed it and now claim its parent, or nothing. */
  addresses_repointed: number;
}

/** `ipam.prefix.split` params. Result: {@link SplitResult}. */
export interface SplitParams {
  id: string;
  /** Equal blocks of this length. Mutually exclusive with `sizes`. */
  new_len?: number;
  /** Host counts (VLSM), as numbers or `{name, hosts}`. */
  sizes?: Array<number | { name?: string; hosts: number }>;
  /** Point-to-point links get a /31 rather than a /30. */
  p2p31?: boolean;
  /** Default `false`: the children are created. */
  dry_run?: boolean;
}

export interface SplitChild {
  cidr: string;
  name: string;
  /** VLSM only. */
  hosts_requested: number | null;
  usable: number;
  /** VLSM only. */
  spare: number | null;
  /** The id it was created as; null in a dry run. */
  id: string | null;
  /** Why it was not created. */
  skipped: string | null;
}

export interface SplitResult {
  parent: string;
  parent_id: string;
  dry_run: boolean;
  created: number;
  children: SplitChild[];
}

/** `ipam.next_prefix` params. Result: {@link NextPrefix}. Nothing is created. */
export interface NextPrefixParams {
  parent_id: string;
  len: number;
}

export interface NextPrefix {
  parent: string;
  parent_id: string;
  len: number;
  /** null when nothing of that size fits. */
  cidr: string | null;
  /** Every free child block, as CIDRs. */
  free_space: string[];
  note: string;
}

// ------------------------------------------------------- addresses: methods

/** `ipam.next_address` params. Result: {@link NextAddresses}. */
export interface NextAddressParams {
  prefix_id: string;
  /** Default 1, at most 1024. */
  count?: number;
  /** Skip this many host addresses at the bottom of the block. */
  skip_first?: number;
  /** All of them side by side, or none: `widest` then says what there is. */
  together?: boolean;
}

/** Why addresses were passed over. */
export interface NextAddressSkipped {
  network: number;
  broadcast: number;
  /** The Subnet-Router anycast address of an IPv6 subnet. */
  anycast: number;
  gateway: number;
  dhcp_range: number;
  documented: number;
  seen_on_an_interface: number;
  seen_in_arp: number;
  /** Spoken for by a stored configuration; `taken` of the answer says by which. */
  taken: number;
  /** Free, and too few of them side by side. */
  too_few_together: number;
  asked_to_skip: number;
}

export interface NextAddresses {
  prefix_id: string;
  cidr: string;
  addresses: string[];
  /** Fewer than asked for, because the block ran out. */
  exhausted: boolean;
  skipped: NextAddressSkipped;
  taken: Taken[];
  /** The widest gap, when they were to be side by side and none is wide enough. */
  widest: FreeRange | null;
  /** Devices whose configuration could not be asked: one may share a free address. */
  not_read: NotRead[];
  /** The ranges that are handed out, by the plan or by a server: none of them was offered. */
  handed_out: DhcpRange[];
  /** Networks with DHCP whose range nobody knows: a free address may be handed out. */
  dhcp_not_read: DhcpServed[];
  /** What the answer rests on. Show it: "not seen" is not "free". */
  basis: string;
  /** When the newest sighting in the block was collected; null = there is none. */
  seen_until: number | null;
}

/** `ipam.address.save` params. Result: {@link SavedAddress}. */
export interface AddressInput {
  ip: string;
  /** Taken from the containing prefix when left out. */
  prefix_id?: string;
  /** `active`, `reserved` or `dhcp`; the other three are findings and are refused. */
  status?: Status;
  hostname?: string;
  description?: string;
  /** Whom the person says the address belongs to. */
  device_id?: string;
  interface?: string;
  mac?: string;
  tags?: string[];
  /** `""` (production) or `lab:<lab id>`; from the prefix when left out. */
  scope?: string;
}

export interface SavedAddress {
  address: Address;
  created: boolean;
  warnings: string[];
}

/** `ipam.address.delete` and `ipam.address.get` params. */
export interface AddressKeyParams {
  ip: string;
  /** Default `""` (production). */
  scope?: string;
}

/** Result of `ipam.address.delete`. The sightings stay. */
export interface DeletedAddress {
  deleted: boolean;
  ip: string;
  /** Sightings left behind, which is why the address may still be listed. */
  observations_left: number;
}

/** Result of `ipam.address.get`. */
export interface AddressDetail {
  address: Address;
  prefix: PrefixRow | null;
  /** The conflicts this address is in, those that were put aside among them. */
  conflicts: Conflict[];
  /** The DHCP pools that hand it out: "the DHCP pool STAFF on DS1". */
  handed_out_by: string[];
}

/** `ipam.address.history` params. Result: {@link AddressHistory}. */
export interface HistoryParams {
  address: string;
  scope?: string;
  /** "Who had it at that moment?", in milliseconds. */
  at?: number;
  /** Holders listed, newest first. Default 50, at most 500. */
  limit?: number;
}

/** What can be said about one moment. */
export type MomentState = 'held' | 'changing' | 'nobody' | 'nobody_looking' | 'not_kept';

export interface Moment {
  at: number;
  /**
   * `held`: somebody had it. `changing`: the readings before and after say
   * different things, also when one of them showed nobody. `nobody`: tables
   * were read, and none showed anybody. `nobody_looking`: no table that shows
   * it was read then. `not_kept`: from before anything was kept, or so long
   * ago that a phone with a made-up MAC would be struck off by now.
   */
  state: MomentState;
  /** Who had it; for `changing`, who had it in the reading before, or nobody. */
  holders: Holder[];
  /** The last one known before that moment, and the first one after it. */
  before: Holder | null;
  after: Holder | null;
  /** The readings on both sides of a gap. */
  read_before: number | null;
  read_after: number | null;
  /** One sentence without a time in it. */
  detail: string;
}

/** A device whose table shows an address, and when that table was read. */
export interface ReadBy {
  device_id: string;
  device: string;
  first: number;
  last: number;
  readings: number;
}

export interface AddressHistory {
  ip: string;
  scope: string;
  lab: LabName | null;
  prefix_id: string | null;
  cidr: string | null;
  /** Newest first; `total` of them before the list was cut. */
  holders: Holder[];
  total: number;
  /** In use from then until then, by nobody an older version could name. */
  before: { from: number; to: number; device_id: string; device: string } | null;
  /** Since when it is kept who had it; null = no table that shows it was ever read. */
  kept_since: number | null;
  keep_days: number;
  /**
   * Before this, a device that made up its MAC and was there for less than a
   * day is struck off and missing here. null = nobody is missing.
   */
  private_kept_since: number | null;
  keep_private_days: number;
  read_by: ReadBy[];
  at: Moment | null;
}

/**
 * `ipam.address.reserve` params. Result: {@link ReservedAddresses}. Without
 * `ip` the first free address is taken; an address already recorded, in use or
 * taken is a `conflict` error naming who has it.
 */
export interface ReserveParams {
  prefix_id: string;
  ip?: string;
  /** How many, side by side: all of them or none. Default 1. */
  count?: number;
  /** Several are called `<hostname>-1`, `<hostname>-2`, … */
  hostname?: string;
  description?: string;
}

export interface ReservedAddresses extends SavedAddress {
  /** All of them; `address` is the first. */
  addresses: Address[];
}

/** `ipam.search` params. Result: {@link SearchResult}. */
export interface SearchParams {
  /** An address, part of one, a MAC in any notation, a name, a tag. */
  query: string;
  /** Default 200. */
  limit?: number;
}

export interface SearchResult {
  /** Prefixes that match, plus the one containing a typed address. */
  prefixes: PrefixRow[];
  addresses: Address[];
  vlans: VlanRow[];
}

// --------------------------------------------- reconciliation: the methods

/**
 * `ipam.sync` params, and those of `ipam.reread`.
 *
 * `ipam.sync` works through the tables that were collected before and reads no
 * device: {@link SyncResult} says how old they are. `ipam.reread` asks the
 * devices first; it is a job, and its result is a {@link Reread}.
 */
export interface SyncParams {
  /** Empty = every device. */
  device_ids?: string[];
}

export interface SyncResult {
  at: number;
  /** Why the clock is not believed, when it is not: nothing was added to the history then. */
  clock?: ClockDoubt;
  /** Tables that had not been worked through before; 0 = nothing here is news. */
  tables_new: number;
  /** When the oldest and the newest of the tables were read from their devices. */
  oldest_table: number | null;
  newest_table: number | null;
  /** Prefixes created because an address was seen inside them (`discovered`). */
  prefixes_added: number;
  prefixes_refreshed: number;
  /** Observations gone through. */
  addresses_updated: number;
  /** Addresses that have another holder than in the reading before. */
  addresses_changed_hands: number;
  /** ARP sightings forgotten because nothing refreshed them in time. */
  addresses_aged_out: number;
  /** Interface addresses that are no longer configured anywhere. */
  addresses_withdrawn: number;
  /** Distinct VLANs seen. A sync writes no VLAN records. */
  vlans_updated: number;
  /** Addresses left out on purpose: link-local, loopback, unspecified, and those of groups. */
  skipped_addresses: number;
  devices: DeviceCoverage[];
  conflicts: Conflict[];
}

/** One device, and why it is on the list. */
export interface RereadOutcome {
  device_id: string;
  device: string;
  reason: string;
}

/** The result of the job `ipam.reread` starts. */
export interface Reread {
  /** Devices that were asked: `answered` and `not_answered` together. */
  asked: number;
  answered: number;
  /** Of those that answered, the ones with a table missing from the answer. */
  partly: RereadOutcome[];
  not_answered: RereadOutcome[];
  /** Never asked, because there was nothing to ask or nobody to answer. */
  not_asked: RereadOutcome[];
  /** What the new tables changed. */
  sync: {
    prefixes_added: number;
    addresses_updated: number;
    addresses_changed_hands: number;
    addresses_withdrawn: number;
    addresses_aged_out: number;
    conflicts: number;
  };
}

/** `ipam.conflicts` params. Result: {@link Conflict}[]. */
export interface ConflictsParams {
  /** Those somebody has put aside as well. */
  include_dismissed?: boolean;
}

/** `ipam.conflict.dismiss` params. Result: {@link Conflict}. */
export interface DismissConflictParams {
  id: string;
  /** For good when it is left out. */
  days?: number;
  note?: string;
  by?: string;
}

/** `ipam.reconcile` params. Result: {@link Reconciliation}. Writes nothing. */
export interface ReconcileParams {
  site?: string;
}

/** What was looked at. Without it, "nothing answered" is an opinion. */
export interface Coverage {
  devices_total: number;
  devices_with_addresses: number;
  devices_never_collected: number;
  oldest_collection: number | null;
  newest_collection: number | null;
  devices: DeviceCoverage[];
}

/** An address the network shows and nobody wrote down. */
export interface Undocumented {
  ip: string;
  scope: string;
  prefix_id: string | null;
  prefix: string | null;
  /** False when even the prefix it falls in is only `discovered`. */
  prefix_documented: boolean;
  observations: Observation[];
  summary: string;
}

/** An address somebody wrote down that the network has never shown. */
export interface Unobserved {
  ip: string;
  scope: string;
  prefix_id: string | null;
  prefix: string | null;
  hostname: string;
  status: Status;
  documented_at: number;
  /** null = never seen at all. */
  last_seen: number | null;
  /** Whether anything that could have seen it was ever collected. */
  had_coverage: boolean;
  summary: string;
}

/** A record and the network disagreeing about one address. */
export interface Mismatch {
  ip: string;
  scope: string;
  field: string;
  documented: string;
  observed: string;
  /** The names of the two devices, where `field` is `device`. */
  documented_name?: string;
  observed_name?: string;
  device_id: string;
  device: string;
  interface: string;
  collected_at: number;
}

/** An interface whose mask is not the length of the prefix it sits in. */
export interface MaskMismatch {
  ip: string;
  prefix_id: string;
  prefix: string;
  prefix_len: number;
  configured_len: number;
  device_id: string;
  device: string;
  interface: string;
  collected_at: number;
}

export interface PrefixNote {
  id: string;
  cidr: string;
  site: string | null;
  detail: string;
}

export interface Reconciliation {
  at: number;
  coverage: Coverage;
  /** Configured on a device, missing from the plan. */
  undocumented: Undocumented[];
  /** In the plan, never seen on the network. */
  unobserved: Unobserved[];
  mismatches: Mismatch[];
  mask_mismatches: MaskMismatch[];
  /** Prefixes that exist only because something was seen inside them. */
  prefixes_not_documented: PrefixNote[];
  /** Documented prefixes nothing has ever been seen in. */
  prefixes_without_evidence: PrefixNote[];
  conflicts: Conflict[];
  /** Any list that hit its cap (500 rows). */
  truncated: string[];
  /** What this report will not decide, and why. Worth showing. */
  refused: string[];
}

/**
 * `ipam.learn` params. Result: {@link LearnPlan}. The one call that turns
 * evidence into records — and it previews unless `dry_run` is `false`.
 */
export interface LearnParams {
  device_ids?: string[];
  /** Default `true`: nothing is written. */
  dry_run?: boolean;
  /** Also learn the hosts that answered in ARP. Default `false`. */
  include_arp?: boolean;
}

export interface LearnPrefix {
  cidr: string;
  site: string | null;
  from: Sighting[];
  /** `create` or `exists`. */
  action: string;
  id: string | null;
}

export interface LearnAddress {
  ip: string;
  scope: string;
  prefix: string | null;
  device_id: string;
  device: string;
  interface: string;
  kind: ObservationKind;
  mac: string | null;
  collected_at: number;
  /** `create`, `exists` or `skip`. */
  action: string;
  reason: string | null;
}

export interface LearnVlan {
  vid: number;
  name: string;
  site: string | null;
  devices: string[];
  action: string;
}

export interface LearnPlan {
  /** True when nothing was written, which is the default. */
  dry_run: boolean;
  prefixes: LearnPrefix[];
  addresses: LearnAddress[];
  vlans: LearnVlan[];
  created_prefixes: number;
  created_addresses: number;
  created_vlans: number;
  coverage: Coverage;
  notes: string[];
}

// ------------------------------------------------- VLANs, import, summary

/** `ipam.vlans` params. Result: {@link VlanRow}[]. */
export interface VlansParams {
  site?: string;
  query?: string;
}

/** `ipam.vlan.save` params. Result: {@link VlanRow}. */
export interface VlanInput {
  /** Absent creates. */
  id?: string;
  vid?: number;
  name?: string;
  site?: string;
  description?: string;
  prefix_ids?: string[];
}

/** Result of `ipam.vlan.delete` (`{id}`). */
export interface DeletedVlan {
  deleted: boolean;
  vid: number;
}

/** `ipam.import` params. Result: {@link ImportResult}. */
export interface ImportParams {
  /** `csv`. */
  format?: string;
  kind: 'prefixes' | 'addresses' | 'vlans';
  text: string;
  /** Default `true`: a preview, nothing written. */
  dry_run?: boolean;
}

export interface ImportRow {
  /** The line of the CSV, counting the header. */
  line: number;
  /** `new`, `update` or `invalid`. */
  status: string;
  problem: string | null;
  /** The parsed row, for the preview table. */
  value: unknown;
}

export interface ImportResult {
  kind: string;
  dry_run: boolean;
  rows: ImportRow[];
  new: number;
  update: number;
  invalid: number;
  created: number;
  updated: number;
}

/** `ipam.export` params. Result: `{kind, format, text}`. */
export interface ExportParams {
  kind: 'prefixes' | 'addresses' | 'vlans';
  /** `csv`. */
  format?: string;
  /** Add the addresses only the network knows about, labelled as such. */
  include_observed?: boolean;
}

export interface ExportResult {
  kind: string;
  format: string;
  text: string;
}

export interface Utilisation {
  prefix: string;
  prefix_id: string;
  util_pct: number;
  util_known: boolean;
  used: number;
  usable_text: string;
}

/** Result of `ipam.summary` (no params). */
export interface Summary {
  prefixes: number;
  /** Of those, the ones nobody has documented. */
  prefixes_discovered: number;
  /** Address *records*. */
  addresses: number;
  /** Sightings: a different number and a different thing. */
  observations: number;
  vlans: number;
  /** The ten fullest prefixes. */
  utilisation: Utilisation[];
  /** Those somebody has put aside are not among them. */
  conflicts: number;
  conflicts_dismissed: number;
  /** When the oldest and the newest of the tables behind all this were read. */
  oldest_table: number | null;
  newest_table: number | null;
  /** Everything above is only as complete as this. */
  devices_never_collected: number;
  devices_total: number;
  /** Why the clock of the computer Nocturne runs on is not believed, when it is not. */
  clock?: ClockDoubt;
  /** What was moved because somebody said the clock is right, while it can be taken back. */
  clock_moved?: ClockMoved;
}

/**
 * The clock says a time before this version was made, or more than a day
 * before the newest reading on record. Nothing is added to the history, moved
 * in it or struck off until it is right.
 */
export interface ClockDoubt {
  /** The time it says it is. */
  says: number;
  /** The newest reading on record; null when there is none. */
  on_record: number | null;
  /** The clock may be right and the later times wrong: `ipam.clock.confirm` says so. */
  can_confirm: boolean;
  /** One sentence, with both days in it. */
  detail: string;
}

/** The later times on record were moved to before `at`, as far apart as they were. */
export interface ClockMoved {
  at: number;
  /** How far back the newest of it went. */
  by_ms: number;
  /** Stays whose times changed, and runs of readings. */
  holders: number;
  readings: number;
  detail: string;
}

// ---------------------------------------------------------------- methods

/**
 * Every method of this feature, with its parameter and result types.
 *
 * | Method | Params | Result |
 * |---|---|---|
 * | `ipam.prefixes` | {@link PrefixesParams} | {@link PrefixRow}[] |
 * | `ipam.prefix.get` | {@link GetPrefixParams} | {@link PrefixDetail} |
 * | `ipam.prefix.save` | {@link PrefixInput} | {@link SavedPrefix} |
 * | `ipam.prefix.delete` | `{id: string}` | {@link DeletedPrefix} |
 * | `ipam.prefix.split` | {@link SplitParams} | {@link SplitResult} |
 * | `ipam.next_prefix` | {@link NextPrefixParams} | {@link NextPrefix} |
 * | `ipam.next_address` | {@link NextAddressParams} | {@link NextAddresses} |
 * | `ipam.address.save` | {@link AddressInput} | {@link SavedAddress} |
 * | `ipam.address.delete` | {@link AddressKeyParams} | {@link DeletedAddress} |
 * | `ipam.address.get` | {@link AddressKeyParams} | {@link AddressDetail} |
 * | `ipam.address.history` | {@link HistoryParams} | {@link AddressHistory} |
 * | `ipam.address.reserve` | {@link ReserveParams} | {@link ReservedAddresses} |
 * | `ipam.search` | {@link SearchParams} | {@link SearchResult} |
 * | `ipam.sync` | {@link SyncParams} | {@link SyncResult} |
 * | `ipam.reread` | {@link SyncParams} | `{job_id}`, whose result is a {@link Reread} |
 * | `ipam.reconcile` | {@link ReconcileParams} | {@link Reconciliation} |
 * | `ipam.learn` | {@link LearnParams} | {@link LearnPlan} |
 * | `ipam.conflicts` | {@link ConflictsParams} | {@link Conflict}[] |
 * | `ipam.conflict.dismiss` | {@link DismissConflictParams} | {@link Conflict} |
 * | `ipam.conflict.reopen` | `{id: string}` | `{reopened: boolean}` |
 * | `ipam.clock.confirm` | | {@link ClockMoved} |
 * | `ipam.clock.undo` | | {@link ClockMoved} |
 * | `ipam.vlans` | {@link VlansParams} | {@link VlanRow}[] |
 * | `ipam.vlan.save` | {@link VlanInput} | {@link VlanRow} |
 * | `ipam.vlan.delete` | `{id: string}` | {@link DeletedVlan} |
 * | `ipam.import` | {@link ImportParams} | {@link ImportResult} |
 * | `ipam.export` | {@link ExportParams} | {@link ExportResult} |
 * | `ipam.summary` | — | {@link Summary} |
 *
 * The one event: `ipam.changed` with {@link IpamChanged}. It arrives after a
 * save, a delete, an import, a learn, a conflict that is put aside, a lab that
 * goes, a configuration that takes other addresses, and after the debounced
 * sync that follows `collect.updated`.
 */
export interface IpamChanged {
  /** Some of `prefixes`, `addresses`, `vlans`, `conflicts`. */
  kinds: string[];
}
