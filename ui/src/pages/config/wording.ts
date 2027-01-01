/**
 * What the history says about a version: when it came, whose doing it was,
 * its number, and what a deletion would take. No React and no RPC in here, so
 * the sentences can be tested on their own.
 */

import type { ConfigKind, ConfigVersion, GoneVersion, VersionChange } from '@/api/types/config';
import { formatCount, plural } from '@/lib/format';
import { formatDate, formatDateTime } from '@/lib/time';

// ------------------------------------------------------------------- dates

/** An instant to the minute: seconds say nothing about when somebody changed a switch. */
export function minute(at: number): string {
  return formatDateTime(at).slice(0, 16);
}

/**
 * When a version came. It is known to within the time between two looks at
 * the device: the version before it was still there at one of them.
 */
export function cameSentence(
  version: ConfigVersion,
  before: Pick<ConfigVersion, 'last_seen'> | undefined,
): string {
  if (!before || before.last_seen >= version.first_seen) return '';
  return `The one before it was still there at ${minute(before.last_seen)}, so it came between then and this.`;
}

// ------------------------------------------------------------- whose doing

/** The change of ours that this version comes from, if one of them made it. */
export function madeBy(version: ConfigVersion): VersionChange | undefined {
  return version.changes?.find((change) => change.role !== 'before');
}

/** The changes that need this version for their way back. */
export function neededBy(version: ConfigVersion): VersionChange[] {
  return version.changes?.filter((change) => change.role === 'before') ?? [];
}

/** How the change engine says why it pins a version: this, and the change's id. */
const FOR_CHANGE = 'needed to roll back change ';

/** The changes that have a version pinned, each with the reason its pin is known by. */
export function heldFor(version: ConfigVersion): { change: VersionChange; reason: string }[] {
  return (version.pin_reasons ?? [])
    .filter((reason) => reason.startsWith(FOR_CHANGE))
    .map((reason) => {
      const id = reason.slice(FOR_CHANGE.length).trim();
      const known = version.changes?.find((change) => change.id === id);
      return { change: { ...(known ?? { id }), role: 'before' }, reason };
    });
}

/** Why people pinned it, in their own words. */
export function ownReasons(version: ConfigVersion): string[] {
  return (version.pin_reasons ?? []).filter((reason) => !reason.startsWith(FOR_CHANGE));
}

/** Everything that keeps a version from being deleted, in one line. */
export function whyKept(version: ConfigVersion): string {
  const held = heldFor(version).map(({ change }) =>
    change.gone ? 'for a change that has been deleted since' : `for the way back of ${changeName(change)}`,
  );
  return [...ownReasons(version), ...held].join('; ') || 'never deleted';
}

/** What a change is called; its id where nobody knows its name. */
export function changeName(change: VersionChange): string {
  return change.title ? `“${change.title}”` : change.id;
}

// ----------------------------------------------------------------- numbers

/** `1 to 4, 7 and 9`: numbers as a person would read them out. Expects them in ascending order. */
export function numberList(numbers: readonly number[]): string {
  const runs: [number, number][] = [];
  for (const number of numbers) {
    const last = runs.at(-1);
    if (last && number === last[1] + 1) last[1] = number;
    else runs.push([number, number]);
  }
  const words = runs.flatMap(([from, to]) =>
    from === to ? [String(from)] : to === from + 1 ? [String(from), String(to)] : [`${from} to ${to}`],
  );
  return words.length <= 1 ? words.join('') : `${words.slice(0, -1).join(', ')} and ${words.at(-1)}`;
}

/** Versions whose text is gone, between two that are still there. Empty when nothing is missing. */
export function noLongerKept(newer: number, older: number): string {
  const missing = newer - older - 1;
  if (missing <= 0) return '';
  if (missing === 1) return `Version ${older + 1} is no longer kept`;
  return `Versions ${older + 1} ${missing === 2 ? 'and' : 'to'} ${newer - 1} are no longer kept`;
}

/** What a version is compared with, in a sentence that says when others came between. */
export function againstSentence(newer: ConfigVersion, olderNumber: number): string {
  const between = newer.number - olderNumber - 1;
  if (between <= 0) return `Against version ${olderNumber}, which it replaced.`;
  return `Against version ${olderNumber}. ${noLongerKept(newer.number, olderNumber)}, so this is what ${
    between === 1 ? 'both' : `all ${formatCount(between + 1)}`
  } of them changed together.`;
}

// ---------------------------------------------------------------- deletion

/** The versions of a deletion, kind by kind: "versions 1 to 4 and 7 of the running configuration". */
export function goneWords(versions: readonly GoneVersion[]): string {
  const kinds: [ConfigKind, string][] = [
    ['running', 'running'],
    ['startup', 'startup'],
  ];
  return kinds
    .flatMap(([kind, word]) => {
      const numbers = versions
        .filter((version) => version.kind === kind)
        .map((version) => version.number)
        .sort((a, b) => a - b);
      if (numbers.length === 0) return [];
      return [
        `${numbers.length === 1 ? 'version' : 'versions'} ${numberList(numbers)} of the ${word} configuration`,
      ];
    })
    .join(', and ');
}

/** From when to when the versions of a deletion came. */
export function goneSpan(versions: readonly GoneVersion[]): string {
  if (versions.length === 0) return '';
  const times = versions.map((version) => version.first_seen);
  const from = formatDate(Math.min(...times));
  const to = formatDate(Math.max(...times));
  return from === to ? `from ${from}` : `from ${from} to ${to}`;
}

/** Local midnight at the start of a day written `2026-12-25`; null when it is not a day. */
export function dayStart(day: string): number | null {
  const match = /^(\d{4})-(\d{2})-(\d{2})$/.exec(day);
  if (!match) return null;
  const [year, month, date] = [Number(match[1]), Number(match[2]), Number(match[3])];
  const start = new Date(year, month - 1, date);
  // `new Date` rolls 31 February over into March rather than refusing it.
  if (start.getFullYear() !== year || start.getMonth() !== month - 1 || start.getDate() !== date) return null;
  return start.getTime();
}

/** How much of a history is loaded: "12 versions", or "100 of 1 204 versions". */
export function loadedWords(loaded: number, total: number): string {
  return loaded >= total ? plural(loaded, 'version') : `${formatCount(loaded)} of ${plural(total, 'version')}`;
}
