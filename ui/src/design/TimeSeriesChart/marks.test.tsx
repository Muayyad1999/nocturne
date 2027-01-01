// @vitest-environment happy-dom
/**
 * Moments marked on a chart, and what else its axis says.
 *
 * A mark is worth nothing if it can only be seen: it is also in the tooltip,
 * in the table and in what a screen reader is told. And one that the chart
 * does not show is not claimed.
 *
 * The 2D context is stood in for by one that notes the text it is asked to
 * draw, as in `tableView.test.tsx`; `tests/radio.shots.ts` has the pictures.
 */

import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { formatDateTime } from '@/lib/time';
import type { TimeSeriesChartProps } from './TimeSeriesChart';

const T0 = Date.UTC(2026, 10, 23, 8, 0, 0);
const MINUTE = 60_000;
const HOUR = 60 * MINUTE;

let root: Root | null = null;
let host: HTMLElement | null = null;
let width = 640;
/** What was written on the canvas since the last look, and how many lines were drawn dashed. */
let written: { text: string; x: number }[] = [];
let filled = 0;

async function render(props: Partial<TimeSeriesChartProps>): Promise<void> {
  const { TimeSeriesChart } = await import('./TimeSeriesChart');
  if (!root) {
    host = document.createElement('div');
    document.body.append(host);
    root = createRoot(host);
  }
  written = [];
  await act(async () => {
    root?.render(
      <TimeSeriesChart
        title="Signal"
        utc
        timestamps={[T0, T0 + 30 * MINUTE, T0 + HOUR]}
        series={[{ id: 'a', label: 'A', values: [1, 2, 3] }]}
        {...props}
      />,
    );
  });
}

const chart = () => document.querySelector<HTMLElement>('[role="group"][aria-label^="Signal: line chart"]');
const told = () => chart()?.getAttribute('aria-label') ?? '';
const drawn = () => written.map(({ text }) => text);

