/**
 * What is on the sheet of *Set buildings* before it is saved: which thing gets
 * which place, and the switches nobody can read that were written down on the
 * way. All of it is saved as one step, so one Undo takes all of it back.
 */

import type { Applied, Candidate, GearKind, Op, Problem, Ref } from '@/api/types/places/door';
import { formatCount } from '@/lib/format';
import { meantIn, ownProblems, wayFor } from '../door/answers';
import { type Choice, NewPlaces, sameChoice, settledChoice } from '../pick/choice';
import { certain, choiceOf, pickLines } from '../pick/match';
import { cleanName, doorName } from '../shared/fold';
import type { Places } from '../shared/places';
import { apart } from '../shared/text';
import { holderIn, portsText } from './hangsOn';

/** A row: a thing that is there. */
export interface Thing {
  ref: Ref;
  deviceId?: string;
  name: string;
  kind: GearKind;
  /** What helps to recognise it: model and address. */
  hint: string;
  /** The Site of the inventory; empty where it has none. */
  site: string;
  /** `8p+2c`, where somebody counted them. */
  ports?: string;
  /** Where somebody wrote it is. */
  was: Choice | null;
  /** Who wrote that, and when; missing where nobody did. */
  wrote?: { by: string; at: number };
  /** Somebody wrote "do not touch" on it. */
  keepOff?: boolean;
}

/** A switch nobody can read, written down here and not saved yet. */
export interface Box {
  key: string;
  name: string;
  /** "8", "8p+2c"; empty where nobody counted. */
  ports: string;
  /** What it hangs on, as typed: "SW-CORE Gi1/0/5"; empty where nobody knows. */
  on: string;
  /** What was meant by it, where the text alone could mean two things. */
  onRef?: Ref;
  /** Ways out that were chosen for its cable: "take out the one that is there". */
  first?: readonly Op[];
}

export interface Sheet {
  /** By the ref of the thing or the key of the box; `null` takes it out of its place. */
  chosen: ReadonlyMap<string, Choice | null>;
  /** Where each of them was when it was chosen: see {@link isOvertaken}. */
  seen: ReadonlyMap<string, Choice | null>;
  boxes: readonly Box[];
  /** What was taken last: the next row is offered it. */
  last: Choice | null;
  /** How many boxes there were: their keys are never used twice. */
  counted: number;
}

/** The key of one that is not in the inventory and only on this sheet. */
export const isBoxKey = (key: string) => key.startsWith('box:');

export const EMPTY_SHEET: Sheet = { chosen: new Map(), seen: new Map(), boxes: [], last: null, counted: 0 };

export interface RowKey {
  key: string;
  was: Choice | null;
}

/** Gives these rows one place; a row that is there already is no change. */
export function choose(sheet: Sheet, rows: readonly RowKey[], choice: Choice | null): Sheet {
  const chosen = new Map(sheet.chosen);
  const seen = new Map(sheet.seen);
  for (const { key, was } of rows) {
    seen.set(key, was);
    if (sameChoice(choice, was) && !key.startsWith('box:')) chosen.delete(key);
    else if (choice === null && key.startsWith('box:')) chosen.delete(key);
    else chosen.set(key, choice);
  }
  return { ...sheet, chosen, seen, last: choice ?? sheet.last };
}

/**
 * Whether somebody else gave it another place after this one was chosen. The
 * later of the two wins when it is saved, and that is to be seen before.
 */
export function isOvertaken(sheet: Sheet, { key, was }: RowKey): boolean {
  const seen = sheet.seen.get(key);
  const chosen = sheet.chosen.get(key);
  return seen !== undefined && chosen !== undefined && !sameChoice(seen, was) && !sameChoice(chosen, was);
}

/** The place of a row as the sheet shows it. */
export function placeOf(sheet: Sheet, { key, was }: RowKey): Choice | null {
  const chosen = sheet.chosen.get(key);
  return chosen === undefined ? was : chosen;
}

export function addBox(sheet: Sheet, box: Omit<Box, 'key'>, place: Choice | null): Sheet {
  const counted = sheet.counted + 1;
  const key = `box:${counted}`;
  const added = { ...sheet, counted, boxes: [...sheet.boxes, { key, ...box, name: cleanName(box.name) }] };
  return place ? choose(added, [{ key, was: null }], place) : added;
}

export function changeBox(sheet: Sheet, key: string, change: Partial<Omit<Box, 'key'>>): Sheet {
  return { ...sheet, boxes: sheet.boxes.map((box) => (box.key === key ? { ...box, ...change } : box)) };
}

export function dropBox(sheet: Sheet, key: string): Sheet {
  const chosen = new Map(sheet.chosen);
  chosen.delete(key);
  return { ...sheet, chosen, boxes: withoutBoxes(sheet.boxes, new Set([key])) };
}

