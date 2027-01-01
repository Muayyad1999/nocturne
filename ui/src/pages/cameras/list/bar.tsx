/** What a selection of cameras can do, as far as it is built. */

import { MapPin, Tag, TextCursorInput } from 'lucide-react';
import { useMemo, useState } from 'react';
import type { CameraRow } from '@/api/types/cameras/list';
import type { CameraEdit } from '@/api/types/cameras/save';
import type { RpcError } from '@/api/errors';
import { Button } from '@/design/Button';
import { Dialog } from '@/design/Dialog';
import { Field } from '@/design/Field';
import { TagInput } from '@/design/TagInput';
import { PlaceDialog } from '../add/PlaceDialog';
import { useSaving } from '../frame/data';
import type { BarButton, BarDialogProps } from '../frame/registry';
import { errorKey, Sheet } from '../sheet/Sheet';
import { cellOf, type SheetValues } from '../sheet/sheet';
import { ADD } from '../words/add';
import { COLUMN, NAMES, SELECTION, TAG } from '../words/list';
import { EDIT, FACT } from '../words/one';
import styles from './List.module.css';

/** The cell a refusal is about, where the engine named it. */
export function refusedCell(error: RpcError): { device_id: string; field: string } | null {
  const details = error.details as { device_id?: unknown; field?: unknown } | undefined;
  return typeof details?.device_id === 'string' && typeof details.field === 'string'
    ? { device_id: details.device_id, field: details.field }
    : null;
}

export const namesOf = (rows: readonly CameraRow[]) => new Map(rows.map((row) => [row.device_id, row.name]));

/** What a person typed as a number: null for nothing, undefined for no number. */
export function wholeNumber(text: string, most: number): number | null | undefined {
  const trimmed = text.trim();
  if (trimmed === '') return null;
  const number = /^\d+$/.test(trimmed) ? Number(trimmed) : Number.NaN;
  return number >= 1 && number <= most ? number : undefined;
}

export const MOST_NUMBER = 999_999;

function NamesDialog({ rows, onClose }: BarDialogProps) {
  const before = useMemo<SheetValues>(
    () =>
      Object.fromEntries(
        rows.map((row) => [
          row.device_id,
          { number: row.number?.toString() ?? '', name: row.name, looks_at: row.looks_at ?? '' },
        ]),
      ),
    [rows],
  );
  const [values, setValues] = useState(before);
  const [errors, setErrors] = useState<ReadonlyMap<string, string>>(new Map());
  const [failed, setFailed] = useState<string>();
  const { save, saving } = useSaving();

  const run = async () => {
    const wrong = new Map<string, string>();
    const edits: CameraEdit[] = [];
    for (const row of rows) {
      const set: CameraEdit['set'] = {};
      for (const field of ['number', 'name', 'looks_at'] as const) {
        const text = cellOf(values, row.device_id, field).trim();
        if (text === cellOf(before, row.device_id, field)) continue;
        if (field === 'number') {
          const number = wholeNumber(text, MOST_NUMBER);
          if (number === undefined) wrong.set(errorKey(row.device_id, field), EDIT.badNumber);
          else set.number = number;
        } else if (field === 'name' && text === '') {
          wrong.set(errorKey(row.device_id, field), EDIT.noName);
        } else {
          set[field] = text === '' ? null : text;
        }
      }
      if (Object.keys(set).length > 0) edits.push({ device_id: row.device_id, rev: row.rev, set });
    }
    setErrors(wrong);
    setFailed(undefined);
    if (wrong.size > 0) return;
    const saved = await save(edits, {
      title: NAMES.step(edits.length),
      names: namesOf(rows),
      onRefused: (error) => {
        const cell = refusedCell(error);
        if (cell) setErrors(new Map([[errorKey(cell.device_id, cell.field), error.message]]));
        else setFailed(error.message);
      },
    });
    if (saved) onClose();
  };

  return (
    <Dialog
      open
      size="lg"
      onClose={onClose}
      dismissible={!saving}
      title={NAMES.title}
      description={NAMES.help}
      footer={
        <>
          <Button onClick={onClose}>{ADD.cancel}</Button>
          <Button variant="primary" loading={saving} onClick={() => void run()}>
            {NAMES.run}
          </Button>
        </>
      }
    >
      {failed && (
        <p role="alert" className={styles.failed}>
          {failed}
        </p>
      )}
      <Sheet
        aria-label={NAMES.title}
        lead={[{ header: COLUMN.port }]}
        columns={[
          { id: 'number', header: COLUMN.number, width: 90, inputMode: 'numeric' },
          { id: 'name', header: COLUMN.name },
          { id: 'looks_at', header: FACT.looksAt },
        ]}
        rows={rows.map((row) => ({
          key: row.device_id,
          label: row.name,
          lead: [
            <span key="where" title={row.where.line} className={styles.muted}>
              {row.where.line}
            </span>,
          ],
        }))}
        values={values}
        onChange={setValues}
        errors={errors}
        disabled={saving}
      />
    </Dialog>
  );
}

