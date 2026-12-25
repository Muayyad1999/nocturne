/** Engine time as a screen works it out from the events that reach it. */

import { describe, expect, it } from 'vitest';
import { CLOCK_WINDOW_MS, EngineClock } from './clock';

describe('engine time', () => {
  it('is this screen’s clock less the smallest delay of the last ten minutes, and zero until an event arrived', () => {
    let local = 1_000_000;
    const clock = new EngineClock(() => local, () => local);
    expect(clock.known).toBe(false);
    expect(clock.now()).toBe(1_000_000);

    // The clocks are 300 s apart; each event is on its way a little longer or shorter.
    const arrive = (after: number, delay: number) => {
      local += after;
      clock.observe(local - 300_000 - delay);
    };
    arrive(0, 40);
    expect(clock.known).toBe(true);
    expect(clock.difference()).toBe(300_040);
    arrive(1_000, 15);
    arrive(1_000, 90);
    expect(clock.difference()).toBe(300_015);
    expect(clock.toLocal(clock.now())).toBe(local);
    // The best one is ten minutes old: what came after it counts.
    arrive(CLOCK_WINDOW_MS, 60);
    expect(clock.difference()).toBe(300_060);
    // Nothing for an hour: the last estimate stands.
    local += 6 * CLOCK_WINDOW_MS;
    expect(clock.difference()).toBe(300_060);
    clock.observe(Number.NaN);
    expect(clock.difference()).toBe(300_060);
  });

  it('answers as it would by looking at every event of the window, and does not keep them', () => {
    let local = 0;
    const clock = new EngineClock(() => local, () => local);
    const all: { arrived: number; difference: number }[] = [];
    // A busy engine: 60 events a second for a quarter of an hour, delays from a small generator.
    let seed = 7;
    for (let event = 0; event < 60 * 900; event += 1) {
      local += 16;
      seed = (seed * 48_271) % 2_147_483_647;
      const difference = 5 + (seed % 400);
      clock.observe(local - difference);
      all.push({ arrived: local, difference });
      if (event % 5_000 === 0) {
        const window = all.filter((sample) => sample.arrived >= local - CLOCK_WINDOW_MS);
        expect(clock.difference()).toBe(window.reduce((least, sample) => Math.min(least, sample.difference), Infinity));
      }
    }
    expect((clock as unknown as { samples: unknown[] }).samples.length).toBeLessThan(400);
  });

  it('starts again when either clock is set, whichever way, and not for events that arrive a little out of order', () => {
    /** Both clocks, right to begin with, and events every ten seconds that take 20 ms. */
    const clocks = () => {
      let steady = 5_000;
      const set = { screen: 0, engine: 0 };
      const engine = () => 1_000_000_000 + steady + set.engine;
      const clock = new EngineClock(() => 1_000_000_000 + steady + set.screen, () => steady);
      const events = (count: number) => {
        for (let event = 0; event < count; event += 1) {
          steady += 10_000;
          clock.observe(engine() - 20);
        }
      };
      return { clock, engine, events, set };
    };
    for (const [screen, engine] of [
      [300_000, 0],
      [-300_000, 0],
      [0, 300_000],
      [0, -300_000],
    ] as const) {
      const { clock, engine: engineNow, events, set } = clocks();
      events(20);
      expect(clock.now()).toBe(engineNow() - 20);
      set.screen = screen;
      set.engine = engine;
      events(1);
      expect(clock.now(), `screen ${screen}, engine ${engine}`).toBe(engineNow() - 20);
    }

    // Two of the engine's tasks can stamp and send in a different order; the best delay so far still counts.
    const { clock, engine, events } = clocks();
    events(3);
    clock.observe(engine() - 400);
    expect(clock.now()).toBe(engine() - 20);
  });
});
