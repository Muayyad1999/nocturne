/**
 * Quiet hours on this screen's own clock. Every moment here is built with the
 * local `Date` constructor, so the tests read the same in any time zone:
 * 4 December 2026 is a Friday.
 */

import { describe, expect, it } from 'vitest';
import type { QuietHours } from '@/api/types/monitor';
import { inQuietHours, parseClock, quietHoldsBack, quietUntil } from './quiet';

const at = (day: number, hours: number, minutes = 0, seconds = 0) => new Date(2026, 11, day, hours, minutes, seconds);
const FRIDAY = 4;
const SATURDAY = 5;
const THURSDAY = 3;

const NIGHT: QuietHours = { from: '22:00', to: '07:00', days: ['fri'], keep: 'critical' };

describe('quiet hours', () => {
  it("quiet hours cross midnight on the screen's own clock and keep critical when asked", () => {
    expect(at(FRIDAY, 0).getDay()).toBe(5);
    expect(inQuietHours(NIGHT, at(FRIDAY, 21, 59, 59))).toBe(false);
    expect(quietUntil(NIGHT, at(FRIDAY, 22))).toEqual(at(SATURDAY, 7));
    expect(quietUntil(NIGHT, at(SATURDAY, 3, 12))).toEqual(at(SATURDAY, 7));
    expect(inQuietHours(NIGHT, at(SATURDAY, 6, 59, 59))).toBe(true);
    expect(inQuietHours(NIGHT, at(SATURDAY, 7))).toBe(false);

    // During them a critical alert still sounds when the channel keeps critical…
    expect(quietHoldsBack(NIGHT, 'critical', at(SATURDAY, 2))).toBe(false);
    expect(quietHoldsBack(NIGHT, 'high', at(SATURDAY, 2))).toBe(true);
    // …and nothing does when it keeps nothing.
    expect(quietHoldsBack({ ...NIGHT, keep: 'none' }, 'critical', at(SATURDAY, 2))).toBe(true);
    // Outside them, and without them, nothing is held back.
    expect(quietHoldsBack(NIGHT, 'info', at(SATURDAY, 12))).toBe(false);
    expect(quietHoldsBack(null, 'info', at(SATURDAY, 2))).toBe(false);
    expect(parseClock('24:00')).toBeNull();
    expect(parseClock('7:00')).toBeNull();
    expect(inQuietHours({ ...NIGHT, from: '22:00', to: '22:00' }, at(FRIDAY, 22, 30))).toBe(false);
  });

  it('a quiet period belongs to the day it starts on', () => {
    // Friday night is listed; Thursday night is not, so early Friday is not quiet.
    expect(inQuietHours(NIGHT, at(FRIDAY, 3))).toBe(false);
    expect(inQuietHours(NIGHT, at(THURSDAY, 23))).toBe(false);
    // Saturday morning is quiet only because Friday is listed; Saturday night is not.
    expect(inQuietHours(NIGHT, at(SATURDAY, 3))).toBe(true);
    expect(inQuietHours(NIGHT, at(SATURDAY, 23))).toBe(false);

    const lunch: QuietHours = { from: '12:00', to: '13:00', days: ['mon'], keep: 'none' };
    expect(quietUntil(lunch, new Date(2026, 10, 30, 12, 30))).toEqual(new Date(2026, 10, 30, 13, 0));
    expect(inQuietHours(lunch, new Date(2026, 11, 1, 12, 30))).toBe(false);
  });
});
