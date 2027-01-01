// @vitest-environment happy-dom
/**
 * The list of labs against an engine that is a few lines of test: a lab that
 * is being started says so to everybody who looks, and can be stopped. A real
 * one is stopped that way in `crates/nocturne-lab/tests/busy.rs`.
 */

import { QueryClientProvider } from '@tanstack/react-query';
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { MemoryRouter } from 'react-router';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { RpcError } from '@/api/errors';
import { createQueryClient } from '@/api/queryClient';
import { dismissToast, getToasts } from '@/design/Toast/toasts';
import LabList from './LabList';
import { notStarted } from './RunState';

const engine = vi.hoisted(() => ({
  state: { running: false, starting: true },
  asked: [] as string[],
}));

vi.mock('@/api/client', () => ({
  rpc: (method: string) => {
    if (method === 'labs.list') {
      const lab = { id: 'lab-1', name: 'Ring', description: '', nodes: 60, devices: 60, links: 60 };
      return Promise.resolve([{ ...lab, updated_at: 1, ...engine.state }]);
    }
    if (method === 'labs.stop') engine.asked.push(method);
    return new Promise(() => {});
  },
  subscribe: () => () => undefined,
}));

let root: Root;
let host: HTMLElement;

beforeEach(async () => {
  (globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
  engine.asked = [];
  host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
  await act(async () => {
    root.render(
      <QueryClientProvider client={createQueryClient()}>
        <MemoryRouter>
          <LabList />
        </MemoryRouter>
      </QueryClientProvider>,
    );
    await new Promise((resolve) => setTimeout(resolve, 20));
  });
});

afterEach(() => {
  act(() => root.unmount());
  host.remove();
});

function button(name: string): HTMLButtonElement | undefined {
  return [...host.querySelectorAll('button')].find((item) => item.textContent?.trim() === name);
}

it('says that a lab is being started, and lets it be stopped', () => {
  expect(host.textContent).toContain('Starting');
  expect(host.textContent).not.toContain('Stopped');
  expect(button('Start')).toBeUndefined();

  // The second click of somebody who double-clicked Start.
  act(() => {
    button('Stop')?.dispatchEvent(new MouseEvent('click', { bubbles: true, detail: 2 }));
  });
  expect(engine.asked).toEqual([]);
  act(() => {
    button('Stop')?.dispatchEvent(new MouseEvent('click', { bubbles: true, detail: 1 }));
  });
  expect(engine.asked).toEqual(['labs.stop']);
});

it('calls a start that somebody stopped no failure', () => {
  notStarted(new RpcError('cancelled', 'the lab `Ring` was stopped while it was being started'));
  notStarted(new RpcError('conflict', '1 lab runs already'));
  const said = getToasts().map((item) => [item.tone, item.title]);
  expect(said).toEqual([
    ['info', 'The lab was stopped before it ran'],
    ['error', 'The lab did not start'],
  ]);
  for (const item of getToasts()) dismissToast(item.id);
});
