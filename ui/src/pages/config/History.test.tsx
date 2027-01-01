// @vitest-environment happy-dom
/**
 * The history as somebody walks through it: what a version opens on, what two
 * ticks compare, where a link leads. The engine is stood in for; the address
 * is the real one, so Back and a copied link are what they are in the browser.
 */
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { MemoryRouter, useLocation, useNavigate, useSearchParams } from 'react-router';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { ConfigVersion, Coverage, DiffResult, UnsavedReport } from '@/api/types/config';
import { RpcError } from '@/api/errors';
import { historyPath, readPlace } from './place';
import { HistoryTab } from './History';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const HOUR = 3_600_000;

function version(number: number, partial: Partial<ConfigVersion> = {}): ConfigVersion {
  return {
    id: number * 100,
    number,
    device_id: 'd1',
    kind: 'running',
    sha256: 'abcdef0123456789',
    lines: 115,
    bytes: 4096,
    first_seen: Date.now() - (10 - number) * HOUR,
    last_seen: Date.now() - (9 - number) * HOUR,
    origin: 'scheduled',
    pinned: false,
    ...(number > 1 ? { previous_id: (number - 1) * 100, previous_number: number - 1, added: 1, removed: 1 } : {}),
    ...partial,
  };
}

const engine = vi.hoisted(() => ({
  listed: [] as unknown[],
  byId: {} as Record<number, unknown>,
  /** Why a version cannot be asked for by its id, while that is so. */
  refusal: null as Error | null,
  diffs: [] as [number | null, number | null][],
  /** What was compared between two devices. */
  compared: [] as unknown[],
}));
vi.mock('./data', () => {
  const idle = { isPending: false, isError: false, isFetching: false, refetch: () => undefined };
  const mutation = () => ({ isPending: false, mutate: () => undefined });
  return {
    useHistory: (deviceId: string | null) => ({
      ...idle,
      isPending: deviceId === null,
      data: deviceId === null ? undefined : { pages: [engine.listed] },
      hasNextPage: false,
      isFetchingNextPage: false,
      fetchNextPage: () => undefined,
    }),
    useVersion: (id: number | null) =>
      engine.refusal && id !== null
        ? { ...idle, isError: true, error: engine.refusal, refetch: () => (engine.refusal = null) }
        : {
            ...idle,
            isPending: id === null,
            data: id === null ? undefined : [engine.byId[id]].filter(Boolean),
          },
    useDiff: (a: number | null, b: number | null) => {
      if (engine.diffs.at(-1)?.join() !== [a, b].join()) engine.diffs.push([a, b]);
      return { ...idle, data: a === null || b === null ? undefined : diff(a, b) };
    },
    useConfigText: (id: number) => ({
      ...idle,
      data: { version: version(id / 100), text: `hostname SW1-${id}\n`, redacted: true },
    }),
    useUnsavedLines: () => ({ ...idle, data: diff(1, 2) }),
    useCompare: (params: unknown) => {
      if (params) engine.compared.push(params);
      return { ...idle, data: diff(1, 2) };
    },
    useDeletionPlan: () => ({
      ...idle,
      data: {
        deleted: 1,
        kept_pinned: [],
        kept_newest: [],
        dry_run: true,
        versions: [{ id: 200, number: 2, kind: 'running', lines: 1, first_seen: 1 }],
      },
    }),
    useDeleteVersions: () => ({
      isPending: false,
      mutate: (_: unknown, handlers: { onSuccess: (result: unknown) => void }) =>
        handlers.onSuccess({
          deleted: 1,
          kept_pinned: [],
          kept_newest: [],
          dry_run: false,
          versions: [{ id: 200, number: 2, kind: 'running', lines: 1, first_seen: 1 }],
        }),
    }),
    usePin: mutation,
    useUnpin: mutation,
    useRestore: mutation,
  };
});
vi.mock('./ConfigView', () => ({ default: () => <div data-testid="config-view" /> }));

function diff(a: number, b: number): DiffResult {
  return {
    a: version(a / 100),
    b: version(b / 100),
    redacted: true,
    sections: [],
    diff: { added: 1, removed: 0, lines: [{ tag: '+', text: `vlan ${b}`, new_line: 1 }] },
  };
}

