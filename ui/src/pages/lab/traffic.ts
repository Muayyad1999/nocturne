/** Background traffic in words, and the form that describes some. */

import type { FlowPattern, FlowSpec } from '@/api/types/lab';
import { formatCount } from '@/lib/format';

/**
 * The markings a person chooses by name: what each is used for is what RFC
 * 4594 recommends. Any other number a flow carries is shown as it is.
 */
export const MARKINGS: readonly { dscp: number; name: string; use: string }[] = [
  { dscp: 0, name: 'DF', use: 'nothing special' },
  { dscp: 46, name: 'EF', use: 'voice' },
  { dscp: 34, name: 'AF41', use: 'video calls' },
  { dscp: 32, name: 'CS4', use: 'interactive video' },
  { dscp: 26, name: 'AF31', use: 'streaming video' },
  { dscp: 24, name: 'CS3', use: 'call signalling' },
  { dscp: 18, name: 'AF21', use: 'business applications' },
  { dscp: 16, name: 'CS2', use: 'network management' },
  { dscp: 10, name: 'AF11', use: 'bulk transfers' },
  { dscp: 8, name: 'CS1', use: 'whatever is left over' },
  { dscp: 48, name: 'CS6', use: 'routing protocols' },
];

export function markingName(dscp: number | undefined): string {
  const value = dscp ?? 0;
  return MARKINGS.find((marking) => marking.dscp === value)?.name ?? `DSCP ${value}`;
}

/** `in waves of 60 s`, `in bursts, 5 s on and 20 s off`; a steady one says so. */
export function patternWords(pattern: FlowPattern): string {
  if (pattern === 'constant') return 'steady';
  if ('sine' in pattern) return `in waves of ${pattern.sine.period_s} s`;
  return `in bursts, ${pattern.burst.on_s} s on and ${pattern.burst.off_s} s off`;
}

export type Shape = 'steady' | 'waves' | 'bursts';

export interface FlowDraft {
  src: string;
  dst: string;
  rate: string;
  /** Bits per second in one of the rate's unit. */
  unit: string;
  shape: Shape;
  period: string;
  on: string;
  off: string;
  dscp: string;
}

export const UNITS = [
  { value: '1000', label: 'kbit/s' },
  { value: '1000000', label: 'Mbit/s' },
  { value: '1000000000', label: 'Gbit/s' },
] as const;

/** What the simulator's rate can hold is more than this; no port in it is faster. */
const MOST_BPS = 1_000_000_000_000;

/** A day. */
const LONGEST_S = 86_400;

/** The flow a form describes, or what is wrong with it and where. */
export function flowOf(
  draft: FlowDraft,
): { flow: Pick<FlowSpec, 'src' | 'dst_ip' | 'bps' | 'pattern' | 'dscp'> } | { field: string; wrong: string } {
  if (!draft.src) return { field: 'src', wrong: 'Choose where it comes from.' };
  if (!draft.dst.trim()) return { field: 'dst_ip', wrong: 'Choose a device, or type an address.' };
  const rate = draft.rate.trim().replace(',', '.');
  const bps = Math.round(Number(rate) * Number(draft.unit));
  if (!/^\d+(\.\d+)?$/.test(rate) || bps < 1 || bps > MOST_BPS) {
    return { field: 'bps', wrong: `A number above zero, ${formatCount(1_000)} Gbit/s at most.` };
  }
  const seconds = (text: string, least: number): number | null => {
    const value = Number(text);
    return /^\d+$/.test(text.trim()) && value >= least && value <= LONGEST_S ? value : null;
  };
  let pattern: FlowPattern = 'constant';
  if (draft.shape === 'waves') {
    const period = seconds(draft.period, 1);
    if (period === null) return { field: 'period', wrong: `Whole seconds, from 1 to ${formatCount(LONGEST_S)}.` };
    pattern = { sine: { period_s: period } };
  } else if (draft.shape === 'bursts') {
    const on = seconds(draft.on, 1);
    if (on === null) return { field: 'on', wrong: `Whole seconds, from 1 to ${formatCount(LONGEST_S)}.` };
    const off = seconds(draft.off, 0);
    if (off === null) return { field: 'off', wrong: `Whole seconds, from 0 to ${formatCount(LONGEST_S)}.` };
    pattern = { burst: { on_s: on, off_s: off } };
  }
  return { flow: { src: draft.src, dst_ip: draft.dst.trim(), bps, pattern, dscp: Number(draft.dscp) } };
}
