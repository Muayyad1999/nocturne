/**
 * Slots, the cap, snoozes, reloads and engine time — through a running
 * screen whose clock, timers and audio are stand-ins, so what is heard is
 * what the oscillators were asked to play.
 */

import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { EngineClock } from './clock';
import { HEARD_KEY } from './memory';
import { DEFAULT_SCREEN, firing, screenChannel, screenHarness, T0 } from './harness.fixture';
import { AHEAD_MS, dueSlot, FRESH_MS, heardOf, settleHeard, slotAt, slotCount, slotMoment, slotOutsideSnooze, snoozedAt, soundStopped } from './schedule';

const MINUTE = 60_000;
const EVERY_MINUTE_THREE_TIMES = [screenChannel('builtin.screens', {}, { repeat_every_s: 60, repeat_max: 3 })];

beforeEach(() => {
  vi.useFakeTimers();
  vi.setSystemTime(T0);
});

afterEach(() => {
  vi.useRealTimers();
});

describe('the slots of an alert', () => {
  const critical = firing({ severity: 'critical', notified_at: T0 });

  it('are one for a channel that never repeats, for one that rings once, and below the severity repeats are for', () => {
    for (const [settings, severity] of [
      [{ ...DEFAULT_SCREEN, repeat_every_s: 0 }, 'critical'],
      [{ ...DEFAULT_SCREEN, repeat_max: 1 }, 'critical'],
      [DEFAULT_SCREEN, 'high'],
    ] as const) {
      const alert = { ...critical, severity };
      expect(slotCount(alert, settings)).toBe(1);
      // It sounds in the two minutes after its notice, and then no more; its sound did not "stop", it rang.
      expect([0, FRESH_MS - 1, FRESH_MS, 5 * MINUTE].map((ms) => slotAt(alert, settings, T0 + ms))).toEqual([0, 0, null, null]);
      expect(soundStopped(alert, settings, T0 + 5 * MINUTE, { of: T0, slot: 0, rang: 1, at: T0 })).toBe(false);
    }
    expect(slotCount(critical, DEFAULT_SCREEN)).toBe(10);
    // Repeats for high and worse are for high too.
    expect(slotCount({ severity: 'high' }, { ...DEFAULT_SCREEN, repeat_min_severity: 'high' })).toBe(10);
    expect(slotCount({ severity: 'medium' }, { ...DEFAULT_SCREEN, repeat_min_severity: 'high' })).toBe(1);
  });

  it('do not exist for an alert nobody was told of', () => {
    const untold = { ...critical, notified_at: null };
    expect(slotAt(untold, DEFAULT_SCREEN, T0)).toBeNull();
    expect(slotMoment(untold, DEFAULT_SCREEN, 1)).toBeNull();
    expect(dueSlot(untold, DEFAULT_SCREEN, T0, undefined)).toBeNull();
    expect(soundStopped(untold, DEFAULT_SCREEN, T0, undefined)).toBe(false);
  });

  it('pass in silence while a snooze covers their moment, the one it ends at excepted', () => {
    const snoozed = { ...critical, snoozed_until: T0 + 2 * MINUTE };
    expect(slotMoment(critical, DEFAULT_SCREEN, 2)).toBe(T0 + 2 * MINUTE);
    expect([0, 1, 2, 3].map((slot) => slotOutsideSnooze(snoozed, DEFAULT_SCREEN, slot))).toEqual([false, false, true, true]);
    expect([0, 1, 2].map((slot) => slotOutsideSnooze(critical, DEFAULT_SCREEN, slot))).toEqual([true, true, true]);
    expect([-1, 0].map((ms) => snoozedAt(snoozed, T0 + 2 * MINUTE + ms))).toEqual([true, false]);
    expect(snoozedAt(critical, T0)).toBe(false);
    expect(dueSlot(snoozed, DEFAULT_SCREEN, T0 + 2 * MINUTE - 1, undefined)).toBeNull();
    expect(dueSlot(snoozed, DEFAULT_SCREEN, T0 + 2 * MINUTE, undefined)).toBe(2);
  });

  it('are put right when they were counted by a clock minutes ahead, and left alone when it was only a moment', () => {
    const heard = (slot: number) => ({ of: T0, slot, rang: 1, at: T0 });
    const now = T0 + 1.5 * MINUTE;
    expect(settleHeard(critical, DEFAULT_SCREEN, now, heard(4))).toEqual({ of: T0, slot: 1, rang: 1, at: T0 });
    // Played by another tab whose estimate is a hair ahead of this one's.
    const early = T0 + 2 * MINUTE - AHEAD_MS;
    expect(settleHeard(critical, DEFAULT_SCREEN, early, heard(2))).toEqual(heard(2));
    expect(settleHeard(critical, DEFAULT_SCREEN, now, heard(0))).toEqual(heard(0));
    expect(settleHeard(critical, DEFAULT_SCREEN, now, undefined)).toBeUndefined();
    expect(settleHeard(critical, DEFAULT_SCREEN, T0 + 20 * MINUTE, heard(9))).toEqual(heard(9));
    // Nor when the channel has fewer repeats since, and engine time is in none of them.
    expect(settleHeard(critical, { ...DEFAULT_SCREEN, repeat_max: 3 }, T0 + 5 * MINUTE, heard(9))).toEqual(heard(9));
  });

  it('have stopped once the last is over or done with', () => {
    const last = { of: T0, slot: 9, rang: 10, at: T0 + 9 * MINUTE };
    expect(soundStopped(critical, DEFAULT_SCREEN, T0 + 9 * MINUTE + 1, last)).toBe(true);
    expect(soundStopped(critical, DEFAULT_SCREEN, T0 + 9 * MINUTE + 1, { ...last, slot: 8 })).toBe(false);
    expect(soundStopped(critical, DEFAULT_SCREEN, T0 + 10 * MINUTE, { ...last, slot: 3 })).toBe(true);
    expect(soundStopped(critical, DEFAULT_SCREEN, T0 + MINUTE, undefined)).toBe(false);
  });
});

