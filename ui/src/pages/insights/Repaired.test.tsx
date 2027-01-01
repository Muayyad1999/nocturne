// @vitest-environment happy-dom
/**
 * What the page of a finding offers somebody who has just repaired the thing:
 * only what brings its end nearer, on every device it names, and a scan after
 * it, because a backup that finds nothing new starts none.
 */

import { QueryClientProvider, type QueryClient } from '@tanstack/react-query';
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { createQueryClient } from '@/api/queryClient';
import type { Insight, ReadingSource } from '@/api/types/insights';
import { Repaired } from './Repaired';

const backend = vi.hoisted(() => ({
  rpc: vi.fn<(method: string, params?: unknown) => Promise<unknown>>(),
  listeners: new Map<string, Set<(event: unknown) => void>>(),
}));

vi.mock('@/api/client', () => ({
  rpc: backend.rpc,
  subscribe: (topic: string, listener: (event: unknown) => void) => {
    const all = backend.listeners.get(topic) ?? new Set();
    all.add(listener);
    backend.listeners.set(topic, all);
    return () => all.delete(listener);
  },
}));

const FINDING: Insight = {
  id: 'i1',
  check: 'native_vlan_mismatch',
  category: 'l2',
  severity: 'high',
  device_id: 'a',
  device: 'SW1',
  subject: 'Gi0/1',
  title: 'SW1 Gi0/1 and SW2 Gi0/1 have different native VLANs',
  detail: '',
  evidence: [],
  related: [{ device_id: 'b', device: 'SW2', subject: 'Gi0/1' }],
  state: 'open',
  first_seen: 1,
  last_seen: 1,
  lab: false,
  occurrences: 1,
};

let queryClient: QueryClient;
let root: Root;
let host: HTMLElement;
let methods: string[];
let jobState: 'running' | 'succeeded';

async function settle(): Promise<void> {
  await act(async () => {
    await new Promise((resolve) => setTimeout(resolve, 20));
  });
}

/** As long as a busy machine takes to get there. */
async function eventually(check: () => void): Promise<void> {
  for (let tries = 0; ; tries += 1) {
    await settle();
    try {
      check();
      return;
    } catch (error) {
      if (tries === 100) throw error;
    }
  }
}

async function render(judges: ReadingSource[], insight: Insight = FINDING): Promise<void> {
  await act(async () => {
    root.render(
      <QueryClientProvider client={queryClient}>
        <Repaired insight={insight} judges={judges} />
      </QueryClientProvider>,
    );
  });
  await settle();
}

function buttons(): string[] {
  return [...host.querySelectorAll('button')].map((button) => button.textContent ?? '');
}

async function press(label: string): Promise<void> {
  const button = [...host.querySelectorAll('button')].find((one) => one.textContent === label);
  if (!button) throw new Error(`no button ${label}`);
  await act(async () => button.click());
  await settle();
}

function calls(method: string): unknown[] {
  return backend.rpc.mock.calls.filter(([name]) => name === method).map(([, params]) => params);
}

beforeEach(() => {
  (globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
  queryClient = createQueryClient();
  methods = ['collect.run', 'config.backup', 'insights.scan'];
  jobState = 'running';
  backend.rpc.mockReset();
  backend.rpc.mockImplementation(async (method) => {
    if (method === 'app.methods') return methods;
    if (method === 'jobs.get') return { id: 'j1', kind: '', title: 'Backed up', state: jobState };
    return { job_id: 'j1' };
  });
  host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
});

afterEach(async () => {
  await act(async () => root.unmount());
  host.remove();
  queryClient.clear();
});

it('offers what reads the documents the check goes by, and nothing that reads others', async () => {
  await render(['interfaces', 'neighbors']);
  expect(buttons()).toEqual(['Read now']);
  await render(['interfaces', 'config']);
  await eventually(() => expect(buttons()).toEqual(['Read now', 'Back up now']));
  await render(['config']);
  expect(buttons()).toEqual(['Back up now']);
  expect(host.textContent).toContain('It ends when two backups in a row do not find it');
  await render(['config'], { ...FINDING, not_found_at: 1_000, not_found_in: ['config'] });
  expect(host.textContent).toContain('ends with the next backup that does not find it');
});

it('offers no backup where nothing takes one', async () => {
  methods = ['collect.run', 'insights.scan'];
  await render(['interfaces', 'config']);
  await eventually(() => expect(queryClient.isFetching()).toBe(0));
  expect(calls('app.methods')).toHaveLength(1);
  expect(buttons()).toEqual(['Read now']);
});

it('backs up every device the finding names, and scans them when that is done and not before', async () => {
  await render(['config']);
  await eventually(() => expect(buttons()).toEqual(['Back up now']));
  await press('Back up now');
  await eventually(() => expect(calls('jobs.get')).not.toEqual([]));
  expect(calls('config.backup')).toEqual([{ device_ids: ['a', 'b'] }]);
  expect(calls('insights.scan')).toEqual([]);

  jobState = 'succeeded';
  await act(async () => {
    await queryClient.invalidateQueries();
  });
  await eventually(() =>
    expect(calls('insights.scan')).toEqual([{ device_ids: ['a', 'b'] }]),
  );
  // The job is read again and again, and has still ended once.
  await act(async () => {
    await queryClient.invalidateQueries();
  });
  await settle();
  expect(calls('insights.scan')).toHaveLength(1);
});
