/** Words of the list of cameras. */

import type { CameraKind, CameraRow, CameraState, CameraWord, CarrierCount } from '@/api/types/cameras/list';
import { formatCount, plural } from '@/lib/format';

export const KIND: Record<CameraKind, string> = {
  camera: 'Camera',
  recorder: 'Recorder',
  encoder: 'Encoder',
  intercom: 'Intercom',
};

export const STATE: Record<CameraState, string> = {
  in_use: 'In use',
  spare: 'Spare',
  not_mounted: 'Not mounted yet',
  retired: 'Retired',
};

export const WORD: Record<CameraWord, string> = {
  answers: 'Answers',
  silent: 'Silent',
  off: 'Not meant to work',
  not_asked: 'Not asked',
};

export const LIST = {
  title: 'Cameras',
  tab: 'List',
  table: 'Cameras',
  search: 'Search cameras',
  searchHint: 'Number, name, place, address, MAC …',
  add: 'Add cameras',
  switches: 'Your switches',
  loadFailed: 'The cameras could not be read',
  absent: 'This build has no cameras',
  absentWhy: 'The part of the program that keeps the list of cameras is not in this build.',
  tree: 'Places',
  narrowPlace: 'Place',
  all: 'All cameras',
  notKnown: 'Not known',
  recorders: 'recorder',
  none: 'None fits',
  noneWhy: 'No camera fits what is asked for here.',
  clear: 'Show all',
  clearOne: (what: string) => `Take away: ${what}`,
  filters: 'What is shown',
  noNumber: 'no number',
  notRead: 'Not read',
  notWritten: 'Not written',
  noAddress: 'No address',
  onList: 'Only written on a list or a label, not read from the camera',
  copied: (what: string) => `${what} copied`,
  notCopied: 'The clipboard could not be written',
  copy: (what: string, value: string) => `Copy ${what} ${value}`,
};

export const COLUMN = {
  number: 'No.',
  name: 'Name',
  state: 'State',
  building: 'Building',
  port: 'Switch and port',
  address: 'Address',
  model: 'Make and model',
  mac: 'MAC address',
  serial: 'Serial number',
  recorder: 'Recorder',
  kind: 'Kind',
  tags: 'Tags',
};

export const COUNTING = {
  parts: 'How it is made up',
};

export function countLine(shown: number, all: number | undefined): string {
  const one = shown === 1 ? 'camera' : 'cameras';
  return all === undefined || all === shown
    ? `${formatCount(shown)} ${one}`
    : `${formatCount(shown)} of ${plural(all, 'camera')}`;
}

// ------------------------------------------------------------------ groups

export type GroupBy = 'place' | 'recorder' | 'model' | 'network' | 'state' | 'tag' | 'none';

export const GROUP_BY: { value: GroupBy; label: string }[] = [
  { value: 'place', label: 'Place' },
  { value: 'recorder', label: 'Recorder' },
  { value: 'model', label: 'Make and model' },
  { value: 'network', label: 'Network' },
  { value: 'state', label: 'State' },
  { value: 'tag', label: 'Tag' },
  { value: 'none', label: 'Nothing' },
];

export const GROUP = {
  by: 'Group by',
  noBuilding: 'Building not known',
  noPlace: 'Place not known',
  noRecorder: 'No recorder known',
  noModel: 'Make not known',
  noNetwork: 'No address',
  noTag: 'Without a tag',
  recorder: (name: string) => `Through ${name}`,
  network: (prefix: string) => `${prefix}…`,
};

/** `SW-B2 Gi1/0/7`; a bare number says that it is a port. */
export function portName(name: string, port: string | undefined): string {
  if (!port) return name;
  return /^\d+$/.test(port) ? `${name} port ${port}` : `${name} ${port}`;
}

