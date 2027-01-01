// @vitest-environment happy-dom
import { QueryClientProvider } from '@tanstack/react-query';
import { act, useState } from 'react';
import { MemoryRouter } from 'react-router';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { INVALIDATION_WINDOW_MS } from '@/api/hooks';
import { createQueryClient } from '@/api/queryClient';
import type { ImportResult } from '@/api/types/core';
import type { ApplyParams } from '@/api/types/places/door';
import type { OfRow } from '@/api/types/places/tree';
import { KeyValue } from '@/design/KeyValue';
import { Table } from '@/design/Table';
import { useToasts } from '@/design/Toast';
import { Questions } from '../door/Questions';
import { placesOf } from '../shared/places';
import { campus } from '../shared/testing';
import { byName, click, mount, press, settle, type, unmount } from '../shared/testingDom';
import { usePlaceColumns } from './columns';
import { FoundPlace } from './FoundPlace';
import { PlaceMany } from './PlaceMany';
import { importOps, useImportPlaces } from './useImportPlaces';
import { type PlaceField, usePlaceField } from './usePlaceField';
import { type Located, useWhereItem } from './Where';
import { onTitle, whereText } from './words';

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

const basis = { mark: 'written', by: 'Sara', at: 1_700_000_000_000, how: 'typed' } as const;
const PATH = [
  { id: 'hq', ref: 'place:hq', kind: 'site', name: 'HQ' },
  { id: 'b', ref: 'place:b', kind: 'building', name: 'Building B' },
  { id: 'b2a', ref: 'place:b2a', kind: 'closet', name: 'Closet 2A' },
] as const;
const inCloset = (id: string, more: Partial<OfRow> = {}): OfRow => ({
  device_id: id,
  place: { id: 'b2a', ref: 'place:b2a', path: [...PATH], sure: true, basis, from: 'written' },
  ...more,
});
const core = { ref: 'gear:dev:core', name: 'SW-CORE', port: 'Gi1/0/5', way: 'up', basis } as const;

const PLACES = ['places.list', 'places.of', 'places.set', 'places.apply'];
let methods: string[];
let of: OfRow[];
const asked = <T,>(method: string) => backend.rpc.mock.calls.filter(([name]) => name === method).map(([, params]) => params as T);

beforeEach(() => {
  methods = PLACES;
  of = [];
  useToasts.setState({ toasts: [], history: [], unread: 0 });
  backend.rpc.mockReset();
  backend.rpc.mockImplementation(async (method, params) => {
    if (method === 'app.methods') return methods;
    if (!methods.includes(method) && method.startsWith('places.') && method !== 'places.mine') throw new Error(`${method} is not there`);
    if (method === 'places.list') return { places: campus(), without_place: 0, nowhere: 0 };
    if (method === 'places.mine') return { favourites: [], recent: [], views: {}, shows: {} };
    if (method === 'places.of') {
      const { device_ids: ids } = params as { device_ids: string[] };
      return { rows: ids.map((id) => of.find((row) => row.device_id === id) ?? { device_id: id }), total: ids.length };
    }
    if (method === 'places.set' || method === 'places.apply')
      return { step: 7, hash: 'h', counts: { new: 0, changed: 1, same: 0, stopped: 0 }, ops: [] };
    throw new Error(`nobody answers ${method}`);
  });
});
afterEach(unmount);

async function show(node: React.ReactNode) {
  mount(
    <QueryClientProvider client={createQueryClient()}>
      <MemoryRouter>
        {node}
        <Questions />
      </MemoryRouter>
    </QueryClientProvider>,
  );
  await calm();
}
async function calm() {
  for (let n = 0; n < 6; n++) await settle();
}
const text = () => document.getElementById('root')?.textContent ?? '';

describe('where something is, in words', () => {
  it('begins with the building: nobody asks for the campus it is on', () => {
    expect(whereText(inCloset('1', { at: 'U41' }))).toBe('Building B, Closet 2A, U41');
    expect(whereText({ device_id: '1' })).toBe('');
    expect(whereText({ device_id: '1', nowhere: 'virtual' })).toBe('virtual');
  });

  it('does not claim which of two hangs on the other where nothing says it', () => {
    expect(onTitle(core)).toContain('It hangs on');
    expect(onTitle({ ...core, way: 'either' })).toContain('Nothing says which of the two');
    expect(onTitle({ ...core, more: 2 })).toContain('2 others');
  });
});

function WhereLine({ device }: { device: Located }) {
  return <KeyValue items={useWhereItem(device)} />;
}

