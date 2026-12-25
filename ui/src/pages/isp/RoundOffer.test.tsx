// @vitest-environment happy-dom
/**
 * What pressing the offer does, against an engine that keeps the setting: for
 * every bill, for the one draft, and when it is refused.
 */

import { QueryClientProvider, type QueryClient } from '@tanstack/react-query';
import { act, type ReactNode } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { RpcError } from '@/api/errors';
import { createQueryClient } from '@/api/queryClient';
import type { Money } from '@/api/types/isp';
import { useToasts } from '@/design/Toast';
import { RoundOffer } from './RoundOffer';

const engine = vi.hoisted(() => ({
  rpc: vi.fn<(method: string, params?: unknown) => Promise<unknown>>(),
}));

vi.mock('@/api/client', () => ({ rpc: engine.rpc, subscribe: () => () => undefined }));

const dinars = (minor: number): Money => ({ currency: 'IQD', minor, digits: 0, text: `${minor}` });
const draft = { id: 'the-draft', rounding: null };

let queryClient: QueryClient;
let host: HTMLElement;
let root: Root;
/** What the setting holds, as the engine would answer it. */
let stored: Record<string, number>;
/** What was written, in order: the readings are not in it. */
let written: [string, unknown][];
let refuse: string | null;

beforeEach(() => {
  (globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
  queryClient = createQueryClient();
  useToasts.setState({ toasts: [], history: [], unread: 0 });
  host = document.createElement('div');
  root = createRoot(host);
  stored = {};
  written = [];
  refuse = null;
  engine.rpc.mockReset();
  engine.rpc.mockImplementation((method, params) => {
    if (method === 'settings.get') return Promise.resolve({ bill_rounding: { ...stored } });
    written.push([method, params]);
    if (method === refuse) {
      return Promise.reject(new RpcError('conflict', 'that draft has been issued'));
    }
    if (method === 'settings.set') {
      const { value } = params as { value: { bill_rounding: Record<string, number> } };
      stored = { ...stored, ...value.bill_rounding };
      return Promise.resolve({ bill_rounding: { ...stored } });
    }
    return Promise.resolve({ id: draft.id, total: dinars(27_000) });
  });
});

afterEach(() => {
  act(() => root.unmount());
  queryClient.clear();
});

const settle = () => act(() => new Promise<void>((resolve) => setTimeout(resolve, 30)));

async function show(node: ReactNode): Promise<string> {
  act(() => root.render(<QueryClientProvider client={queryClient}>{node}</QueryClientProvider>));
  await settle();
  return host.textContent ?? '';
}

async function press(name: string): Promise<void> {
  const button = [...host.querySelectorAll('button')].find((one) => one.textContent === name);
  if (!button) throw new Error(`no "${name}" in: ${host.textContent}`);
  act(() => button.click());
  await settle();
}

const said = () => useToasts.getState().toasts.map(({ title, description }) => [title, description]);

describe('a draft that cannot be paid in notes', () => {
  it('is rounded with every bill that comes after it, on one press', async () => {
    await show(<RoundOffer totals={[dinars(27_097)]} draft={draft} />);
    await press('Round bills to 250\u00a0IQD');
    expect(written).toEqual([
      ['settings.set', { section: 'isp', value: { bill_rounding: { IQD: 250 } } }],
      ['isp.invoice.line.add', { invoice_id: 'the-draft', round_to: 250 }],
    ]);
    expect(said()).toEqual([
      [
        'Bills in IQD are rounded to the nearest 250\u00a0IQD from now on',
        'This one comes to 27\u202f000\u00a0IQD.',
      ],
    ]);
  });

  it('is rounded alone when that is what is asked for, and nothing is decided for the others', async () => {
    await show(<RoundOffer totals={[dinars(27_097)]} draft={draft} />);
    await press('Only this one');
    expect(written).toEqual([['isp.invoice.line.add', { invoice_id: 'the-draft', round_to: 250 }]]);
    expect(said()).toEqual([['This draft is rounded', 'This one comes to 27\u202f000\u00a0IQD.']]);
  });

  it('from before it was switched on is rounded the way the others are', async () => {
    stored = { IQD: 500 };
    const text = await show(<RoundOffer totals={[dinars(27_097)]} draft={draft} />);
    expect(text).not.toContain('Round bills to');
    await press('Round this one to 500\u00a0IQD');
    expect(written).toEqual([['isp.invoice.line.add', { invoice_id: 'the-draft', round_to: 500 }]]);
  });

  it('says why when it is refused, and goes on offering it', async () => {
    refuse = 'isp.invoice.line.add';
    await show(<RoundOffer totals={[dinars(27_097)]} draft={draft} />);
    await press('Only this one');
    expect(host.querySelector('[role="alert"]')?.textContent).toBe('That draft has been issued.');
    expect(host.textContent).toContain('Only this one');
    expect(said()).toEqual([]);
  });
});

describe('a preview that cannot be paid in notes', () => {
  it('offers the setting alone, and asks to be worked out again', async () => {
    const again = vi.fn();
    const totals = [dinars(35_000), dinars(27_097)];
    const text = await show(<RoundOffer totals={totals} onRounded={again} />);
    expect(text).toContain('1 of these bills in IQD cannot be paid in notes');
    // There is no draft yet that could be rounded alone.
    expect(text).not.toContain('Only this one');
    await press('Round bills to 250\u00a0IQD');
    expect(written.map(([method]) => method)).toEqual(['settings.set']);
    expect(again).toHaveBeenCalledTimes(1);
    // Switched on, there is nothing left to offer.
    expect(host.textContent).toBe('');
  });
});

describe('what can be paid', () => {
  it('is left alone, and so is a draft somebody has rounded', async () => {
    expect(await show(<RoundOffer totals={[dinars(27_000)]} draft={draft} />)).toBe('');
    // To what no note pays, but on purpose: a step of a hundred.
    const rounded = { id: 'the-draft', rounding: 100 };
    expect(await show(<RoundOffer totals={[dinars(27_100)]} draft={rounded} />)).toBe('');
  });
});
