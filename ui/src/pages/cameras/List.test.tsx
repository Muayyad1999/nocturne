// @vitest-environment happy-dom
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import type { CameraAdded, ImportRead } from '@/api/types/cameras/add';
import type { CameraList } from '@/api/types/cameras/list';
import { rowOf, whereOf } from './testing';
import { addressNow, button, mount, press, settled, text, type, unmount } from './mounted';

const engine = vi.hoisted(() => ({
  answers: new Map<string, (params: never) => unknown>(),
  calls: [] as { method: string; params: unknown }[],
}));

vi.mock('@/api/client', () => ({
  rpc: async (method: string, params?: unknown) => {
    engine.calls.push({ method, params });
    const answer = engine.answers.get(method);
    if (!answer) throw new Error(`nobody answers ${method}`);
    return answer(params as never);
  },
  subscribe: () => () => undefined,
}));

const { default: CameraListPage } = await import('./list');

const asked = (method: string) => engine.calls.filter((call) => call.method === method);

const ROWS = [
  rowOf('Gate', { number: 14, address: '192.0.2.14' }),
  rowOf('Roof', {
    where: whereOf({
      line: 'on SW-CORE Gi1/0/8 with 8 others',
      word: 'behind',
      building: undefined,
      switch: { device_id: 'core', name: 'SW-CORE', port: 'Gi1/0/8' },
      offers: [{ label: 'Name what is there', does: { go: '/cameras?box=core&port=Gi1%2F0%2F8' } }],
    }),
  }),
];

function listOf(rows = ROWS): CameraList {
  return {
    rows,
    total: rows.length,
    reading: { read: 1, of: 2, oldest_at: 1, not_read: [{ device_id: 'x', name: 'SW-X', why: 'no login' }] },
    coverage: {
      total: ROWS.length,
      placed: 1,
      exact: 1,
      head: '1 of 2 cameras have a building.',
      text: '1 of 2 cameras have a building; 1 stands on its own port.',
      groups: [
        { group: 'exact', count: 1, text: '1 stands on its own port' },
        {
          group: 'behind',
          count: 1,
          text: '1 is behind SW-CORE Gi1/0/8, which nobody has named yet',
          fix: [{ label: 'Name it', does: { go: '/cameras?box=core&port=Gi1%2F0%2F8' } }],
        },
      ],
    },
    facets: {
      places: [
        { value: 'Building B', count: 1 },
        { value: '', count: 1 },
      ],
      on: [
        { device_id: 'sw-b2', name: 'SW-B2', building: 'Building B', what: 'switch', count: 1 },
        { device_id: 'core', name: 'SW-CORE', building: '', what: 'switch', count: 1 },
      ],
      kinds: [{ value: 'camera', count: ROWS.length }],
      words: [],
      states: [],
      makers: [],
      tags: [],
    },
  };
}

beforeEach(() => {
  engine.calls.length = 0;
  engine.answers = new Map<string, (params: never) => unknown>([
    ['app.methods', () => ['cameras.list', 'cameras.save', 'cameras.add', 'cameras.switches']],
    ['cameras.list', () => listOf()],
    ['cameras.switches', () => []],
    ['credentials.list', () => []],
  ]);
});
afterEach(unmount);

it('each count is a filter and what makes it smaller stands beside it', async () => {
  await mount(<CameraListPage />);
  expect(text()).toContain('1 of 2 cameras have a building');
  // How much was looked at, and who could not be asked.
  expect(text()).toContain('1 of 2 switches read');
  expect(button('1 could not be asked')).toBeTruthy();
  await press('1 is behind SW-CORE');
  expect(addressNow()).toBe('/cameras?group=behind');
  expect(asked('cameras.list').at(-1)?.params).toMatchObject({ group: 'behind' });
});

it('a small switch is one press in the row that offers it, and in no other', async () => {
  const offers = [
    { label: 'Plugged in directly', does: { method: 'cameras.save', params: { rows: [] } } },
    {
      label: 'A small switch stands between: name it',
      does: { go: '/cameras?box=sw-b2&port=Gi1%2F0%2F7' },
      beside: 'Small switch',
    },
  ];
  const line = 'SW-B2 Gi1/0/7, alone there · Building B';
  const other = [{ label: 'Find its port', does: { go: '/cameras?box=attic' } }];
  const yard = rowOf('Yard', { where: whereOf({ offers: other }) });
  const gate = rowOf('Gate', { where: whereOf({ exact: false, line, under: 'Gi1/0/7, alone there', offers }) });
  engine.answers.set('cameras.list', () => listOf([gate, yard]));
  await mount(<CameraListPage />, '/cameras?place=Building+B');
  // The heading above it has the switch and the building.
  const cell = document.querySelector('[title="SW-B2 Gi1/0/7, alone there · Building B"]');
  expect(cell?.textContent).toBe('~Gi1/0/7, alone there');
  // One that says for which camera it is; every other offer waits behind the line.
  const all = [...document.querySelectorAll<HTMLElement>('table button')].filter((one) =>
    /, (Gate|Yard)$/.test(one.getAttribute('aria-label') ?? ''),
  );
  expect(all.map((one) => [one.getAttribute('aria-label'), one.textContent])).toEqual([
    ['A small switch stands between: name it, Gate', 'Small switch'],
  ]);
  expect(all[0]?.tabIndex).toBe(0);
  await press('A small switch stands between: name it, Gate');
  expect(addressNow()).toBe('/cameras?place=Building+B&box=sw-b2&port=Gi1%2F0%2F7');
});

