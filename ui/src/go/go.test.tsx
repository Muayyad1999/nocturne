// @vitest-environment happy-dom
import { QueryClientProvider } from '@tanstack/react-query';
import { MemoryRouter, Route, Routes } from 'react-router';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { useConnection } from '@/api/connection';
import { createQueryClient } from '@/api/queryClient';
import { act } from 'react';
import { campus } from '@/pages/places/shared/testing';
import { byName, mount, settle, type, unmount } from '@/pages/places/shared/testingDom';
import GoScreen from './index';
import { barOf } from './pages';

const backend = vi.hoisted(() => ({ rpc: vi.fn<(method: string, params?: unknown) => Promise<unknown>>() }));
vi.mock('@/api/client', () => ({ rpc: backend.rpc, subscribe: () => () => undefined }));

const basis = { mark: 'assumed', because: 'a test' };
const closet = { id: 'b2a', ref: 'place:b2a', kind: 'closet', name: 'Closet 2A' };
const things = [
  { ref: 'gear:dev:1', device_id: '1', name: 'SW-B2', kind: 'switch', place: closet, state: { word: 'answers' }, keep_off: false, basis },
  { ref: 'gear:a', name: 'ATTIC-B', kind: 'unmanaged_switch', state: { word: 'silent' }, keep_off: false, basis },
];

beforeEach(() => {
  backend.rpc.mockReset();
  backend.rpc.mockImplementation(async (method, params) => {
    if (method === 'app.methods') return ['places.list', 'places.get', 'places.set', 'places.of', 'locate.host'];
    if (method === 'places.list') return { places: campus(), without_place: 0, nowhere: 0 };
    if (method === 'places.mine') return { favourites: ['place:c'], recent: [], views: {}, shows: {} };
    if (method === 'places.contents') return { rows: things, total: things.length };
    if (method === 'places.of') {
      const { refs = [], macs } = params as { refs?: string[]; macs?: string[] };
      if (macs) return { rows: macs.map((mac) => (mac === '00:1a:2b:3c:4d:5e' ? { mac, ref: 'gear:a' } : { mac })), total: macs.length };
      const on = { ref: 'gear:dev:1', name: 'SW-B2', port: '7', way: 'up', basis };
      return { rows: refs.map((ref) => (ref === 'gear:a' ? { ref, on } : { ref })), total: refs.length };
    }
    if (method === 'devices.list') return [{ id: '1', name: 'SW-B2', address: '10.0.0.2', tags: [], site: '', role: '', state: {} }];
    if (method === 'places.get')
      return {
        ref: 'place:b2a',
        kind: 'place',
        name: 'Closet 2A',
        path: [],
        access: { key: { text: 'K 114', of: { ref: 'place:b', name: 'Building B' } } },
        contacts: [{ ref: 'contact:s', role: 'holder', name: 'Sara', phone: '+49 151 555 01 00' }],
      };
    if (method === 'locate.host' && (params as { query: string }).query.endsWith('66'))
      return { network: null, also_in: [], mac: '00:11:22:33:44:66', locations: [], how: [] };
    if (method === 'locate.host') throw Object.assign(new Error('No table has it.'), { code: 'not_found' });
    throw new Error(`nobody answers ${method}`);
  });
});
afterEach(() => {
  unmount();
  useConnection.setState({ state: 'online' });
});

async function open(at: string) {
  mount(
    <QueryClientProvider client={createQueryClient()}>
      <MemoryRouter initialEntries={[at]}>
        <Routes>
          <Route path="/go/*" element={<GoScreen />} />
        </Routes>
      </MemoryRouter>
    </QueryClientProvider>,
  );
  // Each page is loaded when it is opened.
  await vi.waitFor(async () => {
    await settle();
    if (!document.querySelector('h1')) throw new Error('not there yet');
  }, 5000);
  await calm();
}
async function calm() {
  for (let n = 0; n < 6; n++) await settle();
}
const text = () => document.getElementById('root')?.textContent ?? '';

