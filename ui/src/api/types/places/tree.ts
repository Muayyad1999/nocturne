/**
 * Places (`nocturne-places`): the tree, one place, what is in it, and what
 * each person keeps for themselves. See `./door` for the words used here.
 *
 * A list answers `{rows, next?, total}`: `next` is the `cursor` of the page
 * after it, missing on the last one.
 */
import type {
  AnyRecord,
  Basis,
  Contact,
  GearKind,
  LeftOut,
  Nowhere,
  PlaceKind,
  Ref,
  Said,
  Tone,
} from './door';

export interface Paged {
  /** 200 if missing, at most 2,000. */
  limit?: number;
  cursor?: string;
}

export interface Rows<T> {
  rows: T[];
  next?: string;
  total: number;
  left_out?: LeftOut[];
}

/** One step of the way down to something. */
export interface PathPart {
  id: string;
  ref: Ref;
  kind: PlaceKind;
  name: string;
}

export interface PlaceRow {
  id: string;
  ref: Ref;
  kind: PlaceKind;
  name: string;
  short?: string;
  number?: string;
  /** Other names it has or had, for finding it as one types. */
  also?: string[];
  parent?: Ref;
  /** Missing: by name among its siblings, numbers as numbers. */
  rank?: number;
  lab_id?: string;
  /** Since when it is closed; so is everything below it. */
  closed?: number;
  /** Things that count as devices, here and below. */
  devices: number;
  /** The worst of them. Missing where none is asked. */
  worst?: Tone;
  units?: number;
}

/**
 * `places.list` `{}` → {@link PlaceList}. The whole tree, in the order it is
 * shown: children after their parent, siblings by rank and name.
 */
export interface PlaceList {
  places: PlaceRow[];
  /** Things of the real network that count as devices and have no place. */
  without_place: number;
  /** Things that have none, and it was said so. */
  nowhere: number;
  /** The last step this answer knows. */
  rev: number;
  /** Rows this version cannot read. They are left out and never overwritten. */
  unreadable?: { ref: string; why: string }[];
  left_out?: LeftOut[];
}

/** Something that holds here, and the place above it was written on. */
export interface Held {
  text: string;
  /** Missing where it is this place's own. */
  of?: { ref: Ref; name: string };
}

export interface HeldContact {
  ref: Ref;
  role: 'holder' | 'deputy' | 'call' | 'owner';
  name: string;
  phone?: string;
  /** Not for a printout. */
  private?: boolean;
  of?: { ref: Ref; name: string };
}

export type StateWord = 'answers' | 'silent' | 'not_asked' | 'unknown';

/** How a thing is. `unknown` has a reason in `why`. */
export interface State {
  word: StateWord;
  /** Since when, as far as that is known. */
  since?: number;
  why?: string;
}

/**
 * `places.get` `{ref}` → {@link PlacePage}: a place, or any other record or
 * device by its {@link Ref} or a typed name.
 */
export interface PlacePage {
  ref: Ref;
  kind: 'place' | 'gear' | 'port' | 'cable' | 'contact' | 'decision' | 'remark';
  name: string;
  /** Missing where nobody wrote anything about it: a device of the inventory. */
  record?: AnyRecord;
  /** The way down to it, from the top, without itself. */
  path: PathPart[];
  /** A place's own children, in their order. */
  children?: PlaceRow[];
  /**
   * What holds here, each from the nearest place that says it. Door codes and
   * other secrets are listed by `places.secret.names`.
   */
  access?: {
    key?: Held;
    card?: Held;
    hours?: Held;
    rules?: Held;
    breaker?: Held;
    light?: Held;
  };
  contacts?: HeldContact[];
  /** What is known about the devices here and below. */
  coverage?: {
    devices: number;
    /** Those with an answer to go by. */
    asked: number;
    states: Record<StateWord, number>;
  };
  /** The last time somebody stood here and looked. */
  last_look?: { at: number; by: string };
  /** A thing's state; for a port, that of its thing. */
  state?: State;
  /** For a contact: the doors it stands at. */
  doors?: { ref: Ref; name: string; role: HeldContact['role'] }[];
  /** Who says that it is there: whoever wrote it, or the inventory. */
  basis?: Basis;
  left_out?: LeftOut[];
}

