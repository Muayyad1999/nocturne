/**
 * Places (`nocturne-places`, records and operations in `nocturne-cabling`):
 * the records, the operations that change them, and the one door they all go
 * through.
 *
 * These types mirror the backend's structs exactly: field names are the
 * backend's, times are milliseconds since the epoch, lengths millimetres,
 * weights grams; `?` marks a field that may be missing, which always reads
 * "not known" and never "empty" or 0. Specification:
 * `docs/dev/spec-physical.md`, in short `docs/dev/features/places.md`.
 *
 * Three things are worth building the screens around.
 *
 * 1. **A name may be typed wherever a record is named.** A {@link Said} is a
 *    {@link Ref}, `tmp:x` for what an earlier operation of the same list
 *    makes, or what a person writes: `SW-B2 7`, `panel a 1-24 rear`, an old
 *    name, an address, a code. Nothing is guessed: two that fit are a problem
 *    with the candidates in it, and near names are offered.
 * 2. **Everything is shown before it is written.** The same
 *    {@link ApplyParams} with `dry_run` answers what would happen, with a
 *    `hash`; sent again with that `hash` it is written only if none of the
 *    rows moved in between, else it is refused with `conflict` and
 *    `details.rows`: what, who, when ({@link MovedRow}). A list with something
 *    stopped in it, sent without `dry_run` and without `skip_stopped`, writes
 *    nothing and is refused with `invalid`; `details` is the {@link Applied}
 *    of its preview, so the reasons stand beside their operations.
 * 3. **`id` is what stands in an address of the application, `ref` is what a
 *    method takes**: `/places/p/<id>` and `place:<id>`.
 */

// ----------------------------------------------------------------- vocabulary

/** `place:<id>`, `gear:dev:<device id>`, `port:<gear id>|f|<key>` … */
export type Ref = string;

/** What names a record in an operation: a {@link Ref}, `tmp:x`, or typed. */
export type Said = string;

export type RefKind =
  | 'place'
  | 'gear'
  | 'port'
  | 'cable'
  | 'contact'
  | 'photo'
  | 'model'
  | 'ticket'
  | 'decision'
  | 'remark';

export type How = 'typed' | 'import' | 'taken' | 'test' | 'photo' | 'ticket' | 'pattern';

/** Who did something, as it is kept: it outlives the account. */
export interface Who {
  kind: 'here' | 'nocturne' | 'person' | 'key' | 'visit' | 'nobody';
  id: string;
  name: string;
}

/** The four marks of knowledge: an eye, a pen, a chain, a tilde. */
export type Basis =
  | { mark: 'seen'; at: number; by: string; current: boolean }
  | { mark: 'written'; at: number; by: string; how: How; checked?: { at: number; by: string } }
  | { mark: 'follows'; because: string }
  | { mark: 'assumed'; because: string };

/** How good or bad: `quiet` is not asked, `unknown` is asked and not known. */
export type Tone = 'ok' | 'warn' | 'bad' | 'quiet' | 'unknown';

/** What one must be allowed to do. Until people sign in, everybody may. */
export type Right = 'see' | 'field' | 'document' | 'arrange';

/** Something this caller may not see was taken out of an answer. */
export interface LeftOut {
  what: 'contacts' | 'sits' | 'personal_fields' | 'private_photos' | 'places';
  right: Right;
  count?: number;
}

// -------------------------------------------------------------------- records

export interface Src {
  how: How;
  by: Who;
  /** When the work was done, which may be earlier than when it was sent. */
  at: number;
  step: number;
  /** The words as an import had them. */
  quote?: string;
}

/** Without `until` it is called that, too; with it, it was until then. */
export interface Alias {
  name: string;
  until?: number;
}

export interface KeepOff {
  why: string;
  whose?: string;
}

/**
 * Something people type is kept for it in the vault: a door code, the PIN of a
 * printer, the visitors' Wi-Fi. Never the text itself.
 */
export interface Secret {
  /** With `wifi` the name of the wireless network. */
  name: string;
  wifi?: boolean;
  changed_at: number;
  by: Who;
}

