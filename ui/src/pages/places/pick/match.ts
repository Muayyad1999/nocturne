/**
 * What the place picker lists for a text.
 *
 * Found by everything a place is called, now or once; by its way down, whole
 * or in part (`b / 2a`); by words in any order. Then the names nearly like it,
 * and only then what would be made: nobody should make *Buidling B* beside
 * *Building B* because the list offered nothing else.
 */

import type { Nowhere, PlaceKind, Ref } from '@/api/types/places/door';
import { cleanName, fold, keysOf, nameProblem } from '../shared/fold';
import { guessKind } from '../shared/kinds';
import { nearest } from '../shared/near';
import { above, type NewLevel, type Placed, type Places } from '../shared/places';
import { isRange } from '../shared/range';
import { type Choice, NOWHERE_ORDER, NOWHERE_WORDS } from './choice';

export interface PlaceLine {
  line: 'place';
  placed: Placed;
  /** Another name it was found by: "also Room 114". */
  also?: string;
  /** Why it stands here: used last, a star, or nearly like what was typed. */
  because?: 'recent' | 'star' | 'near';
}

export interface MakeLine {
  line: 'make';
  under: Placed | null;
  levels: NewLevel[];
}

export interface NowhereLine {
  line: 'nowhere';
  nowhere: Nowhere;
}

export type PickLine = PlaceLine | MakeLine | NowhereLine;

export interface Picked {
  lines: PickLine[];
  /** How many places fit beyond those listed. */
  more: number;
  /** Why the text cannot be made into a place, where that is so. */
  why?: string;
}

export interface Wanted {
  places: Places;
  text: string;
  /** The last ones used, the latest first. */
  recent?: readonly Ref[];
  favourites?: readonly Ref[];
  /** What was chosen last on this page: a floor typed alone goes there. */
  beside?: Placed | undefined;
  /** May a place be made here. */
  make?: boolean;
  /** Is "it has no place" an answer here. */
  nowhere?: boolean;
  /** The lab it is about; without it the real network's places only. */
  lab?: string | undefined;
  /** Left out: a place cannot go into itself. */
  except?: (placed: Placed) => boolean;
  /** Kinds changed by hand, by the level they are of. */
  kinds?: Readonly<Record<number, PlaceKind>>;
  /** At most this many places are listed. */
  most?: number;
}

/** The parts of `HQ / Building B / Floor 2`; `Room 1/2` is one name. */
export function splitWay(text: string): string[] {
  const whole = text.trim();
  const spaced = [' / ', ' > ', ' › ', ' » ', ' \\ '].find((gap) => whole.includes(gap));
  let parts: string[];
  if (spaced) parts = whole.split(spaced);
  else {
    const tight = whole.split(/[/>›»]/);
    // `Building B/Closet 2A` is a way down; the last part may still be empty
    // while it is being typed.
    const words = tight.every((part, at) => /\p{L}/u.test(part) || (at === tight.length - 1 && part.trim() === ''));
    parts = tight.length > 1 && words ? tight : [whole];
  }
  return parts.map(cleanName).filter((part) => part !== '');
}

/** The names of a place, folded; made once for each and kept with it. */
const foldedNames = new WeakMap<Placed, FoldedName[]>();

interface FoldedName {
  text: string;
  /** 0 its name, 1 what else it is called. */
  rank: 0 | 1;
  keys: string[];
  /** The keys of what remains from each word on. */
  words: string[];
  /** Each word by itself: the `B` of *Building B*. */
  single: string[];
}

function namesOf(placed: Placed): FoldedName[] {
  let names = foldedNames.get(placed);
  if (!names) {
    const { name, short, number, also } = placed.row;
    const one = (text: string, rank: 0 | 1): FoldedName => {
      const words = text.split(/[\s\-_/.]+/);
      return {
        text,
        rank,
        keys: keysOf(fold(text)),
        words: words.slice(1).map((_, at) => fold(words.slice(at + 1).join(' ')).key),
        single: words.map((word) => fold(word).key),
      };
    };
    names = [
      one(name, 0),
      ...[short, number, ...(also ?? [])].filter((text) => text !== undefined && text !== '').map((text) => one(text as string, 1)),
    ];
    foldedNames.set(placed, names);
  }
  return names;
}

