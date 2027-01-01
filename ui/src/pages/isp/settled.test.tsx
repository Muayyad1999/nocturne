// @vitest-environment happy-dom
/**
 * What is typed is asked about once it stands still, and never answered with
 * what was typed before it.
 */

import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { useSettled } from './settled';

interface ProbeProps {
  value: unknown;
  ms: number;
  /** What the hook answered, render by render. */
  answers: unknown[];
}

function Probe({ value, ms, answers }: ProbeProps) {
  answers.push(useSettled(value, ms));
  return null;
}

let root: Root | null = null;

beforeEach(() => {
  (globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
  vi.useFakeTimers();
  root = createRoot(document.createElement('div'));
});

afterEach(() => {
  act(() => root?.unmount());
  root = null;
  vi.useRealTimers();
});

function show(value: unknown, ms: number, answers: unknown[]): unknown {
  act(() => root?.render(<Probe value={value} ms={ms} answers={answers} />));
  return answers.at(-1);
}

const wait = (ms: number) => act(() => void vi.advanceTimersByTime(ms));

describe('what is being typed', () => {
  it('is asked about once, after the typing stops, and not letter by letter', () => {
    const answers: unknown[] = [];
    show({ text: 'R' }, 300, answers);
    for (const text of ['Ro', 'Rou', 'Rout']) {
      // Nothing to ask, rather than the answer to the word before.
      expect(show({ text }, 300, answers)).toBeNull();
      wait(200);
      expect(answers.at(-1)).toBeNull();
    }
    wait(100);
    expect(answers.at(-1)).toEqual({ text: 'Rout' });
    // The same thing said again is not a change: nothing is asked twice.
    expect(show({ text: 'Rout' }, 300, answers)).toEqual({ text: 'Rout' });
  });

  it('is asked about at once when it was one press', () => {
    const answers: unknown[] = [];
    expect(show('last-month', 0, answers)).toBe('last-month');
    expect(show('this-month', 0, answers)).toBe('this-month');
    expect(answers).not.toContain(null);
  });

  it('asks nothing for what is not finished', () => {
    const answers: unknown[] = [];
    show({ text: 'Rout' }, 300, answers);
    wait(300);
    expect(show(null, 300, answers)).toBeNull();
    wait(300);
    expect(answers.at(-1)).toBeNull();
  });
});
