/**
 * Engine time: the engine's clock as this screen estimates it
 * (`docs/dev/spec-local-alerts.md`, "Engine time").
 *
 * Every moment a screen works with — when a notice went out, a slot, the end
 * of a snooze, the two minutes after which a missed notice no longer sounds —
 * is the engine's, and a computer's clock can be minutes off. Each event
 * carries the engine's `at`. The difference between this screen's clock when
 * an event arrives and that `at` is the clocks' offset plus the time the
 * event spent on the way, and the way only ever adds; so the smallest
 * difference seen over the last ten minutes is the best estimate of the
 * offset. Until an event has arrived it is taken as zero; in the desktop the
 * engine is in the same process and it is a few milliseconds.
 */

export const CLOCK_WINDOW_MS = 10 * 60_000;

export class EngineClock {
  /** Arrival time on this screen's clock, and the difference to the event's `at`. */
  private samples: { arrived: number; difference: number }[] = [];
  private offset = 0;

  constructor(private readonly localNow: () => number = Date.now) {}

  /** An event stamped `at` by the engine has just arrived. */
  observe(at: number): void {
    if (!Number.isFinite(at)) return;
    const arrived = this.localNow();
    this.samples.push({ arrived, difference: arrived - at });
    // Old samples go once a newer one is there, so a quiet spell keeps the
    // last estimate rather than falling back to zero.
    this.samples = this.samples.filter((sample) => sample.arrived >= arrived - CLOCK_WINDOW_MS);
    this.offset = Math.min(...this.samples.map((sample) => sample.difference));
  }

  /** This screen's clock minus the engine's, as estimated. */
  difference(): number {
    return this.offset;
  }

  /** The engine's time now. */
  now(): number {
    return this.localNow() - this.offset;
  }

  /** An engine moment on this screen's clock, for showing a time of day. */
  toLocal(engineTime: number): number {
    return engineTime + this.offset;
  }
}
