/**
 * `cameras.add` and `cameras.import.read`.
 * Source: `crates/nocturne-cameras/src/{add,import}/`.
 */

import type { CameraKind } from './list';

/** What a column of a list holds. */
export type ImportField =
  | 'name'
  | 'number'
  | 'address'
  | 'stream'
  | 'mac'
  | 'maker'
  | 'model'
  | 'serial'
  | 'building'
  | 'hangs_on'
  | 'port'
  | 'looks_at'
  | 'tags'
  | 'notes'
  | 'user'
  | 'password';

export interface ImportColumn {
  heading: string;
  /** Absent: the column is left out. */
  field?: ImportField;
  /** False where it was told from what stands in it and not from its heading. */
  sure: boolean;
  /** The words behind the address in a line with blanks between its words. */
  held?: boolean;
}

/** One camera to add, as a row of a list. */
export interface NewCamera {
  row: number;
  name: string;
  kind?: CameraKind;
  number?: number;
  address?: string;
  stream?: string;
  maker?: string;
  model?: string;
  serial?: string;
  mac?: string;
  building?: string;
  hangs_on?: string;
  port?: string;
  looks_at?: string;
  tags?: string[];
  notes?: string;
  credential_id?: string;
  login?: number;
  through?: { recorder: string; channel: number };
}

/** A piece of a file, at most 1 MiB of it, in base64. */
export interface ImportPiece {
  name: string;
  offset: number;
  data: string;
  last?: boolean;
}

/** `cameras.import.read` {@link ImportReadParams} → {@link ImportRead}, or `{want}` while pieces are missing */
export interface ImportReadParams {
  text?: string;
  piece?: ImportPiece;
  columns?: (ImportField | null)[];
  /** Lines whose held words are no login: they become a note. */
  take?: number[];
}

export interface ImportRead {
  columns: ImportColumn[];
  rows: NewCamera[];
  problems: { row: number; field?: ImportField; why: string }[];
  /** Lines with words behind the address that may be a login; the words are not in the answer. */
  held?: number[];
  /** How many passwords stood in it. They are not in the answer. */
  passwords: number;
  /** What `cameras.add` takes as `logins` to put them into the vault. */
  logins?: string;
  notice?: string;
}

export interface NewBox {
  name: string;
  building?: string;
  hangs_on?: string;
  port?: string;
}

/** `cameras.add` {@link CameraAddParams} → `{job_id}`; with `dry_run` {@link CameraAdded} at once */
export interface CameraAddParams {
  rows?: NewCamera[];
  boxes?: NewBox[];
  credential_id?: string;
  logins?: string;
  dry_run?: boolean;
  how?: 'typed' | 'import';
}

export interface CameraAdded {
  added: { row: number; name: string; device_id?: string; where?: string }[];
  /** Rows that are a camera of the inventory; its empty fields were filled. */
  joined: {
    row: number;
    device_id: string;
    name: string;
    where?: string;
    by: string;
    differs?: { field: string; here: string; list: string }[];
  }[];
  refused: {
    row: number;
    name: string;
    field?: string;
    word: 'here' | 'twice' | 'wrong';
    why: string;
    device_id?: string;
    where?: string;
    propose?: string;
  }[];
  remarks: { row: number; field: string; why: string }[];
  /** Names a camera hangs on, and whether a device is called that. */
  boxes: { name: string; rows: number; known: boolean; building?: string }[];
  step?: string;
  logins: number;
}
