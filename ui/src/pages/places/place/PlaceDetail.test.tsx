// @vitest-environment happy-dom
import { QueryClientProvider } from '@tanstack/react-query';
import { act } from 'react';
import { MemoryRouter } from 'react-router';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { RpcError } from '@/api/errors';
import { createQueryClient } from '@/api/queryClient';
import type { ApplyParams } from '@/api/types/places/door';
import type { ThingRow } from '@/api/types/places/tree';
import { useToasts } from '@/design/Toast';
import PlacesScreen from '../index';
import { steps } from '../door/steps';
import { campus, row } from '../shared/testing';
import { byName, click, mount, press, settle, type, unmount } from '../shared/testingDom';

const backend = vi.hoisted(() => ({ rpc: vi.fn<(method: string, params?: unknown) => Promise<unknown>>() }));
vi.mock('@/api/client', () => ({ rpc: backend.rpc, subscribe: () => () => undefined }));
vi.mock('react-router', async (original) => ({
  ...(await original<typeof import('react-router')>()),
  // The route is the address after `/places/`, as the router gives it.
  useParams: () => ({ '*': address.now }),
}));
const address = vi.hoisted(() => ({ now: 'p/b2a' }));

let broken: string | null = null;
let places = campus();
const things: ThingRow[] = [
  {
    ref: 'gear:dev:1',
    device_id: '1',
    kind: 'switch',
    name: 'SW-1',
    place: { ref: 'place:b2a', name: 'Closet 2A' },
    state: { word: 'silent', since: 1_700_000_000_000, why: 'timed out' },
    keep_off: true,
    basis: { mark: 'written', by: 'Sara', at: 1_700_000_000_000 },
  } as unknown as ThingRow,
];

beforeEach(() => {
  localStorage.clear();
  address.now = 'p/b2a';
  broken = null;
  places = campus();
  steps.forget();
  useToasts.setState({ toasts: [], history: [], unread: 0 });
  backend.rpc.mockReset();
  backend.rpc.mockImplementation(async (method, params) => {
    if (method === broken) throw new RpcError('internal', 'the disk is full');
    switch (method) {
      case 'app.methods':
        return ['places.list', 'places.secret.names', 'places.mine', 'settings.get'];
      case 'places.list':
        return { places, without_place: 2, nowhere: 0, rev: 1 };
      case 'places.mine':
        return { favourites: [], recent: [], views: {}, shows: {} };
      case 'settings.get':
        return { fill_site: true, fade_after_days: 365, keep_steps_days: 730, uses: [], fields: [] };
      case 'places.get': {
        const { ref } = params as { ref: string };
        return {
          ref,
          kind: 'place',
          name: 'Closet 2A',
          record: {
            ref,
            kind: 'closet',
            name: 'Closet 2A',
            parent: 'place:b2',
            rev: 3,
            notices: [{ text: 'Old news', until: 1000 }, { text: 'The door sticks' }],
          },
          path: [],
          access: { key: { text: 'K 114', of: { ref: 'place:b', name: 'Building B' } } },
          contacts: [],
          coverage: { devices: 1, asked: 1, states: { silent: 1, unknown: 0, answers: 0, not_asked: 0 } },
        };
      }
      case 'places.contents':
        return { rows: things, total: things.length };
      case 'places.history':
        return { rows: [] };
      case 'places.secret.names':
        return { rows: [{ name: 'Door code', changed_at: 1, by: { id: 'local', name: 'This computer' } }] };
      case 'places.secret.show':
        return { text: 'not-a-real-code', hide_at: Date.now() + 30_000 };
      case 'places.contacts':
        return { rows: [], total: 0 };
      case 'places.apply': {
        const { ops = [] } = params as ApplyParams;
        return {
          step: 5,
          hash: 'h',
          counts: { new: 1, changed: 0, same: 0, stopped: 0 },
          ops: ops.map((_op, i) => ({ i, status: 'new', ref: 'place:new' })),
        };
      }
      default:
        return { rows: [], total: 0 };
    }
  });
});
afterEach(() => {
  unmount();
  vi.useRealTimers();
});

async function open(search = '') {
  mount(
    <QueryClientProvider client={createQueryClient()}>
      <MemoryRouter initialEntries={[`/places/${address.now}${search}`]}>
        <PlacesScreen />
      </MemoryRouter>
    </QueryClientProvider>,
  );
  // The tabs are loaded when they are first opened.
  const isLoading = () =>
    document.querySelector('[role="tree"]') === null ||
    (document.querySelector('[role="tablist"]') !== null && (document.querySelector('[role="tabpanel"]')?.textContent ?? '') === '');
  for (let n = 0; n < 300 && (n < 12 || isLoading()); n++) {
    await settle();
    await new Promise((done) => setTimeout(done, 10));
  }
  for (let n = 0; n < 6; n++) await settle();
}
const shown = () => document.body.textContent ?? '';
const applied = () =>
  backend.rpc.mock.calls.filter(([method]) => method === 'places.apply').map(([, params]) => params as ApplyParams);

