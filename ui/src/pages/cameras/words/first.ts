/** Words of the first steps. */

import { formatCount, plural } from '@/lib/format';

export const FIRST = {
  title: 'First steps',
  intro: 'Where every camera hangs follows from the switches. No camera has to be asked for it.',
  skip: 'Leave it out',
  skipped: 'Left out',
  unskip: 'Do it after all',
  done: 'Done',
  open: 'Open',
  toList: 'To the list',
  end: 'So far',
  step: (at: number, title: string) => `${at}. ${title}`,
};

export const SWITCHES = {
  title: 'Your switches',
  lead: 'They know which camera is on which port. Write beside each in which building it is.',
  none: 'No switch is here yet.',
  noneWhy: 'Add the switches your cameras hang on, or find them on the network. Without one, building and box are written by hand.',
  find: 'Find devices',
  addDevice: 'Add a device',
  said: (all: number, read: number, placed: number) =>
    `${plural(all, 'switch', 'switches')}: ${formatCount(read)} read, ${formatCount(placed)} with a building`,
  name: 'Switch',
  state: 'Its tables',
  cameras: 'Cameras',
  building: 'Building',
  box: 'Cannot be asked',
  readNever: 'Not read yet',
  noLogin: 'Needs a login',
  table: 'Switches and their buildings',
  buildingOf: (name: string) => `Building of ${name}`,
  buildingHint: 'A column can be pasted',
  save: (count: number) => (count === 0 ? 'Save' : `Save ${plural(count, 'building')}`),
  saved: (count: number) => `${plural(count, 'building')} written`,
  saveFailed: 'The building was not written',
  read: 'Read them',
  readOnes: (count: number) => `Read ${plural(count, 'switch', 'switches')}`,
  login: 'Login for those without one',
  loginChoose: 'Choose one of the vault',
  loginNone: 'The vault holds no login yet.',
  loginMake: 'Make one',
  loginTry: (count: number) => `Try it on ${count === 1 ? 'it' : 'two first'}`,
  loginTrying: (name: string) => `Trying ${name} …`,
  loginTook: (took: number, all: number) => `${formatCount(took)} of ${formatCount(all)} took the login and are being read`,
  loginStopped: (name: string, why: string) =>
    `${name} did not take it: ${why}. It was tried on no other switch, so that none of them locks.`,
  loginFailed: 'The login could not be tried',
};

export const CAMERAS = {
  title: 'Your cameras',
  lead: 'Paste the list you have, or type the addresses you know.',
  done: (count: number) => `${plural(count, 'camera')} here`,
  add: 'Paste, import or type',
  find: 'Find cameras',
  seen: (addresses: number, switches: number) =>
    `${plural(addresses, 'address', 'addresses')} of camera makers in the tables of ${plural(switches, 'switch', 'switches')}`,
};

export const CROWDED = {
  title: 'Name the crowded ports',
  lead: 'Behind these ports are several cameras, and nobody has written what is there. One name places all of them.',
  none: 'No port with several cameras is without a name.',
  behind: (count: number) => `${plural(count, 'camera')}`,
  name: 'Name it',
};
