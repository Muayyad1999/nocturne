import { describe, expect, it } from 'vitest';
import type { Conflict } from '@/api/types/ipam';
import {
  ASIDE_CHOICES,
  ASIDE_DEFAULT,
  asideText,
  changesText,
  splitConflicts,
} from './put-aside';

const AT = new Date(2026, 11, 24, 9, 12, 0).getTime();

function conflict(over: Partial<Conflict> = {}): Conflict {
  return {
    id: 'ipam:duplicate_ip:10.10.10.102',
    kind: 'duplicate_ip',
    subject: '10.10.10.102',
    detail: '',
    involved: [],
    scope: '',
    lab: null,
    prefix_id: 'p1',
    ...over,
  };
}

describe('a conflict that was put aside', () => {
  it('says until when and by whom', () => {
    expect(asideText({ at: AT, until: AT, by: 'Mara', note: '' })).toBe(
      'Put aside until 2026-12-24 09:12 by Mara',
    );
    // Nobody signed it: no name is better than a made-up one.
    expect(asideText({ at: AT, until: null, by: null, note: '' })).toBe('Put aside for good');
  });

  it('is kept apart from the open ones, and is not lost', () => {
    const open = conflict();
    const aside = conflict({
      id: 'other',
      dismissed: { at: AT, until: null, by: 'Mara', note: 'known' },
    });
    expect(splitConflicts([aside, open])).toEqual({ open: [open], aside: [aside] });
  });

  it('is put aside for a while unless somebody asks for good', () => {
    expect(ASIDE_CHOICES.find((choice) => choice.value === ASIDE_DEFAULT)?.days).toBe(7);
    expect(ASIDE_CHOICES.map((choice) => choice.days)).toEqual([1, 7, 30, null]);
  });
});

describe('an address that goes back and forth', () => {
  it('says how often and when it last did; one that stands still says nothing', () => {
    expect(changesText(conflict({ changes: 4, last_change_at: AT }), AT + 5 * 60_000)).toBe(
      'Changed hands 4 times within a day, last 5m ago',
    );
    expect(changesText(conflict(), AT)).toBeNull();
  });
});
