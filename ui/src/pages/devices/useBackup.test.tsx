// @vitest-environment happy-dom
/**
 * What is said about a backup when its job is over: the two places that start
 * one (the list of devices and Configuration) must not call it a success, or
 * unfinished, when it ran to its end and saved nothing.
 */

import { QueryClientProvider } from '@tanstack/react-query';
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, expect, test, vi } from 'vitest';
import { createQueryClient } from '@/api/queryClient';
import { useToasts } from '@/design/Toast/toasts';
import { useBackup as useConfigBackup } from '../config/data';
import { useBackup } from './useCollect';

const ids = ['sw1', 'sw2', 'sw3', 'sw4', 'sw5', 'sw6'];
const backend = vi.hoisted(() => ({ job: {} as Record<string, unknown> }));

vi.mock('@/api/client', () => ({
  rpc: vi.fn(async (method: string) => (method === 'jobs.get' ? backend.job : { job_id: 'job1' })),
  subscribe: () => () => undefined,
}));

let root: Root;
let start: (ids: readonly string[]) => void;

function Screen({ use }: { use: typeof useBackup | typeof useConfigBackup }) {
  start = use().start;
  return null;
}

/** The title and the description of the one thing said about `job`. */
async function said(use: typeof useBackup | typeof useConfigBackup, job: Record<string, unknown>) {
  backend.job = { id: 'job1', title: 'Back up 6 devices', device_ids: ids, log: [], ...job };
  act(() =>
    root.render(
      <QueryClientProvider client={createQueryClient()}>
        <Screen use={use} />
      </QueryClientProvider>,
    ),
  );
  act(() => start(['sw1', 'sw2']));
  await act(() => new Promise((resolve) => setTimeout(resolve, 50)));
  return useToasts.getState().toasts.map((item) => [item.tone, item.title, item.description]);
}

beforeEach(() => {
  (globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
  useToasts.setState({ toasts: [], history: [], unread: 0 });
  root = createRoot(document.createElement('div'));
});

afterEach(() => act(() => root.unmount()));

const allFailed = {
  state: 'failed',
  error: 'all 6 failed',
  failed: ids,
  result: { backed_up: 0, failed: ids.map((id) => ({ device_id: id })) },
};

test('a backup in which all failed saved nothing, and both pages say so', async () => {
  expect(await said(useBackup, allFailed)).toEqual([['warning', 'Nothing was backed up', 'all 6 failed']]);
});

test('the same on the page of the configurations', async () => {
  expect(await said(useConfigBackup, allFailed)).toEqual([['error', 'Nothing was backed up', 'all 6 failed']]);
});

const skippedOne = {
  state: 'failed',
  error: '5 of 6 failed, 1 skipped; it worked for none',
  failed: ids.slice(1),
  result: { backed_up: 0, skipped: [{ device_id: 'sw1' }], failed: ids.slice(1) },
};

test('a backup that skipped one and failed for the rest saved nothing either', async () => {
  expect(await said(useBackup, skippedOne)).toEqual([['warning', 'Nothing was backed up', skippedOne.error]]);
});

test('the same of one skipped on the page of the configurations', async () => {
  expect(await said(useConfigBackup, skippedOne)).toEqual([['error', 'Nothing was backed up', skippedOne.error]]);
});

test('a backup that stopped half way is still one that did not finish', async () => {
  const stopped = { state: 'failed', error: 'the store is full', failed: [] };
  expect(await said(useBackup, stopped)).toEqual([['warning', 'The backup did not finish', 'the store is full']]);
});

test('a backup in which one failed is no plain success in the list of devices', async () => {
  const some = { state: 'succeeded', message: '1 of 6 failed', failed: ['sw1'] };
  expect(await said(useBackup, some)).toEqual([['warning', 'Back up 6 devices', '1 of 6 failed']]);
});

const error = '4 of 6 failed: the credential vault is locked; enter the master password to continue';
const lockedUnder = { state: 'failed', error, failed: ids.slice(2), result: { backed_up: 2, failed: ids.slice(2) } };

test('a backup the vault was locked under says why, and not that nothing was saved', async () => {
  expect(await said(useBackup, lockedUnder)).toEqual([['warning', 'The backup did not finish', error]]);
});

test('the same of a locked vault on the page of the configurations', async () => {
  expect(await said(useConfigBackup, lockedUnder)).toEqual([['error', 'The backup did not finish', error]]);
});