interface Fit {
  cost: number;
  also?: string;
}

/** From here on a fit is only the beginning of a name, or something in it. */
const BEGINS = 4;

/** How well a typed part fits one place: 0 is its name, larger is worse; one more by another name. */
function fits(placed: Placed, typed: readonly string[]): Fit | null {
  let best: Fit | null = null;
  for (const name of namesOf(placed)) {
    let cost = Number.POSITIVE_INFINITY;
    for (const key of typed) {
      if (key === '') continue;
      if (name.keys.includes(key)) cost = Math.min(cost, 0);
      // One letter is enough: `b` is Building B before it is the beginning of
      // Building A.
      else if (name.single.includes(key) || name.words.includes(key)) cost = Math.min(cost, 2);
      else if (name.keys.some((other) => other.startsWith(key))) cost = Math.min(cost, BEGINS);
      else if (name.words.some((other) => other.startsWith(key))) cost = Math.min(cost, 6);
      else if (name.keys.some((other) => other.includes(key))) cost = Math.min(cost, 8);
    }
    if (!Number.isFinite(cost)) continue;
    cost += name.rank;
    if (!best || cost < best.cost) best = { cost, also: name.rank === 1 ? name.text : undefined };
  }
  return best;
}

/** `b / 2a`: the last part fits the place, the others what it is in, in order. */
function fitsWay(placed: Placed, parts: readonly (readonly string[])[]): Fit | null {
  const own = fits(placed, parts.at(-1) ?? []);
  if (!own) return null;
  let cost = own.cost;
  let ring = above(placed);
  for (let at = parts.length - 2; at >= 0; at--) {
    let found = false;
    for (let up = ring.length - 1; up >= 0; up--) {
      const higher = ring[up];
      const fit = higher ? fits(higher, parts[at] ?? []) : null;
      if (!fit) continue;
      cost += fit.cost / 10;
      ring = ring.slice(0, up);
      found = true;
      break;
    }
    if (!found) return null;
  }
  return { cost, also: own.also };
}

/** Whether a word of its names begins so: `2` begins *2A*, and never *214*. */
function hasWord(placed: Placed, typed: readonly string[]): boolean {
  const begins = (name: string) =>
    typed.some((key) => name.startsWith(key) && !(/[0-9]$/.test(key) && /[0-9]/.test(name[key.length] ?? '')));
  return namesOf(placed).some((name) => name.keys.some(begins) || name.words.some(begins));
}

/** `b 2a`: every word in its own name or in the way to it, in any order. */
function fitsWords(placed: Placed, words: readonly string[][]): number | null {
  const ring = above(placed);
  let own = false;
  for (const word of words) {
    if (hasWord(placed, word)) own = true;
    else if (!ring.some((higher) => hasWord(higher, word))) return null;
  }
  return own ? 20 : null;
}

interface Hit extends Fit {
  placed: Placed;
  /** What was typed ends in a number or a letter that goes on in this name. */
  goesOn: boolean;
}

/**
 * Whether a typed part is a whole designation already: *Building 1* is not the
 * beginning of *Building 10* to somebody who has no Building 1 yet, nor
 * *Block D* that of *Block Delta*.
 */
function isWhole(part: string): boolean {
  return /[0-9]$/.test(fold(part).key) || /\P{L}\p{L}$/u.test(part.trim());
}

function hits(all: readonly Placed[], text: string): Hit[] {
  const typed = splitWay(text);
  const whole = isWhole(typed.at(-1) ?? '');
  const parts = typed.map((part) => keysOf(fold(part)));
  const words = text
    .split(/[\s/>›»]+/)
    .filter((word) => fold(word).key !== '')
    .map((word) => keysOf(fold(word)));
  const found: Hit[] = [];
  for (const placed of all) {
    const way = fitsWay(placed, parts);
    if (way) {
      found.push({ placed, cost: way.cost, also: way.also, goesOn: whole && way.cost >= BEGINS });
      continue;
    }
    const cost = words.length > 1 ? fitsWords(placed, words) : null;
    if (cost !== null) found.push({ placed, cost, goesOn: false });
  }
  return found;
}