/** What every record has. */
export interface Rec {
  ref: Ref;
  /** The number of the step that wrote it last: send it back with an edit. */
  rev: number;
  code?: string;
  /** Missing where the name is the inventory's: it is read there. */
  name?: string;
  aliases?: Alias[];
  notes?: string;
  /** Fields of one's own, by the key they have in the settings. */
  fields?: Record<string, unknown>;
  lab_id?: string;
  /** "Do not touch." */
  keep_off?: KeepOff;
  watch?: boolean;
  /** A contact. */
  owner?: Ref;
  /** Of a place or a thing. See {@link SecretSetParams}. */
  secrets?: Secret[];
  src: Src;
  checked?: { at: number; by: Who; how?: string };
}

export type PlaceKind =
  | 'site'
  | 'building'
  | 'floor'
  | 'room'
  | 'closet'
  | 'area'
  | 'mast'
  | 'outdoor'
  | 'store'
  | 'rack';

export interface Geo {
  lat: number;
  lon: number;
  height_m?: number;
}

/** How one gets in and whom to call. Holds downward: see {@link Held}. */
export interface Access {
  key?: string;
  card?: string;
  hours?: string;
  rules?: string;
  holder?: Ref;
  deputy?: Ref;
  call?: Ref[];
  breaker?: string;
  light?: string;
  reviewed_on?: number;
}

export interface Look {
  colour?: string;
  type?: string;
  length_mm?: number;
  width_mm?: number;
}

export interface Frame {
  form:
    | 'cabinet'
    | 'four_post'
    | 'two_post'
    | 'wall'
    | 'bracket'
    | 'shelf'
    | 'plate'
    | 'din'
    | 'street';
  units: number;
  first?: number;
  from: 'bottom' | 'top';
  inches: number;
  depth_mm?: number;
  rails_mm?: number;
  max_g?: number;
  holes?: 'square' | 'm6' | 'm5' | '10-32' | '12-24';
}

export interface Place extends Rec {
  name: string;
  kind: PlaceKind;
  parent?: Ref;
  short?: string;
  number?: string;
  /** Missing for all siblings: by name, numbers as numbers. */
  rank?: number;
  /** Since when it is closed. */
  closed?: number;
  address?: string;
  room?: string;
  geo?: Geo;
  notices?: { text: string; until?: number }[];
  defaults?: { cord?: Look; fixed?: Look; scheme?: string };
  frame?: Frame;
  pattern?: string;
  accepted?: { at: number; by: Who; open?: string };
  duct?: { inner_mm?: number; fire_seal?: 'closed' | 'open' | 'not_known'; sealed_at?: number };
  access?: Access;
}

export interface Contact extends Rec {
  name: string;
  phone?: string;
  /** For a few: never on a printout. */
  private?: boolean;
}

/** The one list of kinds, and ours: panel, plate, strip, blank … */
export type GearKind =
  | 'camera'
  | 'recorder'
  | 'encoder'
  | 'intercom'
  | 'access_control'
  | 'alarm_panel'
  | 'switch'
  | 'unmanaged_switch'
  | 'router'
  | 'firewall'
  | 'access_point'
  | 'radio_bridge'
  | 'wireless_controller'
  | 'media_converter'
  | 'phone'
  | 'phone_exchange'
  | 'voice_gateway'
  | 'conference'
  | 'printer'
  | 'label_printer'
  | 'scanner'
  | 'ups'
  | 'pdu'
  | 'charger'
  | 'inverter'
  | 'meter'
  | 'server'
  | 'hypervisor'
  | 'virtual_machine'
  | 'management_processor'
  | 'storage'
  | 'computer'
  | 'thin_client'
  | 'mobile'
  | 'tv'
  | 'signage'
  | 'projector'
  | 'speaker'
  | 'media_player'
  | 'time_clock'
  | 'pos'
  | 'building_controller'
  | 'industrial_controller'
  | 'medical'
  | 'sensor'
  | 'light'
  | 'small_thing'
  | 'panel'
  | 'jack_plate'
  | 'closure'
  | 'injector'
  | 'arrestor'
  | 'splitter'
  | 'feed'
  | 'strip'
  | 'battery'
  | 'blank'
  | 'manager'
  | 'brush'
  | 'shelf'
  | 'reserved'
  | 'unknown';

