/**
 * Where a camera is, as `cameras.*` answers say it.
 * Source: `crates/nocturne-cameras/src/place/mod.rs`; the words are explained
 * in `docs/dev/spec-cameras.md`, "Where it is".
 */

export type PlaceWord =
  | 'port'
  | 'shared'
  | 'box_port'
  | 'box'
  | 'one_of'
  | 'behind'
  | 'recorder'
  | 'air'
  | 'wifi'
  | 'conflict'
  | 'behind_switch'
  | 'placed'
  | 'last'
  | 'never'
  | 'not_read'
  | 'no_mac'
  | 'through'
  | 'asking'
  | 'which'
  | 'itself';

export interface PlaceBuilding {
  ref?: string;
  name: string;
  /** False where it is assumed, or follows from something that is. */
  sure: boolean;
  /** Whose word it is. */
  from: 'switch' | 'box' | 'recorder' | 'written' | 'places' | (string & {});
}

export interface PlacePort {
  device_id?: string;
  name: string;
  port?: string;
}

/** A button: what it says, and where it leads or what it calls. */
export interface Offer {
  label: string;
  does: { go: string } | { method: string; params: unknown };
  /** Its short name in a list, where it stands beside the line itself. */
  beside?: string;
}

/** What stands beside the name of a camera, everywhere. */
export interface Where {
  line: string;
  /** The same below a heading that names the building and the switch or box. */
  under?: string;
  word: PlaceWord;
  /** Its own port, with a proof. */
  exact: boolean;
  building?: PlaceBuilding;
  floor?: string;
  /** The switch that can be read, and its port. */
  switch?: PlacePort;
  /** What is between that port and the camera and cannot be asked. */
  box?: PlacePort;
  /** How many others are on the same port. */
  others?: number;
  at?: number;
  doubt?: string;
  /** What a person wrote, where the network says another building. */
  written?: string;
  offers?: Offer[];
}

/** The same with its reasons, for the page of one camera. */
export interface Place extends Where {
  text: string;
  how: string[];
}

export interface NotRead {
  device_id: string;
  name: string;
  why: string;
  since?: number;
}

/** How much was looked at. */
export interface Reading {
  read: number;
  of: number;
  oldest_at?: number;
  not_read?: NotRead[];
  /** The tables are being read anew; `cameras.changed` says when that is done. */
  asking?: boolean;
  /** Nobody in this build can say where anything hangs: why. */
  missing?: string;
}

/** `cameras.switches` (no params) → {@link SwitchRow}[]: those that can be read, then the boxes */
export interface SwitchRow {
  device_id: string;
  name: string;
  /** `box` where nobody can ask it. */
  what: 'switch' | 'box';
  /** Empty where nobody has written it. */
  building: string;
  address?: string;
  cameras: number;
  read_at?: number;
  why?: string;
  login: boolean;
  lab: boolean;
}
