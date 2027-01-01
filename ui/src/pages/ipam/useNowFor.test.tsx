// @vitest-environment happy-dom
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { formatRelative } from '@/lib/time';
import { useNowFor } from './useNowFor';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

function Age({ at }: { at: number | null }) {
  const now = useNowFor(at);
  return at === null ? 'never' : formatRelative(at, now);
}

let host: HTMLElement;
let root: Root;

const show = (at: number | null) => {
  act(() => root.render(<Age at={at} />));
  return host.textContent;
};
const wait = (ms: number) => {
  act(() => vi.advanceTimersByTime(ms));
  return host.textContent;
};

beforeEach(() => {
  vi.useFakeTimers();
  // Between two ticks of every clock there is: a slow one is 31 s behind.
  vi.setSystemTime(new Date('2026-12-24T14:20:31Z'));
  host = document.createElement('div');
  root = createRoot(host);
});

afterEach(() => {
  act(() => root.unmount());
  vi.useRealTimers();
});

describe('the clock beside "read 7s ago"', () => {
  it('never says that a table read this moment will be read in half a minute', () => {
    expect(show(Date.now())).toBe('just now');
  });

  it('takes a server whose clock is ahead for one that has just read', () => {
    expect(show(Date.now() + 20_000)).toBe('just now');
  });

  it('does not count by a clock that is a year ahead', () => {
    expect(show(Date.now() + 370 * 24 * 60 * 60_000)).toMatch(/^in /);
  });

  it('goes on by itself, in seconds at first and in minutes later', () => {
    show(Date.now());
    expect(wait(20_000)).toBe('20s ago');
    expect(wait(1_000)).toBe('21s ago');
    expect(wait(5 * 60_000)).toBe('5m ago');
  });

  it('has nothing to count from where nothing was ever read', () => {
    expect(show(null)).toBe('never');
    expect(wait(120_000)).toBe('never');
  });
});
