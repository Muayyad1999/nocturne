// @vitest-environment happy-dom
/**
 * The window title has one writer. A page sets its title, local alerts set a
 * mark on a hidden tab, and each must survive the other: a page that changes
 * its title keeps the mark, and the mark going brings back the page's title,
 * not whatever was there before.
 */

import { act, createElement } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import { setTitleMark, usePageHeader, usePageHeaderStore } from './pageHeader';

function Page({ title }: { title: string }) {
  usePageHeader({ title });
  return null;
}

let root: Root | null = null;
let host: HTMLElement | null = null;

beforeEach(() => {
  (globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
  usePageHeaderStore.setState({ header: null, pageTitle: null, mark: null });
  document.title = 'Nocturne';
  host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
});

afterEach(() => {
  act(() => root?.unmount());
  host?.remove();
  setTitleMark(null);
});

describe('the window title', () => {
  it('the title mark and the page title have one writer', () => {
    act(() => root?.render(createElement(Page, { title: 'Devices' })));
    expect(document.title).toBe('Devices · Nocturne');

    act(() => setTitleMark('(!) 2 alerts'));
    expect(document.title).toBe('(!) 2 alerts — Devices · Nocturne');

    // The page moves on: the mark stays in front of the new title.
    act(() => root?.render(createElement(Page, { title: 'Monitoring' })));
    expect(document.title).toBe('(!) 2 alerts — Monitoring · Nocturne');

    // The frame a hidden tab alternates with the page's own title.
    act(() => setTitleMark('(!) 2 alerts', { alone: true }));
    expect(document.title).toBe('(!) 2 alerts — Nocturne');

    act(() => setTitleMark(null));
    expect(document.title).toBe('Monitoring · Nocturne');

    // With no page left the title is the product's, mark or not.
    act(() => root?.render(createElement('div')));
    expect(document.title).toBe('Nocturne');
    act(() => setTitleMark('(!) 1 alert'));
    expect(document.title).toBe('(!) 1 alert — Nocturne');
  });
});
