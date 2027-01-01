/** Reading a list and making cameras of it, apart from the dialog. */

import { rpc } from '@/api/client';
import type {
  CameraAdded,
  ImportField,
  ImportRead,
  ImportReadParams,
  NewBox,
  NewCamera,
} from '@/api/types/cameras/add';
import type { SwitchRow } from '@/api/types/cameras/place';
import type { Job, JobStarted } from '@/api/types/core';
import { finished } from '../frame/data';
import { cellOf, type SheetValues } from '../sheet/cells';

/** One piece of a file; the engine takes a megabyte at most. */
const PIECE = 768 * 1024;

export type Source = { kind: 'text'; text: string } | { kind: 'file'; file: File };
export type Columns = readonly (ImportField | null)[];

function base64(bytes: Uint8Array): string {
  let text = '';
  // In steps: a call with a million arguments is refused by every engine.
  for (let at = 0; at < bytes.length; at += 8_192) {
    text += String.fromCharCode(...bytes.subarray(at, at + 8_192));
  }
  return btoa(text);
}

/**
 * Reads the list. A file goes over in pieces and as bytes, because what
 * letters they are is for the engine to tell; nothing keeps it.
 */
export async function readList(
  source: Source,
  columns: Columns | null,
  take: readonly number[] = [],
): Promise<ImportRead> {
  const wanted = {
    ...(columns ? { columns: [...columns] } : {}),
    ...(take.length > 0 ? { take: [...take] } : {}),
  };
  if (source.kind === 'text') {
    const params: ImportReadParams = { text: source.text, ...wanted };
    return rpc<ImportRead>('cameras.import.read', params);
  }
  const { file } = source;
  let offset = 0;
  // Each answer names the byte it wants next; twice as many pieces as the
  // file has is a conversation that leads nowhere.
  const most = 2 * Math.ceil(file.size / PIECE) + 2;
  for (let piece = 0; piece < most; piece += 1) {
    const end = Math.min(offset + PIECE, file.size);
    const bytes = new Uint8Array(await file.slice(offset, end).arrayBuffer());
    const params: ImportReadParams = {
      piece: { name: file.name, offset, data: base64(bytes), last: end >= file.size },
      ...wanted,
    };
    const answer = await rpc<ImportRead | { want: number }>('cameras.import.read', params);
    if (!('want' in answer)) return answer;
    offset = answer.want;
  }
  throw new Error(file.name);
}

/** The columns of the grid somebody types into. */
export const TYPED: readonly ImportField[] = [
  'name',
  'number',
  'address',
  'mac',
  'building',
  'hangs_on',
  'port',
  'looks_at',
];

/** Rows that hold something, with the line they stand in. */
export function typedRows(values: SheetValues, keys: readonly string[]): {
  rows: NewCamera[];
  wrong: string[];
} {
  const rows: NewCamera[] = [];
  const wrong: string[] = [];
  keys.forEach((key, index) => {
    const text = (field: ImportField) => cellOf(values, key, field).trim();
    if (TYPED.every((field) => text(field) === '')) return;
    const row: NewCamera = { row: index + 1, name: text('name') };
    for (const field of ['address', 'mac', 'building', 'hangs_on', 'port', 'looks_at'] as const) {
      if (text(field)) row[field] = text(field);
    }
    if (text('number')) {
      const number = Number(text('number').replace(/^#/, ''));
      if (Number.isInteger(number) && number > 0) row.number = number;
      else wrong.push(key);
    }
    rows.push(row);
  });
  return { rows, wrong };
}

export interface ToAdd {
  rows?: readonly NewCamera[];
  boxes?: readonly NewBox[];
  credential_id?: string;
  logins?: string;
  how?: 'typed' | 'import';
}

/**
 * Takes them in and waits until they are. What came of a job that was stopped
 * half way counts as well: some of the cameras are there, with their undo.
 */
export async function takeIn(what: ToAdd, onProgress?: (job: Job) => void): Promise<CameraAdded> {
  const started = await rpc<JobStarted>('cameras.add', what);
  const job = await finished(started, onProgress);
  if (!job.result) throw new Error(job.error ?? job.message);
  return job.result as CameraAdded;
}

/** Writes down a switch nobody can ask, and answers with its id. */
export async function writeDownBox(box: NewBox): Promise<{ id: string; step?: string }> {
  const added = await takeIn({ boxes: [box], how: 'typed' });
  const rows = await rpc<SwitchRow[]>('cameras.switches');
  const id = rows.find((row) => row.name.toLowerCase() === box.name.trim().toLowerCase())?.device_id;
  if (!id) throw new Error(box.name);
  return { id, step: added.step };
}
