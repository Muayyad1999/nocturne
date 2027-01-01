// @vitest-environment happy-dom
import { QueryClientProvider } from '@tanstack/react-query';
import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { useConnection } from '@/api/connection';
import { createQueryClient } from '@/api/queryClient';
import { useLogStream } from './useStream';

const calls = vi.hoisted(() => [] as { method: string; params: unknown }[]);

vi.mock('@/api/client', () => ({
  subscribe: () => () => undefined,
  rpc: (method: string, params: unknown) => {
    calls.push({ method, params });
    return Promise.resolve(
      method === 'logs.follow' ? { follow_id: 'f1', expires_at: 1, event: 'logs.tail' } : { entries: [], has_more: false },
    );
  },
}));

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const queryClient = createQueryClient();
let unmount: () => void;

function Tail() {
  useLogStream({}, true, true);
  return null;
}

async function show() {
  const root = createRoot(document.createElement('div'));
  unmount = () => act(() => root.unmount());
  await act(async () => {
    root.render(
      <QueryClientProvider client={queryClient}>
        <Tail />
      </QueryClientProvider>,
    );
  });
}

beforeEach(async () => {
  calls.length = 0;
  useConnection.setState({ state: 'online' });
  await show();
});

afterEach(() => {
  unmount();
  queryClient.clear();
});

it('opens one follow, not two, on a page whose first connection is still being made', async () => {
  unmount();
  calls.length = 0;
  useConnection.setState({ state: 'connecting' });
  await show();
  await act(async () => useConnection.setState({ state: 'online' }));
  expect(calls.filter((call) => call.method === 'logs.follow')).toHaveLength(1);
});

it('opens its follow again as soon as the connection is back, and then reads the page', async () => {
  expect(calls.map((call) => call.method)).toContain('logs.follow');
  calls.length = 0;
  act(() => useConnection.setState({ state: 'offline' }));
  expect(calls).toEqual([]);

  // Not at the next renewal, up to 45 seconds later: the follow may be gone.
  await act(async () => useConnection.setState({ state: 'online' }));
  await vi.waitFor(() => expect(calls.map((call) => call.method)).toEqual(['logs.follow', 'logs.query']));
  expect(calls[0]?.params).toMatchObject({ follow_id: 'f1' });
});
