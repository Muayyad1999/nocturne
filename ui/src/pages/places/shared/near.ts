/**
 * "No Buidling B. Building B?": the names a slip of the finger away from what
 * was typed, as the engine finds them (`nocturne-cabling`, `ident/near.rs`).
 *
 * Another number, and another letter that stands alone, are never near:
 * whoever types *SW-B9* did not mean *SW-B2*, nor *Building B* by
 * *Building D*.
 */

import { fold } from './fold';

/** How many near names are offered. */
const OFFERED = 3;

/** The last word, where that is a number or one letter: the `D` of *Building D*. */
function tailOf(text: string, key: string): string {
  const digits = /[0-9]+$/.exec(key)?.[0];
  if (digits) return digits;
  const last = [...text.trimEnd()];
  const letter = last.at(-1) ?? '';
  const before = last.at(-2);
  const isLetter = (ch: string) => /\p{L}/u.test(ch);
  return isLetter(letter) && before !== undefined && !isLetter(before) ? letter.toLowerCase() : '';
}

/**
 * How many slips lie between two texts, or null when more than `limit`: a
 * letter more, less or another, or two exchanged. A digit more, less or
 * another makes another thing; two digits in the wrong order are a slip.
 */
function distance(one: readonly string[], other: readonly string[], limit: number): number | null {
  const cost = (ch: string) => (/[0-9]/.test(ch) ? limit + 1 : 1);
  let before: number[] = [];
  let last = [0];
  for (const ch of other) last.push((last.at(-1) ?? 0) + cost(ch));
  for (let i = 0; i < one.length; i++) {
    const a = one[i] ?? '';
    const row = [(last[0] ?? 0) + cost(a)];
    for (let j = 0; j < other.length; j++) {
      const b = other[j] ?? '';
      const change = a === b ? 0 : Math.max(cost(a), cost(b));
      let best = Math.min((last[j] ?? 0) + change, (last[j + 1] ?? 0) + cost(a), (row[j] ?? 0) + cost(b));
      if (i > 0 && j > 0 && a === other[j - 1] && one[i - 1] === b && a !== b) {
        best = Math.min(best, (before[j - 1] ?? 0) + 1);
      }
      row.push(best);
    }
    if (Math.min(...row) > limit && Math.min(...last) > limit) return null;
    before = last;
    last = row;
  }
  const found = last.at(-1) ?? 0;
  return found <= limit ? found : null;
}

/** The names of `all` nearest to `typed`, the nearest first, each once. */
export function nearest<T>(typed: string, all: readonly T[], nameOf: (one: T) => string): T[] {
  const key = fold(typed).key;
  const letters = [...key].slice(0, 200);
  const limit = letters.length <= 2 ? 0 : letters.length <= 5 ? 1 : letters.length <= 11 ? 2 : 3;
  if (limit === 0) return [];
  const tail = tailOf(typed, key);

  const near: { cost: number; key: string; one: T }[] = [];
  for (const one of all) {
    const name = nameOf(one);
    const other = fold(name).key;
    if (Math.abs(other.length - key.length) > limit) continue;
    const otherTail = tailOf(name, other);
    if (tail !== '' && otherTail !== '' && tail !== otherTail) continue;
    const cost = distance(letters, [...other].slice(0, 204), limit);
    if (cost !== null) near.push({ cost, key: other, one });
  }
  near.sort((a, b) => a.cost - b.cost || (a.key < b.key ? -1 : a.key > b.key ? 1 : 0));
  return near.slice(0, OFFERED).map((entry) => entry.one);
}
