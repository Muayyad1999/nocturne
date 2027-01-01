/** Mounting a screen of cameras in a test, over an engine that is stood in for. */

import { QueryClientProvider } from '@tanstack/react-query';
import { act, type ReactNode } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { MemoryRouter, useLocation } from 'react-router';
import { createQueryClient } from '@/api/queryClient';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let root: Root | null = null;
let address = '';

function Address() {
  const { pathname, search } = useLocation();
  address = `${pathname}${search}`;
  return null;
}

/** Where the router is now. */
export const addressNow = () => address;

export async function mount(screen: ReactNode, at = '/cameras'): Promise<void> {
  const host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
  await act(async () => {
    root?.render(
      <QueryClientProvider client={createQueryClient()}>
        <MemoryRouter initialEntries={[at]}>
          {screen}
          <Address />
        </MemoryRouter>
      </QueryClientProvider>,
    );
  });
  await settled();
}

/** Lets answers arrive and what follows from them. */
export async function settled(ms = 20): Promise<void> {
  await act(async () => {
    await new Promise((done) => setTimeout(done, ms));
  });
}

/** Waits for what comes by itself, such as an answer after a pause in typing. */
export async function until(words: string): Promise<void> {
  for (let attempt = 0; attempt < 100 && !text().includes(words); attempt += 1) await settled(30);
  if (!text().includes(words)) throw new Error(`no "${words}" in: ${text()}`);
}

export function unmount(): void {
  act(() => root?.unmount());
  root = null;
  document.body.replaceChildren();
}

export const text = () => document.body.textContent ?? '';

/** The button or link whose name begins with `name`. */
export function button(name: string): HTMLElement {
  const found = [...document.querySelectorAll<HTMLElement>('button, a, [role="menuitem"]')].find((one) =>
    (one.getAttribute('aria-label') ?? one.textContent ?? '').trim().startsWith(name),
  );
  if (!found) throw new Error(`no button ${name} in: ${text()}`);
  return found;
}

export async function press(name: string): Promise<void> {
  await act(async () => button(name).click());
  await settled();
}

/** Types into the field whose label begins with `name`. */
export async function type(name: string, value: string): Promise<void> {
  const field = [...document.querySelectorAll<HTMLInputElement | HTMLTextAreaElement>('input, textarea')].find(
    (one) => (one.getAttribute('aria-label') ?? one.labels?.[0]?.textContent ?? '').startsWith(name),
  );
  if (!field) throw new Error(`no field ${name}`);
  await act(async () => {
    const own = Object.getOwnPropertyDescriptor(Object.getPrototypeOf(field), 'value');
    own?.set?.call(field, value);
    field.dispatchEvent(new Event('input', { bubbles: true }));
  });
  await settled();
}
