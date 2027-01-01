/**
 * The core RPC surface (`nocturne-app`): the device inventory, credentials,
 * device-type profiles, settings, the vault, known SSH host keys, jobs,
 * collected device data and the audit trail.
 *
 * These types mirror the backend's parameter and result structs exactly —
 * field names are the backend's (`snake_case`), optional fields are `?`, and
 * every timestamp is milliseconds since the Unix epoch. Backend source:
 * `crates/nocturne-app/src/{inventory,model,connect,collect,credentials,
 * profiles,settings,system,jobs}.rs`, plus the vendor-neutral model in
 * `crates/nocturne-drivers/src/{model,profile,collect}.rs` and
 * `crates/nocturne-transport/src/connection.rs`.
 *
 * Each RPC method is documented as `method` {@link Params} → {@link Result}.
 * A result written as `null` is a real `null` from the backend, which always
 * means "there is nothing", never "zero".
 */

// ------------------------------------------------------------------ devices

/** How the CLI of a device is reached. */
export type Transport = 'ssh' | 'telnet' | 'serial' | 'sim' | 'none';

/** The node of a lab a simulated device stands for. */
export interface LabRef {
  lab_id: string;
  /** Node name inside the lab. */
  node: string;
}

/** How a device is monitored. */
export interface MonitorSpec {
  enabled: boolean;
  /** Reachability and latency by ICMP echo. */
  icmp: boolean;
  /** Interface counters and health over SNMP. */
  snmp: boolean;
  /** Credential holding the SNMP community / v3 user; defaults to the device credential. */
  snmp_credential_id?: string | null;
  snmp_port?: number | null;
  /** Seconds between polls (5…86400). */
  interval_s: number;
}

/** A device under management. */
export interface Device {
  id: string;
  /** Display name; unique, case-insensitively. */
  name: string;
  /** Hostname or IP address (or the serial port for `serial`). */
  address: string;
  /** Device profile id (`cisco_ios`, …). Empty = detect on first connection. */
  profile: string;
  transport: Transport;
  /** TCP port (or baud rate for serial); `null` = the transport's default. */
  port?: number | null;
  credential_id?: string | null;
  /** Reach this device through another one (SSH jump host). */
  jump_device_id?: string | null;
  site: string;
  /** `core`, `distribution`, `access`, `edge`, `firewall`, … (free text, lower-cased). */
  role: string;
  tags: string[];
  notes: string;
  monitor: MonitorSpec;
  /** Set for simulated devices. */
  lab?: LabRef | null;
  /** Never changed by automation or the AI without an explicit human approval. */
  protected: boolean;
  created_at: number;
  updated_at: number;
}

/** Facts a device reported about itself (`nocturne_drivers::model::Facts`). */
export interface Facts {
  hostname: string;
  vendor: string;
  model: string;
  /** Operating system family: `IOS-XE`, `RouterOS`, `Junos`. */
  os: string;
  os_version: string;
  serial: string;
  uptime_s?: number | null;
  /** Anything else worth keeping (image file, config register, stack members…). */
  extra: Record<string, string>;
}

/** What Nocturne knows about a device, updated by monitoring and collection. */
export interface DeviceState {
  device_id: string;
  /** `null` until the first check, and while this machine cannot ask the device — not "down". */
  reachable?: boolean | null;
  rtt_ms?: number | null;
  last_seen?: number | null;
  last_checked?: number | null;
  last_error?: string | null;
  facts?: Facts | null;
  facts_at?: number | null;
  /** Profile chosen by auto-detection when the device's own is empty. */
  detected_profile?: string | null;
}

/**
 * A device together with its state, as lists return it. The backend flattens
 * the device, so its fields sit at the top level next to `state`.
 */
export interface DeviceRow extends Device {
  state: DeviceState;
}

/** Fields the UI may set. Absent = leave unchanged (update) or default (create). */
export interface DeviceInput {
  name?: string;
  address?: string;
  profile?: string;
  transport?: Transport;
  /** `0` clears the port back to the transport's default. */
  port?: number;
  /** An empty string clears the credential. */
  credential_id?: string;
  jump_device_id?: string;
  site?: string;
  role?: string;
  tags?: string[];
  notes?: string;
  monitor?: MonitorSpec;
  lab?: LabRef;
  protected?: boolean;
}

export interface DeviceFilter {
  /** Free text over name, address, site, role, tags, profile, model and serial. */
  query?: string;
  site?: string;
  role?: string;
  tag?: string;
  profile?: string;
  /** `up`, `down` or `unknown`. */
  status?: string;
  /** `true` only lab devices, `false` only real ones. */
  lab?: boolean;
}

/** `devices.list` {@link DeviceFilter} → {@link DeviceRow}[] (natural order by name) */

export interface DeviceIdParams {
  /** An id; the backend also accepts a device's name or address. */
  id: string;
}

/** `devices.get` {@link DeviceIdParams} → {@link DeviceRow} */

/** `devices.create` {@link DeviceInput} → {@link DeviceRow} */

export interface DeviceUpdateParams extends DeviceInput {
  id: string;
}

/** `devices.update` {@link DeviceUpdateParams} → {@link DeviceRow} */

export interface DeviceIdsParams {
  ids: string[];
}

/** How many records an operation touched. */
export interface CountResult {
  count: number;
}

/** `devices.delete` {@link DeviceIdsParams} → {@link CountResult} */

/** A change applied to every selected device at once. */
export interface BulkPatch {
  site?: string;
  role?: string;
  profile?: string;
  credential_id?: string;
  protected?: boolean;
  monitor_enabled?: boolean;
  add_tags?: string[];
  remove_tags?: string[];
}

export interface DeviceBulkUpdateParams extends BulkPatch {
  ids: string[];
}

/** `devices.bulk_update` {@link DeviceBulkUpdateParams} → {@link CountResult} */

/** A facet value and how many devices carry it. */
export type FacetCount = [value: string, count: number];

/** Counts per site, role, tag and profile, for the filter chips. */
export interface Facets {
  total: number;
  lab: number;
  sites: FacetCount[];
  roles: FacetCount[];
  tags: FacetCount[];
  profiles: FacetCount[];
}

/** `devices.facets` (no params) → {@link Facets} */

// ------------------------------------------------------------ import/export

/** What an import file is written in. `auto` (or absent) detects it. */
export type ImportFormat = 'auto' | 'csv' | 'ssh_config' | 'ansible';

/** What a row of an import will do when committed. */
export type ImportRowStatus = 'new' | 'update' | 'invalid';

