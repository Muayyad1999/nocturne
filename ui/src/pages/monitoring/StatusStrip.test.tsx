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

it('while monitoring is switched off it says since when nobody looked, and where the switch is', () => {
  const at = new Date();
  at.setHours(0, 0, 30);
  act(() =>
    root.render(
      <MemoryRouter>
        <QueryClientProvider client={createQueryClient()}>
          <StatusStrip
            status={answered({ enabled: false, polls_per_min: 0, last_cycle_ms: 0, problems: [] } as unknown as MonitorStatus)}
            devices={answered([])}
            summary={answered({ open: 2, by_severity: { high: 2 }, monitoring_off: { last_look_at: at.getTime() } } as unknown as AlertSummary)}
          />
        </QueryClientProvider>
      </MemoryRouter>,
    ),
  );
  expect(host.textContent).toContain('Monitoring is switched off: nothing here has been looked at since 00:00.');
  expect(host.textContent).not.toContain('no alert can fire');
  expect(host.querySelector('a[href="/settings/monitoring"]')?.textContent).toBe('Settings → Monitoring');
});

it('asks for the master password beside what the locked vault keeps from being read', () => {
  useVaultGate.setState({ carriedOn: 1 });
  const status = {
    enabled: true,
    polls_per_min: 0,
    last_cycle_ms: 0,
    problems: [{ kind: 'vault_locked', message: 'SNMP is not read: the vault is locked', count: 3 }],
  } as unknown as MonitorStatus;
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
  expect(host.textContent).toContain('SNMP is not read: the vault is locked');
  act(() => host.querySelector('button')?.click());
  expect(useVaultGate.getState().carriedOn, 'the question is open again').toBeNull();
});
