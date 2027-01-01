// @vitest-environment happy-dom
/**
 * The sheet on the page: every line the engine composed, each with a way to
 * what it is about. What the lines say is the engine's and is tested there
 * (`crates/nocturne-ops/tests/handover.rs`, `night.rs`); this holds the page
 * to showing all of it.
 */

import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { MemoryRouter } from 'react-router';
import { afterEach, describe, expect, it } from 'vitest';
import type { Sheet } from '@/api/types/ops';
import { HandoverSheet } from './HandoverSheet';
import { momentText } from './moments';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const at = (hour: number, minute: number) => new Date(2026, 11, 25, hour, minute).getTime();

/** Of the shift tester's night: a cut fibre, a console nobody planned, and a gap. */
const SHEET: Sheet = {
  sections: [
    {
      id: 'log',
      heading: 'Shift log',
      lines: [{ when: { from: { at: at(4, 15) } }, parts: [{ text: 'Called the guard — Sara' }] }],
    },
    {
      id: 'happened',
      heading: 'What happened',
      lines: [
        {
          when: { from: { at: at(4, 19) }, to: { at: at(4, 22) } },
          tone: 'good',
          lab: true,
          parts: [
            { text: 'BldB/B-AGG', ref: { type: 'device', id: 'd1' } },
            { text: ' and 10 more at Building B were down for 2 min. Incident: ' },
            { text: 'Building B dark', ref: { type: 'incident', id: 'i1' } },
          ],
          more: [
            {
              when: { from: { at: at(4, 19) }, to: { at: at(4, 21) } },
              parts: [{ text: 'BldB/B-SW01', ref: { type: 'device', id: 'd2' } }],
            },
            {
              when: { from: { at: at(4, 20) }, to: { at: at(4, 22) } },
              parts: [{ text: 'BldB/B-SW02', ref: { type: 'device', id: 'd3' } }],
            },
          ],
        },
      ],
    },
    {
      id: 'changes',
      heading: 'Changes and configuration',
      lines: [
        {
          when: { from: { at: at(4, 25) } },
          tone: 'warn',
          parts: [
            { text: 'AS2', ref: { type: 'config_version', id: '7', device_id: 'd4' } },
            { text: ' was changed by hand after ' },
            { at: at(4, 0) },
            { text: ': no change made here did it' },
          ],
        },
        // Something this version has no screen for.
        { parts: [{ text: 'A policy', ref: { type: 'policy', id: 'p1' } }] },
      ],
    },
    {
      id: 'changes',
      heading: 'Changes',
      lines: [],
      missing: { reason: 'failed', message: 'It could not be read: the database is locked' },
    },
  ],
};

let root: Root | null = null;

function show(without?: string[]): HTMLElement {
  const host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
  act(() =>
    root?.render(
      <MemoryRouter>
        <HandoverSheet sheet={SHEET} without={without} />
      </MemoryRouter>,
    ),
  );
  return host;
}

afterEach(() => {
  act(() => root?.unmount());
  root = null;
  document.body.replaceChildren();
});

const links = (host: ParentNode) =>
  [...host.querySelectorAll('a')].map((link) => [link.textContent, link.getAttribute('href')]);

describe('a sheet on the page', () => {
  it('has every line, and each leads to what it names', () => {
    const host = show();
    expect(host.querySelectorAll('[data-testid="handover-line"]')).toHaveLength(4);
    expect(links(host)).toEqual([
      ['BldB/B-AGG', '/devices/d1'],
      ['Building B dark', '/ops/incidents?incident=i1'],
      // That version in the history of that very device, not the list of all of them.
      ['AS2', '/config/history?device=d4&kind=running&version=7'],
    ]);
    // What has no screen here is named, and leads nowhere wrong.
    expect(host.textContent).toContain('A policy');
    expect(host.textContent).toContain(
      `AS2 was changed by hand after ${momentText({ at: at(4, 0) })}: no change made here did it`,
    );
    expect(host.querySelector('[data-tone="good"]')?.textContent).toContain('LAB');
  });

  it('opens what a line puts together, with the times of each', () => {
    const host = show();
    const all = [...host.querySelectorAll('button')].find((button) => button.textContent === 'Show all 2');
    expect(all?.getAttribute('aria-expanded')).toBe('false');
    expect(host.textContent).not.toContain('B-SW02');
    act(() => all?.click());
    expect(all?.getAttribute('aria-expanded')).toBe('true');
    expect(host.textContent).toContain(
      `${momentText({ at: at(4, 20) })}–${momentText({ at: at(4, 22) })}BldB/B-SW02`,
    );
  });

  it('says why a part is missing where that part would be, beside what there is of it', () => {
    const host = show();
    const [there, missing] = host.querySelectorAll('[data-section="changes"]');
    expect(there?.textContent).toContain('AS2');
    expect(missing?.textContent).toContain('the database is locked');
  });

  it('leaves out what stands elsewhere on the page, and nothing else', () => {
    const host = show(['log']);
    expect(host.textContent).not.toContain('Called the guard');
    expect(host.querySelectorAll('[data-section]')).toHaveLength(3);
  });
});
