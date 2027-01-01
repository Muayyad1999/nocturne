// @vitest-environment happy-dom
/**
 * Acknowledging from the attention list, on a screen that may be ringing for
 * the alert while no event tells it that somebody has it.
 */

import { QueryClientProvider } from '@tanstack/react-query';
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { RpcError } from '@/api/errors';
import { useRpc } from '@/api/hooks';
import { createQueryClient } from '@/api/queryClient';
import { reachable } from '@/app/LocalAlerts/reach';
import { ConfirmHost, UNREAD_MS } from '@/design/Dialog';
import { toast } from '@/design/Toast';
import { useAcknowledge } from './data';

const engine = vi.hoisted(() => ({ rpc: vi.fn<(method: string, params?: unknown) => Promise<unknown>>() }));
vi.mock('@/api/client', async (original) => ({
  ...(await original<object>()),
  rpc: engine.rpc,
  subscribe: () => () => {},
}));

let root: Root;
let unreachable: () => void;
let acknowledge: ReturnType<typeof useAcknowledge>;
const screen = { acknowledged: vi.fn(), readAgain: vi.fn(), toLocal: (at: number) => at };
const settle = () => act(() => new Promise((resolve) => setTimeout(resolve, 0)));
const listed = () => engine.rpc.mock.calls.filter(([method]) => method === 'alerts.list').length;

function Page() {
  useRpc('alerts.list');
  acknowledge = useAcknowledge();
  return null;
}

beforeEach(async () => {
  (globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
  vi.clearAllMocks();
  engine.rpc.mockResolvedValue([]);
  unreachable = reachable(screen);
  root = createRoot(document.createElement('div'));
  act(() =>
    root.render(
      <QueryClientProvider client={createQueryClient()}>
        <Page />
        <ConfirmHost />
      </QueryClientProvider>,
    ),
  );
  await settle();
});
afterEach(() => {
  act(() => root.unmount());
  unreachable();
});

const press = async () => {
  act(() => acknowledge.mutate({ id: 'a1' }));
  await settle();
};

it('this screen stops ringing as soon as the engine has answered, before the lists have been read again', async () => {
  engine.rpc.mockImplementation((method) => (method === 'alerts.ack' ? Promise.resolve({ id: 'a1' }) : new Promise(() => {})));
  await press();
  expect(engine.rpc).toHaveBeenCalledWith('alerts.ack', { id: 'a1', seen: null });
  expect(screen.acknowledged).toHaveBeenCalledExactlyOnceWith('a1');
  expect(listed(), 'and the lists are read again').toBe(2);
  expect(acknowledge.isPending, 'busy until they show it').toBe(true);
});

it('when somebody else was first, what is firing is read again, here and on the page', async () => {
  engine.rpc.mockImplementation((method) =>
    method === 'alerts.ack' ? Promise.reject(new RpcError('conflict', 'it has resolved')) : Promise.resolve([]),
  );
  await press();
  expect(screen.acknowledged).not.toHaveBeenCalled();
  expect(screen.readAgain).toHaveBeenCalledOnce();
  expect(listed()).toBe(2);
});

it('when a colleague was first it says so, and the press counts only once that has been read', async () => {
  const refusals = [1, 2].map((at) => new RpcError('conflict', 'taken', { by: 'Sara', at, note: 'on my way' }));
  engine.rpc.mockImplementation((method) => (method === 'alerts.ack' ? Promise.reject(refusals.shift()) : Promise.resolve([])));
  const now = vi.spyOn(performance, 'now').mockReturnValue(1_000);
  const answer = async (name: string) => {
    const question = document.querySelector('[role="dialog"]');
    expect(question?.textContent).toMatch(/Sara acknowledged this .*: “on my way”\./);
    const click = () => act(() => [...question!.querySelectorAll('button')].find((button) => button.textContent === name)?.click());
    // The second press of Enter, or of a double click, on what stood there before.
    now.mockReturnValue(now() + UNREAD_MS - 1);
    click();
    await settle();
    expect(document.querySelector('[role="dialog"]'), 'not answered unread').toBe(question);
    now.mockReturnValue(now() + 1);
    click();
    await settle();
  };
  await press();
  await answer('Put mine on top');
  await answer('Close');
  expect(document.querySelector('[role="dialog"]')).toBeNull();
  const sent = engine.rpc.mock.calls.filter(([method]) => method === 'alerts.ack').map(([, params]) => params);
  expect(sent).toEqual([
    { id: 'a1', seen: null },
    { id: 'a1', seen: { at: 1 } },
  ]);
  // Left as the colleague has it: nothing was acknowledged from here, and the page shows whose it is.
  expect(screen.acknowledged).not.toHaveBeenCalled();
  expect(screen.readAgain).toHaveBeenCalled();
  expect(listed()).toBe(2);
  now.mockRestore();
});

it('a name longer than the engine takes, kept by Operations, does not stand in the way', async () => {
  localStorage.setItem('nocturne.ops.author', JSON.stringify(` ${'N'.repeat(70)}`));
  await press();
  localStorage.clear();
  expect(engine.rpc).toHaveBeenCalledWith('alerts.ack', { id: 'a1', author: 'N'.repeat(64), seen: null });
});

it('an acknowledgement that failed is said, and the alert goes on ringing', async () => {
  const said = vi.spyOn(toast, 'error');
  engine.rpc.mockImplementation((method) =>
    method === 'alerts.ack' ? Promise.reject(new RpcError('internal', 'disk full')) : Promise.resolve([]),
  );
  await press();
  expect(screen.acknowledged).not.toHaveBeenCalled();
  expect(screen.readAgain).not.toHaveBeenCalled();
  expect(said.mock.calls).toEqual([['That alert could not be acknowledged', { description: 'disk full' }]]);
  said.mockRestore();
});
