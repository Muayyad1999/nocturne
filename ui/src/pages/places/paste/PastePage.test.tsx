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

const backend = vi.hoisted(() => ({ rpc: vi.fn<(method: string, params?: unknown) => Promise<unknown>>() }));
vi.mock('@/api/client', () => ({ rpc: backend.rpc, subscribe: () => () => undefined }));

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
    expect(document.querySelector('h2')?.textContent).toBe('3 new, 1 question');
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
    expect(document.querySelector('h2')?.textContent).toBe('3 new, 1 question');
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

  it('offers a list that waits, and forgets it only when asked to', async () => {
    waiting = [
      { id: 'old', at: Date.now(), until: Date.now() + 60_000, as: 'things', begins: 'switches.csv', lines: 9, counts: { ...NO_COUNTS, ask: 4, new: 5 } },
      // Written, and nothing is open in it: that one is done.
      { id: 'done', at: Date.now(), until: Date.now() + 60_000, as: 'things', begins: 'done.csv', lines: 9, counts: { ...NO_COUNTS, same: 9 }, step: 3 },
    ];
    await open();
    const rows = byName('ul', 'Lists that wait').querySelectorAll('li');
    expect(rows).toHaveLength(1);
    expect(rows[0]?.textContent).toContain('4 rows with a question');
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