beforeEach(() => {
  (globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
  width = 640;
  filled = 0;
  const pen = new Proxy(
    {
      measureText: (text: string) => ({ width: text.length * 6 }),
      fillText: (text: string, x: number) => {
        written.push({ text: String(text), x });
      },
      fill: () => {
        filled += 1;
      },
    } as Record<string, unknown>,
    { get: (target, name) => (name in target ? target[name as string] : () => undefined), set: () => true },
  );
  vi.spyOn(HTMLCanvasElement.prototype, 'getContext').mockReturnValue(pen as never);
  vi.spyOn(HTMLElement.prototype, 'clientWidth', 'get').mockImplementation(() => width);
  vi.stubGlobal('ResizeObserver', class {
    observe() {}
    disconnect() {}
    unobserve() {}
  });
  vi.stubGlobal('Path2D', class {
    constructor() {
      return new Proxy(this, { get: (target, name) => (name in target ? target[name as never] : () => undefined) });
    }
  });
  if (!('fonts' in document)) {
    Object.defineProperty(document, 'fonts', { value: { ready: Promise.resolve() }, configurable: true });
  }
});

afterEach(() => {
  act(() => root?.unmount());
  host?.remove();
  root = null;
  host = null;
  vi.unstubAllGlobals();
});

describe('a marked moment', () => {
  const mark = { at: T0 + 20 * MINUTE, label: 'to 5795/40' };

  it('is on the plot, and is told to somebody who does not see it', async () => {
    await render({ marks: [mark] });
    expect(drawn()).toContain('to 5795/40');
    expect(told()).toContain(`Marked at ${formatDateTime(mark.at, { utc: true })}: to 5795/40.`);
  });

  it('is in the table, at the first sample after it', async () => {
    await render({ marks: [mark] });
    act(() => document.querySelector<HTMLButtonElement>('button[aria-label="Show as table"]')?.click());
    const rows = [...document.querySelectorAll('tbody tr[data-row]')].map((row) =>
      [...row.querySelectorAll('td')].map((cell) => cell.textContent),
    );
    expect(rows.map((cells) => cells[1])).toEqual(['', 'to 5795/40', '']);
  });

  it('is in the tooltip where the pointer or the arrow keys stand on it', async () => {
    await render({ marks: [mark] });
    const plot = chart();
    await act(async () => plot?.focus());
    const press = (key: string) => act(async () => plot?.dispatchEvent(new KeyboardEvent('keydown', { key, bubbles: true })) as never);
    await press('Home');
    expect(document.querySelector('[data-mark]')).toBeNull();
    await press('ArrowRight');
    expect(document.querySelector('[data-mark]')?.textContent).toContain('to 5795/40');
  });

  it('outside the times that are plotted is neither drawn nor claimed', async () => {
    await render({ marks: [{ at: T0 - HOUR, label: 'before' }, { at: T0 + 2 * HOUR, label: 'after' }] });
    expect(drawn()).not.toContain('before');
    expect(drawn()).not.toContain('after');
    expect(told()).not.toContain('arked');
    act(() => document.querySelector<HTMLButtonElement>('button[aria-label="Show as table"]')?.click());
    expect([...document.querySelectorAll('th')].map((head) => head.textContent)).not.toContain('Marked');
  });

  it('after the last sample is at the edge, for as long as that sample stands for', async () => {
    // Samples every thirty minutes: the newest move is not missing for as long as that.
    const late = { at: T0 + HOUR + 20 * MINUTE, label: 'to 5500/40' };
    await render({ marks: [late] });
    expect(drawn()).toContain('to 5500/40');
    expect(told()).toContain(`Marked at ${formatDateTime(late.at, { utc: true })}: to 5500/40.`);
    act(() => document.querySelector<HTMLButtonElement>('button[aria-label="Show as table"]')?.click());
    const cells = [...document.querySelectorAll('tbody tr[data-row]')].map((row) => row.querySelectorAll('td')[1]?.textContent);
    // Newest first.
    expect(cells).toEqual(['to 5500/40', '', '']);
  });

  it('that comes while the chart is open is drawn without new samples', async () => {
    await render({ marks: [mark] });
    await render({ marks: [mark, { at: T0 + 50 * MINUTE, label: 'to 5755/40' }] });
    expect(drawn()).toContain('to 5755/40');
  });

  it('keeps its line and loses its label where that would run into the one before it', async () => {
    const close = { at: mark.at + MINUTE, label: 'to 5755/40' };
    await render({ marks: [mark, close] });
    expect(drawn()).toContain('to 5795/40');
    expect(drawn()).not.toContain('to 5755/40');
    // It is still told: only the room on the picture was too small.
    expect(told()).toContain('to 5755/40');
  });

  it('is one of too many to listen to when there are more than five', async () => {
    await render({ marks: Array.from({ length: 6 }, (_, index) => ({ at: T0 + index * MINUTE, label: `move ${index}` })) });
    expect(told()).toContain('6 moments are marked: the table names each.');
    expect(told()).not.toContain('move 3');
  });
});

describe('the dates under a chart', () => {
  it('do not run into one another where a day ends right after the first tick', async () => {
    const start = Date.UTC(2026, 10, 23, 23, 0, 0);
    await render({
      timestamps: Array.from({ length: 25 }, (_, index) => start + index * HOUR),
      series: [{ id: 'a', label: 'A', values: Array.from({ length: 25 }, () => 1) }],
    });
    const dates = written.filter(({ text }) => /^\d{4}-\d{2}-\d{2}$/.test(text)).sort((a, b) => a.x - b.x);
    expect(dates.length).toBeGreaterThan(0);
    for (const [index, date] of dates.entries()) {
      const next = dates[index + 1];
      // Centred on its tick, six pixels to a letter here.
      if (next && next.text !== date.text) expect(next.x - date.x).toBeGreaterThanOrEqual(date.text.length * 6);
    }
  });
});

describe('the names at the ends of the lines', () => {
  const long = [
    { id: 'a', label: 'a name that is longer than a small chart can spare', values: [1, 2, 3] },
    { id: 'b', label: 'B', values: [30, 20, 10] },
  ];
  const labels = () => [...(chart()?.parentElement?.querySelectorAll('[data-end-label], [class*="endLabel"]') ?? [])].map((label) => label.textContent);

  it('stand there while the plot can spare the room, and leave it to the legend when it cannot', async () => {
    width = 1_600;
    await render({ series: long });
    expect(labels()).toHaveLength(2);
    act(() => root?.unmount());
    root = null;
    host?.remove();
    width = 420;
    await render({ series: long });
    expect(labels()).toEqual([]);
  });
});

describe('the wash under a lone line', () => {
  it('is there where its height stands for something, and not on an axis that leaves zero out', async () => {
    await render({ min: 0 });
    const washed = filled;
    act(() => root?.unmount());
    root = null;
    host?.remove();
    filled = 0;
    await render({ min: 5735, max: 5805, series: [{ id: 'a', label: 'A', values: [5745, 5745, 5795] }] });
    expect(filled).toBeLessThan(washed);
  });
});
