/**
 * A small campus for the tests and pictures of Places: written through
 * `places.apply`, as somebody would, so that it has its history too.
 */

import type { Rpc } from './seed';

export interface Campus {
  /** Ids of devices by name. */
  devices: Record<string, string>;
  /** Refs of places by the `tmp` they were made with. */
  places: Record<string, string>;
}

/** `count` switches with no place and no Site, as on the first evening. */
export async function seedSwitches(rpc: Rpc, count: number, more: Record<string, unknown> = {}, first = 1): Promise<Record<string, string>> {
  const made: Record<string, string> = {};
  for (let n = first; n < first + count; n++) {
    const name = `SW-${String(n).padStart(2, '0')}`;
    const device = await rpc<{ id: string }>('devices.create', {
      name,
      address: `10.20.${Math.floor(n / 200)}.${(n % 200) + 10}`,
      role: 'access',
      profile: 'cisco_ios',
      ...more,
    });
    made[name] = device.id;
  }
  return made;
}

interface Applied {
  ops: { i: number; ref?: string }[];
}

export async function seedCampus(rpc: Rpc): Promise<Campus> {
  const devices = await seedSwitches(rpc, 24);
  const places: Record<string, string> = {};
  const apply = async (title: string, ops: Record<string, unknown>[]) => {
    const applied = await rpc<Applied>('places.apply', { title, ops });
    for (const { i, ref } of applied.ops) {
      const tmp = ops[i]?.tmp;
      if (typeof tmp === 'string' && ref) places[tmp] = ref;
    }
  };
  const place = (tmp: string, kind: string, name: string, parent?: string, more: Record<string, unknown> = {}) => ({
    op: 'place.save',
    tmp,
    kind,
    name,
    ...(parent === undefined ? {} : { parent }),
    ...more,
  });
  await apply('Make the campus', [
    { op: 'contact.save', tmp: 'sara', name: 'Sara Lindt', phone: '+49 151 555 0100' },
    { op: 'contact.save', tmp: 'porter', name: 'Porter, main gate', phone: '4711' },
    place('hq', 'site', 'HQ', undefined, { address: 'Hauptstraße 1' }),
    place('b', 'building', 'Building B', 'tmp:hq', {
      short: 'B',
      access: { key: 'K 114, at the porter', hours: 'Mon to Fri, 7 to 16', holder: 'tmp:sara', call: ['tmp:porter'] },
      aliases: ['B-Block'],
    }),
    place('b0', 'floor', 'Floor 0', 'tmp:b'),
    place('b1', 'floor', 'Floor 1', 'tmp:b'),
    place('b2', 'floor', 'Floor 2', 'tmp:b'),
    place('b2a', 'closet', 'Closet 2A', 'tmp:b2', {
      number: '2.14',
      notices: [{ text: 'The door sticks: pull, then turn.' }],
      access: { breaker: 'Panel UV 2, F14', rules: 'Ring the ward first' },
      notes: 'Behind the kitchen.\nThe light is outside, left of the door.',
    }),
    place('b2b', 'closet', 'Closet 2B', 'tmp:b2'),
    place('c', 'building', 'Building C', 'tmp:hq'),
    place('c1', 'floor', 'Floor 1', 'tmp:c'),
    place('c1a', 'closet', 'Closet 1', 'tmp:c1'),
    place('ward', 'building', 'مبنى المستشفى الشرقي', 'tmp:hq'),
    place('long', 'building', 'Administration and Conference Centre, former Customs House, North Wing', 'tmp:hq'),
    place('mast', 'mast', 'Hill mast'),
    place('store', 'store', 'Store'),
    place('old', 'building', 'Old mill'),
  ]);
  await apply('Close Old mill', [{ op: 'place.save', ref: places.old, closed: true }]);
  const put = (names: string[], to: string) =>
    apply(
      `Move ${names.length === 1 ? '1 thing' : `${names.length} things`}`,
      names.map((name) => ({ op: 'gear.put', ref: `gear:dev:${devices[name]}`, place: places[to] })),
    );
  await put(['SW-01', 'SW-02', 'SW-03'], 'b2a');
  await put(['SW-04', 'SW-05'], 'b2b');
  await put(['SW-06', 'SW-07'], 'b1');
  await put(['SW-08', 'SW-09', 'SW-10'], 'c1a');
  await put(['SW-11'], 'ward');
  await put(['SW-12', 'SW-13'], 'long');
  await put(['SW-14'], 'mast');
  await apply('Add two switches nobody can read', [
    { op: 'gear.save', tmp: 'box1', kind: 'unmanaged_switch', name: 'ATTIC-B', ports: '8', place: places.b2a, at: { spot: 'above the door' } },
    { op: 'gear.save', tmp: 'box2', kind: 'unmanaged_switch', name: 'Desk switch, room 211', ports: '5', place: places.b2 },
  ]);
  await apply('Do not touch SW-02', [
    { op: 'gear.save', ref: `gear:dev:${devices['SW-02']}`, keep_off: { why: 'The lift alarm hangs on it', whose: 'Facility management' } },
  ]);
  await rpc('places.secret.set', { ref: places.b2a, name: 'Door code', text: '4711-not-real' });
  await rpc('places.secret.set', { ref: places.b, name: 'Wi-Fi for visitors', text: 'not-a-real-wifi', wifi: true });
  await rpc('places.mine', { set: { favourites: [places.b2a, places.c] } });
  return { devices, places };
}

/**
 * The list somebody keeps in a workbook: forty rows, switches nobody can read
 * and the cameras behind them, as it comes out of the clipboard. Two rows name
 * a switch there is no switch of.
 */
export function listOfTheAttics(): string {
  const rows = [['Name', 'Type', 'Building', 'Room', 'Uplink', 'Port', 'Remark']];
  for (let n = 1; n <= 20; n++) {
    const building = n % 2 === 0 ? 'Building C' : 'Building B';
    rows.push([`POE-${String(n).padStart(2, '0')}`, 'unmanaged switch', building, `Attic ${n}`, n > 18 ? 'core' : `SW-${String(n).padStart(2, '0')}`, `Gi1/0/${n}`, '']);
  }
  for (let n = 1; n <= 20; n++) {
    const building = n % 2 === 0 ? 'Building C' : 'Building B';
    rows.push([`CAM-${String(n).padStart(2, '0')}`, 'camera', building, '', `POE-${String(n).padStart(2, '0')}`, '', n === 3 ? 'above the main door, looks at the car park' : '']);
  }
  return rows.map((row) => row.join('\t')).join('\n');
}
