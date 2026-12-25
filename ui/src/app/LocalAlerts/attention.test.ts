// @vitest-environment happy-dom
/**
 * The tab's sign, written through the window title's one writer: what a
 * person sees in the tab strip of a browser whose Nocturne tab is in the
 * background while something rings.
 */

import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { setTitleMark, usePageHeaderStore } from '@/app/Header/pageHeader';
import { ALERT_ICON, createAttention } from './attention';

/** A document whose visibility a test can change. */
function page() {
  const events = new EventTarget();
  const link = document.createElement('link');
  link.setAttribute('rel', 'icon');
  link.setAttribute('href', './favicon.svg');
  const doc = {
    visibilityState: 'visible' as DocumentVisibilityState,
    addEventListener: events.addEventListener.bind(events),
    removeEventListener: events.removeEventListener.bind(events),
    querySelector: (selector: string) => (selector === 'link[rel~="icon"]' ? link : null),
    hide() {
      doc.visibilityState = 'hidden';
      events.dispatchEvent(new Event('visibilitychange'));
    },
    show() {
      doc.visibilityState = 'visible';
      events.dispatchEvent(new Event('visibilitychange'));
    },
  };
  return { doc, link };
}

beforeEach(() => {
  vi.useFakeTimers();
  usePageHeaderStore.setState({ header: null, pageTitle: null, mark: null });
  usePageHeaderStore.setState({ pageTitle: 'Devices' });
});

afterEach(() => {
  setTitleMark(null);
  vi.useRealTimers();
});

describe('the tab', () => {
  it('the tab title alternates only while hidden and stays steady with reduced motion', () => {
    const { doc, link } = page();
    let reduced = false;
    const attention = createAttention({
      document: doc as unknown as Document,
      reducedMotion: () => reduced,
      setMark: setTitleMark,
    });
    attention.update(2, true);
    // In front: the person sees the strip; the tab is left as it is.
    expect(document.title).toBe('Devices · Nocturne');
    expect(link.getAttribute('href')).toBe('./favicon.svg');

    doc.hide();
    expect(document.title).toBe('(!) 2 alerts — Nocturne');
    expect(link.getAttribute('href')).toBe(ALERT_ICON);
    vi.advanceTimersByTime(1_000);
    expect(document.title).toBe('Devices · Nocturne');
    // Looked at every second, with nothing new to say.
    attention.update(2, true);
    vi.advanceTimersByTime(1_000);
    expect(document.title).toBe('(!) 2 alerts — Nocturne');
    // The count follows what rings; the title never names an alert or a device.
    attention.update(1, true);
    expect(document.title).toBe('(!) 1 alert — Nocturne');

    doc.show();
    expect(document.title).toBe('Devices · Nocturne');
    expect(link.getAttribute('href')).toBe('./favicon.svg');
    vi.advanceTimersByTime(5_000);
    expect(document.title).toBe('Devices · Nocturne');

    // With reduced motion: steady, and the page's title is kept in it.
    reduced = true;
    doc.hide();
    expect(document.title).toBe('(!) 1 alert — Devices · Nocturne');
    vi.advanceTimersByTime(5_000);
    expect(document.title).toBe('(!) 1 alert — Devices · Nocturne');
    // Asked for while the title alternates, it stops at the next thing there is to say.
    reduced = false;
    attention.update(2, true);
    vi.advanceTimersByTime(1_000);
    expect(document.title).toBe('Devices · Nocturne');
    reduced = true;
    attention.update(3, true);
    vi.advanceTimersByTime(5_000);
    expect(document.title).toBe('(!) 3 alerts — Devices · Nocturne');

    // Nothing rings any more.
    attention.update(0, true);
    expect(document.title).toBe('Devices · Nocturne');
    expect(link.getAttribute('href')).toBe('./favicon.svg');

    // Closed while it rings in the background: the tab is as it was, and stays so.
    reduced = false;
    attention.update(1, true);
    expect(link.getAttribute('href')).toBe(ALERT_ICON);
    attention.dispose();
    doc.show();
    doc.hide();
    vi.advanceTimersByTime(1_000);
    expect([document.title, link.getAttribute('href')]).toEqual(['Devices · Nocturne', './favicon.svg']);
  });

  it('with the tab mark off the title and icon are left alone', () => {
    const { doc, link } = page();
    const attention = createAttention({ document: doc as unknown as Document, reducedMotion: () => false, setMark: setTitleMark });
    attention.update(3, false);
    doc.hide();
    vi.advanceTimersByTime(3_000);
    expect(document.title).toBe('Devices · Nocturne');
    expect(link.getAttribute('href')).toBe('./favicon.svg');

    // Switched on while hidden, then off again: the tab is put back as it was.
    attention.update(3, true);
    expect(document.title).toBe('(!) 3 alerts — Nocturne');
    attention.update(3, false);
    expect(document.title).toBe('Devices · Nocturne');
    expect(link.getAttribute('href')).toBe('./favicon.svg');
    vi.advanceTimersByTime(3_000);
    expect(document.title).toBe('Devices · Nocturne');
    attention.dispose();
  });
});
