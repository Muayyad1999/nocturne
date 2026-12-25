/**
 * The strip of the week: for each end of a link, which of the last 168 hours
 * hold observations, and of what.
 *
 * What the recommendation can say rests on the hours that were read: a busy
 * hour nobody read is unknown, not quiet. So an hour is one of these, and
 * they are never merged:
 *
 * * `here` — read, on the channel the link is on;
 * * `elsewhere` — read, on another channel (before a move): it says nothing
 *   about this one;
 * * `unplaced` — read, but not on which channel;
 * * `alone` — read, and no peer was registered: the link was down;
 * * `none` — nothing was recorded.
 *
 * Built from hourly buckets of the monitor's own series. A bucket is an
 * average, so an hour in which the link moved reads as neither channel and
 * counts as `elsewhere`.
 */

import type { MetricSeries } from '@/api/types/monitor';

export const HOUR = 3_600_000;
export const HOURS_SHOWN = 7 * 24;

export type HourKind = 'here' | 'elsewhere' | 'unplaced' | 'alone' | 'none';

export const HOUR_KIND: Record<HourKind, string> = {
  here: 'Read, on this channel',
  elsewhere: 'Read, on another channel',
  unplaced: 'Read, channel not known',
  alone: 'Read, no peer registered',
  none: 'Nothing recorded',
};

/** The start of each hour shown, oldest first; the last is the hour `now` is in. */
export function hoursOfTheWeek(now: number): number[] {
  // The store cuts its buckets at whole hours since the epoch, which are not
  // whole hours of the clock everywhere: a cell is labelled by its own time.
  const last = Math.floor(now / HOUR) * HOUR;
  return Array.from({ length: HOURS_SHOWN }, (_, index) => last - (HOURS_SHOWN - 1 - index) * HOUR);
}

export interface HourReads {
  /** `radio.freq_mhz` of the radio, by the hour. */
  frequency?: MetricSeries;
  /** `radio.peers` of the radio, by the hour. */
  peers?: MetricSeries;
}

function byHour(series: MetricSeries | undefined): Map<number, number> {
  return new Map((series?.points ?? []).map(([at, value]) => [Math.floor(at / HOUR) * HOUR, value]));
}

/** What is known of each hour at one end. `channel` is the control frequency the link is on now. */
export function classifyHours(
  hours: readonly number[],
  { frequency, peers }: HourReads,
  channel: number | null | undefined,
): HourKind[] {
  const frequencies = byHour(frequency);
  const registered = byHour(peers);
  return hours.map((hour) => {
    const on = frequencies.get(hour);
    const count = registered.get(hour);
    if (on === undefined && count === undefined) return 'none';
    if (count === 0) return 'alone';
    if (on === undefined || channel == null) return 'unplaced';
    return Math.abs(on - channel) > 0.5 ? 'elsewhere' : 'here';
  });
}

export function countKinds(kinds: readonly HourKind[]): Record<HourKind, number> {
  const counts: Record<HourKind, number> = { here: 0, elsewhere: 0, unplaced: 0, alone: 0, none: 0 };
  for (const kind of kinds) counts[kind] += 1;
  return counts;
}

export interface Day {
  /** Midnight of the clock on the wall, for a key and a label. */
  at: number;
  /** Indexes into the hours. */
  hours: number[];
}

/** The hours by local day, so that a column of the strip is a day a person knows. */
export function groupByDay(hours: readonly number[]): Day[] {
  const days: Day[] = [];
  for (const [index, hour] of hours.entries()) {
    const date = new Date(hour);
    const at = new Date(date.getFullYear(), date.getMonth(), date.getDate()).getTime();
    const day = days.at(-1);
    if (day?.at === at) day.hours.push(index);
    else days.push({ at, hours: [index] });
  }
  return days;
}
