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
import { HandoverReader } from './HandoverReader';
import { HandoverWriter } from './HandoverWriter';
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

/** A shift that goes on, with one line on its sheet. */
const NIGHT = {
  generated_at: 1_798_170_000_000,
  sheet: {
    sections: [
      {
        id: 'happened',
        heading: 'What happened',
        lines: [{ parts: [{ text: 'SW1 was down for 5 min' }], tone: 'plain' }],
      },
    ],
  },
} as unknown as Handover;

/** The note as the engine has it now; `null` once it is deleted. */
let stored: Note | null;
let handover: SavedHandover;
/** What the engine answers about handovers instead of one. */
let refusal: RpcError | null;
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

const pause = (ms: number) => act(() => new Promise<void>((resolve) => setTimeout(resolve, ms)));

/**
 * Until nothing is being read or sent any more. One answer can ask the next
 * question, and a busy machine needs longer for the two than any fixed time.
 * Quiet three times running: the page asks a moment after an answer is there.
 */
async function settle(ms = 20): Promise<void> {
  await pause(ms);
  for (let round = 0, quiet = 0; round < 200 && quiet < 3; round += 1) {
    quiet = queryClient.isFetching() + queryClient.isMutating() === 0 ? quiet + 1 : 0;
    await pause(5);
  }
}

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
  refusal = null;
  line = 'The pump is loud.';
  said = [];
  backend.subscriptions.clear();
  backend.rpc.mockReset().mockImplementation(async (method) => {
    if (method === 'app.methods') return [];
    if (refusal !== null && ['handover.get', 'handover.generate'].includes(method)) throw refusal;
    if (method === 'handover.generate') return NIGHT;
    if (method === 'handover.list') return { handovers: [], next_cursor: null };
    if (method === 'ops.log.list') return { lines: [], next_cursor: null };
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

  it('keeps the hours a colleague gave it while my words waited in this browser', async () => {
    localStorage.setItem('nocturne.ops.author', JSON.stringify('Omar'));
    const change = <HandoverChange id="h1" onDone={() => undefined} />;
    const first = await look(change);
    type(body(first.page), 'Quiet. The key is with me.');
    first.leave();
    // Hasan finds out that his shift began an hour earlier.
    const period = { ...HASANS.period, since: HASANS.period.since - 3_600_000 };
    handover = { ...HASANS, period, updated_at: HASANS.updated_at + 1_000 };

    const { page } = await look(change);
    expect(body(page)?.value).toBe('Quiet. The key is with me.');
    const save = [...page.querySelectorAll('button')].find((button) => button.textContent === 'Save the change');
    act(() => save?.click());
    await settle();
    const sent = backend.rpc.mock.calls.find(([method]) => method === 'handover.save')?.[1];
    // What was seen last is still the old state, so the engine asks. Hours
    // that nobody here moved are not in it, or they would go over his.
    expect(sent).toMatchObject({ seen_at: HASANS.updated_at, notes: 'Quiet. The key is with me.' });
    expect(sent).not.toHaveProperty('since');
    expect(sent).not.toHaveProperty('until');
  });

  it('stays on the page while the engine is away, and goes when it is deleted', async () => {
    const { page } = await look(<HandoverReader id="h1" onChange={() => undefined} />);
    expect(page.textContent).toContain('Handover from Hasan');
    const heard = async () => {
      for (const { topic, handler } of [...backend.subscriptions]) {
        if (topicMatches(topic, 'handover.changed')) handler({ topic: 'handover.changed', payload: null, at: 1 });
      }
      await settle(120);
    };
    refusal = new RpcError('unavailable', 'the engine is not reachable');
    await heard();
    expect(page.textContent).toContain('Quiet.');

    refusal = new RpcError('not_found', 'handover `h1` was not found');
    await heard();
    expect(page.textContent).toContain('That handover is not here any more');
  });

  it('has on its sheet what was written in another window, and not once for each of forty events', async () => {
    const { page } = await look(<HandoverWriter />);
    const read = () => backend.rpc.mock.calls.filter(([method]) => method === 'handover.generate').length;
    expect(read()).toBe(1);
    for (let index = 0; index < 40; index += 1) {
      for (const { topic, handler } of [...backend.subscriptions]) {
        if (topicMatches(topic, 'ops.log.changed')) handler({ topic: 'ops.log.changed', payload: null, at: 1 });
      }
    }
    await settle(400);
    expect(read()).toBe(2);
    expect(page.textContent).toContain('SW1 was down for 5 min');
  });

  it('leaves the sheet on the page it is written on, and says of when it is', async () => {
    const { page } = await look(<HandoverWriter />);
    expect(page.textContent).toContain('SW1 was down for 5 min');
    refusal = new RpcError('unavailable', 'the engine is not reachable');
    await act(() => queryClient.refetchQueries());
    await settle();
    expect(page.textContent).toContain('SW1 was down for 5 min');
    expect(page.textContent).toContain('What happened could not be read again');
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
