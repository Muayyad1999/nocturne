/**
 * The sentences this screen says about a lab, as plain functions. Nodes and
 * devices are two things: a cloud, a phone and a printer are nodes nobody can
 * log in to, so they are in the lab and not in the inventory.
 */

import type { ExampleInfo } from '@/api/types/lab';
import { plural } from '@/lib/format';

/** "EDGE, DS1 and DS2". */
export function listWords(items: readonly string[]): string {
  if (items.length < 2) return items[0] ?? '';
  return `${items.slice(0, -1).join(', ')} and ${items.at(-1)}`;
}

/** What becomes of the lab's nodes in the inventory, and which of them do not become devices. */
export function nameHint(example: ExampleInfo | undefined): string {
  const rule =
    'Lab names are unique. Every node you can log in to becomes a device called “lab/node”';
  const not = example?.not_devices ?? [];
  if (not.length === 0) return `${rule}.`;
  return `${rule}; here ${listWords(not)} ${not.length === 1 ? 'does' : 'do'} not, having no command line.`;
}

/** "16 nodes, 13 of them devices", or "4 devices" when every node is one. */
export function sizeWords(lab: { nodes: number; devices: number }): string {
  if (lab.nodes === lab.devices) return plural(lab.nodes, 'device');
  return `${plural(lab.nodes, 'node')}, ${lab.devices === 0 ? 'none' : lab.devices} of them ${
    lab.devices === 1 ? 'a device' : 'devices'
  }`;
}

/** What goes with a lab that is deleted. */
export function deletionWords(lab: { nodes: number; devices: number }): string {
  const nodes = lab.nodes === 1 ? 'its one simulated node' : `its ${lab.nodes} simulated nodes`;
  const parts = ['The lab'];
  if (lab.nodes > 0) parts.push(nodes);
  if (lab.devices > 0) {
    parts.push(
      `everything collected from ${
        lab.devices === lab.nodes
          ? 'them'
          : lab.devices === 1
            ? 'the one that is a device'
            : `the ${lab.devices} that are devices`
      }`,
    );
  }
  return `${listWords(parts)} ${parts.length === 1 ? 'is' : 'are'} removed. This cannot be undone.`;
}