describe('the line Where of a device', () => {
  const device = { id: '1', name: 'SW-B2' };

  it('says place, unit and what it hangs on, each with its way there', async () => {
    of = [inCloset('1', { at: 'U41', on: core })];
    await show(<WhereLine device={device} />);
    expect(text()).toContain('Building B / Closet 2A, U41');
    expect(text()).toContain('hangs on SW-CORE Gi1/0/5');
    const links = [...document.querySelectorAll('a')].map((link) => link.getAttribute('href'));
    expect(links).toEqual(['/places/p/b2a', '/devices/core']);
  });

  it('says that no place is set, and sets one', async () => {
    await show(<WhereLine device={device} />);
    expect(text()).toContain('Place not set');
    click(byName('button', 'Set the place'));
    await calm();
    const field = byName('input[role=combobox]', /.*/) as HTMLInputElement;
    type(field, 'Closet 2A');
    press(field, 'Enter');
    press(field, 'Enter');
    await calm();
    expect(asked('places.set')).toEqual([expect.objectContaining({ things: ['gear:dev:1'], to: 'place:b2a' })]);
  });

  it('is not there in a build without places, nor for a simulated device, which stands nowhere', async () => {
    methods = [];
    await show(<WhereLine device={device} />);
    expect(text()).toBe('');
    unmount();
    methods = PLACES;
    await show(<WhereLine device={{ ...device, lab: { lab_id: 'demo' } }} />);
    expect(text()).toBe('');
  });
});

function Columns({ devices }: { devices: Located[] }) {
  const columns = usePlaceColumns(devices);
  return (
    <Table
      aria-label="Devices"
      columns={[{ id: 'name', header: 'Name', cell: (row: Located) => row.name }, ...columns]}
      rows={devices}
      rowKey={(row) => row.id}
      empty="none"
    />
  );
}
const cells = () => [...document.querySelectorAll('tbody tr')].map((row) => [...row.querySelectorAll('td')].map((cell) => cell.textContent));

describe('the columns Place and Hangs on', () => {
  const devices = ['1', '2', '3'].map((id) => ({ id, name: `SW-${id}` }));

  it('tell a place that is not written from one that was not read', async () => {
    of = [inCloset('1', { on: { ...core, port: 'GigabitEthernet1/0/5' } }), { device_id: '2', nowhere: 'cloud' }];
    await show(<Columns devices={devices} />);
    expect(cells()).toEqual([
      ['SW-1', 'Building B / Closet 2A', 'SW-CORE Gi1/0/5'],
      ['SW-2', 'in the cloud', '—'],
      ['SW-3', '—', '—'],
    ]);
    unmount();
    const answer = backend.rpc.getMockImplementation();
    backend.rpc.mockImplementation(async (method, params) => {
      if (method === 'places.of') throw new Error('the engine is busy');
      return answer?.(method, params);
    });
    await show(<Columns devices={devices} />);
    expect(cells()[0]).toEqual(['SW-1', 'not read', 'not read']);
  });

  it('call the switch something hangs on as it is called now', async () => {
    of = [{ device_id: '1', on: core }];
    await show(<Columns devices={devices} />);
    of = [{ device_id: '1', on: { ...core, name: 'CORE-NEW' } }];
    // It was renamed in the inventory; nothing of the places changed.
    act(() => backend.handlers.get('devices.changed')?.forEach((handler) => handler({ payload: { ids: ['core'] } })));
    await calm();
    // What comes together is asked for once, after a moment.
    await act(() => new Promise((done) => setTimeout(done, INVALIDATION_WINDOW_MS + 20)));
    await calm();
    expect(cells()[0]?.[2]).toBe('CORE-NEW Gi1/0/5');
  });

  it('say of a device that has just come that it is being read, not that it has no place', async () => {
    of = [inCloset('1')];
    let more = () => {};
    function Growing() {
      const [count, setCount] = useState(1);
      more = () => setCount(2);
      return <Columns devices={devices.slice(0, count)} />;
    }
    await show(<Growing />);
    backend.rpc.mockImplementation(() => new Promise(() => {}));
    act(() => more());
    await settle();
    expect(cells()).toEqual([
      ['SW-1', 'Building B / Closet 2A', '—'],
      ['SW-2', '…', '…'],
    ]);
  });

  it('are not there in a build without places', async () => {
    methods = [];
    await show(<Columns devices={devices} />);
    expect(cells()[0]).toEqual(['SW-1']);
  });
});

