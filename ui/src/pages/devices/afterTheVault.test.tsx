// @vitest-environment happy-dom
/**
 * A form an address opens, and the question for the master password: the one
 * that opens last lies on top, and it must not be the form.
 */

import { QueryClientProvider, type QueryClient } from '@tanstack/react-query';
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { createQueryClient } from '@/api/queryClient';
import type { VaultStatus } from '@/api/types/core';
import { carryOnWithout, useVaultGate } from '@/app/VaultGate/gate';
import { useAfterTheVault } from './afterTheVault';

let answer: (status: Partial<VaultStatus>) => void;
vi.mock('@/api/client', () => ({
  rpc: vi.fn(() => new Promise((resolve) => (answer = resolve as typeof answer))),
  subscribe: () => () => {},
}));

let root: Root;
let host: HTMLElement;
let queries: QueryClient;

function Form() {
  return useAfterTheVault() ? <p>the form</p> : null;
}

beforeEach(async () => {
  (globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
  useVaultGate.setState({ carriedOn: null });
  host = document.createElement('div');
  root = createRoot(host);
  queries = createQueryClient();
  await act(async () =>
    root.render(
      <QueryClientProvider client={queries}>
        <Form />
      </QueryClientProvider>,
    ),
  );
});

afterEach(() => act(() => root.unmount()));

it('opens at once where no password is asked for', async () => {
  expect(host.textContent, 'nobody knows yet').toBe('');
  await act(async () => answer({ state: 'open' }));
  await vi.waitFor(() => expect(host.textContent).toBe('the form'));
});

it('waits behind the question, and is not taken away by the next one', async () => {
  await act(async () => answer({ state: 'locked', since: 7 }));
  await act(async () => new Promise((resolve) => setTimeout(resolve, 20)));
  expect(host.textContent).toBe('');

  await act(async () => carryOnWithout(7));
  expect(host.textContent).toBe('the form');

  // Somebody presses "Unlock…" in the form: it is still there underneath.
  await act(async () => useVaultGate.setState({ carriedOn: null }));
  expect(host.textContent).toBe('the form');
});
