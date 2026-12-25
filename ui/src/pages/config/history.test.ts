import { describe, expect, it } from 'vitest';
import type { ConfigVersion, GoneVersion } from '@/api/types/config';
import {
  againstSentence,
  cameSentence,
  changeName,
  dayStart,
  goneSpan,
  goneWords,
  historyPath,
  hitPath,
  loadedWords,
  madeBy,
  neededBy,
  noLongerKept,
  NOWHERE,
  numberList,
  placeQuery,
  readPlace,
} from './history';

function version(partial: Partial<ConfigVersion> = {}): ConfigVersion {
  return {
    id: 70,
    number: 7,
    device_id: 'd1',
    kind: 'running',
    sha256: 'abc',
    lines: 120,
    bytes: 4096,
    first_seen: 1_000,
    last_seen: 2_000,
    origin: 'manual',
    pinned: false,
    ...partial,
  };
}

const read = (query: string) => readPlace(new URLSearchParams(query));

describe('the address of a place in a history', () => {
  it('comes back as it went', () => {
    const place = {
      device: 'dev-1',
      kind: 'startup' as const,
      version: 12,
      against: 9,
      view: 'device' as const,
      other: 'dev-2',
      hideOwn: true,
      find: 'a & b=c',
      regex: true,
      matchCase: true,
      line: 57,
    };
    expect(read(placeQuery(place))).toEqual(place);
  });

  it('says nothing about what is not special', () => {
    expect(historyPath({ device: 'dev-1' })).toBe('/config/history?device=dev-1');
    expect(read('device=dev-1')).toEqual({ ...NOWHERE, device: 'dev-1' });
  });

  it('leaves out what it does not understand rather than guessing', () => {
    expect(read('version=twelve&against=-3&line=0&view=sideways&kind=candidate')).toEqual(NOWHERE);
    // As long as a number can be read back exactly.
    expect(read('version=99999999999999999999').version).toBeNull();
  });

  it('of a search hit is its line, with the search still in hand', () => {
    const path = hitPath(
      { device_id: 'dev-1', version_id: 12, line_no: 57 },
      { query: '^ntp', regex: true, caseSensitive: false, kind: 'running' },
    );
    expect(read(path.split('?')[1] ?? '')).toEqual({
      ...NOWHERE,
      device: 'dev-1',
      version: 12,
      view: 'text',
      line: 57,
      find: '^ntp',
      regex: true,
    });
  });
});

describe('the numbers of versions', () => {
  it('are read out as a person would', () => {
    expect(numberList([1, 2, 3, 4, 7])).toBe('1 to 4 and 7');
    expect(numberList([1, 2])).toBe('1 and 2');
    expect(numberList([3])).toBe('3');
    expect(numberList([1, 2, 5, 7, 8, 9])).toBe('1, 2, 5 and 7 to 9');
    expect(numberList([])).toBe('');
  });

  it('that are missing are named, so that a jump in the list is no riddle', () => {
    expect(noLongerKept(5, 4)).toBe('');
    expect(noLongerKept(5, 3)).toBe('Version 4 is no longer kept');
    expect(noLongerKept(9, 4)).toBe('Versions 5 to 8 are no longer kept');
    // Before the oldest one that is still there.
    expect(noLongerKept(3, 0)).toBe('Versions 1 and 2 are no longer kept');
  });

  it('do not let several changes pass for one', () => {
    expect(againstSentence(version(), 6)).toBe('Against version 6, which it replaced.');
    expect(againstSentence(version(), 5)).toBe(
      'Against version 5. Version 6 is no longer kept, so this is what both of them changed together.',
    );
    expect(againstSentence(version(), 3)).toContain('what all 4 of them changed together');
  });

  it('say how many of them are loaded', () => {
    expect(loadedWords(12, 12)).toBe('12 versions');
    expect(loadedWords(1, 1)).toBe('1 version');
    expect(loadedWords(100, 312)).toBe('100 of 312 versions');
  });
});

describe('whose doing a version was', () => {
  const saved = { id: 'c1', role: 'saved' as const, title: 'New uplink' };
  const before = { id: 'c2', role: 'before' as const };

  it('is the change that made it, not the one that needs it for its way back', () => {
    const one = version({ changes: [before, saved] });
    expect(madeBy(one)).toEqual(saved);
    expect(neededBy(one)).toEqual([before]);
    expect(madeBy(version({ changes: [before] }))).toBeUndefined();
    expect(madeBy(version())).toBeUndefined();
  });

  it('is said by name, and by id where nobody knows the name', () => {
    expect(changeName(saved)).toBe('“New uplink”');
    expect(changeName(before)).toBe('c2');
  });
});

describe('when a version came', () => {
  it('is known to within two looks at the device', () => {
    const at = new Date(2026, 11, 22, 9, 14, 30).getTime();
    expect(cameSentence(version({ first_seen: at }), { last_seen: at - 86_400_000 })).toContain(
      '2026-12-21 09:14',
    );
    expect(cameSentence(version({ first_seen: at }), undefined)).toBe('');
    // A clock that was put back makes no sentence out of nonsense.
    expect(cameSentence(version({ first_seen: at }), { last_seen: at + 1 })).toBe('');
  });
});

describe('a deletion', () => {
  const gone = (number: number, kind: 'running' | 'startup', first_seen: number): GoneVersion => ({
    id: number * 10,
    number,
    kind,
    lines: 10,
    first_seen,
  });
  const day = (date: number) => new Date(2026, 2, date, 12).getTime();

  it('names what goes, history by history', () => {
    expect(goneWords([gone(1, 'running', 1), gone(2, 'running', 2), gone(3, 'running', 3)])).toBe(
      'versions 1 to 3 of the running configuration',
    );
    expect(goneWords([gone(4, 'startup', 1), gone(1, 'running', 2)])).toBe(
      'version 1 of the running configuration, and version 4 of the startup configuration',
    );
    expect(goneWords([])).toBe('');
  });

  it('says from when they are', () => {
    expect(goneSpan([gone(2, 'running', day(9)), gone(1, 'running', day(3))])).toBe(
      'from 2026-03-03 to 2026-03-09',
    );
    expect(goneSpan([gone(1, 'running', day(3))])).toBe('from 2026-03-03');
  });

  it('takes a day for what it is here, and no day for none', () => {
    expect(dayStart('2026-03-09')).toBe(new Date(2026, 2, 9).getTime());
    expect(dayStart('2026-02-31')).toBeNull();
    expect(dayStart('')).toBeNull();
    expect(dayStart('yesterday')).toBeNull();
  });
});
