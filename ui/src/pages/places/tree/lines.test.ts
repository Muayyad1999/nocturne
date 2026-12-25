import { describe, expect, it } from 'vitest';
import { findPlaces } from '../pick/match';
import { placesOf } from '../shared/places';
import { campus, row } from '../shared/testing';
import { openTo, type Shown, treeLines } from './lines';

const places = placesOf({ places: campus() });
const said = (shown: Partial<Shown> = {}) =>
  treeLines({ places, toggled: {}, ...shown }).map((line) =>
    line.line === 'group' ? `${line.id} ${line.count}` : `${'  '.repeat(line.depth)}${line.placed.row.name}`,
  );

describe('the tree', () => {
  it('shows sites, buildings and floors at first, and closed places and labs by themselves', () => {
    expect(said()).toEqual([
      'HQ',
      '  Building B',
      '    Floor 2',
      '  Building C',
      '    Floor 1',
      'Hill mast',
      'closed 1',
      'labs 1',
    ]);
  });

  it('opens and shuts what somebody opens and shuts', () => {
    expect(said({ toggled: { 'place:b2': true, 'place:c': false, 'group:closed': true } })).toEqual([
      'HQ',
      '  Building B',
      '    Floor 2',
      '      Closet 2A',
      '  Building C',
      'Hill mast',
      'closed 1',
      '  Old mill',
      'labs 1',
    ]);
  });

  it('shows only the sites of a very large one', () => {
    const rows = [row('hq', 'site', 'HQ')];
    for (let at = 1; at <= 130; at++) rows.push(row(`b${at}`, 'building', `Building ${at}`, 'hq'), row(`f${at}`, 'floor', 'Floor 1', `b${at}`));
    const lines = treeLines({ places: placesOf({ places: rows }), toggled: {} });
    expect(lines).toHaveLength(131);
  });

  it('shows what is found with everything it is in, though it was shut', () => {
    const found = new Set(findPlaces(places.all, 'room 114'));
    expect(said({ found, toggled: { 'place:hq': false } })).toEqual(['HQ', '  Building B', '    Floor 2', '      Closet 2A']);
    // Also what is closed, where it stands.
    expect(said({ found: new Set(findPlaces(places.all, 'mill')) })).toEqual(['closed 1', '  Old mill']);
  });

  it('knows what has to be open for a place to be seen', () => {
    const closet = places.byRef.get('place:lab1');
    if (!closet) throw new Error('no closet');
    expect(said({ toggled: openTo(closet) })).toContain('    Closet 1');
  });
});
