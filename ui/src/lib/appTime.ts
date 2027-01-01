/**
 * The time Nocturne goes by, for everything a screen asks the engine about or
 * compares with a moment of the engine's.
 *
 * That is this browser's clock, as long as the engine believes the clock of
 * the computer it runs on. While it does not (`clock.status` names a doubt),
 * the engine counts the time itself, and can be months or years away from what
 * the browser on the same computer says: a chart of "the last hour" by the
 * browser's clock would then be empty, and a maintenance window would begin in
 * 2036. So in doubt, and only then, the browser's clock is shifted onto the
 * engine's count. `ClockBand` says by how much.
 *
 * A span that is measured on the screen (a toast, a timer) is not about the
 * engine and keeps to `Date.now()`.
 */

import { useSyncExternalStore } from 'react';

/** Less than this between two readings of the same clock is the way here. */
const TREMBLE_MS = 5_000;

let shift = 0;
const listeners = new Set<() => void>();

/** Now, in milliseconds since the epoch, by the time Nocturne goes by. */
export function appNow(): number {
  return Date.now() + shift;
}

/** What the browser's clock is off by; 0 while the engine is in no doubt about the time. */
export function setAppShift(ms: number): void {
  // An answer takes some milliseconds to arrive, and not the same number each
  // time: that is no other time, and no reason to ask for every chart again.
  if (ms !== 0 && shift !== 0 && Math.abs(ms - shift) < TREMBLE_MS) return;
  if (ms === shift) return;
  shift = ms;
  for (const notify of [...listeners]) notify();
}

/** Calls `listener` whenever the time Nocturne goes by has moved against the browser's clock. */
export function onAppShift(listener: () => void): () => void {
  listeners.add(listener);
  return () => listeners.delete(listener);
}

/**
 * The shift itself: a component that reads `appNow()` while rendering calls
 * this to be rendered again, with another time, when a doubt begins or ends.
 */
export function useAppShift(): number {
  return useSyncExternalStore(onAppShift, () => shift);
}
