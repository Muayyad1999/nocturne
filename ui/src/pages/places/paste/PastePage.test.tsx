// @vitest-environment happy-dom
import { QueryClientProvider } from '@tanstack/react-query';
import { act } from 'react';
import { MemoryRouter, useLocation } from 'react-router';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { RpcError } from '@/api/errors';
import { createQueryClient } from '@/api/queryClient';
import type { PlacesReading, ReadParams } from '@/api/types/places/read';
import { useToasts } from '@/design/Toast';
import { pagesOf } from '../pages';
import { campus } from '../shared/testing';
import { byName, click, mount, press, settle, type, unmount } from '../shared/testingDom';
import { PastePage } from './PastePage';
import { listOfSwitches, NO_COUNTS } from './testing';

const backend = vi.hoisted(() => ({
  rpc: vi.fn<(method: string, params?: unknown) => Promise<unknown>>(),
  handlers: new Map<string, Set<(event: { payload: unknown }) => void>>(),
}));
vi.mock('@/api/client', () => ({
  rpc: backend.rpc,
  subscribe: (topic: string, handler: (event: { payload: unknown }) => void) => {
    const all = backend.handlers.get(topic) ?? new Set();
    backend.handlers.set(topic, all.add(handler));
    return () => void all.delete(handler);
  },
}));
const emit = async (topic: string) => {
  act(() => {
    for (const handler of backend.handlers.get(topic) ?? []) handler({ payload: {} });
  });
  await calm();
};

const METHODS = ['places.read', 'places.readings', 'places.read.rest', 'places.apply', 'places.list'];
let list: PlacesReading;
let read: (params: ReadParams) => PlacesReading;
let apply: () => unknown;
let waiting: object[];
const asked = <T,>(method: string) => backend.rpc.mock.calls.filter(([name]) => name === method).map(([, params]) => params as T);

beforeEach(() => {
  list = listOfSwitches();
  read = () => list;
  apply = () => ({ step: 7, hash: 'h', counts: { new: 3, changed: 0, same: 0, stopped: 0 }, ops: [] });
  waiting = [];
  useToasts.setState({ toasts: [], history: [], unread: 0 });
  backend.rpc.mockReset();
  backend.rpc.mockImplementation(async (method, params) => {
    if (method === 'app.methods') return METHODS;
    if (method === 'places.list') return { places: campus(), without_place: 0, nowhere: 0 };
    if (method === 'places.mine') return { favourites: [], recent: [], views: {}, shows: {} };
    if (method === 'places.contents' || method === 'places.of') return { rows: [], total: 0 };
    if (method === 'devices.list') return [];
    if (method === 'places.readings') return { rows: waiting, total: waiting.length };
    if (method === 'places.read') return read(params as ReadParams);
    if (method === 'places.apply') return apply();
    throw new Error(`nobody answers ${method}`);
  });
});
afterEach(unmount);

let address = '';
function Address() {
  const { pathname, search } = useLocation();
  address = pathname + search;
  return null;
}
async function open(at = '/places/paste') {
  mount(
    <QueryClientProvider client={createQueryClient()}>
      <MemoryRouter initialEntries={[at]}>
        <PastePage />
        <Address />
      </MemoryRouter>
    </QueryClientProvider>,
  );
  await calm();
}
async function calm() {
  for (let n = 0; n < 6; n++) await settle();
}
const field = () => byName('textarea', /.*/) as HTMLTextAreaElement;
async function readIt(text = 'Name\tBuilding\tUplink\nATTIC-2\tBuilding B\tcore') {
  type(field(), text);
  click(byName('button', 'Read it'));
  await calm();
}
const rowNumbers = () => [...document.querySelectorAll('tbody tr th')].map((cell) => Number(/^\d+/.exec(cell.textContent ?? '')?.[0]));
const at = (n: number, column: number) => document.querySelector<HTMLElement>(`[data-at="${n}:${column}"]`);

