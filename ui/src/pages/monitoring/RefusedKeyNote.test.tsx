// @vitest-environment happy-dom
/** An alert about a device leads to its refused host key, and only to its own. */

import { QueryClientProvider } from '@tanstack/react-query';
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { createQueryClient } from '@/api/queryClient';
import { useHostKeyQuestions } from '@/app/HostKeyDialog/asked';
import { RefusedKeyNote } from './RefusedKeyNote';

vi.mock('@/api/client', () => ({
  rpc: async (method: string) =>
    method === 'app.methods'
      ? ['hostkeys.refused']
      : [
          {
            host: '192.0.2.7',
            port: 22,
            known: { algorithm: 'ssh-rsa', fingerprint: 'SHA256:old', first_seen: 1 },
            presented: { algorithm: 'ssh-rsa', fingerprint: 'SHA256:new', openssh: 'ssh-rsa AAAA' },
            since: 2,
            at: 3,
            devices: [{ id: 'd7', name: 'SW-7' }],
          },
        ],
  subscribe: () => () => undefined,
}));

let root: Root;
let host: HTMLElement;

async function show(deviceId: string | null): Promise<void> {
  act(() =>
    root.render(
      <QueryClientProvider client={createQueryClient()}>
        <RefusedKeyNote deviceId={deviceId} />
      </QueryClientProvider>,
    ),
  );
  // The list of methods, and then that of the keys.
  for (let round = 0; round < 5; round += 1) {
    await act(() => new Promise<void>((done) => setTimeout(done, 10)));
  }
}

beforeEach(() => {
  (globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
  useHostKeyQuestions.setState({ asked: [], kept: {}, sought: null });
  host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
});

afterEach(() => {
  act(() => root.unmount());
  host.remove();
});

it('says that the key of the device is refused, and leads to the question about it', async () => {
  await show('d7');
  expect(host.textContent).toContain('SW-7 shows another key than before.');
  act(() => host.querySelector('button')?.click());
  expect(useHostKeyQuestions.getState().asked).toEqual(['192.0.2.7 22']);
});

it('says nothing beside an alert about another device, or about none', async () => {
  await show('d8');
  expect(host.textContent).toBe('');
  await show(null);
  expect(host.textContent).toBe('');
});
