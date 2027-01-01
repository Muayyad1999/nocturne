import { describe, expect, it } from 'vitest';
import type { SeriesSummary } from '@/api/types/monitor';
import type { LinkDetail } from '@/api/types/radio';
import { link } from '../../../../tests/support/radio';
import { linkCharts, reportedSides, type LinkChart, type Recorded } from './lines';

const A = '48:8f:5a:00:00:01';
const B = '48:8f:5a:00:00:02';

function detail(slaveKnown = true): LinkDetail {
  return link({
    id: 'rl',
    master: { name: 'A', device_id: 'da', mac: A },
    slave: { name: 'B', ...(slaveKnown ? { device_id: 'db' } : {}), mac: B },
  }).detail;
}

function held(...entries: [metric: string, instance: string][]): SeriesSummary[] {
  return entries.map(([metric, instance]) => ({ metric, instance, latest: [0, 0] }));
}

function chart(charts: readonly LinkChart[], id: string): LinkChart {
  const found = charts.find((entry) => entry.id === id);
  if (!found) throw new Error(`there is no chart ${id}`);
  return found;
}

const BOTH: Recorded = [
  held(['radio.signal_dbm', `wlan1|${B}`], ['radio.quality_tx_pct', `wlan1|${B}`], ['radio.freq_mhz', 'wlan1']),
  held(['radio.signal_dbm', `wlan1|${A}`], ['radio.quality_tx_pct', `wlan1|${A}`], ['radio.freq_mhz', 'wlan1']),
];

describe('the lines of a link', () => {
  it('are one for each end, named by it, the master’s colour first on every chart', () => {
    const { lines } = chart(linkCharts(detail(), ['A', 'B'], BOTH), 'signal');
    expect(lines).toEqual([
      { device_id: 'da', metric: 'radio.signal_dbm', instance: `wlan1|${B}`, label: 'A', slot: 1 },
      { device_id: 'db', metric: 'radio.signal_dbm', instance: `wlan1|${A}`, label: 'B', slot: 2 },
    ]);
  });

  it('say of a figure with a direction which one it is', () => {
    const charts = linkCharts(detail(), ['A', 'B'], BOTH);
    expect(chart(charts, 'signal').of).toBe('as each end receives it');
    expect(chart(charts, 'quality').of).toBe('of what each end sends');
  });

  it('are of this peer and not of one the radio had before, however the device writes an address', () => {
    const recorded: Recorded = [
      held(['radio.signal_dbm', 'wlan1|48:8f:5a:00:00:99'], ['radio.signal_dbm', `wlan1|${B.toUpperCase().replaceAll(':', '-')}`]),
      undefined,
    ];
    const { lines } = chart(linkCharts(detail(), ['A', 'B'], recorded), 'signal');
    expect(lines.map((line) => line.instance)).toEqual(['wlan1|48-8F-5A-00-00-02']);
  });

  it('are of this radio and not of another one on the same device', () => {
    const recorded: Recorded = [held(['radio.signal_dbm', `wlan10|${B}`]), undefined];
    expect(chart(linkCharts(detail(), ['A', 'B'], recorded), 'signal').lines).toEqual([]);
  });

  it('draw the frequency once: a slave is on its master’s, and one line would hide the other', () => {
    const frequency = chart(linkCharts(detail(), ['A', 'B'], BOTH), 'frequency');
    expect(frequency.lines.map((line) => line.label)).toEqual(['A']);
    expect(frequency.of).toBe('of A');
    const slaveOnly = chart(linkCharts(detail(), ['A', 'B'], [[], BOTH[1]]), 'frequency');
    expect(slaveOnly.lines.map((line) => line.label)).toEqual(['B']);
  });
});

describe('an end without series of its own', () => {
  const recorded: Recorded = [
    held(['radio.signal_dbm', `wlan1|${B}`], ['radio.remote_signal_dbm', `wlan1|${B}`], ['radio.snr_db', `wlan1|${B}`]),
    undefined,
  ];

  it('is drawn from what the other end reports of it, in its own colour, and says so', () => {
    const charts = linkCharts(detail(false), ['A', 'B'], recorded);
    expect(chart(charts, 'signal').lines[1]).toEqual({
      device_id: 'da',
      metric: 'radio.remote_signal_dbm',
      instance: `wlan1|${B}`,
      label: 'B (reported)',
      slot: 2,
      reported: 1,
    });
    expect(reportedSides(charts)).toEqual([1]);
  });

  it('has no line where nobody reports the figure', () => {
    expect(chart(linkCharts(detail(false), ['A', 'B'], recorded), 'snr').lines.map((line) => line.label)).toEqual(['A']);
  });

  it('is reported by nobody once it has its own', () => {
    expect(reportedSides(linkCharts(detail(), ['A', 'B'], BOTH))).toEqual([]);
  });
});
