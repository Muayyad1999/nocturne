// @vitest-environment happy-dom
/** What the first-run door says of a demo network that did not start. */

import { QueryClientProvider } from '@tanstack/react-query';
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { RpcError } from '@/api/errors';
import { createQueryClient } from '@/api/queryClient';
import { useToasts } from '@/design/Toast';
import { useDemoLab } from './data';

const engine = vi.hoisted(() => ({ refusal: null as Error | null }));

vi.mock('@/api/client', () => ({
  rpc: async (method: string) => {
    if (method === 'labs.start' && engine.refusal) throw engine.refusal;
    return { id: 'campus' };
  },
  subscribe: () => () => undefined,
}));

let root: Root;
let host: HTMLElement;

function Door() {
  const demo = useDemoLab();
  return <button onClick={() => demo.mutate()}>Start</button>;
}

beforeEach(() => {
  (globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
  useToasts.setState({ toasts: [], history: [], unread: 0 });
  host = document.body.appendChild(document.createElement('div'));
  root = createRoot(host);
  act(() =>
    root.render(
      <QueryClientProvider client={createQueryClient()}>
        <Door />
      </QueryClientProvider>,
    ),
  );
});

afterEach(() => {
  act(() => root.unmount());
  host.remove();
});

async function start(refusal: RpcError) {
  engine.refusal = refusal;
  await act(async () => {
    host.querySelector('button')?.click();
    await new Promise((resolve) => setTimeout(resolve, 20));
  });
  return useToasts.getState().toasts;
}

it('a demo network somebody stopped before it ran is no failure', async () => {
  const said = await start(new RpcError('cancelled', 'the lab `Campus` was stopped while it was being started'));
  expect(said).toMatchObject([{ tone: 'info', title: 'The demo network was stopped before it ran' }]);
});

it('one that could not start is', async () => {
  const said = await start(new RpcError('unavailable', 'eight labs are running already'));
  expect(said).toMatchObject([{ tone: 'error', description: 'eight labs are running already' }]);
});
