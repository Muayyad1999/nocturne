// @vitest-environment happy-dom
/**
 * What the page of a device says about a device type of a person that does not
 * load. The client is replaced here because the engine saves no such type: it
 * comes from data that an older version wrote.
 */

import { QueryClientProvider, type QueryClient } from '@tanstack/react-query';
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { MemoryRouter } from 'react-router';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { RpcError } from '@/api/errors';
import { createQueryClient } from '@/api/queryClient';
import type { DeviceRow, ProfileProblem } from '@/api/types/core';
import DeviceDetail from './DeviceDetail';

const backend = vi.hoisted(() => ({
  rpc: vi.fn<(method: string, params?: unknown) => Promise<unknown>>(),
}));

vi.mock('@/api/client', () => ({
  rpc: backend.rpc,
  subscribe: () => () => undefined,
}));

const WHY = 'cli.init[1]: `write erase` is sent at every login without anybody seeing it first';
const DEVICE: DeviceRow = {
  id: 'd1',
  name: 'SW1',
  address: '192.0.2.1',
  profile: 'my_switch',
  transport: 'ssh',
  site: '',
  role: '',
  tags: [],
  notes: '',
  monitor: {} as DeviceRow['monitor'],
  protected: false,
  created_at: 1,
  updated_at: 1,
  state: { device_id: 'd1' } as DeviceRow['state'],
};

let queryClient: QueryClient;
let root: Root | null = null;
let host: HTMLElement | null = null;

async function render(problems: ProfileProblem[], loaded: string[]): Promise<string> {
  backend.rpc.mockImplementation(async (method) => {
    if (method === 'devices.get') return DEVICE;
    if (method === 'profiles.list') {
      const profiles = loaded.map((id) => ({ id, name: id, collects: [], devices: 1 }));
      return { profiles, problems, outdated: [] };
    }
    if (method === 'credentials.list' || method === 'collect.status') return [];
    throw new RpcError('unknown_method', `${method} is not in this test`);
  });
  await act(async () => {
    root?.render(
      <MemoryRouter>
        <QueryClientProvider client={queryClient}>
          <DeviceDetail id="d1" />
        </QueryClientProvider>
      </MemoryRouter>,
    );
  });
  await act(async () => {
    await new Promise((resolve) => setTimeout(resolve, 20));
  });
  return host?.textContent ?? '';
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

describe('a device whose type does not load', () => {
  const problem: ProfileProblem = { id: 'my_switch', origin: 'user', problems: [WHY] };

  it('says so with the reason, and where to repair it', async () => {
    const text = await render([problem], []);
    expect(text).toContain('Nothing can be read from it or changed on it');
    expect(text).toContain(WHY);
    expect(text).not.toContain('not installed');
    expect(host?.querySelector('a[href="/settings/device-types"]')).not.toBeNull();
  });

  it('says so too when the built-in type of the same name is used meanwhile', async () => {
    const text = await render([problem], ['my_switch']);
    expect(text).toContain('The built-in device type is used in place of yours');
    expect(text).toContain(WHY);
  });

  it('says nothing about the trouble of another type', async () => {
    const text = await render([{ ...problem, id: 'another' }], ['my_switch']);
    expect(text).toContain('SW1');
    expect(text).not.toContain('could not be loaded');
  });
});