/** One device parsed from an import, before it is committed. */
export interface ImportRow {
  input: DeviceInput;
  /** Name of the credential to attach, resolved at commit time. */
  credential_name?: string | null;
  status: ImportRowStatus;
  /** Why the row is invalid. */
  problem?: string | null;
}

export interface ImportPreview {
  /** The format that was used, detected when `auto` was asked for. */
  format: string;
  rows: ImportRow[];
  new: number;
  update: number;
  invalid: number;
}

export interface ImportParams {
  /** Empty or `auto` detects the format. */
  format?: ImportFormat | string;
  text: string;
  /** Apply rows whose device already exists; otherwise they are skipped. */
  update_existing?: boolean;
}

/** `devices.import_preview` {@link ImportParams} → {@link ImportPreview} (changes nothing) */

export interface ImportResult {
  created: number;
  updated: number;
  /** One sentence per row that was not imported, and why. */
  skipped: string[];
}

/** `devices.import` {@link ImportParams} → {@link ImportResult} */

export interface ExportParams {
  /** `csv` or `ansible`. Lab devices are never exported. */
  format: 'csv' | 'ansible' | string;
  /** Only these devices; absent exports all of them. */
  ids?: string[];
}

export interface ExportResult {
  text: string;
}

/** `devices.export` {@link ExportParams} → {@link ExportResult} */

// ---------------------------------------------------- connecting and testing

/** How a session reaches the far end (`nocturne_transport::TransportKind`). */
export type TransportKind = 'ssh' | 'telnet' | 'serial' | 'local' | 'sim';

/** What the transport negotiated. */
export interface ConnectionInfo {
  kind?: TransportKind | null;
  /** `10.0.0.1:22`, `COM3`, `lab:R1`. */
  peer: string;
  /**
   * Nocturne's own end of the TCP connection it opened to the device
   * (`192.0.2.10:51234`, `[2001:db8::10]:51234`): the address the device sees
   * the session come from, unless something on the way translates it.
   * `null` where no socket of Nocturne's reaches the device (through a jump
   * host, over a serial line, in a local shell, in a simulated session whose
   * lab does not name its addresses) and where the operating system would
   * not say; absent from an answer of a build that predates it. Both mean
   * "not known".
   */
  local_addr?: string | null;
  /**
   * The device's end of that same connection, in the same form: the address
   * `peer` was resolved to and reached (`peer` stays what was asked for, so a
   * host name stays a name). `null` or absent in the same cases as `local_addr`.
   */
  peer_addr?: string | null;
  /** The SSH identification string, then the pre-authentication banner. */
  server_banner?: string | null;
  kex?: string | null;
  cipher?: string | null;
  /** `null` when the cipher authenticates itself (AEAD). */
  mac?: string | null;
  host_key_algorithm?: string | null;
  /** `SHA256:…` */
  host_key_fingerprint?: string | null;
  /** The session was negotiated only thanks to the legacy algorithm set. */
  legacy_crypto: boolean;
  /** Jump hosts traversed, first hop first. */
  via: string[];
}

/** How a device type was worked out. */
export type DetectMethod = 'snmp' | 'banner' | 'probe';

/** Which device type a live session turned out to be, and on what evidence. */
export interface Detection {
  profile_id: string;
  method: DetectMethod;
  /** The text that matched, trimmed to about 200 characters. */
  evidence: string;
}

/**
 * An error as the backend reports it inside a result (not as a failed call).
 *
 * For `code: "host_key"` the `details` are a {@link HostKeyEvent}: both
 * fingerprints, so the interface can show them and offer to trust the new key
 * without having listened for the event.
 */
export interface AppErrorBody {
  /** Stable machine string: `not_found`, `invalid`, `auth`, `host_key`, `unreachable`, … */
  code: string;
  message: string;
  details?: unknown;
}

/** How far "Test connection" got before it failed. */
export type TestStage = 'connect' | 'login';

/** The outcome of "Test connection". A failed test is a successful call. */
export interface ConnectionTest {
  ok: boolean;
  /** `connect` or `login`; absent when the test succeeded. */
  failed_at?: TestStage | null;
  error?: AppErrorBody | null;
  elapsed_ms: number;
  info?: ConnectionInfo | null;
  /** The name the device calls itself at its prompt. */
  hostname?: string | null;
  /** The device type the session ended up bound to. */
  profile?: string | null;
  /** The device type was worked out during this test rather than configured. */
  profile_detected: boolean;
  detection?: Detection | null;
  /** Plain sentences: legacy crypto, a profile that only half fits, … */
  warnings: string[];
}

/** `devices.test` {@link DeviceIdParams} → {@link ConnectionTest} */

/** One command and what the device printed back. */
export interface CommandOutput {
  command: string;
  output: string;
  /** The line that matched one of the platform's error patterns, if any. */
  error?: string | null;
  elapsed_ms: number;
}

export interface DeviceExecParams {
  id: string;
  /** Read-only commands only; at most 50. The whole batch is refused up front. */
  commands?: string[];
  /** Convenience for a single command. */
  command?: string;
}

export interface DeviceExecResult {
  outputs: CommandOutput[];
}

/** `devices.exec` {@link DeviceExecParams} → {@link DeviceExecResult} */

// ---------------------------------------------------------------- host keys

/** An SSH host key Nocturne has accepted. */
export interface KnownHost {
  host: string;
  port: number;
  algorithm: string;
  /** `SHA256:…` */
  fingerprint: string;
  /** The public key in OpenSSH format. */
  openssh: string;
  first_seen: number;
  last_seen: number;
}

/** `hostkeys.list` (no params) → {@link KnownHost}[] (by host, then port) */

export interface HostKeyRef {
  host: string;
  /** 22 when left out. */
  port?: number;
}

export interface HostKeyForgetResult {
  removed: boolean;
}

/** `hostkeys.forget` {@link HostKeyRef} → {@link HostKeyForgetResult} */

export interface HostKeyTrustParams extends HostKeyRef {
  algorithm: string;
  /** Must be in the `SHA256:…` form. */
  fingerprint: string;
  openssh?: string;
}

/** `hostkeys.trust` {@link HostKeyTrustParams} → {@link KnownHost} */

/** The key a host showed, in every form a device may print its own. */
export interface PresentedHostKey {
  algorithm: string;
  /** `SHA256:…` */
  fingerprint: string;
  /** The older fingerprint, `aa:bb:…`: some switches print no other. */
  md5?: string;
  /** `<algorithm> <base64>`: the key itself, which is all IOS prints. */
  openssh: string;
}