export type Nowhere = 'virtual' | 'cloud' | 'moves';

/** Where exactly it is at its place. */
export type At =
  | {
      /** Half units from the bottom. */
      u: number;
      h: number;
      face?: 'front' | 'rear';
      half?: 'left' | 'right';
      third?: 1 | 2 | 3;
      depth?: 'half';
    }
  | { beside: 'left' | 'right'; u?: number; h?: number }
  | { on: Ref; order: number }
  | { spot: string };

export interface Gear extends Rec {
  /** What a person wrote; `unknown` is "nobody wrote it". */
  kind: GearKind;
  place?: Ref;
  nowhere?: Nowhere;
  at?: At;
  device_id?: string;
  /** The Site of the inventory, as it was written here. It follows the place. */
  site?: string;
  member?: { number: number; serial?: string };
  macs?: string[];
  model?: string;
  /** `8p+2c`: p copper with power, c copper, s SFP, x SFP+, q QSFP, f fibre. */
  ports?: string;
  serial?: string;
  asset?: string;
  /** Missing: in place. */
  state?: 'in_place' | 'spare' | 'retired';
  /** Missing: ours. */
  belongs?: 'us' | 'provider' | 'building' | 'customer';
  use?: string;
  slide?: 'default' | 'extend' | 'isolate';
  budget_w?: number;
  needs_w?: number;
  volts?: number;
  rating?: { a?: number; v?: number; phases?: number; w?: number };
  weight_g?: number;
  mount?: { height_m: number; azimuth: number; tilt: number };
  handoff?: { provider: string; circuit: string; phone: string; bps?: number };
  sees?: Ref[];
  away?: { why: 'lent' | 'repair'; to: string; number?: string; since: number; until?: number };
  through?: Record<string, string>;
  hold?: { for: string; until?: number };
  swapped?: { at: number; was?: string };
  dates?: {
    bought?: number;
    warranty?: number;
    support_ends?: number;
    battery_fitted?: number;
    battery_due?: number;
  };
}

/** Only where somebody wrote something. */
export interface Port {
  ref: Ref;
  rev: number;
  label?: string;
  /** What stands on the front, where that is not the number. */
  printed?: string;
  use?: string;
  /** Who sits here. About a person. */
  sits?: string;
  vlan?: number;
  mark?: 'reserved' | 'broken' | 'occupied' | 'empty';
  for?: string;
  until?: number;
  why?: string;
  sleeper?: boolean;
  one_building?: boolean;
  keep_off?: KeepOff;
  watch?: boolean;
  notes?: string;
  fields?: Record<string, unknown>;
  src: Src;
  checked?: { at: number; by: Who; how?: string };
}

export type CableKind =
  | 'cord'
  | 'fixed'
  | 'trunk'
  | 'breakout'
  | 'dac'
  | 'power'
  | 'console'
  | 'stack'
  | 'radio';

/** A port, a thing whose port is not known, or out of sight. */
export type End = { port: Ref } | { gear: Ref } | { place?: Ref; text: string };

export interface Line {
  n: number;
  a?: End;
  b?: End;
  state?: 'broken' | 'spare';
}

export interface Cable extends Rec {
  number?: string;
  kind: CableKind;
  /** Taken from what two devices say of each other: a gap between them. */
  between?: 'not_known';
  look?: Look;
  metre_marks?: [number, number];
  length_from?: 'typed' | 'marks' | 'estimate';
  loops_mm?: number;
  bundle?: string;
  route?: Ref[];
  until?: { on: number; owner: string };
  sticker?: { text: string; at?: number };
  strands?: { code: string; per_tube: number };
  tests?: { at: number; by: Who; pass: boolean; mm?: number; loss_db?: number; file_id?: string }[];
  lines: Line[];
}