describe('a pasted list', () => {
  it('is not offered by a build that cannot read one', () => {
    expect(pagesOf(['places.list']).map((page) => page.path)).not.toContain('paste');
    expect(pagesOf(['places.list', 'places.read']).map((page) => page.path)).toContain('paste');
  });

  it('opens with its counts and only the rows that wait for an answer', async () => {
    await open();
    await readIt();
    expect(document.querySelector('h2')?.textContent).toBe('3 new, 4 wait for 1 answer');
    expect(rowNumbers()).toEqual([2, 4, 6, 8]);
    click(byName('button', 'Show all 8'));
    expect(rowNumbers()).toEqual([1, 2, 3, 4, 5, 6, 7, 8]);
    // The whole list is there already: showing it otherwise asks for nothing.
    expect(asked('places.read')).toHaveLength(1);
  });

  it('takes one answer for all the rows alike, and then shows the whole list', async () => {
    await open();
    await readIt();
    read = () => listOfSwitches({
      counts: { ...NO_COUNTS, new: 7, skipped: 1 },
      questions: list.questions.map((question) => ({ ...question, answer: 'gear:dev:1' })),
      rows: list.rows.map((row) => ({ ...row, status: row.n === 1 ? 'skipped' : 'new' })),
    });
    click(byName('button', /Use SW-CORE for all 4/));
    await calm();
    expect(asked<ReadParams>('places.read').at(-1)).toMatchObject({ id: 'list-1', answers: { on: 'gear:dev:1' } });
    expect(rowNumbers()).toHaveLength(8);
    expect(byName('button', 'Write 7')).toBeTruthy();
  });

  it('writes what was looked at and nothing that came later', async () => {
    await open();
    await readIt();
    click(byName('button', 'Write 3, leave 4'));
    await calm();
    expect(asked('places.apply')).toEqual([expect.objectContaining({ reading: { id: 'list-1' }, hash: 'h1' })]);
    expect(useToasts.getState().toasts.map((toast) => toast.title)).toEqual(['3 rows are written']);
  });

  it('says so and reads it again when somebody wrote in between, and writes nothing by itself', async () => {
    await open();
    await readIt();
    apply = () => {
      throw new RpcError('conflict', 'It changed.');
    };
    read = () => listOfSwitches({ hash: 'h2' });
    click(byName('button', 'Write 3, leave 4'));
    await calm();
    expect(document.body.textContent).toContain('Somebody wrote something while this list waited');
    expect(asked('places.apply')).toHaveLength(1);
    expect(useToasts.getState().toasts).toEqual([]);
    apply = () => ({ step: 8, hash: 'h', counts: { new: 3, changed: 0, same: 0, stopped: 0 }, ops: [] });
    click(byName('button', 'Write 3, leave 4'));
    await calm();
    expect(asked<{ hash: string }>('places.apply').at(-1)?.hash).toBe('h2');
  });

  it('is written by Ctrl and Enter, but not from behind a dialog', async () => {
    await open();
    await readIt();
    const dialog = document.createElement('div');
    dialog.setAttribute('aria-modal', 'true');
    document.body.append(dialog);
    press(document.body, 'Enter', { ctrlKey: true });
    await calm();
    expect(asked('places.apply')).toEqual([]);
    dialog.remove();
    press(document.body, 'Enter', { ctrlKey: true });
    await calm();
    expect(asked('places.apply')).toHaveLength(1);
  });

  it('cannot be written while the vault it needs is locked', async () => {
    list = listOfSwitches({ vault_locked: true });
    await open();
    await readIt();
    expect((byName('button', 'Write 3, leave 4') as HTMLButtonElement).disabled).toBe(true);
    expect(document.body.textContent).toContain('the vault is locked');
  });

  it('says why a list is gone in which a text was that had to be forgotten, and takes another', async () => {
    await open();
    await readIt();
    const why = 'This list had a text in it that has been forgotten since, so the list was let go. Paste it again without that text.';
    read = () => {
      throw new RpcError('conflict', why);
    };
    press(at(2, -1), 'Delete');
    await calm();
    expect(document.body.textContent).toContain(why);
    expect(document.body.textContent).not.toContain('kept for an hour');
    // What was in it is not on the page either.
    expect(document.querySelector('[role="grid"]')).toBeNull();
    click(byName('button', 'Paste it again'));
    await calm();
    expect(field().value).toBe('');
  });

  it('can be written as soon as the vault is unlocked, wherever that was done', async () => {
    list = listOfSwitches({ vault_locked: true });
    await open();
    await readIt();
    list = listOfSwitches();
    await emit('vault.changed');
    expect((byName('button', 'Write 3, leave 4') as HTMLButtonElement).disabled).toBe(false);
    expect(document.body.textContent).not.toContain('the vault is locked');
  });

  it('does not go on saying that it is written when that was taken back', async () => {
    await open();
    await readIt();
    list = listOfSwitches({ step: 7, hash: undefined, counts: { ...NO_COUNTS, same: 3, ask: 4, skipped: 1 } });
    click(byName('button', 'Write 3, leave 4'));
    await calm();
    expect(document.body.textContent).toContain('What could be written is written');
    expect(document.body.textContent).not.toContain('Nothing is written yet');
    // Undo, in the message or in the history of another window: the engine keeps the number of the step.
    list = listOfSwitches({ step: 7 });
    await emit('places.changed');
    expect(document.querySelector('h2')?.textContent).toBe('3 new, 4 wait for 1 answer');
    expect(document.body.textContent).not.toContain('What could be written is written');
    expect((byName('button', 'Write 3, leave 4') as HTMLButtonElement).disabled).toBe(false);
  });

  it('shows that it is written when another window wrote it, and does not offer it again and again', async () => {
    await open();
    await readIt();
    apply = () => {
      throw new RpcError('invalid', 'Nothing of this list would be written.');
    };
    list = listOfSwitches({ step: 7, hash: undefined, counts: { ...NO_COUNTS, same: 3, ask: 4, skipped: 1 } });
    click(byName('button', 'Write 3, leave 4'));
    await calm();
    expect(document.body.textContent).toContain('What could be written is written');
    expect(document.body.textContent).not.toContain('Somebody wrote something');
  });

  it('is not read again under the eyes of whoever looks at it when somebody else writes', async () => {
    await open();
    await readIt();
    await emit('places.changed');
    expect(asked('places.read')).toHaveLength(1);
  });

  it('says which rows wait only for another one, so that the numbers agree', async () => {
    list = listOfSwitches({
      counts: { ...NO_COUNTS, new: 3, ask: 5, skipped: 1 },
      rows: [...list.rows, { n: 9, status: 'ask', say: 'Waits for row 2', cells: [{ column: 0, text: 'CAM-9' }] }],
    });
    await open();
    await readIt();
    expect(document.querySelector('h2')?.textContent).toBe('3 new, 5 wait for 1 answer');
    expect(byName('button', 'Waiting 5')).toBeTruthy();
    expect(byName('section', 'Questions').textContent).toContain('1 more row waits only for these: 9.');
  });

  it('says once what eighteen attics are, and of a single one what it is instead', async () => {
    const attics = Array.from({ length: 18 }, (_, n) => ({
      key: `k${n + 1}`,
      name: `Attic ${n + 1}`,
      kind: 'room' as const,
      guessed: true,
      path: `HQ / Building ${n % 2 ? 'C' : 'B'}`,
      depth: 2,
      rows: 1,
      first: n + 2,
    }));
    list = listOfSwitches({ will_make: { ...list.will_make, places: attics } });
    await open();
    await readIt();
    const made = byName('ul', 'New places');
    expect(made.querySelectorAll('select')).toHaveLength(1);
    expect(made.textContent).toContain('18 rooms in Building B and Building C: Attic 1, Attic 2, Attic 3, Attic 4 and 14 more');
    const say = async (name: string, kind: string) => {
      const menu = byName('select', name) as HTMLSelectElement;
      menu.value = kind;
      menu.dispatchEvent(new Event('change', { bubbles: true }));
      await calm();
      return asked<ReadParams>('places.read').at(-1)?.kinds;
    };
    click(byName('button', 'Each of them'));
    list = listOfSwitches({ will_make: { ...list.will_make, places: attics.map((one) => (one.key === 'k2' ? { ...one, kind: 'closet' } : one)) } });
    expect(await say('Attic 2 is', 'closet')).toEqual({ k2: 'closet' });
    // It stays where it was, and the sum does not call it a room.
    expect(made.querySelectorAll('select')).toHaveLength(19);
    expect(made.textContent).toContain('18 places in Building B and Building C');
    expect(Object.keys((await say('All 18 are', 'closet')) ?? {})).toHaveLength(18);
  });

  it('is walked with the arrows; Enter puts a cell right and Delete leaves a row out', async () => {
    await open();
    await readIt();
    const first = at(2, -1);
    act(() => first?.focus());
    press(first, 'ArrowDown');
    expect(document.activeElement).toBe(at(4, -1));
    // What can be done with the row one is in comes next with Tab, and only that.
    const leave = [...document.querySelectorAll<HTMLButtonElement>('tbody button')].filter((button) => button.textContent === 'Leave it out');
    expect(leave.filter((button) => button.tabIndex === 0).map((button) => button.closest('th')?.dataset.at)).toEqual(['4:-1']);
    press(document.activeElement, 'ArrowRight');
    press(document.activeElement, 'ArrowRight');
    press(document.activeElement, 'ArrowRight');
    expect(document.activeElement).toBe(at(4, 2));
    press(document.activeElement, 'Enter');
    const edit = byName('input', 'Uplink, row 4') as HTMLInputElement;
    type(edit, 'SW-B2');
    press(edit, 'Enter');
    await calm();
    expect(asked<ReadParams>('places.read').at(-1)).toMatchObject({ cells: [{ n: 4, column: 2, text: 'SW-B2' }] });
    press(at(4, -1), 'Delete');
    await calm();
    expect(asked<ReadParams>('places.read').at(-1)).toMatchObject({ leave: [4] });
  });

  it('gives a cell back as it was when its field is left by Escape', async () => {
    await open();
    await readIt();
    act(() => at(2, 2)?.focus());
    press(at(2, 2), 'Enter');
    const edit = byName('input', 'Uplink, row 2') as HTMLInputElement;
    type(edit, 'nonsense');
    press(edit, 'Escape');
    await calm();
    expect(asked('places.read')).toHaveLength(1);
  });

  it('never shows what reads like a password, nor lets it be put right here', async () => {
    const row = list.rows[1];
    if (!row) throw new Error('no row');
    list = listOfSwitches({ rows: [{ ...row, cells: [{ column: 0, text: 'ATTIC-2' }, { column: 2, held: true }] }], counts: { ...NO_COUNTS, ask: 1 } });
    await open();
    await readIt();
    expect(at(2, 2)?.textContent).toBe('held back: it reads like a password');
    act(() => at(2, 2)?.focus());
    press(at(2, 2), 'Enter');
    expect(document.querySelector('tbody input')).toBeNull();
  });

  it('can be said of a column what it is, and its guess comes back', async () => {
    await open();
    await readIt();
    const head = byName('select', 'Uplink is') as HTMLSelectElement;
    expect([...head.querySelectorAll('optgroup')].map((group) => group.label)).toEqual(['Thing', 'Place']);
    head.value = 'leave';
    head.dispatchEvent(new Event('change', { bubbles: true }));
    await calm();
    expect(asked<ReadParams>('places.read').at(-1)).toMatchObject({ columns: { 2: 'leave' } });
  });

  it('keeps the list in the address, so that a page that is loaded again shows it', async () => {
    await open();
    await readIt();
    expect(address).toBe('/places/paste?list=list-1');
    unmount();
    await open(address);
    expect(asked<ReadParams>('places.read').at(-1)).toMatchObject({ id: 'list-1' });
    expect(document.querySelector('h2')?.textContent).toBe('3 new, 4 wait for 1 answer');
  });

  it('says so when its hour is over, and begins again', async () => {
    read = () => {
      throw new RpcError('not_found', 'No such list.');
    };
    await open('/places/paste?list=old');
    expect(document.body.textContent).toContain('This list does not wait any more');
    click(byName('button', 'Paste it again'));
    await calm();
    expect(field().value).toBe('');
    expect(address).toBe('/places/paste');
  });

  it('stays in the list with the keys when the row one was in leaves it', async () => {
    await open();
    await readIt();
    // As the engine does: what is left out waits no more.
    const left = (rows: number[]) =>
      listOfSwitches({
        rows: listOfSwitches().rows.map((row) => (rows.includes(row.n) ? { ...row, status: 'left' as const } : row)),
        counts: { ...NO_COUNTS, new: 3, ask: 4 - rows.length, left: rows.length, skipped: 1 },
        choices: { leave: rows },
      });
    read = ({ leave }) => left(leave ?? []);
    act(() => at(4, -1)?.focus());
    press(document.activeElement, 'Delete');
    await calm();
    expect(rowNumbers()).toEqual([2, 6, 8]);
    expect(document.activeElement).toBe(at(6, -1));
    press(document.activeElement, 'Delete');
    await calm();
    // The last one is gone: back to the one above it.
    act(() => at(8, -1)?.focus());
    press(document.activeElement, 'Delete');
    await calm();
    expect(document.activeElement).toBe(at(2, -1));
  });

  it('takes the focus from nobody who has gone elsewhere', async () => {
    await open();
    await readIt();
    act(() => at(4, -1)?.focus());
    act(() => byName('button', 'Another list').focus());
    act(() => byName('button', 'Another list').blur());
    click(byName('button', 'Use SW-CORE for all 4'));
    await calm();
    expect(document.querySelector('[role="grid"]')?.contains(document.activeElement)).toBe(false);
  });

  it('says of a list that is gone only what this page knows: nothing, or that some of it is written', async () => {
    const gone = () => {
      throw new RpcError('not_found', 'What was read was not found');
    };
    await open();
    await readIt();
    apply = gone;
    read = gone;
    click(byName('button', 'Write 3, leave 4'));
    await calm();
    expect(document.body.textContent).toContain('This list does not wait any more');
    // Another window may have written it.
    expect(document.body.textContent).not.toMatch(/written since|stays/);
    // The page says it, and trying again would only be refused again.
    expect(useToasts.getState().toasts).toEqual([]);

    read = () => listOfSwitches({ step: 7 });
    click(byName('button', 'Paste it again'));
    await calm();
    await readIt();
    read = gone;
    press(at(2, -1), 'Delete');
    await calm();
    expect(document.body.textContent).toContain('What was written of it stays, and is in the history.');
  });

  it('offers a list that waits, and forgets it only when asked to', async () => {
    waiting = [
      { id: 'old', at: Date.now(), until: Date.now() + 60_000, as: 'things', begins: 'switches.csv', lines: 9, counts: { ...NO_COUNTS, ask: 4, new: 5 } },
      // Written, and nothing is open in it: that one is done.
      { id: 'done', at: Date.now(), until: Date.now() + 60_000, as: 'things', begins: 'done.csv', lines: 9, counts: { ...NO_COUNTS, same: 9 }, step: 3 },
    ];
    await open();
    const rows = byName('ul', 'Lists that wait').querySelectorAll('li');
    expect(rows).toHaveLength(1);
    expect(rows[0]?.textContent).toContain('4 rows wait for an answer');
    click(byName('button', 'Go on'));
    await calm();
    expect(asked<ReadParams>('places.read').at(-1)).toMatchObject({ id: 'old' });
  });

  it('goes into the place one came from', async () => {
    await open('/places/paste?in=place:b');
    expect(document.body.textContent).toContain('All of it goes into Building B');
    await readIt();
    expect(asked<ReadParams>('places.read')[0]).toMatchObject({ in: 'place:b' });
  });

  it('keeps what was typed when it could not be read, and says why', async () => {
    read = () => {
      throw new RpcError('invalid', 'This is a workbook. Save it as CSV.');
    };
    await open();
    await readIt('PK..');
    expect(document.querySelector('[role=alert]')?.textContent).toBe('This is a workbook. Save it as CSV.');
    expect(field().value).toBe('PK..');
  });

  /** As the engine answers for a long list: the rows that were asked for, 500 at most. */
  const inParts = (rows: PlacesReading['rows'], counts: Partial<PlacesReading['counts']>) => (params: ReadParams) => {
    const shown = rows.filter((row) => !params.show || params.show.includes(row.status));
    const from = params.offset ?? 0;
    return listOfSwitches({ counts: { ...NO_COUNTS, ...counts }, rows: shown.slice(from, from + 500), total: shown.length });
  };

  it('goes to a row of a long list, in whatever part it is', async () => {
    // Every second line is empty: row 1400 is the 700th.
    const rows = Array.from({ length: 1200 }, (_, n) => ({ n: 2 * (n + 1), status: n === 699 ? ('ask' as const) : ('new' as const), say: 'x', cells: [] }));
    list = listOfSwitches();
    const [question] = list.questions;
    if (!question) throw new Error('no question');
    const answer = inParts(rows, { new: 1199, ask: 1 });
    read = (params) => ({ ...answer(params), questions: [{ ...question, count: 1, rows: [1400] }] });
    await open();
    await readIt();
    click(byName('button', /^Show all/));
    await calm();
    expect(at(1400, -1)).toBeNull();
    click(byName('button', 'row 1400'));
    await calm();
    expect(document.activeElement).toBe(at(1400, -1));
  });

  it('shows only the rows that wait also when the list became a long one by an answer', async () => {
    await open();
    await readIt();
    const rows = Array.from({ length: 700 }, (_, n) => ({ n: n + 1, status: n % 100 === 0 ? ('ask' as const) : ('new' as const), say: 'x', cells: [] }));
    read = inParts(rows, { new: 693, ask: 7 });
    press(at(2, -1), 'Delete');
    await calm();
    expect(rowNumbers()).toEqual([1, 101, 201, 301, 401, 501, 601]);
  });

  it('asks for a long list in parts, and only for the rows that are looked at', async () => {
    list = listOfSwitches({ counts: { ...NO_COUNTS, new: 1200, ask: 4 }, total: 1204 });
    await open();
    await readIt();
    expect(asked<ReadParams>('places.read').at(-1)).toMatchObject({ show: ['ask', 'stopped'], offset: 0 });
    click(byName('button', /^Show all 1.204$/));
    await calm();
    click(byName('button', 'Later'));
    await calm();
    expect(asked<ReadParams>('places.read').at(-1)).toMatchObject({ offset: 500 });
  });
});
