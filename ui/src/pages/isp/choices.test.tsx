// @vitest-environment happy-dom
/**
 * Buttons that stand beside a figure do what that figure says: the credit for
 * these days and no others, the year that is named, and a run that is written
 * only from a preview of itself.
 */

import { QueryClientProvider, type QueryClient } from '@tanstack/react-query';
import { act, type ReactNode } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { MemoryRouter } from 'react-router';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { RpcError } from '@/api/errors';
import { createQueryClient } from '@/api/queryClient';
import type { Closing, Money } from '@/api/types/isp';
import { DraftDialog } from './DraftDialog';
import { RunDialog } from './RunDialog';
import { Settle } from './Settle';
import { StateDialog } from './StateDialog';

const engine = vi.hoisted(() => ({
  rpc: vi.fn<(method: string, params?: unknown) => Promise<unknown>>(),
}));

vi.mock('@/api/client', () => ({ rpc: engine.rpc, subscribe: () => () => undefined }));

const dollars = (minor: number): Money => ({
  currency: 'USD',
  minor,
  digits: 2,
  text: (minor / 100).toFixed(2),
});
const customer = { id: 'c1', name: 'Cedar Cafe', currency: 'USD', state: 'active' };

let queryClient: QueryClient;
let host: HTMLElement;
let root: Root;
/** What the engine answers, by method. */
let answers: Record<string, (params: never) => unknown>;
let asked: [string, unknown][];