function TagDialog({ rows, onClose }: BarDialogProps) {
  const [add, setAdd] = useState<string[]>([]);
  const [remove, setRemove] = useState<string[]>([]);
  const [failed, setFailed] = useState<string>();
  const { save, saving } = useSaving();
  const there = [...new Set(rows.flatMap((row) => row.tags))].sort((a, b) => a.localeCompare(b));

  const run = async () => {
    const has = (tags: readonly string[], tag: string) =>
      tags.some((one) => one.toLowerCase() === tag.toLowerCase());
    const edits = rows.flatMap((row): CameraEdit[] => {
      const tags = [
        ...row.tags.filter((tag) => !has(remove, tag)),
        ...add.filter((tag) => !has(row.tags, tag)),
      ];
      const changed = tags.length !== row.tags.length || tags.some((tag, at) => tag !== row.tags[at]);
      return changed ? [{ device_id: row.device_id, rev: row.rev, set: { tags } }] : [];
    });
    const saved = await save(edits, {
      title: TAG.step(edits.length),
      names: namesOf(rows),
      onRefused: (error) => setFailed(error.message),
    });
    if (saved) onClose();
  };

  return (
    <Dialog
      open
      size="sm"
      onClose={onClose}
      dismissible={!saving}
      title={TAG.title}
      description={TAG.help(rows.length)}
      footer={
        <>
          <Button onClick={onClose}>{ADD.cancel}</Button>
          <Button
            variant="primary"
            loading={saving}
            disabled={add.length + remove.length === 0}
            onClick={() => void run()}
          >
            {TAG.run}
          </Button>
        </>
      }
    >
      <div className={styles.fields}>
        <Field label={TAG.add} error={failed}>
          <TagInput value={add} onChange={setAdd} />
        </Field>
        {there.length > 0 && (
          <fieldset className={styles.tagList}>
            <legend>{TAG.remove}</legend>
            {there.map((tag) => (
              <button
                key={tag}
                type="button"
                className={styles.part}
                aria-pressed={remove.includes(tag)}
                onClick={() =>
                  setRemove(remove.includes(tag) ? remove.filter((one) => one !== tag) : [...remove, tag])
                }
              >
                {tag}
              </button>
            ))}
          </fieldset>
        )}
      </div>
    </Dialog>
  );
}

export const buttons: BarButton[] = [
  {
    id: 'name',
    order: 30,
    label: SELECTION.name,
    icon: TextCursorInput,
    requires: 'cameras.save',
    Dialog: NamesDialog,
  },
  {
    id: 'place',
    order: 50,
    label: SELECTION.place,
    icon: MapPin,
    requires: 'cameras.save',
    Dialog: PlaceDialog,
  },
  { id: 'tag', order: 80, label: SELECTION.tag, icon: Tag, requires: 'cameras.save', Dialog: TagDialog },
];
