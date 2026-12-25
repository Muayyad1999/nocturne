/**
 * Where in a device's history somebody is, as an address: which version is on
 * screen, what it is compared with, and what is looked for in it. Whatever is
 * on screen can be handed to somebody else, and Back leads where it came from.
 */

import type { ConfigKind, SearchMatch } from '@/api/types/config';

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
