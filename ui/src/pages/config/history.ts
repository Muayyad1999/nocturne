/**
 * A device's history, as an address and in words: which version is on screen
 * and what it is compared with, how a version is dated, whose doing it was,
 * and what a deletion would take. No React and no RPC in here, so what a row
 * *says* can be tested on its own.
 */

import type {
  ConfigKind,
  ConfigVersion,
  GoneVersion,
  SearchMatch,
  VersionChange,
} from '@/api/types/config';
import { formatDateTime, formatDate } from '@/lib/time';
import { formatCount, plural } from '@/lib/format';

// ----------------------------------------------------------------- address

/**
 * What the right-hand side of the history shows.
 *
 * - `changed` a version against the one before it (or against any other)
 * - `text`    a version's whole text
 * - `unsaved` what the device runs and has not saved
 * - `device`  the configuration against another device's
 */
export type HistoryView = 'changed' | 'text' | 'unsaved' | 'device';

const VIEWS: readonly HistoryView[] = ['changed', 'text', 'unsaved', 'device'];

/** Everything about the history that is worth a link. */
export interface HistoryPlace {
  device: string | null;
  kind: ConfigKind;
  /** The version on screen, by id; null is the newest one. */
  version: number | null;
  /** Compare it with this version rather than with the one before it. */
  against: number | null;
  /** Null: a version opens on what it changed, the first one on its text. */
  view: HistoryView | null;
  /** The other device of `view: 'device'`. */
  other: string | null;
  /** Leave out what is only the two devices' own names and addresses. */
  hideOwn: boolean;
  /** What to look for in the whole text, and the line to open it at. */
  find: string;
  regex: boolean;
  matchCase: boolean;
  line: number | null;
}

export const NOWHERE: HistoryPlace = {
  device: null,
  kind: 'running',
  version: null,
  against: null,
  view: null,
  other: null,
  hideOwn: false,
  find: '',
  regex: false,
  matchCase: false,
  line: null,
};

/** The parts of the address that only the history reads. */
export const HISTORY_ONLY = ['version', 'against', 'view', 'with', 'own', 'line'] as const;

function whole(value: string | null): number | null {
  return value !== null && /^[1-9]\d{0,14}$/.test(value) ? Number(value) : null;
}

/** Reads a place back from an address. What is not understood is left out rather than guessed at. */
export function readPlace(params: URLSearchParams): HistoryPlace {
  const view = params.get('view');
  return {
    device: params.get('device') || null,
    kind: params.get('kind') === 'startup' ? 'startup' : 'running',
    version: whole(params.get('version')),
    against: whole(params.get('against')),
    view: VIEWS.includes(view as HistoryView) ? (view as HistoryView) : null,
    other: params.get('with') || null,
    hideOwn: params.get('own') === 'hide',
    find: params.get('q') ?? '',
    regex: params.get('regex') === '1',
    matchCase: params.get('case') === '1',
    line: whole(params.get('line')),
  };
}

/** The query string of a place. Only what differs from the plain history of the device is in it. */
export function placeQuery(place: Partial<HistoryPlace>): string {
  const at = { ...NOWHERE, ...place };
  const params = new URLSearchParams();
  if (at.device) params.set('device', at.device);
  if (at.kind === 'startup') params.set('kind', at.kind);
  if (at.version !== null) params.set('version', String(at.version));
  if (at.against !== null) params.set('against', String(at.against));
  if (at.view !== null) params.set('view', at.view);
  if (at.other) params.set('with', at.other);
  if (at.hideOwn) params.set('own', 'hide');
  if (at.find !== '') params.set('q', at.find);
  if (at.regex) params.set('regex', '1');
  if (at.matchCase) params.set('case', '1');
  if (at.line !== null) params.set('line', String(at.line));
  return params.toString();
}

/** The address of a place in a device's history. */
export function historyPath(place: Partial<HistoryPlace> & { device: string }): string {
  return `/config/history?${placeQuery(place)}`;
}

/** Where a hit of the search across all devices leads: the line itself, with the search still in hand. */
export function hitPath(
  match: Pick<SearchMatch, 'device_id' | 'version_id' | 'line_no'>,
  search: { query: string; regex: boolean; caseSensitive: boolean; kind: ConfigKind },
): string {
  return historyPath({
    device: match.device_id,
    kind: search.kind,
    version: match.version_id,
    view: 'text',
    line: match.line_no,
    find: search.query,
    regex: search.regex,
    matchCase: search.caseSensitive,
  });
}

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
