/**
 * Which days a list is for: today, for the drawer in the evening, a month, or
 * from one day to another. No React in here.
 *
 * Every one of them is a day of the business's calendar (`calendar.ts`), and a
 * window handed to the engine is `[since, until)`. A date that is half typed
 * filters nothing and says so: a list that quietly shows every payment there
 * ever was, under a sum, is read as the day's cash.
 */

import { dayAfter, dayBefore, dayStart, dayText, monthDays, monthLabel, monthOf, previousMonth, type Offset } from './calendar';

export type Stretch = 'any' | 'today' | 'yesterday' | 'this-month' | 'last-month' | 'days';

export interface DaysFilter {
  stretch: Stretch;
  /** With `days`: first and last, `2026-12-24`. Either may be empty. */
  from: string;
  to: string;
}

export const ANY_DAY: DaysFilter = { stretch: 'any', from: '', to: '' };

/** The choices, with the days each of them is today. */
export function stretchChoices(now: number, offset: Offset): { value: Stretch; label: string }[] {
  const today = dayText(now, offset);
  const month = offset === null ? '' : monthOf(now, offset);
  const before = previousMonth(month);
  const known = offset !== null;
  return [
    { value: 'any', label: 'Any day' },
    { value: 'today', label: known ? `Today, ${today}` : 'Today' },
    { value: 'yesterday', label: known ? `Yesterday, ${dayBefore(today)}` : 'Yesterday' },
    { value: 'this-month', label: known ? monthLabel(month) : 'This month' },
    { value: 'last-month', label: before === null ? 'Last month' : monthLabel(before) },
    { value: 'days', label: 'From one day to another' },
  ];
}

export interface DaysWindow {
  since?: number;
  until?: number;
}

/** The window, or why there is none. */
export function daysWindow(
  filter: DaysFilter,
  now: number,
  offset: Offset,
): { ok: true; window: DaysWindow } | { ok: false; error: string } {
  if (filter.stretch === 'any') return { ok: true, window: {} };
  if (offset === null) return { ok: false, error: 'The business’s calendar is not known yet.' };
  const today = dayText(now, offset);
  const [first, last] = bounds(filter, today, monthOf(now, offset));
  const since = first === '' ? null : dayStart(first, offset);
  const until = last === '' ? null : dayStart(dayAfter(last), offset);
  if (first === '' && last === '') return { ok: false, error: 'Choose a day.' };
  if ((first !== '' && since === null) || (last !== '' && until === null)) {
    return { ok: false, error: 'That is not a date.' };
  }
  if (since !== null && until !== null && until <= since) {
    return { ok: false, error: 'The last day is before the first.' };
  }
  return {
    ok: true,
    window: { ...(since === null ? {} : { since }), ...(until === null ? {} : { until }) },
  };
}

function bounds(filter: DaysFilter, today: string, month: string): [string, string] {
  switch (filter.stretch) {
    case 'today':
      return [today, today];
    case 'yesterday':
      return [dayBefore(today), dayBefore(today)];
    case 'this-month':
    case 'last-month': {
      const days = monthDays(
        filter.stretch === 'this-month' ? month : (previousMonth(month) ?? ''),
      );
      return days ? [days.first_day, days.last_day] : ['', ''];
    }
    default:
      return [filter.from.trim(), filter.to.trim()];
  }
}

/** The days in words, for the line with the sums: `2026-12-24`, `since 2026-12-01`. */
export function daysText(filter: DaysFilter, now: number, offset: Offset): string {
  if (filter.stretch === 'any' || offset === null) return 'on any day';
  const [first, last] = bounds(filter, dayText(now, offset), monthOf(now, offset));
  if (first === last) return `on ${first}`;
  if (first === '') return `up to ${last}`;
  if (last === '') return `since ${first}`;
  return `from ${first} to ${last}`;
}
