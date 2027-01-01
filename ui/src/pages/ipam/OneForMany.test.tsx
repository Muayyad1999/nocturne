// @vitest-environment happy-dom
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { MemoryRouter } from 'react-router';
import { afterEach, beforeEach, describe, expect, it } from 'vitest';
import type { Holder, OneForMany as One } from '@/api/types/ipam';
import { OneForMany } from './OneForMany';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLElement;
let root: Root;

beforeEach(() => {
  host = document.createElement('div');
  root = createRoot(host);
});

afterEach(() => act(() => root.unmount()));

const MAC = '00:1b:21:00:0f:01';

function one(who: Partial<Holder>, over: Partial<One> = {}): One {
  return {
    who: {
      mac: MAC,
      vendor: 'Intel Corporate',
      private_mac: false,
      shared_by: null,
      name: null,
      name_from: null,
      device_id: null,
      kind: 'arp',
      first_seen: 1,
      last_seen: 2,
      until: null,
      current: true,
      seen_by: [
        {
          device_id: 'ds1',
          device: 'DS1',
          interface: 'Vlan10',
          kind: 'arp',
          first_seen: 1,
          last_seen: 2,
          until: null,
          current: true,
        },
      ],
      ...who,
    },
    addresses: 41,
    here: 23,
    ...over,
  };
}

function show(rows: readonly One[]): string | undefined {
  act(() =>
    root.render(
      <MemoryRouter>
        <OneForMany rows={rows} inLab={false} />
      </MemoryRouter>,
    ),
  );
  return host.querySelector('li')?.textContent ?? undefined;
}

describe('a MAC that answers for a whole network', () => {
  it('is named with its maker and the port it is plugged into', () => {
    const port = { device_id: 's1', device: 'SW1', interface: 'Gi0/3', kind: 'access', seen_at: 1 };
    expect(show([one({ port })])).toBe(
      `One MAC answers for 41 addresses in the table of DS1, 23 of them in this block: ${MAC} (Intel Corporate), plugged into SW1 Gi0/3`,
    );
    expect(host.querySelector('a')?.getAttribute('href')).toBe('/devices/s1');
    expect(host.textContent).toContain('pretends to be them');
  });

  it('is called by its name where it has one, and says why it has no port', () => {
    const who = { name: 'FW1', device_id: 'fw1', port_unknown: 'no switch has seen it' };
    expect(show([one(who, { here: 41 })])).toBe(
      `One MAC answers for 41 addresses in the table of DS1: ${MAC} (FW1). Where it is plugged in: no switch has seen it`,
    );
  });

  it('leaves no empty box where nobody does that', () => {
    expect(show([])).toBeUndefined();
    expect(host.textContent).toBe('');
  });
});