/** Places called exactly like the parts, one under the other; as the engine walks. */
export function walkDown(
  all: readonly Placed[],
  parts: readonly string[],
): { found: Placed[]; missing: string[] } {
  let at: Placed[] = [];
  for (let depth = 0; depth < parts.length; depth++) {
    const typed = keysOf(fold(parts[depth] ?? ''));
    const called = all.filter((placed) => namesOf(placed).some((name) => name.keys.some((key) => typed.includes(key))));
    let next = called;
    if (depth > 0) {
      const direct = called.filter((placed) => placed.parent !== undefined && at.includes(placed.parent));
      next = direct.length > 0 ? direct : called.filter((placed) => above(placed).some((higher) => at.includes(higher)));
    }
    if (next.length === 0) return { found: at, missing: parts.slice(depth) };
    at = next;
  }
  return { found: at, missing: [] };
}

/** Kinds that are inside something: alone they are looked for in what was used last. */
const INSIDE: ReadonlySet<PlaceKind> = new Set(['floor', 'room', 'closet', 'area', 'rack', 'store']);

/** Where a new place of that kind most likely goes, best first; `null` is the top. */
function parentsFor(kind: PlaceKind, all: readonly Placed[], beside: Placed | undefined): (Placed | null)[] {
  const parents: (Placed | null)[] = [];
  const alike = all.filter((placed) => placed.row.kind === kind);
  const [first] = alike;
  // Every building there is stands in HQ: so will the next one.
  if (first && alike.every((placed) => placed.parent === first.parent)) parents.push(first.parent ?? null);
  if (INSIDE.has(kind) && beside) {
    // The nearest place that already has one like it, else the building.
    const ring = [beside, ...above(beside).reverse()];
    const holds = ring.find((placed) => placed.children.some((child) => child.row.kind === kind));
    const larger = ring.find((placed) => !INSIDE.has(placed.row.kind) || (kind !== 'floor' && placed.row.kind === 'floor'));
    const near = holds ?? larger;
    if (near) parents.unshift(near);
  }
  parents.push(null);
  return parents.filter((parent, at) => parents.indexOf(parent) === at).slice(0, 2);
}

function levelsFor(names: readonly string[], parent: Placed | null, kinds: Wanted['kinds']): NewLevel[] {
  let under = parent?.row.kind;
  return names.map((name, at) => {
    const kind = kinds?.[at] ?? guessKind(name, under);
    under = kind;
    return { name, kind };
  });
}