/** Payload of the `connect.host_key_changed` and `connect.host_key_unknown` events. */
export interface HostKeyEvent {
  host: string;
  port: number;
  /** Absent on `connect.host_key_unknown`: there was nothing to compare with. */
  known?: {
    algorithm: string;
    fingerprint: string;
    first_seen: number;
  };
  presented: PresentedHostKey;
  /**
   * `true` when the connection went ahead all the same, because host key
   * checking is switched off: there is nothing left to decide.
   */
  accepted?: boolean;
}

/** An inventory device reached at the address a key was refused at. */
export interface HostKeyOwner {
  id: string;
  name: string;
  /** The command that prints the key on the device itself, where its type names one. Text to copy; Nocturne does not send it. */
  command?: string;
}

/** A host key that was refused, until somebody has decided about it. */
export interface RefusedHostKey extends Omit<HostKeyEvent, 'accepted'> {
  /** When this key was first refused here. */
  since: number;
  /** When it was refused last: a poll meets it again every minute. */
  at: number;
  /** More than one where devices share an address, none where no device has it. */
  devices: HostKeyOwner[];
}

/** `hostkeys.refused` (no params) → {@link RefusedHostKey}[], the newest first. Not kept across a restart. */

/** Payload of `hostkeys.changed`: what is trusted or refused for this host is not what it was. */
export interface HostKeysChangedEvent {
  host: string;
  port: number;
  /** Somebody trusted or forgot a key. Otherwise the host shows the right one again. */
  decided: boolean;
}

// -------------------------------------------------------- collected data

/** The kinds of structured data a profile can collect. */
export type Kind =
  | 'facts'
  | 'interfaces'
  | 'neighbors'
  | 'vlans'
  | 'mac_table'
  | 'arp'
  | 'routes'
  | 'health'
  | 'inventory'
  | 'poe'
  | 'poe_budget';

/**
 * The kinds a device's page shows, in the backend's order. A profile may
 * collect others, which have screens of their own (`qos`, `radio`).
 */
export const KINDS: readonly Kind[] = [
  'facts',
  'interfaces',
  'neighbors',
  'vlans',
  'mac_table',
  'arp',
  'routes',
  'health',
  'inventory',
  'poe',
  'poe_budget',
];

/** Interface counters, exactly as the device reports them. */
export interface Counters {
  in_octets?: number | null;
  out_octets?: number | null;
  in_packets?: number | null;
  out_packets?: number | null;
  in_errors?: number | null;
  out_errors?: number | null;
  in_discards?: number | null;
  out_discards?: number | null;
  crc?: number | null;
  /** Rates as the device computes them (often a 5-minute average). */
  in_rate_bps?: number | null;
  out_rate_bps?: number | null;
}

/** A row of `interfaces`. */
export interface Interface {
  name: string;
  description: string;
  admin_up?: boolean | null;
  oper_up?: boolean | null;
  speed_bps?: number | null;
  duplex: string;
  mtu?: number | null;
  mac: string;
  /** Addresses in CIDR form, e.g. `10.0.0.1/24`. */
  ipv4: string[];
  ipv6: string[];
  /** `access`, `trunk`, `routed`, or empty when unknown. */
  mode: string;
  /** Access VLAN, or the native VLAN on a trunk. */
  vlan?: number | null;
  /** Hardware or media type as the device reports it. */
  kind: string;
  counters: Counters;
}

/** A row of `neighbors`. */
export interface Neighbor {
  local_interface: string;
  /** What it calls itself, or its `chassis` when it gives no name. */
  device: string;
  /**
   * LLDP's chassis id, a MAC address where it is one. Empty when the listing
   * does not carry it; absent from a row stored before there was one.
   */
  chassis?: string;
  remote_interface: string;
  platform: string;
  address: string;
  /** `cdp`, `lldp`, `mndp`, … */
  protocol: string;
  capabilities: string;
}

/** A row of `vlans`. */
export interface Vlan {
  id?: number | null;
  name: string;
  status: string;
  interfaces: string[];
}

/** A row of `mac_table`. */
export interface MacEntry {
  vlan?: number | null;
  mac: string;
  interface: string;
  /** `dynamic`, `static`, … */
  kind: string;
}

/** A row of `arp`. */
export interface ArpEntry {
  ip: string;
  mac: string;
  interface: string;
  age: string;
}

/** A row of `routes`. */
export interface Route {
  /** Destination in CIDR form. */
  prefix: string;
  /** `connected`, `static`, `ospf`, `bgp`, … as the device labels it. */
  protocol: string;
  next_hop: string;
  interface: string;
  distance?: number | null;
  metric?: number | null;
  vrf: string;
}

/** The single row of `health`. */
export interface Health {
  cpu_pct?: number | null;
  memory_used?: number | null;
  memory_total?: number | null;
  temperature_c?: number | null;
  uptime_s?: number | null;
}

/**
 * A row of `radio`: one radio interface. Only `interface`, `stack` and `role`
 * are always there; anything else absent was not given by the read, and is
 * never "no" (`virtual_of: 'none'` is a "no") and never zero.
 */
export interface Radio {
  interface: string;
  /** The factory name the configuration export addresses the radio by. */
  default_name?: string | null;
  /** Which of the platform's radio stacks produced the row: `wireless`, `wifi`, `w60g`. */
  stack: string;
  /** `other`: a mode that is neither, such as a sniffer or an alignment mode. */
  role: 'master' | 'slave' | 'other';
  /** The platform's own word for the mode. */
  mode?: string | null;
  /** The master can serve one station only. Absent is read as "many". */
  single_peer?: boolean | null;
  /** The physical radio a virtual interface sits on; `none` for a physical one. */
  virtual_of?: string | null;
  enabled?: boolean | null;
  mac?: string | null;
  /** A slave: the master it says it is connected to. */
  bssid?: string | null;
  ssid?: string | null;
  /** What the peer sees this radio as. */
  name?: string | null;
  /** `802.11`, `nv2`, `nstreme`. */
  protocol?: string | null;
  band?: string | null;
  /** The platform's live status word. */
  state?: string | null;
  /** `state` is one of the profile's radar-wait words. */
  radar_wait?: boolean | null;
  /** The control frequency in use now. */
  frequency_mhz?: number | null;
  /** The width of the whole channel. A slave has none of its own. */
  width_mhz?: number | null;
  /** The centre of the channel minus the control frequency. */
  offset_mhz?: number | null;
  /** As written: a number, `auto`, a channel name. */
  configured_frequency?: string | null;
  configured_width?: string | null;
  /** A slave's list of places to look, as written (`default,5560`). */
  scan_list?: string | null;
  /** The plain frequencies in it, MHz, comma separated. */
  scan_numbers?: string | null;
  /** The entries that are not plain frequencies: what they cover is not known. */
  scan_opaque?: string | null;
  /** The list the device says it will walk, where it prints one. */
  scan_effective?: string | null;
  country?: string | null;
  regulatory_mode?: string | null;
  installation?: string | null;
  tx_power_dbm?: number | null;
  /** On the working channel. */
  noise_floor_dbm?: number | null;
  peers?: number | null;
  /** A master is choosing its own channel. Always false for a slave. */
  auto_channel?: boolean | null;
  /** What else owns this radio's settings (`capsman`, `nv2-sync`); `none` when nothing does. */
  managed_by?: string | null;
}

