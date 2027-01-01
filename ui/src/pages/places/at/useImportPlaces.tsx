/**
 * The column *Place* of a device import. The inventory only hands the texts
 * back: which place each of them is, and which one has to be made, is found
 * out here, shown before the import, and written in one step after it.
 */

import { useMemo } from 'react';
import { useHasMethod } from '@/api/hooks';
import type { ImportResult, ImportRow } from '@/api/types/core';
import type { Op, PlaceKind, Ref } from '@/api/types/places/door';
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
import { afterwards, beforehand, joins, useCanJoin, useWritten, writtenOf } from './written';

/** Every text once: forty rows with one new building are one new building. */
export function choicesOf(texts: Iterable<string>, places: Places): Map<string, Choice | null> {
  const found = new Map<string, Choice | null>();
  for (const text of texts) {
    const key = doorName(text);
    if (!found.has(key)) found.set(key, placeForText(text, places));
  }
  return found;
}

/**
 * What puts the devices into their places, the names of those, and the texts
 * nobody can tell a place of. `are`: what some of them are, by device id.
 */
export function importOps(
  rows: readonly { device_id: string; name: string; place: string }[],
  places: Places,
  are: ReadonlyMap<string, { ref: Ref }> = new Map(),
): { ops: Op[]; placed: string[]; unclear: string[] } {
  const choices = choicesOf(rows.map((row) => row.place), places);
  const made = new NewPlaces();
  const puts: Op[] = [];
  const placed: string[] = [];
  const unclear = new Set<string>();
  for (const row of rows) {
    const choice = choices.get(doorName(row.place));
    if (!choice || choice.is === 'nowhere') unclear.add(row.place);
    else {
      puts.push({ op: 'gear.put', ref: are.get(row.device_id)?.ref ?? refOfDevice(row.device_id), place: made.said(choice) });
      placed.push(row.name);
    }
  }
  return { ops: [...made.ops, ...puts], placed, unclear: [...unclear] };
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

const isWritten = (row: ImportRow, updates: boolean) => row.status === 'new' || (row.status === 'update' && updates);

export interface ImportPlaces<Row extends ImportRow> {
  /** The column of the preview; none where no row says a place. */
  columns: TableColumn<Row>[];
  /** After the import: writes them, and says what it could not. */
  put: (result: ImportResult) => Promise<void>;
  /** Said under the table: what will be made, or that nothing is done with it. */
  note: string | null;
}

/** `updates`: devices that are there already are written too. */
export function useImportPlaces<Row extends ImportRow>(rows: readonly Row[] | undefined, updates = true): ImportPlaces<Row> {
  const hasColumn = (rows ?? []).some((row) => row.place && row.status !== 'invalid');
  // Only of those that are written, and that stand in a building at all.
  const texts = useMemo(
    () => (rows ?? []).flatMap((row) => (row.place && !row.lab && isWritten(row, updates) ? [row.place] : [])),
    [rows, updates],
  );
  const simulated = (rows ?? []).filter((row) => row.place && row.lab && isWritten(row, updates)).length;
  const offered = useHasMethod('places.apply');
  const isAsked = offered === true && texts.length > 0;
  const added = useMemo(() => (rows ?? []).flatMap((row) => (row.status === 'new' && row.input.name ? [row.input.name] : [])), [rows]);
  const canJoin = useCanJoin();
  const { places, query } = usePlaces({ enabled: isAsked || (canJoin && added.length > 0) });
  /** Written down by hand already, and the same one. */
  const already = useWritten(added, places);
  const door = useDoor();
  const choices = useMemo(
    () => (isAsked && query.data ? choicesOf(texts, places) : null),
    [isAsked, query.data, texts, places],
  );

  const columns = useMemo<TableColumn<Row>[]>(
    () =>
      !hasColumn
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
                if (row.lab) {
                  return (
                    <span className={styles.muted} title={`Simulated: it stands in no building. The list says ${row.place}.`}>
                      none: simulated
                    </span>
                  );
                }
                if (!choices || !isWritten(row, updates)) return <bdi className={styles.muted}>{row.place}</bdi>;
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
    [hasColumn, choices, places, updates],
  );

  const unclear = choices ? [...new Set(texts.filter((text) => choices.get(doorName(text)) === null))] : [];
  const made = choices ? new Set([...choices.values()].flatMap((one) => (one?.is === 'new' ? [choiceText(one, places)] : []))) : null;
  const ofPlaces = (): string => {
    if (texts.length + simulated === 0) return '';
    if (offered === false) return 'This build has no places: what the column Place says is not used.';
    if (query.isError) return 'The places could not be read: what the column Place says is not used.';
    return [
      made && made.size > 0 ? `Makes ${plural(made.size, 'place')}: ${listed([...made], 5)}.` : '',
      unclear.length > 0 ? `${listed(unclear, 5)}: no place or more than one is called so, and these stay without one.` : '',
      simulated > 0
        ? `${plural(simulated, 'device')} of the list ${simulated === 1 ? 'is' : 'are'} simulated and ${simulated === 1 ? 'gets' : 'get'} no place.`
        : '',
    ]
      .filter(Boolean)
      .join(' ');
  };
  return {
    columns,
    note: [beforehand(already), ofPlaces()].filter(Boolean).join(' ') || null,
    async put(result) {
      if (offered !== true) return;
      const names = new Set(added.map((name) => name.toLowerCase()));
      const are = canJoin && result.created > 0 ? await writtenOf((device) => names.has(device.name.toLowerCase()), places) : new Map();
      const said = result.places ?? [];
      if (said.length > 0 && !choices) {
        toast.warning(`${plural(said.length, 'device')} without the place the list says`, {
          description: 'The places could not be read. Import the same list again, or choose the places in Devices.',
        });
      }
      const { ops, placed } = importOps(choices ? said : [], places, are);
      if (are.size + ops.length === 0) return;
      const [first] = placed;
      const only = placed.length === 1 ? said.find((one) => one.name === first) : undefined;
      const title = only
        ? `${only.name} to ${only.place}`
        : placed.length > 0
          ? `${placed.length} devices of an import to their places`
          : `${plural(are.size, 'device')} of an import: written down already`;
      const done = only
        ? `${only.name} is in ${only.place}`
        : placed.length > 0
          ? `${placed.length} devices are in their places`
          : afterwards(are.size);
      await door.apply({ ops: [...joins(are), ...ops] }, { title, done, ...(placed.length > 0 ? { more: () => afterwards(are.size) } : {}) });
    },
  };
}
