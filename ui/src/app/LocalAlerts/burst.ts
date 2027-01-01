/**
 * Bursts (`docs/dev/spec-local-alerts.md`, "Repeats, bursts and the cap"):
 * everything due within 2 s is one sound — the worst severity's — and one
 * spoken line, and at most 12 sounds start in a minute, unless the next is for
 * something worse than all of those. A switch that reboots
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

/** More lines than this due together are counted, not said one after the other. */
const LINES_SAID = 3;

export interface Composed {
  /** The one item whose sound is played, or null when none of them has one. */
  sound: BurstItem | null;
  /** The alerts that sound is for: answered, all of them, they end it. Null when nobody can answer it. */
  soundFor: ReadonlySet<string> | null;
  /** The one line said, or null. */
  line: string | null;
  /** The alerts that line is about; null when it also names something nobody can answer. */
  lineFor: ReadonlySet<string> | null;
}

/** An alert can be answered. A test and a resolved notice cannot: there is nothing left to do about them. */
function isAlert(item: BurstItem): item is BurstItem & { alertId: string; severity: Severity } {
  return item.kind === 'firing' || item.kind === 'repeat';
}

const idsOf = (items: readonly { alertId: string }[]): ReadonlySet<string> => new Set(items.map((item) => item.alertId));

/**
 * How much an item's sound matters, less being more: an alert's outranks a
 * test's, and a test's a resolved notice's.
 */
export function soundRank(item: BurstItem): number {
  if (isAlert(item)) return severityRank(item.severity);
  return item.kind === 'test' ? 100 : 200;
}

/**
 * One sound and one line for everything due together: the sound of the worst
 * alert, and either each line in turn (three at most) or how many there are,
 * "5 new alerts, 2 critical.". Resolved notices are counted the same way: a
 * site that comes back resolves as many alerts at once as it raised, and the
 * room must not listen to each of them.
 *
 * An alert's siren is for the alerts alone, whatever was due with it: once
 * they are answered it ends, and a chime for something that is over is not
 * worth the rest of it. A line is said to its end as long as something in it
 * was nobody's to answer.
 */
export function composeBurst(items: readonly BurstItem[]): Composed {
  let sound: BurstItem | null = null;
  for (const item of items) {
    if (item.sound === 'none') continue;
    if (sound === null || soundRank(item) < soundRank(sound)) sound = item;
  }
  const spoken = items.filter((item) => item.line !== null);
  return {
    sound,
    soundFor: sound && isAlert(sound) ? idsOf(items.filter(isAlert)) : null,
    line: composeLine(spoken) || null,
    lineFor: spoken.every(isAlert) ? idsOf(spoken) : null,
  };
}

function composeLine(spoken: readonly BurstItem[]): string {
  if (spoken.length <= LINES_SAID) return spoken.map((item) => item.line).join(' ');
  const tests = spoken.filter((item) => item.kind === 'test').map((item) => item.line);
  const resolved = spoken.filter((item) => item.kind === 'resolved').length;
  const firing = spoken.filter(isAlert).map((item) => item.severity);
  return [burstLine(firing, resolved), ...tests].filter(Boolean).join(' ');
}

/**
 * At most `limit` sounds start in any `windowMs` — and one for something
 * worse than all of them: a dozen chimes for a site that comes back must not
 * use up the siren of the core switch that goes down right after.
 */
export class RateLimit {
  private starts: { at: number; rank: number }[] = [];

  constructor(
    private readonly limit = RATE_LIMIT,
    private readonly windowMs = RATE_WINDOW_MS,
  ) {}

  /**
   * Whether a sound that matters `rank` (`soundRank`) may start at `now`; if
   * so, it is counted. A start later than now is from before this screen's
   * clock was set back, and is not held against it: it would silence the
   * screen until the clock caught up.
   */
  allow(now: number, rank: number): boolean {
    this.starts = this.starts.filter(({ at }) => at > now - this.windowMs && at <= now);
    if (this.starts.length >= this.limit && this.starts.some((start) => start.rank <= rank)) return false;
    this.starts.push({ at: now, rank });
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

  /** Whether a burst is being collected: whatever falls due now belongs to it. */
  get collecting(): boolean {
    return this.items.length > 0;
  }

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
      this.flush(items);
    }, this.windowMs);
  }

  dispose(): void {
    clearTimeout(this.timer);
  }
}
