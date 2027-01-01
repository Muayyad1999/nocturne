// @vitest-environment happy-dom
import { QueryClientProvider } from '@tanstack/react-query';
import { act } from 'react';
import { MemoryRouter } from 'react-router';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { RpcError } from '@/api/errors';
import { createQueryClient } from '@/api/queryClient';
import type { DeviceRow } from '@/api/types/core';
import type { Applied, ApplyParams, Op, Problem } from '@/api/types/places/door';
import type { PlaceRow, ThingRow } from '@/api/types/places/tree';
import { useToasts } from '@/design/Toast';
import { Questions } from '../door/Questions';
import { steps } from '../door/steps';
import { campus } from '../shared/testing';
import { byName, click, mount, press, settle, type, unmount } from '../shared/testingDom';
import { SetBuildings } from './SetBuildings';

const backend = vi.hoisted(() => ({
  rpc: vi.fn<(method: string, params?: unknown) => Promise<unknown>>(),
}));
vi.mock('@/api/client', () => ({ rpc: backend.rpc, subscribe: () => () => undefined }));

const SITES = ['Building B', '', 'Library'];

/** `count` switches that answer, without a place; a camera and a PC among them. */
function things(count: number): ThingRow[] {
  const one = (n: number, kind: ThingRow['kind'], name: string): ThingRow => ({
    ref: `gear:dev:${n}`,
    device_id: String(n),
    kind,
    name,
    state: { word: 'answers' },
    keep_off: false,
    basis: { mark: 'assumed', because: '' },
  });
  return [
    ...Array.from({ length: count }, (_, at) => one(at + 1, 'switch', `SW-${String(at + 1).padStart(2, '0')}`)),
    one(900, 'camera', 'CAM-1'),
  ];
}

/** Things without a place, those in one, and those that have none. */
let without: ThingRow[] = [];
let within: ThingRow[] = [];
let nowhere: ThingRow[] = [];
let devices: Partial<DeviceRow>[] = [];
/** What the door says to an operation, by its number. */
let judge: (op: Op, i: number) => Problem[] = () => [];
let nextStep = 1;
/** Places that were made since. */
let built: PlaceRow[] = [];
let refuses: RpcError | null = null;

const applied = (params: ApplyParams): Applied => {
  const ops = (params.ops ?? []).map((op, i) => {
    const problems = judge(op, i);
    const isStopped = problems.some((problem) => problem.level === 'stop');
    return { i, status: isStopped ? ('stopped' as const) : ('changed' as const), ...(problems.length ? { problems } : {}) };
  });
  const stopped = ops.filter((op) => op.status === 'stopped').length;
  return { hash: 'h', counts: { new: 0, changed: ops.length - stopped, same: 0, stopped }, ops };
};

beforeEach(() => {
  localStorage.clear();
  without = things(5);
  within = [];
  nowhere = [];
  devices = [];
  judge = () => [];
  nextStep = 1;
  built = [];
  refuses = null;
  steps.forget();
  useToasts.setState({ toasts: [], history: [], unread: 0 });
  backend.rpc.mockReset();
  backend.rpc.mockImplementation(async (method, params) => {
    const asked = params as ApplyParams & { tray?: string };
    if (refuses && method === 'places.contents') throw refuses;
    if (method === 'places.list') return { places: [...campus(), ...built], without_place: without.length, nowhere: 0, rev: 1 };
    if (method === 'places.contents') {
      const rows = asked.tray ? nowhere : [...without, ...within, ...nowhere];
      return { rows, total: rows.length };
    }
    if (method === 'places.of') {
      return { rows: nowhere.map((row) => ({ ref: row.ref, nowhere: 'virtual' })), total: nowhere.length };
    }
    if (method === 'places.mine') return { favourites: [], recent: [], views: {}, shows: {} };
    if (method === 'devices.list') return devices;
    if (method === 'places.apply') {
      const answer = applied(asked);
      if (asked.dry_run) return answer;
      if (answer.counts.stopped > 0 && !asked.skip_stopped) throw new RpcError('invalid', 'something is stopped', answer);
      return { ...answer, step: nextStep++ };
    }
    if (method === 'places.undo') {
      return { ...applied({ ops: [] }), step: nextStep++, title: 'x', kept: [], rest: [], for_good: [] };
    }
    throw new Error(`nobody answers ${method}`);
  });
});
afterEach(() => {
  unmount();
  vi.useRealTimers();
});

