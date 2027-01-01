// @vitest-environment happy-dom
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { MemoryRouter } from 'react-router';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import type { DhcpServed } from '@/api/types/ipam';
import { DhcpNotRead } from './NotRead';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLElement;
let root: Root;

beforeEach(() => {
  host = document.createElement('div');
  root = createRoot(host);
});

afterEach(() => act(() => root.unmount()));

function show(cidrs: readonly Partial<DhcpServed>[]) {
  const rows = cidrs.map((row) => ({
    device_id: 'r1',
    device: 'EDGE',
    cidr: '10.1.10.0/24',
    ranges: null,
    gateways: [],
    dns: [],
    lease: { seconds: null, from: 'not_read' } as const,
    not_understood: [],
    read_at: 1,
    ...row,
  }));
  act(() =>
    root.render(
      <MemoryRouter>
        <DhcpNotRead rows={rows} />
      </MemoryRouter>,
    ),
  );
}

describe('a network whose DHCP range nobody knows', () => {
  it('names the router to look on, and the pool', () => {
    show([{ pool: 'STAFF' }, { cidr: '10.1.20.0/24', pool: '10.1.20.0/24' }]);
    expect(host.textContent).toContain('DHCP range not known');
    expect([...host.querySelectorAll('li')].map((item) => item.textContent)).toEqual([
      'EDGE, which serves 10.1.10.0/24 (STAFF)',
      'EDGE, which serves 10.1.20.0/24',
    ]);
    expect(host.querySelector('a')?.getAttribute('href')).toBe('/devices/r1');
  });

  it('says nothing where nobody hands out addresses', () => {
    show([]);
    expect(host.textContent).toBe('');
  });
});
