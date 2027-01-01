// @vitest-environment happy-dom
/**
 * What the screen says of a run the locked vault holds back. A schedule that
 * is due and has not run looks exactly like one that was forgotten, and
 * somebody who thinks so starts it by hand, where it can only fail. How the
 * engine holds it back and lets it go is `nocturne-automation`'s to test.
 */

import { QueryClientProvider, type QueryClient } from '@tanstack/react-query';
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { MemoryRouter, Route, Routes } from 'react-router';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { RpcError } from '@/api/errors';
import { INVALIDATION_WINDOW_MS } from '@/api/hooks';
import { createQueryClient } from '@/api/queryClient';
import type { Schedule, Trigger } from '@/api/types/automation';
import { useStatusItems } from '@/app/StatusBar/statusItems';
import AutomationPage from '.';

const engine = vi.hoisted(() => ({
  answers: {} as Record<string, unknown>,
  listeners: new Map<string, Set<(event: unknown) => void>>(),
}));

vi.mock('@/api/client', () => ({
  rpc: async (method: string) => {
    if (!(method in engine.answers)) throw new RpcError('unknown_method', `unknown method: ${method}`);
    return engine.answers[method];
  },
  subscribe: (topic: string, handler: (event: unknown) => void) => {
    const listeners = engine.listeners.get(topic) ?? new Set();
    listeners.add(handler);
    engine.listeners.set(topic, listeners);
    return () => listeners.delete(handler);
  },
}));

const HOUR = 3_600_000;

function schedule(patch: Partial<Schedule>): Schedule {
  return {
    id: 'nightly',
    name: 'Nightly backup',
    enabled: true,
    when: { type: 'daily', at: '02:30' },
    action: { method: 'config.backup', params: {} },
    next_run_at: Date.now() - 4 * HOUR,
    created_at: 0,
    ...patch,
  };
}

const TRIGGER: Trigger = {
  id: 'after-an-alert',
  name: 'Look at it at once',
  enabled: true,
  topic: 'alerts.raised',
  debounce_s: 30,
  action: { method: 'collect.run', params: {} },
  pass_device: true,
  fired_count: 0,
  created_at: 0,
  waits_for_vault: true,
};

let root: Root | null = null;
let host: HTMLElement;
let client: QueryClient;

const pause = (ms: number) => new Promise<void>((resolve) => setTimeout(resolve, ms));

async function settle(): Promise<void> {
  await act(() => pause(INVALIDATION_WINDOW_MS + 20));
  for (let quiet = 0; quiet < 3; ) {
    await act(() => pause(0));
    quiet = client.isFetching() > 0 ? 0 : quiet + 1;
  }
}

/** The row of a table that names this, as somebody reads it. */
function row(name: string): string {
  return [...host.querySelectorAll('[role="row"], tr')].find((each) => each.textContent?.includes(name))?.textContent ?? '';
}

beforeEach(async () => {
  (globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
  engine.answers = {
    'app.methods': ['runner.run'],
    'schedules.list': [
      schedule({ waits_for_vault: true }),
      schedule({ id: 'weekly', name: 'Weekly report', next_run_at: Date.now() + HOUR }),
    ],
    'triggers.list': [TRIGGER],
    'tasks.list': [],
  };
  client = createQueryClient();
  host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
  act(() =>
    root?.render(
      <QueryClientProvider client={client}>
        <MemoryRouter initialEntries={['/automation/schedules']}>
          <Routes>
            <Route path="/automation/:tab" element={<AutomationPage />} />
          </Routes>
        </MemoryRouter>
      </QueryClientProvider>,
    ),
  );
  await settle();
});

afterEach(() => {
  act(() => root?.unmount());
  root = null;
  host.remove();
  engine.listeners.clear();
});

describe('a run the locked vault holds back', () => {
  it('is said to wait, where it would otherwise look late, and in the status bar', () => {
    expect(row('Nightly backup')).toContain('Waits for the vault');
    expect(row('Nightly backup'), 'when it was due says nothing now').not.toContain('ago');
    expect(row('Look at it at once')).toContain('Waits for the vault');
    expect(row('Weekly report'), 'only what is held back').not.toContain('Waits for the vault');
    expect(useStatusItems.getState().items['automation.schedules']).toMatchObject({
      tone: 'warn',
      detail: '1 schedule is due and waits for the vault to be unlocked.',
    });
  });

  it('is a schedule like any other as soon as it has gone on', async () => {
    engine.answers['schedules.list'] = [schedule({ next_run_at: Date.now() + 20 * HOUR, last_run_at: Date.now(), last_ok: true })];
    engine.answers['triggers.list'] = [{ ...TRIGGER, waits_for_vault: undefined }];
    for (const topic of ['schedules.changed', 'triggers.changed']) {
      for (const listener of engine.listeners.get(topic) ?? []) act(() => listener({ topic, payload: {}, at: 0 }));
    }
    await settle();
    expect(host.textContent).not.toContain('Waits for the vault');
    expect(useStatusItems.getState().items['automation.schedules']).toMatchObject({ tone: 'ok' });
  });
});