async function open(address = '/places/set') {
  mount(
    <QueryClientProvider client={createQueryClient()}>
      <MemoryRouter initialEntries={[address]}>
        <SetBuildings />
        <Questions />
      </MemoryRouter>
    </QueryClientProvider>,
  );
  await settle();
  await settle();
}

/** The field that has the focus, as whoever types sees it. */
const field = () => document.activeElement as HTMLInputElement;
const rows = () => [...document.querySelectorAll<HTMLElement>('[data-row]')];
const rowOf = (name: string) => {
  const row = rows().find((one) => one.textContent?.includes(name));
  if (!row) throw new Error(`no row of ${name}`);
  return row;
};
const placeText = (name: string) => {
  const row = rowOf(name);
  return row.querySelector<HTMLInputElement>('input[role="combobox"]')?.value ?? row.querySelector('[class*="placeText"]')?.textContent;
};
const saves = () =>
  backend.rpc.mock.calls
    .filter(([method, params]) => method === 'places.apply' && !(params as ApplyParams).dry_run)
    .map(([, params]) => params as ApplyParams);
const button = (name: string | RegExp) => byName('button', name);
const box = () => document.querySelector<HTMLFormElement>('form[aria-label="A switch nobody can read"]') as HTMLFormElement;
/** Longer than the pause before what is typed is checked. */
const checked = async () => {
  await new Promise((done) => setTimeout(done, 400));
  await settle();
};

describe('with the keyboard', () => {
  it('gives forty switches their building with one word and forty times Enter, saved as one step', { timeout: 20_000 }, async () => {
    without = things(40);
    await open();
    expect(field().getAttribute('aria-label')).toBe('Place of SW-01');
    type(field(), 'building b');
    for (let at = 0; at < 40; at++) press(field(), 'Enter');
    // After the last one the cursor stands on Save.
    expect(field().textContent).toBe('Save 40');
    click(field());
    await settle();
    expect(saves()).toHaveLength(1);
    const { ops } = saves()[0] as { ops: Op[] };
    expect(ops).toHaveLength(40);
    expect(new Set(ops.map((op) => (op.op === 'gear.put' && 'place' in op ? op.place : op.op)))).toEqual(new Set(['place:b']));
    expect(useToasts.getState().toasts.at(-1)).toMatchObject({ title: '40 things have their place', action: { label: 'Undo' } });
  });

  it('makes a building that is typed once and carried on once', async () => {
    await open();
    type(field(), 'Library');
    press(field(), 'Enter');
    press(field(), 'Enter');
    press(field(), 'Enter');
    press(field(), 'Enter', { ctrlKey: true });
    await settle();
    expect(saves()[0]?.ops).toEqual([
      // Where the other buildings are.
      { op: 'place.save', tmp: 'new1', name: 'Library', kind: 'building', parent: 'place:hq' },
      { op: 'gear.put', ref: 'gear:dev:1', place: 'tmp:new1' },
      { op: 'gear.put', ref: 'gear:dev:2', place: 'tmp:new1' },
      { op: 'gear.put', ref: 'gear:dev:3', place: 'tmp:new1' },
    ]);
  });

  it('leaves a row empty with the arrow, and goes up again', async () => {
    await open();
    type(field(), 'building c');
    press(field(), 'Enter');
    press(field(), 'ArrowDown');
    expect(field().getAttribute('aria-label')).toBe('Place of SW-03');
    press(field(), 'Enter');
    press(field(), 'ArrowUp');
    press(field(), 'ArrowUp');
    expect(field().getAttribute('aria-label')).toBe('Place of SW-02');
    expect(placeText('SW-02')).toBe('');
    expect(placeText('SW-03')).toBe('HQ / Building C');
    expect(button(/^Save/).textContent).toBe('Save 2');
  });

  it('selects with Shift and the arrows, and one Enter is for all of them', async () => {
    await open();
    press(field(), 'ArrowDown', { shiftKey: true });
    press(field(), 'ArrowDown', { shiftKey: true });
    type(field(), 'building b');
    press(field(), 'Enter');
    expect(['SW-01', 'SW-02', 'SW-03'].map(placeText)).toEqual(Array(3).fill('HQ / Building B'));
    // On to the first that is still to be done.
    expect(field().getAttribute('aria-label')).toBe('Place of SW-04');
  });

  it('gives all that are selected the place that only the first of them has already', async () => {
    await open();
    type(field(), 'building b');
    press(field(), 'Enter');
    press(field(), 'ArrowUp');
    press(field(), 'ArrowDown', { shiftKey: true });
    press(field(), 'ArrowDown', { shiftKey: true });
    press(field(), 'ArrowUp');
    expect(placeText('SW-02')).toBe('');
    click(rowOf('SW-01').querySelector('[class*="name"]'));
    click(rowOf('SW-04').querySelector('[class*="name"]'), { shiftKey: true });
    click(rowOf('SW-01').querySelector('button[class*="placeText"]'));
    type(field(), 'building b');
    press(field(), 'Enter');
    expect(['SW-01', 'SW-02', 'SW-03', 'SW-04'].map(placeText)).toEqual(Array(4).fill('HQ / Building B'));
  });

  it('takes back with Ctrl+Z what was taken last, but in a text only the typing', async () => {
    await open();
    type(field(), 'building b');
    press(field(), 'Enter');
    press(field(), 'Enter');
    type(field(), 'buil');
    press(field(), 'z', { ctrlKey: true });
    expect(button(/^Save/).textContent).toBe('Save 2');
    press(field(), 'Escape');
    press(field(), 'z', { ctrlKey: true });
    expect(button(/^Save/).textContent).toBe('Save 1');
    press(field(), 'z', { ctrlKey: true, shiftKey: true });
    expect(button(/^Save/).textContent).toBe('Save 2');
  });

  it('saves with Ctrl+Enter what was typed last too', async () => {
    await open();
    type(field(), 'building c');
    press(field(), 'Enter', { ctrlKey: true });
    await settle();
    expect(saves()[0]?.ops).toEqual([{ op: 'gear.put', ref: 'gear:dev:1', place: 'place:c' }]);
  });

  it('offers what Site says until something was chosen', async () => {
    devices = [{ id: '1', name: 'SW-01', address: '10.0.0.1', site: 'building b', state: {} as DeviceRow['state'] }];
    await open();
    expect(field().placeholder).toBe('HQ / Building B');
    press(field(), 'Enter');
    expect(placeText('SW-01')).toBe('HQ / Building B');
  });
});