/** A row of `radio_peers`: one peer registered on a radio interface. */
export interface RadioPeer {
  interface: string;
  peer_mac: string;
  peer_name?: string | null;
  /** What this end receives from the peer. */
  signal_dbm?: number | null;
  /** Per chain, `-61,-63`. */
  signal_chains?: string | null;
  /** What the peer says it receives from this end. */
  remote_signal_dbm?: number | null;
  noise_floor_dbm?: number | null;
  snr_db?: number | null;
  tx_rate_bps?: number | null;
  rx_rate_bps?: number | null;
  tx_mcs?: number | null;
  rx_mcs?: number | null;
  /** The platform's own link-quality figure; `quality_kind` says which. */
  tx_quality_pct?: number | null;
  rx_quality_pct?: number | null;
  /** `ccq`, where 100 is good, or `per`, an error rate, where 0 is good. */
  quality_kind?: string | null;
  tx_frames?: number | null;
  tx_retries?: number | null;
  /** Starts again when the link drops. */
  uptime_s?: number | null;
  distance_m?: number | null;
}

/** A row of `inventory`: one physical part. */
export interface InventoryItem {
  name: string;
  description: string;
  part_id: string;
  serial: string;
}

/**
 * A row of `poe`: a port that can give power over Ethernet. A port that
 * cannot has none. A figure the device does not give is absent, never zero:
 * "not measured" and "draws nothing" are two different ports.
 */
export interface PoePort {
  interface: string;
  /** Whether it may give power, as it is configured. */
  enabled?: boolean | null;
  /** Whether it is giving power now. */
  delivering?: boolean | null;
  /** The class of what it powers, 0 to 8; absent when it powers nothing. */
  class?: number | null;
  /** Watts drawn from it now, as the device measures them. */
  drawn_w?: number | null;
  /** Watts the device has set aside for it, which is usually more. */
  allotted_w?: number | null;
  /** The supply it is fed from: {@link PoeBudget.group}, or empty where the device does not say. */
  group: string;
  /**
   * Why it gives no power to something that wants some: `budget` (the supply
   * has none left), `overload`, `short_circuit`, or `fault` for anything
   * else. Empty when nothing is wrong or the device does not say.
   */
  fault: string;
  /**
   * The row of the standard SNMP table (`pethPsePortTable`) it was read from.
   * Absent when it was read from a command line or a maker's table alone.
   */
  row?: { group: number; port: number };
}

/** A row of `poe_budget`: one supply that ports are fed from. */
export interface PoeBudget {
  /** How its ports name it; empty for the one supply of a switch that gives it no name. */
  group: string;
  /** Watts it can give. Modules that share one pool each repeat it: do not add them up. */
  capacity_w?: number | null;
  /** Watts set aside for ports. The next device is refused when this reaches the capacity. */
  allotted_w?: number | null;
  /** Watts drawn, as the device measures them. */
  drawn_w?: number | null;
  /** `on`, `off`, `faulty`, or empty when the device does not say. */
  state: string;
}

/** The row type each kind stores. */
export interface KindRow {
  facts: Facts;
  interfaces: Interface;
  neighbors: Neighbor;
  vlans: Vlan;
  mac_table: MacEntry;
  arp: ArpEntry;
  routes: Route;
  health: Health;
  inventory: InventoryItem;
  poe: PoePort;
  poe_budget: PoeBudget;
}

/** One kind of data as last read from one device. */
export interface Stored<K extends Kind = Kind> {
  device_id: string;
  kind: K;
  collected_at: number;
  /** Where it came from: `cli`, `snmp`, `lab`, … */
  source: string;
  /** `facts` and `health` hold exactly one row; the others hold a table. */
  rows: KindRow[K][];
  /** Read by a profile that has not yet met a real device for this kind. Present only when `true`. */
  unverified?: true;
  /**
   * What the device has and could not be read into a row, one sentence each:
   * the rows are true and not all there are. Absent when nothing is missing.
   */
  missing?: string[];
  /**
   * What this read does not say and the one before it, made another way, did.
   * It is in `rows`, and older than they are. Interfaces and facts only;
   * absent when nothing was kept.
   */
  kept?: KeptColumn[];
}

/** One column of a {@link Stored} that is older than the rest of it. */
export interface KeptColumn {
  /** The column, by its name in the row. */
  field: string;
  source: string;
  at: number;
  /** The interfaces it was kept for; absent in the facts. */
  rows?: string[];
}

export interface CollectGetParams {
  id: string;
  kind: Kind;
  /** The generation before the latest, for "what changed since last time". */
  previous?: boolean;
}

/**
 * `collect.get` {@link CollectGetParams} → {@link Stored} | `null`
 *
 * `null` means this kind was never collected from this device. It is never an
 * empty table: a kind that could not be read is not stored at all.
 */

/** What has been collected from a device, without the rows. */
export interface KindStatus {
  kind: Kind;
  collected_at: number;
  source: string;
  rows: number;
  /** As on {@link Stored}. */
  unverified?: true;
  missing?: string[];
}

/** `collect.status` {@link DeviceIdParams} → {@link KindStatus}[] (only kinds that exist) */

/** Both optional: every failure there is, or those of one device or one kind. */
export interface CollectFailuresParams {
  id?: string;
  kind?: Kind;
}

/**
 * A kind that could not be read, kept until it can be. What was read before
 * stays stored, with its age.
 */
export interface CollectFailure {
  device_id: string;
  kind: Kind;
  /** How it was asked for: `cli`, `snmp` or `lab`. */
  source: string;
  /** The latest attempt. */
  at: number;
  /** The first of the attempts that have failed since the last that worked. */
  since: number;
  attempts: number;
  /** Why, in the words of the latest attempt. */
  message: string;
  /** When what is stored was read; `null` when the kind has never been read. */
  last_good_at: number | null;
}

