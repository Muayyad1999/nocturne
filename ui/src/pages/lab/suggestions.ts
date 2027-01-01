/**
 * What can be tried in a running demo network, picked from the network as it
 * is: a switch to log in to, a cable whose loss the network survives, and the
 * PCs somebody could ask for. Plain functions over `labs.get`.
 *
 * Nothing is promised that the lab cannot keep. A switch somebody powered off
 * is not offered, a cable is only offered when its switch has a second one to
 * fall back on, and a host without an address cannot be asked for.
 */

import { isRpcError } from '@/api/errors';
import type { Job } from '@/api/types/core';
import type { LabView, NodeView } from '@/api/types/lab';
import type { Located } from '@/api/types/topology';
import { nodeAddress, nodeIndex } from './model';

export interface Host {
  name: string;
  address: string;
}

export interface TryIt {
  /** A switch with a console. */
  login: string | null;
  /** The cable from `from` to `to`; `from` keeps the one to `other`. */
  cable: { id: number; from: string; to: string; other: string } | null;
  /** PCs and laptops with an address, in the order of the lab. */
  hosts: Host[];
}

const SWITCHES = new Set<NodeView['kind']>(['switch', 'l3_switch']);
const HOSTS = new Set<NodeView['kind']>(['pc', 'laptop']);

export function whatToTry(lab: Pick<LabView, 'snapshot' | 'devices'>): TryIt {
  const { nodes, links } = lab.snapshot;
  const index = nodeIndex(nodes);
  const on = nodes.filter((node) => node.powered);
  const switches = on.filter((node) => node.kind === 'switch' && lab.devices[node.name]);

  let cable: TryIt['cable'] = null;
  for (const node of switches) {
    const uplinks = links.flatMap((link) => {
      if (!link.up || (link.a !== node.id && link.b !== node.id)) return [];
      const peer = index.get(link.a === node.id ? link.b : link.a);
      return peer && SWITCHES.has(peer.kind) ? [{ id: link.id, peer: peer.name }] : [];
    });
    const [first] = uplinks;
    const second = uplinks.find((uplink) => uplink.peer !== first?.peer);
    if (first && second) {
      cable = { id: first.id, from: node.name, to: first.peer, other: second.peer };
      break;
    }
  }

  return {
    login: cable?.from ?? switches[0]?.name ?? null,
    cable,
    hosts: on.flatMap((node) => {
      const address = HOSTS.has(node.kind) ? nodeAddress(node) : null;
      return address ? [{ name: node.name, address }] : [];
    }),
  };
}

/** The newest of these jobs that read this lab's devices; another lab's says nothing about this one. */
export function readingOf(jobs: readonly Job[], devices: LabView['devices']): Job | undefined {
  const mine = new Set(Object.values(devices));
  return jobs.find((job) => job.device_ids.some((id) => mine.has(id)));
}

/**
 * The first of them that a switch has seen at a port of its own; `null` when
 * none of them was. A cable cut while the switches were being read leaves a
 * best guess on the way to the host, and a guess is not where it is plugged
 * in. That the map does not know an address is an answer. Anything else that
 * goes wrong is none, and is not to be told as one.
 */
export async function firstSeen(
  hosts: readonly Host[],
  locate: (address: string) => Promise<Located>,
): Promise<Host | null> {
  for (const host of hosts) {
    try {
      const { best, locations } = await locate(host.address);
      if (best != null && locations[best]?.kind === 'access') return host;
    } catch (error) {
      if (!isRpcError(error) || error.code !== 'not_found') throw error;
    }
  }
  return null;
}

/** Where each of the three leads. */
export const consoleLink = (labId: string, node: string) =>
  `/lab/${labId}?console=${encodeURIComponent(node)}`;
export const cableLink = (labId: string, link: number) => `/lab/${labId}?cable=${link}`;
export const hostLink = (labId: string, address: string) =>
  `/topology?find=${encodeURIComponent(address)}&lab=${labId}`;
