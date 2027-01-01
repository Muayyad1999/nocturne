// @vitest-environment happy-dom
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { MemoryRouter } from 'react-router';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { Conflict } from '@/api/types/ipam';
import { Conflicts } from './Conflicts';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLElement;
let root: Root;

beforeEach(() => {
  host = document.createElement('div');
  root = createRoot(host);
});

afterEach(() => act(() => root.unmount()));

const show = (conflict: Conflict) =>
  act(() =>
    root.render(
      <MemoryRouter>
        <Conflicts
          conflicts={[conflict]}
          onOpenSubject={vi.fn()}
          onFindMac={vi.fn()}
          onPutAside={vi.fn()}
        />
      </MemoryRouter>,
    ),
  );

describe('a device that was entered twice', () => {
  it('has both entries to open, and is not called an address with two holders', () => {
    show({
      id: 'ipam:entered_twice::FOC1',
      kind: 'entered_twice',
      subject: 'AS-1 and Block A',
      detail: 'AS-1 and Block A are one device: both report the serial number FOC1.',
      involved: ['AS-1', 'Block A'].map((device, at) => ({
        kind: 'observation',
        device_id: `d${at + 1}`,
        device,
        interface: 'Vlan99',
        cidr: '10.10.99.11/24',
      })),
      scope: '',
      lab: null,
      prefix_id: 'p1',
    });
    const links = [...host.querySelectorAll('a')].map((a) => [a.textContent, a.getAttribute('href')]);
    expect(links).toEqual([
      ['AS-1', '/devices/d1'],
      ['Block A', '/devices/d2'],
    ]);
    expect(host.textContent).toContain('Entered twice');
    expect(host.textContent).not.toContain('Two holders');
  });
});
