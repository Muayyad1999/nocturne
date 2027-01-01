// @vitest-environment happy-dom
/** Settings → About shows the licences of what others made, word for word. */

import { QueryClientProvider } from '@tanstack/react-query';
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { createQueryClient } from '@/api/queryClient';

const engine = vi.hoisted(() => ({ answer: () => Promise.resolve({}) as Promise<unknown> }));

vi.mock('@/api/client', () => ({
  rpc: (method: string) =>
    method === 'system.licences' ? engine.answer() : Promise.reject(new Error(`asked for ${method}`)),
  subscribe: () => () => undefined,
}));

const { Licences } = await import('./Licences');

let root: Root;
let host: HTMLElement;

/** Draws it, and waits until the engine's answer is on the screen. */
async function open(until: string): Promise<void> {
  act(() =>
    root.render(
      <QueryClientProvider client={createQueryClient()}>
        <Licences />
      </QueryClientProvider>,
    ),
  );
  await act(() => vi.waitFor(() => expect(host.textContent).toContain(until), { timeout: 5000 }));
}

beforeEach(() => {
  (globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
  host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
});

afterEach(() => {
  act(() => root.unmount());
  host.remove();
});

it('shows the text of every licence, of the engine and of the interface', async () => {
  engine.answer = () =>
    Promise.resolve({
      components: [
        {
          id: 'recog',
          what: 'the open collection Recog',
          licence: 'BSD-2-Clause',
          link: 'https://github.com/rapid7/recog',
          text: 'Copyright (c) 2014-2015, Rapid7',
        },
      ],
    });
  await open('Recog');
  const shown = [...host.querySelectorAll('li')].map((one) => one.textContent ?? '');
  const of = (name: string) => shown.find((text) => text.includes(name)) ?? '';
  expect(of('Recog')).toContain('BSD-2-Clause');
  expect(of('Recog')).toContain('Copyright (c) 2014-2015, Rapid7');
  expect(of('the font Inter')).toContain('SIL OPEN FONT LICENSE');
  expect(of('the font JetBrains Mono')).toContain('SIL OPEN FONT LICENSE');
  expect(of('Lucide')).toContain('ISC License');
});

it('says that the engine did not answer, and still shows what the interface knows', async () => {
  engine.answer = () => Promise.reject(Object.assign(new Error('gone'), { code: 'unknown_method' }));
  await open('The engine did not say what it ships');
  expect(host.textContent).toContain('the icons of Lucide');
});
