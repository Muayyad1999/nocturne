/**
 * The tree of places as the pages use it: every place with what it is in and
 * what is in it, from the one answer of `places.list`.
 */

import type { PlaceKind, Ref } from '@/api/types/places/door';
import type { PlaceList, PlaceRow } from '@/api/types/places/tree';
import { doorName } from './fold';

/** One level of a way down that is not there yet. */
export interface NewLevel {
  name: string;
  kind: PlaceKind;
}

/** Places that somebody chose and nobody has saved yet: made with the step. */
export interface Planned {
  /** The place that is there, or the top. */
  under: Ref | null;
  levels: readonly NewLevel[];
}

export interface Placed {
  row: PlaceRow;
  parent?: Placed;
  children: Placed[];
  /** 0 at the top. */
  level: number;
  /** It is closed, or something above it is. */
  closed: boolean;
  /** It is not there yet: see {@link withPlanned}. */
  planned?: Planned;
}

export interface Places {
  /** In the order they are shown: a parent before what is in it. */
  all: readonly Placed[];
  top: readonly Placed[];
  byRef: ReadonlyMap<Ref, Placed>;
  byId: ReadonlyMap<string, Placed>;
}

export const NO_PLACES: Places = { all: [], top: [], byRef: new Map(), byId: new Map() };

/**
 * Makes the tree. The list arrives in the order it is shown, a parent before
 * its children; a row whose parent is not in it stands at the top, because a
 * place left out of a picture is a place somebody writes down twice.
 */
export function placesOf(list: Pick<PlaceList, 'places'> | undefined): Places {
  if (!list) return NO_PLACES;
  const byRef = new Map<Ref, Placed>();
  const byId = new Map<string, Placed>();
  for (const row of list.places) {
    const placed: Placed = { row, children: [], level: 0, closed: row.closed !== undefined };
    byRef.set(row.ref, placed);
    byId.set(row.id, placed);
  }
  const top: Placed[] = [];
  for (const placed of byRef.values()) {
    const parent = placed.row.parent === undefined ? undefined : byRef.get(placed.row.parent);
    // Two rows that name each other as parent cannot be written; an answer
    // that has them all the same must not hang the page.
    if (parent && parent !== placed && !isUnder(parent, placed)) {
      placed.parent = parent;
      parent.children.push(placed);
    } else top.push(placed);
  }
  const all: Placed[] = [];
  const walk = (placed: Placed, level: number, closed: boolean) => {
    placed.level = level;
    placed.closed = closed || placed.row.closed !== undefined;
    all.push(placed);
    for (const child of placed.children) walk(child, level + 1, placed.closed);
  };
  for (const placed of top) walk(placed, 0, false);
  return { all, top, byRef, byId };
}

/**
 * The same tree with the places that are chosen and not saved yet, so that the
 * second switch in *Building D* finds it as if it were there. Their `ref` is
 * of this page only and is never sent.
 */
export function withPlanned(places: Places, planned: readonly Planned[]): Places {
  if (planned.length === 0) return places;
  const rows: { row: PlaceRow; planned?: Planned }[] = places.all.map((placed) => ({ row: placed.row }));
  const made = new Map<string, Ref>();
  for (const { under, levels } of planned) {
    let parent: Ref | undefined = under ?? undefined;
    for (let depth = 0; depth < levels.length; depth++) {
      const level = levels[depth];
      if (!level) break;
      const way = `${under ?? ''}\n${levels.slice(0, depth + 1).map((one) => doorName(one.name)).join('\n')}`;
      let ref = made.get(way);
      if (!ref) {
        ref = `planned:${made.size + 1}`;
        made.set(way, ref);
        rows.push({
          row: { id: ref, ref, kind: level.kind, name: level.name, parent, devices: 0 },
          planned: { under, levels: levels.slice(0, depth + 1) },
        });
      }
      parent = ref;
    }
  }
  const all = placesOf({ places: rows.map((one) => one.row) });
  for (const { row, planned: plan } of rows) {
    const placed = all.byRef.get(row.ref);
    if (placed && plan) placed.planned = plan;
  }
  return all;
}

/** Whether `placed` is `other` or somewhere in it. */
export function isUnder(placed: Placed, other: Placed): boolean {
  for (let at: Placed | undefined = placed; at; at = at.parent) if (at === other) return true;
  return false;
}

/** What a place is in, from the top, without itself. */
export function above(placed: Placed): Placed[] {
  const path: Placed[] = [];
  for (let at = placed.parent; at; at = at.parent) path.unshift(at);
  return path;
}

/** Between the parts of a way down, as one types it and as it is read out. */
export const GAP = ' / ';

/** `HQ / Building B / Floor 2`, the place itself last. */
export function wayTo(placed: Placed): string {
  return [...above(placed), placed].map((one) => one.row.name).join(GAP);
}

/** What it is in, or nothing at the top. */
export function wayAbove(placed: Placed): string {
  return above(placed)
    .map((one) => one.row.name)
    .join(GAP);
}

/**
 * The place a person standing outside would call "the building": itself or the
 * nearest above it. A mast and an outdoor place stand for themselves.
 */
export function buildingOf(placed: Placed): Placed | undefined {
  for (let at: Placed | undefined = placed; at; at = at.parent) {
    if (STANDS_ALONE.has(at.row.kind)) return at;
  }
  return undefined;
}

const STANDS_ALONE: ReadonlySet<PlaceKind> = new Set(['building', 'mast', 'outdoor']);