describe('with the mouse', () => {
  it('gives eight switches their building with three presses', async () => {
    without = things(12);
    await open();
    click(rowOf('SW-03').querySelector('[class*="name"]'));
    click(rowOf('SW-10').querySelector('[class*="name"]'), { shiftKey: true });
    const bulk = byName('[role="region"]', 'Several at once');
    expect(bulk.textContent).toContain('8 rows');
    click(byName('button', 'Building C', bulk));
    expect(button(/^Save/).textContent).toBe('Save 8');
    expect(placeText('SW-10')).toBe('HQ / Building C');
    expect(placeText('SW-11')).not.toBe('HQ / Building C');
    // Done with them: the next press must not carry them along.
    expect(document.querySelectorAll('[data-selected]')).toHaveLength(0);
  });

  it('goes on by keyboard from there: the next row stands ready, and after the last one Save', async () => {
    without = things(4);
    await open();
    click(rowOf('SW-01').querySelector('[class*="name"]'));
    click(rowOf('SW-02').querySelector('[class*="name"]'), { shiftKey: true });
    click(byName('button', 'Building C', byName('[role="region"]', 'Several at once')));
    expect(document.activeElement?.getAttribute('aria-label')).toBe('Place of SW-03');
    click(rowOf('SW-03').querySelector('[class*="name"]'));
    click(rowOf('SW-04').querySelector('[class*="name"]'), { shiftKey: true });
    click(byName('button', 'Building C', byName('[role="region"]', 'Several at once')));
    expect(document.activeElement).toBe(button(/^Save/));
  });

  it('hears its keys with the focus nowhere, and takes back what is on the sheet first', async () => {
    await open();
    click(rowOf('SW-01').querySelector('[class*="name"]'));
    click(rowOf('SW-02').querySelector('[class*="name"]'), { shiftKey: true });
    click(byName('button', 'Building C', byName('[role="region"]', 'Several at once')));
    act(() => (document.activeElement as HTMLElement).blur());
    expect(document.activeElement).toBe(document.body);
    press(document.body, 'z', { ctrlKey: true });
    await settle();
    expect(button(/^Save/).textContent).toBe('Save');
    press(document.body, 'z', { ctrlKey: true, shiftKey: true });
    press(document.body, 'Enter', { ctrlKey: true });
    await settle();
    expect(saves()).toHaveLength(1);
  });

  it('opens the list with one press on a place', async () => {
    await open();
    click(rowOf('SW-02').querySelector('button[class*="placeText"]'));
    expect(field().getAttribute('aria-label')).toBe('Place of SW-02');
    expect(document.querySelector('[role="listbox"]')).not.toBeNull();
    click(byName('[role="option"]', /^Building B/));
    expect(placeText('SW-02')).toBe('HQ / Building B');
    expect(field().getAttribute('aria-label')).toBe('Place of SW-03');
  });

  it('puts a row back as it was', async () => {
    without = [];
    within = things(2).map((thing) => ({
      ...thing,
      place: { id: 'b', ref: 'place:b', name: 'Building B', kind: 'building' },
      basis: { mark: 'written', at: 1, by: 'you', how: 'typed' },
    }));
    await open('/places/set?only=no');
    type(field(), 'building c');
    press(field(), 'Enter');
    expect(rowOf('SW-01').textContent).toContain('was Building B');
    click(button('Leave SW-01 as it was'));
    expect(placeText('SW-01')).toBe('HQ / Building B');
    expect(button(/^Save/).textContent).toBe('Save');
  });
});

