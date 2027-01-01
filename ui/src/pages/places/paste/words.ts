/** What the preview of a list says, in words; and which of its rows it shows. */

import type { PlaceKind } from '@/api/types/places/door';
import type {
  NewPlace,
  PlacesReading,
  ReadAbout,
  ReadAnswer,
  ReadColumn,
  ReadQuestion,
  ReadRow,
  RowStatus,
  Separator,
  WaitingReading,
} from '@/api/types/places/read';
import { formatCount, plural } from '@/lib/format';
import { momentOf } from '../shared/days';
import { PLACE_KIND_ORDER } from '../shared/kinds';

/** In the order they are offered. */
export const ABOUT: readonly { value: ReadAbout; label: string }[] = [
  { value: 'things', label: 'Things: switches, cameras, phones' },
  { value: 'places', label: 'Places: buildings, floors, rooms' },
  { value: 'cables', label: 'Cables, one a row' },
  { value: 'ports', label: 'What is on each port' },
  { value: 'jacks', label: 'Jacks in rooms' },
  { value: 'racks', label: 'Racks' },
  { value: 'contacts', label: 'People to call' },
  { value: 'connect', label: 'Lines: A 1-24 to B 1-24' },
  { value: 'units', label: 'Lines: a thing and its unit' },
  { value: 'rack', label: 'Lines: a rack and its height' },
];

export const SEPARATORS: readonly { value: Separator; label: string }[] = [
  { value: 'tab', label: 'a tab' },
  { value: 'semicolon', label: 'a semicolon ;' },
  { value: 'comma', label: 'a comma ,' },
  { value: 'pipe', label: 'a bar |' },
  { value: 'spaces', label: 'blanks' },
  { value: 'arrow', label: 'an arrow ->' },
  { value: 'colon', label: 'a colon :' },
  { value: 'equals', label: 'an equals sign =' },
  { value: 'dash', label: 'a dash -' },
  { value: 'line', label: 'nothing: one cell a row' },
];

/** Lists that are whole lines and have no columns. */
export const isLines = (as: ReadAbout) => as === 'connect' || as === 'units' || as === 'rack';

export const STATUS: Record<RowStatus, { sign: string; word: string; tone: 'ok' | 'info' | 'warn' | 'crit' | 'idle' }> = {
  ask: { sign: '?', word: 'waits for an answer', tone: 'warn' },
  stopped: { sign: '!', word: 'cannot be written', tone: 'crit' },
  new: { sign: '+', word: 'new', tone: 'ok' },
  changed: { sign: '~', word: 'changed', tone: 'info' },
  differs: { sign: '≠', word: 'says something else, and stays as it is', tone: 'warn' },
  same: { sign: '=', word: 'the same already', tone: 'idle' },
  left: { sign: '–', word: 'left out', tone: 'idle' },
  skipped: { sign: '·', word: 'no row of the table', tone: 'idle' },
};

/** Rows somebody has to look at before they can be written. */
export const OPEN: readonly RowStatus[] = ['ask', 'stopped'];

/** A question nobody answered, and that has no guess to go on with. */
export const isOpen = (question: ReadQuestion) => question.answer === undefined && question.taken === undefined;

/** "36 new, 2 changed, 4 wait for 1 answer": what there is, and nothing of what there is not. */
export function countsText({ counts, questions }: Pick<PlacesReading, 'counts' | 'questions'>): string {
  const open = questions.filter(isOpen).length;
  const parts = [
    counts.new > 0 && `${formatCount(counts.new)} new`,
    counts.changed > 0 && `${formatCount(counts.changed)} changed`,
    // Rows, as everywhere else on the page: those that hang on a row with a question wait too.
    counts.ask > 0
      ? `${formatCount(counts.ask)} ${counts.ask === 1 ? 'waits' : 'wait'}${open > 0 ? ` for ${plural(open, 'answer')}` : ''}`
      : open > 0 && plural(open, 'question'),
    counts.stopped > 0 && `${formatCount(counts.stopped)} cannot be written`,
    counts.differs > 0 && `${formatCount(counts.differs)} ${counts.differs === 1 ? 'differs' : 'differ'}`,
    counts.same > 0 && `${formatCount(counts.same)} the same`,
    counts.left > 0 && `${formatCount(counts.left)} left out`,
  ].filter((part) => part !== false);
  return parts.length === 0 ? 'No row that says anything' : parts.join(', ');
}

/** How many rows would be written, and how many are not though they say something. */
export function toWrite({ new: made, changed, ask, stopped, left }: Record<RowStatus, number>): { write: number; leave: number } {
  return { write: made + changed, leave: ask + stopped + left };
}

/** What stands on the one button. */
export function writeLabel(counts: Record<RowStatus, number>): string {
  const { write, leave } = toWrite(counts);
  if (write === 0) return 'Write';
  return leave === 0 ? `Write ${formatCount(write)}` : `Write ${formatCount(write)}, leave ${formatCount(leave)}`;
}

/** An answer that names one thing there is, and not what should be done with the row. */
const isRef = (answer: string) => /^(gear|place|port|contact|cable):/.test(answer);

/** "Use SW-CORE for all 4": what an answer does is said on its button. */
export function answerLabel({ answer, label }: Pick<ReadAnswer, 'answer' | 'label'>, count: number): string {
  if (!isRef(answer)) return label;
  return count > 1 ? `Use ${label} for all ${formatCount(count)}` : `Use ${label}`;
}

