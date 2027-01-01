// @vitest-environment happy-dom
/**
 * Setting how many devices are monitored at once: a building full of switches
 * is given its community in one go, and nobody is left to find out later which
 * of them got none.
 */

import { QueryClientProvider, type QueryClient } from '@tanstack/react-query';
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import { RpcError } from '@/api/errors';
import { createQueryClient } from '@/api/queryClient';
import type { Credential, CredentialInput, DeviceRow } from '@/api/types/core';
import { useToasts } from '@/design/Toast';
import { BulkEditDialog } from './BulkEditDialog';
import { COMMUNITY, deviceRow, login } from './fixtures';
import { button, choose, field, flip, key, press, said, settle, type } from './testing';

const backend = vi.hoisted(() => ({
  rpc: vi.fn<(method: string, params?: unknown) => Promise<unknown>>(),
}));

vi.mock('@/api/client', () => ({
  rpc: backend.rpc,
  subscribe: () => () => undefined,
}));

let logins: Credential[];
let devices: DeviceRow[];
let change: (params: unknown) => unknown;
let queryClient: QueryClient;
let root: Root | null = null;
let host: HTMLElement | null = null;
const onClose = vi.fn();

const watched = (id: string, over: Partial<DeviceRow> = {}) =>
  deviceRow({ id, name: id, transport: 'none', ...over });
const sent = (method: string) =>
  backend.rpc.mock.calls.filter(([name]) => name === method).map(([, params]) => params);
const text = () => document.querySelector('[role="dialog"]')?.textContent ?? '';

async function show(): Promise<void> {
  act(() =>
    root?.render(
      <QueryClientProvider client={queryClient}>
        <BulkEditDialog open onClose={onClose} ids={devices.map(({ id }) => id)} />
      </QueryClientProvider>,
    ),
  );
  await settle();
}

beforeEach(() => {
  (globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
  onClose.mockReset();
  logins = [login('Campus', COMMUNITY), login('Plain')];
  devices = [watched('annex-1'), watched('annex-2')];
  change = () => ({ count: devices.length, without_snmp: 0 });
  backend.rpc.mockReset();
  backend.rpc.mockImplementation(async (method, params) => {
    if (method === 'credentials.list') return logins;
    if (method === 'devices.list') return devices;
    if (method === 'profiles.list') return { profiles: [], problems: [] };
    if (method === 'devices.bulk_update') return change(params);
    if (method === 'credentials.create') {
      const input = params as CredentialInput;
      const made = login(input.name ?? '', COMMUNITY);
      logins = [...logins, made];
      return made;
    }
    throw new RpcError('unknown_method', `no such method: ${method}`);
  });
  queryClient = createQueryClient();
  host = document.createElement('div');
  host.id = 'root';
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

it('sets SNMP, its login, its port and how often, and nothing that was not ticked', async () => {
  await show();
  await flip('SNMP');
  await flip('SNMP login');
  await choose('SNMP login', 'Campus');
  await flip('SNMP port');
  await type('SNMP port', '1161');
  await flip('Ask every');
  await type('Ask every', '300');
  expect(text()).toContain(
    'This will switch on SNMP, ask over SNMP with “Campus”, ask on SNMP port 1161, ask every 5m on 2 devices.',
  );
  await press('Apply to 2 devices');
  expect(sent('devices.bulk_update')).toEqual([
    {
      ids: ['annex-1', 'annex-2'],
      monitor_snmp: true,
      snmp_credential_id: 'campus',
      snmp_port: 1161,
      interval_s: 300,
    },
  ]);
  expect(onClose).toHaveBeenCalled();
});

it('gives them a login that is typed on the spot, without it having to be saved first', async () => {
  await show();
  await flip('SNMP');
  await flip('SNMP login');
  await press('New…');
  expect(document.activeElement).toBe(field('Community'));
  await type('Community', 'annexread');
  await press('Apply to 2 devices');
  expect(sent('credentials.create')).toEqual([
    { name: 'SNMP', snmp_version: 'v2c', snmp_community: 'annexread' },
  ]);
  expect(sent('devices.bulk_update')).toEqual([
    { ids: ['annex-1', 'annex-2'], monitor_snmp: true, snmp_credential_id: 'snmp' },
  ]);
});

it('says by name which devices would be switched on with nothing to ask them with', async () => {
  devices = [
    watched('annex-1'),
    watched('annex-2', {
      monitor: { enabled: true, icmp: true, snmp: false, snmp_credential_id: 'campus', interval_s: 60 },
    }),
  ];
  await show();
  await flip('SNMP');
  expect(text()).toContain('1 device would be switched on for SNMP and have no login');
  expect(text()).toContain('annex-1');
  await flip('SNMP login');
  await choose('SNMP login', 'Campus');
  expect(text()).not.toContain('would be switched on for SNMP');
});

it('says that simulated devices keep how they are monitored', async () => {
  useToasts.setState({ toasts: [], history: [], unread: 0 });
  change = () => ({ count: 2, without_snmp: 1 });
  await show();
  await flip('SNMP');
  await press('Apply to 2 devices');
  expect(useToasts.getState().toasts.map(({ description }) => description)).toEqual([
    'The SNMP settings of 1 simulated device stay as they are.',
  ]);
});

it('says which devices stay unwatched because they have no address', async () => {
  devices = [watched('annex-1'), watched('annex-2', { address: '' })];
  await show();
  expect(text()).not.toContain('has no address');
  await flip('Monitoring');
  expect(text()).toContain('annex-2 has no address, so there is nobody to ask: it stays unwatched.');
  await flip('SNMP');
  expect(text(), 'nor does it lack a login').not.toMatch(/annex-2[^.]*Choose an SNMP login/);
});

it('keeps what was ticked when the engine refuses, and closes the box alone on Escape', async () => {
  change = () => {
    throw new RpcError('invalid', 'annex-2: the port has to be from 1 to 65535');
  };
  await show();
  await flip('SNMP login');
  await press('New…');
  await key('Escape');
  expect(onClose).not.toHaveBeenCalled();
  expect(document.activeElement).toBe(field('SNMP login'));
  await choose('SNMP login', 'Campus');
  await press('Apply to 2 devices');
  expect(onClose).not.toHaveBeenCalled();
  expect(field('SNMP login').value).toBe('Campus');
  expect(button('Apply to 2 devices').disabled).toBe(false);
});

it('does not send a port or an interval that cannot be', async () => {
  await show();
  await flip('Ask every');
  await type('Ask every', '2');
  expect(said(field('Ask every'))).toContain('From 5 seconds to 86400');
  expect(button('Apply to 2 devices').disabled).toBe(true);
});