describe('a switch nobody can read', () => {
  const fill = (name: string, ports: string, on: string) => {
    const fields = [...box().querySelectorAll('input')];
    type(fields[0] as HTMLInputElement, name);
    type(fields[1] as HTMLInputElement, ports);
    type(fields[2] as HTMLInputElement, 'building c');
    press(fields[2] as HTMLInputElement, 'Enter');
    type(field(), on);
    press(field(), 'Enter');
  };

  it('is written down in one line, and saved with what it hangs on in the same step', async () => {
    await open();
    fill('ATTIC-B', '8 ports', 'SW-CORE Gi1/0/5');
    expect(rowOf('ATTIC-B').textContent).toContain('new');
    // Ready for the next one.
    expect(field().getAttribute('aria-label')).toBe('Name of the switch');
    expect(field().value).toBe('');
    click(button(/^Save/));
    await settle();
    expect(saves()[0]?.ops).toEqual([
      { op: 'gear.save', tmp: 'box1', kind: 'unmanaged_switch', name: 'ATTIC-B', ports: '8', place: 'place:c' },
      { op: 'cable.connect', a: 'SW-CORE Gi1/0/5', b: 'tmp:box1' },
    ]);
  });

  it('is written down one after the other on the first day, with nothing else there', async () => {
    without = [];
    within = [];
    await open();
    const name = box().querySelectorAll('input')[0] as HTMLInputElement;
    expect(document.activeElement).toBe(name);
    for (const one of ['ATTIC-A', 'ATTIC-B']) {
      type(name, one);
      press(name, 'Enter');
      click(byName('button', 'Add', box()));
      await settle();
      // The first row that appears does not take the cursor out of the line.
      expect(document.activeElement).toBe(name);
    }
    expect(button(/^Save/).textContent).toBe('Save 2');
  });

  it('keeps the cursor in the line after saving from there, though other rows wait', async () => {
    await open();
    const name = box().querySelectorAll('input')[0] as HTMLInputElement;
    act(() => name.focus());
    type(name, 'ATTIC-B');
    click(byName('button', 'Add', box()));
    press(name, 'Enter', { ctrlKey: true });
    await settle();
    await settle();
    expect(saves()).toHaveLength(1);
    expect(document.activeElement).toBe(name);
  });

  it('is saved by Ctrl+Enter from its line with what is typed there', async () => {
    await open();
    const [name, , , on] = [...box().querySelectorAll('input')] as HTMLInputElement[];
    type(name as HTMLInputElement, 'ATTIC-B');
    type(on as HTMLInputElement, 'SW-CORE 5');
    press(on as HTMLInputElement, 'Enter', { ctrlKey: true });
    await settle();
    await settle();
    expect(saves()[0]?.ops?.map((op) => op.op)).toEqual(['gear.save', 'cable.connect']);
    // With nothing typed there it means what is on the sheet: nothing.
    press(name as HTMLInputElement, 'Enter', { ctrlKey: true });
    await settle();
    expect(saves()).toHaveLength(1);
  });

  it('can hang on the one written down a line before', async () => {
    await open();
    fill('ATTIC-A', '8', 'SW-01 5');
    const on = [...box().querySelectorAll('input')][3] as HTMLInputElement;
    type(on, 'attic-a 8');
    expect([...document.querySelectorAll('[role="option"]')].map((one) => one.textContent)).toEqual(['ATTIC-A 8']);
  });

  it('needs a name, and says so where it is missing', async () => {
    await open();
    click(byName('button', 'Add', box()));
    expect(box().querySelector('[role="alert"]')?.textContent).toMatch(/name/i);
    expect(rows().some((row) => row.dataset.row?.startsWith('box:'))).toBe(false);
  });

  it('comes back into the line to be corrected', async () => {
    await open();
    fill('ATIC-B', '8', 'SW-CORE 5');
    click(button('Edit ATIC-B'));
    expect([...box().querySelectorAll('input')].map((input) => input.value)).toEqual([
      'ATIC-B',
      '8',
      'HQ / Building C',
      'SW-CORE 5',
    ]);
    expect(rows().some((row) => row.dataset.row?.startsWith('box:'))).toBe(false);
  });
});

