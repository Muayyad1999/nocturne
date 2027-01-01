// @vitest-environment happy-dom
import { QueryClientProvider } from '@tanstack/react-query';
import { MemoryRouter } from 'react-router';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { RpcError } from '@/api/errors';
import { createQueryClient } from '@/api/queryClient';
import type { HistoryRow } from '@/api/types/places/history';
import { useToasts } from '@/design/Toast';
import { placesOf } from '../shared/places';
import { campus } from '../shared/testing';
import { byName, click, mount, settle, unmount } from '../shared/testingDom';
import { Steps } from './Steps';

const backend = vi.hoisted(() => ({ rpc: vi.fn<(method: string, params?: unknown) => Promise<unknown>>() }));
vi.mock('@/api/client', () => ({ rpc: backend.rpc, subscribe: () => () => undefined }));

const step = (at: number, title: string, more: Partial<HistoryRow> = {}) =>
  ({ step: at, at: 1_700_000_000_000 + at, by: { id: 'here', kind: 'here', name: 'This computer' }, title, how: 'typed', refs: [], count: 1, can_undo: true, ...more }) as HistoryRow;
let steps: HistoryRow[];
let isBroken = false;

beforeEach(() => {
  isBroken = false;
  useToasts.setState({ toasts: [], history: [], unread: 0 });
  backend.rpc.mockReset();
  backend.rpc.mockImplementation(async (method, params) => {
    if (method === 'places.history' && (params as { step?: number }).step !== undefined) {
      const after = { ref: 'cable:1', rev: 1, kind: 'cord', lines: [{ n: 1, a: { port: 'port:dev:1|f|Gi1/0/5' }, b: { port: 'port:dev:2|f|7' } }] };
      return { rows: steps, changes: [{ ref: 'cable:1', name: 'A cord', after, fields: [] }] };
    }
    if (method === 'places.history') return { rows: steps };
    if (method === 'places.contents') {
      if (isBroken) throw new RpcError('internal', 'the disk is full');
      return { rows: [{ ref: 'gear:dev:1', name: 'SW-01' }], total: 1 };
    }
    if (method === 'app.methods') return ['settings.get'];
    if (method === 'settings.get') return { uses: [], fields: [] };
    return { rows: [], total: 0 };
  });
});
afterEach(unmount);

async function open(address: string) {
  mount(
    <QueryClientProvider client={createQueryClient()}>
      <MemoryRouter initialEntries={[address]}>
        <Steps places={placesOf({ places: campus() })} />
      </MemoryRouter>
    </QueryClientProvider>,
  );
  for (let n = 0; n < 6; n++) await settle();
}

describe('one step, opened', () => {
  it('names what a cable hangs on, though that is none of its records, and says what is gone', async () => {
    steps = [step(1, 'Plug in')];
    await open('/places/history?step=1');
    expect(document.body.textContent).toContain('SW-01 port Gi1/0/5 to something that is gone port 7');
  });

  it('does not call gone what only could not be read', async () => {
    steps = [step(1, 'Plug in')];
    isBroken = true;
    await open('/places/history?step=1');
    expect(document.body.textContent).toContain('something whose name could not be read port Gi1/0/5');
    expect(document.body.textContent).not.toContain('gone');
  });
});

describe('undo everything from here on', () => {
  it('asks nothing where all of it was taken back already, and says that', async () => {
    steps = [step(2, 'Undo Plug in', { undoes: 1 }), step(1, 'Plug in', { undone_by: 2, can_undo: false })];
    await open('/places/history');
    click(byName('button', 'What can be done with “Plug in”'));
    await settle();
    click(byName('[role="menuitem"]', /Undo everything from here on/));
    await settle();
    await settle();
    expect(document.querySelector('[role="dialog"], [role="alertdialog"]')).toBeNull();
    expect(useToasts.getState().toasts.at(-1)?.title).toBe('There is nothing to take back');
  });
});
