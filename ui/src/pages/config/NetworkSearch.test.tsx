// @vitest-environment happy-dom
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { MemoryRouter, useLocation } from 'react-router';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { SearchMatch, SearchResult } from '@/api/types/config';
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

vi.mock('./data', () => {
  const idle = { isPending: false, isError: false, isFetching: false, refetch: () => undefined };
  return {
    useSearch: () => ({ ...idle, data: RESULT }),
    useMissing: () => ({ ...idle, data: undefined }),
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
  host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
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
});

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
