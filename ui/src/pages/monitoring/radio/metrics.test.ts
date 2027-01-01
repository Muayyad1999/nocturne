/** The radio series in the words and units of the charts (`vocab.ts`). */

import { describe, expect, it } from 'vitest';
import type { MetricName } from '@/api/types/monitor';
import { instanceLabel, metricFormat, metricLabel, metricMax, metricRoom, seriesLabel } from '../vocab';

/** Every radio series of the contract; `satisfies` makes one that is left out not compile. */
const NAMES = Object.keys({
  'radio.freq_mhz': 1,
  'radio.width_mhz': 1,
  'radio.noise_dbm': 1,
  'radio.peers': 1,
  'radio.clock_ms': 1,
  'radio.signal_dbm': 1,
  'radio.remote_signal_dbm': 1,
  'radio.snr_db': 1,
  'radio.quality_tx_pct': 1,
  'radio.quality_rx_pct': 1,
  'radio.per_pct': 1,
  'radio.tx_rate_bps': 1,
  'radio.rx_rate_bps': 1,
  'radio.retry_pct': 1,
  'radio.peer_uptime_s': 1,
} satisfies Record<Extract<MetricName, `radio.${string}`>, 1>);

describe('a series read off a radio', () => {
  it('has a name of its own on screen, and says what it is of', () => {
    for (const name of NAMES) {
      expect(metricLabel(name), name).not.toBe(name);
      expect(instanceLabel(name), name).toMatch(/^Radio/);
    }
    expect(new Set(NAMES.map(metricLabel)).size, 'no two are called the same').toBe(NAMES.length);
  });

  it('names its radio and its peer, not the way the store writes the two', () => {
    expect(seriesLabel('radio.signal_dbm', 'wlan1|48:8f:5a:00:00:02')).toBe('Signal · wlan1 to 48:8f:5a:00:00:02');
    // An interface of another kind may have that sign in its own name.
    expect(seriesLabel('if.util_pct', 'a|b')).toBe('Utilisation · a|b');
  });

  it('is in the unit it was read in: a channel is written 5745, and not 5 745', () => {
    expect(metricFormat('radio.freq_mhz')(5745)).toBe('5745\u00a0MHz');
    expect(metricFormat('radio.signal_dbm')(-58)).toBe('\u221258\u00a0dBm');
    expect(metricFormat('radio.snr_db')(41.26)).toBe('41.3\u00a0dB');
    // An average that is a whole number but for the arithmetic is a whole number.
    expect(metricFormat('radio.freq_mhz')(5744.99)).toBe('5745\u00a0MHz');
    expect(metricFormat('radio.peer_uptime_s')(7_200)).toBe('2h');
  });

  it('that was never measured is a dash and no zero', () => {
    for (const name of NAMES) expect(metricFormat(name)(null), name).toBe('\u2014');
  });

  it('starts its axis at zero only where zero means something', () => {
    // No signal is 0 dBm, and no frequency is 0 MHz.
    for (const name of ['radio.freq_mhz', 'radio.noise_dbm', 'radio.signal_dbm', 'radio.remote_signal_dbm']) {
      expect(metricRoom(name), name).toBeGreaterThan(0);
    }
    for (const name of ['radio.snr_db', 'radio.quality_tx_pct', 'radio.tx_rate_bps', 'radio.per_pct', 'if.in_bps']) {
      expect(metricRoom(name), name).toBeUndefined();
    }
    expect(metricMax('radio.quality_tx_pct')).toBe(100);
  });
});