/** The sentence of a heading: a switch nobody can ask says so itself. */
export function carrierLine(rows: readonly CameraRow[]): string {
  const where = rows[0]?.where;
  if (!where) return '';
  if (where.box) {
    const on = where.switch ? `, on ${portName(where.switch.name, where.switch.port)}` : '';
    const ports = rows.filter((row) => row.where.box?.port).length;
    const known =
      ports === rows.length ? '' : ports === 0 ? '; no port known' : `; ${plural(ports, 'port')} known`;
    return `cannot be asked itself${on}${known}`;
  }
  return '';
}

// -------------------------------------------------------------------- tree

export function carrierLabel(carrier: CarrierCount): string {
  return carrier.what === 'recorder' ? `${carrier.name} (${LIST.recorders})` : carrier.name;
}

// --------------------------------------------------------------- selection

export const SELECTION = {
  count: (count: number) => `${formatCount(count)} selected`,
  clear: 'Clear',
  all: 'Select all that are shown',
  hidden: (count: number) => `${formatCount(count)} of them not shown by this filter`,
  name: 'Name…',
  place: 'Place…',
  tag: 'Tag…',
  export: 'Export',
  keep: 'Keep…',
  paste: 'Select by a list…',
  pasteTitle: 'Select by a list',
  pasteHelp: 'Paste names, numbers, addresses, MAC addresses or serial numbers, one a line.',
  pasteField: 'The list',
  pasteRun: 'Select them',
  pasted: (found: number) => `${plural(found, 'camera')} selected`,
  fitsNothing: (count: number) =>
    count === 1 ? 'One line fits no camera here:' : `${formatCount(count)} lines fit no camera here:`,
};

export const KEEP = {
  title: 'Keep this by name',
  ofFilter: 'The name stands beside the places and brings back what is shown now. It is kept on this computer.',
  ofSelection: (count: number) =>
    `The ${plural(count, 'chosen camera')} get this name as a tag, and it stands beside the places.`,
  name: 'Name',
  run: 'Keep it',
  section: 'Kept',
  forget: (name: string) => `Forget ${name}`,
  kept: (name: string) => `Kept as ${name}`,
  noName: 'Give it a name.',
};

export const TAG = {
  title: 'Tags',
  help: (count: number) => `For ${plural(count, 'camera')}. Tags of the inventory: they work in Devices too.`,
  add: 'Add',
  remove: 'Take away',
  run: 'Save',
  step: (count: number) => `Tags of ${plural(count, 'camera')}`,
};

export const NAMES = {
  title: 'Number, name and what it looks at',
  help: 'A column copied from a spreadsheet can be pasted into the first cell it belongs to.',
  run: 'Save',
  step: (count: number) => `Names of ${plural(count, 'camera')}`,
  nothing: 'Nothing was changed.',
};

export const EXPORT = {
  file: 'cameras.csv',
  none: 'There is nothing to export.',
};

// -------------------------------------------------------------- the changes

export const SAVED = {
  saved: 'Saved',
  undo: 'Undo',
  undone: 'Taken back',
  undoTitle: 'Take back the last edit of a camera',
  nothingToUndo: 'Nothing is left to take back.',
  failed: 'It was not saved',
  undoFailed: 'It could not be taken back',
  again: 'Try again',
  conflicts: (count: number) =>
    count === 1 ? 'One field was not changed' : `${formatCount(count)} fields were not changed`,
  conflict: (name: string, field: string, by: string) => `${name}: ${field} was written by ${by} meanwhile.`,
  login: 'The login in the address was not kept',
  loginWhy: 'An address is shown in lists and exports. Put the login into the vault and choose it for the camera.',
  loginOpen: 'Open the vault',
  kept: (count: number) =>
    count === 1 ? 'One camera stays: it was changed since.' : `${formatCount(count)} cameras stay: they were changed since.`,
  loginsKept: (names: readonly string[]) =>
    `Still in the vault, because something else uses it or it was changed: ${names.join(', ')}`,
};

export const JOB = {
  started: (label: string) => `${label}: under way`,
};

export const ROW = {
  open: 'Open',
  edit: 'Edit…',
  copySentence: 'Copy the sentence',
  copyAddress: 'Copy the address',
  openDevice: 'Open in Devices',
};
