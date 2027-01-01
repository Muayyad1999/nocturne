import { describe, expect, it } from 'vitest';
import type { DeviceRow } from '@/api/types/core';
import type { ThingRow } from '@/api/types/places/tree';
import { placesOf } from '@/pages/places/shared/places';
import { campus } from '@/pages/places/shared/testing';
import { findThings, isAddress, thingsOf } from './looking';

const places = placesOf({ places: campus() });
const closet = { id: 'b2a', ref: 'place:b2a', kind: 'closet', name: 'Closet 2A' } as const;
const thing = (ref: string, name: string, more: Partial<ThingRow> = {}): ThingRow => ({
  ref,
  name,
  kind: 'switch',
  state: { word: 'answers' },
  keep_off: false,
  basis: { mark: 'assumed', because: 'a test' },
  ...more,
});
const device = (id: string, address: string, more: object = {}) =>
  ({ id, address, tags: [], site: '', role: '', state: {}, ...more }) as unknown as DeviceRow;

const rows = [
  thing('gear:dev:1', 'SW-CORE', { device_id: '1' }),
  thing('gear:dev:2', 'SW-CORE-2', { device_id: '2', place: closet }),
  thing('gear:a', 'ATTIC-B', { kind: 'unmanaged_switch', place: closet, at: 'above the door', model: 'POE33108P' }),
  thing('gear:old', 'SW-OLD', { standing: 'retired' }),
  thing('gear:dev:9', 'R1', { device_id: '9' }),
];
const devices = [device('1', '10.0.0.1'), device('2', '10.0.0.10'), device('9', '10.0.0.1', { lab: { lab_id: 'demo' } })];
const all = thingsOf(rows, devices, places);
const names = (text: string) => findThings(all, places, text).map((found) => found.row.name);

describe('finding a thing on the phone', () => {
  it('has neither what was thrown away nor what is simulated', () => {
    expect(all.map((found) => found.row.name)).toEqual(['SW-CORE', 'SW-CORE-2', 'ATTIC-B']);
  });

  it('puts the one that is called so before those that only begin so', () => {
    expect(names('sw core')).toEqual(['SW-CORE', 'SW-CORE-2']);
    expect(names('core-2')).toEqual(['SW-CORE-2']);
  });

  it('puts the one with that address before those whose address only begins so', () => {
    expect(names('10.0.0.1')).toEqual(['SW-CORE', 'SW-CORE-2']);
  });

  it('finds by words of the model and of the way to it, in any order', () => {
    expect(names('closet poe33')).toEqual(['ATTIC-B']);
    expect(names('building b door')).toEqual(['ATTIC-B']);
    expect(names('closet poe44')).toEqual([]);
  });

  it('asks the network only for what is an address', () => {
    expect(['10.0.0.1', '00:11:22:33:44:55', '0011.2233.4455'].map(isAddress)).toEqual([true, true, true]);
    expect(['SW-1', '2A', ''].map(isAddress)).toEqual([false, false, false]);
  });
});
