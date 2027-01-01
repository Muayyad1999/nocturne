// @vitest-environment happy-dom
/**
 * The question whether the computer's date is right, and what the screens do
 * meanwhile. No browser test can set the clock of a real server, so what a
 * doubt looks like is shown here.
 */

import { QueryClientProvider, type QueryClient } from '@tanstack/react-query';
import { act, type ReactNode } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { MemoryRouter } from 'react-router';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { RpcError } from '@/api/errors';
import { INVALIDATION_WINDOW_MS } from '@/api/hooks';
import { createQueryClient } from '@/api/queryClient';
import type { ClockStatus } from '@/api/types/core';
import { appNow } from '@/lib/appTime';
import { MaintenanceDrawer } from '@/pages/monitoring/MaintenanceDrawer';
import { fromLocalInput } from '@/pages/monitoring/datetime';
import { General } from '@/pages/settings/General';
import { ClockBand, longDay } from '.';

/** What the stand-in engine says, was asked and tells. */
const engine = vi.hoisted(() => ({
  answers: {} as Record<string, (params: unknown) => unknown>,
  calls: [] as { method: string; params: unknown }[],
  listeners: new Map<string, Set<(event: unknown) => void>>(),
}));

vi.mock('@/api/client', () => ({
  rpc: async (method: string, params: unknown) => {
    engine.calls.push({ method, params });
    const answer = engine.answers[method];
    if (!answer) throw new RpcError('unknown_method', `unknown method: ${method}`);
    return answer(params);
  },
  subscribe: (topic: string, handler: (event: unknown) => void) => {
    const listeners = engine.listeners.get(topic) ?? new Set();
    listeners.add(handler);
    engine.listeners.set(topic, listeners);
    return () => listeners.delete(handler);
  },
}));

const DAY = 86_400_000;
const FAR = new Date(2036, 1, 14, 12).getTime();
const COUNTED = new Date(2027, 0, 3, 12).getTime();

let clock: ClockStatus;
let root: Root | null = null;
let client: QueryClient;

async function settle(): Promise<void> {
  await act(() => new Promise((resolve) => setTimeout(resolve, INVALIDATION_WINDOW_MS + 20)));
  for (let quiet = 0; quiet < 3; ) {
    await act(() => new Promise((resolve) => setTimeout(resolve, 0)));
    quiet = client.isFetching() + client.isMutating() > 0 ? 0 : quiet + 1;
  }
}

async function open(page: ReactNode): Promise<void> {
  const host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
  client = createQueryClient();
  act(() =>
    root?.render(
      <MemoryRouter>
        <QueryClientProvider client={client}>
          <ClockBand />
          {page}
        </QueryClientProvider>
      </MemoryRouter>,
    ),
  );
  await settle();
}

async function become(status: Partial<ClockStatus>): Promise<void> {
  clock = { ...clock, ...status };
  for (const listener of engine.listeners.get('clock.changed') ?? []) {
    act(() => listener({ topic: 'clock.changed', payload: clock, at: COUNTED }));
  }
  await settle();
}

const text = () => document.body.textContent ?? '';
const button = (name: string) =>
  [...document.querySelectorAll('button')].find((node) => node.textContent?.trim() === name);

