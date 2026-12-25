/**
 * Names in sentences.
 *
 * A name is whatever somebody typed: Arabic, Hebrew, or with a character that
 * turns the direction of everything behind it. In a page each stands in a
 * `<bdi>`; where only text goes (a tooltip, a message, a label for a screen
 * reader) it is wrapped in the characters that do the same.
 */

const RIGHT_TO_LEFT = /[\u0590-\u08ff\u200f\u202a-\u202e\u2066-\u2069\ufb1d-\ufdff\ufe70-\ufefc\u{10800}-\u{10fff}\u{1e800}-\u{1efff}]/u;

/** The name as it may stand in the middle of a sentence. */
export function apart(name: string): string {
  return RIGHT_TO_LEFT.test(name) ? `\u2068${name}\u2069` : name;
}

/** `Closet 2A, Closet 2B and 3 more`; at most `most` of them by name. */
export function listed(names: readonly string[], most = 3): string {
  const shown = names.slice(0, names.length === most + 1 ? most + 1 : most).map(apart);
  const more = names.length - shown.length;
  if (more > 0) return `${shown.join(', ')} and ${more} more`;
  if (shown.length < 2) return shown.join('');
  return `${shown.slice(0, -1).join(', ')} and ${shown.at(-1)}`;
}

/**
 * A long name with its middle left out: its beginning and its end are what
 * tell two switches apart.
 */
export function middle(name: string, most: number): string {
  const letters = [...name];
  if (letters.length <= most) return name;
  const tail = Math.floor((most - 1) / 2);
  return `${letters.slice(0, most - 1 - tail).join('')}…${letters.slice(-tail).join('')}`;
}