export interface Decision {
  ref: Ref;
  rev: number;
  do: 'keep' | 'ignore' | 'not_that';
  why?: string;
  until?: number;
  src: Src;
}

export interface Remark {
  ref: Ref;
  rev: number;
  of: Ref;
  text: string;
  photos?: Ref[];
  src: Src;
}

/** Any record; which it is stands before the colon of `ref`. */
export type AnyRecord = Place | Gear | Port | Cable | Contact | Decision | Remark;

// ----------------------------------------------------------------- operations

/**
 * Fields as they are written: one that is not named stays as it is, `null`
 * empties it, an object is merged key by key, a list is replaced whole. Where
 * a record names another one, the name may be typed.
 */
type Writes<T, Own extends keyof T> = {
  [K in Exclude<keyof T, Own | 'ref' | 'rev' | 'src' | 'checked' | 'aliases' | 'secrets'>]?: T[K] extends
    | object
    | undefined
    ? { [F in keyof NonNullable<T[K]>]?: NonNullable<T[K]>[F] | null } | null
    : T[K] | null;
} & {
  /** Further names it has. The old ones it had are kept whatever is sent. */
  aliases?: (string | Alias)[];
};

/** Which record, and the `rev` the change was made from. */
type Named = { ref: Said; rev?: number };
/** A new one; `tmp` is a name of your own for later operations of the list. */
type New = { tmp?: string };

export type PlaceFields = Omit<Writes<Place, 'rank' | 'closed' | 'notices'>, 'access'> & {
  /** `true` closes it now, `false` opens it again. */
  closed?: boolean;
  notices?: { text: string; until?: number }[] | null;
  access?: { [K in keyof Access]?: Access[K] | null } | null;
};
export type ContactFields = Writes<Contact, 'lab_id'>;
export type GearFields = Omit<
  Writes<Gear, 'lab_id' | 'state' | 'swapped' | 'member' | 'site'>,
  'macs' | 'sees' | 'at' | 'through'
> & {
  macs?: string[] | null;
  sees?: Said[] | null;
  at?: At | null;
  through?: Record<string, string | null> | null;
};
export type PortFields = Omit<Writes<Port & { aliases?: never }, never>, 'aliases'>;
export type CableFields = Omit<
  Writes<Cable, 'lab_id' | 'lines'>,
  'metre_marks' | 'route' | 'tests'
> & {
  metre_marks?: [number, number] | null;
  route?: Said[] | null;
  tests?: Cable['tests'] | null;
};

/** One side of a connection: `Panel A 1-24`, a list, or out of sight. */
export type Side = Said | Said[] | { place?: Said; text: string };

export type Order = 'straight' | 'reversed' | 'pairs_crossed' | 'upper_then_lower';

export type PlaceOp =
  | ({ op: 'place.save'; before?: Said } & (Named | New) & PlaceFields)
  | ({ op: 'place.move'; to: Said | null; before?: Said } & Named)
  | {
      op: 'place.merge';
      keep: Said;
      drop: Said;
      /** Which of two secrets of one name is right, asked only where both have one. */
      secrets?: Record<string, 'keep' | 'drop'>;
      rev?: number;
    }
  | ({ op: 'place.remove'; contents?: 'refuse' | 'lift' } & Named);

export type ContactOp =
  | ({ op: 'contact.save' } & (Named | New) & ContactFields)
  | ({ op: 'contact.remove' } & Named);

export type GearOp =
  | ({ op: 'gear.save' } & (Named | New) & GearFields)
  | ({ op: 'gear.put' } & Named & ({ place: Said; at?: At } | { nowhere: Nowhere }))
  | ({ op: 'gear.retire'; cables?: 'take_out' | 'leave' } & Named)
  | ({ op: 'gear.remove' } & Named);

export type PortOp = { op: 'port.write'; ports: Said | Said[]; set: PortFields; rev?: number };

