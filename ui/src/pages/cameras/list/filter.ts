/**
 * What the list shows, kept in its address: a filter can be sent to a
 * colleague, *Back* goes back to it, and a kept selection is nothing else.
 */

import type {
  CameraFacets,
  CameraKind,
  CameraListParams,
  CameraState,
  CameraWord,
  CoverageGroup,
} from '@/api/types/cameras/list';
import { GROUP_BY, KIND, LIST, STATE, WORD, type GroupBy } from '../words/list';

const TEXTS = ['q', 'place', 'on', 'kind', 'state', 'word', 'group', 'maker', 'tag'] as const;
type TextKey = (typeof TEXTS)[number];

/** The cameras of one list somebody read, pasted or took in (see `chosen.ts`). */
export const SHOWN = 'shown';
export const BY = 'by';

export type Filter = Partial<Record<TextKey, string>> & { shown?: string };

export function filterOf(search: URLSearchParams): Filter {
  const filter: Filter = {};
  for (const key of TEXTS) {
    const value = search.get(key);
    // An empty place is a filter: the cameras without a building.
    if (value !== null && (value !== '' || key === 'place')) filter[key] = value;
  }
  const shown = search.get(SHOWN);
  if (shown) filter.shown = shown;
  return filter;
}

export function isFiltered(filter: Filter): boolean {
  return Object.keys(filter).length > 0;
}

/** The address with one part set, or without it. */
export function withPart(search: URLSearchParams, key: string, value: string | null): URLSearchParams {
  const next = new URLSearchParams(search);
  if (value === null) next.delete(key);
  else next.set(key, value);
  return next;
}

export function paramsOf(filter: Filter, ids: readonly string[] | undefined): CameraListParams {
  return {
    ...(filter.q?.trim() ? { q: filter.q.trim() } : {}),
    ...(filter.place !== undefined ? { place: filter.place } : {}),
    ...(filter.on ? { on: filter.on } : {}),
    ...(filter.kind ? { kind: filter.kind as CameraKind } : {}),
    ...(filter.state ? { state: filter.state as CameraState } : {}),
    ...(filter.word ? { word: filter.word as CameraWord } : {}),
    ...(filter.group ? { group: filter.group as CoverageGroup } : {}),
    ...(filter.maker ? { maker: filter.maker } : {}),
    ...(filter.tag ? { tag: filter.tag } : {}),
    ...(filter.shown ? { ids: [...(ids ?? [])] } : {}),
  };
}

/** The parts of a filter in words, each of which can be taken away. */
export function partsOf(
  filter: Filter,
  facets: CameraFacets | undefined,
  groupText: string | undefined,
  shownName: string | undefined,
): { key: keyof Filter; text: string }[] {
  const parts: { key: keyof Filter; text: string }[] = [];
  if (filter.place !== undefined) parts.push({ key: 'place', text: filter.place || LIST.notKnown });
  if (filter.on) {
    const on = facets?.on.find((carrier) => carrier.device_id === filter.on);
    parts.push({ key: 'on', text: on?.name ?? filter.on });
  }
  if (filter.kind) parts.push({ key: 'kind', text: KIND[filter.kind as CameraKind] ?? filter.kind });
  if (filter.state) parts.push({ key: 'state', text: STATE[filter.state as CameraState] ?? filter.state });
  if (filter.word) parts.push({ key: 'word', text: WORD[filter.word as CameraWord] ?? filter.word });
  if (filter.group) parts.push({ key: 'group', text: groupText ?? filter.group });
  if (filter.maker) parts.push({ key: 'maker', text: filter.maker });
  if (filter.tag) parts.push({ key: 'tag', text: filter.tag });
  if (filter.shown) parts.push({ key: 'shown', text: shownName ?? filter.shown });
  return parts;
}

export function groupByOf(search: URLSearchParams): GroupBy {
  const wanted = search.get(BY);
  return GROUP_BY.find((one) => one.value === wanted)?.value ?? 'place';
}
