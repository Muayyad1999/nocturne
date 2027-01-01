// @vitest-environment happy-dom
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { MemoryRouter } from 'react-router';
import { afterEach, beforeEach, expect, it } from 'vitest';
import type { Holder, PrefixDetail } from '@/api/types/ipam';
import { PrefixPanel } from './PrefixPanel';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLElement;
let root: Root;

beforeEach(() => {
  host = document.createElement('div');
  root = createRoot(host);
});

afterEach(() => act(() => root.unmount()));

const firewall: Holder = {
  mac: '00:1b:21:00:0f:01',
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
  seen_by: [],
};

const detail: PrefixDetail = {
  prefix: {
    id: 'p1',
    cidr: '10.1.10.0/24',
    name: 'Cameras',
    description: '',
    tags: [],
    source: 'manual',
    discovered_from: [],
    created_at: 1,
    updated_at: 1,
    parent_id: null,
    depth: 0,
    children: 0,
    usable: 254,
    usable_text: '254',
    used: 20,
    reserved: 0,
    taken: 0,
    free: 234,
    util_pct: 7.9,
    util_known: true,
    documented: 0,
    observed: 20,
    child_coverage_pct: 0,
    devices: [],
    lab: null,
  },
  addresses: [],
  free_ranges: [],
  free_child_prefixes: [],
  grid: false,
  note: '',
  taken: [],
  not_read: [],
  dhcp_not_read: [
    {
      device_id: 'r1',
      device: 'EDGE',
      pool: 'CAMERAS',
      cidr: '10.1.10.0/24',
      ranges: null,
      gateways: [],
      dns: [],
      lease: { seconds: null, from: 'not_read' },
      not_understood: ['class'],
      read_at: 1,
    },
  ],
  facts: {
    range: null,
    gateway: null,
    vlan: null,
    dns: null,
    served_by: null,
    servers: [],
    relays: [],
    fill: null,
    within: [],
  },
  one_for_many: [{ who: firewall, addresses: 20, here: 20 }],
  coverage: [],
};

// What is known to be missing or odd about a block is no use in the answer of
// the engine: it has to stand beside the addresses it is about.
it('a block says beside its addresses what its tables cannot tell', () => {
  const nothing = () => undefined;
  act(() =>
    root.render(
      <MemoryRouter>
        <PrefixPanel
          detail={detail}
          labNames={new Map()}
          selectedAddress={null}
          onSelectAddress={nothing}
          rereading={false}
          onReread={nothing}
          onEdit={nothing}
          onMakeBlock={nothing}
          onSplit={nothing}
          onFreeSpace={nothing}
          onReserve={nothing}
          onDelete={nothing}
          onAddRecord={nothing}
          onBack={nothing}
        />
      </MemoryRouter>,
    ),
  );
  const notes = [...host.querySelectorAll('[role="note"]')].map((note) => note.textContent);
  expect(notes).toHaveLength(2);
  expect(notes[0]).toContain('DHCP range not known');
  expect(notes[1]).toContain('One MAC answers for 20 addresses: 00:1b:21:00:0f:01 (Intel Corporate)');
});
