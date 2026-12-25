/**
 * A handful of places for the tests of these pages: two buildings under one
 * site, a floor and a closet, a room that was renamed, a mast. Nothing in the
 * application imports it.
 */

import type { PlaceKind } from '@/api/types/places/door';
import type { PlaceRow } from '@/api/types/places/tree';

export function row(id: string, kind: PlaceKind, name: string, parent?: string, more: Partial<PlaceRow> = {}): PlaceRow {
  return {
    id,
    ref: `place:${id}`,
    kind,
    name,
    devices: 0,
    ...(parent === undefined ? {} : { parent: `place:${parent}` }),
    ...more,
  };
}

/** Site HQ with buildings B and C; closets 2A and 1; an old name; one closed. */
export function campus(): PlaceRow[] {
  return [
    row('hq', 'site', 'HQ'),
    row('b', 'building', 'Building B', 'hq', { short: 'B', devices: 12 }),
    row('b2', 'floor', 'Floor 2', 'b'),
    row('b2a', 'closet', 'Closet 2A', 'b2', { also: ['Room 114'], devices: 3, worst: 'bad' }),
    row('c', 'building', 'Building C', 'hq'),
    row('c1', 'floor', 'Floor 1', 'c'),
    row('c1a', 'closet', 'Closet 1', 'c1', { number: '1.07' }),
    row('m', 'mast', 'Hill mast'),
    row('old', 'building', 'Old mill', undefined, { closed: 1_700_000_000_000 }),
    row('lab', 'site', 'Lab: demo', undefined, { lab_id: 'demo' }),
    row('lab1', 'closet', 'Closet 1', 'lab', { lab_id: 'demo' }),
  ];
}
