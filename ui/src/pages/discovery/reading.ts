/**
 * How to read one find, with no React in it.
 *
 * A find is a record of what answered, field by field, and every rule on this
 * screen is about not reading more into it than it says:
 *
 * * `alive: false` means two different things in a crawl, and the record
 *   tells them apart only by its evidence: a candidate that was probed and
 *   answered nothing has an `alive` line ("did not answer any probe…"), while
 *   one nothing was sent to has none — it is already managed, inside a lab,
 *   or refused by the settings, and the engine's own sentence says which.
 *   Reading it as "silent" would accuse a device nobody sent a packet to.
 * * An address inside a lab is not an address on the real network. The same
 *   address can be reported in both, as two finds, so a find is known by its
 *   world and its address, never by its address alone.
 * * No profile is a result: the device type is *unknown*, not "probably a
 *   switch because 22 and 161 are open".
 * * The device's own name (sysName) and its reverse-DNS name are different
 *   claims by different parties, so they stay two values.
 * * Where a find stands — new, in the inventory, inside a lab, ignored — is
 *   re-evaluated by the engine on every read; this module only names it.
 */

import type { Evidence, Found, OpenPort } from '@/api/types/discovery';
import { formatNumber } from '@/lib/format';

// --------------------------------------------------------------- identity of a row

/**
 * What tells one find of a scan from another. A crawl whose devices span a
 * lab and the real network can report one address in each: two finds.
 */
export function findKey(found: Pick<Found, 'address' | 'lab_id'>): string {
  return found.lab_id ? `${found.lab_id}/${found.address}` : found.address;
}

// --------------------------------------------------------------- standing

/** Where a find stands now. */
export type Standing =
  /** Can be added, and can be ignored. */
  | 'new'
  | 'managed'
  /** Exists only inside a lab, where no device of the inventory holds it. */
  | 'lab'
  | 'ignored';

/**
 * The order `discovery.preview` gives its skip reasons in — in the inventory,
 * then inside a lab, then ignored — so the table and the preview never
 * disagree.
 */
export function standing(found: Found): Standing {
  if (found.device_id) return 'managed';
  if (found.lab_id) return 'lab';
  if (found.ignored) return 'ignored';
  return 'new';
}

export const STANDING_LABEL: Record<Standing, string> = {
  new: 'New',
  managed: 'In the inventory',
  lab: 'Only in a lab',
  ignored: 'Ignored',
};

// --------------------------------------------------------------- liveness

/** How a find is known to be there. */
export type Liveness =
  /** Something it sent back: an echo, a TCP handshake, an ARP or SNMP answer. */
  | { kind: 'answered'; label: string; rttMs: number | null; detail: string }
  /** A crawl candidate that was probed and ignored every probe. */
  | { kind: 'silent'; label: string; detail: string }
  /** A crawl candidate nothing was sent to: managed, inside a lab, or refused. */
  | { kind: 'not_probed'; label: string; detail: string };

/** The `via` of a find, in words: what proved it there. */
export function viaLabel(via: string): string {
  if (via === 'icmp') return 'Echo';
  if (via === 'arp') return 'ARP';
  if (via === 'snmp') return 'SNMP';
  if (via === 'neighbor') return 'Neighbour table';
  const port = /^tcp\/(\d+)$/.exec(via);
  if (port) return `TCP ${port[1]}`;
  return via;
}

function firstLine(found: Found, field: string): Evidence | undefined {
  return found.evidence.find((line) => line.field === field);
}

/** Why nothing was (or should have been) sent to a find, in the engine's words where it gave some. */
function whyNotProbed(found: Found): string {
  // `lab_id` and `address` are the lines the engine writes for exactly this.
  const said = firstLine(found, 'lab_id') ?? firstLine(found, 'address');
  if (said) return said.detail;
  const told = found.told_by?.device_name;
  return found.device_name
    ? `Already in the inventory as ${found.device_name}${told ? `; ${told} told us about it` : ''}, so nothing was sent to it.`
    : `Nothing was sent to it${told ? `; ${told} told us about it` : ''}.`;
}

export function liveness(found: Found): Liveness {
  if (found.alive && found.lab_id) {
    // Only in a crawl recorded before lab addresses were kept off the real
    // network: something out there answered, and the engine's line says that
    // it was not the lab.
    return { kind: 'answered', label: 'Not the lab', rttMs: null, detail: whyNotProbed(found) };
  }
  if (found.alive) {
    return {
      kind: 'answered',
      label: viaLabel(found.via),
      rttMs: found.rtt_ms,
      detail: firstLine(found, 'alive')?.detail ?? `answered (${found.via})`,
    };
  }
  const line = firstLine(found, 'alive');
  if (line) {
    return { kind: 'silent', label: 'No answer', detail: line.detail };
  }
  return { kind: 'not_probed', label: 'Not probed', detail: whyNotProbed(found) };
}

// --------------------------------------------------------------- identity

/** What a find is, as far as the profile registry could say. */
export type Identity =
  | { kind: 'profile'; id: string; name: string; method: string; evidence: string }
  /** Asked, and no device type's detect rules matched what it said. */
  | { kind: 'unknown' }
  /** Never asked: nothing was sent to it, so there was nothing to match. */
  | { kind: 'not_asked' };

/**
 * "Unknown device" means the registry was given what the device said and
 * matched nothing. A crawl candidate nothing was sent to said nothing at all,
 * so calling it unknown would claim a test that never ran.
 */
export function identity(found: Found): Identity {
  const profile = found.profile;
  if (!profile) return liveness(found).kind === 'not_probed' ? { kind: 'not_asked' } : { kind: 'unknown' };
  return {
    kind: 'profile',
    id: profile.id,
    name: profile.name || profile.id,
    method: profile.method,
    evidence: profile.evidence,
  };
}

