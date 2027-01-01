/** The headings the rows of the list stand under. */

import type { CameraRow } from '@/api/types/cameras/list';
import { parseIp, compareNatural } from '@/lib/net';
import { GROUP, STATE, WORD, type GroupBy } from '../words/list';

export interface RowGroup {
  key: string;
  /** The heading: `Building B`. */
  title: string;
  /** The second part of it: the switch or the box. */
  sub?: string;
  /** Nobody knows: such a group stands last. */
  unknown: boolean;
}

/** One sign no name has, so that two parts never run into one. */
const BETWEEN = '\u0001';

const known = (title: string, sub?: string): RowGroup => ({
  key: sub === undefined ? title : `${title}${BETWEEN}${sub}`,
  title,
  sub,
  unknown: false,
});

/** The first three figures of an IPv4 address, four groups of an IPv6 one. */
function networkOf(address: string | undefined): string | null {
  const ip = address ? parseIp(address) : null;
  if (!address || !ip) return null;
  if (ip.version === 4) return `${address.split('.').slice(0, 3).join('.')}.`;
  return `${address.split(':').slice(0, 4).join(':')}:`;
}

export type NameOf = (deviceId: string) => string | undefined;

export function groupOf(row: CameraRow, by: GroupBy, nameOf: NameOf): RowGroup {
  const { where } = row;
  switch (by) {
    case 'place': {
      const carrier = where.box ?? where.switch;
      if (!where.building) {
        // Where the port is known and only its building is not, they belong
        // together: one line written there places all of them.
        return carrier
          ? { ...known(GROUP.noBuilding, carrier.name), unknown: true }
          : { ...known(GROUP.noPlace), unknown: true };
      }
      return known(where.building.name, carrier?.name);
    }
    case 'recorder': {
      const recorder = row.through ? nameOf(row.through.recorder) : undefined;
      return recorder ? known(GROUP.recorder(recorder)) : { ...known(GROUP.noRecorder), unknown: true };
    }
    case 'model': {
      const model = [row.maker, row.model].filter(Boolean).join(' ');
      return model ? known(model) : { ...known(GROUP.noModel), unknown: true };
    }
    case 'network': {
      const network = networkOf(row.address);
      return network ? known(GROUP.network(network)) : { ...known(GROUP.noNetwork), unknown: true };
    }
    case 'state':
      return known(row.state === 'in_use' ? WORD[row.word] : STATE[row.state]);
    case 'tag':
      return row.tags[0] ? known(row.tags[0]) : { ...known(GROUP.noTag), unknown: true };
    case 'none':
      return known('');
  }
}

/** The groups of these rows in the order they are read in, unknown ones last. */
export function groupsOf(rows: readonly CameraRow[], by: GroupBy, nameOf: NameOf): Map<string, RowGroup> {
  const found = new Map<string, RowGroup>();
  for (const row of rows) {
    const group = groupOf(row, by, nameOf);
    if (!found.has(group.key)) found.set(group.key, group);
  }
  return new Map(
    [...found].sort(
      ([, a], [, b]) =>
        Number(a.unknown) - Number(b.unknown) ||
        compareNatural(a.title, b.title) ||
        // Straight in the building, without a switch, before the switches.
        compareNatural(a.sub ?? '', b.sub ?? ''),
    ),
  );
}
