/**
 * Kinds of places and of things: their words, their pictures, and what a new
 * place most likely is by its name.
 *
 * The words that name a kind are the engine's (`nocturne-cabling`,
 * `ident/kind.rs`); `kinds.test.ts` reads them there and compares, so the kind
 * shown before Enter is the one the engine would have assumed.
 */

import {
  AppWindow,
  Archive,
  BatteryCharging,
  Building2,
  Cable,
  Cctv,
  CircleQuestionMark,
  Cpu,
  DoorOpen,
  HardDrive,
  Landmark,
  Layers,
  type LucideIcon,
  MapPin,
  Monitor,
  Network,
  Phone,
  Plug,
  Printer,
  RadioTower,
  Router,
  Server,
  ServerCog,
  ShieldCheck,
  Trees,
  VectorSquare,
  Warehouse,
  Wifi,
} from 'lucide-react';
import type { GearKind, PlaceKind } from '@/api/types/places/door';
import { fold } from './fold';

interface KindOfPlace {
  /** As a person calls it. */
  label: string;
  /** With its article, as a sentence has it. */
  a: string;
  many: string;
  icon: LucideIcon;
}

export const PLACE_KINDS: Record<PlaceKind, KindOfPlace> = {
  site: { label: 'site', a: 'a site', many: 'sites', icon: Landmark },
  building: { label: 'building', a: 'a building', many: 'buildings', icon: Building2 },
  floor: { label: 'floor', a: 'a floor', many: 'floors', icon: Layers },
  room: { label: 'room', a: 'a room', many: 'rooms', icon: DoorOpen },
  closet: { label: 'closet', a: 'a closet', many: 'closets', icon: Cable },
  area: { label: 'area', a: 'an area', many: 'areas', icon: VectorSquare },
  mast: { label: 'mast', a: 'a mast', many: 'masts', icon: RadioTower },
  outdoor: { label: 'outdoor place', a: 'an outdoor place', many: 'outdoor places', icon: Trees },
  store: { label: 'store', a: 'a store', many: 'stores', icon: Warehouse },
  rack: { label: 'rack', a: 'a rack', many: 'racks', icon: Server },
};

/** In the order one key goes through them: from the largest to the smallest. */
export const PLACE_KIND_ORDER: readonly PlaceKind[] = [
  'site',
  'building',
  'floor',
  'room',
  'closet',
  'area',
  'mast',
  'outdoor',
  'store',
  'rack',
];

/** Words that name a kind, folded, in the engine's order. */
export const KIND_WORDS: readonly (readonly [word: string, kind: PlaceKind])[] = [
  ['site', 'site'],
  ['campus', 'site'],
  ['branch', 'site'],
  ['standort', 'site'],
  ['headquarter', 'site'],
  ['building', 'building'],
  ['bldg', 'building'],
  ['gebaude', 'building'],
  ['gebaeude', 'building'],
  ['haus', 'building'],
  ['house', 'building'],
  ['block', 'building'],
  ['tower', 'building'],
  ['warehouse', 'building'],
  ['hall', 'building'],
  ['halle', 'building'],
  ['floor', 'floor'],
  ['level', 'floor'],
  ['etage', 'floor'],
  ['stock', 'floor'],
  ['basement', 'floor'],
  ['attic', 'floor'],
  ['roof', 'floor'],
  ['closet', 'closet'],
  ['idf', 'closet'],
  ['mdf', 'closet'],
  ['comms', 'closet'],
  ['telecom', 'closet'],
  ['verteiler', 'closet'],
  ['server', 'closet'],
  ['rack', 'rack'],
  ['cabinet', 'rack'],
  ['schrank', 'rack'],
  ['mast', 'mast'],
  ['pole', 'mast'],
  ['antenna', 'mast'],
  ['store', 'store'],
  ['storage', 'store'],
  ['lager', 'store'],
  ['spares', 'store'],
  ['gate', 'outdoor'],
  ['yard', 'outdoor'],
  ['parking', 'outdoor'],
  ['garden', 'outdoor'],
  ['street', 'outdoor'],
  ['room', 'room'],
  ['office', 'room'],
  ['raum', 'room'],
  ['zimmer', 'room'],
  ['lab', 'room'],
  ['lobby', 'room'],
  ['corridor', 'area'],
  ['area', 'area'],
  ['zone', 'area'],
  ['wing', 'area'],
];

/** What usually stands under a place of that kind; under none, a building. */
const USUALLY_UNDER: Record<PlaceKind, PlaceKind> = {
  site: 'building',
  building: 'floor',
  floor: 'room',
  room: 'room',
  closet: 'rack',
  store: 'rack',
  area: 'room',
  rack: 'room',
  mast: 'area',
  outdoor: 'area',
};

