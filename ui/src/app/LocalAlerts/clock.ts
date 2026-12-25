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
 *
 * Either clock can be set meanwhile — by a time server, by a person — and
 * what was measured before that is measured with a clock that is gone. Kept
 * for its ten minutes, it would make a notice that has just arrived look
 * minutes old, and an alert that does not repeat would never be heard. So
 * both are watched for it, and the samples start again.
 */

export const CLOCK_WINDOW_MS = 10 * 60_000;

/** A clock that moves this much otherwise than it should was set. */
const SET_MS = 1_000;

interface Sample {
  /** When the event arrived, on this screen's clock. */
  arrived: number;
  /** That, minus the event's `at`. */
  difference: number;
}

export class EngineClock {
  /**
   * The samples that can still be the smallest of the window: in order of
   * arrival, each with a larger difference than the one before it, so the
   * first is the smallest. A sample that a later, smaller one follows can
   * never be the smallest again and is not kept. This hears every event of
   * the engine, a terminal's output included, so it may neither keep ten
   * minutes of them nor look at them all each time.
   */
  private samples: Sample[] = [];
  private last: { at: number; arrived: number; steady: number } | null = null;

  constructor(
    private readonly localNow: () => number = Date.now,
    /** A clock nobody sets: it only says how much time has passed. */
    private readonly steadyNow: () => number = () => performance.now(),
  ) {}

  /** An event stamped `at` by the engine has just arrived. */
  observe(at: number): void {
    if (!Number.isFinite(at)) return;
    const arrived = this.localNow();
    const steady = this.steadyNow();
    const difference = arrived - at;
    const { samples, last } = this;
    // Events come in the order the engine stamped them, but for milliseconds:
    // one that is earlier than the last says that its clock was set back.
    const engineSet = last !== null && at < last.at - SET_MS;
    const screenSet = last !== null && Math.abs(arrived - last.arrived - (steady - last.steady)) > SET_MS;
    if (engineSet || screenSet) samples.length = 0;
    this.last = { at, arrived, steady };
    while (samples.length > 0 && (samples[samples.length - 1] as Sample).difference >= difference) samples.pop();
    samples.push({ arrived, difference });
    // Old samples go once a newer one is there, so a quiet spell keeps the
    // last estimate rather than falling back to zero.
    while ((samples[0] as Sample).arrived < arrived - CLOCK_WINDOW_MS) samples.shift();
  }

  /** Whether an event has arrived, so that engine time is more than this screen's own guess. */
  get known(): boolean {
    return this.samples.length > 0;
  }

  /** This screen's clock minus the engine's, as estimated. */
  difference(): number {
    return this.samples[0]?.difference ?? 0;
  }

  /** The engine's time now. */
  now(): number {
    return this.localNow() - this.difference();
  }

  /** An engine moment on this screen's clock, for showing a time of day. */
  toLocal(engineTime: number): number {
    return engineTime + this.difference();
  }
}