/** `collect.failures` {@link CollectFailuresParams} → {@link CollectFailure}[] */

/**
 * A kind the device was asked for and does not have: neither a failure nor an
 * empty table. Kept until the kind is read after all.
 */
export interface CollectAbsence {
  device_id: string;
  kind: Kind;
  /** Who said so: `cli`, `snmp` or `lab`. */
  source: string;
  /** When it was last asked. */
  at: number;
  /** What exactly it does not have. */
  message: string;
  /** When the command line last had none to give, where the agent was asked after that. */
  nor_over_cli?: number;
  /**
   * The agent has none, and the command line might: the device's type reads it
   * there, there is a login, and nobody has looked there in vain.
   */
  over_cli: boolean;
}

/** `collect.absent` {@link CollectFailuresParams} → {@link CollectAbsence}[] */

export interface CollectRunParams {
  device_ids?: string[];
  /** Convenience for a single device. */
  id?: string;
  /** Empty or absent = everything each device's profile defines. */
  kinds?: Kind[];
  /** Who asked: `user` (default), `schedule`, `assistant`. */
  origin?: string;
}

/** A job that has been started. Follow it with `jobs.get` and `jobs.changed`. */
export interface JobStarted {
  job_id: string;
}

/** `collect.run` {@link CollectRunParams} → {@link JobStarted} */

/** Why a kind is missing from a collection. */
export type ProblemCode =
  /** The profile defines no steps for this kind: the device type cannot collect it. */
  | 'unsupported'
  /** No step that creates rows succeeded. */
  | 'failed'
  /** Some steps, rows or fields could not be collected or mapped. */
  | 'partial';

export interface Problem {
  kind: Kind;
  code: ProblemCode;
  message: string;
}

/** One command a collection ran. */
export interface StepReport {
  kind: Kind;
  command: string;
  ok: boolean;
  /** Rows this step contributed after filtering. */
  rows: number;
  error?: string | null;
  elapsed_ms: number;
  /** An optional step that failed, or one that had nothing to add. */
  skipped: boolean;
}

/** The outcome of collecting from one device, inside a `collect.run` job result. */
export interface CollectDeviceOutcome {
  device_id: string;
  name: string;
  collected: Kind[];
  problems: Problem[];
  /** Set when nothing came back: not reached, not logged in to, or not one of the reads worked. */
  error?: string | null;
}

/** The `result` of a finished `collect.run` job. */
export interface CollectRunResult {
  devices: CollectDeviceOutcome[];
  failed: number;
  /** Device ids, only when it was cancelled: what was being read just then, and is not stored. */
  interrupted?: string[];
  /** Device ids, only when it was cancelled: whose turn had not come. */
  not_asked?: string[];
}

/** Payload of the `collect.updated` event. */
export interface CollectUpdatedEvent {
  device_id: string;
  kinds: Kind[];
  at: number;
  source: string;
}

/**
 * Payload of the `collect.failed` event: one for each read that failed, with
 * every kind it failed for. {@link CollectFailure} has the reasons.
 */
export interface CollectFailedEvent {
  device_id: string;
  kinds: Kind[];
  at: number;
  source: string;
}

/** Payload of the `collect.absent` event: kinds a device says it does not have, when that is news. */
export interface CollectAbsentEvent {
  device_id: string;
  kinds: Kind[];
  at: number;
  source: string;
}

// -------------------------------------------------------------- credentials

/** The non-secret half of SNMP access. */
export interface SnmpAccess {
  /** `""` (none), `v1`, `v2c` or `v3`. */
  version: string;
  has_community: boolean;
  /** SNMPv3 user name. */
  user: string;
  /** `md5`, `sha1`, `sha224`, `sha256`, `sha384`, `sha512`, or empty. */
  auth_protocol: string;
  has_auth_password: boolean;
  /** `des`, `aes128`, `aes192`, `aes256`, or empty. */
  priv_protocol: string;
  has_priv_password: boolean;
}

/**
 * A stored login. Secrets live in the vault and are never part of this record:
 * the `has_*` flags are all the UI ever learns about them.
 */
export interface Credential {
  id: string;
  name: string;
  username: string;
  has_password: boolean;
  has_enable_secret: boolean;
  has_private_key: boolean;
  has_passphrase: boolean;
  snmp: SnmpAccess;
  notes: string;
  created_at: number;
  updated_at: number;
}

/**
 * What the UI sends to create or update a credential. For each secret:
 * absent = leave as it is, `''` = remove it, anything else = set it.
 */
export interface CredentialInput {
  name?: string;
  username?: string;
  notes?: string;
  password?: string;
  enable_secret?: string;
  private_key?: string;
  passphrase?: string;
  /** `v1`, `v2c`, `v3`, or `''` / `none` for no SNMP. */
  snmp_version?: string;
  snmp_community?: string;
  snmp_user?: string;
  snmp_auth_protocol?: string;
  snmp_auth_password?: string;
  snmp_priv_protocol?: string;
  snmp_priv_password?: string;
}

/** `credentials.list` (no params) → {@link Credential}[] (by name) */

/** `credentials.create` {@link CredentialInput} → {@link Credential} */

export interface CredentialUpdateParams extends CredentialInput {
  id: string;
}

/** `credentials.update` {@link CredentialUpdateParams} → {@link Credential} */

export interface DeletedResult {
  deleted: boolean;
}

/**
 * `credentials.delete` {@link DeviceIdParams} → {@link DeletedResult}
 *
 * Refused with `conflict` while a device still uses the credential; the
 * message names the devices.
 */

// ------------------------------------------------------------- device types

/** Where a profile comes from. A user profile of the same id replaces a built-in. */
export type Origin = 'builtin' | 'user';

/** How far a profile has been checked against the real platform. */
export type Maturity =
  /** Checked against recorded output of the real platform by the repository's tests. */
  | 'verified'
  /** Written from documentation and other tools; not yet checked against a device. */
  | 'community'
  /** A draft. */
  | 'experimental';

/** The grammar a configuration is written in. */
export type Syntax = 'ios' | 'vrp' | 'set' | 'routeros' | 'flat';

/** How collected interface names are spelled. */
export type InterfaceNames = 'cisco' | 'verbatim';

