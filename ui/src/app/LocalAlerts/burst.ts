/**
 * Bursts (`docs/dev/spec-local-alerts.md`, "Repeats, bursts and the cap"):
 * everything due within 2 s is one sound — the worst severity's — and one
 * spoken line, and at most 12 sounds start in a minute. A switch that reboots
 * raises a dozen alerts at once; the room hears one siren, not a dozen
 * overlapping ones, and the strip says what the limit held back.
 */

import type { Severity, ScreenSound } from '@/api/types/monitor';
import { severityRank } from './severity';
import { burstLine } from './speech';

export const BURST_MS = 2_000;
export const RATE_LIMIT = 12;
export const RATE_WINDOW_MS = 60_000;

export interface BurstItem {
  /** One item per alert and slot (`<alert id>:<slot>`), per resolved notice, per test. */
  key: string;
  /** The alert it is for; null for a test. */
  alertId: string | null;
  /** The slot it plays, for a firing notice or a repeat. */
  slot: number | null;
  kind: 'firing' | 'repeat' | 'resolved' | 'test';
  /** The alert's severity now; null for a test. */
  severity: Severity | null;
  /** The channel's sound for it. */
  sound: ScreenSound;
  /** Which score of `sound` (the chime falls for a resolved notice). */
  stage: 'firing' | 'resolved';
  /** This screen's own sound replaces the channel's (and falls back to it if it no longer plays). */
  own: boolean;
  /** What to say, when the channel speaks and this item is not a repeat. */
  line: string | null;
  /** Held back until this browser was clicked: it sounds once if the alert still rings, whatever slot it is in now. */
  heldBack?: boolean;
}

export interface Composed {
  /** The one item whose sound is played, or null when none of them has one. */
  sound: BurstItem | null;
  /** The one line said, or null. */
  line: string | null;
}

function soundRank(item: BurstItem): number {
  // An alert's sound outranks a test's, and a test's a resolved notice's.
  if (item.kind === 'firing' || item.kind === 'repeat') return severityRank(item.severity ?? 'info');
  return item.kind === 'test' ? 100 : 200;
}

/**
 * One sound and one line for everything due together: the sound of the
 * worst alert, and either each line in turn (three at most) or, for more than
 * three firing notices, "5 new alerts, 2 critical.".
 */
export function composeBurst(items: readonly BurstItem[]): Composed {
  let sound: BurstItem | null = null;
  for (const item of items) {
    if (item.sound === 'none') continue;
    if (sound === null || soundRank(item) < soundRank(sound)) sound = item;
  }
  const spoken = items.filter((item) => item.line !== null);
  const firing = spoken.filter((item) => item.kind === 'firing');
  const line =
    firing.length > 3
      ? burstLine(firing.map((item) => item.severity ?? 'info'))
      : spoken.length > 0
        ? spoken.map((item) => item.line).join(' ')
        : null;
  return { sound, line };
}

/** At most `limit` sounds start in any `windowMs`. */
export class RateLimit {
  private starts: number[] = [];

  constructor(
    private readonly limit = RATE_LIMIT,
    private readonly windowMs = RATE_WINDOW_MS,
  ) {}

  /** Whether a sound may start at `now`; if so, it is counted. */
  allow(now: number): boolean {
    this.starts = this.starts.filter((at) => at > now - this.windowMs);
    if (this.starts.length >= this.limit) return false;
    this.starts.push(now);
    return true;
  }
}

/**
 * Collects what falls due and hands it over as one burst 2 s after the first
 * item: whatever else falls due meanwhile joins it.
 */
export class BurstQueue {
  private items: BurstItem[] = [];
  private timer: ReturnType<typeof setTimeout> | undefined;

  constructor(
    private readonly flush: (items: BurstItem[]) => void,
    private readonly windowMs = BURST_MS,
  ) {}

  has(key: string): boolean {
    return this.items.some((item) => item.key === key);
  }

  add(item: BurstItem): void {
    if (this.has(item.key)) return;
    this.items.push(item);
    this.timer ??= setTimeout(() => {
      this.timer = undefined;
      const items = this.items;
      this.items = [];
      if (items.length > 0) this.flush(items);
    }, this.windowMs);
  }

  /** Drops what waits for one alert: it was acknowledged, snoozed or resolved in the meantime. */
  cancel(alertId: string): void {
    this.items = this.items.filter((item) => item.alertId !== alertId || item.kind === 'resolved');
  }

  dispose(): void {
    clearTimeout(this.timer);
    this.timer = undefined;
    this.items = [];
  }
}
