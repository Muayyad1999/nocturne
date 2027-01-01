// @vitest-environment happy-dom
/**
 * Trying a device from its own page: what the button does is what is switched
 * on for the device, and what the answer offers is taken over for this device
 * and changes nothing else about it.
 */

import { QueryClientProvider, type QueryClient } from '@tanstack/react-query';
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { MemoryRouter } from 'react-router';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { RpcError } from '@/api/errors';
import { createQueryClient } from '@/api/queryClient';
import type { ConnectionTest, DeviceRow } from '@/api/types/core';
import DeviceDetail from './DeviceDetail';
import { deviceRow } from './fixtures';
import { button, press, settle } from './testing';

const backend = vi.hoisted(() => ({
  rpc: vi.fn<(method: string, params?: unknown) => Promise<unknown>>(),
}));

vi.mock('@/api/client', () => ({
  rpc: backend.rpc,
  subscribe: () => () => undefined,
}));

const ANSWERED: ConnectionTest = {
  ok: true,
  elapsed_ms: 14,
  profile_detected: false,
  warnings: [],
  snmp: {
    ok: true,
    sys_name: 'block-c',
    sys_descr: 'Cisco IOS Software, C2960X Software',
    detection: { profile_id: 'cisco_ios', method: 'snmp', evidence: 'Cisco IOS Software' },
    warnings: [],
    elapsed_ms: 14,
  },
};

let queryClient: QueryClient;
let root: Root;
let host: HTMLElement;

async function show(device: DeviceRow, search = ''): Promise<void> {
  const answers: Record<string, unknown> = {
    'app.methods': ['devices.test', 'probe.ping'],
    'devices.get': device,
    'devices.list': [device],
    'devices.test': ANSWERED,
    'devices.update': device,
    'credentials.list': [],
    'profiles.list': { profiles: [{ id: 'cisco_ios', name: 'Cisco IOS' }], problems: [] },
    'probe.ping': { job_id: 'j1', run_id: 'r1' },
    'jobs.get': {
      id: 'j1',
      state: 'succeeded',
      result: { address: device.address, sent: 3, received: 3, avg_ms: 0.42 },
    },
  };
  backend.rpc.mockImplementation(async (method) => {
    if (method in answers) return answers[method];
    throw new RpcError('unknown_method', `no such method: ${method}`);
  });
  act(() =>
    root.render(
      <QueryClientProvider client={queryClient}>
        <MemoryRouter initialEntries={[`/devices/${device.id}${search}`]}>
          <DeviceDetail id={device.id} />
        </MemoryRouter>
      </QueryClientProvider>,
    ),
  );
  await settle();
}

const sent = (method: string) =>
  backend.rpc.mock.calls.filter(([name]) => name === method).map(([, params]) => params);

beforeEach(() => {
  (globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
  backend.rpc.mockReset();
  queryClient = createQueryClient();
  host = document.createElement('div');
  host.id = 'root';
  document.body.append(host);
  root = createRoot(host);
});

afterEach(() => {
  act(() => root.unmount());
  host.remove();
  queryClient.clear();
});

it('pings a device that is only watched for being there, which has no login to test', async () => {
  await show(deviceRow({ transport: 'none', address: '10.0.4.9' }));
  await press('Ping');
  expect(sent('probe.ping')).toEqual([{ host: '10.0.4.9', count: 3 }]);
  expect(sent('devices.test')).toEqual([]);
  expect(document.body.textContent).toContain('It answers: 3 of 3, 0.4 ms');
});

it('has nothing to press for a device with nothing switched on', async () => {
  await show(
    deviceRow({
      transport: 'none',
      monitor: { enabled: true, icmp: false, snmp: false, interval_s: 60 },
    }),
  );
  expect(button('Test').disabled).toBe(true);
  expect(button('Test').title).toContain('Nothing is switched on');
});

it('says of a device without an address that there is nobody to ask', async () => {
  await show(
    deviceRow({
      address: '',
      transport: 'none',
      monitor: { enabled: false, icmp: true, snmp: true, interval_s: 60 },
    }),
  );
  expect(button('Test').disabled).toBe(true);
  expect(button('Test').title).toContain('no address');
  expect(document.body.textContent).toContain('None: it has no address to ask');
});

it('opens the form its address asks for, and takes that out of the address when it is closed', async () => {
  await show(deviceRow({ name: 'sw-9' }), '?edit=monitoring');
  expect(document.querySelector('[role="dialog"]')?.textContent).toContain('Edit sw-9');
  await press('Close');
  expect(document.querySelector('[role="dialog"]')).toBeNull();
});

it('takes over the name and the type a device answered with, one at a time', async () => {
  await show(
    deviceRow({
      name: '10.0.4.9',
      address: '10.0.4.9',
      transport: 'none',
      monitor: { enabled: true, icmp: true, snmp: true, interval_s: 60 },
    }),
  );
  await press('Test');
  expect(sent('devices.test')).toEqual([{ id: '10.0.4.9' }]);
  expect(document.body.textContent).not.toContain('Log in');

  await press('Call it “block-c”');
  await press('Use this device type');
  // Each alone: what else is set for the device is not sent back with it.
  expect(sent('devices.update')).toEqual([
    { id: '10.0.4.9', name: 'block-c' },
    { id: '10.0.4.9', profile: 'cisco_ios' },
  ]);
});
