/**
 * What can be broken in a lab on purpose, as the form and the canvas need it.
 *
 * What a fault does and where it is, in words, is the lab's own (`at` and
 * `what` of `labs.fault.list`): only the choices are named here.
 */

import type { Fault, FaultRow, LabSnapshot, LinkView, NodeView } from '@/api/types/lab';
import { formatCount } from '@/lib/format';
import { nodeIndex, portLabel } from './model';

export type FaultKind =
  | 'link_down'
  | 'packet_loss'
  | 'flapping'
  | 'duplex_mismatch'
  | 'interface_errors'
  | 'high_cpu'
  | 'power_off';

/** What a fault of this kind happens to. */
export type FaultPlace = 'cable' | 'port' | 'device';

export interface FaultChoice {
  kind: FaultKind;
  place: FaultPlace;
  label: string;
  /** What a person will see of it, so that they know what they are choosing. */
  hint: string;
  /** The one number it takes. */
  amount?: { field: 'percent' | 'period_s' | 'crc_per_s'; label: string; initial: number; max: number };
}

export const FAULTS: readonly FaultChoice[] = [
  {
    kind: 'link_down',
    place: 'cable',
    label: 'Cable down',
    hint: 'Both ends lose their signal, as if it had been pulled out.',
  },
  {
    kind: 'packet_loss',
    place: 'cable',
    label: 'Packet loss',
    hint: 'A share of everything that crosses the cable is lost, in both directions.',
    amount: { field: 'percent', label: 'Lost, %', initial: 20, max: 100 },
  },
  {
    kind: 'flapping',
    place: 'cable',
    label: 'Flapping',
    hint: 'The cable goes down and comes back, over and over.',
    amount: { field: 'period_s', label: 'Down and up again every, s', initial: 20, max: 3600 },
  },
  {
    kind: 'duplex_mismatch',
    place: 'cable',
    label: 'Duplex mismatch',
    hint: 'The cable stays up. Some of what crosses it is damaged: late collisions at one end, CRC errors at the other.',
  },
  {
    kind: 'interface_errors',
    place: 'port',
    label: 'Errors on a port',
    hint: 'Its CRC counter climbs, as with a bad cable or a dirty connector.',
    amount: { field: 'crc_per_s', label: 'CRC errors a second', initial: 50, max: 1_000_000 },
  },
  {
    kind: 'high_cpu',
    place: 'device',
    label: 'Busy processor',
    hint: 'The device reports this much load on top of its own. It does its work as before.',
    amount: { field: 'percent', label: 'Load, %', initial: 90, max: 100 },
  },
  {
    kind: 'power_off',
    place: 'device',
    label: 'Power off',
    hint: 'Everything behind it loses its way. What was not written to startup-config is lost.',
  },
];

/** Where to break something: a cable or a device somebody pointed at. */
export type FaultTarget = { kind: 'link'; id: number } | { kind: 'node'; id: number };

/** The faults that can happen to `target`; every one of them without a target. */
export function faultsFor(target: FaultTarget | null): readonly FaultChoice[] {
  if (!target) return FAULTS;
  return FAULTS.filter((choice) => (choice.place === 'cable') === (target.kind === 'link'));
}

export interface FaultDraft {
  kind: FaultKind;
  link: number | null;
  node: number | null;
  port: string | null;
  amount: string;
}

/**
 * The fault a form describes, or what is still missing from it, with the
 * field it is about.
 */
export function faultOf(draft: FaultDraft): { fault: Fault } | { field: string; missing: string } {
  const choice = FAULTS.find((candidate) => candidate.kind === draft.kind);
  if (!choice) return { field: 'kind', missing: 'Choose what goes wrong.' };
  const where: Record<string, unknown> = {};
  if (choice.place === 'cable') {
    if (draft.link === null) return { field: 'link', missing: 'Choose a cable.' };
    where['link'] = draft.link;
  } else {
    if (draft.node === null) return { field: 'node', missing: 'Choose a device.' };
    where['node'] = draft.node;
  }
  if (choice.place === 'port') {
    if (!draft.port) return { field: 'interface', missing: 'Choose a port.' };
    where['interface'] = draft.port;
  }
  const { amount } = choice;
  if (amount) {
    const text = draft.amount.trim();
    const value = Number(text);
    if (!/^\d+$/.test(text) || value < 1 || value > amount.max) {
      return { field: amount.field, missing: `A whole number from 1 to ${formatCount(amount.max)}.` };
    }
    where[amount.field] = value;
  }
  return { fault: { [choice.kind]: where } };
}

/** Where a fault is drawn: on a cable, or at a device (a port's is at its device). */
export function placeOfFault(fault: Fault): FaultTarget | null {
  const [what] = Object.values(fault) as Record<string, unknown>[];
  if (typeof what?.['link'] === 'number') return { kind: 'link', id: what['link'] };
  if (typeof what?.['node'] === 'number') return { kind: 'node', id: what['node'] };
  return null;
}

/** The faults in force at `target`. */
export function faultsAt(rows: readonly FaultRow[], target: FaultTarget): FaultRow[] {
  return rows.filter((row) => {
    const place = placeOfFault(row.fault);
    return place?.kind === target.kind && place.id === target.id;
  });
}

/** `AS1 Gi1/0/24 – DS1 Gi1/0/3`, which is how the lab says it, too. */
export function cableName(nodes: ReadonlyMap<number, NodeView>, link: LinkView): string {
  const end = (id: number, port: string) => {
    const node = nodes.get(id);
    return `${node?.name ?? '?'} ${portLabel(node, port)}`;
  };
  return `${end(link.a, link.a_if)} – ${end(link.b, link.b_if)}`;
}

/** Every cable with its name, in alphabetical order with numbers as numbers. */
export function cablesByName(snapshot: LabSnapshot): { id: number; name: string }[] {
  const nodes = nodeIndex(snapshot.nodes);
  return snapshot.links
    .map((link) => ({ id: link.id, name: cableName(nodes, link) }))
    .sort((a, b) => a.name.localeCompare(b.name, 'en', { numeric: true }));
}

/** The lab writes a place and what is wrong as the middle of a sentence: `the cable AS1 … – DS1 …`. */
export function sentence(text: string): string {
  return text.charAt(0).toUpperCase() + text.slice(1);
}
