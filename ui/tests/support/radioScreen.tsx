/**
 * A radio screen without a browser: mounted at an address, in front of
 * `radioClient`'s world, on a clock the test moves.
 *
 * Whether it looks right is for `radio.shots.ts`, and whether a person can
 * use it for `radio.spec.ts`. This is for what is asked of the backend and
 * when, and for the many states of the words, which a browser would take
 * minutes to go through.
 */

import { QueryClientProvider } from '@tanstack/react-query';
import { act, type ReactNode } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { MemoryRouter, useLocation } from 'react-router';
import { vi } from 'vitest';
import { createQueryClient } from '../../src/api/queryClient';
import { ConfirmHost } from '../../src/design/Dialog';
import { NOW } from './radio';

let root: Root | null = null;
let host: HTMLElement | null = null;
let address = '';

function Address() {
  const { pathname, search } = useLocation();
  address = pathname + search;
  return null;
}

/** Mounts `screen` and lets everything it asks for at first be answered. */
export async function mount(screen: ReactNode, at = '/monitoring/radio'): Promise<void> {
  (globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
  vi.useFakeTimers({ now: NOW });
  host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
  act(() => {
    root?.render(
      <QueryClientProvider client={createQueryClient()}>
        <MemoryRouter initialEntries={[at]}>
          {screen}
          <ConfirmHost />
          <Address />
        </MemoryRouter>
      </QueryClientProvider>,
    );
  });
  await later();
}

export function unmount(): void {
  act(() => root?.unmount());
  host?.remove();
  root = null;
  host = null;
  localStorage.clear();
  vi.useRealTimers();
}

/** Lets this much time go by. The default is long enough for one answer and for what it leads to. */
export async function later(ms = 20): Promise<void> {
  await act(async () => {
    await vi.advanceTimersByTimeAsync(ms);
  });
}

/** Where the application is now. */
export function where(): string {
  return address;
}

const CONTROLS = 'button, a, summary, [role="menuitem"], [role="tab"]';

function nameOf(element: Element): string {
  return (element.getAttribute('aria-label') ?? element.textContent ?? '').replace(/\s+/g, ' ').trim();
}

/** Every control of this name, in the order of the page. */
export function controls(name: string, within: ParentNode = document): HTMLElement[] {
  return [...within.querySelectorAll<HTMLElement>(CONTROLS)].filter((element) => nameOf(element) === name);
}

export function control(name: string, within: ParentNode = document): HTMLElement {
  const [found, second] = controls(name, within);
  if (!found) throw new Error(`there is no control “${name}”; there are: ${[...within.querySelectorAll(CONTROLS)].map(nameOf).join(' | ')}`);
  if (second) throw new Error(`there are several controls “${name}”`);
  return found;
}

export async function press(name: string, within?: ParentNode): Promise<void> {
  const found = control(name, within);
  if ((found as HTMLButtonElement).disabled) throw new Error(`“${name}” is disabled`);
  await act(async () => found.click());
  await later();
}

export function field(name: string): HTMLInputElement | HTMLSelectElement {
  // The first text of a label is its name; "required" may stand after it.
  const labelled = [...document.querySelectorAll('label')].find((label) => label.firstChild?.textContent?.trim() === name);
  const found =
    document.querySelector<HTMLInputElement>(`input[aria-label="${name}"], select[aria-label="${name}"]`) ??
    (labelled?.htmlFor ? document.querySelector<HTMLInputElement>(`[id="${labelled.htmlFor}"]`) : labelled?.querySelector('input'));
  if (!found) throw new Error(`there is no field “${name}”`);
  return found;
}

/** Types into a field, or chooses in a select, as React hears it. */
export async function fill(name: string | HTMLInputElement, value: string): Promise<void> {
  const found = typeof name === 'string' ? field(name) : name;
  const prototype = found instanceof HTMLSelectElement ? HTMLSelectElement.prototype : HTMLInputElement.prototype;
  const setter = Object.getOwnPropertyDescriptor(prototype, 'value')?.set;
  await act(async () => {
    setter?.call(found, value);
    found.dispatchEvent(new Event(found instanceof HTMLSelectElement ? 'change' : 'input', { bubbles: true }));
  });
  await later();
}

/** The text of the page, or of a part of it, with every run of white space as one space. */
export function text(within: ParentNode & { textContent: string | null } = document.body): string {
  return (within.textContent ?? '').replace(/\s+/g, ' ').trim();
}

/** The rows of a table by its name, each as the text of its cells. */
export function rowsOf(table: string): string[][] {
  const found = document.querySelector(`[aria-label="${table}"]`);
  if (!found) throw new Error(`there is no table “${table}”`);
  return [...found.querySelectorAll('tbody tr[data-row]')].map((row) => [...row.querySelectorAll('td')].map((cell) => text(cell)));
}
