/**
 * What is known about a block besides its addresses, in words.
 *
 * Each fact is what a person wrote down or what a stored configuration says,
 * and never looks like the other: who says it stands under every value. One
 * that nobody says is "not known", which is a different thing from "none", and
 * is the one a person can type in.
 */

import type {
  DhcpRange,
  DhcpServed,
  Fill,
  Filled,
  PrefixFacts,
  ReadFrom,
  VlanFact,
} from '@/api/types/ipam';
import type { StatusTone } from '@/design/tone';
import { compareIp } from '@/lib/net';
import { formatTimeOrDate } from '@/lib/time';
import { rangeText } from './addresses';

/** The field of the form that answers a question nobody has answered yet. */
export type FactField = 'dhcp' | 'gateway' | 'vlan_id' | 'dns' | 'served_by' | 'dhcp_alert_pct';

/** The same configuration may say one thing in several places. */
export interface Source {
  device_id: string;
  device: string;
  /** The pools and interfaces that say it. */
  places: string[];
  read_at: number;
}

/** One source a device, with all the places of it. */
export function sourcesOf(read: readonly ReadFrom[]): Source[] {
  const sources = new Map<string, Source>();
  for (const { device_id, device, place, read_at } of read) {
    const known = sources.get(device_id);
    if (known === undefined) {
      sources.set(device_id, { device_id, device, places: place === '' ? [] : [place], read_at });
      continue;
    }
    if (place !== '' && !known.places.includes(place)) known.places.push(place);
    known.read_at = Math.max(known.read_at, read_at);
  }
  return [...sources.values()];
}

/** `04:10`, and the day where that was not today. Seconds say nothing here. */
export function readAt(at: number, now: number = Date.now()): string {
  return formatTimeOrDate(at, now).replace(/:\d\d$/, '');
}

/** How many runs of a range are written out before the rest is a number. */
const RUNS = 3;

export function rangesText(ranges: readonly DhcpRange[]): string {
  if (ranges.length === 0) return 'only to clients the server knows';
  const shown = ranges.slice(0, RUNS).map((range) => rangeText(range.start, range.end));
  const more = ranges.length - shown.length;
  return more > 0 ? `${shown.join(', ')} and ${more} more` : shown.join(', ');
}

export function vlanText(vlan: VlanFact): string {
  return vlan.name === null || vlan.name === '' ? String(vlan.vid) : `${vlan.vid} (${vlan.name})`;
}

export interface FactSide {
  text: string;
  sources: Source[];
}

/** One row: a value with who says it, or the fact that nobody does. */
export interface FactRow {
  field: FactField;
  label: string;
  mono: boolean;
  /** null: not known. */
  value: (FactSide & { typed: boolean }) | null;
  /** What others say instead. */
  differs: FactSide[];
}

function rowOf<T>(
  field: FactField,
  label: string,
  fact: Filled<T> | null,
  text: (value: T) => string,
  mono = true,
): FactRow {
  return {
    field,
    label,
    mono,
    value:
      fact === null
        ? null
        : {
            text: text(fact.value),
            typed: fact.from === 'plan',
            sources: sourcesOf(fact.read_from),
          },
    differs: (fact?.differs ?? []).map((other) => ({
      text: text(other.value),
      sources: sourcesOf(other.read_from),
    })),
  };
}

const joined = (values: readonly string[]): string => values.join(', ');

/**
 * The rows of a block. One that only holds other blocks has no gateway and no
 * server of its own, and is not asked for them: there only what is known is
 * listed.
 */
export function factRows(facts: PrefixFacts, holdsBlocks: boolean): FactRow[] {
  const rows = [
    rowOf('vlan_id', 'VLAN', facts.vlan, vlanText, false),
    rowOf('gateway', 'Gateway', facts.gateway, joined),
    rowOf('dhcp', 'DHCP range', facts.range, rangesText),
    rowOf('served_by', 'Handed out by', facts.served_by, (who) => who, false),
    rowOf('dns', 'DNS servers', facts.dns, joined),
  ];
  return holdsBlocks ? rows.filter((row) => row.value !== null) : rows;
}

/** The colour of a range: what the engine raises an alert for is not green. */
export function fillTone(fill: Pick<Fill, 'pct' | 'limit_pct'>): StatusTone {
  if (fill.pct === null) return 'idle';
  if (fill.pct >= 100) return 'crit';
  return fill.limit_pct !== null && fill.pct >= fill.limit_pct ? 'warn' : 'ok';
}

export function limitText(fill: Pick<Fill, 'limit_pct'>): string {
  return fill.limit_pct === null
    ? 'No alert is raised when it runs out'
    : `An alert is raised at ${fill.limit_pct}%`;
}

/** The lines of a server that were not understood, by server. */
export interface NotUnderstood {
  device_id: string;
  device: string;
  pool: string | null;
  words: string[];
}

export function notUnderstood(facts: PrefixFacts): NotUnderstood[] {
  return [...facts.servers, ...facts.within.flatMap((network) => network.servers)]
    .filter((server) => server.not_understood.length > 0)
    .map((server) => ({
      device_id: server.device_id,
      device: server.device,
      pool: server.pool ?? null,
      words: server.not_understood,
    }));
}

/** "HQ-EDGE (MEETING)": who hands out addresses in a network. */
export function serversText(servers: readonly Pick<DhcpServed, 'device' | 'pool'>[]): string {
  return servers
    .map(({ device, pool }) => (pool ? `${device} (${pool})` : device))
    .join(', ');
}

/** Is an address in one of these runs? */
export function inside(ranges: readonly DhcpRange[], ip: string): boolean {
  return ranges.some(
    (range) => compareIp(ip, range.start) >= 0 && compareIp(ip, range.end) <= 0,
  );
}
