/**
 * Bursts: one sound and one line for whatever is due together, and no more
 * than twelve sounds a minute — with what the limit held back said on the
 * strip.
 */

import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { BURST_MS, BurstQueue, composeBurst, RateLimit, type BurstItem } from './burst';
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
    const allowed = Array.from({ length: 14 }, (_, index) => limit.allow(index * 1_000, 1));
    expect(allowed.filter(Boolean)).toHaveLength(12);
    expect(limit.allow(61_000, 1)).toBe(true);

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
    await vi.advanceTimersByTimeAsync(2_000);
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

  it('an alert outranks a test, and a test what is over, whatever their severities and their order', () => {
    const low = item({ severity: 'low', sound: 'chime' });
    const test = item({ kind: 'test', alertId: null, severity: null, slot: null, sound: 'siren' });
    const over = item({ kind: 'resolved', severity: 'critical', slot: null, sound: 'double' });
    for (const items of [[low, test, over], [over, test, low]]) expect(composeBurst(items).sound).toBe(low);
    for (const items of [[test, over], [over, test]]) expect(composeBurst(items).sound).toBe(test);
    expect(composeBurst([item({ kind: 'repeat', severity: 'medium' }), low]).sound?.severity).toBe('medium');
  });

  it('knows which alerts its sound and its line are for', () => {
    const ids = (alerts: ReadonlySet<string> | null) => alerts && [...alerts];
    const forWhom = (...items: BurstItem[]) => {
      const composed = composeBurst(items);
      return { sound: ids(composed.soundFor), line: ids(composed.lineFor) };
    };
    const news = item({ alertId: 'a', line: 'High alert: Interface down.' });
    const again = item({ alertId: 'b', kind: 'repeat', slot: 3 });
    const over = item({ alertId: 'c', kind: 'resolved', slot: null, line: 'Resolved: High CPU.' });
    const test = item({ alertId: null, kind: 'test', severity: null, slot: null, line: 'This is a test.' });
    expect(forWhom(news, again)).toEqual({ sound: ['a', 'b'], line: ['a'] });
    // Nobody can answer what is over, or a test: they keep no siren going, and their words are said whole.
    expect(forWhom(news, again, over)).toEqual({ sound: ['a', 'b'], line: null });
    expect(forWhom(test, news)).toEqual({ sound: ['a'], line: null });
    expect(forWhom(over, test)).toEqual({ sound: null, line: null });
  });

  it('gathers for two seconds from the first, each thing once, and not after the page is closed', async () => {
    const bursts: string[][] = [];
    const queue = new BurstQueue((items) => void bursts.push(items.map((each) => each.key)));
    expect(queue.collecting).toBe(false);
    queue.add(item({ key: 'a:0', alertId: 'a' }));
    queue.add(item({ key: 'a:0', alertId: 'a' }));
    await vi.advanceTimersByTimeAsync(BURST_MS - 1);
    queue.add(item({ key: 'b:0', alertId: 'b' }));
    expect(['a:0', 'b:0', 'b:1'].map((key) => queue.has(key))).toEqual([true, true, false]);
    expect([bursts, queue.collecting]).toEqual([[], true]);
    await vi.advanceTimersByTimeAsync(1);
    expect([bursts, queue.collecting]).toEqual([[['a:0', 'b:0']], false]);

    queue.add(item({ key: 'b:1', alertId: 'b' }));
    await vi.advanceTimersByTimeAsync(BURST_MS);
    expect(bursts.slice(1)).toEqual([['b:1']]);
    queue.add(item({ key: 'b:2', alertId: 'b' }));
    queue.dispose();
    await vi.advanceTimersByTimeAsync(BURST_MS);
    expect(bursts).toHaveLength(2);
  });

  it('counts an alert once, however many of its sounds the limit held back', async () => {
    const screen = screenHarness({ desktop: true, channels: [screenChannel('builtin.screens', {}, { repeat_every_s: 30 })] });
    screen.start();
    await vi.advanceTimersByTimeAsync(0);
    for (let index = 0; index < 12; index += 1) {
      const before = firing();
      screen.announce(before);
      await vi.advanceTimersByTimeAsync(2_050);
      screen.change({ ...before, state: 'acknowledged' });
      await vi.advanceTimersByTimeAsync(50);
    }
    // The minute is full: neither its notice nor its first repeat finds room.
    screen.announce(firing());
    await vi.advanceTimersByTimeAsync(34_000);
    expect(screen.sirens()).toBe(12);
    expect(screen.store.getState().dropped).toBe(1);
  });

  it('a dozen sounds in a minute do not use up the one for something worse', async () => {
    const screen = screenHarness({ desktop: true });
    screen.start();
    await vi.advanceTimersByTimeAsync(0);
    // A site comes back, one switch after the other; then the core goes down.
    for (let index = 0; index < 12; index += 1) {
      screen.change(firing({ severity: 'high', state: 'resolved', resolved_at: Date.now() }), 'resolved');
      await vi.advanceTimersByTimeAsync(2_100);
    }
    expect(screen.frequencies()).toHaveLength(24);
    screen.announce(firing());
    await vi.advanceTimersByTimeAsync(2_000);
    expect(screen.sirens()).toBe(1);
    // That is one more, not a minute without a limit: what is no worse than it waits.
    screen.announce(firing());
    screen.announce(firing({ severity: 'high' }));
    await vi.advanceTimersByTimeAsync(2_000);
    expect(screen.sirens()).toBe(1);
    expect(screen.store.getState().dropped).toBe(2);
  });

  it('a site that comes back is one line, not one for each alert that resolved', async () => {
    const resolved = item({ kind: 'resolved', stage: 'resolved', slot: null, sound: 'chime', line: 'Resolved: Device down.' });
    const news = item({ severity: 'critical', line: 'Critical alert: Device down.' });
    expect(composeBurst([resolved, resolved, news]).line).toBe('Resolved: Device down. Resolved: Device down. Critical alert: Device down.');
    expect(composeBurst([resolved, resolved, news, news]).line).toBe('2 new alerts, 2 critical. 2 alerts resolved.');
    expect(composeBurst([news, resolved, resolved, resolved, resolved]).line).toBe('1 new alert, 1 critical. 4 alerts resolved.');
    // A test is said whatever else is due: somebody is listening for it.
    const test = item({ kind: 'test', alertId: null, severity: null, line: 'This is a test.' });
    expect(composeBurst([resolved, resolved, resolved, test]).line).toBe('3 alerts resolved. This is a test.');

    const screen = screenHarness({ desktop: true, channels: [screenChannel('builtin.screens', {}, { speak: true })] });
    screen.start();
    await vi.advanceTimersByTimeAsync(0);
    for (let index = 0; index < 40; index += 1) {
      screen.change(firing({ severity: 'high', state: 'resolved', resolved_at: Date.now() }), 'resolved');
    }
    await vi.advanceTimersByTimeAsync(4_000);
    expect(screen.speech.lines).toEqual(['40 alerts resolved.']);
    expect(screen.frequencies()).toEqual([1318.51, 1046.5]);
  });

  it("a clock that is set back does not count yesterday's sounds against this minute", () => {
    const limit = new RateLimit(12, 60_000);
    for (let index = 0; index < 12; index += 1) limit.allow(T0 + index, 0);
    expect(limit.allow(T0 + 20, 0)).toBe(false);
    expect(limit.allow(T0 - 3_600_000, 0)).toBe(true);
  });
});
