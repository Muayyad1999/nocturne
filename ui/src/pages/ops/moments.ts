/**
 * Times as a person says them on a handover: to the minute, with the day only
 * where the time alone would not say it.
 *
 * The figures are the reader's own clock. A document that leaves the
 * application carries the same ones: {@link utcOffsetMinutes} goes with every
 * request for one, because the engine may run on another continent and must
 * not print its own time beside a reader's.
 */

import type { Moment, SheetLine } from '@/api/types/ops';
import { formatDate, formatTime } from '@/lib/time';

const DAY = 86_400_000;

/** `04:12` */
export function clock(at: number): string {
  return formatTime(at).slice(0, 5);
}

/** `2026-12-25 04:12` */
export function dateAndClock(at: number): string {
  return `${formatDate(at)} ${clock(at)}`;
}

/** `today 04:12`, `yesterday 23:10`, and the date for anything further away. */
export function dayAndClock(at: number, now: number = Date.now()): string {
  const day = formatDate(at);
  if (day === formatDate(now)) return `today ${clock(at)}`;
  // Noon of the day before is on it whatever the clocks did that night.
  const noon = new Date(now).setHours(12, 0, 0, 0);
  if (day === formatDate(noon - DAY)) return `yesterday ${clock(at)}`;
  return `${day} ${clock(at)}`;
}

/** From one moment to another, naming a day once when both are on it. */
export function span(since: number, until: number, now: number = Date.now()): string {
  const to = formatDate(since) === formatDate(until) ? clock(until) : dayAndClock(until, now);
  return `${dayAndClock(since, now)} to ${to}`;
}

/** A moment of a sheet: the engine says whether its day has to be named. */
export function momentText(moment: Moment): string {
  return moment.day ? dateAndClock(moment.at) : clock(moment.at);
}

/** `04:19–04:22`, `since 04:12`, `04:20`: the same words the paper has. */
export function whenText(when: NonNullable<SheetLine['when']>): string {
  const from = momentText(when.from);
  if (when.since) return `since ${from}`;
  const to = when.to === undefined ? from : momentText(when.to);
  // Over within the minute it began in.
  return to === from ? from : `${from}–${to}`;
}

/** Minutes east of UTC on this computer's clock, as it was at `at`. */
export function utcOffsetMinutes(at: number = Date.now()): number {
  // `-0` for UTC would be a number JSON and a test cannot tell from 0.
  return -new Date(at).getTimezoneOffset() || 0;
}

/** `<input type="datetime-local">` wants local wall-clock text. */
export function toLocalInput(at: number): string {
  return `${formatDate(at)}T${clock(at)}`;
}

/**
 * The moment a time of day means to somebody who writes it down now: today at
 * that time, or yesterday when it is still to come today. Nobody writes a
 * line at half past midnight about something that will happen at 23:40.
 */
export function lastTimeItWas(time: string, now: number = Date.now()): number | null {
  const match = /^(\d{1,2}):(\d{2})$/.exec(time.trim());
  if (!match) return null;
  const [hours, minutes] = [Number(match[1]), Number(match[2])];
  if (hours > 23 || minutes > 59) return null;
  const date = new Date(now);
  date.setHours(hours, minutes, 0, 0);
  if (date.getTime() > now) date.setDate(date.getDate() - 1);
  return date.getTime();
}