describe('Place… for the selection in Devices', () => {
  it('leaves simulated devices out and says so: a lab never goes into a real building', async () => {
    await show(<PlaceMany devices={[{ id: '1', name: 'SW-1' }, { id: '2', name: 'R1', lab: { lab_id: 'demo' } }]} />);
    click(byName('button', 'Place…'));
    await calm();
    expect(useToasts.getState().toasts[0]?.title).toBe('1 of them are of a lab');
    const field = byName('input[role=combobox]', /.*/) as HTMLInputElement;
    type(field, 'Building C');
    press(field, 'Enter');
    press(field, 'Enter');
    await calm();
    expect(asked('places.set')).toEqual([expect.objectContaining({ things: ['gear:dev:1'], to: 'place:c' })]);
  });
});

let form: PlaceField;
function Form({ device }: { device?: Located | null }) {
  form = usePlaceField({ device });
  return form.field;
}

describe('Place as a field of another form', () => {
  const choose = (name: string) => {
    const field = byName('input[role=combobox]', /.*/) as HTMLInputElement;
    type(field, name);
    press(field, 'Enter');
  };

  it('puts a device that was just added into its place, and a new building is made with it', async () => {
    await show(<Form device={null} />);
    choose('Building D');
    let done = false;
    await act(async () => {
      done = await form.put([{ id: '9', name: 'SW-9' }]);
    });
    expect(done).toBe(true);
    const [params] = asked<ApplyParams>('places.apply');
    expect(params?.ops).toEqual([
      expect.objectContaining({ op: 'place.save', name: 'Building D', kind: 'building' }),
      { op: 'gear.put', ref: 'gear:dev:9', place: 'tmp:new1' },
    ]);
  });

  it('writes nothing where nobody touched it', async () => {
    of = [inCloset('1')];
    await show(<Form device={{ id: '1', name: 'SW-1' }} />);
    expect((byName('input[role=combobox]', /.*/) as HTMLInputElement).value).toContain('Closet 2A');
    expect(form.isChanged).toBe(false);
    await act(async () => void (await form.put([{ id: '1', name: 'SW-1' }])));
    expect(asked('places.set')).toEqual([]);
    expect(asked('places.apply')).toEqual([]);
  });

  it('takes a device out of its place when the field is emptied', async () => {
    of = [inCloset('1')];
    await show(<Form device={{ id: '1', name: 'SW-1' }} />);
    click(byName('button', 'Clear the place'));
    await act(async () => void (await form.put([{ id: '1', name: 'SW-1' }])));
    expect(asked<ApplyParams>('places.apply')[0]?.ops).toEqual([{ op: 'gear.save', ref: 'gear:dev:1', place: null }]);
  });

  it('takes back that a device needs no place, which is not the same as having one', async () => {
    of = [{ device_id: '1', nowhere: 'virtual' }];
    await show(<Form device={{ id: '1', name: 'VM-1' }} />);
    click(byName('button', 'Clear the place'));
    await act(async () => void (await form.put([{ id: '1', name: 'VM-1' }])));
    expect(asked<ApplyParams>('places.apply')[0]?.ops).toEqual([{ op: 'gear.save', ref: 'gear:dev:1', nowhere: null }]);
  });

  it('is not offered for a simulated device', async () => {
    await show(<Form device={{ id: '1', name: 'R1', lab: { lab_id: 'demo' } }} />);
    expect(document.querySelector('input')).toBeNull();
  });
});

describe('the places of a device import', () => {
  const places = placesOf({ places: campus() });

  it('make one new building once, however its name is written in the rows', () => {
    const { ops, placed, unclear } = importOps(
      [
        { device_id: '1', name: 'SW-1', place: 'Building D' },
        { device_id: '2', name: 'SW-2', place: 'building  d' },
        { device_id: '3', name: 'SW-3', place: 'Building B / Floor 2 / Closet 2A' },
      ],
      places,
    );
    expect(ops.filter((op) => op.op === 'place.save')).toHaveLength(1);
    expect(ops.slice(1)).toEqual([
      { op: 'gear.put', ref: 'gear:dev:1', place: 'tmp:new1' },
      { op: 'gear.put', ref: 'gear:dev:2', place: 'tmp:new1' },
      { op: 'gear.put', ref: 'gear:dev:3', place: 'place:b2a' },
    ]);
    expect([placed, unclear]).toEqual([['SW-1', 'SW-2', 'SW-3'], []]);
  });

  it('are shown before and written after it, and what is not clear is said and left', async () => {
    const rows = [
      { input: { name: 'SW-1' }, place: 'Building B', status: 'new' as const },
      { input: { name: 'SW-2' }, place: 'Building D', status: 'new' as const },
      { input: { name: 'SW-3' }, status: 'new' as const },
    ];
    let hook: ReturnType<typeof useImportPlaces<(typeof rows)[number]>> | undefined;
    function Preview() {
      hook = useImportPlaces(rows);
      return <Table aria-label="Rows" columns={hook.columns} rows={rows} rowKey={(row) => row.input.name} empty="none" />;
    }
    await show(<Preview />);
    expect(cells()).toEqual([['HQ / Building B'], ['HQ / Building D (new)'], ['—']]);
    expect(hook?.note).toBe('Makes 1 place: HQ / Building D.');
    const result: ImportResult = { created: 2, updated: 0, skipped: [], places: [{ device_id: '1', name: 'SW-1', place: 'Building B' }, { device_id: '2', name: 'SW-2', place: 'Building D' }] };
    await act(async () => void (await hook?.put(result)));
    expect(asked('places.apply')).toHaveLength(1);
  });
});

