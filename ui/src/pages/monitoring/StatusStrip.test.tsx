// @vitest-environment happy-dom
/** What the strip says is in the way of monitoring has its way out beside it. */

import { QueryClientProvider, type UseQueryResult } from '@tanstack/react-query';
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { MemoryRouter } from 'react-router';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import type { RpcError } from '@/api/errors';
import { createQueryClient } from '@/api/queryClient';
import type { AlertSummary, MonitorStatus } from '@/api/types/monitor';
import { useVaultGate } from '@/app/VaultGate/gate';
import { StatusStrip } from './StatusStrip';

vi.mock('@/api/client', () => ({
  rpc: vi.fn(() => new Promise(() => {})),
  subscribe: () => () => {},
}));

const answered = <T,>(data: T) => ({ data, isError: false, isPending: false }) as UseQueryResult<T, RpcError>;

let root: Root;
let host: HTMLElement;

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

/** The strip, over an engine that says this is in the way. */
function show(problems: MonitorStatus['problems']): void {
  const status = { enabled: true, polls_per_min: 0, last_cycle_ms: 0, problems } as unknown as MonitorStatus;
  act(() =>
    root.render(
      <MemoryRouter>
        <QueryClientProvider client={createQueryClient()}>
          <StatusStrip
            status={answered(status)}
            devices={answered([])}
            summary={answered({ open: 0, by_severity: {} } as unknown as AlertSummary)}
          />
        </QueryClientProvider>
      </MemoryRouter>,
    ),
  );
}

it('asks for the master password beside what the locked vault keeps from being read', () => {
  useVaultGate.setState({ carriedOn: 1 });
  show([{ kind: 'vault_locked', message: 'SNMP is not read: the vault is locked', count: 3 }]);
  expect(host.textContent).toContain('SNMP is not read: the vault is locked');
  act(() => host.querySelector('button')?.click());
  expect(useVaultGate.getState().carriedOn, 'the question is open again').toBeNull();
});

it('leads from a device that cannot be read to the form of that device, each to its own', () => {
  show([
    { kind: 'snmp_credential', message: '`SW-7` has no credential', device_id: 'sw7' },
    { kind: 'snmp_credential', message: '`SW-9` has no credential', device_id: 'sw9' },
    { kind: 'no_probe', message: '`CAM-1` has nothing to probe it with', device_id: 'cam1' },
    { kind: 'maintenance', message: 'A window is open' },
  ]);
  const links = [...host.querySelectorAll('a')].filter((link) => /Edit the device|window/.test(link.textContent ?? ''));
  expect(links.map((link) => [link.textContent, link.getAttribute('href')])).toEqual([
    ['Edit the device', '/devices/sw7?edit=monitoring'],
    ['Edit the device', '/devices/sw9?edit=monitoring'],
    ['Edit the device', '/devices/cam1?edit=monitoring'],
    ['Show the windows', '/monitoring/rules'],
  ]);
});
