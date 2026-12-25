// @vitest-environment happy-dom
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { MemoryRouter, useLocation } from 'react-router';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { MissingResult, SearchMatch, SearchResult } from '@/api/types/config';
import { readPlace } from './place';
import { NetworkSearchTab } from './NetworkSearch';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const match = (line_no: number, line: string): SearchMatch => ({
  device_id: 'd1',
  name: 'SW1',
  lab: false,
  version_id: 4711,
  version_number: 3,
  line_no,
  line,
  section: ['interface Vlan10'],
  before: [],
  after: [],
});

const RESULT: SearchResult = {
  matches: [match(12, ' ip helper-address 10.0.0.5'), match(19, ' ip helper-address 10.0.0.6')],
  devices_matched: 1,
  devices_searched: 4,
  devices_without_backup: 0,
  truncated: false,
};

/** What the engine answers: which devices have the line, and which have not. */
const answers = vi.hoisted(() => ({
  search: null as SearchResult | null,
  missing: null as MissingResult | null,
}));
vi.mock('./data', () => {
  const idle = { isPending: false, isError: false, isFetching: false, refetch: () => undefined };
  return {
    useSearch: () => ({ ...idle, data: answers.search ?? RESULT }),
    useMissing: () => ({ ...idle, data: answers.missing ?? undefined }),
  };
});

let root: Root;
let host: HTMLElement;
let address = '';

function Where() {
  const location = useLocation();
  address = `${location.pathname}${location.search}`;
  return null;
}

beforeEach(() => {
  address = '';
  answers.search = null;
  answers.missing = null;
  host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
  show();
});

function show(): void {
  act(() =>
    root.render(
      <MemoryRouter initialEntries={['/config/search']}>
        <NetworkSearchTab
          query="helper-address"
          onQuery={() => undefined}
          regex={false}
          onRegex={() => undefined}
          caseSensitive={false}
          onCaseSensitive={() => undefined}
          kind="running"
          onKind={() => undefined}
          onOpen={() => undefined}
          focusRef={{ current: null }}
        />
        <Where />
      </MemoryRouter>,
    ),
  );
}

afterEach(() => {
  document.getSelection()?.removeAllRanges();
  act(() => root.unmount());
  host.remove();
});

const hits = () => [...host.querySelectorAll<HTMLElement>('[data-testid="search-hit"]')];

describe('a hit of the search', () => {
  it('leads to its own line, in the version it was found in', () => {
    const link = hits()[1]?.querySelector('a');
    expect(link?.getAttribute('aria-label')).toBe('Open SW1 at line 19, in interface Vlan10');
    const target = new URL(link?.getAttribute('href') ?? '', 'http://x');
    expect(target.pathname).toBe('/config/history');
    expect(readPlace(target.searchParams)).toMatchObject({
      device: 'd1',
      version: 4711,
      view: 'text',
      line: 19,
      find: 'helper-address',
    });
  });

  it('opens wherever it is pressed, but not when its text was marked to be copied', () => {
    const code = hits()[0]?.querySelector('pre, code, span') as HTMLElement;
    const range = document.createRange();
    range.selectNodeContents(code);
    document.getSelection()?.addRange(range);
    act(() => code.click());
    expect(address).toBe('/config/search');
    document.getSelection()?.removeAllRanges();
    act(() => code.click());
    expect(address).toContain('line=12');
  });

  it('is of a version a person can call by its number', () => {
    expect(host.textContent).toContain('version 3');
    expect(host.textContent).not.toContain('4711');
  });
});

describe('a search that found nothing', () => {
  const words = () => host.textContent ?? '';
  const whoHasNot = () => {
    const buttons = [...host.querySelectorAll('button')];
    act(() => buttons.find((entry) => /Who hasn’t got it/.test(entry.textContent ?? ''))!.click());
  };

  it('says about how many devices that is an answer', () => {
    answers.search = { ...RESULT, matches: [], devices_matched: 0, devices_searched: 4, devices_without_backup: 2 };
    show();
    expect(words()).toContain('No device has a line matching “helper-address”');
    expect(words()).toContain('Of 6 devices, 2 had no stored configuration to look in');
  });

  it('is no answer about anything when no configuration is stored', () => {
    answers.search = { ...RESULT, matches: [], devices_matched: 0, devices_searched: 0, devices_without_backup: 3 };
    answers.missing = {
      devices: [],
      devices_searched: 0,
      without_backup: ['SW1', 'SW2', 'SW3'].map((name) => ({ device_id: name, name, lab: false })),
    };
    show();
    expect(words()).toContain('No running configuration is stored to search in');
    expect(words()).not.toContain('No device has');
    whoHasNot();
    expect(words()).toContain('No running configuration is stored to search in');
    expect(words()).not.toContain('Every device searched has it');
  });

  it('names the devices that could not be judged, without claiming that nobody ever looked', () => {
    answers.missing = {
      devices: [],
      devices_searched: 2,
      without_backup: [{ device_id: 'd9', name: 'SW9', lab: false }],
    };
    show();
    whoHasNot();
    expect(words()).toContain('All 2 devices with a stored configuration contain a matching line.');
    expect(words()).toContain(
      '1 device could not be judged at all, because no running configuration of it is stored: SW9.',
    );
  });
});