/**
 * The boxes that stay. One that was said to hang on a box that goes says so by
 * its text again: what goes is either written by now, and found by its name,
 * or nowhere.
 */
function withoutBoxes(boxes: readonly Box[], gone: ReadonlySet<string>): Box[] {
  return boxes
    .filter((box) => !gone.has(box.key))
    .map((box) => {
      const on = boxMeant(box);
      if (on === undefined || !gone.has(on)) return box;
      const { onRef: _, ...rest } = box;
      return rest;
    });
}

/** The box of this sheet that another one was said to hang on. */
function boxMeant(box: Box): string | undefined {
  const number = /^tmp:box(\d+)(?:\s|$)/.exec(box.onRef ?? '')?.[1];
  return number === undefined ? undefined : `box:${number}`;
}

/** The sheet with every place that is there by now, see {@link settledChoice}. */
export function settleSheet(sheet: Sheet, places: Places): Sheet {
  const chosen = new Map([...sheet.chosen].map(([key, choice]) => [key, settledChoice(choice, places)]));
  const last = settledChoice(sheet.last, places);
  const isSame = last === sheet.last && [...chosen].every(([key, choice]) => choice === sheet.chosen.get(key));
  return isSame ? sheet : { ...sheet, chosen, last };
}

/** How many rows would be written. */
export function countOf(sheet: Sheet): number {
  const things = [...sheet.chosen.keys()].filter((key) => !key.startsWith('box:')).length;
  return things + sheet.boxes.length;
}

/** What is said once a sheet is saved: only of what got a place that it has one. */
export function savedWords(sheet: Sheet, nameOf: (key: string) => string, textOf: (choice: Choice) => string): string {
  const n = countOf(sheet);
  const placed = [...sheet.chosen].flatMap(([key, choice]) => (choice === null ? [] : [{ key, choice }]));
  const [first] = placed;
  if (n === 1 && first) return `${nameOf(first.key)}: ${textOf(first.choice)}`;
  if (n === 1) {
    const [box] = sheet.boxes;
    return box ? `${nameOf(box.key)} is written down` : `${nameOf([...sheet.chosen.keys()][0] ?? '')} is out of its place`;
  }
  if (placed.length === n) return `${formatCount(n)} things have their place`;
  return placed.length === 0
    ? `${formatCount(n)} things are saved`
    : `${formatCount(n)} things are saved, ${formatCount(placed.length)} of them with a place`;
}

/** What stays when these rows are written: those that could not be. */
export function without(sheet: Sheet, written: ReadonlySet<string>): Sheet {
  return {
    ...sheet,
    chosen: new Map([...sheet.chosen].filter(([key]) => !written.has(key))),
    boxes: withoutBoxes(sheet.boxes, written),
  };
}

/**
 * What stays after `saved` was written: also what was chosen while the answer
 * was on its way, for a row that was among them too. One nobody can read is
 * there now and has to go: on the sheet it would be made a second time.
 */
export function afterSaving(now: Sheet, saved: Sheet, written: ReadonlySet<string>): Sheet {
  const same = [...written].filter((key) => isBoxKey(key) || sameChoice(now.chosen.get(key) ?? null, saved.chosen.get(key) ?? null));
  return {
    ...without(now, new Set(same)),
    // Where the others were before is over, and it was this sheet that changed
    // it: nobody else is to be named for that.
    seen: new Map([...now.seen].filter(([key]) => !written.has(key))),
  };
}

/** What a box of the sheet is called in its operations. */
const tmpOf = (key: string) => `tmp:${key.replace(':', '')}`;

/**
 * One of the names offered was meant; the port that was typed behind it stays.
 * `isKnown`: its reference holds when it is sent. Where it does not, its name
 * is all there is of it.
 */
export function meanBox(sheet: Sheet, key: string, said: string, { ref, name }: Candidate, isKnown: boolean): Sheet {
  const box = sheet.boxes.find((one) => one.key === key);
  const onRef = box && meantIn(box.onRef ?? box.on, said, ref);
  if (!box || onRef == null) return sheet;
  const on = ref.startsWith('port:')
    ? `${box.on.trim().slice(0, -said.length)}${name}`
    : `${name}${box.on.trim().slice(said.length)}`;
  const { onRef: _, ...rest } = box;
  return {
    ...sheet,
    boxes: sheet.boxes.map((one) => (one.key === key ? { ...rest, on, ...(isKnown ? { onRef } : {}) } : one)),
  };
}

/** A way out for the cable of a box, which goes in front of it. */
export function wayOutOfBox(sheet: Sheet, key: string, way: Op): Sheet {
  const box = sheet.boxes.find((one) => one.key === key);
  if (!box) return sheet;
  const op = wayFor({ op: 'cable.connect', a: box.onRef ?? box.on, b: tmpOf(key) }, way);
  return changeBox(sheet, key, { first: [...(box.first ?? []), op] });
}

