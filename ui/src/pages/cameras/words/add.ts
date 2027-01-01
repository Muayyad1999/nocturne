/** Words of adding cameras: typed, pasted, from a file. */

import type { ImportField } from '@/api/types/cameras/add';
import { formatCount, plural } from '@/lib/format';

export const FIELD: Record<ImportField, string> = {
  name: 'Name',
  number: 'Number',
  address: 'Address',
  stream: 'Stream address',
  mac: 'MAC address',
  maker: 'Make',
  model: 'Model',
  serial: 'Serial number',
  building: 'Building',
  hangs_on: 'Switch or box',
  port: 'Port',
  looks_at: 'Looks at',
  tags: 'Tags',
  notes: 'Notes',
  user: 'User',
  password: 'Password',
};

export const ADD = {
  title: 'Add cameras',
  help: 'Nothing is written before you press the button, and no camera is asked.',
  tabs: 'How to add them',
  paste: 'Paste or a file',
  type: 'Type them',
  pasteLabel: 'The list',
  pasteHint: 'Paste here, or drop a file',
  chooseFile: 'Choose a file',
  placeholder: '192.0.2.14\n\nor a whole table:\nName\tAddress\tBuilding\tSwitch\tPort',
  typeHelp: 'An address or a name is enough. Rows can be pasted from a spreadsheet.',
  moreRows: 'More rows',
  rowLabel: (row: number) => `Row ${row}`,
  reading: 'Reading the list …',
  readFailed: 'The list could not be read',
  columns: 'What the columns are',
  columnsHelp: 'Change what was told wrong. A column that says nothing is left out.',
  leaveOut: 'Leave out',
  column: (index: number, heading: string) => heading || `Column ${index + 1}`,
  behind: 'Behind the address',
  behindHelp: 'Held back: it may be a login.',
  takeNote: 'Take as note',
  takeNoteOf: (name: string) => `Take as note: ${name}`,
  takeNoteHelp: 'They are no login: keep the words as a note of this camera',
  note: (text: string) => `Note: ${text}`,
  unsure: 'told from its content',
  preview: 'What would happen',
  becomes: 'Row',
  number: 'No.',
  hangsOn: 'Hangs on',
  remarks: 'Remarks',
  checkFailed: 'The rows could not be checked',
  login: 'Login',
  loginHelp: 'Nobody signs in now. It is only kept with the cameras.',
  noLogin: 'None yet',
  passwords: (count: number) =>
    count === 1 ? 'Put the password of the list into the vault' : `Put the ${formatCount(count)} passwords of the list into the vault`,
  passwordsHelp: 'Without the tick they are dropped. They are shown nowhere either way.',
  passwordsDropped: (count: number) =>
    count === 1
      ? 'A login stood in the list. It is dropped.'
      : `${formatCount(count)} logins stood in the list. They are dropped.`,
  cancel: 'Cancel',
  close: 'Close',
  run: (count: number) => (count === 0 ? 'Add' : `Add ${plural(count, 'camera')}`),
  failed: 'The cameras were not added',
  running: 'Adding …',
};

export const ROW_STATE = {
  new: 'New',
  here: 'Is here',
  wrong: 'Not added',
};

export function joinedBy(by: string): string {
  return `known by its ${by}`;
}

export function differs(field: string, here: string, list: string): string {
  const name = (FIELD as Record<string, string>)[field] ?? field;
  return `${name}: here ${here}, on the list ${list}`;
}

export const BOXES = {
  title: 'Switches on the list that are not here',
  help: 'Written down as switches that cannot be asked. Name and building are enough to place every camera on them.',
  take: (name: string) => `Write down ${name}`,
  rows: (count: number) => `${plural(count, 'camera')} on it`,
  building: 'Building',
  hangsOn: 'Hangs on',
  hangsOnHint: 'SW-CORE Gi1/0/8',
};

export const RESULT = {
  title: 'What became of the list',
  rows: (count: number) => plural(count, 'row'),
  added: (count: number) => `${formatCount(count)} new`,
  joined: (count: number) => `${formatCount(count)} were here already`,
  refused: (count: number) => `${formatCount(count)} not added`,
  remarks: (count: number) => `${plural(count, 'remark')}`,
  logins: (count: number) => `${plural(count, 'login')} put into the vault`,
  boxes: (count: number) => `${plural(count, 'switch', 'switches')} written down`,
  show: 'Show them',
  row: (row: number) => `row ${row}`,
  placed: (placed: number, all: number) => `${formatCount(placed)} of ${formatCount(all)} have a building`,
};

export const BOX = {
  nameTitle: (at: string) => `What is on ${at}?`,
  nameHelp: (count: number) =>
    `${plural(count, 'camera')} ${count === 1 ? 'is' : 'are'} seen there. With a name and a building all of them have a place.`,
  name: 'Name of the switch there',
  nameHint: 'As it is written on it, or as you call it',
  building: 'Building',
  buildingHint: 'The one of the switch above it, unless you write another.',
  nameRun: 'Name it',
  named: (name: string, at: string, cameras: number) =>
    `${name} on ${at}, with ${plural(cameras, 'camera')}`,
  portsTitle: (name: string) => `Ports of ${name}`,
  portsHelp: 'This switch cannot be asked. Read the numbers off it, and write beside each camera where it is plugged in.',
  portsRun: 'Save',
  port: 'Port',
  camera: 'Camera',
  seen: 'Where it is seen',
  noCameras: 'No camera is known to be on it yet.',
  gone: 'This switch is no longer here.',
  step: (name: string) => `Ports of ${name}`,
  noName: 'Give it a name.',
};

export const PLACE_DIALOG = {
  title: 'Where do they hang?',
  titleOne: (name: string) => `Where does ${name} hang?`,
  help: 'For what the network cannot say itself. The building is the one of the switch.',
  on: 'Switch or box',
  onHint: 'The one it is plugged into',
  other: 'Another one, not in the list …',
  port: 'Port',
  portHint: 'As it is printed beside the socket. Leave it empty where nobody knows it.',
  hangsOnHint: 'The switch above it and its port, where you know it.',
  groups: { switch: 'Switches', box: 'Cannot be asked' },
  boxMade: (name: string) => `${name} written down`,
  run: 'Save',
  clear: 'Take away what was written',
  step: (count: number) => `Place of ${plural(count, 'camera')}`,
  choose: 'Choose the switch or the box.',
};
