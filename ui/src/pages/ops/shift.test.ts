/**
 * What a handover covers while it is written: where a shift begins, and what
 * a page that is opened again still knows of it.
 */

import { describe, expect, it } from 'vitest';
import type { HandoverHead } from '@/api/types/ops';
import {
  EXACTLY,
  LAST,
  beganBefore,
  choices,
  choose,
  freshDraft,
  isDraft,
  isWaiting,
  reopened,
  shiftOf,
  titleOf,
  written,
} from './shift';
import type { SavedHandover } from '@/api/types/ops';

const HOUR = 3_600_000;
const NOW = new Date(2026, 11, 25, 9, 30).getTime();
const SEVEN = new Date(2026, 11, 25, 7, 2).getTime();

const last: HandoverHead = {
  id: 'h1',
  period: { since: SEVEN - 8 * HOUR, until: SEVEN },
  author: 'Hasan',
  waiting: true,
  unavailable: [],
  has_notes: true,
  created_at: SEVEN,
  updated_at: SEVEN,
};

describe('the period of a handover that is being written', () => {
  it('begins where the last one ended and goes on until it is saved', () => {
    expect(shiftOf(freshDraft(), last, NOW)).toEqual({ since: SEVEN, until: null, choice: LAST });
    expect(choices(last, NOW)[0]).toEqual({
      value: LAST,
      label: 'Since the last handover (today 07:02)',
    });
  });

  it('is not guessed while it is not known whether there is a last one', () => {
    expect(shiftOf(freshDraft(), undefined, NOW)).toBeNull();
  });

  it('is the last eight hours where nobody has written one yet, and offers no last one', () => {
    expect(shiftOf(freshDraft(), null, NOW)).toEqual({
      since: NOW - 8 * HOUR,
      until: null,
      choice: '8h',
    });
    expect(choices(null, NOW).map((choice) => choice.value)).not.toContain(LAST);
  });

  it('does not move its beginning over a look at an alert', () => {
    const chosen = choose(freshDraft(), '8h', NOW);
    const back = reopened(chosen, NOW + 20 * 60_000);
    expect(shiftOf(back, last, NOW + 20 * 60_000)?.since).toBe(NOW - 8 * HOUR);
  });

  it('is chosen again the next day: yesterday’s last eight hours are not today’s', () => {
    const tomorrow = NOW + 24 * HOUR;
    const back = reopened({ ...choose(freshDraft(), '8h', NOW), notes: 'never sent' }, tomorrow);
    expect(shiftOf(back, last, tomorrow)?.since).toBe(tomorrow - 8 * HOUR);
    // The words are not a choice of period, and stay.
    expect(back.notes).toBe('never sent');
  });

  it('keeps what was typed exactly for as long as it is kept at all', () => {
    const typed = { ...freshDraft(), choice: EXACTLY, since: 5, until: 9, chosen_at: NOW };
    expect(shiftOf(reopened(typed, NOW + 48 * HOUR), last, NOW)).toEqual({
      since: 5,
      until: 9,
      choice: EXACTLY,
    });
  });
});

describe('a handover somebody else saves while this one is written', () => {
  const MINUTE = 60_000;
  const before = { ...last, period: { since: SEVEN - 16 * HOUR, until: SEVEN - 8 * HOUR } };
  const theirs = last;
  const typing = written(freshDraft(), 'B-SW05 flaps', before.period.until, NOW);

  it('moves the beginning, and the page can say where it was', () => {
    expect(beganBefore(typing, before, NOW)).toBeNull();
    expect(shiftOf(typing, theirs, NOW)?.since).toBe(SEVEN);
    expect(beganBefore(typing, theirs, NOW)).toBe(SEVEN - 8 * HOUR);
    // More words do not move what is remembered of it.
    const more = written(typing, 'B-SW05 flaps again', SEVEN, NOW + MINUTE);
    expect(beganBefore(more, theirs, NOW + MINUTE)).toBe(SEVEN - 8 * HOUR);
  });

  it('asks nobody who has written nothing, chose the hours, or wrote it on another day', () => {
    expect(beganBefore(freshDraft(), theirs, NOW)).toBeNull();
    expect(beganBefore(choose(typing, '8h', NOW), theirs, NOW)).toBeNull();
    expect(beganBefore(choose(typing, LAST, NOW), theirs, NOW)).toBeNull();
    expect(beganBefore(typing, theirs, NOW + 13 * HOUR)).toBeNull();
  });
});

describe('what this browser kept', () => {
  it('is taken when it has the shape of a draft and dropped when it has not', () => {
    expect(isDraft(freshDraft())).toBe(true);
    expect(isDraft({ ...freshDraft(), notes: 4 })).toBe(false);
    expect(isDraft({ ...freshDraft(), since: null })).toBe(false);
    expect(isDraft(null)).toBe(false);
    expect(isDraft('Building B')).toBe(false);
  });
});

describe('a saved handover', () => {
  const saved = (over: Partial<SavedHandover>, happened: unknown = []) =>
    ({ id: 'h1', author: 'Sara', data: { happened }, ...over }) as SavedHandover;

  it('waits until somebody has taken it over', () => {
    expect(isWaiting(saved({}))).toBe(true);
    expect(isWaiting(saved({ taken_over: { by: 'Hasan', at: 1 } }))).toBe(false);
    // What went down could not be read that night. It waits all the same.
    expect(isWaiting(saved({}, null))).toBe(true);
  });

  it('asks nobody about one from before there was a button', () => {
    expect(isWaiting(saved({ data: {} as SavedHandover['data'] }))).toBe(false);
  });

  it('is named after whoever wrote it, and says so when nobody signed it', () => {
    expect(titleOf({ author: 'Sara' })).toBe('Handover from Sara');
    expect(titleOf({ author: '' })).toBe('Handover without a name');
  });
});
