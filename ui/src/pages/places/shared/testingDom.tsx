/**
 * What the component tests of these pages do with a page: put it there, type,
 * press, click. Nothing in the application imports it.
 */

import { act, type ReactNode } from 'react';
import { createRoot, type Root } from 'react-dom/client';

let root: Root | null = null;
let host: HTMLElement | null = null;

export function mount(node: ReactNode): HTMLElement {
  (globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
  if (!host) {
    host = document.createElement('div');
    host.id = 'root';
    document.body.append(host);
    root = createRoot(host);
  }
  act(() => root?.render(node));
  return host;
}

export function unmount(): void {
  act(() => root?.unmount());
  host?.remove();
  root = null;
  host = null;
}

/** Types over what is selected in the field, as a person does. */
export function type(field: HTMLInputElement | HTMLTextAreaElement, text: string): void {
  const proto = field instanceof HTMLTextAreaElement ? HTMLTextAreaElement.prototype : HTMLInputElement.prototype;
  act(() => {
    field.focus();
    Object.getOwnPropertyDescriptor(proto, 'value')?.set?.call(field, text);
    field.dispatchEvent(new Event('input', { bubbles: true }));
  });
}

/** Presses a key and says whether somebody took it. */
export function press(target: Element | null, key: string, more: KeyboardEventInit = {}): boolean {
  if (!target) throw new Error(`nothing to press ${key} on`);
  const event = new KeyboardEvent('keydown', { key, bubbles: true, cancelable: true, ...more });
  act(() => {
    target.dispatchEvent(event);
  });
  return event.defaultPrevented;
}

export function click(target: Element | null | undefined, more: MouseEventInit = {}): void {
  if (!target) throw new Error('nothing to click on');
  act(() => {
    target.dispatchEvent(new MouseEvent('click', { bubbles: true, cancelable: true, ...more }));
  });
}

/** Lets answers arrive and the page draw them. */
export async function settle(): Promise<void> {
  await act(async () => {
    await new Promise((done) => setTimeout(done, 0));
  });
}

/** The first element of that role whose name or text is, or fits, `name`. */
export function byName(selector: string, name: string | RegExp, within: ParentNode = document): HTMLElement {
  const fits = (text: string | null | undefined) =>
    text != null && (typeof name === 'string' ? text.trim() === name : name.test(text));
  const all = [...within.querySelectorAll<HTMLElement>(selector)];
  const found = all.find((one) => fits(one.getAttribute('aria-label')) || fits(one.textContent));
  if (!found) {
    const there = all.map((one) => one.getAttribute('aria-label') ?? one.textContent).join(' | ');
    throw new Error(`no ${selector} called ${String(name)}; there: ${there}`);
  }
  return found;
}
