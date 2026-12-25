/**
 * Bursts: one sound and one line for whatever is due together, and no more
 * than twelve sounds a minute — with what the limit held back said on the
 * strip.
 */

import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { composeBurst, RateLimit, type BurstItem } from './burst';
import { firing, screenChannel, screenHarness, T0 } from './harness.fixture';

beforeEach(() => {
  vi.useFakeTimers();
  vi.setSystemTime(T0);
});

afterEach(() => {
  vi.useRealTimers();
});

function item(patch: Partial<BurstItem>): BurstItem {
  return {
    key: String(Math.random()),
    alertId: 'a',
    slot: 0,
    kind: 'firing',
    severity: 'high',
    sound: 'alarm',
    stage: 'firing',
    own: false,
    line: null,
    ...patch,
  };
}

describe('bursts', () => {
  it('a burst plays one sound of the worst severity and no more than twelve a minute', async () => {
    // As data: the worst alert's sound, an alert's over a test's, and one line.
    expect(composeBurst([item({ severity: 'high' }), item({ severity: 'critical', sound: 'siren' }), item({ kind: 'test', severity: null, sound: 'chime' })]).sound?.sound).toBe('siren');
    expect(composeBurst([item({ severity: 'critical', sound: 'none' }), item({ severity: 'medium', sound: 'double' })]).sound?.sound).toBe('double');
    const spoken = ['critical', 'high', 'critical', 'medium', 'low'].map((severity) =>
      item({ severity: severity as BurstItem['severity'], line: `${severity} line.` }),
    );
    expect(composeBurst(spoken).line).toBe('5 new alerts, 2 critical.');
    expect(composeBurst(spoken.slice(0, 2)).line).toBe('critical line. high line.');
    const limit = new RateLimit(12, 60_000);
    const allowed = Array.from({ length: 14 }, (_, index) => limit.allow(index * 1_000));
    expect(allowed.filter(Boolean)).toHaveLength(12);
    expect(limit.allow(61_000)).toBe(true);

    // As heard: three alerts inside two seconds are one siren, and one spoken line.
    const screen = screenHarness({
      desktop: true,
      channels: [screenChannel('builtin.screens', {}, { speak: true, sounds: { critical: 'siren', high: 'alarm', medium: 'double', low: 'chime', info: 'none' } })],
    });
    screen.start();
    await vi.advanceTimersByTimeAsync(0);
    screen.announce(firing({ severity: 'high', rule_name: 'Interface down' }));
    await vi.advanceTimersByTimeAsync(700);
    screen.announce(firing({ severity: 'critical', rule_name: 'Device down' }));
    await vi.advanceTimersByTimeAsync(700);
    screen.announce(firing({ severity: 'high', rule_name: 'High CPU' }));
    await vi.advanceTimersByTimeAsync(2_000);
    expect(screen.sirens()).toBe(1);
    expect(screen.frequencies()).not.toContain(880);
    expect(screen.speech.lines).toEqual(['High alert: Interface down. Critical alert: Device down. High alert: High CPU.']);

    // Thirteen alerts three seconds apart: twelve sounds in the minute, and the strip counts the one held back.
    const busy = screenHarness({ desktop: true });
    busy.start();
    await vi.advanceTimersByTimeAsync(0);
    for (let index = 0; index < 13; index += 1) {
      busy.announce(firing({ severity: 'high' }));
      await vi.advanceTimersByTimeAsync(3_000);
    }
    expect(busy.frequencies().filter((frequency) => frequency === 880)).toHaveLength(12 * 3);
    expect(busy.store.getState().dropped).toBe(1);
    // A minute on, the count is gone and sound comes back.
    await vi.advanceTimersByTimeAsync(60_000);
    expect(busy.store.getState().dropped).toBe(0);
    busy.announce(firing({ severity: 'high' }));
    await vi.advanceTimersByTimeAsync(2_000);
    expect(busy.frequencies().filter((frequency) => frequency === 880)).toHaveLength(13 * 3);
  });
});
