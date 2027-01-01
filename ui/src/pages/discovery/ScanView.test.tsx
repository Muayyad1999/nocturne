// @vitest-environment happy-dom
/**
 * A scan that is open while it runs, against an engine that is a few lines of
 * test. It answers as `discovery.scan_get` does: what the scan holds, where
 * each find stands now, and only what the filter lets through. What a filter
 * lets through is the engine's to say, so the table must not add to it from
 * what streamed in; and what streamed in last must not be missing from it.
 * The records are recorded ones; one that is changed for a case says so where
 * it is made.
 */

import { QueryClientProvider } from '@tanstack/react-query';
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { MemoryRouter } from 'react-router';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { RpcError } from '@/api/errors';
import type { AppEvent } from '@/api/events';
import { createQueryClient } from '@/api/queryClient';
import type { Found, Scan } from '@/api/types/discovery';
import { standing } from './reading';
import { CRAWL_SCAN, RUNNING_JOB, RUNNING_SCAN, SWEEP_NEW, SWEEP_SCAN } from './recorded.fixture';
import { ScanView } from './ScanView';

const engine = vi.hoisted(() => ({
  scan: null as unknown,
  hosts: [] as unknown[],
  reads: 0,
  handlers: new Map<string, Set<(event: AppEvent<never>) => void>>(),
}));

