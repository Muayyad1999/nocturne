// @vitest-environment happy-dom
/** What the device page says of a table a device does not have, and where else it is to be had. */

import { QueryClientProvider, type QueryClient } from '@tanstack/react-query';
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { createQueryClient } from '@/api/queryClient';
import type { CollectAbsence } from '@/api/types/core';
import { Absent } from './Absent';

const backend = vi.hoisted(() => ({
  rpc: vi.fn<(method: string, params?: unknown) => Promise<unknown>>(),
  confirm: vi.fn<(question: { description?: unknown }) => Promise<boolean>>(),
}));

vi.mock('@/api/client', () => ({
  rpc: backend.rpc,
  subscribe: () => () => undefined,
}));

vi.mock('@/design/Dialog', () => ({ confirm: backend.confirm }));

let queryClient: QueryClient;
let root: Root;
let host: HTMLElement;
let monitoring: Record<string, unknown>;

const absence = (over: Partial<CollectAbsence> = {}): CollectAbsence => ({
  device_id: 'a',
  kind: 'mac_table',
  source: 'snmp',
  at: Date.now() - 60_000,
  message: 'the agent has no MAC address table.',
  over_cli: false,
  ...over,
});

async function shown(what: CollectAbsence): Promise<string> {
  await act(async () => {
    root.render(
      <QueryClientProvider client={queryClient}>
        <Absent absence={what} />
      </QueryClientProvider>,
    );
  });
  // The setting arrives a moment after the sentence.
  await act(async () => void (await new Promise((done) => setTimeout(done, 20))));
  return host.textContent ?? '';
}

const offer = () => host.querySelector('button');

/** Every value written to the settings. */
const written = () =>
  backend.rpc.mock.calls.filter(([method]) => method === 'settings.set').map(([, params]) => params);

beforeEach(() => {
  (globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
  queryClient = createQueryClient();
  monitoring = { tables_over_cli: false, cli_interval_s: 300, tables_interval_s: 300 };
  backend.rpc.mockReset();
  backend.confirm.mockReset();
  backend.rpc.mockImplementation(async (method, params) => {
    if (method === 'settings.set') Object.assign(monitoring, (params as { value: object }).value);
    return { ...monitoring };
  });
  host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
});

afterEach(() => {
  act(() => root.unmount());
  host.remove();
  queryClient.clear();
});

it('says who was asked and what it does not have, and offers nothing where there is nothing else', async () => {
  const text = await shown(absence());
  expect(text).toContain('over SNMP, and has none to give: the agent has no MAC address table.');
  expect(text).not.toContain('..');
  expect(text).not.toContain('command line');
  expect(offer()).toBeNull();
  expect(backend.rpc, 'the setting is nobody’s question here').not.toHaveBeenCalled();
});

it('says that the command line was tried in vain, and sends nobody there', async () => {
  const text = await shown(absence({ nor_over_cli: Date.now() - 3_600_000 }));
  expect(text).toContain('MAC address table. Its command line had none either, ');
  expect(offer()).toBeNull();
});

it('says that the command line has it, and what it costs to have it read there', async () => {
  const text = await shown(absence({ over_cli: true }));
  expect(text).toContain('Its command line can say it. Collect it to sign in once.');

  backend.confirm.mockResolvedValueOnce(false);
  await act(async () => offer()?.click());
  const question = backend.confirm.mock.calls[0]?.[0].description as string;
  expect(question).toContain('signs in to each device');
  expect(question).toContain('every 5 minutes, not only to this one');
  expect(written(), 'nobody said yes').toEqual([]);

  backend.confirm.mockResolvedValueOnce(true);
  await act(async () => offer()?.click());
  expect(written()).toEqual([{ section: 'monitoring', value: { tables_over_cli: true } }]);
});

it('does not offer what is switched on already, or what it cannot know', async () => {
  monitoring = { tables_over_cli: true };
  expect(await shown(absence({ over_cli: true }))).toContain('Collect it to sign in now.');
  expect(offer()).toBeNull();

  // A build without monitoring has no such setting.
  queryClient.clear();
  monitoring = {};
  await shown(absence({ over_cli: true, at: Date.now() }));
  expect(offer()).toBeNull();
});
