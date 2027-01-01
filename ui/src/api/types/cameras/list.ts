/**
 * `cameras.list`: every camera in one list.
 * Source: `crates/nocturne-cameras/src/{list,say}/`.
 */

import type { Offer, Reading, Where } from './place';

export type CameraKind = 'camera' | 'recorder' | 'encoder' | 'intercom';
/** Whether it is meant to work at all. */
export type CameraState = 'in_use' | 'spare' | 'not_mounted' | 'retired';
/** What is known of it at this moment. */
export type CameraWord = 'answers' | 'silent' | 'off' | 'not_asked';
export type CameraShows = 'street' | 'neighbour' | 'workplace' | 'private';

/** `cameras.list` {@link CameraListParams} → {@link CameraList} */
export interface CameraListParams {
  q?: string;
  /** A building; empty for the cameras without one. */
  place?: string;
  /** A switch, a box or a recorder, by its device id. */
  on?: string;
  kind?: CameraKind;
  state?: CameraState;
  word?: CameraWord;
  group?: CoverageGroup;
  maker?: string;
  tag?: string;
  ids?: string[];
  /** Names, numbers, addresses, MAC addresses, serial numbers as they were pasted. */
  any?: string[];
  /** `place`, `number`, `name`, `address`, `switch`, `maker`, `state`; `-` turns it round. */
  sort?: string;
  limit?: number;
  cursor?: string;
}

export interface CameraRow {
  device_id: string;
  /** Sent back with an edit, so that nobody writes over what somebody else wrote. */
  rev: number;
  name: string;
  number?: number;
  also?: string[];
  kind: CameraKind;
  state: CameraState;
  maker?: string;
  model?: string;
  serial?: string;
  mac?: string;
  /** Which of maker, model, serial and mac only stand on a list, and were never read. */
  written?: ('maker' | 'model' | 'serial' | 'mac')[];
  address?: string;
  looks_at?: string;
  channels?: number;
  tags: string[];
  shows?: CameraShows[];
  hands_off?: boolean;
  through?: { recorder: string; channel: number };
  word: CameraWord;
  since?: number;
  at?: number;
  /** `Silent, last answer 17:42`. */
  says: string;
  /** The whole sentence, for a ticket. */
  sentence: string;
  tone: 'ok' | 'bad' | 'off' | 'unknown';
  where: Where;
}

export type CoverageGroup =
  | 'exact'
  | 'alone'
  | 'box'
  | 'no_building'
  | 'behind'
  | 'recorder'
  | 'wireless'
  | 'unclear'
  | 'last'
  | 'written'
  | 'unseen'
  | 'no_mac'
  | 'not_read'
  | 'away';

export interface CoverageCount {
  group: CoverageGroup;
  count: number;
  /** `9 are behind SW-CORE Gi1/0/8, which nobody has named yet`. */
  text: string;
  fix?: Offer[];
}

/** What is not known, counted: every camera is in exactly one of the groups. */
export interface Coverage {
  total: number;
  placed: number;
  exact: number;
  /** The first sentence of `text`, for where the groups stand beside it. */
  head: string;
  text: string;
  groups: CoverageCount[];
}

export interface ValueCount {
  /** Empty for those that have none. */
  value: string;
  count: number;
}

export interface CarrierCount {
  device_id: string;
  name: string;
  building: string;
  what: 'switch' | 'box' | 'recorder';
  count: number;
}

export interface CameraFacets {
  places: ValueCount[];
  on: CarrierCount[];
  kinds: ValueCount[];
  words: ValueCount[];
  states: ValueCount[];
  makers: ValueCount[];
  tags: ValueCount[];
}

export interface CameraList {
  rows: CameraRow[];
  /** How many there are behind the filter, not on this page. */
  total: number;
  next?: string;
  reading: Reading;
  /** With the first page only, and of every camera, whatever is filtered. */
  coverage?: Coverage;
  facets?: CameraFacets;
  fits_nothing?: string[];
}

/**
 * `cameras.changed`, at most twice a second: what of which cameras is not as
 * it was. `more`: cameras are concerned that are not named.
 */
export interface CamerasChanged {
  device_ids: string[];
  what: ('record' | 'state' | 'where' | 'login' | 'recorder' | 'settings')[];
  more: boolean;
}