const COVERAGE: Coverage[] = [
  {
    device_id: 'd1',
    name: 'SW1',
    profile: 'cisco_ios',
    lab: false,
    versions: 7,
    saves_itself: false,
    running: { version_id: 400, number: 4, versions: 4, fetched_at: 1, lines: 115, sha256: 'x' },
    startup: { version_id: 401, number: 3, versions: 3, fetched_at: 1, lines: 115, sha256: 'x' },
  },
];

let root: Root;
let host: HTMLElement;
let address = '';
let back: () => void = () => undefined;
let canRestore = true;
let coverage = COVERAGE;
const onBackUp = vi.fn();

/** The tab between the address and itself, the way `index.tsx` puts it there. */
function Page({ unsaved }: { unsaved?: UnsavedReport }) {
  const [search] = useSearchParams();
  const location = useLocation();
  const navigate = useNavigate();
  address = `${location.pathname}${location.search}`;
  back = () => void navigate(-1);
  const place = readPlace(search);
  return (
    <HistoryTab
      coverage={coverage}
      loading={false}
      place={place}
      go={(changes, how) =>
        void navigate(historyPath({ ...place, ...changes, device: changes.device ?? place.device ?? '' }), {
          replace: how === 'refine',
        })
      }
      unsaved={unsaved}
      canRestore={canRestore}
      onBackUp={onBackUp}
      backingUp={false}
    />
  );
}

beforeEach(() => {
  localStorage.clear();
  canRestore = true;
  coverage = COVERAGE;
  engine.listed = [version(4), version(3), version(2), version(1)];
  engine.byId = {};
  engine.refusal = null;
  engine.diffs = [];
  engine.compared = [];
  host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
});

afterEach(() => {
  act(() => root.unmount());
  host.remove();
});

async function open(path: string, unsaved?: UnsavedReport): Promise<void> {
  await act(async () => {
    root.render(
      <MemoryRouter initialEntries={[path]}>
        <Page unsaved={unsaved} />
      </MemoryRouter>,
    );
    await vi.dynamicImportSettled();
  });
}

const words = () => host.textContent ?? '';
const title = () => host.querySelector('h2')?.textContent ?? '';
const tab = () => host.querySelector('[role="tab"][aria-selected="true"]')?.textContent ?? '';
const list = (number: number) =>
  [...host.querySelectorAll<HTMLElement>('[data-version-button]')].find((entry) =>
    entry.textContent?.startsWith(`Version ${number}`),
  )!;
const tick = (number: number) =>
  act(async () => (host.querySelector(`[aria-label="Compare version ${number}"]`) as HTMLElement).click());
const click = (element: Element | undefined | null) => act(async () => (element as HTMLElement).click());
const button = (name: RegExp) =>
  [...document.querySelectorAll('button')].find((entry) => name.test(entry.textContent ?? ''));

