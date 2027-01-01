// @vitest-environment happy-dom
/**
 * The address of the page, with the router the application uses. It renders an
 * address in a transition: what is pressed next is pressed on what is still on
 * screen, and must not undo what was asked for just before.
 */
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { createMemoryRouter, RouterProvider } from 'react-router';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { ConfigVersion, Coverage, UnsavedReport } from '@/api/types/config';
import ConfigPage from './index';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const VERSIONS: ConfigVersion[] = [3, 2, 1].map((number) => ({
  id: number * 100,
  number,
  device_id: 'd1',
  kind: 'running',
  sha256: 'abcdef0123456789',
  lines: 2,
  bytes: 30,
  first_seen: 1_700_000_000_000 + number,
  last_seen: 1_700_000_000_000 + number,
  origin: 'manual',
  pinned: false,
}));

const COVERAGE: Coverage[] = [
  {
    device_id: 'd1',
    name: 'SW1',
    profile: 'cisco_ios',
    lab: false,
    versions: 3,
    saves_itself: false,
    running: { version_id: 300, number: 3, versions: 3, fetched_at: 1, lines: 2, sha256: 'x' },
  },
  {
    device_id: 'd2',
    name: 'SW2',
    profile: 'cisco_ios',
    lab: false,
    versions: 1,
    saves_itself: false,
    running: { version_id: 900, number: 1, versions: 1, fetched_at: 1, lines: 2, sha256: 'y' },
  },
];
/** What SW2 has not saved. */
const UNSAVED: UnsavedReport = {
  devices: [
    {
      device_id: 'd2',
      name: 'SW2',
      lab: false,
      running_version_id: 900,
      startup_version_id: 901,
      added: 2,
      removed: 0,
      fetched_at: 1,
    },
  ],
  saved: 1,
  not_comparable: [],
  saves_itself: 0,
};

vi.mock('./methods', () => ({ useMethods: () => ['config.devices'] }));
vi.mock('./ConfigView', () => ({ default: () => <div /> }));
vi.mock('./data', () => {
  const idle = { isPending: false, isError: false, isFetching: false, refetch: () => undefined };
  const mutation = () => ({ isPending: false, mutate: () => undefined });
  return {
    useCoverage: () => ({ ...idle, data: COVERAGE }),
    useUnsaved: () => ({ ...idle, data: UNSAVED }),
    useUnsavedLines: () => ({ ...idle, isPending: true, data: undefined }),
    useCompare: () => ({ ...idle, isPending: true, data: undefined }),
    useBackup: () => ({ starting: false, running: false, job: null, start: () => undefined }),
    useRefreshAfterBackups: () => undefined,
    useHistory: () => ({ ...idle, data: { pages: [VERSIONS] }, hasNextPage: false, isFetchingNextPage: false }),
    useVersion: () => ({ ...idle, isPending: true, data: undefined }),
    useConfigText: () => ({ ...idle, data: { version: VERSIONS[0], text: 'hostname SW1\nvlan 10\n', redacted: true } }),
    useDiff: () => ({ ...idle, isPending: true, data: undefined }),
    useSearch: () => ({ ...idle, data: undefined }),
    useMissing: () => ({ ...idle, data: undefined }),
    usePin: mutation,
    useUnpin: mutation,
    useRestore: mutation,
  };
});

let root: Root;
let host: HTMLElement;
let router: ReturnType<typeof createMemoryRouter>;

async function open(address: string): Promise<void> {
  router = createMemoryRouter([{ path: '/config/:tab?', element: <ConfigPage /> }], {
    initialEntries: ['/config', address],
  });
  await act(async () => root.render(<RouterProvider router={router} />));
}

/** Where the router is, whether or not it is on screen yet. */
const at = () => ({
  path: router.state.location.pathname,
  ...Object.fromEntries(new URLSearchParams(router.state.location.search)),
});
const button = (name: string) =>
  [...host.querySelectorAll('button')].find(
    (entry) => (entry.getAttribute('aria-label') ?? entry.textContent) === name,
  ) as HTMLElement;
