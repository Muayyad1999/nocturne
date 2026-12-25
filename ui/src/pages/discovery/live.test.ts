/**
 * A scan while it runs and after. The records are answers recorded from a
 * real engine (`recorded.fixture.ts`): a sweep that ended, one caught two
 * seconds in, the same one stopped, and a crawl.
 */

import { describe, expect, it } from 'vitest';
import { formatCount } from '@/lib/format';
import {
  countersOf,
  coverageLine,
  mergeFinds,
  nextLimit,
  progressLine,
  progressOf,
  scanLine,
  stateLabel,
  stateTone,
  streamedVisible,
} from './live';
import {
  CANCELLED_SCAN,
  CRAWL_SCAN,
  FINISHED_EVENT,
  FOUND_EVENT,
  RUNNING_JOB,
  RUNNING_SCAN,
  SNMP_IDENTIFIED,
  SWEEP_IGNORED,
  SWEEP_MANAGED,
  SWEEP_NEW,
  SWEEP_SCAN,
  SWEEP_TELNET_NEW,
} from './recorded.fixture';

describe('finds that stream in', () => {
  it('join the last read without repeating an address', () => {
    const merged = mergeFinds([SWEEP_TELNET_NEW], [FOUND_EVENT.host, SNMP_IDENTIFIED]);
    expect(merged.map((host) => host.address)).toEqual(['127.77.0.2', '127.77.0.3', '127.77.0.9']);
  });

  it('give way to a read of the same address, which knows where it stands now', () => {
    // The event was published while 127.77.0.2 was new; the read came after it was added.
    expect(FOUND_EVENT.host.address).toBe(SWEEP_MANAGED.address);
    const merged = mergeFinds([SWEEP_MANAGED], [FOUND_EVENT.host]);
    expect(merged).toHaveLength(1);
    expect(merged[0]?.device_id).toBe(SWEEP_MANAGED.device_id);
  });

  it('are left out of "only new" when they are not new', () => {
    expect(streamedVisible(SWEEP_NEW, true)).toBe(true);
    expect(streamedVisible(SWEEP_MANAGED, true)).toBe(false);
    expect(streamedVisible(SWEEP_IGNORED, true)).toBe(false);
    expect(streamedVisible(SWEEP_IGNORED, false)).toBe(true);
  });

  it('are ordered by address, numerically', () => {
    const late = { ...SWEEP_NEW, address: '127.77.0.10' };
    expect(mergeFinds([late], [SNMP_IDENTIFIED]).map((host) => host.address)).toEqual(['127.77.0.9', '127.77.0.10']);
  });
});

describe('the counters of a scan', () => {
  it('are not shown as zeroes while it runs: its record has none yet', () => {
    expect(RUNNING_SCAN.found).toBe(0);
    expect(countersOf(RUNNING_SCAN)).toBeNull();
  });

  it('say that "new" is what was new when it ran', () => {
    const counters = countersOf(SWEEP_SCAN) ?? [];
    const labels = counters.map((counter) => counter.label);
    expect(labels).toEqual(['Planned', 'Probed', 'Answered', 'Identified', 'New when it ran', 'Probes sent']);
    expect(counters.find((counter) => counter.label === 'New when it ran')?.value).toBe(formatCount(SWEEP_SCAN.new));
    expect(counters.find((counter) => counter.label === 'Answered')?.detail).toMatch(/did not answer is not in the list/);
  });

  it('count candidates and finds, not addresses that answered, for a crawl', () => {
    // A crawl's finds include candidates that never answered (or were never probed).
    const labels = (countersOf(CRAWL_SCAN) ?? []).map((counter) => counter.label);
    expect(labels).toEqual(['Candidates', 'Probed', 'Finds', 'Identified', 'New when it ran', 'Probes sent']);
  });

  it('read as one line in the list of scans', () => {
    expect(scanLine(SWEEP_SCAN)).toBe('3 of 6 addresses answered · 3 new then');
    expect(scanLine(RUNNING_SCAN)).toBe('Running…');
    expect(scanLine(CRAWL_SCAN)).toBe('18 finds · 3 new then');
    expect(scanLine({ ...CANCELLED_SCAN, state: 'failed' })).toBe('Failed before anything answered');
  });
});

describe('the progress of a running scan', () => {
  it('comes from its job', () => {
    const progress = progressOf(RUNNING_JOB);
    expect(progress).toEqual({ done: 0, total: 14, message: '' });
    expect(progress && progressLine('sweep', progress)).toBe('0 of 14 addresses probed');
  });

  it('is not a fraction for a crawl, whose total grows as it goes', () => {
    expect(progressLine('crawl', { done: 1, total: 3, message: '' })).toBe('1 of 3 devices read so far');
    expect(progressLine('crawl', { done: 0, total: 0, message: '' })).toBe('Reading the first devices');
  });

  it('is unknown, not zero, until the job has answered', () => {
    expect(progressOf(undefined)).toBeNull();
  });
});

describe('the state of a scan', () => {
  it('is named and toned, and a state the engine adds later reads as itself', () => {
    expect(stateLabel(CANCELLED_SCAN.state)).toBe('Stopped');
    expect(stateTone(CANCELLED_SCAN.state)).toBe('idle');
    expect(stateLabel(FINISHED_EVENT.summary.state)).toBe('Finished');
    expect(stateLabel('paused')).toBe('paused');
    expect(stateTone('paused')).toBe('idle');
  });
});

describe('a capped list', () => {
  it('says how much of the whole it shows', () => {
    expect(coverageLine(3, 3)).toBeNull();
    expect(coverageLine(1_000, 4_096)).toBe(`Showing ${formatCount(1_000)} of ${formatCount(4_096)} finds`);
  });

  it('asks for more a page at a time, up to what one read can give', () => {
    expect(nextLimit(1_000, 4_096)).toBe(2_000);
    expect(nextLimit(4_000, 4_096)).toBe(5_000);
    expect(nextLimit(5_000, 9_000)).toBeNull();
    expect(nextLimit(1_000, 800)).toBeNull();
  });
});
