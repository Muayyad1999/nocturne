/** What was typed into the form of one camera, and the edit it makes. */

import type { CameraKind, CameraShows, CameraState } from '@/api/types/cameras/list';
import type { CameraOne } from '@/api/types/cameras/one';
import type { CameraEdit, CameraField } from '@/api/types/cameras/save';
import { MOST_NUMBER, wholeNumber } from '../list/numbers';
import { EDIT } from '../words/one';

export interface Draft {
  name: string;
  number: string;
  kind: CameraKind;
  state: CameraState;
  address: string;
  looks_at: string;
  also: string[];
  maker: string;
  model: string;
  serial: string;
  mac: string;
  why: string;
  keep_days: string;
  shows: CameraShows[];
  height: string;
  lens: string;
  mount: string;
  tags: string[];
  notes: string;
}

export function draftOf({ camera, device, row }: CameraOne): Draft {
  return {
    name: row.name,
    number: camera.number?.toString() ?? '',
    kind: row.kind,
    state: camera.state,
    address: row.address ?? '',
    looks_at: camera.looks_at ?? '',
    also: [...(camera.also ?? [])],
    maker: camera.label?.maker ?? '',
    model: camera.label?.model ?? '',
    serial: camera.label?.serial ?? '',
    mac: camera.label?.mac ?? '',
    why: camera.why ?? '',
    keep_days: camera.keep_days?.toString() ?? '',
    shows: [...(camera.shows ?? [])],
    height: camera.mount?.height_m?.toString() ?? '',
    lens: camera.mount?.lens_mm?.toString() ?? '',
    mount: camera.mount?.note ?? '',
    tags: [...row.tags],
    notes: device.notes,
  };
}

const MOST_DAYS = 3_650;

/** A figure with a point or, as most of the world writes it, a comma. */
function figure(text: string): number | null | undefined {
  const trimmed = text.trim().replace(',', '.');
  if (trimmed === '') return null;
  const value = /^\d+(\.\d+)?$/.test(trimmed) ? Number(trimmed) : Number.NaN;
  return Number.isFinite(value) ? value : undefined;
}

export type Wrong = Partial<Record<keyof Draft, string>>;

const same = (a: unknown, b: unknown) => JSON.stringify(a) === JSON.stringify(b);

/** Only what was changed is sent, so that nobody else's work is written over. */
export function editOf(one: CameraOne, before: Draft, after: Draft): { edit: CameraEdit; wrong: Wrong } {
  const wrong: Wrong = {};
  const set: Partial<Record<CameraField, unknown>> = {};
  const changed = (...fields: (keyof Draft)[]) => fields.some((field) => !same(before[field], after[field]));
  const text = (value: string) => value.trim() || null;

  if (changed('name')) {
    if (after.name.trim()) set.name = after.name.trim();
    else wrong.name = EDIT.noName;
  }
  if (changed('number')) {
    const number = wholeNumber(after.number, MOST_NUMBER);
    if (number === undefined) wrong.number = EDIT.badNumber;
    else set.number = number;
  }
  if (changed('keep_days')) {
    const days = wholeNumber(after.keep_days, MOST_DAYS);
    if (days === undefined) wrong.keep_days = EDIT.badDays;
    else set.keep_days = days;
  }
  if (changed('kind')) set.kind = after.kind;
  if (changed('state')) set.state = after.state;
  // An empty address is a value: a camera behind a recorder has none.
  if (changed('address')) set.address = after.address.trim();
  for (const field of ['looks_at', 'why'] as const) if (changed(field)) set[field] = text(after[field]);
  if (changed('notes')) set.notes = after.notes;
  for (const field of ['also', 'shows', 'tags'] as const) if (changed(field)) set[field] = after[field];

  if (changed('maker', 'model', 'serial', 'mac')) {
    const label = Object.fromEntries(
      (['maker', 'model', 'serial', 'mac'] as const).flatMap((field) =>
        after[field].trim() ? [[field, after[field].trim()]] : [],
      ),
    );
    set.label = Object.keys(label).length > 0 ? label : null;
  }
  if (changed('height', 'lens', 'mount')) {
    const height = figure(after.height);
    const lens = figure(after.lens);
    if (height === undefined) wrong.height = EDIT.badFigure;
    if (lens === undefined) wrong.lens = EDIT.badFigure;
    const mount = {
      ...(height ? { height_m: height } : {}),
      ...(lens ? { lens_mm: lens } : {}),
      ...(after.mount.trim() ? { note: after.mount.trim() } : {}),
    };
    set.mount = Object.keys(mount).length > 0 ? mount : null;
  }
  return { edit: { device_id: one.row.device_id, rev: one.camera.rev, set }, wrong };
}

/** Where the engine's name of a field stands in the form. */
export function fieldOf(field: string): keyof Draft | undefined {
  if (field === 'label') return 'mac';
  if (field === 'mount') return 'mount';
  const own: (keyof Draft)[] = [
    'name', 'number', 'kind', 'state', 'address', 'looks_at', 'also',
    'why', 'keep_days', 'shows', 'tags', 'notes',
  ];
  return own.find((one) => one === field);
}