describe('what cannot be saved', () => {
  const noSuchPort: Problem = { level: 'stop', code: 'not_found', text: 'No thing is called NOWHERE.' };

  it('is asked again when it was corrected a moment before saving', async () => {
    judge = (op) => (op.op === 'gear.put' && 'place' in op && op.place === 'place:c' ? [{ level: 'stop', code: 'lab_in_real', text: 'Not there.' }] : []);
    await open();
    type(field(), 'building c');
    press(field(), 'Enter');
    await checked();
    expect(rowOf('SW-01').textContent).toContain('Not there.');
    press(field(), 'ArrowUp');
    type(field(), 'building b');
    press(field(), 'Enter', { ctrlKey: true });
    await settle();
    await settle();
    expect(saves().map((save) => save.ops)).toEqual([[{ op: 'gear.put', ref: 'gear:dev:1', place: 'place:b' }]]);
  });

  it('does not write half of a switch whose port was just mistyped', async () => {
    judge = (op) => (op.op === 'cable.connect' ? [noSuchPort] : []);
    await open();
    type(field(), 'building b');
    press(field(), 'Enter');
    const [name, , , on] = [...box().querySelectorAll('input')] as HTMLInputElement[];
    type(name as HTMLInputElement, 'ATTIC-B');
    type(on as HTMLInputElement, 'NOWHERE 5');
    press(on as HTMLInputElement, 'Enter');
    press(field(), 'Enter', { ctrlKey: true });
    await settle();
    await settle();
    // The other row is saved; this one waits with all that was typed of it.
    expect(saves().map((save) => save.ops)).toEqual([[{ op: 'gear.put', ref: 'gear:dev:1', place: 'place:b' }]]);
    expect(rowOf('ATTIC-B').textContent).toContain('on NOWHERE 5');
    expect(rowOf('ATTIC-B').textContent).toContain('No thing is called NOWHERE.');
  });

  it('stands beside its row, stays on the sheet, and holds nobody else back', async () => {
    judge = (op) =>
      op.op === 'gear.put' && op.ref === 'gear:dev:2'
        ? [{ level: 'stop', code: 'lab_in_real', text: 'SW-02 is of a lab.' }]
        : [];
    await open();
    type(field(), 'building b');
    press(field(), 'Enter');
    press(field(), 'Enter');
    press(field(), 'Enter');
    await checked();
    expect(rowOf('SW-02').textContent).toContain('SW-02 is of a lab.');
    expect(button(/^Save/).textContent).toBe('Save 2');
    click(button(/^Save/));
    await settle();
    expect(saves()[0]?.ops?.map((op) => ('ref' in op ? op.ref : ''))).toEqual(['gear:dev:1', 'gear:dev:3']);
    expect(placeText('SW-02')).toBe('HQ / Building B');
  });

  /** Two switches into a new building, of which the second has to stay; saved. */
  const saveHalf = async () => {
    judge = (op) =>
      op.op === 'gear.put' && op.ref === 'gear:dev:2' ? [{ level: 'stop', code: 'lab_in_real', text: 'SW-02 is of a lab.' }] : [];
    const answer = backend.rpc.getMockImplementation();
    backend.rpc.mockImplementation(async (method, params) => {
      const result = await answer?.(method, params);
      const isWritten = method === 'places.apply' && !(params as ApplyParams).dry_run;
      if (isWritten) built = [{ id: 'd', ref: 'place:d', kind: 'building', name: 'Building D', parent: 'place:hq', devices: 1 }];
      if (method === 'places.undo' && !(params as { dry_run?: boolean }).dry_run) built = [];
      return result;
    });
    await open();
    type(field(), 'Building D');
    press(field(), 'Enter');
    press(field(), 'Enter');
    await checked();
    click(button(/^Save/));
    await settle();
    await settle();
    expect(saves()[0]?.ops?.map((op) => op.op)).toEqual(['place.save', 'gear.put']);
  };

  it('goes into the building that was made with the others, and makes it again once that was taken back', async () => {
    await saveHalf();
    // The row that had to stay goes into that building, and makes no second one.
    judge = () => [];
    await checked();
    expect(placeText('SW-02')).toBe('HQ / Building D');
    const looked = backend.rpc.mock.calls.filter(([method]) => method === 'places.apply').at(-1)?.[1] as ApplyParams;
    expect(looked.ops).toEqual([{ op: 'gear.put', ref: 'gear:dev:2', place: 'place:d' }]);

    act(() => useToasts.getState().toasts.at(-1)?.action?.onSelect());
    await settle();
    await settle();
    await checked();
    expect(button(/^Save/).textContent).toBe('Save 2');
    click(button(/^Save/));
    await settle();
    expect(saves()[1]?.ops?.map((op) => op.op)).toEqual(['place.save', 'gear.put', 'gear.put']);
  });

  it('makes that building again too where it comes back on the sheet after the building went', async () => {
    await saveHalf();
    judge = () => [];
    await checked();
    click(button(/^Save/));
    await settle();
    expect(saves()[1]?.ops).toEqual([{ op: 'gear.put', ref: 'gear:dev:2', place: 'place:d' }]);

    act(() => useToasts.getState().toasts.at(-1)?.action?.onSelect());
    await settle();
    await settle();
    await checked();
    expect(placeText('SW-02')).toBe('HQ / Building D');
    click(button(/^Save/));
    await settle();
    expect(saves()[2]?.ops?.map((op) => op.op)).toEqual(['place.save', 'gear.put']);
  });

  it('says so when only the list of those without a place could not be read', async () => {
    const answer = backend.rpc.getMockImplementation();
    let isBroken = true;
    backend.rpc.mockImplementation(async (method, params) => {
      if (isBroken && method === 'places.contents' && (params as { tray?: string }).tray) throw new RpcError('internal', 'the disk is full');
      return answer?.(method, params);
    });
    await open();
    expect(rows()).toHaveLength(5);
    expect(byName('[role="alert"]', /Not everything could be read/).textContent).toContain('the disk is full');
    isBroken = false;
    click(button('Try again'));
    await settle();
    await settle();
    expect(document.body.textContent).not.toContain('Not everything could be read');
  });

  it('says that the list could not be read, and reads it again', async () => {
    refuses = new RpcError('unavailable', 'Nocturne does not answer');
    await open();
    await vi.waitFor(() => expect(document.body.textContent).toContain('could not be read'), { timeout: 5000 });
    refuses = null;
    click(button(/try again|retry/i));
    await settle();
    await settle();
    expect(rows()).toHaveLength(5);
  }, 10_000);
});

