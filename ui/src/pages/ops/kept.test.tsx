// @vitest-environment happy-dom
/**
 * What somebody is writing is kept until it has arrived. Held here: it is
 * there again after the page was left, every place that shows it shows the
 * same, and it goes when it is told to and not before.
 */

import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { storageKey } from '@/lib/storage';
import { useKept, type Kept } from './kept';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const NAME = 'ops.test.words';
const isWords = (value: unknown): value is string => typeof value === 'string';

interface Place {
  kept: () => Kept<string>;
  shown: () => string;
  leave: () => void;
}

const roots = new Set<Root>();

/** One place in the application that shows the kept words. */
function open(): Place {
  const host = document.createElement('div');
  document.body.append(host);
  const root = createRoot(host);
  roots.add(root);
  let latest: Kept<string> | null = null;
  function Words() {
    const kept = useKept(NAME, isWords, () => '');
    latest = kept;
    return <p>{kept.value}</p>;
  }
  act(() => root.render(<Words />));
  return {
    kept: () => {
      if (latest === null) throw new Error('nothing was shown');
      return latest;
    },
    shown: () => host.textContent ?? '',
    leave: () => {
      act(() => root.unmount());
      roots.delete(root);
    },
  };
}

beforeEach(() => localStorage.clear());

afterEach(() => {
  vi.unstubAllGlobals();
  for (const root of roots) act(() => root.unmount());
  roots.clear();
  document.body.replaceChildren();
});

describe('what somebody is writing', () => {
  it('is there again after the page was left', () => {
    const before = open();
    act(() => before.kept().keep('B-AGG port 3 still takes errors'));
    before.leave();
    expect(open().shown()).toBe('B-AGG port 3 still takes errors');
  });

  it('is the same in every place that shows it, so the second save takes no words away', () => {
    const here = open();
    const there = open();
    act(() => here.kept().keep('first'));
    act(() => there.kept().keep((now) => `${now}, second`));
    expect([here.shown(), there.shown()]).toEqual(['first, second', 'first, second']);

    // Another window of this browser: it wrote, and says so.
    act(() => {
      localStorage.setItem(storageKey(NAME), JSON.stringify('from the other window'));
      window.dispatchEvent(new StorageEvent('storage', { key: storageKey(NAME) }));
    });
    expect([here.shown(), there.shown()]).toEqual(['from the other window', 'from the other window']);
  });

  it('is gone everywhere once it has arrived, and an Undo later starts from what is there then', () => {
    const here = open();
    const there = open();
    act(() => here.kept().keep('what I wrote'));
    const later = here.kept();
    act(() => here.kept().forget());
    expect([here.shown(), there.shown()]).toEqual(['', '']);
    expect(localStorage.getItem(storageKey(NAME))).toBe(null);

    act(() => there.kept().keep('something new'));
    act(() => later.keep((now) => `what I wrote\n${now}`));
    expect(there.shown()).toBe('what I wrote\nsomething new');
  });

  it('says so when the browser stores nothing, and goes on from what is on the page', () => {
    const here = open();
    act(() => here.kept().keep('stored'));
    expect(here.kept().refused).toBe(false);

    const real = localStorage;
    vi.stubGlobal('localStorage', {
      getItem: (key: string) => real.getItem(key),
      removeItem: (key: string) => real.removeItem(key),
      setItem: () => {
        throw new DOMException('full', 'QuotaExceededError');
      },
    });
    act(() => here.kept().keep((now) => `${now}, not stored`));
    act(() => here.kept().keep((now) => `${now}, nor this`));
    expect(here.kept().refused).toBe(true);
    // The storage still has the first word, which is not what is on the page.
    expect(here.shown()).toBe('stored, not stored, nor this');

    vi.unstubAllGlobals();
    act(() => here.kept().keep((now) => `${now}, and all of it again`));
    expect(here.kept().refused).toBe(false);
    here.leave();
    expect(open().shown()).toBe('stored, not stored, nor this, and all of it again');
  });

  it('does not take what it cannot read for words', () => {
    localStorage.setItem(storageKey(NAME), JSON.stringify({ of: 'an earlier version' }));
    expect(open().shown()).toBe('');
  });
});
