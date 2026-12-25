// @vitest-environment happy-dom
/**
 * The new-scan drawer as a person fills it in, against an engine that is a few
 * lines of test: what is chosen is what is sent, and what nobody has said yet
 * is not claimed.
 */

import { QueryClientProvider } from '@tanstack/react-query';
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { createQueryClient } from '@/api/queryClient';
import type { DiscoverySettings } from '@/api/types/discovery';
import { SETTINGS, SUGGESTIONS } from './recorded.fixture';
import { ScanDrawer } from './ScanDrawer';

const engine = vi.hoisted(() => ({
  settings: (): Promise<unknown> => new Promise(() => {}),
  suggestions: undefined as unknown,
  crawls: [] as { seed_device_ids: string[]; depth: number }[],
}));

/** Four access switches in two buildings, as far as the drawer reads a device. */
const DEVICES = ['north-1', 'north-2', 'south-1', 'south-2'].map((name, index) => ({
  id: `id-${name}`,
  name,
  address: `10.0.0.${index + 1}`,
  site: name.split('-')[0],
  role: 'access',
  lab: null,
}));

vi.mock('@/api/client', () => ({
  rpc: (method: string, params: unknown) => {
    if (method === 'devices.list') return Promise.resolve(DEVICES);
    if (method === 'credentials.list') return Promise.resolve([]);
    if (method === 'settings.get') return engine.settings();
    if (method === 'discovery.suggest') return Promise.resolve(engine.suggestions);
    if (method === 'discovery.crawl') {
      engine.crawls.push(params as (typeof engine.crawls)[number]);
      return Promise.resolve({ job_id: 'job', scan_id: 'scan' });
    }
    return new Promise(() => {});
  },
  subscribe: () => () => undefined,
}));

let root: Root | null = null;
let host: HTMLElement | null = null;
let client = createQueryClient();

beforeEach(() => {
  (globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
  engine.settings = () => Promise.resolve(SETTINGS);
  engine.suggestions = SUGGESTIONS;
  engine.crawls = [];
  client = createQueryClient();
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
    if (waited > 2_000) throw new Error(`never seen; the page says: ${document.body.textContent}`);
    await act(() => new Promise((resolve) => setTimeout(resolve, 1)));
  }
}

function render(open: boolean): void {
  act(() => {
    root?.render(
      <QueryClientProvider client={client}>
        <ScanDrawer open={open} kind="crawl" targets="" onClose={() => undefined} onStarted={() => undefined} />
      </QueryClientProvider>,
    );
  });
}

/** Opens the drawer for a crawl, and waits for the devices it offers. */
async function open(): Promise<HTMLElement> {
  render(true);
  await until(() => document.body.textContent?.includes('south-2') === true);
  const drawer = document.querySelector<HTMLElement>('[role="dialog"]');
  if (!drawer) throw new Error('the drawer is not open');
  return drawer;
}

function find(drawer: HTMLElement, text: string): void {
  const field = drawer.querySelector<HTMLInputElement>('input[aria-label="Find devices to start from"]');
  if (!field) throw new Error('no search field');
  act(() => {
    // As typing does it: React hears of a value it did not set itself.
    Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')?.set?.call(field, text);
    field.dispatchEvent(new Event('input', { bubbles: true }));
  });
}

function click(drawer: HTMLElement, selector: string): void {
  const box = drawer.querySelector<HTMLElement>(selector);
  if (!box) throw new Error(`no ${selector}`);
  act(() => box.click());
}

const ALL = '[aria-label="Select all rows"]';

function startCrawl(drawer: HTMLElement): void {
  const start = [...drawer.querySelectorAll('button')].find((button) => button.textContent === 'Start the crawl');
  if (!start) throw new Error('no button to start the crawl');
  act(() => start.click());
}

describe('the devices a crawl starts from', () => {
  it('are all that were ticked, whatever the search lists now', async () => {
    const drawer = await open();
    find(drawer, 'north');
    click(drawer, ALL);
    find(drawer, 'south');
    click(drawer, ALL);
    expect(drawer.textContent).toContain('4 devices chosen');

    // Taking back the ones that are listed takes back only those.
    click(drawer, ALL);
    expect(drawer.textContent).toContain('2 devices chosen');

    startCrawl(drawer);
    await until(() => engine.crawls.length > 0);
    expect(engine.crawls.map((crawl) => [...crawl.seed_device_ids].sort())).toEqual([['id-north-1', 'id-north-2']]);
  });
});

describe('how deep a crawl goes', () => {
  it('is no more than the settings allow, each time the drawer is opened', async () => {
    engine.settings = () => Promise.resolve({ ...SETTINGS, max_crawl_depth: 1 });
    // The page has the drawer from the start, closed, and has read the
    // settings long before somebody opens it.
    render(false);
    await until(() => client.getQueriesData({}).some(([, data]) => (data as DiscoverySettings)?.max_crawl_depth === 1));
    for (const opening of [1, 2]) {
      const drawer = await open();
      click(drawer, ALL);
      startCrawl(drawer);
      await until(() => engine.crawls.length === opening);
      expect(engine.crawls.at(-1)?.depth).toBe(1);
      render(false);
    }
  });
});

describe('what the settings say of public address space', () => {
  it('is a choice when they allow it, and a sentence when they do not', async () => {
    engine.settings = () => Promise.resolve({ ...SETTINGS, allow_public: true });
    const allowed = await open();
    await until(() => allowed.textContent.includes('Also probe addresses outside private space'));

    act(() => root?.unmount());
    root = createRoot(host as HTMLElement);
    client = createQueryClient();
    engine.settings = () => Promise.resolve({ ...SETTINGS, allow_public: false });
    const refused = await open();
    await until(() => refused.textContent.includes('public scans are off'));
  });

  it('is not claimed while nobody knows it', async () => {
    engine.settings = () => new Promise(() => {});
    expect((await open()).textContent).not.toContain('public scans are off');

    act(() => root?.unmount());
    root = createRoot(host as HTMLElement);
    client = createQueryClient();
    engine.settings = () => Promise.reject(new Error('the database is locked'));
    const drawer = await open();
    await until(() => drawer.textContent.includes('The settings could not be read (the database is locked)'));
    expect(drawer.textContent).not.toContain('public scans are off');
  });
});