/** Which of the registry's detect rules matched, in words. */
export function methodLabel(method: string): string {
  if (method === 'snmp') return 'from SNMP';
  if (method === 'banner') return 'from the SSH banner';
  if (method === 'probe') return 'from a read-only command';
  return `by ${method}`;
}

/**
 * A round trip as people read one: a loopback answer of 22 µs is "<0.1 ms",
 * not "0.0 ms", which reads as no time at all.
 */
export function rttLabel(ms: number): string {
  if (ms < 0.05) return '<0.1 ms';
  return `${formatNumber(ms, { digits: ms < 10 ? 1 : 0 })} ms`;
}

// ------------------------------------------------------------------ names

/** The two names a find can carry, kept apart because different parties said them. */
export function names(found: Found): { own: string | null; dns: string | null } {
  const own = found.snmp?.sys_name?.trim() || null;
  const dns = found.hostname?.trim() || null;
  return { own, dns };
}

// ------------------------------------------------------------------ ports

/** `22 ssh · 443 https · 8291`: what the port numbers usually mean, never what the host is. */
export function portsLabel(ports: readonly OpenPort[]): string {
  return [...ports]
    .sort((a, b) => a.port - b.port)
    .map((port) => (port.service ? `${port.port} ${port.service}` : String(port.port)))
    .join(' · ');
}

// --------------------------------------------------------------- evidence

const FIELD_LABEL: Record<string, string> = {
  alive: 'Answered',
  address: 'Address',
  lab_id: 'Lab',
  open_ports: 'Open ports',
  ssh_banner: 'SSH banner',
  snmp: 'SNMP',
  hostname: 'Reverse DNS',
  mac: 'Hardware address',
  vendor: 'Vendor',
  profile: 'Device type',
  device_id: 'Inventory',
  told_by: 'Told by',
  'suggested.name': 'Name it would get',
  'suggested.transport': 'Transport it would get',
  'suggested.role': 'Role it would get',
  monitor: 'Monitoring',
};

export function fieldLabel(field: string): string {
  return FIELD_LABEL[field] ?? field;
}

const SOURCE_LABEL: Record<string, string> = {
  icmp: 'echo request',
  tcp: 'TCP 22 and 23',
  snmp: 'SNMP',
  arp: 'ARP table here',
  neighbor: 'device table',
  dns: 'reverse DNS',
  oui: 'OUI registry',
  inventory: 'inventory',
  lab: 'lab',
  settings: 'settings',
  user: 'your choice',
  address: 'the address',
  default: 'not measured',
};

/**
 * What an evidence line rests on, in words. The engine's list is closed
 * (`Evidence.source`); a source it adds later reads as itself.
 */
export function sourceLabel(source: string): string {
  const port = /^tcp\/(\d+)$/.exec(source);
  if (port) return `TCP ${port[1]}`;
  return SOURCE_LABEL[source] ?? source;
}

export interface EvidenceGroup {
  field: string;
  label: string;
  lines: Evidence[];
}

/**
 * Evidence grouped by the field it is about, in the order the engine first
 * said something about each field — which is the order its probes ran in.
 */
export function evidenceGroups(lines: readonly Evidence[]): EvidenceGroup[] {
  const groups = new Map<string, EvidenceGroup>();
  for (const line of lines) {
    let group = groups.get(line.field);
    if (!group) {
      group = { field: line.field, label: fieldLabel(line.field), lines: [] };
      groups.set(line.field, group);
    }
    group.lines.push(line);
  }
  return [...groups.values()];
}

// -------------------------------------------------------------- selection

/**
 * What is ticked once a table that lists only some rows has answered. It
 * answers for the rows it has, and ticking or clearing all of those is one
 * click; what a search hides from it stays as it was chosen.
 */
export function tickedWith(
  before: Iterable<string>,
  listed: Iterable<string>,
  ticked: ReadonlySet<string>,
): Set<string> {
  const known = new Set(listed);
  return new Set([...[...before].filter((key) => !known.has(key)), ...ticked]);
}

/** What the two selection actions would act on, and what they would leave alone. */
export interface SelectionPlan {
  /** Addresses of new finds: the only ones that can be added or ignored. */
  actionable: string[];
  /** Selected finds already in the inventory. */
  managed: number;
  /** Selected finds that exist only inside a lab. */
  lab: number;
  /** Selected finds already on the ignore list. */
  ignored: number;
}

/** `selected` holds `findKey`s; what is acted on is named by address, as the engine takes it. */
export function selectionPlan(hosts: readonly Found[], selected: ReadonlySet<string>): SelectionPlan {
  const plan: SelectionPlan = { actionable: [], managed: 0, lab: 0, ignored: 0 };
  for (const host of hosts) {
    if (!selected.has(findKey(host))) continue;
    const where = standing(host);
    if (where === 'new') plan.actionable.push(host.address);
    else plan[where] += 1;
  }
  return plan;
}

/** A sentence for what a selection leaves out, or null when it leaves nothing out. */
export function leftOut(plan: SelectionPlan): string | null {
  const parts: string[] = [];
  if (plan.managed > 0) parts.push(`${plan.managed} already in the inventory`);
  if (plan.lab > 0) parts.push(`${plan.lab} only in a lab`);
  if (plan.ignored > 0) parts.push(`${plan.ignored} ignored`);
  const last = parts.pop();
  if (last === undefined) return null;
  return `Leaves out ${parts.length > 0 ? `${parts.join(', ')} and ` : ''}${last}.`;
}
