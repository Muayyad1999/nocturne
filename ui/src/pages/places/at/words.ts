/** Where something is and what it hangs on, in words: the same on every screen. */

import type { PlaceKind } from '@/api/types/places/door';
import type { HangsOn, OfRow } from '@/api/types/places/tree';
import { shortInterface } from '@/lib/ports';
import { NOWHERE_WORDS } from '../pick/choice';
import { apart } from '../shared/text';

/** From here on a way is said whole; what the building is in, nobody asks for. */
export const OUTSIDE: ReadonlySet<PlaceKind> = new Set(['site']);

/** The way from the building on: `Building B / Closet 2A`. */
export function fromBuilding(row: OfRow): string[] {
  const path = row.place?.path ?? [];
  const from = path.findIndex((part) => !OUTSIDE.has(part.kind));
  return path.slice(from < 0 ? -1 : from).map((part) => part.name);
}

/** For a column: the building and the closet. Which floor that is, is in the title. */
export function shortWay(row: OfRow): string[] {
  return shortened(fromBuilding(row));
}

/** The first and the last of a way: cut off at its end, it would lose the closet. */
export function shortened(way: string[]): string[] {
  const [first, last] = [way[0], way.at(-1)];
  return way.length > 2 && first && last ? [first, '…', last] : way;
}

export const onText = (on: HangsOn): string => [on.name, on.port].filter(Boolean).join(' ');

/** For a column: the name of a port is longer than that of its switch. */
export const onShort = (on: HangsOn): string => [on.name, shortInterface(on.port)].filter(Boolean).join(' ');

/** Why it is said so, for the title of the value. */
export function onTitle(on: HangsOn): string {
  const more = on.more ? ` It hangs on ${on.more === 1 ? '1 other' : `${on.more} others`} too.` : '';
  return on.way === 'up'
    ? `It hangs on ${apart(onText(on))}.${more}`
    : `A cable joins it to ${apart(onText(on))}. Nothing says which of the two hangs on the other.${more}`;
}

/** For sorting and searching; empty where nothing is written. */
export function whereText(row: OfRow | undefined): string {
  if (!row) return '';
  if (row.nowhere) return NOWHERE_WORDS[row.nowhere];
  return [...fromBuilding(row), row.at].filter(Boolean).join(', ');
}
