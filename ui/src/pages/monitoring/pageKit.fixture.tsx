/**
 * What the component tests of this screen share: the page with what stands
 * around it, and the few things a person does to one. Each test file mocks
 * `@/api/client` with the engine of `engine.fixture.ts`.
 */

import { QueryClientProvider } from '@tanstack/react-query';
import { act, type ReactNode } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { MemoryRouter, useLocation, useNavigate, type NavigateFunction } from 'react-router';
import { vi } from 'vitest';
import { createQueryClient } from '@/api/queryClient';
import { ConfirmHost } from '@/design/Dialog';
import { engine } from './engine.fixture';

let root: Root | null = null;
let address = '';
let navigate: NavigateFunction | undefined;

function Address() {
  const { pathname, search } = useLocation();
  address = pathname + search;
  navigate = useNavigate();
  return null;
}

export const page = {
  async open(ui: ReactNode, at = '/'): Promise<void> {
    (globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
    vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout', 'setInterval', 'clearInterval', 'Date'] });
    const host = document.createElement('div');
    document.body.append(host);
    root = createRoot(host);
    act(() =>
      root?.render(
        <QueryClientProvider client={createQueryClient()}>
          <MemoryRouter initialEntries={[at]}>
            <Address />
            {ui}
            <ConfirmHost />
          </MemoryRouter>
        </QueryClientProvider>,
      ),
    );
    await settle();
  },
  close(): void {
    act(() => root?.unmount());
    root = null;
    document.body.replaceChildren();
    window.localStorage.clear();
    engine.calls = [];
    engine.answers = {};
    engine.handlers.clear();
    vi.useRealTimers();
  },
  /** Where the page is: path and query. */
  address: () => address,
  /** Follows a link, as the strip's Open does. */
  async go(to: string): Promise<void> {
    act(() => void navigate?.(to));
    await settle();
  },
};

/** Lets what has been asked be answered, and what is refetched because of it. */
export async function settle(): Promise<void> {
  for (let round = 0; round < 3; round += 1) await act(() => vi.advanceTimersByTimeAsync(60));
}

/** The engine publishes an event. */
export async function emit(topic: string, payload: unknown = {}): Promise<void> {
  await act(async () => {
    for (const entry of [...engine.handlers]) if (entry.topic === topic) entry.handler({ topic, payload, at: Date.now() });
  });
  await settle();
}

export const words = (node: Element | null | undefined) => (node?.textContent ?? '').replace(/\s+/g, ' ').trim();

/** An element by its name, as a screen reader says it: its `aria-label`, its label, or its words. */
export function named<E extends HTMLElement = HTMLElement>(selector: string, name: string): E | undefined {
  return [...document.querySelectorAll<E>(selector)].find(
    (el) => (el.getAttribute('aria-label') ?? words(el.closest('label') ?? el)) === name,
  );
}

export const button = (name: string) => named<HTMLButtonElement>('button', name);
export const box = (name: string) => named<HTMLInputElement>('input[type="checkbox"]', name);
export const list = (name: string) => named<HTMLSelectElement>('select', name);
export const input = (name: string) => named<HTMLInputElement>('input', name);

/** The dialog with this title, or the one in front. */
export function dialog(title?: string): HTMLElement | undefined {
  const open = [...document.querySelectorAll<HTMLElement>('[role="dialog"], [role="alertdialog"]')];
  return title === undefined ? open.at(-1) : open.find((el) => words(el.querySelector('h2')) === title);
}

export async function press(target: HTMLElement | undefined): Promise<void> {
  if (!target) throw new Error('there is nothing to press');
  act(() => target.click());
  await settle();
}

/** Types into a field or chooses from a list, past React's own record of its value. */
export async function put(target: HTMLInputElement | HTMLSelectElement | undefined, value: string): Promise<void> {
  if (!target) throw new Error('there is no such field');
  const proto = target instanceof HTMLSelectElement ? HTMLSelectElement.prototype : HTMLInputElement.prototype;
  act(() => {
    Object.getOwnPropertyDescriptor(proto, 'value')?.set?.call(target, value);
    target.dispatchEvent(new Event(target instanceof HTMLSelectElement ? 'change' : 'input', { bubbles: true }));
  });
  await settle();
}

export const key = (name: string) =>
  act(async () => {
    (document.activeElement ?? document.body).dispatchEvent(new KeyboardEvent('keydown', { key: name, bubbles: true, cancelable: true }));
    await vi.advanceTimersByTimeAsync(60);
  });