describe('a save whose answer is late', () => {
  /** The next write of the sheet does as `how` says. */
  const nextWrite = (how: (write: () => Promise<unknown>) => Promise<unknown>) => {
    const answer = backend.rpc.getMockImplementation();
    let isNext = true;
    backend.rpc.mockImplementation(async (method, params) => {
      if (isNext && method === 'places.apply' && !(params as ApplyParams).dry_run) {
        isNext = false;
        return how(async () => answer?.(method, params));
      }
      return answer?.(method, params);
    });
  };

  it('leaves nothing on the sheet when Try again in the message writes it', async () => {
    nextWrite(() => Promise.reject(new RpcError('unavailable', 'Nocturne does not answer')));
    await open();
    type(field(), 'building b');
    press(field(), 'Enter');
    press(field(), 'Enter', { ctrlKey: true });
    await settle();
    await settle();
    expect(button(/^Save/).textContent).toBe('Save 1');
    useToasts.getState().toasts.at(-1)?.action?.onSelect();
    await settle();
    await settle();
    expect(saves()).toHaveLength(2);
    expect(button(/^Save/).textContent).toBe('Save');
  });

  it('leaves nothing waiting when the page was left before the answer came', async () => {
    let arrive: () => void = () => undefined;
    nextWrite((write) => new Promise((done) => (arrive = () => done(write()))));
    await open();
    type(box().querySelectorAll('input')[0] as HTMLInputElement, 'ATTIC-B');
    press(box().querySelectorAll('input')[0] as HTMLInputElement, 'Enter', { ctrlKey: true });
    click(byName('button', 'Add', box()));
    press(field(), 'Enter', { ctrlKey: true });
    await settle();
    await settle();
    unmount();
    // Opened again while it is still on its way: it waits there.
    await open();
    expect(button(/^Save/).textContent).toBe('Save 1');
    arrive();
    await settle();
    await settle();
    expect(button(/^Save/).textContent).toBe('Save');
    expect(localStorage.length).toBe(0);
  });
});

