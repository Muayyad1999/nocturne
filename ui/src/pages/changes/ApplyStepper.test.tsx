// @vitest-environment happy-dom
/**
 * The checks after a change, as a person sees them.
 *
 * The engine marks a check it could not make with `not_run` and leaves `ok`
 * true, so that nothing is rolled back for it. A screen that only looks at
 * `ok` would tick it.
 */

import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import type { Check } from '@/api/types/changes';
import { ApplyStepper, Checks } from './ApplyStepper';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLElement;
let root: Root;

beforeEach(() => {
  host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
});

afterEach(() => {
  act(() => root.unmount());
  host.remove();
});

function shown(checks: Check[]): HTMLElement[] {
  act(() => root.render(<Checks checks={checks} label="Checks on CORE-1" />));
  return [...host.querySelectorAll<HTMLElement>('[data-testid="verify-check"]')];
}

const icon = (row: HTMLElement | undefined) => row?.querySelector('svg')?.getAttribute('class') ?? '';

describe('the checks after a change', () => {
  it('say that one which was not run was not run, whatever `ok` holds', () => {
    const rows = shown([
      { name: 'configuration', ok: true, detail: 'as predicted' },
      { name: 'ospf', ok: true, not_run: true, detail: 'this device type cannot list its neighbours' },
      { name: 'bgp', ok: false, not_run: true, detail: 'the session was closed' },
      { name: 'reachability', ok: false, detail: 'no answer from 192.0.2.1' },
    ]);
    expect(rows.map((row) => row.dataset.state)).toEqual(['passed', 'not run', 'not run', 'failed']);
    // The word is on the screen, and the mark is not the one of a passed check.
    expect(rows[1]?.textContent).toContain('not run');
    expect(icon(rows[1])).not.toBe(icon(rows[0]));
    expect(icon(rows[1])).not.toBe(icon(rows[3]));
    expect(host.querySelector('[data-testid="checks-not-run"]')?.textContent).toBe(
      '2 checks were not run: that is neither a pass nor a failure, and nothing here counts it as one.',
    );
  });

  it('say nothing of it when every check was run', () => {
    const rows = shown([{ name: 'configuration', ok: true, detail: 'as predicted' }]);
    expect(rows[0]?.textContent).toContain('passed');
    expect(host.querySelector('[data-testid="checks-not-run"]')).toBeNull();
  });

  it('show both of two checks with one name', () => {
    const rows = shown([
      { name: 'signal', ok: true, detail: '−58 dBm at TOWER-A' },
      { name: 'signal', ok: false, detail: '−81 dBm at TOWER-B' },
    ]);
    expect(rows.map((row) => row.dataset.state)).toEqual(['passed', 'failed']);
  });
});

describe('the steps of a change', () => {
  it('end with the last one reported, where there may have been more', () => {
    const result = { state: 'applying', steps: [{ name: 'backup', ok: true, detail: '', at: 1 }] } as never;
    const states = (known?: boolean) => {
      act(() => root.render(<ApplyStepper result={result} guard={false} known={known} label="Pipeline on SW1" />));
      return [...host.querySelectorAll<HTMLElement>('[data-testid="apply-step"]')].map((row) => row.dataset.status);
    };
    expect(states(false)).toEqual(['done']);
    expect(states().slice(0, 2)).toEqual(['done', 'running']);
  });

  it('are the pipeline’s own unless a change brings steps of its own', () => {
    act(() =>
      root.render(
        <ApplyStepper
          result={undefined}
          guard={false}
          label="Pipeline on TOWER-A"
          rows={[
            { name: 'set', label: 'Set', status: 'done', detail: 'frequency', at: 1 },
            { name: 'follow', label: 'Peer registers', status: 'running', detail: 'in progress, up to 180 s' },
          ]}
        />,
      ),
    );
    const rows = [...host.querySelectorAll<HTMLElement>('[data-testid="apply-step"]')];
    expect(rows.map((row) => row.dataset.status)).toEqual(['done', 'running']);
    expect(rows[1]?.textContent).toContain('in progress, up to 180 s');
  });
});
