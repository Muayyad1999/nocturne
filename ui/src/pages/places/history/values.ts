/** What stood in a record before and after a step, in words somebody can compare. */

import type { HistoryChange } from '@/api/types/places/history';
import { dayOf, momentOf } from '../shared/days';
import { GEAR_LABELS, PLACE_KINDS } from '../shared/kinds';
import { type OwnField, type Use, useName } from '../shared/useSettings';

const FIELD_WORDS: Record<string, string> = {
  name: 'Name',
  kind: 'Kind',
  parent: 'Stands in',
  place: 'Place',
  nowhere: 'Needs no place',
  at: 'Where exactly',
  rank: 'Order among its neighbours',
  short: 'Short',
  number: 'Number',
  aliases: 'Other names',
  notes: 'Notes',
  owner: 'Owner',
  keep_off: 'Do not touch',
  closed: 'Closed',
  address: 'Address',
  room: 'Room',
  geo: 'On the map',
  notices: 'Notices',
  access: 'How one gets in',
  secrets: 'Codes and passwords',
  site: "The inventory's Site",
  model: 'Model',
  ports: 'Ports',
  serial: 'Serial number',
  asset: 'Asset number',
  macs: 'MAC addresses',
  belongs: 'Belongs to',
  state: 'State',
  use: 'What it is for',
  phone: 'Telephone',
  private: 'For a few only',
  look: 'Look',
  lines: 'Its ends',
  checked: 'Looked at',
  fields: 'Fields of your own',
  code: 'Code',
};

const ENTRY_WORDS: Record<string, string> = {
  key: 'key',
  card: 'card',
  hours: 'when',
  rules: 'mind',
  holder: 'has the key',
  deputy: 'stands in',
  call: 'to be called',
  breaker: 'breaker',
  light: 'light switch',
};

/** Fields that are times, as milliseconds. */
const DAYS = new Set(['closed', 'until', 'reviewed_on', 'changed_at']);
/** Kept with every record, and said in the line of the step already. */
const SAID_ALREADY = new Set(['src', 'rev', 'ref']);

export const fieldWord = (field: string) => FIELD_WORDS[field] ?? field.replaceAll('_', ' ');

const isRef = (text: string) => /^(place|gear|port|cable|contact|photo|model|ticket|decision|remark):/.test(text);

export interface Words {
  /** The name of a record, as far as somebody knows it. */
  nameOf: (ref: string) => string | undefined;
  own: readonly OwnField[];
  uses: readonly Use[];
}

/**
 * A port as somebody would say it. Its `Ref` has the thing it belongs to and
 * what stands on it: `port:<gear id>|f|7`, with `r` for the back of a panel.
 */
function portText(ref: string, words: Words): string {
  const [gear = '', side, ...key] = ref.slice('port:'.length).split('|');
  return `${refText(`gear:${gear}`, words)} port ${key.join('|')}${side === 'r' ? ', at the back' : ''}`;
}

function refText(ref: string, words: Words): string {
  if (ref.startsWith('port:')) return portText(ref, words);
  return words.nameOf(ref) ?? 'something that is gone';
}

/** Both ends of each line of a cable; an end nobody knows is said to be so. */
function linesText(value: readonly unknown[], words: Words): string {
  const end = (one: unknown): string => {
    const { port, gear, place, text } = (one ?? {}) as Record<string, string | undefined>;
    const ref = port ?? gear;
    if (ref) return refText(ref, words);
    return [text, place && refText(place, words)].filter(Boolean).join(', ') || 'not known';
  };
  return value
    .map((one) => {
      const { n, a, b, state } = one as { n: number; a?: unknown; b?: unknown; state?: string };
      return `${value.length > 1 ? `${n}: ` : ''}${end(a)} to ${end(b)}${state ? ` (${state})` : ''}`;
    })
    .join('; ');
}

/** One value as it is read. Nothing there is an empty text: the page says "nothing". */
export function valueText(field: string, value: unknown, words: Words): string {
  if (value === undefined || value === null) return '';
  if (typeof value === 'number') return DAYS.has(field) ? dayOf(value) : field === 'at' ? momentOf(value) : String(value);
  if (typeof value === 'boolean') return value ? 'yes' : 'no';
  if (typeof value === 'string') {
    if (field === 'kind') {
      return (PLACE_KINDS as Record<string, { label: string } | undefined>)[value]?.label ?? (GEAR_LABELS as Record<string, string>)[value] ?? value;
    }
    if (field === 'use') return useName(value, words.uses);
    return isRef(value) ? refText(value, words) : value;
  }
  if (field === 'lines' && Array.isArray(value)) return linesText(value, words);
  if (Array.isArray(value)) return value.map((one) => valueText(field, one, words)).filter(Boolean).join(', ');
  const entries = Object.entries(value as Record<string, unknown>);
  const get = (key: string) => valueText(key, (value as Record<string, unknown>)[key], words);
  if (field === 'aliases') return [get('name'), get('until') && `(until ${get('until')})`].filter(Boolean).join(' ');
  if (field === 'notices') return [get('text'), get('until') && `(until ${get('until')})`].filter(Boolean).join(' ');
  if (field === 'keep_off') return [get('why'), get('whose') && `(${get('whose')})`].filter(Boolean).join(' ');
  if (field === 'secrets') return `${get('name')} (changed ${get('changed_at')})`;
  if (field === 'geo') return `${get('lat')}, ${get('lon')}`;
  if (field === 'at' && get('spot')) return get('spot');
  if (field === 'fields') {
    return entries.map(([key, one]) => `${words.own.find((own) => own.key === key)?.name ?? key}: ${valueText(key, one, words)}`).join('; ');
  }
  return entries
    .map(([key, one]) => [ENTRY_WORDS[key] ?? key.replaceAll('_', ' '), valueText(key, one, words)] as const)
    .filter(([, text]) => text !== '')
    .map(([key, text]) => `${key}: ${text}`)
    .join('; ');
}

export interface Difference {
  field: string;
  before: string;
  after: string;
}

/** What differs, line by line; of what came or went, everything it had. */
export function differences(change: HistoryChange, words: Words): Difference[] {
  const before = (change.before ?? {}) as unknown as Record<string, unknown>;
  const after = (change.after ?? {}) as unknown as Record<string, unknown>;
  const fields =
    change.before && change.after
      ? change.fields
      : Object.keys(change.before ?? change.after ?? {}).filter((field) => field !== 'device_id');
  return fields
    .filter((field) => !SAID_ALREADY.has(field))
    .map((field) => ({
      field: fieldWord(field),
      before: valueText(field, before[field], words),
      after: valueText(field, after[field], words),
    }))
    .filter((one) => one.before !== one.after);
}
