/**
 * Names that are written from right to left, inside a line that is not.
 *
 * Customers and tariffs here have Arabic and Kurdish names as often as English
 * ones, and figures stand right beside them. Left to itself a browser counts
 * the digits after such a name as part of it: a drawer that says
 * `<name> · 2026-11-01 → 2026-11-30` is drawn with the last day first and each
 * date backwards, `30-11-2026 → 01-11-2026`, and an amount changes sides with
 * the name it belongs to. The text is right and only its order on the screen
 * is wrong, so nothing that reads the text can notice.
 *
 * A stretch that runs from right to left is therefore set apart from what is
 * around it, with the characters Unicode has for it. Inside, it reads as its
 * own language does; outside, the line goes on as after any other word.
 * Characters and not a `<bdi>` element, because most of these lines are
 * strings: the title of a drawer, a toast, the label of an option.
 *
 * A name without such letters is left exactly as it is.
 */

const LETTERS =
  '\\p{Script=Arabic}\\p{Script=Hebrew}\\p{Script=Syriac}\\p{Script=Thaana}\\p{Script=Nko}';
/** The digits that are written with those letters, and belong to them. */
const DIGITS = '\\u0660-\\u0669\\u06f0-\\u06f9';
/** From the first of those letters to the last, with what stands between. */
const STRETCH = new RegExp(
  `[${LETTERS}](?:[${LETTERS}\\p{M}\\p{Nd}\\s.,،'’"()/&–-]*[${LETTERS}])?\\p{M}*(?:\\s*[${DIGITS}]+)*`,
  'gu',
);
const ANY = new RegExp(`[${LETTERS}]`, 'u');

/** First strong isolate, and the character that ends it. */
const OPEN = '\u2068';
const CLOSE = '\u2069';

/** A name, whole, for a line in which something follows it. */
export function named(name: string): string {
  return ANY.test(name) ? `${OPEN}${name}${CLOSE}` : name;
}

/** A sentence in which such names stand somewhere: one of the engine's. */
export function isolated(text: string): string {
  return text.includes(OPEN) ? text : text.replace(STRETCH, `${OPEN}$&${CLOSE}`);
}
