// @vitest-environment happy-dom
/**
 * The list of evidence and the filters it was read with.
 *
 * The engine pages the list by a cursor, which is a place in one list: the
 * same cursor sent with other filters reads from the middle of another one.
 * Three of the filters are in the address and the search is not, and the
 * address can change by roads the list does not see — the Evidence tab chosen
 * again, the palette's "Open the evidence", a link. Whatever the road, a page
 * walked under one set of filters is never asked for under another, and a
 * list opened afresh from elsewhere starts at its newest with an empty search.
 *
 * The engine's answers are stood in for here; `tests/ops.spec.ts` pages the
 * real list of a real engine.
 */

import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { Link, MemoryRouter, Route, Routes } from 'react-router';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { Evidence, EvidenceListParams } from '@/api/types/ops';
import { EvidenceTab } from './Evidence';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

/** Every set of parameters the list was read with, in order. */
const asked: EvidenceListParams[] = [];

/** One item, in the shape `evidence.list` returns (synthetic title, with a direction override typed into it). */
const ITEM: Evidence = {
  id: 'xjgc4vs5b45kt32b',
  kind: 'text',
  title: 'Shown as a right-to-left ‮override',
  captured_at: 1795383631868,
  source: { from: 'operator', lab: false, note: 'text as sent by the client, redacted on arrival' },
  redacted: true,
  lines: 1,
  bytes: 24,
  sha256: '33df5eb42d97994f90a70765a4685f5e3b30291891c07a0770b549f9a8251f9f',
  incident_ids: [],
};

vi.mock('./data', () => ({
  // The first page says older items exist; a later page is the last one.
  useEvidenceList: (params: EvidenceListParams) => {
    asked.push(params);
    return {
      data: { items: [ITEM], ...(params.cursor ? {} : { next_cursor: 'older-than-the-first-page' }) },
      isPending: false,
      isError: false,
      error: null,
      refetch: () => undefined,
    };
  },
  useDevices: () => ({ data: [] }),
  useIncidents: () => ({ data: { incidents: [] } }),
}));

// An item's own page is not what this is about.
vi.mock('./EvidenceItem', () => ({ EvidenceItem: () => null }));

let root: Root | null = null;

/** The tab at `address`, with two ways out of the list's sight: the tab itself, and another link. */
function open(address: string): void {
  const host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
  act(() => {
    root?.render(
      <MemoryRouter initialEntries={[address]}>
        <Routes>
          <Route
            path="/ops/evidence"
            element={
              <>
                <EvidenceTab />
                <Link to="/ops/evidence">The Evidence tab</Link>
                <Link to="/ops/evidence?kind=log">Session logs, from elsewhere</Link>
              </>
            }
          />
        </Routes>
      </MemoryRouter>,
    );
  });
}

function last(): EvidenceListParams {
  const params = asked.at(-1);
  if (!params) throw new Error('the list was never read');
  return params;
}

function control<T extends Element>(selector: string): T {
  const found = document.querySelector<T>(selector);
  if (!found) throw new Error(`nothing matches ${selector}`);
  return found;
}

function click(name: string): void {
  const found = [...document.querySelectorAll<HTMLElement>('button, a')].find(
    (candidate) => candidate.textContent?.trim() === name,
  );
  if (!found) throw new Error(`nothing called “${name}”`);
  act(() => found.click());
}

function type(text: string): void {
  const input = control<HTMLInputElement>('input[aria-label="Search evidence"]');
  const setter = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')?.set;
  act(() => {
    setter?.call(input, text);
    input.dispatchEvent(new Event('input', { bubbles: true }));
  });
}

function choose(label: string, value: string): void {
  const select = control<HTMLSelectElement>(`select[aria-label="${label}"]`);
  const setter = Object.getOwnPropertyDescriptor(HTMLSelectElement.prototype, 'value')?.set;
  act(() => {
    setter?.call(select, value);
    select.dispatchEvent(new Event('change', { bubbles: true }));
  });
}

beforeEach(() => {
  asked.length = 0;
});

afterEach(() => {
  act(() => root?.unmount());
  root = null;
  document.body.innerHTML = '';
});

describe('the evidence list and the filters it was read with', () => {
  it('starts from the newest, with an empty search, when the tab is chosen again on an older page', () => {
    open('/ops/evidence?kind=text');
    type('uplink');
    click('Older evidence');
    expect(last()).toEqual({ limit: 50, kind: 'text', query: 'uplink', cursor: 'older-than-the-first-page' });

    // The finding's road: the selected tab chosen again goes to the bare address.
    click('The Evidence tab');
    expect(last()).toEqual({ limit: 50 });
    expect(control<HTMLInputElement>('input[aria-label="Search evidence"]').value).toBe('');
    expect(control<HTMLSelectElement>('select[aria-label="Kind"]').value).toBe('');
    expect(document.body.textContent).not.toContain('Back to the newest');
  });

  it('never sends a cursor with filters it was not taken under, whichever road changed them', () => {
    open('/ops/evidence?kind=text');
    click('Older evidence');
    expect(last().cursor).toBe('older-than-the-first-page');
    click('Session logs, from elsewhere');
    expect(last()).toEqual({ limit: 50, kind: 'log' });

    click('Older evidence');
    expect(last().cursor).toBe('older-than-the-first-page');
    type('core');
    expect(last()).toEqual({ limit: 50, kind: 'log', query: 'core' });
  });

  it('keeps the search when a filter is changed here, and reads the new list from its newest', () => {
    open('/ops/evidence');
    type('uplink');
    click('Older evidence');
    choose('Kind', 'log');
    expect(last()).toEqual({ limit: 50, kind: 'log', query: 'uplink' });
    expect(control<HTMLInputElement>('input[aria-label="Search evidence"]').value).toBe('uplink');
  });

  it('shows a direction override in a title as one, so the title cannot be turned around by it', () => {
    open('/ops/evidence');
    const row = control<HTMLAnchorElement>('[data-testid="evidence-row"]');
    expect(row.textContent).toBe('Shown as a right-to-left �override');
    expect(row.title).toBe('Shown as a right-to-left �override');
  });
});
