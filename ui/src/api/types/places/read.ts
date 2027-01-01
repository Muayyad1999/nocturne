/**
 * Places: text that becomes operations (`crates/nocturne-places/src/read`).
 *
 * A pasted list, one line or a file becomes rows with their questions, and
 * nothing is written. How a page goes about it:
 *
 * 1. {@link ReadParams} with a `text` or a `file` → {@link PlacesReading}. It
 *    has guesses for everything nobody said: what the list is about (`as`),
 *    what each column is, what new things and places are.
 * 2. What a person says is sent with the `id`, and only that: an object is
 *    changed key by key, `null` takes a key back, and a list (`leave`) is
 *    sent whole. Every answer is the list read again.
 * 3. `places.apply {reading: {id}, hash}` writes what is shown: one step,
 *    whatever came in. Rows that wait, are stopped or were left out are not
 *    in it; `places.read.rest` has them as a CSV.
 *
 * A list waits an hour, and `places.readings` finds it again after the window
 * was closed. What looks like a password is in no answer: a cell that is
 * `held` has no `text`.
 */

import type { GearKind, PlaceKind, Problem, Ref, SiteFill } from './door';

/** What a list is about: a table of something, or whole lines. */
export type ReadAbout =
  | 'places'
  | 'things'
  | 'ports'
  | 'cables'
  | 'jacks'
  | 'racks'
  | 'contacts'
  /** `SW-B2 1-24 to Panel A 1-24 blue 1m` */
  | 'connect'
  /** `SW-B1 42, SW-B2 41, Panel A 40`, with `in`: the rack */
  | 'units'
  /** `Rack 1, wall, 12` */
  | 'rack';

/**
 * What a column is taken as: a word of {@link PlacesReading.menu},
 * `field:<key>` for a field of one's own, or `vault:<name>` for a code or
 * password that is kept in the vault under that name (1 to 40 letters).
 */
export type ColumnAs = string;

export type Separator =
  | 'tab'
  | 'semicolon'
  | 'comma'
  | 'pipe'
  | 'spaces'
  | 'arrow'
  | 'colon'
  | 'equals'
  | 'dash'
  /** Nothing: each row is one cell. */
  | 'line';

/**
 * What a person said about a list. Everything that is missing is guessed, and
 * the guess stands in the answer.
 */
export interface ReadChoices {
  as?: ReadAbout | null;
  /** The place all of it is in, by its Ref or a name. */
  in?: Ref | null;
  /** What the things are, where nothing in the list says so. */
  kind?: GearKind | null;
  separator?: Separator | null;
  /** The number of the row with the headings; 0: there is none. */
  header?: number | null;
  /** By the `index` of a column. */
  columns?: Record<number, ColumnAs | null> | null;
  /** What a new place is, by its `key` in {@link WillMake.places}. */
  kinds?: Record<string, PlaceKind | null> | null;
  /** By the `ask` of a {@link ReadQuestion}. */
  answers?: Record<string, string | null> | null;
  /** "Take theirs", sent as a whole: where both differ, the list is right. */
  take?: { all?: boolean; columns?: number[]; rows?: number[] } | null;
  /** Cells that were corrected; a `text` of `null` puts one back. */
  cells?: { n: number; column: number; text: string | null }[] | null;
  /** Rows that are left out, all of them. */
  leave?: number[] | null;
  /** For `connect`: how the ports of two ranges meet. */
  order?: 'straight' | 'reversed' | 'pairs_crossed' | 'upper_then_lower' | null;
}

/** `places.read` {@link ReadParams} → {@link PlacesReading} */
export interface ReadParams extends ReadChoices {
  /** A reading that waits. Alone: as it stands now, compared once more. */
  id?: string;
  text?: string;
  /** In whatever encoding it was saved. */
  file?: { name?: string; base64: string };
  /** For a file whose encoding was guessed wrong. */
  encoding?: string;
  /** Only rows of these; the questionable ones first, for one. */
  show?: RowStatus[];
  offset?: number;
  /** 500 when it is missing. */
  limit?: number;
}

/**
 * What becomes of a row. The first that applies, from the top; `counts` has
 * all of them, a 0 too.
 */
export type RowStatus =
  /** It waits for an answer, or for a row that does. */
  | 'ask'
  /** The record would contradict itself; its `problems` say how. */
  | 'stopped'
  | 'new'
  | 'changed'
  /** It says something else than the record, which stays. */
  | 'differs'
  | 'same'
  /** A person left it out. */
  | 'left'
  /** It is no row of the table: a title, a total, the headings. */
  | 'skipped';

export interface ReadColumn {
  /** From 0. */
  index: number;
  heading?: string;
  as: ColumnAs;
  /** `you`: said for this list; `remembered`: for the last one like it. */
  because: 'you' | 'remembered' | 'heading' | 'cells' | 'nothing';
  /** The first texts in it. None of a column that looks like a secret. */
  sample: string[];
  /** How many rows have something in it. */
  filled: number;
  /** Why it is held back: "a password". It can only be one of `offers`. */
  secret?: string;
  offers?: ColumnAs[];
  /** The field of one's own it could become; `field:<key>` once it is one. */
  field?: {
    key: string;
    name: string;
    kind: 'text' | 'number' | 'date' | 'choice' | 'address' | 'person';
    choices?: string[];
  };
  /** Something worth knowing about it, in a sentence. */
  note?: string;
  /** How many rows say something else than the record. */
  differs: number;
}