describe('a version', () => {
  it('opens on what it changed, against the one before it', async () => {
    await open('/config/history?device=d1');
    expect(title()).toContain('Version 4');
    expect(title()).toContain('Newest');
    expect(tab()).toContain('What it changed');
    expect(engine.diffs.at(-1)).toEqual([300, 400]);
    expect(words()).toContain('Against version 3, which it replaced.');
    await click(list(2));
    expect(engine.diffs.at(-1)).toEqual([100, 200]);
    expect(address).toBe('/config/history?device=d1&version=200');
  });

  it('that is the first one opens on its text, because there is nothing it changed', async () => {
    await open('/config/history?device=d1&version=100');
    expect(tab()).toBe('Whole text');
    expect(host.querySelector('[data-testid="config-view"]')).not.toBeNull();
    await click([...host.querySelectorAll('[role="tab"]')][0]);
    expect(host.querySelector('[data-testid="nothing-before"]')?.textContent).toContain(
      'This is the first version that was stored',
    );
  });

  it('is gone back from, and typing does not stand in the way', async () => {
    await open('/config/history?device=d1');
    await click(list(3));
    await click([...host.querySelectorAll('[role="tab"]')][1]);
    expect(address).toBe('/config/history?device=d1&version=300&view=text');
    await act(async () => back());
    expect(address).toBe('/config/history?device=d1&version=300');
    await act(async () => back());
    expect(title()).toContain('Version 4');
  });

  it('from a link is found even when it is not among those that are loaded', async () => {
    engine.byId = { 50: version(4, { id: 50, number: 1, previous_id: undefined }) };
    await open('/config/history?device=d1&version=50&view=text');
    expect(title()).toContain('Version 1');
    expect(title()).not.toContain('Newest');
  });

  it('that has been deleted since is said to be, instead of another one shown in its place', async () => {
    await open('/config/history?device=d1&version=777');
    expect(words()).toContain('That version is not in this history');
    await click(button(/^Open the newest one$/));
    expect(title()).toContain('Version 4');
  });

  it('whose text cannot be read any more has no size, and says why', async () => {
    engine.listed = [version(4, { bytes: undefined }), version(3)];
    await open('/config/history?device=d1');
    expect(words()).toContain('115 lines; the text cannot be read any more');
    await click(list(3));
    expect(words()).toMatch(/115 lines, 4\sKiB/);
  });

  it('that could not be asked for is not said to have been deleted', async () => {
    engine.refusal = new RpcError('unavailable', 'The engine did not answer.');
    engine.byId = { 50: version(4, { id: 50, number: 1, previous_id: undefined }) };
    await open('/config/history?device=d1&version=50&view=text');
    expect(words()).toContain('That version could not be looked up');
    expect(words()).toContain('The engine did not answer.');
    expect(words()).not.toContain('deleted');
    await click(button(/^(Try again|Retry)$/));
    await open('/config/history?device=d1&version=50&view=text');
    expect(title()).toContain('Version 1');
  });

  it('from a link that does not say whose it is, and that is gone, is said to be gone', async () => {
    await open('/config/history?version=777');
    expect(words()).toContain('That version is not stored');
    expect(words()).not.toContain('Pick a device');
    engine.refusal = new RpcError('unavailable', 'The engine did not answer.');
    act(() => root.unmount());
    root = createRoot(host);
    await open('/config/history?version=777');
    expect(words()).toContain('That version could not be looked up');
    expect(words()).not.toContain('deleted');
  });

  it('that is gone is not compared with another device by another version in its place', async () => {
    coverage = [...COVERAGE, { ...COVERAGE[0]!, device_id: 'd2', name: 'SW2' }];
    await open('/config/history?device=d1&version=777&view=device&with=d2');
    expect(words()).toContain('That version is not in this history');
    expect(engine.compared).toEqual([]);
    await click(button(/^Open the newest one$/));
    expect(engine.compared.at(-1)).toMatchObject({ a: { device_id: 'd1' }, b: { device_id: 'd2' } });
  });

  it('is shown in the history it belongs to, whatever the link says beside it', async () => {
    engine.byId = {
      200: version(2),
      900: version(9, { device_id: 'd2', kind: 'startup' }),
    };
    await open('/config/history?version=200');
    expect(address).toBe('/config/history?device=d1&version=200');
    expect(title()).toContain('Version 2');
    act(() => root.unmount());
    root = createRoot(host);
    await open('/config/history?device=d1&version=900&view=text');
    // Its text under the name of SW1 would be a lie.
    expect(address).toBe('/config/history?device=d2&kind=startup&version=900&view=text');
  });

  it('is not compared with a version of another device as if that were an older one of its own', async () => {
    engine.byId = { 900: version(1, { id: 900, device_id: 'd2' }) };
    await open('/config/history?device=d1&version=400&against=900');
    expect(words()).toContain('That version is not in this history');
    expect(engine.diffs).toEqual([]);
  });
});

describe('an address that asks for a version against itself', () => {
  it.each(['device=d1&version=300&against=300', 'device=d1&against=400'])('shows the version: %s', async (query) => {
    await open(`/config/history?${query}`);
    const number = query.includes('300') ? 3 : 4;
    expect(title()).toMatch(new RegExp(`^Version ${number}`));
    expect(title()).not.toContain('compared');
    expect(engine.diffs.at(-1)).toEqual([(number - 1) * 100, number * 100]);
    expect(host.querySelectorAll('[aria-label^="Compare version"]:checked')).toHaveLength(0);
  });
});

describe('restoring a version', () => {
  it('is offered where there is a change engine to hand it to, and nowhere else', async () => {
    await open('/config/history?device=d1&version=200');
    expect(button(/^Restore this version…$/)).toBeDefined();
    canRestore = false;
    await open('/config/history?device=d1&version=200');
    expect(button(/^Restore this version…$/)).toBeUndefined();
    expect(button(/^Pin…$/)).toBeDefined();
  });
});

