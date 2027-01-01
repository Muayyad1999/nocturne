/**
 * `cameras.get`: everything that is known of one camera.
 * Source: `crates/nocturne-cameras/src/{one,model}/`.
 */

import type { CameraKind, CameraRow, CameraShows, CameraState } from './list';
import type { Place, Reading } from './place';

export type HowKnown = 'typed' | 'test' | 'photo' | 'import';

/** What its label or somebody's list says it is; not what it said itself. */
export interface CameraLabel {
  maker?: string;
  model?: string;
  serial?: string;
  mac?: string;
  how: HowKnown;
  by: string;
  at: number;
}

/** What a person wrote about it. A field that is absent was not written. */
export interface CameraRecord {
  device_id: string;
  rev: number;
  number?: number;
  also?: string[];
  state: CameraState;
  state_at?: number;
  looks_at?: string;
  shows?: CameraShows[];
  why?: string;
  keep_days?: number;
  hands_off?: { why: string; by: string; at: number; only?: string[] };
  powered_by?: 'port' | 'own_supply';
  ports?: { http?: number; https?: number; rtsp?: number; onvif?: number };
  streams?: { main?: string; light?: string };
  through?: { recorder: string; channel: number };
  on_box?: { box: string; port?: string; how: HowKnown; by: string; at: number };
  /** Said of this port; on another one it is worth nothing. */
  direct?: { switch: string; port: string; by: string; at: number };
  mount?: { height_m?: number; lens_mm?: number; note?: string };
  label?: CameraLabel;
}

/** One thing that was read or asked, when, and from whom. */
export interface CameraReading {
  topic: 'answer' | 'facts' | 'port' | (string & {});
  word: string;
  at?: number;
  from: string;
  value?: unknown;
  why?: string;
}

export interface CameraLens {
  channel: number;
  name?: string;
  streams: unknown[];
  can: string[];
}

export interface CameraNeighbour {
  device_id: string;
  name: string;
  number?: number;
  where: string;
}

/** `cameras.get` `{device_id}` → {@link CameraOne} */
export interface CameraOne {
  camera: CameraRecord;
  /** What the inventory keeps of it. */
  device: {
    port: number | null;
    notes: string;
    /** What a person wrote as its building; the one that counts is in `where`. */
    site: string;
    watched: boolean;
    credential_id: string | null;
    lab: string | null;
    created_at: number;
  };
  row: CameraRow;
  identity: unknown;
  where: Place;
  reading: Reading;
  names: { device?: string; port?: string };
  readings: CameraReading[];
  lenses: CameraLens[];
  logins: unknown[];
  page?: { url: string };
  profile?: { id: string; name: string };
  /** The ones before and after it in walking order. */
  before?: CameraNeighbour;
  after?: CameraNeighbour;
  may: string[];
}

export type { CameraKind };
