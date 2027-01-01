/**
 * A device that comes to the inventory and is written down here already: whoever
 * pasted forty switches with their buildings adds the same forty to Devices next,
 * and each is one thing and not two. It keeps what is written of it, its place
 * and its cables, and is from then on called what the inventory calls it.
 */

import { rpc } from '@/api/client';
import { toRpcError } from '@/api/errors';
import { useHasMethod } from '@/api/hooks';
import type { DeviceRow } from '@/api/types/core';
import type { Op } from '@/api/types/places/door';
import type { PlaceList, ThingRow } from '@/api/types/places/tree';
import { toast } from '@/design/Toast';
import { plural } from '@/lib/format';
import { doorName } from '../shared/fold';
import { type Places, placesOf } from '../shared/places';
import { apart, listed } from '../shared/text';
import { allRows, useAllRows } from '../shared/usePlaces';

/** All there are: also those of which somebody said that they need no place. */
const ALL = [{}, { tray: 'nowhere' }] as const;

/** By name, what somebody wrote by hand and no device is yet. A name two of them have says nothing. */
export function byHand(rows: readonly ThingRow[], places: Places): ReadonlyMap<string, ThingRow> {
  const found = new Map<string, ThingRow | null>();
  for (const row of rows) {
    if (row.device_id !== undefined || row.standing === 'retired') continue;
    if (row.place) {
      // That of a lab is simulated; and of a place that is not read yet nobody knows.
      const placed = places.byRef.get(row.place.ref);
      if (!placed || placed.row.lab_id !== undefined) continue;
    }
    const key = doorName(row.name);
    found.set(key, found.has(key) ? null : row);
  }
  return new Map([...found].flatMap(([key, row]) => (row ? [[key, row] as const] : [])));
}

/** Those of these names that are written down, to say it before anything is added. */
export function useWritten(names: readonly string[], places: Places): ThingRow[] {
  const canJoin = useCanJoin();
  const wanted = new Set(names.map(doorName).filter((name) => name !== ''));
  const all = useAllRows<ThingRow>('places.contents', ALL, { enabled: canJoin && wanted.size > 0, also: 'devices.changed' });
  if (!all.data || wanted.size === 0) return [];
  const known = byHand(all.data, places);
  return [...wanted].flatMap((name) => known.get(name) ?? []);
}

export function useCanJoin(): boolean {
  const [canRead, canWrite] = [useHasMethod('places.contents'), useHasMethod('places.apply')];
  return canRead === true && canWrite === true;
}

/**
 * By device id, what the devices that were just added are. Asked when they are
 * there, and not remembered from before: somebody can have written since.
 */
export async function writtenOf(isMeant: (device: DeviceRow) => boolean): Promise<ReadonlyMap<string, ThingRow>> {
  try {
    const [devices, list, ...rows] = await Promise.all([
      rpc<DeviceRow[]>('devices.list'),
      rpc<PlaceList>('places.list', {}),
      ...ALL.map((params) => allRows<ThingRow>('places.contents', params)),
    ]);
    const known = byHand(rows.flat(), placesOf(list));
    const own = devices.filter((device) => !device.lab && isMeant(device));
    const count = new Map<string, number>();
    for (const { name } of own) count.set(doorName(name), (count.get(doorName(name)) ?? 0) + 1);
    return new Map(
      own.flatMap((device) => {
        const key = doorName(device.name);
        const row = count.get(key) === 1 ? known.get(key) : undefined;
        return row ? [[device.id, row] as const] : [];
      }),
    );
  } catch (thrown) {
    toast.warning('Not compared with what is written in Places', {
      description: `${toRpcError(thrown).message} Something of the same name may stand there twice now.`,
    });
    return new Map();
  }
}

/** From here on the thing is that device. */
export const joins = (found: ReadonlyMap<string, ThingRow>): Op[] =>
  [...found].map(([id, row]) => ({ op: 'gear.save', ref: row.ref, device_id: id }));

/** Said before: "3 of them are written down in Places already, …". */
export function beforehand(rows: readonly ThingRow[], isOne = false): string {
  const [first] = rows;
  if (!first) return '';
  const stays = (its: string) => `${its} stay, and so does the place where none is given here.`;
  if (isOne) {
    return `${apart(first.name)} is written down in Places already${first.place ? `, in ${apart(first.place.name)}` : ''}: it becomes this device. ${stays('Its cables')}`;
  }
  const names = listed(rows.map((row) => row.name), 3);
  return rows.length === 1
    ? `${names} is written down in Places already and becomes that device. ${stays('Its cables')}`
    : `${rows.length} are written down in Places already and become these devices: ${names}. ${stays('Their cables')}`;
}

/** Said after. */
export const afterwards = (count: number): string =>
  count === 0 ? '' : `${plural(count, 'device')} ${count === 1 ? 'was' : 'were'} written down in Places already, and ${count === 1 ? 'is that one' : 'are those'} now.`;