describe('two ticks', () => {
  it('compare the newer version with the older one, whichever was ticked first', async () => {
    await open('/config/history?device=d1');
    await tick(4);
    // One tick alone opens nothing.
    expect(address).toBe('/config/history?device=d1');
    await tick(2);
    expect(address).toBe('/config/history?device=d1&version=400&against=200');
    expect(title()).toContain('Version 4 compared with version 2');
    expect(engine.diffs.at(-1)).toEqual([200, 400]);
    // A third one takes the place of the older of the two.
    await tick(3);
    expect(title()).toContain('Version 4 compared with version 3');
    await tick(3);
    expect(address).toBe('/config/history?device=d1&version=400');
    expect(tab()).toContain('What it changed');
  });
});

describe('a box that is ticked', () => {
  const box = (number: number) =>
    host.querySelector(`[aria-label="Compare version ${number}"]`) as HTMLInputElement;

  it('is ticked at once, before the address has followed', async () => {
    const go = vi.fn();
    await act(async () => {
      root.render(
        <MemoryRouter>
          <HistoryTab
            coverage={COVERAGE}
            loading={false}
            place={readPlace(new URLSearchParams('device=d1'))}
            go={go}
            unsaved={undefined}
            canRestore
            onBackUp={onBackUp}
            backingUp={false}
          />
        </MemoryRouter>,
      );
      await vi.dynamicImportSettled();
    });
    await tick(4);
    await tick(2);
    expect(go).toHaveBeenLastCalledWith({ version: 400, against: 200, view: null, line: null });
    expect([box(4).checked, box(3).checked, box(2).checked]).toEqual([true, false, true]);
  });

  it('stays when the other one is unticked, and none stays when the comparison is left', async () => {
    await open('/config/history?device=d1&version=400&against=200');
    expect([box(4).checked, box(2).checked]).toEqual([true, true]);
    await tick(4);
    expect([box(4).checked, box(2).checked]).toEqual([false, true]);
    expect(address).toBe('/config/history?device=d1&version=400');
    await tick(3);
    expect(title()).toContain('Version 3 compared with version 2');
    await click(button(/^Stop comparing$/));
    expect([box(3).checked, box(2).checked]).toEqual([false, false]);
    await act(async () => back());
    expect([box(3).checked, box(2).checked]).toEqual([true, true]);
  });
});

describe('what was opened', () => {
  it('is brought into view, because on a phone it lies under the list', async () => {
    const seen: string[] = [];
    vi.spyOn(Element.prototype, 'scrollIntoView').mockImplementation(function (this: Element) {
      if (this.querySelector('h2')) seen.push(this.querySelector('h2')!.textContent ?? '');
    });
    await open('/config/history?device=d1');
    // Arriving at the screen moves nothing: its top is what somebody came for.
    expect(seen).toEqual([]);
    await click(list(2));
    expect(seen).toHaveLength(1);
    await tick(4);
    expect(seen).toHaveLength(1);
    await tick(3);
    expect(seen).toHaveLength(2);
  });
});