/** What was answered, or is taken until somebody says otherwise, as a person reads it. */
export function givenText(question: ReadQuestion, named: (answer: string) => string): string {
  const given = question.answer ?? question.taken ?? '';
  return question.answers.find((one) => one.answer === given)?.label ?? (given.startsWith('=') ? given.slice(1) : named(given));
}

/** "rows 2, 5 and 7", "rows 2, 5, 7 and 9 more". */
export function rowsText({ count, rows }: Pick<ReadQuestion, 'count' | 'rows'>): string {
  const shown = rows.slice(0, count === 4 ? 4 : 3);
  const more = count - shown.length;
  if (count === 1) return `row ${shown.join('')}`;
  const last = more > 0 ? `${more} more` : shown.pop();
  return `${formatCount(count)} rows: ${shown.join(', ')} and ${last}`;
}

/**
 * Rows nothing is asked about: they hang on one that waits, or are in it.
 * `null` where not all that wait are in the answer.
 */
export function waitBehind({ rows, counts }: Pick<PlacesReading, 'rows' | 'counts'>): number[] | null {
  const waiting = rows.filter((row) => row.status === 'ask');
  if (waiting.length !== counts.ask) return null;
  return waiting.filter((row) => (row.asks ?? []).length === 0).map((row) => row.n);
}

/** A list that waits: "Your list of 14:05, 4 rows wait for an answer". */
export function waitingText({ at, counts, lines }: Pick<WaitingReading, 'at' | 'counts' | 'lines'>, now = Date.now()): string {
  const isToday = new Date(at).toDateString() === new Date(now).toDateString();
  const time = isToday ? new Date(at).toLocaleTimeString(undefined, { hour: '2-digit', minute: '2-digit' }) : momentOf(at);
  const { write } = toWrite(counts);
  const said =
    counts.ask > 0
      ? `${plural(counts.ask, 'row')} ${counts.ask === 1 ? 'waits' : 'wait'} for an answer`
      : counts.stopped > 0
        ? `${plural(counts.stopped, 'row')} that cannot be written`
        : write > 0
          ? `${plural(write, 'row')} to write`
          : plural(lines, 'line');
  return `Your list of ${time}, ${said}`;
}

/** The text over a column, or its number where it has none. */
export const columnName = (column: Pick<ReadColumn, 'index' | 'heading'>) => column.heading || `Column ${column.index + 1}`;

/** Why a column is taken as what it is. */
export const BECAUSE: Record<ReadColumn['because'], string> = {
  you: 'You said so',
  remembered: 'As in the last list with this heading',
  heading: 'By its heading',
  cells: 'By what stands in it',
  nothing: 'Nothing says what it is',
};

/** "switches", "batteries", "cameras". */
export function manyOf(label: string): string {
  if (/[^aeiou]y$/.test(label)) return `${label.slice(0, -1)}ies`;
  return /(s|x|ch|sh)$/.test(label) ? `${label}es` : `${label}s`;
}

/** What it makes, a line each. */
export function makesText({ will_make: make }: Pick<PlacesReading, 'will_make'>): string[] {
  const things = make.things.map(({ count, label }) => plural(count, label, manyOf(label)));
  return [
    make.places.length > 0 && plural(make.places.length, 'place'),
    ...things,
    make.cables > 0 && plural(make.cables, 'cable'),
    make.contacts > 0 && plural(make.contacts, 'contact'),
    make.ports > 0 && `notes on ${plural(make.ports, 'port')}`,
    ...(make.secrets ?? []).map(
      ({ as, count }) => `${plural(count, 'code')} ${as.startsWith('vault:') ? 'for the vault' : 'for Credentials'}`,
    ),
  ].filter((part) => part !== false);
}

/** New places that were taken for the same kind: one line, and one menu for all of them. */
export interface NewPlaces {
  /** What they were taken for at first. */
  kind: PlaceKind;
  /** What all of them are now; missing where somebody said something else of some. */
  now?: PlaceKind;
  /** The names of what they will be in, each once. */
  within: string[];
  places: NewPlace[];
}

/** From the largest kind to the smallest; `first` is what each was taken for when it was first read. */
export function groupsOf(places: readonly NewPlace[], first: ReadonlyMap<string, PlaceKind>): NewPlaces[] {
  return PLACE_KIND_ORDER.flatMap((kind): NewPlaces[] => {
    const own = places.filter((place) => (first.get(place.key) ?? place.kind) === kind);
    const [one] = own;
    if (!one) return [];
    const within = own.flatMap((place) => place.path?.split(' / ').at(-1) ?? []);
    return [
      {
        kind,
        ...(own.every((place) => place.kind === one.kind) ? { now: one.kind } : {}),
        within: [...new Set(within)],
        places: own,
      },
    ];
  });
}

/** Which rows are shown: those with something open, all, or those of one kind. */
export type Look = 'open' | 'all' | RowStatus;

export function statusesOf(look: Look): RowStatus[] | undefined {
  if (look === 'all') return undefined;
  return look === 'open' ? [...OPEN] : [look];
}

export function rowsOf(rows: readonly ReadRow[], look: Look): readonly ReadRow[] {
  const wanted = statusesOf(look);
  return wanted ? rows.filter((row) => wanted.includes(row.status)) : rows;
}
