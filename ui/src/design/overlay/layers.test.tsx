// @vitest-environment happy-dom
/**
 * A floating layer is usable from the moment it is on screen. React runs
 * passive effects after the browser has painted, so a layer that started
 * listening there was visible and deaf for an instant: an Escape pressed in
 * that instant was lost, and the dialog stayed open.
 */

import { act, useLayoutEffect, useState } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { Dialog } from '../Dialog';
import { Drawer } from '../Drawer';

let root: Root | null = null;
let host: HTMLElement | null = null;

beforeEach(() => {
  (globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
  host = document.createElement('div');
  host.id = 'root';
  document.body.append(host);
  root = createRoot(host);
});

afterEach(() => {
  act(() => root?.unmount());
  host?.remove();
  root = null;
  host = null;
});

/**
 * Presses Escape from a layout effect: after the layers rendered before it
 * are in the page, and before the browser has painted anything.
 */
function EscapeBeforePaint() {
  useLayoutEffect(() => {
    (document.activeElement ?? document).dispatchEvent(
      new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }),
    );
  }, []);
  return null;
}

it('closes a dialog on an Escape pressed before the page has been painted', () => {
  const onClose = vi.fn();
  act(() =>
    root?.render(
      <>
        <Dialog open onClose={onClose} title="Paste into SW1-LAB" />
        <EscapeBeforePaint />
      </>,
    ),
  );
  expect(onClose).toHaveBeenCalledTimes(1);
});

/** The question for the master password, and a form that an address opens under it. */
function Question({ above, onForm, onQuestion }: { above: 'form' | 'question'; onForm: () => void; onQuestion: () => void }) {
  const [asking, setAsking] = useState(true);
  const question = (
    <Dialog
      key="question"
      open={asking}
      front
      onClose={onQuestion}
      title="Unlock"
      footer={
        <button type="button" onClick={() => setAsking(false)}>
          Carry on
        </button>
      }
    >
      <input aria-label="Master password" data-autofocus />
    </Dialog>
  );
  const form = (
    <Drawer key="form" open onClose={onForm} title="Edit SW-7">
      <input aria-label="Name" />
      <input aria-label="Community" autoFocus />
    </Drawer>
  );
  // Effects run in this order, so the second one opens over the first.
  return above === 'form' ? [question, form] : [form, question];
}

const field = (name: string) => document.querySelector<HTMLInputElement>(`[aria-label="${name}"]`);

for (const above of ['form', 'question'] as const) {
  it(`keeps what stays in front usable when the ${above} opens last`, async () => {
    const onForm = vi.fn();
    const onQuestion = vi.fn();
    act(() => root?.render(<Question above={above} onForm={onForm} onQuestion={onQuestion} />));
    const [form, question] = ['Edit SW-7', 'Unlock'].map((title) =>
      [...document.querySelectorAll<HTMLElement>('[role="dialog"]')].find(
        (layer) => layer.querySelector('h2')?.textContent === title,
      ),
    );
    expect(form?.inert, 'nobody types into what is covered').toBe(true);
    expect(question?.inert).toBe(false);
    expect(document.activeElement).toBe(field('Master password'));

    act(() => {
      document.activeElement?.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }));
      form?.dispatchEvent(new PointerEvent('pointerdown', { bubbles: true }));
    });
    expect(onQuestion, 'Escape and the press beside it').toHaveBeenCalledTimes(2);
    expect(onForm, 'the form keeps what was typed').not.toHaveBeenCalled();

    // Answered: the form is there, and the field it wanted to start in has the focus.
    await act(async () => {
      [...document.querySelectorAll('button')].find((button) => button.textContent === 'Carry on')?.click();
      await new Promise((resolve) => setTimeout(resolve, 0));
    });
    expect(form?.inert).toBe(false);
    expect(document.activeElement).toBe(field('Community'));
  });
}
