/**
 * The column *Place* of a device import. The inventory only hands the texts
 * back: which place each of them is, and which one has to be made, is found
 * out here, shown before the import, and written in one step after it.
 */

import { useMemo } from 'react';
import { useHasMethod } from '@/api/hooks';
import type { ImportResult, ImportRow } from '@/api/types/core';
import type { Op, PlaceKind } from '@/api/types/places/door';
import type { TableColumn } from '@/design/Table';
import { toast } from '@/design/Toast';
import { plural } from '@/lib/format';
import { useDoor } from '../door/useDoor';
import { type Choice, choiceText, NewPlaces } from '../pick/choice';
import { placeForText } from '../pick/match';
import { doorName } from '../shared/fold';
import { above, GAP, type Places } from '../shared/places';
import { listed } from '../shared/text';
import { usePlaces } from '../shared/usePlaces';
import styles from './at.module.css';
import { refOfDevice } from './useWhere';
import { OUTSIDE, shortened } from './words';

/** Every text once: forty rows with one new building are one new building. */
export function choicesOf(texts: Iterable<string>, places: Places): Map<string, Choice | null> {
  const found = new Map<string, Choice | null>();
  for (const text of texts) {
    const key = doorName(text);
    if (!found.has(key)) found.set(key, placeForText(text, places));
  }
  return found;
}

/** What puts the devices into their places, and the texts nobody can tell a place of. */
export function importOps(
  rows: readonly { device_id: string; place: string }[],
  places: Places,
): { ops: Op[]; placed: number; unclear: string[] } {
  const choices = choicesOf(rows.map((row) => row.place), places);
  const made = new NewPlaces();
  const puts: Op[] = [];
  const unclear = new Set<string>();
  for (const row of rows) {
    const choice = choices.get(doorName(row.place));
    if (!choice || choice.is === 'nowhere') unclear.add(row.place);
    else puts.push({ op: 'gear.put', ref: refOfDevice(row.device_id), place: made.said(choice) });
  }
  return { ops: [...made.ops, ...puts], placed: puts.length, unclear: [...unclear] };
}

/** Its way for a narrow column: the building and the closet are what tells two rows apart. */
function briefly(choice: Choice, places: Places): string[] {
  if (choice.is === 'nowhere') return [choiceText(choice, places)];
  const under = places.byRef.get((choice.is === 'place' ? choice.ref : choice.under) ?? '');
  const way: { name: string; kind: PlaceKind }[] = [
    ...(under ? [...above(under), under].map((placed) => placed.row) : []),
    ...(choice.is === 'new' ? choice.levels : []),
  ];
  if (way.length === 0) return [choiceText(choice, places)];
  const from = way.findIndex((one) => !OUTSIDE.has(one.kind));
  return shortened((way.length > 2 && from > 0 ? way.slice(from) : way).map((one) => one.name));
}

export interface ImportPlaces<Row extends ImportRow> {
  /** The column of the preview; none where no row says a place. */
  columns: TableColumn<Row>[];
  /** After the import: writes them, and says what it could not. */
  put: (result: ImportResult) => Promise<void>;
  /** Said under the table: what will be made, or that nothing is done with it. */
  note: string | null;
}

export function useImportPlaces<Row extends ImportRow>(rows: readonly Row[] | undefined): ImportPlaces<Row> {
  const texts = useMemo(() => (rows ?? []).flatMap((row) => (row.place && row.status !== 'invalid' ? [row.place] : [])), [rows]);
  const offered = useHasMethod('places.apply');
  const isAsked = offered === true && texts.length > 0;
  const { places, query } = usePlaces({ enabled: isAsked });
  const door = useDoor();
  const choices = useMemo(
    () => (isAsked && query.data ? choicesOf(texts, places) : null),
    [isAsked, query.data, texts, places],
  );

  const columns = useMemo<TableColumn<Row>[]>(
    () =>
      texts.length === 0
        ? []
        : [
            {
              id: 'place',
              header: 'Place',
              width: 190,
              sortValue: (row) => row.place ?? '',
              cell: (row) => {
                if (!row.place) return '—';
                const choice = choices?.get(doorName(row.place));
                if (!choices || row.status === 'invalid') return <bdi className={styles.muted}>{row.place}</bdi>;
                if (!choice) return <span className={styles.wrong}>{row.place}: which one?</span>;
                const text = choiceText(choice, places);
                return (
                  <span title={choice.is === 'new' ? `${text} is made` : text}>
                    <bdi>{briefly(choice, places).join(GAP)}</bdi>
                    {choice.is === 'new' && <span className={styles.muted}> (new)</span>}
                  </span>
                );
              },
            },
          ],
    [texts.length, choices, places],
  );

  const unclear = choices ? [...new Set(texts.filter((text) => choices.get(doorName(text)) === null))] : [];
  const made = choices ? new Set([...choices.values()].flatMap((one) => (one?.is === 'new' ? [choiceText(one, places)] : []))) : null;
  return {
    columns,
    note:
      texts.length === 0
        ? null
        : offered === false
          ? 'This build has no places: what the column Place says is not used.'
          : query.isError
            ? 'The places could not be read: what the column Place says is not used.'
            : [
                made && made.size > 0 ? `Makes ${plural(made.size, 'place')}: ${listed([...made], 5)}.` : '',
                unclear.length > 0
                  ? `${listed(unclear, 5)}: no place or more than one is called so, and these stay without one.`
                  : '',
              ]
                .filter(Boolean)
                .join(' ') || null,
    async put(result) {
      if (!result.places?.length || offered !== true) return;
      if (!choices) {
        toast.warning(`${plural(result.places.length, 'device')} without the place the list says`, {
          description: 'The places could not be read. Import the same list again, or choose the places in Devices.',
        });
        return;
      }
      const { ops, placed } = importOps(result.places, places);
      if (placed === 0) return;
      const [only] = result.places;
      const title = placed === 1 && only ? `${only.name} to ${only.place}` : `${placed} devices of an import to their places`;
      await door.apply(
        { ops },
        { title, done: placed === 1 && only ? `${only.name} is in ${only.place}` : `${placed} devices are in their places` },
      );
    },
  };
}
