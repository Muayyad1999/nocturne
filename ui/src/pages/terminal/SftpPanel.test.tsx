// @vitest-environment happy-dom
import { QueryClientProvider } from '@tanstack/react-query';
import { act } from 'react';
import { createRoot } from 'react-dom/client';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { useConnection } from '@/api/connection';
import type { AppEvent } from '@/api/events';
import { createQueryClient } from '@/api/queryClient';
import { SftpPanel } from './SftpPanel';

const backend = vi.hoisted(() => ({
  calls: [] as { method: string; params: unknown }[],
  handlers: new Map<string, Set<(event: AppEvent) => void>>(),
  job: {} as Record<string, unknown>,
}));

vi.mock('@/api/client', () => ({
  subscribe: (topic: string, handler: (event: AppEvent) => void) => {
    const handlers = backend.handlers.get(topic) ?? new Set();
    backend.handlers.set(topic, handlers.add(handler));
    return () => handlers.delete(handler);
  },
  rpc: (method: string, params: unknown) => {
    backend.calls.push({ method, params });
    if (method === 'sftp.open') return Promise.resolve({ sftp_id: 's1', peer: '10.0.0.1:22', home: '/' });
    if (method === 'sftp.list') return Promise.resolve({ path: '/', entries: [] });
    if (method === 'jobs.get') return Promise.resolve(backend.job);
    return Promise.resolve({});
  },
}));

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const queryClient = createQueryClient();
const container = document.createElement('div');
let unmount: () => void;

const transfer = { id: 'j1', kind: 'sftp.download', title: 'Download ios.bin', state: 'running', done: 400, total: 1_000 };
const tell = (job: unknown) =>
  act(() => {
    for (const handler of backend.handlers.get('jobs.changed') ?? []) handler({ topic: 'jobs.changed', payload: job, at: 1 });
  });

beforeEach(async () => {
  backend.calls.length = 0;
  useConnection.setState({ state: 'online' });
  const root = createRoot(container);
  unmount = () => act(() => root.unmount());
  await act(async () => {
    root.render(
      <QueryClientProvider client={queryClient}>
        <SftpPanel deviceId="d1" deviceName="SW1" onClose={() => undefined} />
      </QueryClientProvider>,
    );
  });
});

afterEach(() => {
  unmount();
  queryClient.clear();
});

it('finds out what became of a transfer that ended while the connection was gone', async () => {
  tell(transfer);
  tell({ ...transfer, id: 'j0', title: 'Download old.bin', state: 'succeeded' });
  backend.job = { ...transfer, state: 'failed', error: 'the disk is full' };

  act(() => useConnection.setState({ state: 'offline' }));
  expect(container.textContent).not.toContain('the disk is full');
  await act(async () => useConnection.setState({ state: 'online' }));

  await vi.waitFor(() => expect(container.textContent).toContain('the disk is full'));
  // One that had ended already is not asked about.
  expect(backend.calls.filter((call) => call.method === 'jobs.get')).toEqual([{ method: 'jobs.get', params: { id: 'j1' } }]);
});
