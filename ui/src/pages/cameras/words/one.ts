/** Words of the page of one camera. */

import type { HowKnown } from '@/api/types/cameras/one';
import type { CameraShows } from '@/api/types/cameras/list';

export const ONE = {
  gone: 'This camera is not here',
  goneWhy: 'It was taken out of the inventory, or its device is no camera any more.',
  back: 'All cameras',
  loadFailed: 'The camera could not be read',
  before: 'The one before',
  after: 'The one after',
  neighbour: (name: string, where: string) => `${name} · ${where}`,
  copy: 'Copy',
  sentence: 'The sentence',
  edit: 'Edit',
  place: 'Place…',
  device: 'Open in Devices',
  tabs: 'About this camera',
  about: 'About',
  what: 'What it is',
  kept: 'What is written about it',
  notes: 'Notes',
  readings: 'What was read, and when',
  readingsNone: 'Nothing was read from it yet. Nobody has signed in to it.',
  nowhere: 'not written',
  notRead: 'not read',
  fromList: 'written',
  web: 'Its own page',
  webOpen: 'Open it',
  webHelp: 'It opens in this browser, not through Nocturne.',
  webCopyHelp: 'Copy it into a browser.',
  watched: 'Checked by monitoring',
  watchedYes: 'Yes',
  watchedNo: 'No',
  otherNames: 'What others call it',
  nameDevice: 'The camera itself',
  namePort: 'The port of the switch',
  lab: 'A camera of a lab, not of your network',
};

export const FACT = {
  kind: 'Kind',
  number: 'Number',
  state: 'State',
  maker: 'Make',
  model: 'Model',
  serial: 'Serial number',
  firmware: 'Firmware',
  mac: 'MAC address',
  address: 'Address',
  type: 'Device type',
  looksAt: 'Looks at',
  also: 'Also called',
  why: 'Why it is there',
  shows: 'Shows',
  keepDays: 'Film is kept',
  days: (days: number) => (days === 1 ? '1 day' : `${days} days`),
  mount: 'Mounted',
  height: (metres: number) => `${metres} m high`,
  lens: (millimetres: number) => `lens ${millimetres} mm`,
  tags: 'Tags',
  lenses: 'Pictures',
  handsOff: 'Hands off',
  since: 'Here since',
  power: 'Powered by',
};

export const SHOWS: Record<CameraShows, string> = {
  street: 'A street or a public place',
  neighbour: "A neighbour's ground",
  workplace: 'A place where people work',
  private: 'A private room',
};

export const POWER = { port: 'The port of its switch', own_supply: 'A supply of its own' };

export const HOW: Record<HowKnown, string> = {
  typed: 'typed',
  test: 'by a port test',
  photo: 'from a photograph',
  import: 'from a list',
};

export const TOPIC: Record<string, string> = {
  answer: 'Does it answer',
  facts: 'What it says it is',
  port: 'The port it hangs on',
};

export const EDIT = {
  title: (name: string) => `Edit ${name}`,
  help: 'Nothing is sent to the camera. Its building comes from the switch it hangs on.',
  run: 'Save',
  cancel: 'Cancel',
  name: 'Name',
  number: 'Number',
  numberHint: 'What people say: “camera 14”',
  kind: 'Kind',
  state: 'State',
  stateHint: 'A spare or a retired camera is missed by nobody.',
  address: 'Address',
  addressHint: 'Empty for one that is reached through its recorder only, or not yet connected.',
  looksAt: 'Looks at',
  looksAtHint: 'Gate 3, the barrier and the number plates',
  also: 'Also called',
  alsoHint: 'Nicknames and earlier names. All of them find it.',
  label: 'From its label or your list',
  labelHint: 'The MAC address alone is enough to find its port.',
  why: 'Why it is there',
  keepDays: 'Days film is to be kept',
  shows: 'What it shows that somebody may ask about',
  height: 'Height in metres',
  lens: 'Lens in millimetres',
  mountNote: 'How to get to it',
  mountHint: 'Ladder, key, whom to call first',
  tags: 'Tags',
  notes: 'Notes',
  groups: { name: 'Name', label: 'Label', more: 'More about it' },
  badNumber: 'A whole number from 1 to 999,999',
  badDays: 'A whole number of days, 1 to 3,650',
  badFigure: 'A number, such as 3.5',
  noName: 'It needs a name.',
  step: (name: string) => `Edit of ${name}`,
  leave: 'Leave without saving?',
  leaveWhy: 'What you changed here is lost.',
  leaveRun: 'Leave it',
};

export const NEW_TAB = 'opens in a new tab';
