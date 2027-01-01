// @vitest-environment happy-dom
/** The bell while monitoring is switched off: an empty list is no good news then. */

import { QueryClientProvider } from '@tanstack/react-query';
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { createQueryClient } from '@/api/queryClient';
import { Notifications } from './Notifications';

const engine = vi.hoisted(() => ({ summary: {} as unknown, changed: [] as (() => void)[] }));

vi.mock('@/api/client', () => ({
  rpc: async (method: string) => (method === 'app.methods' ? ['app.methods', 'alerts.summary'] : engine.summary),
  subscribe: (topic: string, handler: () => void) => {
    if (topic === 'settings.changed') engine.changed.push(handler);
    return () => {};
  },
}));

let root: Root;
let host: HTMLElement;

beforeEach(() => {
  (globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
  host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
});
afterEach(() => {
  act(() => root.unmount());
  vi.useRealTimers();
  for (const node of [...document.body.childNodes]) node.remove();
});

it('says above its list since when nobody has looked, for as long as that is so', async () => {
  const at = new Date();
  at.setHours(0, 0, 30);
  engine.summary = { monitoring_off: { last_look_at: at.getTime() } };
  const settled = (holds: () => void) => act(() => vi.waitFor(holds, { timeout: 20_000 }));
  act(() =>
    root.render(
      <QueryClientProvider client={createQueryClient()}>
        <Notifications />
      </QueryClientProvider>,
    ),
  );
  act(() => document.querySelector<HTMLButtonElement>('button[aria-label="Notifications"]')?.click());
  const sentence = 'Monitoring is switched off: nothing here has been looked at since 00:00.';
  await settled(() => expect(document.body.textContent).toContain(sentence));
  engine.summary = { monitoring_off: null };
  act(() => engine.changed.forEach((changed) => changed()));
  await settled(() => expect(document.body.textContent).not.toContain('Monitoring is switched off'));
  expect(document.body.textContent).toContain('Nothing yet');
});

it('names the day from midnight on, though nothing the engine answers has changed', async () => {
  vi.useFakeTimers();
  const evening = new Date(2026, 11, 5, 23, 50);
  vi.setSystemTime(evening);
  engine.summary = { monitoring_off: { last_look_at: evening.getTime() } };
  act(() =>
    root.render(
      <QueryClientProvider client={createQueryClient()}>
        <Notifications />
      </QueryClientProvider>,
    ),
  );
  act(() => document.querySelector<HTMLButtonElement>('button[aria-label="Notifications"]')?.click());
  const pass = (ms: number) => act(() => vi.advanceTimersByTimeAsync(ms));
  await pass(1_000);
  expect(document.body.textContent).toContain('looked at since 23:50.');
  await pass(11 * 60_000);
  expect(document.body.textContent).toContain('looked at since 23:50 on 2026-12-05.');
});
