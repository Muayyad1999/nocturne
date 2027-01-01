// @vitest-environment happy-dom
/**
 * The notice about a device type somebody made before the built-in one was
 * repaired. The client is replaced here because no method of the engine makes
 * such a type: whatever is saved today is not old. That the engine finds them
 * is tested in `nocturne-app`, `profiles.rs`.
 */

import { QueryClientProvider, type QueryClient } from '@tanstack/react-query';
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { MemoryRouter } from 'react-router';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { RpcError } from '@/api/errors';
import { createQueryClient } from '@/api/queryClient';
import type { OutdatedProfile } from '@/api/types/core';
import { useShellStatusItems } from '@/app/builtins';
import { useStatusItems } from '@/app/StatusBar/statusItems';
import { DeviceTypes } from './DeviceTypes';

const backend = vi.hoisted(() => ({
  rpc: vi.fn<(method: string, params?: unknown) => Promise<unknown>>(),
}));

vi.mock('@/api/client', () => ({
  rpc: backend.rpc,
  subscribe: () => () => undefined,
}));

const COPY: OutdatedProfile = {
  id: 'my_switch',
  builtin: 'cisco_ios',
  replaces: false,
  reads_more: ['more ftp://192.0.2.1/x'],
  reads_less: ['show logging'],
};

let queryClient: QueryClient;
let root: Root | null = null;
let host: HTMLElement | null = null;

function Shell() {
  useShellStatusItems();
  return null;
}

async function render(outdated: OutdatedProfile[]): Promise<void> {
  backend.rpc.mockImplementation(async (method) => {
    if (method === 'profiles.list') return { profiles: [], problems: [], outdated };
    throw new RpcError('unknown_method', `${method} is not in this test`);
  });
  await act(async () => {
    root?.render(
      <MemoryRouter>
        <QueryClientProvider client={queryClient}>
          <Shell />
          <DeviceTypes />
        </QueryClientProvider>
      </MemoryRouter>,
    );
  });
  await act(async () => {
    await new Promise((resolve) => setTimeout(resolve, 20));
  });
}

beforeEach(() => {
  (globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
  queryClient = createQueryClient();
  backend.rpc.mockReset();
  host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
});

afterEach(() => {
  act(() => root?.unmount());
  host?.remove();
  root = null;
  host = null;
  queryClient.clear();
});

describe('a device type older than the repair of the built-in one', () => {
  it('is named with what it reads differently, and in the status bar from the start', async () => {
    await render([COPY]);
    const text = host?.textContent ?? '';
    expect(text).toContain('Your device type my_switch was made from the built-in cisco_ios');
    expect(text).toContain('which the built-in type refuses: more ftp://192.0.2.1/x');
    expect(text).toContain('which the built-in type lets run: show logging');
    expect(useStatusItems.getState().items['older-types']?.label).toBe('1 device type to check');
  });

  it('says so when the built-in type is not used at all', async () => {
    await render([{ ...COPY, id: 'cisco_ios', replaces: true, reads_less: [] }]);
    const text = host?.textContent ?? '';
    expect(text).toContain('cisco_ios takes the place of a built-in one');
    expect(text).not.toContain('which the built-in type lets run');
  });

  it('leaves no trace when there is none', async () => {
    await render([]);
    expect(host?.textContent).not.toContain('older than the repair');
    expect(useStatusItems.getState().items['older-types']).toBeUndefined();
  });
});