describe('what was chosen and not saved', () => {
  it('is one sheet for all windows: what was saved next door does not wait here any more', async () => {
    await open();
    type(field(), 'building b');
    press(field(), 'Enter');
    const key = localStorage.key(0) ?? '';
    const before = localStorage.getItem(key);
    const nextDoor = (oldValue: string | null, newValue: string | null) =>
      act(() => void window.dispatchEvent(new StorageEvent('storage', { key, oldValue, newValue })));
    nextDoor(before, null);
    expect(button(/^Save/).textContent).toBe('Save');
    // And what is chosen there is seen here, unless something else was chosen here.
    nextDoor(null, before);
    expect(placeText('SW-01')).toBe('HQ / Building B');
    press(field(), 'Enter');
    expect(button(/^Save/).textContent).toBe('Save 2');
    nextDoor(before, null);
    expect(button(/^Save/).textContent).toBe('Save 2');
  });

  it('is thrown away at once where it is little, and Ctrl+Z brings it back', async () => {
    await open();
    type(field(), 'building b');
    press(field(), 'Enter');
    click(button('Throw away'));
    await settle();
    expect(button(/^Save/).textContent).toBe('Save');
    press(document.body, 'z', { ctrlKey: true });
    expect(placeText('SW-01')).toBe('HQ / Building B');
  });

  it('is seen, whichever things are asked for: nothing is saved that stands in no row', async () => {
    await open('/places/set?show=all');
    expect(field().getAttribute('aria-label')).toBe('Place of CAM-1');
    type(field(), 'building b');
    press(field(), 'Enter');
    click(button('Switches'));
    await settle();
    expect(button(/^Save/).textContent).toBe('Save 1');
    expect(placeText('CAM-1')).toBe('HQ / Building B');
  });

  it('is there again when the page is opened again, and says so', async () => {
    await open();
    type(field(), 'building b');
    press(field(), 'Enter');
    unmount();
    await open();
    expect(placeText('SW-01')).toBe('HQ / Building B');
    expect(byName('[role="region"]', 'Save').textContent).toMatch(/1 change not saved yet, left here/);
  });

  it('is saved without a thing that was removed in the meantime, and says so', async () => {
    await open();
    type(field(), 'building b');
    press(field(), 'Enter');
    press(field(), 'Enter');
    unmount();
    without = without.filter((thing) => thing.ref !== 'gear:dev:1');
    judge = (op) => ('ref' in op && op.ref === 'gear:dev:1' ? [{ level: 'stop', code: 'not_found', text: 'It is gone.' }] : []);
    await open();
    await checked();
    const bar = byName('[role="region"]', 'Save');
    expect(bar.textContent).toContain('1 change not saved yet');
    expect(bar.textContent).toContain('1 thing that waited here is not in the list any more');
    expect(bar.textContent).not.toContain('red mark');
    click(button(/^Save/));
    await settle();
    expect(saves()[0]?.ops).toEqual([{ op: 'gear.put', ref: 'gear:dev:2', place: 'place:b' }]);
  });

  it('comes back on the sheet when the step is taken back', async () => {
    await open();
    type(field(), 'building b');
    press(field(), 'Enter');
    press(field(), 'Enter');
    click(button(/^Save/));
    await settle();
    expect(button(/^Save/).textContent).toBe('Save');
    useToasts.getState().toasts.at(-1)?.action?.onSelect();
    await settle();
    await settle();
    expect(button(/^Save/).textContent).toBe('Save 2');
    expect(placeText('SW-01')).toBe('HQ / Building B');
  });
});

