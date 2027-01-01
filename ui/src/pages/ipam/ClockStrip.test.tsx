// @vitest-environment happy-dom
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { ClockDoubt, ClockMoved } from '@/api/types/ipam';
import { confirm } from '@/design/Dialog';
import { ClockStrip } from './ClockStrip';

vi.mock('@/design/Dialog', () => ({ confirm: vi.fn() }));
(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const DETAIL = "This computer's clock says 1 January 2000, earlier than what is on record.";
const doubt = (can_confirm: boolean): ClockDoubt => ({
  says: 946_684_800_000,
  on_record: 1_798_800_000_000,
  can_confirm,
  detail: DETAIL,
});
const moved: ClockMoved = { at: 2, by_ms: 1, holders: 3, readings: 1, detail: 'It was moved.' };

let host: HTMLElement;
let root: Root;
const onConfirm = vi.fn();
const onUndo = vi.fn();

beforeEach(() => {
  host = document.createElement('div');
  root = createRoot(host);
  onConfirm.mockClear();
  onUndo.mockClear();
});

afterEach(() => act(() => root.unmount()));

function show(clock?: ClockDoubt, was?: ClockMoved): HTMLButtonElement[] {
  act(() =>
    root.render(
      <ClockStrip doubt={clock} moved={was} busy={false} onConfirm={onConfirm} onUndo={onUndo} />,
    ),
  );
  return [...host.querySelectorAll('button')];
}

async function press(button: HTMLButtonElement | undefined): Promise<void> {
  await act(async () => {
    button?.dispatchEvent(new MouseEvent('click', { bubbles: true }));
    await Promise.resolve();
  });
}

describe('the strip about the clock', () => {
  it('says nothing while the clock is believed', () => {
    show();
    expect(host.innerHTML).toBe('');
  });

  it('offers no way to call the year 2000 right', () => {
    expect(show(doubt(false))).toHaveLength(0);
    expect(host.textContent).toContain(DETAIL);
    expect(host.textContent).toContain('Set its date and time.');
  });

  it('moves times only when somebody was asked and said yes', async () => {
    const [button] = show(doubt(true));
    vi.mocked(confirm).mockResolvedValueOnce(false);
    await press(button);
    expect(onConfirm).not.toHaveBeenCalled();
    vi.mocked(confirm).mockResolvedValueOnce(true);
    await press(button);
    expect(onConfirm).toHaveBeenCalledOnce();
  });

  it('lets what was moved be taken back', async () => {
    const [button] = show(undefined, moved);
    expect(host.textContent).toContain(moved.detail);
    await press(button);
    expect(onUndo).toHaveBeenCalledOnce();
  });
});
