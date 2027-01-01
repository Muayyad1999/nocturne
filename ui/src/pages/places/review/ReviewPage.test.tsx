// @vitest-environment happy-dom
import { QueryClientProvider } from '@tanstack/react-query';
import { MemoryRouter } from 'react-router';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { createQueryClient } from '@/api/queryClient';
import type { Finding, SettleParams } from '@/api/types/places/review';
import { useToasts } from '@/design/Toast';
import { Letters } from '../keys/Letters';
import { useDoor } from '../door/useDoor';
import { pagesOf } from '../pages';
import { byName, click, mount, press, settle, type, unmount } from '../shared/testingDom';
import { ReviewPage } from './ReviewPage';
import { nextAfter, wordLabel } from './words';

const backend = vi.hoisted(() => ({ rpc: vi.fn<(method: string, params?: unknown) => Promise<unknown>>() }));
vi.mock('@/api/client', () => ({ rpc: backend.rpc, subscribe: () => () => undefined }));

const finding = (key: string, text: string, more: Partial<Finding> = {}): Finding => ({
  key,
  word: 'site_differs',
  text,
  refs: [{ ref: 'place:b', name: 'Building B' }],
  written: { text: 'Building B' },
  seen: { text: 'Library' },
  since: Date.now() - 86_400_000,
  offers: [{ label: 'Take Library' }],
  ...more,
});
let rows: Finding[] = [];
const settled = () =>
  backend.rpc.mock.calls.filter(([method]) => method === 'review.settle').map(([, params]) => params as SettleParams);

beforeEach(() => {
  rows = [finding('a', 'SW-1 says Library'), finding('b', 'SW-2 says Library'), finding('c', 'SW-3 says Library')];
  useToasts.setState({ toasts: [], history: [], unread: 0 });
  backend.rpc.mockReset();
  backend.rpc.mockImplementation(async (method, params) => {
    if (method === 'app.methods') return ['review.list', 'review.summary', 'review.settle'];
    if (method === 'review.list') return { rows, total: rows.length };
    if (method === 'review.summary') return { findings: rows.length, proposals: 0, words: { site_differs: rows.length } };
    if (method === 'places.mine') return { favourites: [], recent: [], views: {}, shows: {} };
    if (method === 'review.settle') {
      const { keys } = params as SettleParams;
      rows = rows.filter((row) => !keys.includes(row.key));
      return { step: 7, hash: 'h', counts: { new: 0, changed: keys.length, same: 0, stopped: 0 }, ops: [] };
    }
    throw new Error(`nobody answers ${method}`);
  });
});
afterEach(unmount);

const WithLetters = () => <Letters door={useDoor()} />;
async function open() {
  mount(
    <QueryClientProvider client={createQueryClient()}>
      <MemoryRouter initialEntries={['/places/review']}>
        <ReviewPage />
        <WithLetters />
      </MemoryRouter>
    </QueryClientProvider>,
  );
  for (let n = 0; n < 4; n++) await settle();
}
const rowAt = (key: string) => document.querySelector<HTMLElement>(`[data-row="${key}"]`);

describe('Review', () => {
  it('is not offered by a build that cannot say what disagrees', () => {
    expect(pagesOf(['places.list']).map((page) => page.path)).not.toContain('review');
    expect(pagesOf(['places.list', 'review.list']).map((page) => page.path)).toContain('review');
  });

  it('settles one finding after the other with a letter, and the cursor goes on by itself', async () => {
    await open();
    rowAt('a')?.focus();
    press(rowAt('a'), 'a');
    for (let n = 0; n < 4; n++) await settle();
    expect(settled()).toMatchObject([{ keys: ['a'], do: 'take' }]);
    expect(rowAt('a')).toBeNull();
    press(document.body, 'k');
    for (let n = 0; n < 4; n++) await settle();
    expect(settled()[1]).toMatchObject({ keys: ['b'], do: 'keep' });
  });

  it('ignores only with a reason, and not for ever', async () => {
    await open();
    press(rowAt('a'), 'i');
    await settle();
    click(byName('button', 'Ignore'));
    await settle();
    expect(settled()).toEqual([]);
    type(document.querySelector('[role="dialog"] input') as HTMLInputElement, 'It is being moved');
    click(byName('button', 'Ignore'));
    await settle();
    const [sent] = settled();
    expect(sent).toMatchObject({ keys: ['a'], do: 'ignore', why: 'It is being moved' });
    expect(Math.round(((sent?.until ?? 0) - Date.now()) / 86_400_000)).toBe(30);
  });

  it('says that everything agrees only where it read that nothing disagrees', async () => {
    rows = [];
    await open();
    expect(document.body.textContent).toContain('Everything that can be compared agrees');
    unmount();
    backend.rpc.mockRejectedValue(new Error('the store is busy'));
    await open();
    for (let n = 0; n < 4; n++) await settle();
    expect(document.body.textContent).not.toContain('Everything that can be compared agrees');
  });
});

describe('the cursor', () => {
  it('goes to the next that stays, else to the last before it', () => {
    expect(nextAfter(['a', 'b', 'c'], new Set(['a', 'b']), 'a')).toBe('c');
    expect(nextAfter(['a', 'b', 'c'], new Set(['c']), 'c')).toBe('b');
    expect(nextAfter(['a'], new Set(['a']), 'a')).toBeNull();
  });
});

it('reads a word of a later delivery as it stands', () => {
  expect(wordLabel('box_over')).toBe('Box over');
});
