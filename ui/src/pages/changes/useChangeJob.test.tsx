// @vitest-environment happy-dom
/**
 * What is announced when a plan or an apply ends is what the change record
 * says then. The job and the record are refreshed by two events that come
 * side by side, and whichever is answered first must not matter, so the
 * backend here answers in the order that used to go wrong.
 */

import { QueryClientProvider } from '@tanstack/react-query';
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { MemoryRouter, useLocation } from 'react-router';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { AppEvent } from '@/api/client';
import { RpcError } from '@/api/errors';
import { createQueryClient } from '@/api/queryClient';
import type { Change } from '@/api/types/changes';
import { useToasts } from '@/design/Toast/toasts';
import { describeOutcome, reportOutcome, useChangeJob, type ChangeJob } from './useChangeJob';

const backend = vi.hoisted(() => ({
  job: { id: 'job1', state: 'running' } as Record<string, unknown>,
  change: {} as Record<string, unknown> | Error,
  listeners: new Map<string, Set<(event: unknown) => void>>(),
}));

vi.mock('@/api/client', () => ({
  rpc: vi.fn(async (method: string) => {
    if (method === 'jobs.get') return { ...backend.job };
    if (method === 'changes.get') {
      if (backend.change instanceof Error) throw backend.change;
      return { ...backend.change };
    }
    return { job_id: 'job1' };
  }),
  subscribe: (topic: string, listener: (event: unknown) => void) => {
    const known = backend.listeners.get(topic) ?? new Set();
    backend.listeners.set(topic, known.add(listener));
    return () => void known.delete(listener);
  },
}));

const applied = {
  id: 'c1',
  title: 'Voice VLAN on the desks',
  state: 'applied',
  targets: [{ device_id: 'sw1', plan: { plan_hash: 'h' }, result: { state: 'applied', steps: [] } }],
};

let root: Root | null = null;
let host: HTMLElement | null = null;
let job: ChangeJob;
let path = '';
const heard: Change[] = [];

function Screen({ announce }: { announce: boolean }) {
  path = useLocation().pathname;
  job = useChangeJob('changes.apply', 'c1', {
    onFinished: (change, _job, open) => {
      heard.push(change);
      if (announce) reportOutcome(describeOutcome(change), { change, open });
    },
  });
  return null;
}

/** Lets what was asked be answered, and the invalidations of 50 ms go out. */
const settle = () => act(() => new Promise((resolve) => setTimeout(resolve, 80)));

async function open(announce = false): Promise<void> {
  act(() =>
    root?.render(
      <MemoryRouter initialEntries={['/logs']}>
        <QueryClientProvider client={createQueryClient()}>
          <Screen announce={announce} />
        </QueryClientProvider>
      </MemoryRouter>,
    ),
  );
  act(() => job.start());
  await settle();
}

/** The job ends. Only its own event has come: the change's is still on the way. */
async function ends(state = 'succeeded'): Promise<void> {
  backend.job = { id: 'job1', state };
  act(() => {
    for (const listener of backend.listeners.get('jobs.changed') ?? []) {
      listener({ topic: 'jobs.changed', payload: {}, at: 0 } satisfies AppEvent<unknown>);
    }
  });
  await settle();
}

beforeEach(() => {
  (globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
  backend.job = { id: 'job1', state: 'running' };
  backend.listeners.clear();
  heard.length = 0;
  useToasts.setState({ toasts: [], history: [], unread: 0 });
  host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
});

afterEach(() => {
  act(() => root?.unmount());
  host?.remove();
  root = null;
});

describe('following a change to its end', () => {
  it('a planned change is not announced as failed', async () => {
    backend.change = { ...applied, state: 'draft', targets: [{ device_id: 'sw1', plan: null }] };
    await open();
    expect(heard).toEqual([]);

    backend.change = { ...applied, state: 'planned', targets: [{ device_id: 'sw1', plan: { plan_hash: 'h' } }] };
    await ends();
    expect(heard).toHaveLength(1);
    expect(heard[0]?.state).toBe('planned');
    expect(heard[0]?.targets[0]?.plan).not.toBeNull();

    // Nothing that comes later says it again.
    await ends();
    expect(heard).toHaveLength(1);
  });

  it('a rolled back change is announced as that, by name, and leads to its page', async () => {
    backend.change = { ...applied, state: 'applying', targets: [{ device_id: 'sw1', result: null }] };
    await open(true);
    backend.change = {
      ...applied,
      state: 'rolled_back',
      targets: [{ device_id: 'sw1', result: { state: 'rolled_back', error: 'the gateway stopped answering' } }],
    };
    await ends();
    const [said, ...more] = useToasts.getState().toasts;
    expect(more).toEqual([]);
    expect(said?.tone).toBe('warning');
    expect(said?.title).toBe('Rolled back on 1 device: Voice VLAN on the desks');
    expect(said?.description).toBe('the gateway stopped answering');

    // The person has gone on to another page meanwhile.
    expect(path).toBe('/logs');
    act(() => said?.action?.onSelect());
    expect(path).toBe('/changes/c1');
  });

  it('a change that could not be read is not announced as anything', async () => {
    backend.change = applied;
    await open(true);
    backend.change = new RpcError('unavailable', 'Nocturne did not answer.');
    await ends();
    expect(heard).toEqual([]);
    expect(useToasts.getState().toasts.map((item) => [item.title, item.description])).toEqual([
      ['How the change ended could not be read', 'Nocturne did not answer.'],
    ]);
  });
});