/** A device type as the list shows it. */
export interface ProfileSummary {
  id: string;
  name: string;
  vendor: string;
  os: string;
  description: string;
  origin: Origin;
  maturity: Maturity;
  extends?: string | null;
  /** What the profile can collect. */
  collects: Kind[];
  can_configure: boolean;
  syntax: Syntax;
  /** Only on a camera's or a recorder's type: it has no command line. */
  kind?: CameraKind;
}

/** What a type without a command line is for. */
export type CameraKind = 'camera' | 'recorder' | 'encoder' | 'intercom';

/** A row of `profiles.list`. */
export interface ProfileRow extends ProfileSummary {
  /** A user profile that replaces a built-in of the same id. */
  overrides_builtin: boolean;
  /** Devices currently using this profile. */
  devices: number;
}

/** A profile that could not be loaded, and why. */
export interface ProfileProblem {
  id: string;
  origin: Origin;
  problems: string[];
}

export interface ProfileList {
  profiles: ProfileRow[];
  problems: ProfileProblem[];
}

/** `profiles.list` (no params) → {@link ProfileList} */

/** One command a profile runs and how its output becomes model rows. */
export interface CollectStep {
  command: string;
  /** `kv`, `colon`, `raw`, or a one-key map: `{ntc}`, `{textfsm}`, `{regex}`, `{json}`. */
  parser: string | Record<string, string>;
  /** Model field → expression over the parsed row. */
  map: Record<string, string>;
  when?: string | null;
  /** A failing optional step is skipped instead of failing the collection. */
  optional: boolean;
  merge_on?: string | null;
}

/** A dead-man switch the platform offers. */
export interface Guard {
  /** `reload timer`, `commit confirmed`, … */
  name: string;
  /** Exec commands that arm it; `{minutes}` is substituted. */
  arm: string[];
  /** Exec commands that cancel it once the change is verified. */
  disarm: string[];
  /** What happens if it fires, in words. */
  effect: string;
}

/** Configuration a device keeps apart from the one it prints: a switch's VLANs. */
export interface Apart {
  /** What it is, as it is called in a sentence: `VLANs`. */
  what: string;
  /** Patterns for the first line of each of its sections. */
  lines: string[];
  /** Patterns for other lines that decide whether the running configuration has it. */
  moved_by: string[];
  /** Patterns for the sections every such device has and no configuration of it shows. */
  fixed: string[];
  /** The collector that reads it. */
  collect: Kind | null;
  /** Expressions, each true for one of the collector's rows at least: else the answer is not the whole list. */
  always: string[];
  /** An expression: which of the collector's rows a configuration would speak of. */
  when: string | null;
  /** Expressions: the lines it would have for a row. */
  write: string[];
  /** Patterns for the lines of a section that the rows say something about. */
  shows: string[];
}

/** How configuration is read and written on a platform. */
export interface ConfigSpec {
  syntax: Syntax;
  /** Commands that enter configuration mode. Empty = the platform has no config mode. */
  enter: string[];
  exit: string[];
  commit: string[];
  abort: string[];
  save: string[];
  /** The command that prints the running configuration. */
  running: string;
  startup?: string | null;
  /** Patterns for what `startup` answers when nothing was ever saved. */
  no_startup: string[];
  ignore: string[];
  errors: string[];
  answers: { prompt: string; answer: string }[];
  guard?: Guard | null;
  apart?: Apart | null;
  secrets: string[];
}

/** Which commands the platform counts as read-only, and which as dangerous. */
export interface PolicySpec {
  read_only: string[];
  dangerous: string[];
  /** The CLI is a POSIX shell, so chained commands are each classified. */
  shell: boolean;
}

/** How to recognise the platform. */
export interface Detect {
  banner: string[];
  sysdescr: string[];
  /** `sysObjectID` prefixes, e.g. `1.3.6.1.4.1.9.`. */
  sysobjectid: string[];
  probes: { command: string; matches: string }[];
  /** Higher wins when several profiles match. */
  priority: number;
}

/** Interactive session behaviour. */
export interface CliSpec {
  prompt: string;
  user_prompt?: string | null;
  config_prompt?: string | null;
  enable?: { command: string; password_prompt: string } | null;
  login: {
    username_prompt: string;
    password_prompt: string;
    failure: string;
    username_suffix: string;
  };
  init: string[];
  pager?: { pattern: string; key: string } | null;
  newline: string;
  exit: string;
  errors: string[];
  answers: { prompt: string; answer: string }[];
  unsolicited: string[];
  timeout_s: number;
}

/**
 * A test on a sibling column of an {@link SnmpEntry}, one row at a time:
 * exactly one of `is`, `in` and `matches`. Values are text.
 */
export interface SnmpTest {
  oid: string;
  is?: string;
  in?: string[];
  matches?: string;
}

/**
 * Where one health reading is taken from, when a bare OID would not say
 * enough. Only the keys an entry uses are present. See docs/profiles.md,
 * section `snmp`.
 */
export interface SnmpEntry {
  /** An object (ending in `.0`) or a column. */
  oid?: string;
  /** Exactly this OID, fetched as written. */
  instance?: string;
  /** The agent sends a signed 32-bit object in an unsigned type. Present only when `true`. */
  signed?: boolean;
  where?: SnmpTest[];
  /** Raw values that mean "no reading". */
  absent?: number[];
  si_scale?: string;
  precision?: string;
  scale?: number;
  complement?: number;
  /** `cpu` only. */
  combine?: 'mean' | 'max';
  /** `temperature` only. */
  label?: string;
  /** `temperature` only: read only where the entries above gave no sensor. Present only when `true`. */
  fallback?: boolean;
}

/** How to ask for the MAC address table of each VLAN; `{vlan}` stands for its number. */
export interface SnmpMacPerVlan {
  /** Which rows of the agent's VLAN list are VLANs to ask about. */
  where: SnmpTest[];
  /** Put behind the community (SNMPv1 and v2c). */
  community: string;
  /** The SNMPv3 context name. */
  context: string;
}

/** What a maker's column says of a port that may give power. */
export type SnmpPoeWord =
  /** It cannot give power at all. */
  | 'none'
  | 'enabled'
  | 'disabled'
  | 'idle'
  | 'delivering'
  /** It gives none, and why is not said. */
  | 'off'
  | 'budget'
  | 'overload'
  | 'short_circuit'
  | 'fault';