it('what rang for one notice says nothing about the next of the same alert', () => {
  const heard = { of: T0, slot: 9, rang: 10, at: T0 + 9 * MINUTE };
  expect(heardOf({ notified_at: T0 }, heard)).toBe(heard);
  expect(heardOf({ notified_at: T0 + 60 * MINUTE }, heard)).toBeUndefined();
  expect(heardOf({ notified_at: T0 }, undefined)).toBeUndefined();
});

describe('the schedule', () => {
  it('repeats at fixed slots from the announcement until the cap', async () => {
    const settings = EVERY_MINUTE_THREE_TIMES[0]!.screen!;
    const alert = firing({ notified_at: T0 });
    expect([0, 59_999, MINUTE, 2 * MINUTE + 59_999, 3 * MINUTE].map((ms) => slotAt(alert, settings, T0 + ms))).toEqual([0, 0, 1, 2, null]);

    const screen = screenHarness({ desktop: true, channels: EVERY_MINUTE_THREE_TIMES });
    screen.start();
    await vi.advanceTimersByTimeAsync(0);
    screen.announce(alert);
    await vi.advanceTimersByTimeAsync(2_000);
    expect(screen.sirens()).toBe(1);
    expect(screen.status(alert.id)).toBe('Rang here 1 of 3 times · just now');

    await vi.advanceTimersByTimeAsync(MINUTE);
    expect(screen.sirens()).toBe(2);
    await vi.advanceTimersByTimeAsync(MINUTE);
    expect(screen.sirens()).toBe(3);
    expect(screen.status(alert.id)).toBe("Sound stopped after the channel's 3 rings; still firing, not acknowledged");

    // The cap holds; the strip keeps naming the alert.
    await vi.advanceTimersByTimeAsync(10 * MINUTE);
    expect(screen.sirens()).toBe(3);
    expect(screen.lines().map((line) => line.key)).toEqual([alert.id]);
  });

  it('a slot missed while away is skipped, never played late', async () => {
    const settings = screenChannel('builtin.screens').screen!;
    const alert = firing({ notified_at: T0 - 3.5 * MINUTE });
    // Slot 1 was played; 2 passed while this screen was away; 3 is the one it is in.
    expect(dueSlot(alert, settings, T0, { of: alert.notified_at, slot: 1, rang: 2, at: T0 - 2.5 * MINUTE })).toBe(3);

    const screen = screenHarness({ desktop: true, firing: [alert] });
    screen.storage.setItem(HEARD_KEY, JSON.stringify({ [alert.id]: { of: alert.notified_at, slot: 1, rang: 2, at: T0 - 2.5 * MINUTE } }));
    screen.start();
    await vi.advanceTimersByTimeAsync(2_000);
    expect(screen.sirens()).toBe(1);
    expect(JSON.parse(screen.storage.getItem(HEARD_KEY) ?? '{}')[alert.id]).toMatchObject({ slot: 3, rang: 3 });
    expect(screen.status(alert.id)).toBe('Rang here 3 of 10 times · just now');
    // The next one is slot 4, at its own moment.
    await vi.advanceTimersByTimeAsync(0.5 * MINUTE - 3_000);
    expect(screen.sirens()).toBe(1);
    await vi.advanceTimersByTimeAsync(3_000);
    expect(screen.sirens()).toBe(2);
  });

  it('a reload plays only the current slot and fresh alerts without repeats', async () => {
    const repeatingHeard = firing({ notified_at: T0 - 2.5 * MINUTE }); // slot 2, already played here
    const repeatingNew = firing({ notified_at: T0 - 30_000 }); // slot 0, never played here
    const freshHigh = firing({ severity: 'high', notified_at: T0 - 1 * MINUTE }); // no repeats, 1 min old
    const staleHigh = firing({ severity: 'high', notified_at: T0 - 5 * MINUTE }); // no repeats, 5 min old
    const screen = screenHarness({ desktop: true, firing: [repeatingHeard, repeatingNew, freshHigh, staleHigh] });
    screen.storage.setItem(HEARD_KEY, JSON.stringify({ [repeatingHeard.id]: { of: repeatingHeard.notified_at, slot: 2, rang: 3, at: T0 - 80_000 } }));
    screen.start();
    await vi.advanceTimersByTimeAsync(2_000);

    expect(screen.calls).toEqual([{ method: 'alerts.list', params: { state: 'firing', limit: 2000 } }]);
    // Everything due at once is one sound, the worst's: one siren, no alarm.
    expect(screen.sirens()).toBe(1);
    expect(screen.frequencies()).not.toContain(880);
    expect(screen.status(repeatingHeard.id)).toBe('Rang here 3 of 10 times · 1 min ago');
    expect(screen.status(repeatingNew.id)).toBe('Rang here 1 of 10 times · just now');
    expect(screen.status(freshHigh.id)).toBe('Rang here · just now');
    expect(screen.status(staleHigh.id)).toMatch(/^Announced at \d\d:\d\d while this screen was closed$/);
    // Opening Nocturne never sets off every open alert: four lines, one sound.
    expect(screen.lines()).toHaveLength(4);
  });

  it('stops at once when the alert is acknowledged, snoozed or resolved', async () => {
    const screen = screenHarness({ desktop: true });
    screen.start();
    await vi.advanceTimersByTimeAsync(0);

    const acked = firing();
    screen.announce(acked);
    await vi.advanceTimersByTimeAsync(1_000);
    screen.change({ ...acked, state: 'acknowledged', acked_at: Date.now() });
    await vi.advanceTimersByTimeAsync(2_000);
    expect(screen.frequencies()).toEqual([]);
    expect(screen.lines()).toEqual([]);

    const snoozed = firing();
    screen.announce(snoozed);
    await vi.advanceTimersByTimeAsync(2_000);
    expect(screen.sirens()).toBe(1);
    screen.change({ ...snoozed, snoozed_until: Date.now() + 60 * MINUTE });
    await vi.advanceTimersByTimeAsync(5 * MINUTE);
    expect(screen.sirens()).toBe(1);
    expect(screen.lines()).toEqual([]);

    const resolved = firing();
    screen.announce(resolved);
    await vi.advanceTimersByTimeAsync(2_000);
    expect(screen.sirens()).toBe(2);
    screen.change({ ...resolved, state: 'resolved', resolved_at: Date.now() }, 'resolved');
    expect(screen.lines()).toMatchObject([{ kind: 'resolved', status: 'Resolved' }]);
    await vi.advanceTimersByTimeAsync(5 * MINUTE);
    expect(screen.sirens()).toBe(2);
    // The resolved notice played the chime backwards, E6 then C6, once.
    expect(screen.frequencies().filter((frequency) => frequency > 1000)).toEqual([1318.51, 1046.5]);
    expect(screen.lines()).toEqual([]);
  });

  it('slots due after a snooze ends sound, and those during it do not', async () => {
    const screen = screenHarness({ desktop: true });
    screen.start();
    await vi.advanceTimersByTimeAsync(0);
    const alert = firing({ notified_at: T0 });
    screen.announce(alert);
    await vi.advanceTimersByTimeAsync(2_000);
    expect(screen.sirens()).toBe(1);

    // Snoozed until 2.5 minutes after the notice: slots 1 and 2 pass in silence.
    screen.change({ ...alert, snoozed_until: T0 + 2.5 * MINUTE });
    await vi.advanceTimersByTimeAsync(2.5 * MINUTE);
    expect(screen.sirens()).toBe(1);
    // No event says the snooze ended: the screen sees it in engine time, and
    // the alert is back on the strip; slot 3, after the snooze, sounds.
    await vi.advanceTimersByTimeAsync(5_000);
    expect(screen.lines().map((line) => line.key)).toEqual([alert.id]);
    await vi.advanceTimersByTimeAsync(0.5 * MINUTE);
    expect(screen.sirens()).toBe(2);
  });

  it("slots follow engine time when this screen's clock is minutes off", async () => {
    const clock = new EngineClock(() => 1_000_000);
    clock.observe(1_000_000 - 300_000 - 40);
    clock.observe(1_000_000 - 300_000 - 15);
    expect(clock.difference()).toBe(300_015);
    expect(clock.now()).toBe(700_000 - 15);

    // This screen's clock is five minutes ahead of the engine's.
    const screen = screenHarness({ desktop: true, skewMs: 5 * MINUTE });
    screen.start();
    await vi.advanceTimersByTimeAsync(0);
    const alert = firing({ notified_at: T0 });
    screen.announce(alert);
    await vi.advanceTimersByTimeAsync(2_000);
    // By its own clock the notice is five minutes old and would be slot 5;
    // by the engine's it is the notice itself.
    expect(screen.sirens()).toBe(1);
    expect(JSON.parse(screen.storage.getItem(HEARD_KEY) ?? '{}')[alert.id]).toMatchObject({ slot: 0 });
    await vi.advanceTimersByTimeAsync(MINUTE - 2_000 - 1_000);
    expect(screen.sirens()).toBe(1);
    await vi.advanceTimersByTimeAsync(3_000);
    expect(screen.sirens()).toBe(2);
  });
});
