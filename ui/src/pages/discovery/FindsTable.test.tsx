// @vitest-environment happy-dom
/**
 * The rows of a scan as a person reads them: which device an address is and on
 * whose word, which rows exist only inside a lab, and what may be done with
 * each. The rows are the engine's recorded answers; a row that is changed for
 * a case says so where it is made.
 */

import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { MemoryRouter } from 'react-router';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import type { Found, ScanKind } from '@/api/types/discovery';
import { FindsTable } from './FindsTable';
import { findKey } from './reading';
import { CRAWL_LAB_ONLY, CRAWL_MANAGED, CRAWL_SILENT, SWEEP_IGNORED, SWEEP_NEW } from './recorded.fixture';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let root: Root | null = null;
let host: HTMLElement | null = null;
let ticked: Set<string>[] = [];

beforeEach(() => {
  ticked = [];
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

function show(kind: ScanKind, rows: readonly Found[]): void {
  act(() => {
    root?.render(
      <MemoryRouter>
        <FindsTable
          kind={kind}
          rows={rows}
          loading={false}
          selected={new Set()}
          onSelect={(selected) => ticked.push(selected)}
          onOpen={() => undefined}
          onAdd={() => undefined}
          onIgnore={() => undefined}
          empty="nothing"
        />
      </MemoryRouter>,
    );
  });
}

function lines(): HTMLElement[] {
  return [...document.querySelectorAll<HTMLElement>('tr[data-row]')];
}

/** The cell of a row under a column's heading. */
function cell(line: HTMLElement | undefined, header: string): HTMLElement {
  const at = [...document.querySelectorAll('thead th')].findIndex((th) => th.textContent?.trim() === header);
  const found = line?.querySelectorAll<HTMLElement>('td')[at];
  if (at < 0 || !found) throw new Error(`no cell under ${header}`);
  return found;
}

/** What the menu at a row's end offers. */
function menuOf(line: HTMLElement | undefined): string[] {
  const button = line?.querySelector<HTMLElement>('[aria-label="Row actions"]');
  if (!button) throw new Error('the row has no actions');
  act(() => button.click());
  const items = [...document.querySelectorAll('[role="menuitem"]')].map((item) => item.textContent?.trim() ?? '');
  act(() => button.click());
  return items;
}

describe('one address in a lab and on the real network', () => {
  // The recorded lab address, and a host of the real network that has the same one.
  const twin: Found = { ...CRAWL_SILENT, address: CRAWL_LAB_ONLY.address };

  it('is two rows, and only the one in the lab is marked as simulated', () => {
    show('crawl', [CRAWL_LAB_ONLY, twin]);
    expect(lines().map((line) => cell(line, 'Address').textContent)).toEqual([
      `${CRAWL_LAB_ONLY.address}LAB`,
      CRAWL_LAB_ONLY.address,
    ]);
    expect(lines().map((line) => cell(line, 'Standing').textContent)).toEqual(['Only in a lab', 'New']);
  });

  it('is ticked one at a time', () => {
    show('crawl', [CRAWL_LAB_ONLY, twin]);
    for (const line of lines()) {
      act(() => line.querySelector<HTMLElement>('[aria-label="Select row"]')?.click());
    }
    expect(ticked).toEqual([new Set([findKey(CRAWL_LAB_ONLY)]), new Set([findKey(twin)])]);
    expect(findKey(CRAWL_LAB_ONLY)).not.toBe(findKey(twin));
  });
});

describe('which device a crawl met', () => {
  it('is the inventory’s own name, and a way to it, for one that is managed', () => {
    show('crawl', [CRAWL_MANAGED]);
    const link = cell(lines()[0], 'Device').querySelector('a');
    expect(link?.textContent).toBe('Campus/AS1');
    expect(link?.getAttribute('href')).toBe(`/devices/${CRAWL_MANAGED.device_id}`);
  });

  it('is its neighbour’s word for one that is not, and says whose word it is', () => {
    show('crawl', [CRAWL_SILENT]);
    const name = cell(lines()[0], 'Device');
    expect(name.textContent).toBe('SW2.campus.example');
    expect(name.querySelector('a')).toBeNull();
    expect(name.querySelector('[title]')?.getAttribute('title')).toBe('SW1 reports it as SW2.campus.example');
  });

  it('is left open when the table that listed the address gives no name', () => {
    show('crawl', [CRAWL_LAB_ONLY]);
    expect(cell(lines()[0], 'Device').textContent).toBe('— (Campus/DS2 has no name for it)');
  });

  it('is not the network a route leads to', () => {
    // A next hop: the engine puts the route's prefix where a neighbour's name would be.
    const told = CRAWL_SILENT.told_by;
    const hop: Found = {
      ...CRAWL_SILENT,
      told_by: told && { ...told, protocol: 'route', reported_name: '10.20.0.0/16' },
    };
    show('crawl', [hop]);
    expect(cell(lines()[0], 'Device').textContent).toBe('— (SW1 has no name for it)');
  });
});

describe('what a row offers', () => {
  it('is to add or ignore a new find, and neither for one that is managed, ignored or only in a lab', () => {
    show('sweep', [SWEEP_NEW]);
    expect(menuOf(lines()[0])).toEqual(['Show what is known', 'Add to the inventory…', 'Ignore…']);
    show('sweep', [SWEEP_IGNORED]);
    expect(menuOf(lines()[0])).toEqual(['Show what is known']);
    show('crawl', [CRAWL_LAB_ONLY]);
    expect(menuOf(lines()[0])).toEqual(['Show what is known']);
    show('crawl', [CRAWL_MANAGED]);
    expect(menuOf(lines()[0])).toEqual(['Show what is known', 'Open the device']);
  });
});
