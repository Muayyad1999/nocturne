/**
 * Where something is: `places.where`, as docs/dev/spec-physical.md says it.
 *
 * No build answers it yet, so these stay a proposal: whoever writes the method
 * answers them, or changes them together with the screens that ask.
 */

import type { Basis, Ref } from './door';
import type { PathPart } from './tree';

export interface WhereParams {
  /** Addresses, names: anything one would type. At most 1000. */
  queries?: string[];
  refs?: Ref[];
  lab_id?: string;
}

/** The answer for one of them. Only what these screens use. */
export interface WhereRow {
  query?: string;
  /** How sure it is, in one word of the specification. */
  word: string;
  /** The whole answer in one line. */
  text: string;
  place?: { id: string; path: PathPart[]; sure: boolean; basis: Basis };
}

export interface WhereAnswer {
  at: number;
  rows: WhereRow[];
}