describe('which rows there are', () => {
  it('marks what nobody is to touch', async () => {
    without = things(2).map((one) => ({ ...one, keep_off: one.name === 'SW-02' }));
    await open();
    expect([...document.querySelectorAll('[title="Do not touch"]')].map((mark) => mark.closest('[role="row"]')?.textContent)).toEqual([
      expect.stringContaining('SW-02'),
    ]);
  });

  it('counts nothing as missing that has no place, and leaves out what is of a lab', async () => {
    nowhere = [{ ...(things(1)[0] as ThingRow), ref: 'gear:dev:77', device_id: '77', name: 'SW-VIRTUAL' }];
    devices = [{ id: '5', name: 'SW-05', address: '', site: '', lab: { lab_id: 'demo', node: 'R1' }, state: {} as DeviceRow['state'] }];
    await open('/places/set?only=no');
    expect(document.body.textContent).toContain('4 of 5 have no place yet');
    expect(placeText('SW-VIRTUAL')).toBe('No place (virtual)');
    expect(rows().some((row) => row.textContent?.includes('SW-05'))).toBe(false);
  });

  it('asks for no place of what is out of service', async () => {
    without = without.map((row) => (row.name === 'SW-02' ? { ...row, standing: 'retired' } : row));
    await open();
    expect(document.body.textContent).toContain('4 of 4 have no place yet');
    expect(rows().some((row) => row.textContent?.includes('SW-02'))).toBe(false);
  });

  it('lists switches first and everything on request, and counts what is left', async () => {
    await open();
    expect(rows()).toHaveLength(5);
    expect(document.body.textContent).toContain('5 of 5 have no place yet');
    click(button('Everything'));
    expect(rows()).toHaveLength(6);
  });

  it('writes the names that stand in Site, each once', async () => {
    devices = Array.from({ length: 5 }, (_, at) => ({
      id: String(at + 1),
      name: `SW-0${at + 1}`,
      address: '',
      site: SITES[at % 3],
      state: {} as DeviceRow['state'],
    }));
    await open();
    click(button('Use the 2 names in Site for 3'));
    expect([placeText('SW-01'), placeText('SW-03'), placeText('SW-04')]).toEqual([
      'HQ / Building B',
      'HQ / Library',
      'HQ / Building B',
    ]);
  });

  it('says what to do next where every switch has a place, and where there is none at all', async () => {
    without = [];
    within = things(1).map((thing) => ({
      ...thing,
      place: { id: 'b', ref: 'place:b', name: 'Building B', kind: 'building' },
      basis: { mark: 'written', at: 1, by: 'you', how: 'typed' },
    }));
    await open();
    expect(document.body.textContent).toContain('Every switch has a place');
    unmount();
    within = [];
    await open();
    expect(document.body.textContent).toContain('No switches yet');
    expect(button(/^(Find|Add) devices$/)).toBeTruthy();
    expect(button('Write one down')).toBeTruthy();
  });
});
