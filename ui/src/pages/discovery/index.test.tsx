// @vitest-environment happy-dom
/**
 * The page and its list of scans, against an engine that is a few lines of
 * test: somebody else scans too (a second window, another person on the same
 * server, the assistant), so the list moves while one of them is being read;
 * and a scan is deleted once the question is answered, not before.
 */

import { QueryClientProvider } from '@tanstack/react-query';
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { MemoryRouter, Route, Routes } from 'react-router';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { AppEvent } from '@/api/events';
import { createQueryClient } from '@/api/queryClient';
import type { Scan } from '@/api/types/discovery';
import { ConfirmHost } from '@/design/Dialog';
import DiscoveryPage from './index';
import { RUNNING_SCAN, SNMP_ONLY_SCAN, SWEEP_NEW, SWEEP_SCAN } from './recorded.fixture';

const engine = vi.hoisted(() => ({
  scans: [] as unknown[],
  /** The scans it was asked to delete. */
  deleted: [] as string[],
  handlers: new Map<string, Set<(event: AppEvent<never>) => void>>(),
}));

vi.mock('@/api/client', () => ({
  rpc: (method: string, params: { scan_id?: string; scan_ids?: string[] } | null) => {
    if (method === 'app.methods') return Promise.resolve(['discovery.scan']);
    if (method === 'discovery.scans') return Promise.resolve([...engine.scans]);
    if (method === 'discovery.scan_get') {
      const scan = (engine.scans as Scan[]).find((kept) => kept.id === params?.scan_id);
      return Promise.resolve({ scan, hosts: [SWEEP_NEW], total: 1 });
    }
    if (method === 'discovery.scan_delete') {
      engine.deleted.push(...(params?.scan_ids ?? []));
      return Promise.resolve({ deleted: params?.scan_ids?.length });
    }
    return new Promise(() => {});
  },
  subscribe: (topic: string, handler: (event: AppEvent<never>) => void) => {
    const handlers = engine.handlers.get(topic) ?? new Set();
    engine.handlers.set(topic, handlers.add(handler));
    return () => handlers.delete(handler);
  },
}));

let root: Root | null = null;
let host: HTMLElement | null = null;

beforeEach(() => {
  (globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
  engine.handlers.clear();
  engine.deleted = [];
  host = document.createElement('div');
  host.id = 'root';
  document.body.append(host);
  root = createRoot(host);
});

afterEach(() => {
  act(() => root?.unmount());
  host?.remove();
  root = null;
  host = null;
});

/** Waits for the page to have taken an answer in, however long this machine is about it. */
async function until(seen: () => boolean): Promise<void> {
  for (let waited = 0; !seen(); waited += 1) {
    if (waited > 2_000) throw new Error(`never seen; the page says: ${host?.textContent}`);
    await act(() => new Promise((resolve) => setTimeout(resolve, 1)));
  }
}

const opened = () => document.querySelector('#discovery-scan-title')?.textContent;
const listed = () => document.querySelectorAll('ul[aria-label="Scans kept"] > li').length;

async function openPage(scans: Scan[]): Promise<void> {
  engine.scans = scans;
  act(() => {
    root?.render(
      <QueryClientProvider client={createQueryClient()}>
        <MemoryRouter initialEntries={['/discovery']}>
          <Routes>
            <Route path="discovery/:id?" element={<DiscoveryPage />} />
          </Routes>
          <ConfirmHost />
        </MemoryRouter>
      </QueryClientProvider>,
    );
  });
  await until(() => opened() !== undefined);
}

/** The scans kept are these now, and the engine says that they changed. */
function become(scans: Scan[], payload: unknown): void {
  engine.scans = scans;
  act(() => {
    for (const handler of engine.handlers.get('discovery.scans_changed') ?? []) {
      handler({ topic: 'discovery.scans_changed', payload: payload as never, at: Date.now() });
    }
  });
}

describe('the scan that is open when somebody else starts one', () => {
  it('stays open with what is ticked in it, and the new one joins the list', async () => {
    await openPage([SWEEP_SCAN]);
    expect(opened()).toBe(SWEEP_SCAN.targets);
    await until(() => document.querySelector('[aria-label="Select all rows"]') !== null);
    act(() => document.querySelector<HTMLElement>('[aria-label="Select all rows"]')?.click());

    become([RUNNING_SCAN, SWEEP_SCAN], { started: RUNNING_SCAN.id });
    await until(() => listed() === 2);
    expect(opened()).toBe(SWEEP_SCAN.targets);
    expect(document.querySelector('[aria-label="Actions for the selected finds"]')?.textContent).toContain('1 selected');
  });

  it('gives way to the newest when it is deleted', async () => {
    await openPage([SWEEP_SCAN, SNMP_ONLY_SCAN]);
    expect(opened()).toBe(SWEEP_SCAN.targets);
    become([SNMP_ONLY_SCAN], { deleted: 1 });
    await until(() => opened() === SNMP_ONLY_SCAN.targets);
  });
});

describe('deleting a scan', () => {
  const press = (name: string) => {
    const button = [...document.querySelectorAll('button')].find(
      (entry) => (entry.getAttribute('aria-label') ?? entry.textContent) === name,
    );
    if (!button) throw new Error(`no button ${name}`);
    act(() => button.click());
  };
  const asked = () => document.querySelector('[role="dialog"]') !== null;

  it('waits for the answer, and a no keeps it', async () => {
    await openPage([SWEEP_SCAN, SNMP_ONLY_SCAN]);
    press(`Delete the sweep of ${SWEEP_SCAN.targets}`);
    await until(asked);
    expect(engine.deleted).toEqual([]);
    press('Cancel');
    await until(() => !asked());

    // The one that is meant next is deleted, and by then a deletion the "no"
    // had not stopped would have been sent as well.
    press(`Delete the sweep of ${SNMP_ONLY_SCAN.targets}`);
    await until(asked);
    press('Delete the scan');
    await until(() => engine.deleted.includes(SNMP_ONLY_SCAN.id));
    expect(engine.deleted).toEqual([SNMP_ONLY_SCAN.id]);
  });
});
