import { describe, expect, it } from 'vitest';
import { historyPath, hitPath, NOWHERE, placeQuery, readPlace } from './place';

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
