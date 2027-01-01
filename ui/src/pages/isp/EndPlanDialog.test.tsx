// @vitest-environment happy-dom
/**
 * Letting a plan go on after its account was closed from before its latest
 * terms: the days in between are said, and given back on one press.
 */

import { QueryClientProvider, type QueryClient } from '@tanstack/react-query';
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { MemoryRouter } from 'react-router';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { createQueryClient } from '@/api/queryClient';
import type { BetweenTerms, Customer, Standing, SubscriptionRow } from '@/api/types/isp';
import { useToasts } from '@/design/Toast';
import { EndPlanDialog } from './EndPlanDialog';

const engine = vi.hoisted(() => ({
  rpc: vi.fn<(method: string, params?: unknown) => Promise<unknown>>(),
}));

vi.mock('@/api/client', () => ({ rpc: engine.rpc, subscribe: () => () => undefined }));

const gap: BetweenTerms = {
  subscription_id: 'earlier',
  tariff_name: 'Home 30',
  first_day: '2025-12-06',
  last_day: '2025-12-10',
  days: 5,
};
const plan = {
  id: 'later',
  tariff_name: 'Home 50',
  state: 'ended',
  first_day: '2025-12-11',
  last_day: null,
  end_reason: '',
} as SubscriptionRow;
const customer = { service: { device_id: null, interface: null } } as Customer;
const billing: Standing = { today: '2026-01-20', plans: [], unbilled: null };

let queryClient: QueryClient;
let root: Root;
let asked: unknown[];
let between: BetweenTerms | null;
const onClose = vi.fn();

beforeEach(async () => {
  (globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
  queryClient = createQueryClient();
  useToasts.setState({ toasts: [], history: [], unread: 0 });
  const host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
  asked = [];
  between = gap;
  onClose.mockReset();
  engine.rpc.mockReset();
  engine.rpc.mockImplementation((method, params) => {
    if (method !== 'isp.subscription.end') return Promise.resolve([]);
    asked.push(params);
    const later = (params as { id: string }).id === 'later';
    return Promise.resolve({
      state: later ? 'active' : 'ended',
      taken_back: [],
      warnings: [],
      between: later ? between : null,
    });
  });
  act(() =>
    root.render(
      <QueryClientProvider client={queryClient}>
        <MemoryRouter>
          <EndPlanDialog
            plan={plan}
            customer={customer}
            billing={billing}
            onClose={onClose}
            onOpenInvoice={() => undefined}
          />
        </MemoryRouter>
      </QueryClientProvider>,
    ),
  );
  await settle();
});

afterEach(() => {
  act(() => root.unmount());
  queryClient.clear();
  document.body.replaceChildren();
});

const settle = () => act(() => new Promise<void>((resolve) => setTimeout(resolve, 30)));

async function press(name: string): Promise<void> {
  const button = [...document.querySelectorAll('button')].find((one) => one.textContent === name);
  if (!button) throw new Error(`no "${name}" in: ${document.body.textContent}`);
  act(() => button.click());
  await settle();
}

const said = () => useToasts.getState().toasts.map(({ title }) => title);

it('names the days on no terms and gives them back to the terms before', async () => {
  await press('Let it go on');
  expect(onClose).not.toHaveBeenCalled();
  expect(document.body.textContent).toContain('5 days are on no terms');
  expect(document.body.textContent).toContain('Nothing is charged for 2025-12-06 to 2025-12-10.');
  await press('Give them back');
  expect(asked).toEqual([
    { id: 'later', undo: true },
    { id: 'earlier', undo: true },
  ]);
  expect(said()).toContain('The Home 30 terms have their days back');
  expect(onClose).toHaveBeenCalledOnce();
});

it('asks nothing more when no day lies between', async () => {
  between = null;
  await press('Let it go on');
  expect(asked).toEqual([{ id: 'later', undo: true }]);
  expect(onClose).toHaveBeenCalledOnce();
});
