/** The rows of *Set buildings*: every thing of the real network, and where it is. */

import { useMemo } from 'react';
import { useRpc } from '@/api/hooks';
import type { DeviceRow } from '@/api/types/core';
import type { GearKind } from '@/api/types/places/door';
import type { OfRow, Rows, ThingRow } from '@/api/types/places/tree';
import { compareNatural } from '@/lib/net';
import { GEAR_LABELS, NETWORK_KINDS } from '../shared/kinds';
import type { Places } from '../shared/places';
import { useAllRows } from '../shared/usePlaces';
import type { Thing } from './sheet';

/** What the sheet begins with: whatever hands on what others send. */
export function isNetwork(thing: { kind: GearKind; deviceId?: string }): boolean {
  // Nobody said yet what a device of the inventory is: here it is a switch
  // until somebody says otherwise, because leaving it out would hide it.
  return NETWORK_KINDS.has(thing.kind) || (thing.kind === 'unknown' && thing.deviceId !== undefined);
}

/** One thing as a row; `device` is what the inventory says of it. */
export function thingOf(row: ThingRow, device: DeviceRow | undefined): Thing {
  const model = row.model ?? device?.state.facts?.model;
  const isPlaced = row.place !== undefined && (row.basis.mark === 'written' || row.basis.mark === 'seen');
  return {
    ref: row.ref,
    ...(row.device_id === undefined ? {} : { deviceId: row.device_id }),
    name: row.name,
    kind: row.kind,
    hint: [model || (row.kind === 'unknown' ? '' : GEAR_LABELS[row.kind]), device?.address].filter(Boolean).join(' · '),
    site: device?.site ?? '',
    ...(row.ports === undefined ? {} : { ports: row.ports }),
    keepOff: row.keep_off,
    ...(row.basis.mark === 'written' ? { wrote: { by: row.basis.by, at: row.basis.at } } : {}),
    was: isPlaced && row.place ? { is: 'place', ref: row.place.ref } : null,
  };
}

/** Whether it is of a lab: that never gets a place of the real network. */
function isLab(row: ThingRow, device: DeviceRow | undefined, places: Places): boolean {
  if (device?.lab) return true;
  return row.place !== undefined && places.byRef.get(row.place.ref)?.row.lab_id !== undefined;
}

export function useThings(places: Places) {
  const all = useAllRows<ThingRow>('places.contents', [{}], { also: 'devices.changed' });
  // Of these somebody said that they have no place. That is an answer too, and
  // the list of all does not have it.
  const none = useAllRows<ThingRow>('places.contents', [{ tray: 'nowhere' }]);
  const refs = none.data?.map((row) => row.ref) ?? [];
  const words = useRpc<Rows<OfRow>>('places.of', { refs }, { enabled: refs.length > 0, invalidateOn: ['places.changed'] });
  const devices = useRpc<DeviceRow[]>('devices.list', undefined, { invalidateOn: ['devices.changed'] });

  const things = useMemo(() => {
    const byId = new Map(devices.data?.map((device) => [device.id, device]));
    const nowhere = new Map(words.data?.rows.map((row) => [row.ref, row.nowhere]));
    return (all.data ?? [])
      .map((row) => ({ row, device: row.device_id === undefined ? undefined : byId.get(row.device_id) }))
      .filter(({ row, device }) => row.standing !== 'retired' && !isLab(row, device, places))
      .map(({ row, device }): Thing => {
        const word = nowhere.get(row.ref);
        const thing = thingOf(row, device);
        return word ? { ...thing, was: { is: 'nowhere', nowhere: word } } : thing;
      })
      .sort((a, b) => compareNatural(a.name, b.name) || compareNatural(a.ref, b.ref));
  }, [all.data, words.data, devices.data, places]);

  return {
    things,
    /** The first answer is still awaited: which of them are of a lab stands in the inventory. */
    loading: all.isPending || devices.isPending || (refs.length > 0 && words.isPending),
    error: all.error ?? none.error ?? words.error ?? devices.error,
    refetch: () => {
      for (const query of [all, none, words, devices]) if (query.isError) void query.refetch();
    },
  };
}