/** Where something is, as in the answer of *Where is it*. */
export interface PlaceOf {
  id: string;
  ref: Ref;
  path: PathPart[];
  /** Building and floor are certain. */
  sure: boolean;
  served_by?: string;
  basis: Basis;
  from:
    | 'written'
    | 'jack'
    | 'box'
    | 'switch'
    | 'recorder'
    | 'radio'
    | 'access_point'
    | 'host'
    | 'site_text';
}

/**
 * `places.of` `{refs? | device_ids? | macs?}` → {@link Rows}<{@link OfRow}>,
 * in the order asked. Cheap: for a column in another list. At most 2,000 at
 * once.
 */
export interface OfRow {
  ref?: Ref;
  device_id?: string;
  mac?: string;
  /** Missing: nobody wrote one and none follows. */
  place?: PlaceOf;
  nowhere?: Nowhere;
  /** Where in its place, in words: "above the door", "unit 12". */
  at?: string;
  /** Missing: nobody wrote a cable that says it. */
  on?: HangsOn;
}

/** What a thing hangs on, by the cables somebody wrote; through panels too. */
export interface HangsOn {
  ref: Ref;
  name: string;
  port?: string;
  /** `either`: a cable joins the two, and nothing says which one is above. */
  way: 'up' | 'either';
  /** How many other things it hangs on besides. */
  more?: number;
  basis: Basis;
}

/** `places.contents` {@link ContentsParams} → {@link Rows}<{@link ThingRow}> */
export interface ContentsParams extends Paged {
  /** A place; or say which of the two trays. */
  ref?: Said;
  tray?: 'without_place' | 'nowhere';
  /** Also what is in the places below it. */
  deep?: boolean;
  kinds?: GearKind[];
  q?: string;
}

export interface ThingRow {
  ref: Ref;
  device_id?: string;
  kind: GearKind;
  name: string;
  place?: PathPart;
  /** In words: "above the door", "unit 12". */
  at?: string;
  model?: string;
  ports?: string;
  state: State;
  /** Set where it is not ours. */
  belongs?: 'provider' | 'building' | 'customer';
  /** Only where it is not in place. */
  standing?: 'spare' | 'retired';
  /** Somebody wrote "do not touch" on it. Why stands on its own page. */
  keep_off: boolean;
  basis: Basis;
}

/**
 * `places.summary` {@link Paged} & `{level: 'building' | 'closet', in?: Said}`
 * → {@link Rows}<{@link SummaryRow}>, trouble first.
 */
export interface SummaryRow {
  ref: Ref;
  id: string;
  name: string;
  path: PathPart[];
  worst: Tone;
  /** At most three lines of trouble, in words. */
  lines: { text: string; ref: Ref }[];
  devices: Record<StateWord, number>;
  /** A count nobody can make yet is missing, never 0. */
  ports?: { up: number; down: number; unknown: number };
  findings?: number;
  not_written?: number;
  unnamed?: number;
  tickets?: number;
}

/** `places.contacts` {@link Paged} & `{q?}` → {@link Rows}<{@link ContactRow}> */
export interface ContactRow {
  ref: Ref;
  name: string;
  phone?: string;
  private?: boolean;
  /** How many places name them. */
  doors: number;
  rev: number;
}

/** `places.mine` `{set?}` → {@link Mine}: what the caller keeps for themselves. */
export interface Mine {
  /** Places with a star, in the caller's order. */
  favourites: Ref[];
  /** The last places something was put in, the latest first. */
  recent: Ref[];
  /** Saved views, by name. */
  views: Record<string, unknown>;
  /** What each screen shows, as the screen wrote it. */
  shows: Record<string, unknown>;
}

export interface MineSet {
  favourites?: Ref[];
  /** Merged by name; `null` takes one away. */
  views?: Record<string, unknown>;
  shows?: Record<string, unknown>;
}

export type { Contact };
