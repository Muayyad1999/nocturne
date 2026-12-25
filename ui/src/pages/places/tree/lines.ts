/**
 * The lines of the tree as it stands on the screen: what is open, what the
 * search leaves, and below the campus what is closed and what is of labs.
 */

import type { Ref } from '@/api/types/places/door';
import { above, type Placed, type Places } from '../shared/places';

/** The two ends of the tree that are not the campus. */
export type GroupId = 'closed' | 'labs';

export interface PlaceTreeLine {
  line: 'place';
  key: Ref;
  placed: Placed;
  depth: number;
  hasChildren: boolean;
  isOpen: boolean;
}

export interface GroupLine {
  line: 'group';
  key: `group:${GroupId}`;
  id: GroupId;
  count: number;
  isOpen: boolean;
}

export type TreeLine = PlaceTreeLine | GroupLine;

/** Over this many places only sites are open at first: a wall of rows is no overview. */
const MANY = 120;

const childrenOf = (placed: Placed) =>
  // What was closed by itself stands under *Closed*, and what is in it with it.
  placed.children.filter((child) => child.row.closed === undefined || placed.closed);

/** What nobody opened or shut yet: buildings show their floors while there are few. */
export function isOpenAtFirst(placed: Placed, places: Places): boolean {
  if (placed.row.kind === 'site') return true;
  return places.all.length <= MANY && placed.level < 2;
}

export interface Shown {
  places: Places;
  /** What somebody opened or shut by hand, by ref or `group:…`. */
  toggled: Readonly<Record<string, boolean>>;
  /** What the search found; everything it is in is shown with it. */
  found?: ReadonlySet<Placed> | undefined;
}

export function treeLines({ places, toggled, found }: Shown): TreeLine[] {
  const lines: TreeLine[] = [];
  const kept = found && new Set([...found].flatMap((placed) => [placed, ...above(placed)]));

  const walk = (placed: Placed, depth: number) => {
    if (kept && !kept.has(placed)) return;
    const children = childrenOf(placed);
    // While searching, what leads to a hit is open whatever was shut before.
    const leads = kept !== undefined && children.some((child) => kept.has(child));
    const isOpen = children.length > 0 && (leads || (toggled[placed.row.ref] ?? (kept === undefined && isOpenAtFirst(placed, places))));
    lines.push({ line: 'place', key: placed.row.ref, placed, depth, hasChildren: children.length > 0, isOpen });
    if (isOpen) for (const child of children) walk(child, depth + 1);
  };

  const group = (id: GroupId, tops: readonly Placed[]) => {
    const shown = kept ? tops.filter((placed) => kept.has(placed) || holds(placed, kept)) : tops;
    if (shown.length === 0) return;
    const key = `group:${id}` as const;
    const isOpen = kept !== undefined || (toggled[key] ?? false);
    lines.push({ line: 'group', key, id, count: shown.length, isOpen });
    if (isOpen) for (const placed of shown) walk(placed, 1);
  };

  const isLab = (placed: Placed) => placed.row.lab_id !== undefined;
  for (const placed of places.top) {
    if (!isLab(placed) && placed.row.closed === undefined) walk(placed, 0);
  }
  group(
    'closed',
    places.all.filter((placed) => placed.row.closed !== undefined && !placed.parent?.closed && !isLab(placed)),
  );
  group('labs', places.top.filter(isLab));
  return lines;
}

function holds(placed: Placed, kept: ReadonlySet<Placed>): boolean {
  return placed.children.some((child) => kept.has(child) || holds(child, kept));
}

/** Everything that must be open for a place to be seen. */
export function openTo(placed: Placed): Record<string, boolean> {
  const open: Record<string, boolean> = Object.fromEntries(above(placed).map((one) => [one.row.ref, true]));
  if (placed.closed) open['group:closed'] = true;
  if (placed.row.lab_id !== undefined) open['group:labs'] = true;
  return open;
}
