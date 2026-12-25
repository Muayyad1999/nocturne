// @vitest-environment happy-dom
/**
 * A record that somebody else changed or deleted while it was not on the
 * screen. The event that says so was heard by nobody, so opening the record
 * has to read it again, whatever the cache still has.
 */

import { QueryClientProvider, type QueryClient } from '@tanstack/react-query';
import { act, useState, type ReactNode } from 'react';
import { createRoot } from 'react-dom/client';
import { MemoryRouter } from 'react-router';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { RpcError } from '@/api/errors';
import { topicMatches, type AppEvent } from '@/api/events';
import { createQueryClient } from '@/api/queryClient';
import type { Handover, HandoverSaveParams, Note, SavedHandover } from '@/api/types/ops';
import { useRendered } from './data';
import { HandoverChange } from './HandoverChange';
import { NotesTab } from './Notes';

const backend = vi.hoisted(() => ({
  rpc: vi.fn<(method: string, params?: unknown) => Promise<unknown>>(),
  subscriptions: new Set<{ topic: string; handler: (event: AppEvent) => void }>(),
}));

vi.mock('@/api/client', () => ({
  rpc: backend.rpc,
  subscribe: (topic: string, handler: (event: AppEvent) => void) => {
    const subscription = { topic, handler };
    backend.subscriptions.add(subscription);
    return () => backend.subscriptions.delete(subscription);
  },
}));

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const KEY: Note = {
  id: 'n1',
  title: 'The key to gate 2',
  body: 'The guard has it from six in the evening.',
  tags: ['keys'],
  device_ids: [],
  sites: [],
  incident_ids: [],
  links: [],
  author: 'Hasan',
  created_at: 1_798_130_000_000,
  updated_at: 1_798_130_000_000,
};

const HASANS: SavedHandover = {
  id: 'h1',
  period: { since: 1_798_130_000_000, until: 1_798_170_000_000 },
  data: { sheet: { sections: [] } } as unknown as Handover,
  notes: 'Quiet.',
  author: 'Hasan',
  created_at: 1_798_170_000_000,
  updated_at: 1_798_170_000_000,
};

/** The note as the engine has it now; `null` once it is deleted. */
let stored: Note | null;
let handover: SavedHandover;
let queryClient: QueryClient;
const looks = new Set<() => void>();

/** A line of the shift log, as the exported document has it. */
let line: string;

/** Everything the paper said while it was on the screen. */
let said: string[];

/** The export of one handover, which its page holds mounted, shown or not. */
function Paper() {
  const [open, setOpen] = useState(true);
  const made = useRendered('handover.export', open ? { id: 'h1', format: 'markdown' } : null);
  const content = made.data?.content ?? '(being made)';
  if (open && said.at(-1) !== content) said.push(content);
  return <button onClick={() => setOpen(!open)}>{open ? 'Close' : 'Export'}</button>;
}

const settle = (ms = 20) => act(() => new Promise<void>((resolve) => setTimeout(resolve, ms)));

/** A page with one record open, until it is left. */
async function look(what: ReactNode = <NotesTab />): Promise<{ page: HTMLElement; leave: () => void }> {
  const page = document.createElement('div');
  document.body.append(page);
  const root = createRoot(page);
  act(() =>
    root.render(
      <QueryClientProvider client={queryClient}>
        <MemoryRouter initialEntries={['/ops/notes?note=n1']}>{what}</MemoryRouter>
      </QueryClientProvider>,
    ),
  );
  const leave = () => {
    act(() => root.unmount());
    page.remove();
    looks.delete(leave);
  };
  looks.add(leave);
  await settle();
  return { page, leave };
}

const body = (page: HTMLElement) => page.querySelector('textarea');

function type(field: HTMLTextAreaElement | null, words: string): void {
  if (field === null) throw new Error('there is no field to type in');
  // React listens to the setter of the element; it has to go past its own.
  const set = Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, 'value')?.set;
  act(() => {
    set?.call(field, words);
    field.dispatchEvent(new Event('input', { bubbles: true }));
  });
}

