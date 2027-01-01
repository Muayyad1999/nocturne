import { describe, expect, it } from 'vitest';
import { ANY_DAY, daysText, daysWindow, stretchChoices } from './days-filter';

/** 24 December 2026, 01:30 in Baghdad: still the 23rd in UTC. */
const NOW = Date.UTC(2026, 11, 23, 22, 30);
const BAGHDAD = 180;
const DAY = 86_400_000;
const midnight = (day: number) => Date.UTC(2026, 11, day) - BAGHDAD * 60_000;

describe('which days a list is for', () => {
  it('begins today at the business’s midnight, not at the browser’s', () => {
    expect(daysWindow({ ...ANY_DAY, stretch: 'today' }, NOW, BAGHDAD)).toEqual({
      ok: true,
      window: { since: midnight(24), until: midnight(25) },
    });
    expect(daysWindow({ ...ANY_DAY, stretch: 'yesterday' }, NOW, BAGHDAD)).toEqual({
      ok: true,
      window: { since: midnight(23), until: midnight(24) },
    });
  });

  it('takes the last day whole', () => {
    const found = daysWindow({ stretch: 'days', from: '2026-12-01', to: '2026-12-24' }, NOW, BAGHDAD);
    expect(found).toEqual({ ok: true, window: { since: midnight(1), until: midnight(24) + DAY } });
  });

  it('leaves an end open when only the other is typed', () => {
    expect(daysWindow({ stretch: 'days', from: '', to: '2026-12-24' }, NOW, BAGHDAD)).toEqual({
      ok: true,
      window: { until: midnight(25) },
    });
  });

  it('does not show everything there is under a date that is not one', () => {
    for (const [from, to] of [
      ['', ''],
      ['2026-02-30', ''],
      ['2026-12-24', '2026-12-01'],
    ] as const) {
      expect(daysWindow({ stretch: 'days', from, to }, NOW, BAGHDAD).ok).toBe(false);
    }
    expect(daysWindow({ ...ANY_DAY, stretch: 'today' }, NOW, null).ok).toBe(false);
    expect(daysWindow(ANY_DAY, NOW, null)).toEqual({ ok: true, window: {} });
  });

  it('crosses a year with the month before January', () => {
    const january = Date.UTC(2027, 0, 5);
    expect(daysText({ ...ANY_DAY, stretch: 'last-month' }, january, BAGHDAD)).toBe(
      'from 2026-12-01 to 2026-12-31',
    );
    expect(stretchChoices(january, BAGHDAD).map((choice) => choice.label)).toContain('December 2026');
  });

  it('says the days in words', () => {
    expect(daysText({ ...ANY_DAY, stretch: 'today' }, NOW, BAGHDAD)).toBe('on 2026-12-24');
    expect(daysText({ stretch: 'days', from: '2026-12-01', to: '' }, NOW, BAGHDAD)).toBe(
      'since 2026-12-01',
    );
  });
});
