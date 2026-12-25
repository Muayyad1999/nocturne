/**
 * `Floor [0-4]` is five floors: brackets in a name count, and the names are
 * shown before anything is made. The rule is the engine's
 * (`nocturne-cabling`, `range/text.rs`): counted before it is spelled out, so
 * `[1-1000][1-1000]` is refused and not tried.
 */

import { formatCount } from '@/lib/format';

/**
 * The most names one text may stand for here. The engine takes twenty
 * thousand operations in a step; nobody reads more than a thousand names
 * before pressing Enter, and that is what they are shown for.
 */
export const MOST = 1000;

interface Run {
  from: number;
  to: number;
  step: number;
  only: 0 | 1 | null;
  /** How many digits at least; null for letters. */
  width: number | null;
}

const NUMBER = /^[0-9]{1,8}$/;

/** `7`, `1-24`, `24-1`, `1-47/2`, `a-d`; with `only`, the odd or even ones. */
function run(text: string, only: 0 | 1 | null): Run | null {
  const [span = '', stepText, more] = text.trim().split('/');
  if (more !== undefined) return null;
  const ends = span.split(/[-–—]/).map((end) => end.trim());
  if (ends.length > 2) return null;
  const [from = '', to = from] = ends;
  let step = 1;
  if (stepText !== undefined) {
    // A step is of a run: `7/2` is a port of module 7, not a range.
    if (!NUMBER.test(stepText.trim()) || ends.length !== 2) return null;
    step = Number(stepText);
    if (step === 0) return null;
  }
  if (NUMBER.test(from) && NUMBER.test(to)) {
    const padded = (from.length > 1 && from.startsWith('0')) || (to.length > 1 && to.startsWith('0'));
    return { from: Number(from), to: Number(to), step, only, width: padded ? Math.max(from.length, to.length) : 1 };
  }
  const letters = /^[a-z]$/.test(from) && /^[a-z]$/.test(to) ? true : /^[A-Z]$/.test(from) && /^[A-Z]$/.test(to);
  if (!letters || only !== null) return null;
  return { from: from.charCodeAt(0), to: to.charCodeAt(0), step, only: null, width: null };
}

function count({ from, to, step, only }: Run): number {
  const span = Math.abs(from - to);
  if (only === null) return Math.floor(span / step) + 1;
  const skip = from % 2 === only ? 0 : 1;
  return span < skip ? 0 : Math.floor((span - skip) / 2) + 1;
}

function spell(one: Run): string[] {
  const step = one.only === null ? one.step : 2;
  const skip = one.only !== null && one.from % 2 !== one.only ? 1 : 0;
  return Array.from({ length: count(one) }, (_, at) => {
    const distance = skip + at * step;
    const value = one.from <= one.to ? one.from + distance : one.from - distance;
    return one.width === null ? String.fromCharCode(value) : String(value).padStart(one.width, '0');
  });
}

/** `1,3,7-12`; null where a part of it is no run. */
function runs(text: string): Run[] | null {
  const said = /^\s*(odd|even) (.*)$/i.exec(text);
  const only = said ? (said[1]?.toLowerCase() === 'odd' ? 1 : 0) : null;
  const all = (said?.[2] ?? text).split(/[,;]/).map((part) => run(part, only));
  return all.every((one) => one !== null) ? all : null;
}

type Piece = string | Run[];

/** A text cut at its brackets. Brackets without a range are part of the name. */
function pieces(text: string): Piece[] {
  const found: Piece[] = [];
  let plain = '';
  let at = 0;
  while (at < text.length) {
    const close = text[at] === '[' ? text.indexOf(']', at) : -1;
    const inside = close > at ? runs(text.slice(at + 1, close)) : null;
    if (inside) {
      if (plain) found.push(plain);
      plain = '';
      found.push(inside);
      at = close + 1;
    } else {
      plain += text[at] ?? '';
      at += 1;
    }
  }
  if (plain) found.push(plain);
  return found;
}

export type Names = { ok: true; names: string[] } | { ok: false; why: string };

/** Every name a text stands for: one where it has no range. */
export function namesOf(text: string): Names {
  const parts = pieces(text);
  const total = parts.reduce(
    (product, piece) => (typeof piece === 'string' ? product : product * piece.reduce((sum, one) => sum + count(one), 0)),
    1,
  );
  if (total > MOST) {
    const many = Number.isSafeInteger(total) ? formatCount(total) : 'more than can be counted';
    return { ok: false, why: `That would be ${many}; ${formatCount(MOST)} is the most at once.` };
  }
  let made = [''];
  for (const piece of parts) {
    if (typeof piece === 'string') made = made.map((name) => name + piece);
    else {
      const ends = piece.flatMap(spell);
      made = made.flatMap((name) => ends.map((end) => name + end));
    }
  }
  return made.length > 0 ? { ok: true, names: made } : { ok: false, why: `“${text}” names nothing.` };
}

/** Whether a text stands for more than one name, or for too many. */
export function isRange(text: string): boolean {
  return pieces(text).some((piece) => typeof piece !== 'string');
}
