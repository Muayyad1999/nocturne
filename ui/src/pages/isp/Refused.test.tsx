// @vitest-environment happy-dom
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { RpcError } from '@/api/errors';
import { Refused } from './Refused';

let host: HTMLElement;
let root: Root;

beforeEach(() => {
  (globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
  host = document.createElement('div');
  root = createRoot(host);
});
afterEach(() => act(() => root.unmount()));

/** 3 March 2031, 01:00 in Baghdad, which is the 2nd in UTC. */
const CLOCK = new RpcError('conflict', 'the clock of this computer is far from the books', {
  reason: 'clock',
  now: Date.UTC(2031, 2, 2, 22),
  last_entry: Date.UTC(2027, 0, 1, 9),
  utc_offset_minutes: 180,
});

it('asks whether the date is right, with both dates, and sends it again only when told so', () => {
  const again = vi.fn();
  act(() => root.render(<Refused error={CLOCK} onDateRight={again} />));
  expect(host.textContent).toContain('This computer’s clock says 3 March 2031');
  expect(host.textContent).toContain('last entry in the books is of 1 January 2027');
  expect(host.textContent).toContain('Nothing has been written yet');
  expect(again).not.toHaveBeenCalled();
  act(() => host.querySelector('button')?.click());
  expect(again).toHaveBeenCalledOnce();
});

it('offers no answer where there is nothing to send again', () => {
  act(() => root.render(<Refused error={CLOCK} />));
  expect(host.querySelector('button')).toBeNull();
  expect(host.textContent).toContain('clock of this computer');
});

it('does not take another refusal for the question', () => {
  act(() =>
    root.render(
      <Refused error={new RpcError('conflict', 'it is issued')} onDateRight={() => undefined} />,
    ),
  );
  expect(host.querySelector('button')).toBeNull();
  expect(host.textContent).toBe('It is issued.');
});
