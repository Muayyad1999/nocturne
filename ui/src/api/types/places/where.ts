/**
 * Where something is: `places.where`, and the one box for everything,
 * `places.search`. See `./door` for the words used here; the contract stands
 * in `docs/dev/spec-physical.md`, *Where is it*.
 *
 * What is missing is not known, and the sentence in `text` says so: no field
 * here is ever filled with a guess.
 */

import type { Basis, Candidate, GearKind, Op, Ref, Tone } from './door';
import type { PathPart, State } from './tree';

/** `places.where` {@link WhereParams} → {@link WhereAnswer}. */
export interface WhereParams {
  /** Addresses, names: anything one would type. At most 1,000 with `refs`. */
  queries?: string[];
  refs?: Ref[];
  /** In this lab. Without it the real network, and a lab where only that has it. */
  lab_id?: string;
}

/** How good an answer is, the first that fits. */
export type WhereWord =
  | 'which'
  | 'no_such'
  | 'itself'
  | 'placed'
  | 'not_read'
  | 'no_mac'
  | 'behind_switch'
  | 'air'
  | 'wifi'
  | 'box_port'
  | 'one_of'
  | 'box'
  | 'port'
  | 'shared'
  | 'behind'
  | 'last'
  | 'never'
  | 'not_looked';

/** The port of a switch that has it. */
export interface Near {
  device_id: string;
  device: string;
  /** As the device writes it. */
  port: string;
  ref: Ref;
  /** Of a link group. */
  members?: string[];
  vlan?: number;
  /** How many other addresses are on it. */
  others: number;
  /** When the switch was read, and whether that is young enough to walk there. */
  at: number;
  current: boolean;
}

export interface WherePlace {
  id: string;
  ref: Ref;
  /** From the top, with the place itself at the end. */
  path: PathPart[];
  /** False reads "probably". */
  sure: boolean;
  /** Where the switch or box stands, when that is closer than the building. */
  served_by?: { ref: Ref; name: string };
  basis: Basis;
  from: 'written' | 'box' | 'switch' | 'radio' | 'access_point' | 'site_text';
}

export interface WhereThing {
  /** Missing where nobody wrote anything about it. */
  ref?: Ref;
  device_id?: string;
  kind?: GearKind;
  mac?: string;
  ip?: string;
  maker?: string;
  also?: string[];
  name?: {
    text: string;
    from: 'written' | 'inventory' | 'device' | 'ipam' | 'lease' | 'dns' | 'maker';
    at?: number;
  };
}

/** What would make a poor answer a better one. */
export interface WhereOffer {
  do: 'set_place' | 'read' | 'name_box' | 'same_building' | 'say_kind' | 'make_thing';
  label: string;
  /** For `places.apply`, where nothing has to be asked first. */
  ops?: Op[];
  /** What it is about: a device to read, a port to name what is on it. */
  to?: Ref;
}

/** The answer for one of them, in the order they were asked: `refs` first. */
export interface WhereRow {
  query?: string;
  word: WhereWord;
  /** The whole answer in one line. */
  text: string;
  /** How it comes to that, a sentence a step. */
  how: string[];
  thing?: WhereThing;
  /** Only when there is one. */
  near?: Near;
  one_of?: {
    near?: Near;
    box?: { ref: Ref; name: string; port?: string };
    place?: WherePlace;
  }[];
  /** What it hangs on, by what somebody wrote, and why that may be over. */
  on?: { ref: Ref; name: string; port?: string; basis: Basis; doubt?: string };
  place?: WherePlace;
  state: State;
  seen?: { last_at: number };
  /** Where it was, when it is in no table now. */
  last?: { near: Near; place?: WherePlace; until: number };
  offers?: WhereOffer[];
  /** With `which` those it may be, with `no_such` the nearest names. */
  candidates?: Candidate[];
}

export interface WhereAnswer {
  at: number;
  /** What the answers rest on. */
  reading: {
    read: number;
    of: number;
    oldest_at?: number;
    not_read: { device_id: string; name: string; why: string; since?: number }[];
  };
  rows: WhereRow[];
}

/** `places.search` {@link SearchParams} → {@link SearchAnswer}. */
export interface SearchParams {
  q: string;
  /** `place`, `gear`, `cable`, `contact`, or a kind: `camera`, `closet`. */
  kinds?: string[];
  /** Only at this place or under it. */
  in?: string;
  /** What is close to this first, among equals. */
  near?: string;
  /** 20 if missing, at most 100. */
  limit?: number;
}

export interface SearchHit {
  /** Missing for an address nobody wrote a thing for. */
  ref?: Ref;
  /** What it is: `camera`, `closet`, `cable`, `contact`, `address`. */
  kind: string;
  title: string;
  /** Where it is, in one line. */
  line: string;
  tone: Tone;
  place?: WherePlace;
  /** By which of its names it was found. */
  matched: { by: string; text: string };
  offers?: WhereOffer[];
}

export interface SearchAnswer {
  hits: SearchHit[];
  /** Who did not answer in time. Asked again in a moment, they have. */
  partial: ('map' | 'ipam')[];
}