/** A maker's own table about Power over Ethernet. See docs/profiles.md, section `snmp`. */
export interface SnmpPoe {
  /** What its rows are numbered by: the group and the port in it, or the ifIndex. */
  rows: 'port' | 'if_index';
  /** One of `values` (by value) and `bits` (by number, for a column of BITS). */
  state?: { oid: string; values?: Record<string, SnmpPoeWord>; bits?: Record<string, SnmpPoeWord> }[];
  class?: (string | SnmpEntry)[];
  drawn_w?: (string | SnmpEntry)[];
  allotted_w?: (string | SnmpEntry)[];
  /** The column with each port's `entPhysicalIndex`. */
  entity?: string;
  supply?: {
    capacity_w?: (string | SnmpEntry)[];
    allotted_w?: (string | SnmpEntry)[];
    drawn_w?: (string | SnmpEntry)[];
  };
}

/**
 * What is a platform's own about its SNMP agent: where to find health data
 * (each entry a bare OID or an {@link SnmpEntry}), and how its MAC address
 * table departs from the standard.
 */
export interface SnmpSpec {
  cpu: (string | SnmpEntry)[];
  memory_used: (string | SnmpEntry)[];
  memory_free: (string | SnmpEntry)[];
  memory_total: (string | SnmpEntry)[];
  /** An object that is already "percent of memory in use". */
  memory_percent: (string | SnmpEntry)[];
  temperature: (string | SnmpEntry)[];
  /** What a "port" of its BRIDGE-MIB table is; absent = the standard's bridge port. */
  mac_port?: 'if_index';
  /** Its Q-BRIDGE table numbers the databases by VLAN, and nothing else says so. */
  mac_database?: 'vlan';
  mac_per_vlan?: SnmpMacPerVlan;
  /** The maker's column with the ifIndex of each LLDP neighbour's port. */
  neighbor_port?: string;
  /** The maker's tables about Power over Ethernet. */
  poe?: SnmpPoe[];
}

/** A device type with inheritance applied. */
export interface Profile {
  id: string;
  name: string;
  vendor: string;
  os: string;
  description: string;
  extends?: string | null;
  ntc_platform?: string | null;
  maturity: Maturity;
  interface_names: InterfaceNames;
  detect: Detect;
  cli: CliSpec;
  config: ConfigSpec;
  policy: PolicySpec;
  /** Kind → the steps that collect it. A kind that is absent cannot be collected. */
  collect: Partial<Record<Kind, CollectStep[]>>;
  snmp: SnmpSpec;
  /** Commands shown to a person to type on the device; Nocturne sends none of them. */
  operations?: {
    /** Prints the device's own SSH host key. */
    host_key?: string;
  };
  /**
   * Only on a camera's or a recorder's type. `cli`, `config` and `policy` are
   * then nobody's: they hold what a type has that says nothing of its own.
   */
  kind?: CameraKind;
}

export interface ProfileDetail {
  id: string;
  origin: Origin;
  /** The YAML as written, before `extends` is applied. */
  yaml: string;
  /** The profile with inheritance applied. */
  resolved: Profile;
  /** When the user profile was last saved; absent for a built-in. */
  updated_at?: number | null;
}

/** `profiles.get` {@link DeviceIdParams} → {@link ProfileDetail} */

export interface ProfileYamlParams {
  yaml: string;
}

export interface ProfileValidation {
  ok: boolean;
  /** The id the YAML declares, even when it is wrong. */
  id: string;
  /** One sentence per problem, each prefixed with the field it is about. */
  problems: string[];
  /** The resolved profile, when it is valid. */
  resolved?: Profile | null;
}

/** `profiles.validate` {@link ProfileYamlParams} → {@link ProfileValidation} (saves nothing) */

/** `profiles.save` {@link ProfileYamlParams} → {@link ProfileDetail} */

export interface ProfileDeleted {
  /** The built-in profile of the same id is active again. */
  restored_builtin: boolean;
  /** Devices that were using the profile and now have none. */
  devices_affected: number;
}

/** `profiles.delete` {@link DeviceIdParams} → {@link ProfileDeleted} (built-ins cannot be deleted) */

// ----------------------------------------------------------------- settings

/** Preferences of the application as a whole (`settings.get {section: 'general'}`). */
export interface GeneralSettings {
  /** `night`, `day` or `system`. */
  theme: string;
  /** `compact` or `comfortable`. */
  density: string;
  /** `24h` or `12h`. */
  time_format: string;
  /** Desktop app: closing the window hides it to the tray. */
  keep_running_in_tray: boolean;
}

/** How devices are reached (`settings.get {section: 'connections'}`). */
export interface ConnectionSettings {
  connect_timeout_s: number;
  /** Seconds between SSH keepalives; `0` turns them off. */
  keepalive_s: number;
  /** Seconds allowed from "connected" to the first usable prompt. */
  login_timeout_s: number;
  /** `auto` (fall back and flag the session), `never` or `always`. */
  legacy_crypto: string;
  /**
   * `tofu` (remember the key on first contact, refuse a changed one),
   * `strict` (refuse unknown keys) or `accept` (no checking — lab use only).
   */
  host_key_policy: string;
  /** Automated sessions Nocturne may hold to one device at a time. */
  max_sessions_per_device: number;
}

export interface SettingsGetParams {
  section: string;
}

/**
 * `settings.get` {@link SettingsGetParams} → the section as an object
 * (stored values over the defaults). An unknown section is `not_found`.
 */

export interface SettingsSetParams {
  section: string;
  /** The keys to change; objects merge key by key, anything else is replaced. */
  value: Record<string, unknown>;
}

/** `settings.set` {@link SettingsSetParams} → the whole section after the merge */

/** `settings.all` (no params) → `Record<string, object>`, one entry per declared section */

// ------------------------------------------------- application, vault, audit

/** Whether the credential vault can be used. */
export type VaultState =
  /** Usable; the key file is not password-protected. */
  | 'open'
  /** Usable; a master password protects the key file. */
  | 'unlocked'
  /** A master password is needed before any secret can be read or written. */
  | 'locked';

export interface AppInfo {
  name: string;
  version: string;
  started_at: number;
  /** Where the database and key file live; `null` for an in-memory instance. */
  data_dir?: string | null;
  vault: VaultState;
  os: string;
  arch: string;
  /** How many RPC methods this build registers. */
  methods: number;
  /**
   * May this instance act on the machine it runs on?
   *
   * False in server mode, where the person is at the other end of a browser
   * and the machine is not theirs: a TFTP or syslog listener bound there
   * would be the server's, not the user's, so both are refused. A screen that
   * offers one has to ask before it offers it.
   */
  local_access: boolean;
}

/** `app.info` (no params) → {@link AppInfo} */

/** `app.methods` (no params) → `string[]`: every method this build answers */

