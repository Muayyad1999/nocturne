/**
 * Which network something on this screen is in.
 *
 * A lab — a twin of the real network above all — has the names and the
 * addresses of the real devices on purpose, so "10.0.0.2" is a question with
 * more than one answer. The engine keeps the networks apart and says of every
 * answer which one it is about; this is where the screen reads that, and where
 * it takes care not to put them back into one heap.
 */

import type { InNetwork, Node } from '@/api/types/topology';

/** Whether two things are in the same network. Left out means the real one. */
export function sameNetwork(
  one: InNetwork | undefined,
  other: InNetwork | undefined,
): boolean {
  return (one?.lab_id ?? null) === (other?.lab_id ?? null);
}

/** What a network is called in the middle of a sentence. */
export function networkName(network: InNetwork | undefined): string {
  return network ? `the lab ${network.name}` : 'the real network';
}

/**
 * Whether the drawing shows more than one network. Somebody who is only trying
 * a lab has one, and is told nothing about networks.
 */
export function severalNetworks(nodes: readonly Pick<Node, 'network'>[]): boolean {
  const first = nodes[0];
  return first !== undefined && nodes.some((node) => !sameNetwork(node.network, first.network));
}

/**
 * Whether an answer has to say which network it is about, because the drawing
 * beside it does not: a lab's answer where devices of another network are
 * drawn, and one about the real network where nothing real is (the drawing can
 * be of one lab alone). A real answer beside real devices goes without saying.
 */
export function hasToSay(
  network: InNetwork,
  nodes: readonly Pick<Node, 'device_id' | 'network'>[],
): boolean {
  const devices = nodes.filter((node) => node.device_id);
  const there = devices.filter((node) => sameNetwork(node.network, network)).length;
  return network ? there < devices.length : there === 0 && devices.length > 0;
}

/**
 * How many of the devices drawn are simulated, in words for the line that
 * counts them, or `null` when all of them are or none is: then the number
 * needs no explaining.
 */
export function labShare(nodes: readonly Pick<Node, 'device_id' | 'network'>[]): string | null {
  const devices = nodes.filter((node) => node.device_id);
  const inLabs = devices.filter((node) => node.network);
  if (inLabs.length === 0 || inLabs.length === devices.length) return null;
  return `${inLabs.length} of them in ${labsNamed(inLabs)}`;
}

/**
 * The labs some nodes are in, in words: by name when it is one, by number when
 * there are more. For nodes that are all in labs.
 */
export function labsNamed(nodes: readonly Pick<Node, 'network'>[]): string {
  const names = new Map<string, string>();
  for (const { network } of nodes) if (network) names.set(network.lab_id, network.name);
  const [only] = names.values();
  return names.size === 1 && only !== undefined ? `the lab ${only}` : `${names.size} labs`;
}

/**
 * A question put to another network. The real one has no id to ask it by: a
 * question that names no lab goes to it first, and it is only offered where it
 * has what was asked for.
 */
export function askedIn<Question extends { lab_id?: string }>(
  question: Question,
  network: InNetwork,
): Question {
  const elsewhere = { ...question };
  delete elsewhere.lab_id;
  return network ? { ...elsewhere, lab_id: network.lab_id } : elsewhere;
}

/** Where an answer is from, and who else has what was asked for. */
export interface AnswerFrom {
  network: InNetwork;
  alsoIn: InNetwork[];
}

function readNetwork(value: unknown): InNetwork | undefined {
  if (value === null) return null;
  if (typeof value !== 'object') return undefined;
  const { lab_id, name } = value as Record<string, unknown>;
  return typeof lab_id === 'string' && typeof name === 'string' ? { lab_id, name } : undefined;
}

/**
 * The same from the `details` of an error. A question the real network cannot
 * answer is refused, and the refusal names the labs that could. Anything that
 * does not look like that is an error of another kind, with nothing to offer.
 */
export function answerFromDetails(details: unknown): AnswerFrom | null {
  if (typeof details !== 'object' || details === null) return null;
  const { network, also_in: alsoIn } = details as Record<string, unknown>;
  const asked = readNetwork(network);
  if (asked === undefined || !Array.isArray(alsoIn)) return null;
  return {
    network: asked,
    alsoIn: alsoIn.map(readNetwork).filter((entry) => entry !== undefined),
  };
}
