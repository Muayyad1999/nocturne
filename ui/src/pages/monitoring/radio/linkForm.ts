/**
 * What a person types about a link, turned into what `radio.link.save` takes,
 * or into the sentence that says what is wrong with it.
 */

import type { RadioStatus } from '@/api/types/monitor';
import type { LinkEndInput, LinkPolicy } from '@/api/types/radio';
import { airText, plainMac } from './words';

/** `40`, `2.5`: megabits a second. Empty means that nothing was committed, which is not a rate of zero. */
export function parseRate(text: string): { bps: number | null } | { error: string } {
  const trimmed = text.trim().replace(',', '.');
  if (!trimmed) return { bps: null };
  const value = Number(trimmed);
  if (!Number.isFinite(value) || value <= 0) return { error: 'A rate in Mb/s, such as 40. Leave it empty if none was committed.' };
  return { bps: Math.round(value * 1_000_000) };
}

export function rateText(bps: number | null | undefined): string {
  return bps == null ? '' : String(bps / 1_000_000);
}

/** `5600-5650`, or one frequency; `null`: neither. */
export function parseSpectrum(text: string): [number, number] | null {
  const match = /^(\d{3,6})(?:\s*[-–]\s*(\d{3,6}))?$/.exec(text.trim());
  if (!match) return null;
  const low = Number(match[1]);
  const high = match[2] === undefined ? low : Number(match[2]);
  return low <= high ? [low, high] : null;
}

export function spectrumText([low, high]: readonly [number, number]): string {
  return low === high ? String(low) : `${low}-${high}`;
}

export interface PolicyForm {
  down: string;
  up: string;
  exclude: string[];
  evaluate: boolean;
}

export function policyForm(policy: LinkPolicy): PolicyForm {
  return {
    down: rateText(policy.committed_down_bps),
    up: rateText(policy.committed_up_bps),
    exclude: policy.exclude_mhz.map(spectrumText),
    evaluate: policy.evaluate,
  };
}

/** `null` while any field is wrong. */
export function policyOf({ down, up, exclude, evaluate }: PolicyForm): LinkPolicy | null {
  const committedDown = parseRate(down);
  const committedUp = parseRate(up);
  const ranges = exclude.map(parseSpectrum);
  if ('error' in committedDown || 'error' in committedUp || ranges.includes(null)) return null;
  return {
    committed_down_bps: committedDown.bps,
    committed_up_bps: committedUp.bps,
    exclude_mhz: ranges.filter((range) => range !== null),
    evaluate,
  };
}

// -------------------------------------------------------- two radios by hand

export interface EndForm {
  /** Whether the radio is on a device of the inventory. */
  known: boolean;
  device_id: string | null;
  interface: string;
  mac: string;
  seen_as: string;
}

export const EMPTY_END: EndForm = { known: true, device_id: null, interface: '', mac: '', seen_as: '' };

/** A radio the list shows as no end of a link, to be paired from there. */
export interface PairFrom {
  device_id: string;
  interface: string;
  role: string;
}

/** The two ends the form opens with. A radio that is neither kind is put nowhere. */
export function startingEnds(from: PairFrom | null): [EndForm, EndForm] {
  if (!from) return [EMPTY_END, EMPTY_END];
  const end: EndForm = { ...EMPTY_END, device_id: from.device_id, interface: from.interface };
  return from.role === 'master' ? [end, EMPTY_END] : from.role === 'slave' ? [EMPTY_END, end] : [EMPTY_END, EMPTY_END];
}

export interface KnownPeer {
  mac: string;
  seen_as: string;
  /** When the radio said so. */
  at: number;
}

/**
 * The one radio an end is connected to, by its latest read: most likely the
 * other end of the link. `null` also for a sector, where no peer is *the* one.
 */
export function onlyPeer(end: EndForm, radios: readonly RadioStatus[]): KnownPeer | null {
  if (!end.known) return null;
  const radio = radios.find((row) => row.device_id === end.device_id && row.interface === end.interface.trim());
  const [peer, another] = radio?.peers ?? [];
  if (!radio || !peer || another) return null;
  return { mac: peer.peer_mac, seen_as: airText(peer.peer_name ?? '').trim(), at: radio.at };
}

export function isMac(text: string): boolean {
  return /^[0-9a-f]{2}([:-]?)[0-9a-f]{2}(\1[0-9a-f]{2}){4}$/i.test(text.trim()) || /^[0-9a-f]{4}(\.[0-9a-f]{4}){2}$/i.test(text.trim());
}

/** What is still missing from an end, or `null` when it can be saved. */
export function endProblem(end: EndForm): string | null {
  if (end.known) {
    if (!end.device_id) return 'Choose the device.';
    if (!end.interface.trim()) return 'Name the radio interface.';
    return null;
  }
  return isMac(end.mac) ? null : 'Give the MAC address of the radio, such as 48:8F:5A:11:22:33.';
}

/** Why the two cannot be paired, beside what is missing from each. */
export function pairProblem(master: EndForm, slave: EndForm): string | null {
  if (!master.known && !slave.known) return 'At least one of the two must be in the inventory, or nothing could be read of the link.';
  if (master.known && slave.known && master.device_id && master.device_id === slave.device_id && master.interface.trim() === slave.interface.trim()) {
    return 'These are the same radio.';
  }
  if (!master.known && !slave.known && plainMac(master.mac) === plainMac(slave.mac)) return 'These are the same radio.';
  return null;
}

export function endInput(end: EndForm): LinkEndInput {
  if (end.known) return { device_id: end.device_id ?? undefined, interface: end.interface.trim() };
  const seen_as = end.seen_as.trim();
  return { mac: end.mac.trim(), ...(seen_as ? { seen_as } : {}) };
}
