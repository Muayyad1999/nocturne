/**
 * A screen channel's quiet hours, read on this screen's own clock: its time
 * zone and its time of day (`docs/dev/spec-local-alerts.md`, "Quiet hours,
 * mute, silence here").
 *
 * A quiet period runs from `from` (included) to `to` (excluded), across
 * midnight when `to` is earlier, and belongs to the day it starts on: 22:00 to
 * 07:00 on Friday is quiet until Saturday 07:00, and Saturday morning is quiet
 * only because Friday is listed. Everything is compared as a time of day, so
 * on the night the clocks change a quiet period is an hour longer or shorter,
 * as a person's evening is.
 */

import type { QuietHours, Severity, Weekday } from '@/api/types/monitor';

/** `Date.getDay()` order: Sunday is 0. */
const WEEKDAYS: readonly Weekday[] = ['sun', 'mon', 'tue', 'wed', 'thu', 'fri', 'sat'];

/** Minutes after midnight for `HH:MM`, or null for anything else. */
export function parseClock(text: string): number | null {
  const match = /^(\d{2}):(\d{2})$/.exec(text);
  if (!match) return null;
  const hours = Number(match[1]);
  const minutes = Number(match[2]);
  return hours < 24 && minutes < 60 ? hours * 60 + minutes : null;
}

function minuteOfDay(at: Date): number {
  return at.getHours() * 60 + at.getMinutes() + at.getSeconds() / 60 + at.getMilliseconds() / 60_000;
}

/** That day's wall-clock time `minutes` after midnight, `dayOffset` days from `at`'s day. */
function wallClock(at: Date, dayOffset: number, minutes: number): Date {
  return new Date(at.getFullYear(), at.getMonth(), at.getDate() + dayOffset, Math.floor(minutes / 60), minutes % 60);
}

/**
 * When the quiet period `at` is in ends, or null when `at` is not in one.
 * Quiet hours that do not parse, or that start when they end (which a save
 * refuses), are never in force.
 */
export function quietUntil(quiet: QuietHours | null, at: Date): Date | null {
  if (!quiet) return null;
  const from = parseClock(quiet.from);
  const to = parseClock(quiet.to);
  if (from === null || to === null || from === to) return null;

  const day = at.getDay();
  const today = WEEKDAYS[day];
  const yesterday = WEEKDAYS[(day + 6) % 7];
  const listed = (weekday: Weekday | undefined) => weekday !== undefined && quiet.days.includes(weekday);
  const now = minuteOfDay(at);

  if (from < to) {
    return listed(today) && now >= from && now < to ? wallClock(at, 0, to) : null;
  }
  // Across midnight: tonight's period, or the end of last night's.
  if (listed(today) && now >= from) return wallClock(at, 1, to);
  if (listed(yesterday) && now < to) return wallClock(at, 0, to);
  return null;
}

/** Whether `at` is inside the channel's quiet hours. */
export function inQuietHours(quiet: QuietHours | null, at: Date): boolean {
  return quietUntil(quiet, at) !== null;
}

/**
 * Whether the channel's quiet hours keep an alert of `severity` from sounding
 * and speaking at `at`. With `keep: critical` a critical alert still does;
 * everything visual goes on either way.
 */
export function quietHoldsBack(quiet: QuietHours | null, severity: Severity, at: Date): boolean {
  if (!quiet || !inQuietHours(quiet, at)) return false;
  return !(quiet.keep === 'critical' && severity === 'critical');
}
