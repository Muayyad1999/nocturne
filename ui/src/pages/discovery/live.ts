/**
 * A scan while it runs and after: merging what streams in with what is read,
 * and saying what the counters are counts *of*.
 *
 * Two sources describe a running scan and neither is complete. `discovery.found`
 * streams each answering host as it answers, up to a cap the engine sets (200)
 * so a /16 does not flood a bus every window shares; past the cap
 * `discovery.progress` carries only counters and the finds are in
 * `discovery.scan_get`, which serves the live set. So the table is the union
 * of the last read and what streamed in since, keyed by address — and the
 * job (`jobs.changed`) is the progress, because the scan's own record is only
 * written when it ends.
 *
 * The record's counters are what the scan saw *when it ran*. "New" in
 * particular goes stale the moment someone adds or ignores a find, while the
 * finds themselves are re-read against the inventory every time; the header
 * says which is which instead of showing a stale "3 new" over a table with
 * one new row in it.
 */

import type { Job } from '@/api/types/core';
import type { Found, Scan, ScanKind, ScanState } from '@/api/types/discovery';
import type { StatusTone } from '@/design/tone';
import { formatCount, plural } from '@/lib/format';
import { compareIp } from '@/lib/net';

/**
 * The finds to show: the last read, plus what has streamed in since that the
 * read did not have yet. A read wins over an event for the same address,
 * because a read has been checked against the inventory and the ignore list
 * as they are now.
 */
export function mergeFinds(read: readonly Found[], streamed: readonly Found[]): Found[] {
  const byAddress = new Map<string, Found>();
  for (const host of streamed) byAddress.set(host.address, host);
  for (const host of read) byAddress.set(host.address, host);
  return [...byAddress.values()].sort((a, b) => compareIp(a.address, b.address));
}

/**
 * Whether a streamed find belongs in a filtered view. Only "only new" can be
 * judged here; a free-text query is the engine's to match, so while one is
 * typed the table shows reads only.
 */
export function streamedVisible(host: Found, onlyNew: boolean): boolean {
  if (!onlyNew) return true;
  return !host.device_id && !host.ignored;
}

// ------------------------------------------------------------------ state

export const STATE_LABEL: Record<ScanState, string> = {
  running: 'Running',
  finished: 'Finished',
  cancelled: 'Stopped',
  failed: 'Failed',
};

export const STATE_TONE: Record<ScanState, StatusTone> = {
  running: 'info',
  finished: 'ok',
  cancelled: 'idle',
  failed: 'crit',
};

export const KIND_LABEL: Record<ScanKind, string> = {
  sweep: 'Sweep',
  crawl: 'Crawl',
};

/** The engine writes `state` as a string; anything it adds later reads as itself. */
export function stateLabel(state: string): string {
  return (STATE_LABEL as Record<string, string>)[state] ?? state;
}

export function stateTone(state: string): StatusTone {
  return (STATE_TONE as Record<string, StatusTone>)[state] ?? 'idle';
}

export function kindLabel(kind: string): string {
  return (KIND_LABEL as Record<string, string>)[kind] ?? kind;
}

// --------------------------------------------------------------- progress

export interface Progress {
  done: number;
  /** `0` while the amount of work is not known yet (a crawl learns it level by level). */
  total: number;
  /** What the job is doing now, in the engine's words; empty when it says nothing. */
  message: string;
}

/** Progress of a running scan: the job's, since the scan record is written at the end. */
export function progressOf(job: Pick<Job, 'done' | 'total' | 'message'> | undefined): Progress | null {
  if (!job) return null;
  return { done: job.done, total: job.total, message: job.message };
}

/**
 * "4 of 254 addresses probed" for a sweep, "2 devices read" for a crawl —
 * a crawl's total grows as it finds more devices to read, so it is not
 * offered as a fraction of anything.
 */
export function progressLine(kind: string, progress: Progress): string {
  if (kind === 'crawl') {
    return progress.total > 0
      ? `${formatCount(progress.done)} of ${plural(progress.total, 'device')} read so far`
      : 'Reading the first devices';
  }
  return progress.total > 0
    ? `${formatCount(progress.done)} of ${plural(progress.total, 'address', 'addresses')} probed`
    : 'Starting';
}

// --------------------------------------------------------------- counters

export interface Counter {
  label: string;
  value: string;
  /** A sentence for the tooltip: what exactly is being counted. */
  detail: string;
}

/**
 * The scan's counters as it recorded them when it ended. A running scan's
 * record has none yet, so there are none to show — not zeroes.
 */
export function countersOf(scan: Scan): Counter[] | null {
  if (scan.state === 'running') return null;
  const crawl = scan.kind === 'crawl';
  const counters: Counter[] = [
    crawl
      ? {
          label: 'Candidates',
          value: formatCount(scan.planned),
          detail: 'Addresses the devices it read had in their tables.',
        }
      : {
          label: 'Planned',
          value: formatCount(scan.planned),
          detail: 'Addresses the sweep set out to probe.',
        },
    {
      label: 'Probed',
      value: formatCount(scan.probed),
      detail: crawl
        ? 'Candidates probed; one already in the inventory is not probed.'
        : 'Addresses probed before it ended.',
    },
    crawl
      ? {
          label: 'Finds',
          value: formatCount(scan.found),
          detail: 'Every candidate, whether it answered or not: the devices read reported it.',
        }
      : {
          label: 'Answered',
          value: formatCount(scan.found),
          detail: 'Addresses that answered something. One that did not answer is not in the list.',
        },
    {
      label: 'Identified',
      value: formatCount(scan.identified),
      detail: 'Finds a device type was matched to.',
    },
    {
      label: 'New when it ran',
      value: formatCount(scan.new),
      detail: 'Neither in the inventory nor ignored at the time. The table says where each stands now.',
    },
    {
      label: 'Probes sent',
      value: formatCount(scan.probes_sent),
      detail: 'Echo requests, TCP connections and SNMP requests actually sent.',
    },
  ];
  return counters;
}

/** One line for the list of scans: what it found, as it ran. */
export function scanLine(scan: Scan): string {
  if (scan.state === 'running') return 'Running…';
  if (scan.state === 'failed' && scan.found === 0) return 'Failed before anything answered';
  const answered =
    scan.kind === 'crawl'
      ? `${plural(scan.found, 'find')}`
      : `${formatCount(scan.found)} of ${plural(scan.planned, 'address', 'addresses')} answered`;
  return `${answered} · ${formatCount(scan.new)} new then`;
}

// --------------------------------------------------------------- coverage

/**
 * "Showing 1 000 of 4 096 finds" when the table holds less than the engine
 * has, else null. A capped list that does not say so reads as the whole.
 */
export function coverageLine(shown: number, total: number): string | null {
  if (shown >= total) return null;
  return `Showing ${formatCount(shown)} of ${plural(total, 'find')}`;
}

/** The engine pages `scan_get` at most this many finds at a time. */
export const MAX_PAGE = 5_000;
/** Finds read per step of *Load more*. */
export const PAGE = 1_000;

/** The next limit to ask for, or null when the engine will give no more in one read. */
export function nextLimit(limit: number, total: number): number | null {
  if (limit >= total || limit >= MAX_PAGE) return null;
  return Math.min(limit + PAGE, MAX_PAGE);
}
