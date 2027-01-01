/**
 * The figures a proposal was made with, beside the engine's own.
 *
 * Both sides reach the screen as whatever the score's documents hold: the
 * change engine passes them through and compares them itself (`agrees`). So
 * they are read here without a shape, every figure that is there is shown,
 * and one only one side has says so rather than disappearing or counting as a
 * difference.
 */

import type { Channel } from '@/api/types/changes';
import { EMPTY, formatNumber, formatPercent, formatRate } from '@/lib/format';
import { airText, channelText } from './words';

export interface FigureRow {
  /** Its path in the document: `best.ends.master.busy_snr_db`. */
  key: string;
  label: string;
  claimed: string;
  recomputed: string;
  /** As the two read on this screen. Where one side has no such figure, there is nothing to compare. */
  compared: 'the same' | 'differs' | 'one side only';
}

/** The names of the score's figures, in words. */
const FIGURE: Record<string, string> = {
  channel: 'Channel',
  q: 'Share of its need it would get',
  a: 'Score',
  harm: 'Taken from other links',
  base: 'What the link has now',
  gain: 'Gain',
  required: 'Gain needed',
  k_dfs: 'Cost of a radar channel',
  down_bps: 'Downlink',
  up_bps: 'Uplink',
  rate_bps: 'Rate',
  signal_dbm: 'Signal',
  quiet_snr_db: 'Signal to noise, quiet',
  busy_snr_db: 'Signal to noise, busy',
  busy: 'Time the channel is busy',
  detections: 'Radar detections',
  radar: 'Radar status',
  decision: 'Decision',
  best: 'Best channel',
  current: 'Channel now',
  evidence: 'Evidence',
  rank: 'Place',
};

const isRecord = (value: unknown): value is Record<string, unknown> =>
  typeof value === 'object' && value !== null && !Array.isArray(value);

function isChannel(value: Record<string, unknown>): value is Record<string, unknown> & Channel {
  return ['control_mhz', 'width_mhz', 'offset_mhz'].every((key) => typeof value[key] === 'number');
}

function numberText(key: string, value: number): string {
  if (key.endsWith('_bps')) return formatRate(value);
  if (key.endsWith('_dbm')) return `${formatNumber(value, { digits: 1 })}\u00a0dBm`;
  if (key.endsWith('_db')) return `${formatNumber(value, { digits: 1 })}\u00a0dB`;
  if (key.endsWith('_mhz')) return `${value}\u00a0MHz`;
  if (key.endsWith('_pct')) return formatPercent(value);
  return formatNumber(value, { digits: Number.isInteger(value) ? 0 : 3 });
}

function scalar(key: string, value: unknown): string {
  if (value === null || value === undefined) return EMPTY;
  if (typeof value === 'number') return numberText(key, value);
  if (typeof value === 'boolean') return value ? 'yes' : 'no';
  return airText(String(value));
}

/** Every figure of a document by its path, in the document's order. */
function flatten(value: unknown, path: string[], into: Map<string, string>): void {
  const key = path.join('.');
  const leaf = path[path.length - 1] ?? '';
  if (Array.isArray(value)) {
    if (value.some((item) => typeof item === 'object' && item !== null)) {
      value.forEach((item, index) => flatten(item, [...path, String(index + 1)], into));
    } else {
      into.set(key, value.length === 0 ? 'none' : value.map((item) => scalar(leaf, item)).join(', '));
    }
  } else if (isRecord(value)) {
    if (isChannel(value)) into.set(key, channelText(value));
    else for (const [name, item] of Object.entries(value)) flatten(item, [...path, name], into);
  } else {
    into.set(key, scalar(leaf, value));
  }
}

function labelOf(key: string): string {
  if (key === '') return 'Figure';
  const path = key.split('.').filter((part) => part !== 'ends');
  const leaf = path.pop() ?? '';
  const words = FIGURE[leaf] ?? leaf.replace(/_/g, ' ');
  return path.length === 0
    ? words
    : `${words} · ${path.map((part) => (FIGURE[part] ?? part.replace(/_/g, ' ')).toLowerCase()).join(' · ')}`;
}

/** Both sides, figure by figure: the engine's order first, then what only the proposer gave. */
export function figureRows(claimed: unknown, recomputed: unknown): FigureRow[] {
  const said = new Map<string, string>();
  const own = new Map<string, string>();
  if (claimed !== undefined && claimed !== null) flatten(claimed, [], said);
  if (recomputed !== undefined && recomputed !== null) flatten(recomputed, [], own);
  return [...new Set([...own.keys(), ...said.keys()])].map((key) => {
    const left = said.get(key);
    const right = own.get(key);
    return {
      key,
      label: labelOf(key),
      claimed: left ?? 'not given',
      recomputed: right ?? 'not worked out',
      compared: left === undefined || right === undefined ? 'one side only' : left === right ? 'the same' : 'differs',
    };
  });
}