export type CableOp =
  | {
      op: 'cable.connect';
      a: Side;
      b: Side;
      order?: Order;
      cable?: CableFields;
      tmp?: string;
      /**
       * A socket has a cable already: say so; it is that cord, re-plugged; or
       * the two that are there were exchanged.
       */
      on_taken?: 'refuse' | 'move' | 'swap';
    }
  | ({ op: 'cable.save' } & Named & CableFields)
  | ({ op: 'cable.move_end'; line?: number; end: 'a' | 'b'; to: Side } & Named)
  | ({ op: 'cable.remove'; whole_run?: boolean } & Named);

export type DecideOp = {
  op: 'decide';
  key: string;
  do: 'keep' | 'ignore' | 'not_that';
  why?: string;
  until?: number;
};

export type RemarkOp = { op: 'remark.add'; of: Said; text: string; photos?: Ref[] };

export type Op = PlaceOp | ContactOp | GearOp | PortOp | CableOp | DecideOp | RemarkOp;

// ------------------------------------------------------------------- the door

/** `stop`: nothing is written. `reason`: passes with a why. `look`: only said. */
export type Level = 'stop' | 'reason' | 'look';

export type ProblemCode =
  | 'not_found'
  | 'several'
  | 'no_such_port'
  | 'not_that'
  | 'needs_another'
  | 'range'
  | 'no_name'
  | 'too_long'
  | 'wrong_value'
  | 'unreadable'
  | 'inventory'
  | 'changed'
  | 'in_itself'
  | 'same_name'
  | 'too_deep'
  | 'has_contents'
  | 'secrets'
  | 'lab_in_real'
  | 'code_taken'
  | 'code_retired'
  | 'number_taken'
  | 'number_retired'
  | 'device_taken'
  | 'hangs_on_it'
  | 'say_cables'
  | 'socket_taken'
  | 'one_socket'
  | 'counts_differ'
  | 'no_socket'
  | 'no_such_line'
  | 'other_voltage'
  | 'same_name_elsewhere'
  | 'others_too'
  | 'port_not_read'
  | 'reserved'
  | 'broken'
  | 'sleeper'
  | 'keep_off'
  | 'too_far'
  | 'other_glass'
  | 'empty_cage'
  | 'looks_secret'
  | 'for_good'
  | 'also_goes'
  | 'gone';

/** Something a typed name could have meant. */
export interface Candidate {
  ref: Ref;
  name: string;
  /** Where it is, or since when it is called otherwise: one short line. */
  line?: string;
}

export interface Problem {
  level: Level;
  code: ProblemCode;
  /** A sentence. */
  text: string;
  /** The typed text it is about, so one answer can serve all rows alike. */
  said?: string;
  /** Names nearly like it. */
  near?: Candidate[];
  /** What it could mean. */
  candidates?: Candidate[];
  /**
   * Ways out. The operation goes in front of the one that was stopped;
   * `place.remove`, `place.merge` and `gear.retire` stand instead of it. What
   * the list itself makes has another reference the next time: see `wayFor`.
   */
  offers?: { label: string; op: Op }[];
}

export type OpStatus = 'new' | 'changed' | 'same' | 'stopped';

export interface AppliedOp {
  /** Which of the operations sent. */
  i: number;
  /** The row of the reading it was made from. */
  n?: number;
  status: OpStatus;
  /** What it made or changed; the first where it was several. */
  ref?: Ref;
  problems?: Problem[];
}

/**
 * Parameters of `places.apply`. `ops`, or `reading`: the rows of
 * `places.read`, of which only what a person changed is sent back.
 *
 * `places.apply` {@link ApplyParams} → {@link Applied}
 */
export interface ApplyParams {
  ops?: Op[];
  reading?: { id: string; change?: { n: number; ops: Op[] }[]; leave?: number[] };
  /** What the history says; made from the operations when it is missing. */
  title?: string;
  /** Check everything and write nothing. */
  dry_run?: boolean;
  /** Of the preview: refused with `conflict` if a row moved since. */
  hash?: string;
  /** Write the others when some are stopped. */
  skip_stopped?: boolean;
  ticket?: string;
  run?: string;
  /** When the work was done, and what the sender's clock says now. */
  at?: number;
  clock?: number;
  /** Any text: sent twice, it is done once, also after a restart. */
  once?: string;
  /** For what passes with a reason only, by the number of the operation. */
  whys?: Record<number, string>;
  /**
   * Fill the inventory's Site where it is empty. Missing: where the settings
   * say so and nothing selects by that text yet; {@link SiteFill} says which.
   */
  fill_site?: boolean;
}

