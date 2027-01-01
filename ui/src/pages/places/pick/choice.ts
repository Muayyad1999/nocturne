/**
 * What is chosen in the place picker, and the operations that make it true.
 *
 * A place that is there is its reference. One that is not there yet is the way
 * down to it, with the kind of each level: it is made in the same step as what
 * goes into it, so there is no place without its thing when a step fails, and
 * one Undo takes both back.
 */

import type { Nowhere, Op, Ref, Said } from '@/api/types/places/door';
import { doorName } from '../shared/fold';
import { GAP, type NewLevel, type Places, type Planned, wayTo } from '../shared/places';

export type Choice =
  | { is: 'place'; ref: Ref }
  | ({ is: 'new' } & Planned)
  | { is: 'nowhere'; nowhere: Nowhere };

export const NOWHERE_WORDS: Record<Nowhere, string> = {
  virtual: 'virtual',
  cloud: 'in the cloud',
  moves: 'moves about',
};

export const NOWHERE_ORDER: readonly Nowhere[] = ['virtual', 'cloud', 'moves'];

/** One text a choice, so that two rows with one new building make it once. */
export function choiceKey(choice: Choice): string {
  if (choice.is === 'place') return choice.ref;
  if (choice.is === 'nowhere') return `nowhere:${choice.nowhere}`;
  return newKey(choice.under, choice.levels);
}

function newKey(under: Ref | null, levels: readonly NewLevel[]): string {
  return `new:${under ?? ''}\n${levels.map((level) => doorName(level.name)).join('\n')}`;
}

export function sameChoice(one: Choice | null, other: Choice | null): boolean {
  if (one === null || other === null) return one === other;
  return choiceKey(one) === choiceKey(other);
}

/**
 * A place that was to be made and is there by now: that one is meant. Made a
 * second time it would be refused, and the row with it. What is still missing
 * below it stays to be made.
 */
export function settledChoice<C extends Choice | null>(choice: C, places: Places): C | Choice {
  if (choice?.is !== 'new') return choice;
  let under = choice.under;
  let depth = 0;
  for (const { name } of choice.levels) {
    const beside = under === null ? places.top : (places.byRef.get(under)?.children ?? []);
    const there = beside.find((one) => !one.planned && one.row.lab_id === undefined && doorName(one.row.name) === doorName(name));
    if (!there) break;
    under = there.row.ref;
    depth += 1;
  }
  if (depth === 0 || under === null) return choice;
  return depth === choice.levels.length
    ? { is: 'place', ref: under }
    : { is: 'new', under, levels: choice.levels.slice(depth) };
}

/** What it is called: `Building B / Floor 2`, whole or only its last part. */
export function choiceText(choice: Choice, places: Places, how: 'whole' | 'last' = 'whole'): string {
  if (choice.is === 'nowhere') return `No place (${NOWHERE_WORDS[choice.nowhere]})`;
  if (choice.is === 'place') {
    const placed = places.byRef.get(choice.ref);
    // Somebody removed it since: say so instead of showing an id.
    if (!placed) return 'a place that is gone';
    return how === 'last' ? placed.row.name : wayTo(placed);
  }
  const names = choice.levels.map((level) => level.name);
  if (how === 'last') return names.at(-1) ?? '';
  const under = choice.under === null ? undefined : places.byRef.get(choice.under);
  return [...(under ? [wayTo(under)] : []), ...names].join(GAP);
}

/** The new places among some choices, for {@link withPlanned}. */
export function plannedOf(choices: Iterable<Choice | null>): Planned[] {
  const planned = new Map<string, Planned>();
  for (const choice of choices) {
    if (choice?.is === 'new') planned.set(choiceKey(choice), { under: choice.under, levels: choice.levels });
  }
  return [...planned.values()];
}

/**
 * Collects the places a list of operations has to make first, each once: the
 * rows of *Set buildings* may name one new building twenty times.
 */
export class NewPlaces {
  readonly #made = new Map<string, { tmp: string; op: Op }>();
  readonly #prefix: string;

  constructor(prefix = 'new') {
    this.#prefix = prefix;
  }

  /** What to write where the place is named: a reference, or a `tmp:` name. */
  said(choice: Extract<Choice, { is: 'place' | 'new' }>): Said {
    if (choice.is === 'place') return choice.ref;
    let parent: Said | null = choice.under;
    for (let depth = 0; depth < choice.levels.length; depth++) {
      const level = choice.levels[depth];
      if (!level) break;
      const key = newKey(choice.under, choice.levels.slice(0, depth + 1));
      let made = this.#made.get(key);
      if (!made) {
        const tmp = `${this.#prefix}${this.#made.size + 1}`;
        made = {
          tmp,
          op: {
            op: 'place.save',
            tmp,
            name: level.name,
            kind: level.kind,
            ...(parent === null ? {} : { parent }),
          },
        };
        this.#made.set(key, made);
      }
      parent = `tmp:${made.tmp}`;
    }
    return parent ?? '';
  }

  /** The operations that make them, a parent before what is in it. */
  get ops(): Op[] {
    return [...this.#made.values()].map((made) => made.op);
  }
}