describe('Nocturne in one hand', () => {
  it('shows in its bar only what this build can do', () => {
    expect(barOf(['places.list']).map((page) => page.bar?.label)).toEqual(['Find']);
  });

  it('leads to Find from an address nobody knows', async () => {
    await open('/go/nonsense');
    expect(byName('h1', 'Find')).toBeTruthy();
    // What was used last stands before the whole tree.
    expect([...document.querySelectorAll('h2')].map((head) => head.textContent)).toEqual(['Used last', 'All places']);
  });

  it('answers in the row: where it is, and what it hangs on', async () => {
    await open('/go/find?q=SW-B2');
    const row = document.querySelector('ul li a');
    expect(row?.getAttribute('href')).toBe('/go/p/b2a');
    expect(row?.textContent).toContain('Closet 2A');
    const field = byName('input', /Find a thing/) as HTMLInputElement;
    type(field, 'attic');
    await calm();
    expect(text()).toContain('Nobody wrote where it is');
    expect(text()).toContain('Hangs on SW-B2 7');
    expect(byName('button', 'Set')).toBeTruthy();
  });

  it('finds a thing by the address somebody wrote down from its label, in any way of writing it', async () => {
    await open('/go/find?q=001A.2B3C.4D5E');
    const [first] = document.querySelectorAll('[aria-label="Found"] li');
    expect(first?.textContent).toContain('ATTIC-B');
    expect(text()).not.toContain('No thing that is written down');
  });

  it('asks the network for an address that is written nowhere, and passes on what it says', async () => {
    await open('/go/find?q=00:11:22:33:44:55');
    expect(text()).toContain('On the network');
    expect(text()).toContain('No table has it.');
    expect(text()).toContain('No thing that is written down has this address.');
  });

  it('does not say of an address no switch knows that it was seen', async () => {
    await open('/go/find?q=00:11:22:33:44:66');
    expect(text()).toContain('No switch that Nocturne reads has it in its table now.');
  });

  it('leads one layer up from a place, and has one large button to call whom it says', async () => {
    await open('/go/p/b2a');
    expect(byName('h1', 'Closet 2A')).toBeTruthy();
    expect(document.title).toBe('Closet 2A · Nocturne');
    expect(byName('a', 'Back to Floor 2').getAttribute('href')).toBe('/go/p/b2');
    expect(byName('a', 'Call Sara').getAttribute('href')).toBe('tel:+491515550100');
    expect(text()).toContain('K 114');
    expect(text()).toContain('of Building B');
  });

  it('claims no more of an address on an access port than that it is there or behind it', async () => {
    const answer = backend.rpc.getMockImplementation();
    const best = { device_id: '1', device: 'SW-B2', interface: 'Gi1/0/12', kind: 'access', macs_on_port: 1, why: 'The only access port with it.' };
    backend.rpc.mockImplementation(async (method, params) =>
      method === 'locate.host' ? { network: null, also_in: [], mac: '00:11:22:33:44:77', locations: [best], best: 0, how: [] } : answer?.(method, params),
    );
    await open('/go/find?q=00:11:22:33:44:77');
    expect(text()).toContain('SW-B2 Gi1/0/12, or behind it');
  });

  it('marks in a list only what somebody has to see to, and says the rest in words on the page of the place', async () => {
    const answer = backend.rpc.getMockImplementation();
    const state = (word: string, n: number) => ({ ref: `gear:${word}${n}`, name: `${word}-${n}`, kind: 'switch', place: closet, state: { word }, keep_off: false, basis });
    backend.rpc.mockImplementation(async (method, params) => {
      if (method === 'places.list') return { places: campus().map((row) => (row.id === 'c1a' ? { ...row, worst: 'unknown' } : row)), without_place: 0, nowhere: 0 };
      if (method === 'places.contents') {
        const rows = [state('unknown', 1), state('unknown', 2), state('not_asked', 1), state('answers', 1)];
        return { rows, total: rows.length };
      }
      return answer?.(method, params);
    });
    await open('/go/find?q=Closet');
    const found = [...document.querySelectorAll('[aria-label="Found"] li')];
    expect(found.some((one) => one.textContent?.includes('Closet 1'))).toBe(true);
    const marked = found.filter((one) => one.querySelector('[role="img"], [aria-label]'));
    expect(marked.map((one) => one.textContent)).toEqual([expect.stringContaining('Closet 2A')]);
    expect(text()).not.toContain('not known');
    unmount();
    await open('/go/p/b2a');
    expect(text()).toContain('2 things in it: not known whether they answer.');
    expect(text()).toContain('1 thing in it is not asked whether it answers.');
  });

  it('says so when a place is gone', async () => {
    await open('/go/p/nobody');
    expect(text()).toContain('This place is gone');
  });

  it('says that what it shows is old while there is no connection', async () => {
    await open('/go/find');
    expect(text()).not.toContain('No connection');
    act(() => useConnection.setState({ state: 'offline' }));
    expect(text()).toContain('No connection to Nocturne. What stands here is from before.');
  });
});
