// @vitest-environment happy-dom
/**
 * The twin's drawer against an engine that is a few lines of test: one that is
 * being built is found again by whoever opens the drawer, and one that ended
 * is not. `tests/lab-truth.spec.ts` builds a real one.
 */

import { QueryClientProvider } from '@tanstack/react-query';
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { MemoryRouter } from 'react-router';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { createQueryClient } from '@/api/queryClient';
import { TwinDrawer } from './TwinDrawer';

const engine = vi.hoisted(() => ({
  /** The twin under way, if there is one. */
  running: [] as unknown[],
}));

const JOB = {
  id: 'job-1',
  kind: 'labs.twin',
  title: 'Copy south-core into a lab',
  state: 'running',
  done: 1,
  total: 7,
  message: 'Backing up the devices',
  device_ids: ['d1'],
  log: [],
};

const SWITCH = { id: 'd1', name: 'south-core', address: '192.0.2.1', profile: 'cisco_ios', lab: null };

vi.mock('@/api/client', () => ({
  rpc: (method: string) => {
    if (method === 'devices.list') return Promise.resolve([SWITCH]);
    if (method === 'profiles.list') return Promise.resolve({ profiles: [], problems: [] });
    if (method === 'jobs.list') return Promise.resolve(engine.running);
    if (method === 'jobs.get') return Promise.resolve(JOB);
    return new Promise(() => {});
  },
  subscribe: () => () => undefined,
}));

let root: Root;
let host: HTMLElement;
let client = createQueryClient();

beforeEach(() => {
  (globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
  client = createQueryClient();
  host = document.createElement('div');
  host.id = 'root';
  document.body.append(host);
  root = createRoot(host);
});

afterEach(() => {
  act(() => root.unmount());
  host.remove();
});

function render(open: boolean): void {
  act(() => {
    root.render(
      <QueryClientProvider client={client}>
        <MemoryRouter>
          <TwinDrawer open={open} onClose={() => undefined} />
        </MemoryRouter>
      </QueryClientProvider>,
    );
  });
}

/** Waits for the page to have taken an answer in, however long this machine is about it. */
async function until(seen: () => boolean): Promise<void> {
  for (let waited = 0; !seen(); waited += 1) {
    if (waited > 2_000) throw new Error(`never seen; the page says: ${document.body.textContent}`);
    await act(() => new Promise((resolve) => setTimeout(resolve, 1)));
  }
}

const steps = () => document.querySelector('[aria-label="Building the twin"]');
const button = (name: string) =>
  [...document.querySelectorAll('button')].find((one) => one.textContent?.trim() === name);

it('shows the twin that is being built, and not one that ended since', async () => {
  engine.running = [JOB];
  render(true);
  await until(() => steps() !== null);
  act(() => button('Close')?.click());
  render(false);
  await until(() => steps() === null);

  // It ended while nobody was looking.
  engine.running = [];
  render(true);
  await until(() => document.body.textContent?.includes('south-core') ?? false);
  // Long enough for an answer about a job to have come and been drawn.
  await act(() => new Promise((resolve) => setTimeout(resolve, 50)));
  expect(steps()).toBeNull();
  expect(button('Build the twin')).toBeDefined();
});