export interface SheetOps {
  ops: Op[];
  /** By the number of the operation: the rows it is for. */
  rows: string[][];
}

/** The operations that make the sheet true, new places first. */
export function opsOf(sheet: Sheet, leave: ReadonlySet<string> = new Set()): SheetOps {
  const made = new NewPlaces();
  const users = new Map<string, string[]>();
  const ops: { op: Op; key: string }[] = [];
  // After all of the boxes: one may hang on another that stands below it.
  const cables: { op: Op; key: string }[] = [];

  /** `place` or `nowhere`, and who uses the places made for it. */
  const where = (key: string, choice: Choice) => {
    if (choice.is === 'nowhere') return { nowhere: choice.nowhere };
    const place = made.said(choice);
    if (choice.is === 'new') {
      // Each level on the way is there because of this row too.
      for (let depth = 1; depth <= choice.levels.length; depth++) {
        const level = made.said({ ...choice, levels: choice.levels.slice(0, depth) });
        users.set(level, [...(users.get(level) ?? []), key]);
      }
    }
    return { place };
  };

  for (const [key, choice] of sheet.chosen) {
    if (key.startsWith('box:') || leave.has(key)) continue;
    ops.push({
      key,
      op:
        choice === null
          ? // Out of its place, and nobody says where it is.
            { op: 'gear.save', ref: key, place: null }
          : { op: 'gear.put', ref: key, ...where(key, choice) },
    });
  }
  for (const box of sheet.boxes) {
    if (leave.has(box.key)) continue;
    const tmp = box.key.replace(':', '');
    const choice = sheet.chosen.get(box.key);
    const ports = portsText(box.ports);
    ops.push({
      key: box.key,
      op: {
        op: 'gear.save',
        tmp,
        kind: 'unmanaged_switch',
        name: box.name,
        ...(ports ? { ports } : {}),
        ...(choice ? where(box.key, choice) : {}),
      },
    });
    const on = box.onRef ?? box.on.trim();
    if (on) {
      cables.push(...(box.first ?? []).map((op) => ({ key: box.key, op })));
      cables.push({ key: box.key, op: { op: 'cable.connect', a: on, b: tmpOf(box.key) } });
    }
  }
  ops.push(...cables);
  const placed = made.ops;
  return {
    ops: [...placed, ...ops.map((one) => one.op)],
    rows: [
      ...placed.map((op) => ('tmp' in op && op.tmp ? (users.get(`tmp:${op.tmp}`) ?? []) : [])),
      ...ops.map((one) => [one.key]),
    ],
  };
}

/** What the page knows and the sheet does not. */
export interface PageWords {
  /** Whether a thing is written down: its reference holds when it is sent. */
  isThere: (ref: Ref) => boolean;
  textOf: (choice: Choice) => string;
}

/**
 * The names the door offers, as they can be sent. Another box of this sheet is
 * not written yet, and the reference the door gave it while it looked is good
 * for nothing afterwards: it is offered by the name it has in the operations,
 * and by where it stands on the page, for two may be called the same.
 */
function asSent(names: readonly Candidate[], boxes: readonly Box[], { isThere, textOf }: PageWords, chosen: Sheet['chosen']): Candidate[] {
  const sent: Candidate[] = [];
  const done = new Set<string>();
  for (const one of names) {
    const name = doorName(one.name);
    const alike = !one.ref.startsWith('gear:') || isThere(one.ref) ? [] : boxes.filter((box) => doorName(box.name) === name);
    if (alike.length === 0) sent.push(one);
    else if (!done.has(name)) {
      done.add(name);
      for (const box of alike) {
        const choice = chosen.get(box.key);
        const line = [`line ${boxes.indexOf(box) + 1} of this page`, ...(choice ? [textOf(choice)] : [])].join(' · ');
        sent.push({ ref: tmpOf(box.key), name: box.name, line });
      }
    }
  }
  return sent;
}

/**
 * What stands beside the rows. A box that hangs on another one of the sheet
 * which cannot be saved waits with it: written alone it would lose its cable.
 */
