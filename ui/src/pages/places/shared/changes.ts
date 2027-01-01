/** What a form changed: only that is sent, so that two people can edit one record. */

/** Empty is "not known": it is sent as `null` where something stood there. */
export function changed<T extends Record<string, string>>(before: T, after: T): Partial<Record<keyof T, string | null>> {
  const fields: Partial<Record<keyof T, string | null>> = {};
  for (const key of Object.keys(after) as (keyof T)[]) {
    const now = (after[key] ?? '').trim();
    if (now !== (before[key] ?? '').trim()) fields[key] = now === '' ? null : now;
  }
  return fields;
}

/** One name a line; empty lines are nothing. */
export const linesOf = (text: string): string[] =>
  text
    .split('\n')
    .map((line) => line.trim())
    .filter((line) => line !== '');

export const sameList = (one: readonly string[], other: readonly string[]) =>
  one.length === other.length && one.every((text, at) => text === other[at]);
