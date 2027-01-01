// @vitest-environment happy-dom
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { MemoryRouter } from 'react-router';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { ConfigVersion } from '@/api/types/config';
import { VersionList, type VersionListProps } from './VersionList';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let root: Root;
let host: HTMLElement;

beforeEach(() => {
  host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
});

afterEach(() => {
  act(() => root.unmount());
  host.remove();
});

const HOUR = 3_600_000;

function version(number: number, partial: Partial<ConfigVersion> = {}): ConfigVersion {
  return {
    // Counted over all devices together; nobody should ever read it.
    id: 1_000 + number * 7,
    number,
    device_id: 'd1',
    kind: 'running',
    sha256: 'abc',
    lines: 115,
    bytes: 4096,
    first_seen: Date.now() - 10.5 * HOUR,
    last_seen: Date.now(),
    origin: 'scheduled',
    pinned: false,
    ...partial,
  };
}

function show(versions: ConfigVersion[], partial: Partial<VersionListProps> = {}): void {
  act(() =>
    root.render(
      <MemoryRouter>
        <VersionList
          versions={versions}
          total={versions.length}
          shown={[]}
          onOpen={() => undefined}
          ticked={[]}
          onTick={() => undefined}
          loadingMore={false}
          actions={[]}
          {...partial}
        />
      </MemoryRouter>,
    ),
  );
}

const rows = () => [...host.querySelectorAll<HTMLElement>('[data-testid="version-row"]')];
const row = (index: number) => rows()[index]?.textContent ?? '';

describe('the version that is open', () => {
  it('is scrolled to in the list, and the page around it stays where it is', () => {
    // Ten rows of forty pixels in a list a hundred high, in a page that scrolls too.
    vi.spyOn(Element.prototype, 'getBoundingClientRect').mockImplementation(function (this: Element) {
      if (this.tagName === 'UL') return new DOMRect(0, 200, 300, 100);
      const index = rows().indexOf(this as HTMLElement);
      return new DOMRect(0, 200 + index * 40 - (host.querySelector('ul')?.scrollTop ?? 0), 300, 40);
    });
    const page = vi.spyOn(Element.prototype, 'scrollIntoView').mockImplementation(() => undefined);
    const versions = Array.from({ length: 10 }, (_, index) => version(10 - index));
    show(versions, { shown: [versions[7]!.id] });
    const list = () => host.querySelector('ul')!.scrollTop;
    expect(list()).toBe(8 * 40 - 100);
    show(versions, { shown: [versions[1]!.id] });
    expect(list()).toBe(40);
    expect(page).not.toHaveBeenCalled();
    vi.restoreAllMocks();
  });
});

describe('the list of versions', () => {
  it('offers to compare two only where there are two', () => {
    show([version(1)]);
    expect(host.textContent).not.toContain('Tick two to compare');
    show([version(2), version(1)]);
    expect(host.textContent).toContain('Tick two to compare');
  });

  it('dates a version by when it came, not by when it was last seen', () => {
    show([version(2)]);
    expect(row(0)).toContain('10h ago');
    expect(row(0)).not.toContain('just now');
  });

  it('counts an edit in place as a line added and a line removed', () => {
    show([version(2, { added: 1, removed: 1 }), version(1)]);
    const delta = rows()[0]?.querySelector('[data-testid="version-delta"]')?.textContent;
    expect(delta).toContain('+1');
    expect(delta).toContain('−1');
    expect(row(0)).not.toContain('115 lines');
    // The first one has nothing before it: its size, and no invented zero.
    expect(rows()[1]?.querySelector('[data-testid="version-delta"]')).toBeNull();
    expect(row(1)).toContain('115 lines');
  });

  it('says that the lines of a version have not been counted, and not its size in their place', () => {
    show([version(2, { previous_id: 100 }), version(1)]);
    expect(row(0)).toContain('not counted yet');
    expect(row(0)).not.toContain('115 lines');
  });

  it('does not promise a count for a version whose text cannot be read', () => {
    show([version(2, { previous_id: 100, bytes: undefined }), version(1)]);
    expect(row(0)).toContain('cannot be read any more');
    expect(row(0)).not.toContain('not counted yet');
  });

  it('calls a version by its number on this device', () => {
    show([version(3), version(2)]);
    expect(row(0)).toContain('Version 3');
    expect(host.innerHTML).not.toMatch(/version 10\d\d/i);
    expect(rows()[1]?.querySelector('input')?.getAttribute('aria-label')).toBe('Compare version 2');
  });

  it('names the versions that are gone from between, and from before', () => {
    show([version(9), version(4), version(3)]);
    expect(host.textContent).toContain('Versions 5 to 8 are no longer kept');
    expect(host.textContent).toContain('Versions 1 and 2 are no longer kept');
  });

  it('does not call versions gone that are only not loaded yet', () => {
    const onMore = vi.fn();
    show([version(9), version(8)], { total: 9, onMore });
    expect(host.textContent).not.toContain('no longer kept');
    expect(host.querySelector('[data-testid="version-count"]')?.textContent).toBe('2 of 9 versions');
    const more = [...host.querySelectorAll('button')].find((entry) => entry.textContent === 'Show older versions');
    act(() => more?.click());
    expect(onMore).toHaveBeenCalledOnce();
  });

  it('says whose doing a version was, with the way to the change', () => {
    show([
      version(4, { kind: 'startup', changes: [{ id: 'c1', role: 'saved', title: 'New uplink', state: 'applied' }] }),
      version(3, { changes: [{ id: 'c2', role: 'after', title: 'Guest VLAN', state: 'rolled_back' }] }),
      version(2, { changes: [{ id: 'c3', role: 'after', gone: true }] }),
      version(1, { changes: [{ id: 'c2', role: 'before', title: 'Guest VLAN' }] }),
    ]);
    const notes = rows().map((entry) => entry.querySelector('[data-testid="version-change"]'));
    expect(notes[0]?.textContent).toBe('Saved by “New uplink”');
    expect(notes[0]?.querySelector('a')?.getAttribute('href')).toBe('/changes/c1');
    // Two lines of a long name are shown; the pointer gets all of it.
    expect(notes[0]?.querySelector('a')?.title).toBe('New uplink');
    expect(notes[1]?.textContent).toBe('After “Guest VLAN”, which was rolled back');
    expect(notes[2]?.textContent).toBe('After a change that has been deleted since');
    expect(notes[2]?.querySelector('a')).toBeNull();
    // It was there before the change: that is not where it came from.
    expect(notes[3]).toBeNull();
    expect(row(3)).toContain('Scheduled');
  });

  it('is walked through with the arrow keys', () => {
    show([version(3), version(2), version(1)]);
    const buttons = [...host.querySelectorAll<HTMLElement>('[data-version-button]')];
    buttons[0]?.focus();
    const press = (key: string) =>
      act(() => {
        document.activeElement?.dispatchEvent(new KeyboardEvent('keydown', { key, bubbles: true }));
      });
    press('ArrowDown');
    expect(document.activeElement).toBe(buttons[1]);
    press('ArrowUp');
    press('ArrowUp');
    expect(document.activeElement).toBe(buttons[0]);
  });
});