export interface ReadAnswer {
  answer: string;
  label: string;
  /** Where it is, what else is known of it. */
  line?: string;
}

/** One question for all rows alike. Open without `answer` and `taken`. */
export interface ReadQuestion {
  ask: string;
  text: string;
  /** The words of the list it is about. */
  said?: string;
  column?: number;
  answers: ReadAnswer[];
  /**
   * What may be answered besides: `text`: `=` and what should have stood
   * there; `place`, `thing`: a {@link Ref}; `kind`: `kind:camera`.
   */
  free?: 'text' | 'place' | 'thing' | 'kind';
  /** What somebody answered. */
  answer?: string;
  /** What is taken as long as nobody says otherwise. */
  taken?: string;
  /** How many rows it is about, and the first of them. */
  count: number;
  rows: number[];
}

export interface ReadCell {
  column: number;
  /** As it was written. Missing where it is `held`. */
  text?: string;
  /** What it was understood as, where that is not the text itself. */
  means?: string;
  ref?: Ref;
  /** Taken as something else than its column: "in Building C". */
  as?: ColumnAs;
  /** `above`: "ditto", or a merged cell; `you`: corrected. */
  from?: 'above' | 'you';
  /** What the record says, where that differs. */
  there?: string;
  /** It differs, and the list is taken. */
  taken?: boolean;
  /** It reads like a secret; its text stays on the server. */
  held?: boolean;
  /** The question it waits for, or was answered by. */
  ask?: string;
  /** What is wrong with it, in a sentence. */
  problem?: string;
}

export interface ReadRow {
  /** Its number as a spreadsheet counts. */
  n: number;
  status: RowStatus;
  /** What becomes of it, in one line. */
  say: string;
  cells: ReadCell[];
  /** The questions it waits for, or was read with the answers of. */
  asks?: string[];
  problems?: Problem[];
  /** For a line that connects ranges: which port meets which. */
  pairs?: { a: string; b: string; taken?: string }[];
}

/** A place that will be made, or is when its rows are answered. */
export interface NewPlace {
  /** For `kinds`: to say that it is something else. */
  key: string;
  name: string;
  kind: PlaceKind;
  /** Nothing says so but its name or what it is in. */
  guessed: boolean;
  /** What it will be in: `HQ / Building B`. */
  path?: string;
  /** The `key` of the new place it will be in. */
  parent?: string;
  depth: number;
  /** How many rows are in it or below it, and the first. */
  rows: number;
  first: number;
}

/** What is written when it is written as it stands. */
export interface WillMake {
  places: NewPlace[];
  things: { kind: GearKind; label: string; count: number; names: string[] }[];
  cables: number;
  contacts: number;
  /** Ports that get something written on them. */
  ports: number;
  /** What goes to the vault or to Credentials, and not into a record. */
  secrets?: { as: ColumnAs; count: number }[];
}

export interface PlacesReading {
  /** For the next `places.read`, and for `places.apply {reading: {id}}`. */
  id: string;
  /** Until when it waits. Each `places.read` begins the hour anew. */
  until: number;
  /** What the file was called. */
  name?: string;
  file?: {
    encoding: string;
    /** The bytes do not say in which script they are written. */
    doubtful: boolean;
    others?: { encoding: string; label: string }[];
  };
  as: ReadAbout;
  separator: Separator;
  /** How many lines have something in them. */
  lines: number;
  /** The number of the row with the headings. */
  header?: number;
  /** What stands above the table. */
  titles?: string[];
  in?: { ref: Ref; name: string };
  /** None where whole lines are read. */
  columns: ReadColumn[];
  questions: ReadQuestion[];
  counts: Record<RowStatus, number>;
  /** Rows in which something differs and stays, whatever else they do. */
  differing: number;
  will_make: WillMake;
  /** In the order of the list; `total` is how many there are of them. */
  rows: ReadRow[];
  total: number;
  /** What a column can be taken as, under its headings. */
  menu: { group: string; columns: { as: ColumnAs; label: string }[] }[];
  /** Everything that was said, but for corrected cells that are held. */
  choices: ReadChoices;
  /** For `places.apply`. Missing where nothing would be written. */
  hash?: string;
  sites?: SiteFill[];
  /** What else will notice. */
  touches?: string[];
  /** The vault has to be unlocked before this can be written. */
  vault_locked?: boolean;
  /** The step that wrote it, or the part of it that could be. */
  step?: number;
  /** The step that took that one back. */
  undone_by?: number;
}

/**
 * `places.readings` → `{rows:` {@link WaitingReading}`[]}`: one's own lists
 * that are not written, or of which something is still open; the latest first.
 */
export interface ReadingsParams {
  /** Forget this one. */
  drop?: string;
}

export interface WaitingReading {
  id: string;
  at: number;
  until: number;
  as: ReadAbout;
  /** The name of the file, or the first words, to know it again. */
  begins: string;
  lines: number;
  counts: Record<RowStatus, number>;
  step?: number;
  undone_by?: number;
}

/**
 * `places.read.rest` {@link RestParams} → {@link ReadRest}: the rows that are
 * not written, as they came, with what is open in the last column. What was
 * held back is not in it.
 */
export interface RestParams {
  id: string;
  /** Rows besides that were left out when it was written. */
  leave?: number[];
}

export interface ReadRest {
  name: string;
  csv: string;
  rows: number;
}
