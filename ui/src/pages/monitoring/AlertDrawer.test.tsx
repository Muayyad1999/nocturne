// @vitest-environment happy-dom
/** What an alert opened in full leads to. */

import { QueryClientProvider } from '@tanstack/react-query';
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { MemoryRouter } from 'react-router';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { createQueryClient } from '@/api/queryClient';
import type { Alert } from '@/api/types/monitor';
import { useHostKeyQuestions } from '@/app/HostKeyDialog/asked';
import { AlertDrawer } from './AlertDrawer';

vi.mock('@/api/client', () => ({
  rpc: async (method: string) => {
    if (method === 'app.methods') return ['hostkeys.refused'];
    if (method !== 'hostkeys.refused') return [];
    return [
      {
        host: '192.0.2.7',
        port: 22,
        known: { algorithm: 'ssh-rsa', fingerprint: 'SHA256:old', first_seen: 1 },
        presented: { algorithm: 'ssh-rsa', fingerprint: 'SHA256:new', openssh: 'ssh-rsa AAAA' },
        since: 2,
        at: 3,
        devices: [{ id: 'd7', name: 'SW-7' }],
      },
    ];
  },
  subscribe: () => () => undefined,
}));

const down: Alert = {
  id: 'a1',
  rule_name: 'Backups',
  device_id: 'd7',
  device: 'SW-7',
  severity: 'high',
  state: 'firing',
  title: 'SW-7 was not backed up',
  detail: 'The login failed.',
  started_at: 1_000,
  last_seen_at: 1_000,
  count: 1,
} as Alert;

let root: Root;
let host: HTMLElement;

beforeEach(() => {
  (globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
  useHostKeyQuestions.setState({ asked: [], kept: {}, sought: null });
  host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
});

afterEach(() => {
  act(() => root.unmount());
  document.body.replaceChildren();
});

it.each([
  ['a device', down],
  ['an address two devices share', { ...down, device_id: null, device: null, instance: '192.0.2.7:22' }],
])('leads from an alert about %s to its refused host key, whatever the alert is about', async (_, alert) => {
  act(() =>
    root.render(
      <MemoryRouter>
        <QueryClientProvider client={createQueryClient()}>
          <AlertDrawer alert={alert} onClose={() => undefined} />
        </QueryClientProvider>
      </MemoryRouter>,
    ),
  );
  // The list of methods, and then that of the keys.
  const way = () => [...document.querySelectorAll('button')].find((button) => button.textContent?.trim() === 'Look at the key…');
  await vi.waitFor(async () => {
    await act(() => new Promise<void>((done) => setTimeout(done, 10)));
    expect(way()).toBeDefined();
  });
  act(() => way()?.click());
  expect(useHostKeyQuestions.getState().asked).toEqual(['192.0.2.7 22']);
});
