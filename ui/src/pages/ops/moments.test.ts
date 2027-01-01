/** Times on a handover: the reader's clock, to the minute. */

import { describe, expect, it } from 'vitest';
import {
  clock,
  dayAndClock,
  lastTimeItWas,
  span,
  toLocalInput,
  utcOffsetMinutes,
  whenText,
} from './moments';

const at = (day: number, hours: number, minutes: number, seconds = 0) =>
  new Date(2026, 11, day, hours, minutes, seconds).getTime();
const NOW = at(25, 9, 30);

describe('a moment', () => {
  it('names its day only as far as it has to', () => {
    expect(dayAndClock(at(25, 7, 2, 41), NOW)).toBe('today 07:02');
    expect(dayAndClock(at(24, 23, 10), NOW)).toBe('yesterday 23:10');
    expect(dayAndClock(at(20, 4, 12), NOW)).toBe('2026-12-20 04:12');
    // A minute after midnight, ten minutes ago was yesterday.
    expect(dayAndClock(at(24, 23, 51), at(25, 0, 1))).toBe('yesterday 23:51');
  });

  it('names a day once for a span inside it', () => {
    expect(span(at(25, 4, 0), at(25, 7, 2), NOW)).toBe('today 04:00 to 07:02');
    expect(span(at(24, 23, 0), at(25, 7, 2), NOW)).toBe('yesterday 23:00 to today 07:02');
  });

  it('is written into a field as the wall clock shows it', () => {
    expect(toLocalInput(at(25, 4, 5))).toBe('2026-12-25T04:05');
    expect(clock(at(25, 4, 5, 59))).toBe('04:05');
  });
});

describe('when a line of a sheet happened', () => {
  it('reads as the paper prints it', () => {
    const from = { at: at(25, 4, 19) };
    expect(whenText({ from })).toBe('04:19');
    expect(whenText({ from, to: { at: at(25, 4, 22) } })).toBe('04:19–04:22');
    expect(whenText({ from, since: true })).toBe('since 04:19');
    // Over within the minute it began in.
    expect(whenText({ from, to: { at: at(25, 4, 19, 50) } })).toBe('04:19');
    // The engine says when the day has to be named.
    expect(whenText({ from: { at: at(23, 6, 0), day: true }, since: true })).toBe(
      'since 2026-12-23 06:00',
    );
  });
});

describe('the time somebody types for a line of the log', () => {
  it('is the last time it was that late, never one that is still to come', () => {
    expect(lastTimeItWas('09:12', NOW)).toBe(at(25, 9, 12));
    expect(lastTimeItWas('23:40', at(25, 0, 30))).toBe(at(24, 23, 40));
  });

  it('is no time when it is none', () => {
    expect(lastTimeItWas('', NOW)).toBeNull();
    expect(lastTimeItWas('25:00', NOW)).toBeNull();
    expect(lastTimeItWas('soon', NOW)).toBeNull();
  });
});

describe('the clock a document is asked for with', () => {
  it('is this computer’s, east of UTC', () => {
    expect(utcOffsetMinutes(NOW)).toBe(-new Date(NOW).getTimezoneOffset() || 0);
    expect(Object.is(utcOffsetMinutes(NOW), -0)).toBe(false);
  });
});
