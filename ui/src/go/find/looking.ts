/** What a few typed words find among the things of the real network. */

import type { DeviceRow } from '@/api/types/core';
import type { ThingRow } from '@/api/types/places/tree';
import { compareNatural, normalizeMac, parseIp } from '@/lib/net';
import { fold, keysOf } from '@/pages/places/shared/fold';
import { GEAR_LABELS } from '@/pages/places/shared/kinds';
import { type Places, wayTo } from '@/pages/places/shared/places';

export interface Found {
  row: ThingRow;
  device?: DeviceRow | undefined;
}

/** Simulated devices stand in no building, and nobody looks for one with a ladder. */
function isLab({ row, device }: Found, places: Places): boolean {
  if (device) return Boolean(device.lab);
  return row.place !== undefined && places.byRef.get(row.place.ref)?.row.lab_id !== undefined;
}

export function thingsOf(
  rows: readonly ThingRow[],
  devices: readonly DeviceRow[] | undefined,
  places: Places,
): Found[] {
  const byId = new Map(devices?.map((device) => [device.id, device]));
  return rows
    .map((row): Found => ({ row, device: row.device_id === undefined ? undefined : byId.get(row.device_id) }))
    .filter((one) => one.row.standing !== 'retired' && !isLab(one, places));
}

/** Everything one of them is known by, besides its name. */
function otherKeys({ row, device }: Found, places: Places): string[] {
  const placed = row.place && places.byRef.get(row.place.ref);
  return [
    device?.address,
    row.model ?? device?.state.facts?.model,
    device?.state.facts?.serial,
    device?.site,
    device?.role,
    ...(device?.tags ?? []),
    row.kind === 'unknown' ? undefined : GEAR_LABELS[row.kind],
    placed && wayTo(placed),
    row.at,
  ]
    .filter((text): text is string => Boolean(text))
    .flatMap((text) => keysOf(fold(text)));
}

/**
 * The best first: called so, beginning so, containing it, and then those
 * where every word is somewhere: in the model, the address, the way to it.
 */
export function findThings(all: readonly Found[], places: Places, text: string): Found[] {
  const whole = fold(text).key;
  if (whole === '') return [];
  const address = text.trim().toLowerCase();
  const words = text.split(/\s+/).map((word) => fold(word).key).filter((key) => key !== '');
  const hits: { found: Found; cost: number }[] = [];
  for (const found of all) {
    const names = keysOf(fold(found.row.name));
    let cost = names.includes(whole)
      ? 0
      : found.device?.address.toLowerCase() === address
        ? 0
        : names.some((name) => name.startsWith(whole))
          ? 1
          : names.some((name) => name.includes(whole))
            ? 2
            : -1;
    if (cost < 0) {
      const keys = [...names, ...otherKeys(found, places)];
      if (words.every((word) => keys.some((key) => key.includes(word)))) cost = 3;
    }
    if (cost >= 0) hits.push({ found, cost });
  }
  return hits.sort((a, b) => a.cost - b.cost || compareNatural(a.found.row.name, b.found.row.name)).map((hit) => hit.found);
}

/** Whether it is an address one reads off a label: then the network is asked as well. */
export function isAddress(text: string): boolean {
  const trimmed = text.trim();
  return Boolean(parseIp(trimmed) || normalizeMac(trimmed));
}
