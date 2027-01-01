/**
 * When a ringing alert sounds (`docs/dev/spec-local-alerts.md`, "Repeats,
 * bursts and the cap").
 *
 * The firing notice is slot 0. If the alert's severity is at least the
 * channel's `repeat_min_severity` and `repeat_every_s` is not 0, slot k
 * (1 ≤ k < `repeat_max`) is at `notified_at + k × repeat_every_s`, in engine
 * time. Anchoring the slots to the notice makes every screen, a reload and a
 * second browser agree on how many times it has rung. A slot sounds once on a
 * screen, while engine time is inside it — from its moment to the next
 * slot's — and is never played late: a screen that was away for slot 3 starts
 * at slot 4. A notice without repeats sounds only in the two minutes after it
 * went out.
 */

import type { Alert, ScreenSettings } from '@/api/types/monitor';
import { atLeast } from './severity';

/** How long after it went out a notice without repeats may still sound on a screen that just opened. */
export const FRESH_MS = 2 * 60_000;

/**
 * How far ahead of engine time a recorded slot may be before it is taken for
 * a mistake: two tabs' estimates of engine time differ by milliseconds, a
 * clock that is wrong by minutes.
 */
export const AHEAD_MS = 5_000;

/** What a screen has done about one alert. Shared by the tabs of one browser. */
export interface Heard {
  /**
   * The notice this is about, by its `notified_at`: the engine announces a
   * rule's alert once more when monitoring is switched on again and it still
   * holds, and what rang for the first notice says nothing about the second.
   */
  of: number | null;
  /** The last slot this screen is done with: played, or passed in silence. */
  slot: number;
  /** How many times it actually sounded here. */
  rang: number;
  /** When it last sounded here, in engine time; null if it never did. */
  at: number | null;
}

/** What this screen has done about the alert's present notice; undefined when that is nothing yet. */
export function heardOf(alert: Pick<Alert, 'notified_at'>, heard: Heard | undefined): Heard | undefined {
  return heard?.of === alert.notified_at ? heard : undefined;
}

type Timing = Pick<Alert, 'severity' | 'notified_at'>;
type Rhythm = Pick<ScreenSettings, 'repeat_every_s' | 'repeat_max' | 'repeat_min_severity'>;

/** Whether the alert repeats on this channel, read with its severity as it is now. */
export function repeats(alert: Pick<Alert, 'severity'>, settings: Rhythm): boolean {
  return settings.repeat_every_s > 0 && settings.repeat_max > 1 && atLeast(alert.severity, settings.repeat_min_severity);
}

/** How many times in all it rings, the first included. */
export function slotCount(alert: Pick<Alert, 'severity'>, settings: Rhythm): number {
  return repeats(alert, settings) ? settings.repeat_max : 1;
}

/** Slot `k`'s moment in engine time, or null for an alert that was never announced. */
export function slotMoment(alert: Timing, settings: Rhythm, k: number): number | null {
  if (alert.notified_at === null) return null;
  return alert.notified_at + k * settings.repeat_every_s * 1000;
}

/**
 * Whether the alert went out at a moment that is still to come, which cannot
 * be: engine time is not known here. This screen's clock is behind and no
 * event has said so yet — the page has just opened, or the clock was set
 * back. Taken for slot 0, every alert that had been open for an hour would
 * sound as if it were new; the engine's next event says what time it is.
 */
export function beforeItsNotice(alert: Pick<Alert, 'notified_at'>, now: number): boolean {
  return alert.notified_at !== null && alert.notified_at - now > AHEAD_MS;
}

/**
 * The slot engine time `now` is inside, or null: before nothing was
 * announced, before the notice itself ({@link beforeItsNotice}), after the
 * last slot's time is up, or — without repeats — more than two minutes after
 * the notice.
 */
export function slotAt(alert: Timing, settings: Rhythm, now: number): number | null {
  const notified = alert.notified_at;
  if (notified === null || beforeItsNotice(alert, now)) return null;
  // An event can reach a screen whose estimate of engine time is a hair
  // behind the notice it carries: that is the notice, not a future one.
  const elapsed = Math.max(0, now - notified);
  if (!repeats(alert, settings)) return elapsed < FRESH_MS ? 0 : null;
  const k = Math.floor(elapsed / (settings.repeat_every_s * 1000));
  return k < settings.repeat_max ? k : null;
}

/**
 * Whether slot `k` may sound as far as a snooze goes: a snoozed alert's slots
 * pass in silence, and those still ahead when `snoozed_until` passes sound.
 * No event says a snooze ended, so this is read against the slot's moment.
 */
export function slotOutsideSnooze(alert: Timing & Pick<Alert, 'snoozed_until'>, settings: Rhythm, k: number): boolean {
  const moment = slotMoment(alert, settings, k);
  return moment === null || alert.snoozed_until === null || moment >= alert.snoozed_until;
}

/** Whether the alert is snoozed at engine time `now`. */
export function snoozedAt(alert: Pick<Alert, 'snoozed_until'>, now: number): boolean {
  return alert.snoozed_until !== null && now < alert.snoozed_until;
}

/**
 * The slot that is due now on this screen, or null: the slot engine time is
 * in, if this screen is not done with it yet and no snooze covers it.
 */
export function dueSlot(alert: Alert, settings: Rhythm, now: number, heard: Heard | undefined): number | null {
  const k = slotAt(alert, settings, now);
  if (k === null) return null;
  if (heard && heard.slot >= k) return null;
  return slotOutsideSnooze(alert, settings, k) ? k : null;
}

/**
 * What this screen has done about the alert, read with engine time as it is
 * known now. A screen whose own clock runs minutes ahead takes slot 0 for
 * slot 5 until its first event corrects it (`clock.ts`), and "done with slot
 * 5" would keep it silent until slot 6. A slot that has not begun cannot have
 * been played: what sounded was the slot engine time is in.
 */
export function settleHeard(alert: Timing, settings: Rhythm, now: number, heard: Heard | undefined): Heard | undefined {
  if (!heard) return heard;
  const current = slotAt(alert, settings, now);
  const moment = slotMoment(alert, settings, heard.slot);
  return current !== null && moment !== null && moment - now > AHEAD_MS ? { ...heard, slot: current } : heard;
}

/**
 * The cap: the last slot's time is up, or this screen is done with it. The
 * alert is still firing and not acknowledged, and its signs stay.
 */
export function soundStopped(alert: Alert, settings: Rhythm, now: number, heard: Heard | undefined): boolean {
  if (!repeats(alert, settings) || alert.notified_at === null || beforeItsNotice(alert, now)) return false;
  const last = settings.repeat_max - 1;
  return (heard?.slot ?? -1) >= last || slotAt(alert, settings, now) === null;
}