describe('what else is offered', () => {
  it('counts the versions of this history, not those of running and startup together', async () => {
    await open('/config/history?device=d1');
    expect(host.querySelector('[data-testid="version-count"]')?.textContent).toBe('4 versions');
  });

  it('leads to the unsaved lines when there are some, and only then', async () => {
    const report: UnsavedReport = {
      saved: 0,
      saves_itself: 0,
      not_comparable: [],
      devices: [
        {
          device_id: 'd1',
          name: 'SW1',
          lab: false,
          running_version_id: 400,
          startup_version_id: 401,
          added: 3,
          removed: 1,
          fetched_at: 1,
        },
      ],
    };
    await open('/config/history?device=d1', { ...report, devices: [] });
    expect(button(/unsaved line/)).toBeUndefined();
    act(() => root.unmount());
    root = createRoot(host);
    await open('/config/history?device=d1', report);
    await click(button(/^4 unsaved lines$/));
    expect(address).toBe('/config/history?device=d1&view=unsaved');
    expect(title()).toBe('What SW1 has not saved');
    // No version is on screen now, so none is marked.
    expect(host.querySelector('[data-testid="version-row"][data-on]')).toBeNull();
  });

  it('says nothing of saving, nor of a second configuration, on a device that saves by itself', async () => {
    const { startup: _, ...one } = COVERAGE[0]!;
    coverage = [{ ...one, name: 'R1', profile: 'mikrotik_routeros', saves_itself: true }];
    await open('/config/history?device=d1&view=unsaved');
    expect(title()).toContain('ersion 4');
    expect(words()).not.toMatch(/saved|startup/i);
    expect(host.querySelector('[aria-label="Which configuration"]')).toBeNull();
    // A link that asks for its startup configuration still finds the way back.
    act(() => root.unmount());
    root = createRoot(host);
    await open('/config/history?device=d1&kind=startup');
    expect(host.querySelector('[aria-label="Which configuration"]')).not.toBeNull();
  });

  it('goes to the newest version when the one on screen has been deleted', async () => {
    await open('/config/history?device=d1&version=200');
    await click(host.querySelector('[aria-label="More for this version"]'));
    await click([...document.querySelectorAll('[role="menuitem"]')].at(-1));
    await click(button(/^Delete 1 version$/));
    expect(address).toBe('/config/history?device=d1');
    expect(title()).toContain('Version 4');
  });

  it('says why a version cannot be deleted by itself, and does not offer it', async () => {
    engine.listed = [version(4), version(3, { pinned: true }), version(2), version(1)];
    for (const [id, label, offered] of [
      [400, 'Delete this version (stays: it is the newest)', false],
      [300, 'Delete this version (stays: it is pinned)', false],
      [200, 'Delete this version…', true],
    ] as const) {
      act(() => root.render(null));
      await open(`/config/history?device=d1&version=${id}`);
      await click(host.querySelector('[aria-label="More for this version"]'));
      const entry = [...document.querySelectorAll<HTMLElement>('[role="menuitem"]')].at(-1)!;
      expect(entry.textContent).toBe(label);
      await click(entry);
      expect(document.querySelector('[role="dialog"]') !== null).toBe(offered);
    }
  });

  it('goes on comparing two versions when it was another one that was deleted', async () => {
    await open('/config/history?device=d1&version=400&against=300');
    await click(host.querySelector('[aria-label="Actions for these versions"]'));
    await click([...document.querySelectorAll('[role="menuitem"]')].at(-1));
    await click(button(/^Delete 1 version$/));
    expect(title()).toContain('Version 4 compared with version 3');
    const ticked = [...host.querySelectorAll<HTMLInputElement>('input[type="checkbox"]')].filter(
      (box) => box.checked,
    );
    expect(ticked.map((box) => box.getAttribute('aria-label'))).toEqual([
      'Compare version 4',
      'Compare version 3',
    ]);
  });

  it('does not take a device nothing was captured from for one with an empty configuration', async () => {
    engine.listed = [];
    coverage = [{ device_id: 'd1', name: 'SW1', profile: 'cisco_ios', lab: false, versions: 0, saves_itself: false }];
    await open('/config/history?device=d1');
    expect(words()).toContain('No running configuration has ever been captured from SW1');
    expect(words()).toContain('Nobody has looked yet.');
    await click(button(/^Back up this device now$/));
    expect(onBackUp).toHaveBeenCalledWith('d1');
  });

  it('says why there is no startup configuration of a device that has been looked at', async () => {
    engine.listed = [];
    coverage = [
      {
        ...COVERAGE[0]!,
        startup: undefined,
        last_attempt_at: 1,
        absent: { startup: { deleted: false, note: 'could not read the startup-config' } },
      },
    ];
    await open('/config/history?device=d1&kind=startup');
    expect(words()).toContain('No startup configuration has ever been captured from SW1');
    expect(words()).toContain('Could not read the startup-config');
    expect(words()).not.toContain('Nobody has looked');
  });

  it('does not say that there never was one when that is not known', async () => {
    engine.listed = [];
    coverage = [];
    await open('/config/history?device=d1');
    expect(words()).toContain('No running configuration of this device is stored');
    expect(words()).not.toMatch(/ever been captured|Nobody has looked/);
  });

  it('does not say of a history that was deleted that there never was one', async () => {
    engine.listed = [];
    coverage = [
      {
        ...COVERAGE[0]!,
        running: undefined,
        last_attempt_at: 1,
        absent: { running: { deleted: true, last_number: 4 } },
      },
    ];
    await open('/config/history?device=d1');
    expect(words()).toContain('No running configuration from SW1 is stored any more');
    expect(words()).toContain('All its versions have been deleted; the last one was version 4.');
    expect(words()).not.toMatch(/ever been captured|Nobody has looked/);
    expect((host.querySelector('input[aria-label="Device"]') as HTMLInputElement).value).toBe('SW1 — deleted');
    expect(button(/^Back up this device now$/)).toBeDefined();
  });
});