beforeEach(() => {
  queryClient = createQueryClient();
  localStorage.clear();
  stored = KEY;
  handover = HASANS;
  line = 'The pump is loud.';
  said = [];
  backend.subscriptions.clear();
  backend.rpc.mockReset().mockImplementation(async (method) => {
    if (method === 'app.methods') return [];
    if (method === 'handover.export') return { content: line };
    if (method === 'handover.get' || method === 'handover.save') return handover;
    if (method === 'notes.list') return { notes: [], next_cursor: null };
    if (stored === null) throw new RpcError('not_found', 'no note n1');
    return stored;
  });
});

afterEach(() => {
  for (const leave of [...looks]) leave();
});

describe('a note that somebody else has as well', () => {
  it('is gone when it was deleted between two looks at it', async () => {
    const before = await look();
    expect(body(before.page)?.value).toBe(KEY.body);
    before.leave();

    stored = null;
    const { page } = await look();
    expect(page.textContent).toContain('That note is not here any more');
    expect(body(page)).toBeNull();
  });

  it('opens with what was written between two looks at it', async () => {
    (await look()).leave();
    stored = { ...KEY, body: 'Ali has it now.', updated_at: KEY.updated_at + 60_000 };
    const { page } = await look();
    expect(body(page)?.value).toBe('Ali has it now.');
  });

  it('changes under the eyes of whoever reads it, and not under the hands of whoever writes', async () => {
    const changed = async (words: string) => {
      stored = { ...KEY, body: words, updated_at: (stored?.updated_at ?? 0) + 1_000 };
      for (const { topic, handler } of [...backend.subscriptions]) {
        if (topicMatches(topic, 'notes.changed')) handler({ topic: 'notes.changed', payload: null, at: 1 });
      }
      await settle(120);
    };
    const { page } = await look();
    await changed('Ali has it now.');
    expect(body(page)?.value).toBe('Ali has it now.');

    type(body(page), 'Ali has it now. He is on the');
    await changed('Omar has it.');
    expect(body(page)?.value).toBe('Ali has it now. He is on the');
  });
});

describe('a handover that somebody else has as well', () => {
  it('is changed from what it says now, not from what it said at the last look', async () => {
    localStorage.setItem('nocturne.ops.author', JSON.stringify('Hasan'));
    const change = <HandoverChange id="h1" onDone={() => undefined} />;
    (await look(change)).leave();
    handover = { ...HASANS, notes: 'Quiet, but for the pump.', updated_at: HASANS.updated_at + 1_000 };

    const { page } = await look(change);
    expect(body(page)?.value).toBe('Quiet, but for the pump.');
    // Saved at once, it goes over the words that were read. The state of the
    // last look would be refused, though nobody changed it since it was opened.
    type(body(page), 'Quiet, but for the pump. It stopped.');
    const save = [...page.querySelectorAll('button')].find((button) => button.textContent === 'Save the change');
    act(() => save?.click());
    await settle();
    const sent = backend.rpc.mock.calls.find(([method]) => method === 'handover.save')?.[1] as HandoverSaveParams;
    expect(sent).toMatchObject({
      id: 'h1',
      seen_at: HASANS.updated_at + 1_000,
      notes: 'Quiet, but for the pump. It stopped.',
    });
  });
});

describe('a document that is asked for again', () => {
  it('has the line that was written since, and is never the one of a moment ago', async () => {
    const { page } = await look(<Paper />);
    expect(said).toEqual(['(being made)', 'The pump is loud.']);
    const press = () => act(() => page.querySelector('button')?.click());
    press();

    line = 'The pump is loud. It stopped at 05:10.';
    said = [];
    press();
    await settle();
    expect(said).toEqual(['(being made)', line]);
  });
});