/** The inventory's Site for things that go to a place and have none. */
export interface SiteFill {
  /** What would stand in it: "Building B". */
  text: string;
  /** How many have none now, … */
  devices: number;
  /** … of how many that go there. */
  of: number;
  /** Whether they get it: as was asked for, else as it is ticked beforehand. */
  fill: boolean;
}

export interface Applied {
  /** Missing where nothing was written: a preview, or everything the same. */
  step?: number;
  hash: string;
  counts: Record<OpStatus, number>;
  ops: AppliedOp[];
  sites?: SiteFill[];
  /** What else will notice: "2 alert rules select by Site Building B". */
  touches?: string[];
  /** It had been written before, with the same `once`. */
  again?: boolean;
}

/** One row of `details.rows` of a `conflict`. */
export interface MovedRow {
  ref: Ref;
  name: string;
  /** Who changed it since, and when. */
  by?: string;
  at?: number;
  step?: number;
}

/**
 * Parameters of `places.set`: forty things to one place, whose way down may
 * be typed and made on the way.
 *
 * `places.set` {@link SetParams} → {@link SetResult}
 */
export interface SetParams {
  things: (Said | { mac: string; name?: string; kind?: GearKind })[];
  to: Said | { nowhere: Nowhere };
  /**
   * Make what is missing of the way: `true` with the kinds that are assumed,
   * or the kind of each missing level from the top. Without it a missing
   * level is a problem that names the nearest.
   */
  create?: boolean | PlaceKind[];
  /** As in {@link ApplyParams}. */
  fill_site?: boolean;
  dry_run?: boolean;
  hash?: string;
  once?: string;
}

export interface SetResult extends Applied {
  /** What was or would be made, from the top. */
  made: { ref?: Ref; name: string; kind: PlaceKind }[];
  /** How many devices get their Site filled. With what: `sites`. */
  sites_filled: number;
  /** How many things have a building because of it; missing: not known. */
  behind?: number;
}

/**
 * What people type and Nocturne never uses itself: a door code, a PIN, the
 * visitors' Wi-Fi. Several for a place, a thing or a device, each with a name;
 * the texts lie in the vault. Only `places.secret.show` gives one out.
 *
 * `places.secret.set` {@link SecretSetParams} → {@link Applied}
 */
export interface SecretSetParams {
  /** A place, a thing or a device. */
  ref: Said;
  /** 1 to 40 characters, "Door code" where it is missing. */
  name?: string;
  /** `null` takes it away. What was replaced or taken away is gone for good. */
  text: string | null;
  /** The name is that of a wireless network. */
  wifi?: boolean;
}

/**
 * `places.secret.names` `{ref}` → `Rows<SecretName>`: what is kept for it, and
 * for a place also what is kept for the places above it. Never a text.
 */
export interface SecretName {
  name: string;
  wifi: boolean;
  changed_at: number;
  by: Who;
  /** The place above that it is of; missing where it is this one's own. */
  of?: { ref: Ref; name: string };
}

/**
 * `places.secret.show` `{ref, name?}` → {@link ShownSecret}: the own one of
 * that name, else that of the nearest place above. Each showing is written
 * down, with who, what and when.
 */
export interface ShownSecret {
  text: string;
  /** Hide it then: 30 seconds. */
  hide_at: number;
  /** The place whose it is, where that is one above. */
  of?: { ref: Ref; name: string };
  /** For a Wi-Fi: what a code to scan has to say, escaped. */
  scan?: string;
}

/** The event `places.changed`: which records, never what stands in them. */
export interface PlacesChanged {
  step: number;
  /** At most 200; `more` says that there are others. */
  refs: Ref[];
  device_ids: string[];
  place_ids: string[];
  more: boolean;
}
