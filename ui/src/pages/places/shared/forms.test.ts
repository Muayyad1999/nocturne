import { describe, expect, it } from 'vitest';
import type { Basis } from '@/api/types/places/door';
import { readGeo } from '../about/PlaceForm';
import { readNames } from '../tree/NameField';
import { changed, linesOf } from './changes';
import { isOld } from './Known';
import { ownChanges } from './OwnFields';
import type { OwnField } from './useSettings';

describe('a form', () => {
  it('sends only what was changed, and what was emptied as not known', () => {
    expect(changed({ name: 'A', short: 'a', notes: '' }, { name: 'A ', short: '', notes: 'x' })).toEqual({ short: null, notes: 'x' });
  });

  it('reads one name a line and no empty ones', () => {
    expect(linesOf(' Old house \n\n B-Block\n')).toEqual(['Old house', 'B-Block']);
  });

  it('sends the fields of one’s own that changed, a number as a number', () => {
    const own: OwnField[] = [
      { key: 'cost', name: 'Cost centre', kind: 'text' },
      { key: 'area', name: 'Area', kind: 'number' },
    ];
    expect(ownChanges(own, { cost: '4200', area: 3 }, { cost: '4200', area: '3' })).toEqual({});
    expect(ownChanges(own, { cost: '4200' }, { cost: '', area: '12,5' })).toEqual({ fields: { cost: null, area: 12.5 } });
  });
});

describe('a position on the map', () => {
  it('is two numbers, and nothing that only looks like them', () => {
    expect(readGeo('36.19, 44.01')).toEqual({ lat: 36.19, lon: 44.01 });
    expect(readGeo('')).toBeNull();
    for (const wrong of ['36.19', 'here', '91, 0', '0, 181']) expect(readGeo(wrong), wrong).toBeUndefined();
  });
});

describe('the names of new places', () => {
  it('can be many in one line, and an empty one is none', () => {
    expect(readNames('Floor [0-2]').names).toEqual(['Floor 0', 'Floor 1', 'Floor 2']);
    expect(readNames('  ').why).toBeTruthy();
  });
});

describe('how old a mark is', () => {
  const now = 1_800_000_000_000;
  const day = 86_400_000;
  const written = (at: number, checked?: number) =>
    ({ mark: 'written', by: 'Sara', at, ...(checked === undefined ? {} : { checked: { by: 'Sara', at: checked } }) }) as unknown as Basis;

  it('fades when nobody has looked for as long as the settings say', () => {
    expect(isOld(written(now - 364 * day), 365, now)).toBe(false);
    expect(isOld(written(now - 366 * day), 365, now)).toBe(true);
  });

  it('fades at once when what was read is not so any more, however lately that was', () => {
    const seen = (current: boolean) => ({ mark: 'seen', by: 'SW-1', at: now, current }) as unknown as Basis;
    expect(isOld(seen(true), 365, now)).toBe(false);
    expect(isOld(seen(false), 365, now)).toBe(true);
  });

  it('is fresh again once somebody looked', () => {
    expect(isOld(written(now - 900 * day, now - day), 365, now)).toBe(false);
  });
});
