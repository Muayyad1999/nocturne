/** The rows of *Set buildings*: every thing of the real network, and where it is. */

import { useMemo } from 'react';
import { useRpc } from '@/api/hooks';
import type { DeviceRow } from '@/api/types/core';
import type { GearKind, Ref } from '@/api/types/places/door';
import type { ThingRow } from '@/api/types/places/tree';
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
    was: isPlaced && row.place ? { is: 'place', ref: row.place.ref } : null,
  };
}

export function useThings(places: Places, ready: boolean) {
  const tops = useMemo(
    () => places.top.filter((placed) => placed.row.lab_id === undefined).map((placed) => placed.row.ref),
    [places],
  );
  const without = useAllRows<ThingRow>('places.contents', [{ tray: 'without_place' }]);
  const placed = useAllRows<ThingRow>(
    'places.contents',
    tops.map((ref: Ref) => ({ ref, deep: true })),
    { enabled: ready },
  );
  const devices = useRpc<DeviceRow[]>('devices.list', undefined, { invalidateOn: ['devices.changed'] });

  const things = useMemo(() => {
    const byId = new Map(devices.data?.map((device) => [device.id, device]));
    const rows = new Map<Ref, Thing>();
    for (const row of [...(without.data ?? []), ...(placed.data ?? [])]) {
      if (row.standing === 'retired') continue;
      rows.set(row.ref, thingOf(row, row.device_id === undefined ? undefined : byId.get(row.device_id)));
    }
    return [...rows.values()].sort((a, b) => compareNatural(a.name, b.name) || compareNatural(a.ref, b.ref));
  }, [without.data, placed.data, devices.data]);

  return {
    things,
    /** The first answer is still awaited. */
    loading: without.isPending || (ready && placed.isPending),
    error: without.error ?? placed.error,
    refetch: () => void Promise.all([without.refetch(), placed.refetch(), devices.refetch()]),
  };
}
