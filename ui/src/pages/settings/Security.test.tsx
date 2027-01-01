// @vitest-environment happy-dom
/** What Settings → Security offers about the vault, as far as what is known of it goes. */

import { QueryClientProvider } from '@tanstack/react-query';
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { MemoryRouter } from 'react-router';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { createQueryClient } from '@/api/queryClient';
import type { VaultStatus } from '@/api/types/core';

const engine = vi.hoisted(() => ({ vault: null as unknown }));

vi.mock('@/api/client', () => ({
  rpc: (method: string) => {
    if (method === 'vault.state') return engine.vault;
    if (method === 'settings.get') return Promise.resolve({ host_key_policy: 'tofu' });
    return Promise.resolve([]);
  },
  subscribe: () => () => undefined,
}));

const { Security } = await import('./Security');

let root: Root;
let host: HTMLElement;

async function open(vault: Promise<VaultStatus>): Promise<void> {
  engine.vault = vault;
  act(() =>
    root.render(
      <MemoryRouter>
        <QueryClientProvider client={createQueryClient()}>
          <Security />
        </QueryClientProvider>
      </MemoryRouter>,
    ),
  );
  await act(() => new Promise<void>((done) => setTimeout(done, 20)));
}

/** The buttons of the vault's own card, which is the first. */
const offered = () =>
  [...(host.querySelector('section')?.querySelectorAll('button') ?? [])].map((button) => button.textContent?.trim());

beforeEach(() => {
  (globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
  host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
});

afterEach(() => {
  act(() => root.unmount());
  document.body.replaceChildren();
});

it.each([
  ['open', ['Set a master password']],
  ['unlocked', ['Change master password', 'Lock now']],
  ['locked', ['Unlock…']],
] as const)('a vault that is %s has what can be done about it', async (state, buttons) => {
  await open(Promise.resolve({ state, since: 1 }));
  expect(offered()).toEqual(buttons);
});

it('offers neither a first password nor another one while it is not known whether there is one', async () => {
  await open(new Promise(() => undefined));
  expect(host.textContent).toContain('Credential vault');
  expect(offered()).toEqual([]);
});
