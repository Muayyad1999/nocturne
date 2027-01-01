// @vitest-environment happy-dom
import { act, type ReactElement } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { afterEach, describe, expect, it } from 'vitest';
import type { Lease, Route, Vlan } from '@/api/types/core';
import { KindTable, routeState, vlanPorts } from './collected';

let root: Root | null = null;
let host: HTMLElement | null = null;

/** What the element shows, as text. */
function shown(element: ReactElement): string {
  host = document.createElement('div');
  document.body.append(host);
  root = createRoot(host);
  act(() => root?.render(element));
  return host.textContent ?? '';
}

afterEach(() => {
  act(() => root?.unmount());
  host?.remove();
  root = null;
  host = null;
});

const route = (more: Partial<Route>): Route => ({
  prefix: '0.0.0.0/0',
  protocol: 'static',
  next_hop: '10.0.0.1',
  interface: '',
  vrf: '',
  ...more,
});

const lease = (more: Partial<Lease>): Lease => ({
  address: '',
  mac: '02:aa:30:00:00:53',
  state: 'reserved',
  reserved: true,
  disabled: false,
  blocked: false,
  interface: 'vlan30',
  ...more,
});

describe('what a route is doing', () => {
  it('is said only where the device said it', () => {
    expect(routeState(route({ active: true })).label).toBe('In use');
    expect(routeState(route({ active: false })).label).toBe('Not in use');
    expect(routeState(route({ active: false, disabled: true })).label).toBe('Switched off');
    expect(routeState(route({ active: true, action: 'blackhole' })).label).toBe('Discards');
    // Read before the device was asked for any of it.
    expect(routeState(route({})).label).toBe('—');
  });

  it('a route that leads nowhere says so where the next hop would stand', () => {
    const text = shown(
      <KindTable
        kind="routes"
        empty="none"
        rows={[route({ next_hop: '', active: true, action: 'blackhole' })]}
      />,
    );
    expect(text).toContain('blackhole');
    expect(text).toContain('Discards');
  });
});

describe('the ports of a VLAN', () => {
  it('without its tag are marked, and nothing is said where the listing does not tell', () => {
    const vlan: Vlan = { id: 30, name: '', status: 'active', interfaces: ['trunk', 'access'] };
    expect(vlanPorts(vlan)).toEqual(['trunk', 'access']);
    expect(vlanPorts({ ...vlan, tagged: ['trunk'], untagged: ['access'] })).toEqual([
      'trunk',
      'access (untagged)',
    ]);
  });
});

describe('the DHCP leases', () => {
  it('a reservation without an address of its own names the pool', () => {
    const text = shown(
      <KindTable
        kind="leases"
        empty="none"
        rows={[lease({ pool: 'pool30' }), lease({ address: '10.0.0.9', disabled: true })]}
      />,
    );
    expect(text).toContain('any of pool30');
    expect(text).toContain('10.0.0.9');
    expect(text).toContain('Switched off');
  });

  it('what a client calls itself does not pass for its MAC address', () => {
    const text = shown(
      <KindTable
        kind="leases"
        empty="none"
        rows={[lease({ mac: '', client_id: '1:2:aa:30:0:0:60' })]}
      />,
    );
    expect(text).toContain('client id 1:2:aa:30:0:0:60');
  });
});