export interface VaultStatus {
  state: VaultState;
  /**
   * Why no master password opens it as things are: the `vault.key` found at
   * start is another vault's. Absent otherwise, and once it has been opened.
   */
  problem?: 'foreign_key';
  /** When it came to be in this state. A vault locked anew has a new one. */
  since: number;
}

/**
 * The `details` of a refusal over the vault, whichever method met it.
 * `vault_locked`: nothing can be read before somebody enters the master
 * password. `foreign_key` (code `conflict`): the key file is another vault's.
 * The other two answer a password that was tried.
 */
export interface VaultRefusal {
  reason: 'vault_locked' | 'wrong_password' | 'busy' | 'foreign_key';
  /** After several wrong passwords: how long the next one waits before it is looked at. */
  retry_in_ms?: number;
}

/** `vault.state` (no params) → {@link VaultStatus} */

export interface VaultUnlockParams {
  password: string;
}

/** `vault.unlock` {@link VaultUnlockParams} → {@link VaultStatus} */

/** `vault.lock` (no params) → {@link VaultStatus}; refused while no master password is set */

/** Sets the master password, or changes it. */
export interface VaultNewPassword {
  /** Required when a master password is already set. The right one works on a locked vault, too. */
  current?: string;
  /** At least 8 characters. */
  new: string;
}

/** Takes the master password away: only said out loud, never by leaving `new` out. */
export interface VaultRemovePassword {
  current: string;
  remove: true;
}

export type VaultSetPasswordParams = VaultNewPassword | VaultRemovePassword;

/** `vault.set_password` {@link VaultSetPasswordParams} → {@link VaultStatus} */

/** One entry of a log stream; the audit trail is the `audit` stream. */
export interface LogEntry {
  id: number;
  ts: number;
  /** `syslog`, `trap`, `audit`, `event`, … */
  stream: string;
  device_id?: string | null;
  /** Syslog-style severity, 0 (emergency) … 7 (debug). */
  severity?: number | null;
  source: string;
  message: string;
  /** Structured payload, stream-specific. */
  body?: unknown;
}

export interface LogQuery {
  stream?: string;
  device_id?: string;
  /** Keep entries at least this severe (numerically ≤). */
  max_severity?: number;
  /** Case-insensitive substring of the message or source. */
  text?: string;
  since?: number;
  until?: number;
  /** Page backwards: only entries with a smaller id. */
  before_id?: number;
  limit?: number;
}

export interface AuditList {
  entries: LogEntry[];
}

/** `audit.list` {@link LogQuery} → {@link AuditList} (the `audit` stream, newest first, ≤ 1000) */

// --------------------------------------------------------------------- jobs

export type JobState = 'running' | 'succeeded' | 'failed' | 'cancelled';

export interface JobLine {
  ts: number;
  /** `info`, `warn` or `error`. */
  level: string;
  message: string;
  device_id?: string;
}

/** Anything that takes longer than a click. */
export interface Job {
  id: string;
  /** Machine name of the operation: `collect.run`, `config.backup`, … */
  kind: string;
  title: string;
  state: JobState;
  /** Who started it: `user`, `schedule`, `assistant` or `system`. */
  origin: string;
  device_ids: string[];
  /**
   * The devices it did not work for, each once. Where that is all of them, or
   * all it did not skip, the job ends as `failed` and keeps its `result`;
   * where it is some, the state stays and `message` says "6 of 40 failed",
   * unless the vault was locked under it: then it is `failed` too, and `error`
   * says so. For a change, those it did not take hold on; with none it holds
   * on the job has failed. Absent from a recorded job of before.
   */
  failed?: string[];
  done: number;
  /** `0` while the amount of work is unknown. */
  total: number;
  /** What it is doing right now. */
  message: string;
  started_at: number;
  finished_at?: number | null;
  error?: string | null;
  /** Whatever the operation returned, once it has finished. */
  result?: unknown;
  /** Empty in `jobs.list`; `jobs.get` carries the log. */
  log: JobLine[];
  /** Log lines dropped from the middle of a very long log. */
  log_dropped: number;
}

export interface JobFilter {
  /** `running`, `finished`, or a single state name. */
  state?: string;
  /** An exact kind, or a prefix ending in `.` or `*` (`config.`). */
  kind?: string;
  device_id?: string;
  /** 1…1000; 100 by default. */
  limit?: number;
}

/** `jobs.list` {@link JobFilter} → {@link Job}[] (newest first, without logs and results) */

/** `jobs.get` {@link DeviceIdParams} → {@link Job} (with its log and result) */

export interface JobCancelled {
  /** False when the job had already finished. */
  cancelled: boolean;
}

/** `jobs.cancel` {@link DeviceIdParams} → {@link JobCancelled} */

export interface JobsCleared {
  removed: number;
}

/** `jobs.clear` (no params) → {@link JobsCleared}: forgets every finished job */

// ------------------------------------------------------------------- events

/** Payload of `devices.changed`. */
export interface DevicesChangedEvent {
  ids: string[];
  /** `created`, `updated`, `deleted` or `imported`. */
  change: string;
}

/** Payload of `credentials.changed`. */
export interface CredentialsChangedEvent {
  id: string;
  deleted?: boolean;
}

/** Payload of `profiles.changed`. */
export interface ProfilesChangedEvent {
  id: string;
  /** `created`, `updated` or `deleted`. */
  change: string;
}

/** Payload of `settings.changed`. */
export interface SettingsChangedEvent {
  section: string;
  value: Record<string, unknown>;
}

/**
 * The topics this surface publishes:
 *
 * | Topic | Payload |
 * |---|---|
 * | `devices.changed` | {@link DevicesChangedEvent} |
 * | `devices.state` | {@link DeviceState} |
 * | `collect.updated` | {@link CollectUpdatedEvent} |
 * | `collect.failed` | {@link CollectFailedEvent} |
 * | `collect.absent` | {@link CollectAbsentEvent} |
 * | `credentials.changed` | {@link CredentialsChangedEvent} |
 * | `profiles.changed` | {@link ProfilesChangedEvent} |
 * | `settings.changed` | {@link SettingsChangedEvent} |
 * | `vault.changed` | {@link VaultStatus} |
 * | `jobs.changed` | {@link Job} (a summary, without the log) |
 * | `connect.host_key_changed` | {@link HostKeyEvent} |
 * | `connect.host_key_unknown` | {@link HostKeyEvent} |
 * | `hostkeys.changed` | {@link HostKeysChangedEvent} |
 * | `audit.appended` | {@link LogEntry} |
 */