/**
 * The kind a new place most likely is: by a word in its name, else what
 * usually stands under `parent`. A guess, shown before it is written and
 * changed with one key.
 */
export function guessKind(name: string, parent?: PlaceKind): PlaceKind {
  const words = name
    .split(/[^\p{L}\p{M}]+/u)
    .filter((word) => word !== '')
    .map((word) => fold(word).key);
  const byWord = (exact: boolean) => {
    for (const word of words) {
      const found = KIND_WORDS.find(([known]) =>
        exact ? word === known : known.length >= 4 && word.startsWith(known),
      );
      if (found) return found[1];
    }
    return undefined;
  };
  return byWord(true) ?? byWord(false) ?? (parent ? USUALLY_UNDER[parent] : 'building');
}

/** The next kind, or the one before it, round and round. */
export function nextKind(kind: PlaceKind, delta: 1 | -1): PlaceKind {
  const at = PLACE_KIND_ORDER.indexOf(kind);
  const count = PLACE_KIND_ORDER.length;
  return PLACE_KIND_ORDER[(at + delta + count) % count] ?? kind;
}

// -------------------------------------------------------------------- things

/** As the engine calls them (`model/kinds.rs`). */
export const GEAR_LABELS: Record<GearKind, string> = {
  camera: 'camera',
  recorder: 'recorder',
  encoder: 'video encoder',
  intercom: 'door station',
  access_control: 'door controller',
  alarm_panel: 'alarm panel',
  switch: 'switch',
  unmanaged_switch: 'unmanaged switch',
  router: 'router',
  firewall: 'firewall',
  access_point: 'access point',
  radio_bridge: 'radio',
  wireless_controller: 'wireless controller',
  media_converter: 'media converter',
  phone: 'phone',
  phone_exchange: 'telephone exchange',
  voice_gateway: 'voice gateway',
  conference: 'conference system',
  printer: 'printer',
  label_printer: 'label printer',
  scanner: 'scanner',
  ups: 'UPS',
  pdu: 'power strip that can be asked',
  charger: 'charger',
  inverter: 'inverter',
  meter: 'meter',
  server: 'server',
  hypervisor: 'host of virtual machines',
  virtual_machine: 'virtual machine',
  management_processor: 'management processor',
  storage: 'storage',
  computer: 'computer',
  thin_client: 'thin client',
  mobile: 'mobile device',
  tv: 'television',
  signage: 'information screen',
  projector: 'projector',
  speaker: 'speaker',
  media_player: 'media player',
  time_clock: 'time clock',
  pos: 'till',
  building_controller: 'building controller',
  industrial_controller: 'industrial controller',
  medical: 'medical device',
  sensor: 'sensor',
  light: 'light',
  small_thing: 'small thing',
  panel: 'patch panel',
  jack_plate: 'wall plate',
  closure: 'splice closure',
  injector: 'power injector',
  arrestor: 'surge arrestor',
  splitter: 'splitter',
  feed: 'power feed',
  strip: 'power strip',
  battery: 'battery',
  blank: 'blank plate',
  manager: 'cable manager',
  brush: 'brush plate',
  shelf: 'shelf',
  reserved: 'reserved',
  unknown: 'thing',
};

const GEAR_ICONS: Partial<Record<GearKind, LucideIcon>> = {
  camera: Cctv,
  recorder: HardDrive,
  encoder: Cctv,
  intercom: DoorOpen,
  access_control: DoorOpen,
  switch: Network,
  unmanaged_switch: Network,
  router: Router,
  firewall: ShieldCheck,
  access_point: Wifi,
  radio_bridge: RadioTower,
  wireless_controller: Wifi,
  phone: Phone,
  printer: Printer,
  label_printer: Printer,
  ups: BatteryCharging,
  pdu: Plug,
  server: Server,
  hypervisor: ServerCog,
  virtual_machine: AppWindow,
  management_processor: Cpu,
  storage: HardDrive,
  computer: Monitor,
  thin_client: Monitor,
  panel: Cable,
  jack_plate: Cable,
  feed: Plug,
  strip: Plug,
  battery: BatteryCharging,
  blank: Archive,
  shelf: Archive,
  unknown: CircleQuestionMark,
};

export function gearIcon(kind: GearKind): LucideIcon {
  return GEAR_ICONS[kind] ?? MapPin;
}

/** What hands on what others send: a building for one of these is worth the most. */
export const NETWORK_KINDS: ReadonlySet<GearKind> = new Set([
  'switch',
  'unmanaged_switch',
  'router',
  'firewall',
  'access_point',
  'radio_bridge',
  'wireless_controller',
  'media_converter',
]);

/** Switches, read or not: the rows *Set buildings* begins with. */
export const SWITCH_KINDS: ReadonlySet<GearKind> = new Set(['switch', 'unmanaged_switch']);