it('nothing found is not the same as nothing there, and a failure is neither', async () => {
  engine.answers.set('cameras.list', () => ({ ...listOf([]), total: 0 }));
  await mount(<CameraListPage />, '/cameras?q=nobody');
  expect(text()).toContain('None fits');
  expect(text()).not.toContain('First steps');
  unmount();

  const empty = listOf([]);
  empty.facets!.kinds = [];
  engine.answers.set('cameras.list', () => empty);
  await mount(<CameraListPage />);
  expect(text()).toContain('Your switches');
  expect(text()).not.toContain('None fits');
  unmount();

  engine.answers.set('cameras.list', () => Promise.reject(new Error('the database is gone')));
  await mount(<CameraListPage />);
  expect(text()).toContain('The cameras could not be read');
  expect(text()).toContain('the database is gone');
});

it('every page of a long list is asked for', async () => {
  const many = Array.from({ length: 1_500 }, (_, index) => rowOf(`Camera ${index}`));
  engine.answers.set('cameras.list', ((params: { cursor?: string }) =>
    params.cursor
      ? { rows: many.slice(999), total: 1_500, reading: { read: 0, of: 0 } }
      : { ...listOf(many.slice(0, 1_000)), total: 1_500, next: 'after-1000' }) as never);
  await mount(<CameraListPage />, '/cameras?by=none');
  expect(asked('cameras.list').map((call) => (call.params as { cursor?: string }).cursor)).toEqual([
    undefined,
    'after-1000',
  ]);
  // One of them moved to the second page meanwhile: it is there once.
  await press('1 stands');
  expect(document.querySelector('[aria-rowcount]')?.getAttribute('aria-rowcount')).toBe('1501');
});

it('a list is read, shown as what it would do, and taken in with one press', async () => {
  const read: ImportRead = {
    columns: [
      { heading: 'Name', field: 'name', sure: true },
      { heading: 'Switch', field: 'hangs_on', sure: true },
      { heading: 'Password', field: 'password', sure: true },
    ],
    rows: [
      { row: 2, name: 'Gate', hangs_on: 'SW-B2' },
      { row: 3, name: 'Roof', hangs_on: 'ATTIC-B' },
    ],
    problems: [],
    passwords: 2,
    logins: 'once',
  };
  const outcome: CameraAdded = {
    added: [{ row: 2, name: 'Gate', device_id: 'gate' }],
    joined: [],
    refused: [{ row: 3, name: 'Roof', word: 'here', why: 'Roof is the name of another device' }],
    remarks: [],
    boxes: [{ name: 'ATTIC-B', rows: 1, known: false }],
    logins: 0,
    step: 's1',
  };
  engine.answers.set('cameras.import.read', () => read);
  engine.answers.set('cameras.add', ((params: { dry_run?: boolean }) =>
    params.dry_run ? outcome : { job_id: 'j1' }) as never);
  engine.answers.set('jobs.get', () => ({ id: 'j1', state: 'succeeded', result: outcome }));
  await mount(<CameraListPage />);
  await press('Add cameras');
  await type('The list', 'Name\tSwitch\tPassword\nGate\tSW-B2\tx');
  await settled(400);
  await settled();
  expect(text()).toContain('Roof is the name of another device');
  expect(asked('cameras.add').every((call) => (call.params as { dry_run?: boolean }).dry_run)).toBe(true);

  await press('Add 1 camera');
  const sent = asked('cameras.add').at(-1)?.params;
  // The switch nobody knows is written down; the passwords are not taken,
  // because nobody ticked that they should be.
  expect(sent).toMatchObject({ rows: read.rows, boxes: [{ name: 'ATTIC-B' }], how: 'import' });
  expect(sent).not.toHaveProperty('logins');
  expect(text()).toContain('What became of the list');
  expect(text()).toContain('1 new');
  await press('1 new');
  expect(asked('cameras.list').at(-1)?.params).toMatchObject({ ids: ['gate'] });
});

it('what is selected stays selected behind a filter, and the bar says so', async () => {
  await mount(<CameraListPage />);
  window.dispatchEvent(new KeyboardEvent('keydown', { key: 'a', ctrlKey: true }));
  await settled();
  expect(text()).toContain('2 selected');
  engine.answers.set('cameras.list', () => ({ ...listOf([ROWS[0]!]), total: 1 }));
  await press('1 stands on its own port');
  expect(text()).toContain('1 of them not shown by this filter');
});

it('a name that is already here is said beside its own cell and nothing is lost', async () => {
  const { RpcError } = await import('@/api/errors');
  engine.answers.set('cameras.save', () =>
    Promise.reject(
      new RpcError('conflict', 'Yard is the name of another device', { device_id: 'gate', field: 'name' }),
    ),
  );
  await mount(<CameraListPage />);
  window.dispatchEvent(new KeyboardEvent('keydown', { key: 'a', ctrlKey: true }));
  await settled();
  await press('Name…');
  await type('Name, Gate', 'Yard');
  await press('Save');
  const cell = document.querySelector('[role="alert"]');
  expect(cell?.textContent).toBe('Yard is the name of another device');
  expect(cell?.closest('td')?.querySelector('input')?.value).toBe('Yard');
  expect(asked('cameras.save').at(-1)?.params).toMatchObject({
    rows: [{ device_id: 'gate', rev: 1, set: { name: 'Yard' } }],
  });
});