describe('a place', () => {
  it('says what one needs at its door, with where it was written when that is above it', async () => {
    await open();
    expect(shown()).toContain('The door sticks');
    expect(shown()).not.toContain('Old news');
    expect(shown()).toContain('K 114');
    expect(byName('[aria-label="At the door"] li', /K 114/).textContent).toContain('of Building B');
  });

  it('puts what is silent first, with its name', async () => {
    await open();
    expect(byName('section[aria-label="Trouble"] li', /SW-1/).textContent).toContain('silent');
  });

  it('marks what nobody is to touch', async () => {
    await open();
    expect(byName('section[aria-label="Trouble"] li', /SW-1/).querySelector('[title="Do not touch"]')).not.toBeNull();
  });

  it('says that it is gone, and not that it is empty, when there is none of this address', async () => {
    address.now = 'p/nobody';
    await open();
    expect(shown()).not.toContain('Nothing is in it yet');
    expect(document.querySelector('article')).toBeNull();
  });

  it('keeps the tree when the page beside it cannot be read, and says why', async () => {
    broken = 'places.contents';
    await open();
    expect(document.querySelector('[role="tree"]')).not.toBeNull();
    expect(shown()).toContain('the disk is full');
    expect(shown()).not.toContain('Nothing is in it yet');
  });
});

describe('how it is, while one looks', () => {
  it('is read again with the tree, and not only when somebody writes', async () => {
    vi.useFakeTimers({ toFake: ['setInterval', 'clearInterval'] });
    await open();
    const asked = () => backend.rpc.mock.calls.filter(([method]) => method === 'places.contents').length;
    const before = asked();
    act(() => void vi.advanceTimersByTime(15_500));
    await settle();
    expect(asked()).toBeGreaterThan(before);
  });
});

describe('a code', () => {
  it('is fetched only when somebody asks, and hides itself after thirty seconds', async () => {
    await open('?tab=about');
    expect(shown()).toContain('Door code');
    expect(backend.rpc.mock.calls.some(([method]) => method === 'places.secret.show')).toBe(false);
    vi.useFakeTimers();
    click(byName('button', 'Show Door code'));
    await act(() => vi.advanceTimersByTimeAsync(10));
    expect(shown()).toContain('not-a-real-code');
    await act(() => vi.advanceTimersByTimeAsync(29_000));
    expect(shown()).toContain('not-a-real-code');
    await act(() => vi.advanceTimersByTimeAsync(2_000));
    expect(shown()).not.toContain('not-a-real-code');
  });

  it('hides itself when the window goes behind another', async () => {
    await open('?tab=about');
    click(byName('button', 'Show Door code'));
    await settle();
    expect(shown()).toContain('not-a-real-code');
    vi.spyOn(document, 'hidden', 'get').mockReturnValue(true);
    document.dispatchEvent(new Event('visibilitychange'));
    await settle();
    expect(shown()).not.toContain('not-a-real-code');
    vi.restoreAllMocks();
  });
});

describe('the tree', () => {
  it('makes five floors of one line, and puts them where the cursor is', async () => {
    address.now = 'p/c';
    await open();
    const tree = document.querySelector<HTMLElement>('[role="tree"]');
    tree?.focus();
    press(tree, 'n');
    await settle();
    const field = document.activeElement as HTMLInputElement;
    type(field, 'Floor [0-4]');
    press(field, 'Enter');
    await settle();
    await settle();
    const ops = applied()[0]?.ops ?? [];
    expect(ops.map((op) => (op as { name?: string }).name)).toEqual(['Floor 0', 'Floor 1', 'Floor 2', 'Floor 3', 'Floor 4']);
    expect(ops.every((op) => (op as { parent?: string }).parent === 'place:c' && (op as { kind?: string }).kind === 'floor')).toBe(true);
  });

  it('leaves the focus with whoever closed the name field by going somewhere else', async () => {
    await open();
    const tree = document.querySelector<HTMLElement>('[role="tree"]');
    tree?.focus();
    press(tree, 'F2');
    await settle();
    expect(document.activeElement?.getAttribute('aria-label')).toBe('Name of Closet 2A');
    const search = byName('input', 'Find a place');
    act(() => search.focus());
    await settle();
    expect(document.querySelector('input[aria-label="Name of Closet 2A"]')).toBeNull();
    expect(document.activeElement).toBe(search);
    // With Escape nobody went anywhere: the tree has the keys again.
    act(() => tree?.focus());
    press(tree, 'F2');
    await settle();
    press(document.activeElement, 'Escape');
    await settle();
    expect(document.activeElement).toBe(tree);
  });

  it('renames what was just made and no other place, when the list with it is late', async () => {
    vi.useFakeTimers({ toFake: ['setInterval', 'clearInterval'] });
    address.now = 'p/c';
    await open();
    const tree = document.querySelector<HTMLElement>('[role="tree"]');
    tree?.focus();
    press(tree, 'n');
    await settle();
    type(document.activeElement as HTMLInputElement, 'Cellar');
    press(document.activeElement, 'Enter');
    for (let n = 0; n < 4; n++) await settle();
    expect(document.activeElement).toBe(tree);
    const renaming = () => document.querySelector('input[aria-label^="Name of"]')?.getAttribute('aria-label');
    for (const key of ['F2', 'e', 'm']) press(tree, key);
    await settle();
    expect(renaming()).toBeUndefined();
    expect(document.querySelector('[role="dialog"]')).toBeNull();
    places = [...campus(), row('new', 'floor', 'Cellar', 'c')];
    act(() => void vi.advanceTimersByTime(15_500));
    for (let n = 0; n < 4; n++) await settle();
    press(tree, 'F2');
    await settle();
    expect(renaming()).toBe('Name of Cellar');
  });

  it('draws only what is in sight of a thousand places', async () => {
    places = [...campus(), ...Array.from({ length: 1000 }, (_, n) => row(`x${n}`, 'building', `House ${n}`))];
    await open();
    expect(document.querySelectorAll('[role="treeitem"]').length).toBeLessThan(200);
  });
});