const field = () => host.querySelector('input[type="search"]') as HTMLInputElement;
const type = (value: string) => {
  Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')?.set?.call(field(), value);
  field().dispatchEvent(new Event('input', { bubbles: true }));
};
const leave = () => field().dispatchEvent(new FocusEvent('focusout', { bubbles: true }));

beforeEach(() => {
  vi.useFakeTimers();
  host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
});

afterEach(() => {
  act(() => root.unmount());
  host.remove();
  vi.useRealTimers();
});

describe('the address of the page', () => {
  it.each([
    ['the search of all devices', '/config/search?q=vlan', 'Regex'],
    ['the search in one text', '/config/history?device=d1&view=text&q=vlan', 'Regular expression'],
  ])('counts two buttons of %s that are pressed one right after the other', async (_, from, regex) => {
    await open(from);
    const before = at();
    await act(async () => {
      button(regex).click();
      button('Match case').click();
    });
    expect(at()).toEqual({ ...before, regex: '1', case: '1' });
  });

  it('does not take back what was opened right after something was typed', async () => {
    await open('/config/history?device=d1&view=text');
    await act(async () => type('vlan'));
    const boxes = [...host.querySelectorAll<HTMLInputElement>('input[type="checkbox"]')];
    await act(async () => {
      leave();
      boxes[0]?.click();
    });
    // The field's moment is over while the comparison is asked for and not yet on screen.
    await act(async () => {
      boxes[2]?.click();
      vi.advanceTimersByTime(1000);
    });
    expect(at()).toEqual({ path: '/config/history', device: 'd1', version: '300', against: '100', q: 'vlan' });
  });

  it.each([
    ['of all devices', '/config/search?device=d1', 'History', '/config/history'],
    ['in one text', '/config/history?device=d1&view=text', 'Search', '/config/search'],
  ])('takes a search %s along to the tab that is pressed right after it, and stays there', async (_, from, tab, path) => {
    await open(from);
    await act(async () => type('ntp server'));
    await act(async () => {
      leave();
      button(tab).click();
      vi.advanceTimersByTime(1000);
    });
    expect(at()).toEqual({ path, device: 'd1', q: 'ntp server' });
  });

  it('leads to the history of a device when it names one and no tab', async () => {
    await open('/config?device=d1');
    expect(host.querySelector('[role="tab"][aria-selected="true"]')?.textContent).toBe('History');
    expect(host.querySelectorAll('[data-testid="version-row"]')).toHaveLength(3);
  });

  it('forgets what was open in a history when another tab is opened, but not the device', async () => {
    await open('/config/history?device=d1&version=200&against=100&q=vlan');
    await act(async () => button('Intended').click());
    expect(at()).toEqual({ path: '/config/intended', device: 'd1', q: 'vlan' });
  });
});

describe('the list of devices', () => {
  const choose = (name: string) => {
    const row = [...host.querySelectorAll('tbody tr')].find((entry) => entry.textContent?.includes(name))!;
    return act(async () => row.querySelector<HTMLInputElement>('input[type="checkbox"]')!.click());
  };

  it('leads to the comparison of the two that were chosen', async () => {
    await open('/config/backups');
    await choose('SW1');
    expect(host.querySelector('[data-testid="compare-pair"]')).toBeNull();
    await choose('SW2');
    await act(async () => button('Compare SW1 with SW2').click());
    expect(at()).toEqual({ path: '/config/history', device: 'd1', view: 'device', with: 'd2' });
  });

  it('leads from a device that has not saved to the lines it has not saved', async () => {
    await open('/config/backups');
    await act(async () => button('Show the unsaved lines of SW2').click());
    expect(at()).toEqual({ path: '/config/history', device: 'd2', view: 'unsaved' });
  });
});