beforeEach(() => {
  (globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
  queryClient = createQueryClient();
  host = document.body.appendChild(document.createElement('div'));
  root = createRoot(host);
  asked = [];
  answers = {
    'settings.get': () => ({ bill_rounding: {}, utc_offset_minutes: 180 }),
    'isp.currencies': () => [
      { code: 'USD', name: 'US dollar', digits: 2, thousand_minor_units: '10.00' },
    ],
  };
  engine.rpc.mockReset();
  engine.rpc.mockImplementation((method, params) => {
    asked.push([method, params]);
    const answer = answers[method];
    if (!answer) return Promise.reject(new RpcError('unknown_method', method));
    try {
      return Promise.resolve(answer(params as never));
    } catch (error) {
      return Promise.reject(error as Error);
    }
  });
});

afterEach(() => {
  act(() => root.unmount());
  queryClient.clear();
  host.remove();
});

const settle = () => act(() => new Promise<void>((resolve) => setTimeout(resolve, 60)));

async function show(node: ReactNode): Promise<void> {
  act(() =>
    root.render(
      <MemoryRouter>
        <QueryClientProvider client={queryClient}>{node}</QueryClientProvider>
      </MemoryRouter>,
    ),
  );
  await settle();
}

const buttons = (name: RegExp) =>
  [...document.querySelectorAll('button')].filter((one) => name.test(one.textContent ?? ''));

async function press(name: RegExp, at = 0): Promise<void> {
  const button = buttons(name)[at];
  if (!button) throw new Error(`no ${String(name)} in: ${document.body.textContent}`);
  act(() => button.click());
  await settle();
}

it('a credit for one plan leaves the other plan on the same invoice to be credited', async () => {
  const invoice = { id: 'i1', number: '2026-0007', state: 'issued' as const };
  const closing = (id: string, name: string, minor: number): Closing => ({
    subscription_id: id,
    tariff_name: name,
    first_day: '2026-01-01',
    last_day: '2026-12-20',
    billed_to: '2026-12-31',
    unbilled: null,
    beyond: [
      {
        invoice,
        first_day: '2026-12-21',
        last_day: '2026-12-31',
        days: 11,
        amount: dollars(minor),
      },
    ],
  });
  answers['isp.credit.issue'] = () => ({
    credit: { id: 'n1', number: 'CN-2026-0001', invoice_id: 'i1', amount: dollars(1_000) },
    warnings: [],
    invoice: null,
  });
  await show(
    <Settle
      customer={{ id: 'c1', currency: 'USD' }}
      closings={[closing('s1', 'Internet', 1_000), closing('s2', 'Television', 400)]}
      othersGoOn={false}
      onOpenInvoice={() => undefined}
    />,
  );
  expect(buttons(/^Credit .*…$/)).toHaveLength(2);
  await press(/^Credit 10\.00/);
  await press(/^Issue/);
  expect(asked.filter(([method]) => method === 'isp.credit.issue')).toHaveLength(1);
  expect(document.body.textContent).toContain('credited with CN-2026-0001');
  expect(buttons(/^Credit .*…$/).map((button) => button.textContent)).toEqual([
    'Credit 4.00\u00a0USD…',
  ]);
});

it('the button that names a year bills that year, and not the next one of the plan', async () => {
  const named = { first_day: '2025-03-10', last_day: '2026-03-09', days: 365 };
  answers['isp.customer.get'] = () => ({
    customer,
    subscriptions: [],
    invoices: [],
    next_bill: [],
    billing: {
      today: '2027-01-01',
      unbilled: null,
      plans: [
        {
          subscription_id: 'y1',
          tariff_name: 'Yearly',
          period: 'yearly',
          first_day: '2024-03-10',
          last_day: null,
          billed_to: null,
          // What is proposed is the year that was running when the plan was
          // entered; the one that was asked about lies before it.
          next: { first_day: '2026-03-10', last_day: '2027-03-09', days: 365, whole: true },
          unbilled: null,
        },
      ],
    },
  });
  answers['isp.invoice.draft'] = (params: { month?: string }) => {
    if (params.month === undefined) return new Promise(() => undefined);
    throw new RpcError('conflict', 'nothing to bill', {
      reason: 'own_period',
      skipped: [
        {
          subscription_id: 'y1',
          tariff_name: 'Yearly',
          code: 'own_period',
          reason: 'agreed yearly',
          own_period: named,
          on: null,
        },
      ],
    });
  };
  await show(
    <DraftDialog
      open
      onClose={() => undefined}
      customerId="c1"
      onOpenInvoice={() => undefined}
    />,
  );
  const month = [...document.querySelectorAll('input[type=radio]')][0] as HTMLInputElement;
  act(() => month.click());
  await settle();
  await press(/^Bill Yearly for 2025-03-10/);
  expect(asked.at(-1)).toEqual([
    'isp.invoice.draft',
    {
      customer_id: 'c1',
      first_day: '2025-03-10',
      last_day: '2026-03-09',
      subscription_id: 'y1',
      dry_run: true,
    },
  ]);
});

/** One customer who would be billed, and one who is suspended. */
const previewed = {
  period_start: 0,
  period_end: 1,
  first_day: '2026-12-01',
  last_day: '2026-12-31',
  utc_offset_minutes: 180,
  dry_run: true,
  considered: 2,
  not_reached: 0,
  drafted: 0,
  issued: 0,
  totals: [dollars(5_000)],
  warnings: [],
  note: 'nothing was written',
  invoices: [
    {
      customer_id: 'c2',
      customer_name: 'Open Cafe',
      state: 'active',
      invoice_id: null,
      number: null,
      total: dollars(5_000),
      lines: 1,
      charges: [],
      once: [],
      skipped_subscriptions: [],
      earlier: null,
      warnings: [],
      not_issued: null,
    },
  ],
  skipped: [
    {
      customer_id: 'c1',
      customer_name: 'Cedar Cafe',
      state: 'suspended',
      code: 'suspended',
      reason: 'suspended since 2026-12-03, and not ticked to be billed',
      since: 0,
      would_be: dollars(2_500),
      invoice_id: null,
      number: null,
      skipped_subscriptions: [],
      unbilled: [],
    },
  ],
};

it('a tick that could not be worked out leaves no bill on screen to be written', async () => {
  answers['isp.invoice.run'] = (params: { suspended_ids: string[] }) => {
    if (params.suspended_ids.length > 0) throw new RpcError('network', 'the server is gone');
    return previewed;
  };
  await show(<RunDialog open onClose={() => undefined} onOpenInvoice={() => undefined} />);
  await press(/^Preview$/);
  expect(buttons(/^Create and issue$/)[0]?.disabled).toBe(false);
  const tick = document.querySelector<HTMLInputElement>('input[type=checkbox]');
  act(() => tick?.click());
  await settle();
  expect(document.body.textContent).toContain('The server is gone');
  expect(document.body.textContent).not.toContain('Open Cafe');
  expect(buttons(/^Create/).map((button) => button.disabled)).toEqual([true, true]);
});

it('a plan sold after its month was billed is drafted from the list that says so', async () => {
  const [suspended] = previewed.skipped;
  const left = {
    subscription_id: 's2',
    tariff_name: 'Television',
    first_day: '2026-12-15',
    last_day: '2026-12-31',
  };
  const billed = {
    ...suspended,
    state: 'active',
    code: 'billed',
    reason: 'Cedar Cafe already has 2026-0007 for that period',
    invoice_id: 'i7',
    number: '2026-0007',
    would_be: null,
    unbilled: [left],
  };
  answers['isp.invoice.run'] = () => ({ ...previewed, skipped: [billed] });
  answers['isp.customer.get'] = () => ({
    customer,
    subscriptions: [],
    invoices: [],
    next_bill: [],
    billing: { today: '2027-01-01', unbilled: null, plans: [] },
  });
  await show(<RunDialog open onClose={() => undefined} onOpenInvoice={() => undefined} />);
  await press(/^Preview$/);
  expect(document.body.textContent).toContain('1 customer left out, and somebody has to decide');
  expect(document.body.textContent).toContain('already has 2026-0007');
  await press(/^Draft .*Television.*2026-12-15/);
  expect(asked.at(-1)).toEqual([
    'isp.invoice.draft',
    {
      customer_id: 'c1',
      first_day: '2026-12-15',
      last_day: '2026-12-31',
      subscription_id: 's2',
      dry_run: true,
    },
  ]);
});

it('an account that closes before new terms begin ends the plan they had, by its name', async () => {
  const terms = { state: 'active', end_reason: '' };
  answers['isp.customer.get'] = () => ({
    customer,
    subscriptions: [
      {
        ...terms,
        id: 'new',
        amends: 'old',
        tariff_name: 'Home 50',
        first_day: '2027-02-01',
        last_day: null,
      },
      {
        ...terms,
        id: 'old',
        amends: null,
        tariff_name: 'Home 10',
        first_day: '2026-05-01',
        last_day: '2027-01-31',
      },
    ],
    invoices: [],
    next_bill: [],
    billing: {
      today: '2027-01-01',
      unbilled: null,
      plans: [
        {
          subscription_id: 'new',
          tariff_name: 'Home 50',
          period: 'monthly',
          first_day: '2026-05-01',
          last_day: null,
          billed_to: '2000-01-31',
          next: null,
          unbilled: null,
        },
      ],
    },
  });
  await show(
    <StateDialog
      change={{
        customer: { ...customer, service: { device_id: null, interface: null } } as never,
        to: 'cancelled',
      }}
      onClose={() => undefined}
      onOpenInvoice={() => undefined}
    />,
  );
  expect(document.body.textContent).toContain('Home 10 ends on 2027-01-01');
  expect(document.body.textContent).not.toContain('Home 50');
});
