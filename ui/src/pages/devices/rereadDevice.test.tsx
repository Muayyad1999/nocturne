// @vitest-environment happy-dom
/**
 * The drawer of a device that is read again while it is open. Every poll and
 * every connection test writes to the device, so this happens within seconds,
 * and it used to fill the form anew: what somebody had typed was gone, and
 * with the answer of a test the way to the host key it asked about.
 */

import { QueryClientProvider, type QueryClient } from '@tanstack/react-query';
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { MemoryRouter } from 'react-router';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { createQueryClient } from '@/api/queryClient';
import type { ConnectionTest, DeviceRow } from '@/api/types/core';
import { DeviceDrawer } from './DeviceDrawer';

const REFUSED: ConnectionTest = {
  ok: false,
  elapsed_ms: 90,
  profile_detected: false,
  warnings: [],
  failed_at: 'connect',
  error: {
    code: 'host_key',
    message: 'SW-7 showed a key nobody has confirmed',
    details: { host: '10.0.0.7', port: 22 },
  },
};

vi.mock('@/api/client', () => ({
  rpc: vi.fn((method: string) => (method === 'devices.test' ? Promise.resolve(REFUSED) : new Promise(() => {}))),
  subscribe: () => () => {},
}));

const device = (patch: Partial<DeviceRow>): DeviceRow =>
  ({
    id: 'd7',
    name: 'SW-7',
    address: '10.0.0.7',
    port: 22,
    transport: 'ssh',
    profile: 'cisco_ios',
    credential_id: null,
    jump_device_id: null,
    site: '',
    role: '',
    tags: [],
    notes: '',
    protected: false,
    monitor: { enabled: false, icmp: true, snmp: false, snmp_credential_id: null, snmp_port: null, interval_s: 60 },
    ...patch,
  }) as DeviceRow;

let root: Root;
let host: HTMLElement;
let queries: QueryClient;

function show(row: DeviceRow): Promise<void> {
  return act(async () => {
    root.render(
      <QueryClientProvider client={queries}>
        <MemoryRouter>
          <DeviceDrawer open device={row} devices={[row]} onClose={() => {}} />
        </MemoryRouter>
      </QueryClientProvider>,
    );
  });
}

const button = (label: string) =>
  [...document.querySelectorAll('button')].find((entry) => entry.textContent?.includes(label));
const nameField = () =>
  [...document.querySelectorAll('input')].find((entry) => /^(SW|EDGE)-/.test(entry.value)) as HTMLInputElement;

beforeEach(() => {
  (globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
  host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
  queries = createQueryClient();
});

afterEach(() => {
  act(() => root.unmount());
  host.remove();
});

it('keeps what was typed and what the test came back with when the device is read again', async () => {
  await show(device({ updated_at: 1 }));
  await act(async () => button('Test connection')?.click());
  await vi.waitFor(() => expect(button('Look at the key…')).toBeDefined());
  await act(async () => {
    Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value')?.set?.call(nameField(), 'SW-7-new');
    nameField().dispatchEvent(new Event('input', { bubbles: true }));
  });

  await show(device({ updated_at: 2 }));
  expect(button('Look at the key…')).toBeDefined();
  expect(nameField().value).toBe('SW-7-new');
});

it('is filled anew for another device', async () => {
  await show(device({}));
  await act(async () => button('Test connection')?.click());
  await vi.waitFor(() => expect(button('Look at the key…')).toBeDefined());

  await show(device({ id: 'd8', name: 'EDGE-8' }));
  expect(button('Look at the key…')).toBeUndefined();
  expect(nameField().value).toBe('EDGE-8');
});