/** What the picker lists. */
export function pickLines({
  places,
  text,
  recent = [],
  favourites = [],
  beside,
  make = true,
  nowhere = true,
  lab,
  except,
  kinds,
  most = 50,
}: Wanted): Picked {
  const all = places.all.filter(
    (placed) => !placed.closed && placed.row.lab_id === lab && !(except?.(placed) ?? false),
  );
  const nowhereLines = nowhere ? NOWHERE_ORDER.map((word): NowhereLine => ({ line: 'nowhere', nowhere: word })) : [];

  if (fold(text).key === '') {
    const used = new Set<Placed>();
    const lines: PickLine[] = [];
    const add = (ref: Ref, because: 'recent' | 'star') => {
      const placed = places.byRef.get(ref);
      if (!placed || used.has(placed) || !all.includes(placed)) return;
      used.add(placed);
      lines.push({ line: 'place', placed, because });
    };
    recent.forEach((ref) => add(ref, 'recent'));
    favourites.forEach((ref) => add(ref, 'star'));
    const others = all.filter((placed) => !used.has(placed));
    const room = Math.max(0, most - lines.length);
    lines.push(...others.slice(0, room).map((placed): PlaceLine => ({ line: 'place', placed })), ...nowhereLines);
    return { lines, more: Math.max(0, others.length - room) };
  }

  const order = new Map(all.map((placed, at) => [placed, at]));
  const used = new Map(recent.map((ref, at) => [ref, at]));
  const found = hits(all, text).sort(
    (a, b) =>
      a.cost - b.cost ||
      (used.get(a.placed.row.ref) ?? recent.length) - (used.get(b.placed.row.ref) ?? recent.length) ||
      // The larger place first: `2` is Building 2 before it is a floor.
      a.placed.level - b.placed.level ||
      (order.get(a.placed) ?? 0) - (order.get(b.placed) ?? 0),
  );
  const listed = found.slice(0, most);
  const lineOf = ({ placed, also }: Hit): PlaceLine => ({ line: 'place', placed, also });
  const lines: PickLine[] = listed.filter((hit) => !hit.goesOn).map(lineOf);

  const parts = splitWay(text);
  const { found: deepest, missing } = walkDown(all, parts);
  let why: string | undefined;
  if (missing.length > 0) {
    // Offered before anything is made, and only where nothing is called so.
    const first = missing[0] ?? '';
    const inside = deepest.length > 0 ? all.filter((placed) => above(placed).some((higher) => deepest.includes(higher))) : all;
    const known = new Set(found.map((hit) => hit.placed));
    const near = nearest(first, inside.filter((placed) => !known.has(placed)), (placed) => placed.row.name);
    lines.push(...near.map((placed): PlaceLine => ({ line: 'place', placed, because: 'near' })));

    if (make) {
      why = missing.map((name) => (isRange(name) ? 'One thing is in one place: a range makes several.' : nameProblem(name))).find((one) => one !== null) ?? undefined;
      if (why === undefined) {
        // Under every place the way leads to, two at most: which of them is
        // meant is a question, and both are shown with their own way.
        const parents = deepest.length > 0 ? deepest.slice(0, 2) : parentsFor(kinds?.[0] ?? guessKind(first), all, beside);
        for (const under of parents) lines.push({ line: 'make', under, levels: levelsFor(missing, under, kinds) });
      }
    }
  }

  lines.push(...listed.filter((hit) => hit.goesOn).map(lineOf));

  // Found by its words, like everything else: "cloud", "no place".
  const key = fold(text).key;
  if (nowhere) {
    const word = NOWHERE_ORDER.filter((one) => fold(NOWHERE_WORDS[one]).key.includes(key) || one.startsWith(key));
    const all = ['noplace', 'nowhere', 'none', 'ithasnoplace'].some((known) => known.startsWith(key));
    lines.push(...nowhereLines.filter((line) => all || word.includes(line.nowhere)));
  }
  return { lines, more: Math.max(0, found.length - most), why };
}

/** Every place a text finds, the best first: for looking, not for choosing. */
export function findPlaces(all: readonly Placed[], text: string): Placed[] {
  if (fold(text).key === '') return [];
  return hits(all, text)
    .sort((a, b) => a.cost - b.cost || a.placed.level - b.placed.level)
    .map((hit) => hit.placed);
}

/** The choice a line stands for. */
export function choiceOf(line: PickLine): Choice {
  if (line.line === 'nowhere') return { is: 'nowhere', nowhere: line.nowhere };
  if (line.line === 'place') return choiceOfPlace(line.placed);
  const plan = line.under?.planned;
  // Under a place that is itself still to be made, the way begins higher up.
  if (plan) return { is: 'new', under: plan.under, levels: [...plan.levels, ...line.levels] };
  return { is: 'new', under: line.under?.row.ref ?? null, levels: line.levels };
}

export function choiceOfPlace(placed: Placed): Choice {
  return placed.planned ? { is: 'new', ...placed.planned } : { is: 'place', ref: placed.row.ref };
}

/**
 * The one place a text names without a doubt, for a field that is left while
 * something stands in it.
 */
export function certain(wanted: Wanted): Choice | null {
  const parts = splitWay(wanted.text);
  if (parts.length === 0) return null;
  const all = wanted.places.all.filter(
    (placed) => !placed.closed && placed.row.lab_id === wanted.lab && !(wanted.except?.(placed) ?? false),
  );
  const { found, missing } = walkDown(all, parts);
  const [only] = found;
  return missing.length === 0 && found.length === 1 && only ? choiceOfPlace(only) : null;
}

/** The place a text from somewhere else names: the one of that name, else the one the picker would make. */
export function placeForText(text: string, places: Places): Choice | null {
  const known = certain({ places, text, nowhere: false });
  if (known) return known;
  const make = pickLines({ places, text, nowhere: false }).lines.find((line) => line.line === 'make');
  return make ? choiceOf(make) : null;
}