describe('what a device import says of places beforehand', () => {
  type Row = Parameters<typeof useImportPlaces>[0] extends readonly (infer R)[] | undefined ? R : never;
  let hook: ReturnType<typeof useImportPlaces>;
  function Preview({ rows, updates }: { rows: Row[]; updates?: boolean }) {
    hook = useImportPlaces(rows, updates);
    return <Table aria-label="Rows" columns={hook.columns} rows={rows} rowKey={(row) => row.input.name ?? ''} empty="none" />;
  }
  const row = (name: string, place: string, more: Partial<Row> = {}): Row => ({ input: { name }, place, status: 'new', ...more }) as Row;

  it('is that a simulated device gets none, and that nothing is made for it', async () => {
    await show(<Preview rows={[row('R1', 'Building D', { status: 'update', lab: true }), row('SW-1', 'Building B')]} />);
    expect(cells()).toEqual([['none: simulated'], ['HQ / Building B']]);
    expect(hook.note).toBe('1 device of the list is simulated and gets no place.');
  });

  it('counts nothing of devices that stay as they are', async () => {
    const rows = [row('SW-1', 'Building D', { status: 'update' })];
    await show(<Preview rows={rows} updates={false} />);
    expect(cells()).toEqual([['Building D']]);
    expect(hook.note).toBeNull();
    await show(<Preview rows={rows} updates />);
    expect(hook.note).toBe('Makes 1 place: HQ / Building D.');
  });

  it('names the one device that was placed, and not one of which nobody can tell the place', async () => {
    await show(<Preview rows={[row('SW-2', 'Building C')]} />);
    const unclear = importOps([{ device_id: '1', name: 'SW-1', place: '' }, { device_id: '2', name: 'SW-2', place: 'Building C' }], placesOf({ places: campus() }));
    expect(unclear.placed).toEqual(['SW-2']);
    await act(
      async () =>
        void (await hook.put({ created: 2, updated: 0, skipped: [], places: [{ device_id: '1', name: 'SW-1', place: '' }, { device_id: '2', name: 'SW-2', place: 'Building C' }] })),
    );
    expect(useToasts.getState().toasts.map((toast) => toast.title)).toEqual(['SW-2 is in Building C']);
  });
});

describe('the building of what was found on a port', () => {
  const port = { device_id: '1', device: 'SW-B2', macs_on_port: 1 };

  it('speaks of the switch, and warns where a small switch may be behind the port', async () => {
    of = [inCloset('1')];
    await show(<FoundPlace query="00:11:22:33:44:55" port={port} />);
    expect(text()).toContain('SW-B2 is in Building B / Closet 2A');
    expect(text()).toContain('on this port or behind it: a switch without management in between is not seen');
    unmount();
    await show(<FoundPlace query="00:11:22:33:44:55" port={{ ...port, macs_on_port: 5 }} />);
    expect(text()).toContain('5 addresses are on this port');
  });

  it('says that nobody wrote where the switch is, instead of nothing', async () => {
    await show(<FoundPlace query="x" port={port} />);
    expect(text()).toContain('Nobody wrote where SW-B2 is');
  });

  it('takes the place of the thing itself from the build that can say it', async () => {
    of = [inCloset('1')];
    methods = [...PLACES, 'places.where'];
    const answer = backend.rpc.getMockImplementation();
    backend.rpc.mockImplementation(async (method, params) =>
      method === 'places.where'
        ? { at: 1, rows: [{ word: 'box', text: 'On ATTIC-B', place: { id: 'c', path: [{ id: 'c', ref: 'place:c', kind: 'building', name: 'Building C' }], sure: false, basis } }] }
        : answer?.(method, params),
    );
    await show(<FoundPlace query="x" port={port} />);
    expect(text()).toContain('Building C');
    expect(text()).toContain('probably');
    expect(text()).not.toContain('Building B');
  });

  it('says nothing of a port of a lab: it is in no building', async () => {
    of = [inCloset('1')];
    await show(<FoundPlace query="x" port={port} isLab />);
    expect(text()).toBe('');
  });
});
