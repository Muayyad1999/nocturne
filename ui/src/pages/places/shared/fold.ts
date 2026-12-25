/**
 * Names made comparable, as the engine does it (`nocturne-cabling`,
 * `ident/fold.rs`): `swb2`, `SW B2` and `sw-b2` are one text, and so are
 * `Gebäude`, `gebaude` and `gebaeude`.
 *
 * It is written a second time here because the picker searches while one
 * types, over places that are on the page already. What is chosen is sent as
 * its reference, so a difference between the two could make a place harder to
 * find and never put a thing into the wrong one. `fold.test.ts` holds the
 * examples of the engine's own test.
 */

export interface Folded {
  /** Lower case, without accents, dashes and spaces. */
  key: string;
  /** The same with `ä` written `ae`, where that makes a difference. */
  spelled?: string;
}

/** How people write a letter they do not have on their keyboard. */
const TWO_LETTERS: Record<string, string> = {
  ä: 'ae', Ä: 'ae',
  ö: 'oe', Ö: 'oe', ø: 'oe', Ø: 'oe',
  ü: 'ue', Ü: 'ue',
  å: 'aa', Å: 'aa',
};

/** Letters that are no base letter with an accent, so decomposing leaves them. */
const IN_LETTERS: Record<string, string> = {
  ß: 'ss', æ: 'ae', œ: 'oe', ø: 'o', đ: 'd', ð: 'd', þ: 'th', ł: 'l', ı: 'i', ħ: 'h', ŧ: 't', ŋ: 'n', ə: 'e',
};

/** Digits of other scripts are the same numbers on a door. */
const ZEROS = [0x0660, 0x06f0, 0x07c0, 0x0966, 0x09e6, 0x0e50, 0x0ed0, 0x1040];

/** What stands between the parts of a name without being one. */
const SEPARATOR = /[\s\p{Cc}\-_\u2010-\u2015\u2212\u30fb·]/u;

/** Characters nobody sees: soft hyphens, zero widths, direction marks. */
const INVISIBLE =
  /[\u00ad\u034f\u061c\u115f\u1160\u17b4\u17b5\u180b-\u180f\u200b-\u200f\u202a-\u202e\u2060-\u206f\u3164\ufe00-\ufe0f\ufeff\uffa0\ufff0-\ufff8\u{e0000}-\u{e0fff}]/u;

/**
 * Accents and points, which go. The marks that make another letter of it stay:
 * the voicing of Japanese kana, nukta and virama, and vowel signs.
 */
const ACCENT =
  /[\u0300-\u034e\u0350-\u036f\u0483-\u0487\u0591-\u05bd\u05bf\u05c1\u05c2\u05c4\u05c5\u05c7\u0610-\u061a\u064b-\u065f\u0670\u06d6-\u06dc\u06df-\u06e4\u06e7\u06e8\u06ea-\u06ed\u0e38\u0e39\u0e48-\u0e4b\u0eb8\u0eb9\u0ec8-\u0ecb\u1ab0-\u1abd\u1dc0-\u1dff\u20d0-\u20dc\u20e1\u20e5-\u20f0\u302a-\u302f\ufe20-\ufe2f]/u;

function plainDigit(ch: string): string {
  const code = ch.codePointAt(0) ?? 0;
  const zero = ZEROS.find((first) => code >= first && code < first + 10);
  return zero === undefined ? ch : String(code - zero);
}

const isDigit = (ch: string) => ch >= '0' && ch <= '9';

function folded(text: string, two: boolean): string {
  let written = text;
  if (two) written = [...text.normalize('NFC')].map((ch) => TWO_LETTERS[ch] ?? ch).join('');
  let out = '';
  // A separator is written only once the next letter shows that it stood
  // between two digits: Room 1-2 is not Room 12, however one types it.
  let gap = false;
  for (const ch of written.normalize('NFKD')) {
    if (INVISIBLE.test(ch)) continue;
    if (SEPARATOR.test(ch)) {
      gap = true;
      continue;
    }
    if (ACCENT.test(ch)) continue;
    for (const lower of ch.toLowerCase()) {
      if (ACCENT.test(lower)) continue;
      // The final form of a Greek sigma is a sigma.
      const plain = plainDigit(lower === 'ς' ? 'σ' : lower);
      if (gap && isDigit(plain) && isDigit(out.at(-1) ?? '')) out += '-';
      gap = false;
      out += IN_LETTERS[plain] ?? plain;
    }
  }
  return out;
}

/** Folds a name for looking it up. */
export function fold(text: string): Folded {
  const key = folded(text, false);
  if (![...text.normalize('NFC')].some((ch) => ch in TWO_LETTERS)) return { key };
  const spelled = folded(text, true);
  return spelled === key ? { key } : { key, spelled };
}

/** Every key a name is found by. */
export function keysOf(name: Folded): string[] {
  return name.spelled === undefined ? [name.key] : [name.key, name.spelled];
}

/** Whether two texts lead to each other. */
export function sameFold(one: string, other: string): boolean {
  const others = keysOf(fold(other));
  return keysOf(fold(one)).some((key) => key !== '' && others.includes(key));
}

/**
 * Whether two names are one name to a person reading them on a door: case,
 * spaces and invisible characters aside. Dashes and accents do count: *Room
 * 1-2* and *Room 12* may be neighbours.
 */
export function sameDoor(one: string, other: string): boolean {
  return doorName(one) === doorName(other);
}

/** The text two siblings are compared by. */
export function doorName(text: string): string {
  return [...text.normalize('NFKC')]
    .filter((ch) => !INVISIBLE.test(ch))
    .join('')
    .replace(/[\s\p{Cc}]+/gu, ' ')
    .trim()
    .toLowerCase();
}

/** Whether anybody sees anything of it: a zero-width space is no name. */
export function isSeen(text: string): boolean {
  return [...text].some((ch) => !/[\s\p{Cc}]/u.test(ch) && !INVISIBLE.test(ch));
}

/** A name as it is kept: one line, single spaces, nothing around it. */
export function cleanName(text: string): string {
  return text.replace(/[\s\p{Cc}]+/gu, ' ').trim();
}

/** The most characters a name may have, as the engine counts them. */
export const MAX_NAME = 200;

/** Why a name cannot be one, or null where it can. */
export function nameProblem(text: string): string | null {
  const clean = cleanName(text);
  if (!isSeen(clean)) return 'It needs a name.';
  const long = [...clean].length;
  return long > MAX_NAME ? `The name has ${long} characters; ${MAX_NAME} is the most.` : null;
}
