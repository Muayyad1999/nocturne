import { describe, expect, it } from 'vitest';
import { dayField, dayOf, endOfDay, lately, momentOf } from './days';

const at = (year: number, month: number, day: number, hours = 0, minutes = 0) =>
  new Date(year, month - 1, day, hours, minutes).getTime();

describe('a day', () => {
  it('has the name of its month, so nobody reads 3 December as 12 March', () => {
    expect(dayOf(at(2026, 12, 3))).toBe('3 Dec 2026');
    expect(momentOf(at(2026, 12, 3, 14, 2))).toBe('3 Dec 2026, 14:02');
    expect(dayOf(at(2026, 12, 3), { short: true, now: at(2026, 12, 25) })).toBe('3 Dec');
    expect(dayOf(at(2025, 12, 3), { short: true, now: at(2026, 12, 25) })).toBe('3 Dec 2025');
  });

  it('is said as short as it is still certain', () => {
    const now = at(2026, 12, 25, 9, 30);
    expect(lately(at(2026, 12, 25, 0, 5), now)).toBe('00:05');
    expect(lately(at(2026, 12, 24, 23, 59), now)).toBe('yesterday, 23:59');
    expect(lately(at(2026, 12, 23, 23, 59), now)).toBe('23 Dec, 23:59');
    expect(lately(at(2025, 12, 24, 8, 0), now)).toBe('24 Dec 2025');
  });

  it('stands in a date field as it is on the wall here, and lasts until its end', () => {
    expect(dayField(at(2026, 3, 1, 0, 30))).toBe('2026-03-01');
    expect(dayField(at(2026, 3, 1, 23, 30))).toBe('2026-03-01');
    expect(dayField(undefined)).toBe('');
    expect(endOfDay('2026-03-01')).toBe(at(2026, 3, 1, 23, 59) + 59_999);
    expect(endOfDay('')).toBeUndefined();
    expect(endOfDay('soon')).toBeUndefined();
  });
});