beforeEach(() => {
  (globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
  clock = {
    doubt: 'ahead',
    computer: FAR,
    counted: COUNTED,
    kept_longer_ms: 0,
    can_confirm: true,
  };
  engine.calls = [];
  engine.listeners.clear();
  engine.answers = {
    'clock.status': () => clock,
    'settings.get': () => ({}),
    'clock.confirm': () => (clock = { ...clock, doubt: null, counted: FAR, kept_longer_ms: 0 }),
  };
});

afterEach(() => {
  act(() => root?.unmount());
  root = null;
  document.body.replaceChildren();
});

describe('the band', () => {
  it('asks with the day the computer says and the one Nocturne counted', async () => {
    await open(null);
    expect(text()).toContain('Is it really 14 February 2036?');
    expect(text()).toContain('by that it is 3 January 2027');
    expect(button('Yes, the date is right')).toBeDefined();
  });

  it('has nothing to press for a date that cannot be', async () => {
    clock = { ...clock, doubt: 'behind', computer: new Date(2015, 0, 1).getTime(), can_confirm: false };
    await open(null);
    expect(text()).toContain('The clock of the computer Nocturne runs on is wrong (1 January 2015)');
    expect(text()).toContain('by that it is 3 January 2027');
    expect(button('Yes, the date is right')).toBeUndefined();
  });

  it('says what is recorded when there is nothing to go by but the wrong clock', async () => {
    clock = {
      ...clock,
      doubt: 'behind',
      computer: new Date(2015, 0, 1).getTime(),
      counted: null,
      can_confirm: false,
    };
    await open(null);
    expect(text()).toContain('what Nocturne records carries that date');
    // The browser on that computer says the same.
    expect(Math.abs(appNow() - Date.now())).toBeLessThan(5_000);
  });

  it('goes by itself when the clock is put right', async () => {
    await open(null);
    expect(Math.abs(appNow() - COUNTED)).toBeLessThan(5_000);
    await become({ doubt: null, computer: COUNTED });
    expect(text()).not.toContain('Is it really');
    expect(Math.abs(appNow() - Date.now())).toBeLessThan(5_000);
  });

  it('asks a second time with the day in the question, and hands back the date that was shown', async () => {
    await open(null);
    act(() => button('Yes, the date is right')?.click());
    expect(document.querySelector('[role="alertdialog"], [role="dialog"]')?.textContent).toContain(
      '14 February 2036',
    );
    const yes = [...document.querySelectorAll('button')].find((node) =>
      node.textContent?.startsWith('It is 14 February 2036'),
    );
    act(() => yes?.click());
    await settle();
    const said = engine.calls.find((call) => call.method === 'clock.confirm')?.params as {
      computer: number;
    };
    expect(Math.abs(said.computer - FAR)).toBeLessThan(60_000);
    expect(text()).not.toContain('Is it really');
  });

  it('shows what the computer says now when it was refused', async () => {
    await open(null);
    engine.answers['clock.confirm'] = () => {
      clock = { ...clock, computer: FAR + 40 * DAY };
      throw new RpcError('conflict', 'The computer’s clock has changed since you were asked');
    };
    act(() => button('Yes, the date is right')?.click());
    act(() => button('It is 14 February 2036')?.click());
    await settle();
    expect(text()).toContain('Is it really 25 March 2036?');
  });
});

describe('a screen while the clock is in doubt', () => {
  it('begins a new maintenance window by the time Nocturne goes by', async () => {
    // The drawer is opened by hand, long after the band has come.
    await open(null);
    act(() =>
      root?.render(
        <MemoryRouter>
          <QueryClientProvider client={client}>
            <ClockBand />
            <MaintenanceDrawer window={null} onClose={() => {}} />
          </QueryClientProvider>
        </MemoryRouter>,
      ),
    );
    await settle();
    const starts = document.querySelector<HTMLInputElement>('input[type="datetime-local"]');
    const at = fromLocalInput(starts?.value ?? '') ?? 0;
    expect(Math.abs(at - COUNTED - 3_600_000)).toBeLessThan(120_000);
  });
});

describe('settings', () => {
  it('say how much longer old records are kept after a long pause, and end it on a press', async () => {
    clock = { ...clock, doubt: null, counted: FAR, kept_longer_ms: 20.4 * DAY };
    await open(<General />);
    expect(text()).toContain('at present by 20 days');
    act(() => button('The date is right')?.click());
    const yes = [...document.querySelectorAll('button')].find((node) =>
      node.textContent?.startsWith(`It is ${longDay(FAR)}`),
    );
    act(() => yes?.click());
    await settle();
    expect(engine.calls.some((call) => call.method === 'clock.confirm')).toBe(true);
    expect(text()).not.toContain('Old records');
  });

  it('say nothing about a week', async () => {
    clock = { ...clock, doubt: null, counted: FAR, kept_longer_ms: 6.9 * DAY };
    await open(<General />);
    expect(text()).not.toContain('Old records');
  });
});
