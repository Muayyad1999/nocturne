/**
 * Places (`nocturne-places`): what was changed, by whom, and taking it back.
 * See `./door` for the words used here.
 */
import type { AnyRecord, Applied, How, LeftOut, Ref, RefKind, Said, Who } from './door';
import type { Paged } from './tree';

/** `places.history` {@link HistoryParams} → {@link HistoryPage}, newest first. */
export interface HistoryParams extends Paged {
  /** What touched it, and for a place also what happened in it. */
  ref?: Said;
  /** One step alone, with what its rows said before and after. */
  step?: number;
  /** The `id` of a {@link Who}. */
  by?: string;
  since?: number;
  /** Only steps that touched a record of these kinds. */
  kinds?: RefKind[];
}

export interface HistoryRow {
  step: number;
  /** When the work was done. */
  at: number;
  /** When it was written, where that was more than a minute later. */
  written_at?: number;
  by: Who;
  title: string;
  how: How;
  ticket?: string;
  /** At most 200; `count` says how many there are. */
  refs: { ref: Ref; name: string }[];
  count: number;
  /** The step it took back. */
  undoes?: number;
  /** It was taken back by that step. */
  undone_by?: number;
  can_undo: boolean;
  /** In words, where it cannot be taken back. */
  why_not?: string;
}

/** One record of a step. */
export interface HistoryChange {
  ref: Ref;
  name: string;
  /** Missing: it was not there before. */
  before?: AnyRecord;
  /** Missing: it was not there any more. */
  after?: AnyRecord;
  /** The fields that differ. */
  fields: string[];
}

export interface HistoryPage {
  rows: HistoryRow[];
  next?: string;
  /** With `step`: its rows, at most 2,000 of them. */
  changes?: HistoryChange[];
  /** With `step`: how many more rows it changed than are in `changes`. */
  cut?: number;
  left_out?: LeftOut[];
}

/**
 * `places.undo` {@link UndoParams} → {@link Undone}. A step of its own, which
 * can be taken back too. While rows of it cannot be put back it is refused
 * with `conflict`, `details.kept` ({@link KeptRow}) and `details.rest`: send
 * `only: rest` for the others.
 */
export interface UndoParams {
  step: number;
  only?: Ref[];
  dry_run?: boolean;
  hash?: string;
  once?: string;
}

/** A row that stays as it is, and why. */
export interface KeptRow {
  ref: Ref;
  name: string;
  /** "Sara changed it on 3 March", "4 cables hang on it since then". */
  why: string;
  by?: string;
  at?: number;
}

export interface Undone extends Applied {
  title: string;
  /** What is not put back. */
  kept: KeptRow[];
  /** What can be: the refs to send as `only`. */
  rest: Ref[];
  /**
   * Codes and passwords that are gone for good with this, "“PIN” of Closet 2":
   * what it cannot bring back, and what the step had brought and goes again.
   */
  for_good: string[];
}

/** `places.forget` {@link ForgetParams} → {@link Forgotten} */
export interface ForgetParams {
  ref: Said;
  /** `field:<key>` for a field of one's own. */
  what: 'name' | 'notes' | 'sits' | `field:${string}`;
}

export interface Forgotten {
  /** What stands there instead: "removed on 25 Dec 2026". */
  instead: string;
  /** In how many steps of the history it was replaced. */
  steps: number;
  /** Where it still stands, in words: the audit trail is never rewritten. */
  kept_in?: string[];
  /**
   * How many pasted lists that waited to be written had it in them. They are
   * gone, whoever pasted them: each has to be pasted again, without it.
   */
  lists?: number;
}
