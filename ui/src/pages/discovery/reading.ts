/**
 * How to read one find, with no React in it.
 *
 * A find is a record of what answered, field by field, and every rule on this
 * screen is about not reading more into it than it says:
 *
 * * `alive: false` means two different things in a crawl, and the record
 *   tells them apart only by its evidence: a candidate that was probed and
 *   answered nothing has an `alive` line ("did not answer any probe…"), while
 *   one that is already managed was never probed at all and has none. Reading
 *   the second as "silent" would accuse a device nobody sent a packet to.
 * * No profile is a result: the device type is *unknown*, not "probably a
 *   switch because 22 and 161 are open".
 * * The device's own name (sysName) and its reverse-DNS name are different
 *   claims by different parties, so they stay two values.
 * * Where a find stands — new, in the inventory, ignored — is re-evaluated by
 *   the engine on every read; this module only names it.
 */

import type { Evidence, Found, OpenPort } from '@/api/types/discovery';
import { formatNumber } from '@/lib/format';

// --------------------------------------------------------------- standing

/** Where a find stands now. */
export type Standing = 'new' | 'managed' | 'ignored';

/**
 * In the inventory wins over ignored: that is the order `discovery.preview`
 * gives its skip reasons in, so the table and the preview never disagree.
 */
export function standing(found: Found): Standing {
  if (found.device_id) return 'managed';
  if (found.ignored) return 'ignored';
  return 'new';
}

export const STANDING_LABEL: Record<Standing, string> = {
  new: 'New',
  managed: 'In the inventory',
  ignored: 'Ignored',
};

// --------------------------------------------------------------- liveness

/** How a find is known to be there. */
export type Liveness =
  /** Something it sent back: an echo, a TCP handshake, an ARP or SNMP answer. */
  | { kind: 'answered'; label: string; rttMs: number | null; detail: string }
  /** A crawl candidate that was probed and ignored every probe. */
  | { kind: 'silent'; label: string; detail: string }
  /** A crawl candidate already in the inventory: nothing was sent to it. */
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

export function liveness(found: Found): Liveness {
  const told = found.told_by?.device_name;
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
  return {
    kind: 'not_probed',
    label: 'Not probed',
    detail: found.device_name
      ? `Already in the inventory as ${found.device_name}${told ? `; ${told} told us about it` : ''}, so nothing was sent to it.`
      : `Nothing was sent to it${told ? `; ${told} told us about it` : ''}.`,
  };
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
 * matched nothing. A crawl candidate already in the inventory was sent
 * nothing at all, so calling it unknown would claim a test that never ran.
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
};

export function fieldLabel(field: string): string {
  return FIELD_LABEL[field] ?? field;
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

/** What the two selection actions would act on, and what they would leave alone. */
export interface SelectionPlan {
  /** New finds: the only ones that can be added or ignored. */
  actionable: string[];
  /** Selected finds already in the inventory. */
  managed: number;
  /** Selected finds already on the ignore list. */
  ignored: number;
}

export function selectionPlan(hosts: readonly Found[], selected: ReadonlySet<string>): SelectionPlan {
  const plan: SelectionPlan = { actionable: [], managed: 0, ignored: 0 };
  for (const host of hosts) {
    if (!selected.has(host.address)) continue;
    const where = standing(host);
    if (where === 'new') plan.actionable.push(host.address);
    else if (where === 'managed') plan.managed += 1;
    else plan.ignored += 1;
  }
  return plan;
}

/** A sentence for what a selection leaves out, or null when it leaves nothing out. */
export function leftOut(plan: SelectionPlan): string | null {
  const parts: string[] = [];
  if (plan.managed > 0) {
    parts.push(`${plan.managed} already in the inventory`);
  }
  if (plan.ignored > 0) {
    parts.push(`${plan.ignored} ignored`);
  }
  if (parts.length === 0) return null;
  return `Leaves out ${parts.join(' and ')}.`;
}