export function rowProblems(applied: Applied, of: SheetOps, sheet: Sheet, page: PageWords): Map<string, Problem[]> {
  const found = problemsOf(applied, of);
  for (const [key, all] of found) {
    const own = doorName(sheet.boxes.find((box) => box.key === key)?.name ?? '');
    // Nothing hangs on itself, however alike the names are.
    const others = (names: Candidate[] | undefined) =>
      names && asSent(names, sheet.boxes, page, sheet.chosen).filter((one) => own === '' || doorName(one.name) !== own);
    found.set(
      key,
      ownProblems(all).map((problem) => ({
        ...problem,
        ...(problem.near ? { near: others(problem.near) } : {}),
        ...(problem.candidates ? { candidates: others(problem.candidates) } : {}),
      })),
    );
  }
  for (let isMore = true; isMore; ) {
    isMore = false;
    const stopped = stoppedRows(found);
    const stuck = sheet.boxes.filter((box) => stopped.has(box.key)).map((box) => ({ name: box.name, hint: '', key: box.key }));
    for (const box of sheet.boxes) {
      if (stopped.has(box.key)) continue;
      const meant = boxMeant(box);
      const on =
        box.onRef === undefined ? holderIn(box.on, stuck)?.holder : stuck.find((one) => meant !== undefined && one.key === meant);
      if (!on) continue;
      found.set(box.key, [{ level: 'stop', code: 'not_found', text: `It waits for ${apart(on.name)}, which it hangs on.` }]);
      isMore = true;
    }
  }
  return found;
}

/**
 * Names that are there already, beside the box that has one again. Two things
 * may be called the same, and nothing stops it; but most often it is the same
 * switch, written down twice.
 */
export function namesakes(boxes: readonly Box[], things: readonly Thing[]): Map<string, Problem> {
  const found = new Map<string, Problem>();
  if (boxes.length === 0) return found;
  const there = new Map(things.map((thing) => [doorName(thing.name), thing]));
  const above = new Set<string>();
  for (const box of boxes) {
    const name = doorName(box.name);
    const thing = there.get(name);
    if (thing || above.has(name)) {
      const which = thing ? `${apart(thing.name)}${thing.hint ? ` (${thing.hint})` : ''} is there already` : 'One of that name stands above';
      found.set(box.key, { level: 'look', code: 'others_too', text: `${which}. Saved, this is one more.` });
    }
    above.add(name);
  }
  return found;
}

/** The problems of an answer beside the rows they are for. */
export function problemsOf(applied: Applied, { rows }: SheetOps): Map<string, Problem[]> {
  const found = new Map<string, Problem[]>();
  for (const { i, problems } of applied.ops) {
    for (const key of rows[i] ?? []) {
      if (problems?.length) found.set(key, [...(found.get(key) ?? []), ...problems]);
    }
  }
  return found;
}

/**
 * The rows of which something is stopped: none of a row is written then. What
 * only wants a reason is no such row: the reason is asked once, for all.
 */
export function stoppedRows(problems: ReadonlyMap<string, readonly Problem[]>): Set<string> {
  return new Set([...problems].filter(([, all]) => all.some((problem) => problem.level === 'stop')).map(([key]) => key));
}

/** The rows that a list of operations wrote, whatever was asked in between. */
export function writtenRows(sent: readonly Op[]): Set<string> {
  const keys = new Set<string>();
  for (const op of sent) {
    if (op.op === 'gear.put') keys.add(op.ref);
    else if (op.op === 'gear.save') {
      if ('ref' in op) keys.add(op.ref);
      else if (op.tmp) keys.add(op.tmp.replace(/^box/, 'box:'));
    }
  }
  return keys;
}

/** The place a Site names: the one of that name, else the one the picker would make. */
function placeForSite(site: string, places: Places): Choice | null {
  const known = certain({ places, text: site });
  if (known) return known;
  const make = pickLines({ places, text: site, nowhere: false }).lines.find((line) => line.line === 'make');
  return make ? choiceOf(make) : null;
}

/**
 * What the Sites of the inventory say, as places. Nothing is written by it: it
 * only fills the sheet.
 */
export function fromSites(sheet: Sheet, things: readonly Thing[], places: Places): Sheet {
  const known = new Map<string, Choice | null>();
  let next = sheet;
  for (const thing of things) {
    const site = cleanName(thing.site);
    if (site === '' || thing.was !== null || sheet.chosen.has(thing.ref)) continue;
    const key = doorName(site);
    if (!known.has(key)) known.set(key, placeForSite(site, places));
    const choice = known.get(key);
    // A text no place can be called: its row stays empty, and is seen so.
    if (choice) next = choose(next, [{ key: thing.ref, was: null }], choice);
  }
  // Whoever goes on by hand is offered what they chose, not the last Site.
  return { ...next, last: sheet.last };
}

/** How many different places the Sites name that are not written yet. */
export function sitesToUse(things: readonly Thing[]): { sites: string[]; things: number } {
  const sites = new Map<string, string>();
  let count = 0;
  for (const thing of things) {
    const site = cleanName(thing.site);
    if (site === '' || thing.was !== null) continue;
    count += 1;
    if (!sites.has(doorName(site))) sites.set(doorName(site), site);
  }
  return { sites: [...sites.values()], things: count };
}