vi.mock('@/api/client', () => ({
  rpc: (method: string, params: { only_new?: boolean; query?: string } | null) => {
    if (method === 'discovery.scan_get') {
      engine.reads += 1;
      if (engine.scan === null) return Promise.reject(new RpcError('not_found', 'no scan with that id'));
      const hosts = (engine.hosts as Found[])
        .filter((host) => !params?.only_new || standing(host) === 'new')
        .filter((host) => !params?.query || host.address.includes(params.query));
      return Promise.resolve({ scan: engine.scan, hosts, total: hosts.length });
    }
    if (method === 'jobs.get') return Promise.resolve(RUNNING_JOB);
    if (method === 'app.methods') return Promise.resolve([]);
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
  vi.useFakeTimers();
  engine.scan = RUNNING_SCAN;
  engine.hosts = [];
  engine.reads = 0;
  engine.handlers.clear();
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
  vi.useRealTimers();
});

/** Lets this much time pass, and everything that was waiting for it happen. */
async function pass(ms: number): Promise<void> {
  await act(() => vi.advanceTimersByTimeAsync(ms));
}

async function open(scan: Scan): Promise<void> {
  engine.scan = scan;
  act(() => {
    root?.render(
      <QueryClientProvider client={createQueryClient()}>
        <MemoryRouter>
          <ScanView scanId={scan.id} searchRef={{ current: null }} onNewScan={() => undefined} />
        </MemoryRouter>
      </QueryClientProvider>,
    );
  });
  await pass(100);
}

function publish(topic: string, payload: unknown): void {
  for (const handler of engine.handlers.get(topic) ?? []) {
    handler({ topic, payload: payload as never, at: Date.now() });
  }
}

/** A recorded find at another address of the block, held and announced as the engine does it. */
function answers(address: string): Found {
  const found: Found = { ...SWEEP_NEW, address };
  engine.hosts.push(found);
  act(() => publish('discovery.found', { scan_id: RUNNING_SCAN.id, host: found }));
  return found;
}

/** What the inventory took of it since. */
function becomesManaged(address: string): void {
  engine.hosts = (engine.hosts as Found[]).map((found) =>
    found.address === address ? { ...found, device_id: 'dev-1', device_name: 'SW1' } : found,
  );
}

function shown(): string[] {
  return [...document.querySelectorAll<HTMLElement>('tr[data-row]')].map((line) => line.dataset.row ?? '');
}

async function onlyNew(): Promise<void> {
  const box = [...document.querySelectorAll('label')].find((label) => label.textContent === 'Only new');
  if (!box) throw new Error('no "Only new"');
  act(() => box.click());
  await pass(100);
}

async function search(text: string): Promise<void> {
  const field = document.querySelector<HTMLInputElement>('input[aria-label="Search the finds"]');
  if (!field) throw new Error('no search field');
  act(() => {
    // As typing does it: React hears of a value it did not set itself.
    Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')?.set?.call(field, text);
    field.dispatchEvent(new Event('input', { bubbles: true }));
  });
  await pass(100);
}

describe('a crawl that was told of more than it may probe', () => {
  it('says so over its finds', async () => {
    await open({ ...CRAWL_SCAN, planned: CRAWL_SCAN.found + 40 });
    expect(host?.textContent).toContain('named 40 more addresses than a crawl may probe');
  });
});

describe('a crawl that brought no finds', () => {
  const none: Scan = { ...CRAWL_SCAN, planned: 0, probed: 0, found: 0, identified: 0, new: 0, probes_sent: 0 };

  it('says that nobody was named by a device that was read', async () => {
    await open({ ...none, devices_read: 1, devices_failed: 0 });
    expect(host?.textContent).toContain('The devices read named nobody');
    expect(host?.textContent).not.toContain('could not be read');
  });

  it('says nothing of the kind when none could be: who they know is not known', async () => {
    await open({ ...none, devices_read: 0, devices_failed: 1 });
    expect(host?.textContent).toContain('No device could be read');
    expect(host?.textContent).toContain('1 device could not be read, so what it knows is missing here');
    expect(host?.textContent).not.toContain('named nobody');
  });
});

describe('a crawl that ended before it found anything', () => {
  const none: Scan = { ...CRAWL_SCAN, planned: 0, probed: 0, found: 0, identified: 0, new: 0, probes_sent: 0 };

  it('says so, and nothing about devices it never asked', async () => {
    // As the engine closes it when the application was closed meanwhile.
    await open({ ...none, state: 'failed', error: 'Nocturne was closed', devices_read: null, devices_failed: null });
    expect(host?.textContent).toContain('Failed before it found anything');
    expect(host?.textContent).not.toContain('named nobody');
  });

  it('does not take a stop for devices that could not be read', async () => {
    await open({ ...none, state: 'cancelled', devices_read: 0, devices_failed: 0 });
    expect(host?.textContent).toContain('Stopped before it found anything');
    expect(host?.textContent).not.toContain('could be read');
  });
});

describe('a scan of a machine that can send no ping', () => {
  it('says over its finds what may be missing, and why', async () => {
    await open({ ...SWEEP_SCAN, no_echo: 'no way is left to send one' });
    expect(host?.textContent).toContain(
      'a host that answers only to ping is missing here: no way is left to send one.',
    );
  });

  it('is not said of one that could', async () => {
    await open(SWEEP_SCAN);
    expect(host?.textContent).not.toContain('Echo requests could not be sent');
  });
});

describe('a scan that is deleted in another window', () => {
  it('is not left standing as if it were still kept', async () => {
    engine.hosts = [SWEEP_NEW];
    await open({ ...RUNNING_SCAN, state: 'finished' });
    expect(shown()).toEqual([SWEEP_NEW.address]);
    engine.scan = null;
    act(() => publish('discovery.scans_changed', { deleted: 1 }));
    await pass(1_000);
    expect(host?.textContent).toContain('This scan is no longer kept');
    expect(shown()).toEqual([]);
  });
});

describe('the finds that are ticked', () => {
  it('are all that were, whatever the search lists now', async () => {
    engine.hosts = ['127.77.1.2', '127.77.1.3', '127.77.2.2', '127.77.2.3'].map((address) => ({ ...SWEEP_NEW, address }));
    await open({ ...RUNNING_SCAN, state: 'finished' });
    const tickAll = () => act(() => document.querySelector<HTMLElement>('[aria-label="Select all rows"]')?.click());
    const selected = () => document.querySelector('[aria-label="Actions for the selected finds"]')?.textContent;

    await search('127.77.1.');
    tickAll();
    await search('127.77.2.');
    // What is acted on is what is on screen, and none of these is ticked yet.
    expect(selected()).toBeUndefined();
    tickAll();
    expect(selected()).toContain('2 selected');
    await search('');
    expect(selected()).toContain('4 selected');
  });
});

describe('a scan that is open while it runs', () => {
  it('lists what answers as it is announced, without reading the scan again', async () => {
    await open(RUNNING_SCAN);
    const reads = engine.reads;
    answers('127.77.1.3');
    answers('127.77.1.2');
    await pass(0);
    expect(shown()).toEqual(['127.77.1.2', '127.77.1.3']);
    expect(engine.reads).toBe(reads);
  });

  it('does not list what another scan finds at the same time', async () => {
    await open(RUNNING_SCAN);
    act(() =>
      publish('discovery.found', { scan_id: 'another', host: { ...SWEEP_NEW, address: '127.99.0.1' } }),
    );
    answers('127.77.1.2');
    await pass(0);
    expect(shown()).toEqual(['127.77.1.2']);
  });

  it('lists what is new only as long as it is', async () => {
    await open(RUNNING_SCAN);
    await onlyNew();
    answers('127.77.1.2');
    answers('127.77.1.3');
    await pass(2_000);
    expect(shown()).toEqual(['127.77.1.2', '127.77.1.3']);

    // Somebody adds one of them, here or in another window.
    becomesManaged('127.77.1.2');
    act(() => publish('devices.changed', {}));
    await pass(2_000);
    expect(shown()).toEqual(['127.77.1.3']);
  });

  it('does not miss the last of a burst while a search is typed', async () => {
    await open(RUNNING_SCAN);
    await search('127.77.1.');
    const reads = engine.reads;
    for (let last = 1; last <= 12; last += 1) {
      answers(`127.77.1.${last}`);
      await pass(50);
    }
    await pass(2_000);
    expect(shown()).toHaveLength(12);
    // Twelve answers in six tenths of a second are not twelve reads.
    expect(engine.reads - reads).toBeLessThanOrEqual(3);
  });
});
