// @vitest-environment happy-dom
import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { MemoryRouter } from 'react-router';
import { afterEach, beforeEach, expect, it, vi } from 'vitest';
import type { Fill, PrefixFacts } from '@/api/types/ipam';
import { DhcpFill, DhcpNotes, DhcpWithin, FactList } from './BlockFacts';

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLElement;
let root: Root;

beforeEach(() => {
  host = document.createElement('div');
  root = createRoot(host);
});

afterEach(() => act(() => root.unmount()));

const from = { device_id: 'r1', device: 'HQ-EDGE', place: 'STAFF', read_at: 1 };

const facts: PrefixFacts = {
  range: {
    value: [{ start: '10.1.1.10', end: '10.1.1.11' }],
    from: 'configuration',
    read_from: [from],
    differs: [],
  },
  gateway: {
    value: ['10.1.1.254'],
    from: 'plan',
    read_from: [],
    differs: [{ value: ['10.1.1.1'], read_from: [from] }],
  },
  vlan: null,
  dns: null,
  served_by: null,
  servers: [],
  relays: [
    {
      device_id: 'd2',
      device: 'DS2',
      interface: 'Vlan10',
      to: '10.255.0.2',
      to_device: 'DS1',
      read_at: 1,
    },
  ],
  fill: null,
  within: [],
};

const fill: Fill = {
  size: 2,
  seen: 2,
  kept: 0,
  pct: 100,
  basis: 'arp',
  window_s: 28_800,
  lease: 'stated',
  as_of: 1,
  tables_of: ['HQ-EDGE'],
  unknown: null,
  says: '2 of 2 seen in use: nobody new will get an address',
  estimate: 'An estimate from the ARP table of HQ-EDGE.',
  limit_pct: 90,
};

const show = (node: React.ReactNode) =>
  act(() => root.render(<MemoryRouter>{node}</MemoryRouter>));

it('a fact says whose word it is, and one nobody knows can be typed in', () => {
  const type = vi.fn();
  show(<FactList before={[]} facts={facts} after={[]} holdsBlocks={false} onType={type} />);
  const values = [...host.querySelectorAll('dd')].map((value) => value.textContent ?? '');
  expect(values[0]).toContain('not known');
  expect(values[1]).toContain('10.1.1.254written down');
  expect(values[1]).toMatch(/differs10\.1\.1\.1in HQ-EDGE’s configuration of .* \(STAFF\)$/);
  expect(values[2]).toMatch(/^10\.1\.1\.10 – 10\.1\.1\.11read from HQ-EDGE’s configuration of /);
  expect(host.querySelector('a')?.getAttribute('href')).toBe('/devices/r1');
  act(() => host.querySelector<HTMLElement>('[aria-label="Type in: VLAN"]')?.click());
  expect(type).toHaveBeenCalledWith('vlan_id');
});

it('a full range says what that means, and that it is an estimate', () => {
  show(<DhcpFill fill={fill} onLimit={() => undefined} />);
  expect(host.textContent).toContain('2 of 2 seen in use: nobody new will get an address');
  expect(host.textContent).toContain('An estimate from the ARP table of HQ-EDGE.');
  expect(host.textContent).toContain('An alert is raised at 90%');
  expect(host.querySelector('[role="meter"]')?.getAttribute('aria-valuenow')).toBe('100');
});

it('a range nobody has looked at has no bar, which would read as an empty one', () => {
  const says = 'How full it is is not known: the ARP table of HQ-EDGE was never read';
  show(
    <DhcpFill
      fill={{ ...fill, seen: null, pct: null, as_of: null, unknown: 'the ARP table', says }}
      onLimit={() => undefined}
    />,
  );
  expect(host.textContent).toContain(says);
  expect(host.querySelector('[role="meter"]')).toBeNull();
  expect(host.textContent).not.toContain('An estimate');
});

it('a relay names whom it asks', () => {
  show(<DhcpNotes facts={facts} />);
  expect(host.textContent).toBe(
    'DS2 (Vlan10) sends DHCP questions on to 10.255.0.2, which is DS1',
  );
});

it('a full network in a wider block is told, and a block can be made of it', () => {
  const make = vi.fn();
  const server = {
    device_id: 'r1',
    device: 'HQ-EDGE',
    pool: 'MEETING',
    cidr: '10.1.1.0/24',
    ranges: null,
    gateways: [],
    dns: [],
    lease: { seconds: null, from: 'not_read' as const },
    interface: null,
    vrf: null,
    not_understood: ['class'],
    read_at: 1,
  };
  const networks = [
    { cidr: '10.1.1.0/24', range: facts.range?.value ?? [], servers: [server], fill },
    { cidr: '10.1.2.0/24', range: null, servers: [server], fill: null },
  ];
  show(
    <>
      <DhcpWithin networks={networks} onMake={make} />
      <DhcpNotes facts={{ ...facts, relays: [], within: [networks[1]!] }} />
    </>,
  );
  const rows = [...host.querySelectorAll('[aria-label="Networks with DHCP in this block"] li')];
  expect(rows[0]?.textContent).toContain('100%2 of 2 seen in use: nobody new will get an address');
  expect(rows[0]?.textContent).toContain('handed out by HQ-EDGE (MEETING)');
  expect(rows[1]?.textContent).toContain('range not known');
  expect(host.textContent).toContain('Not understood in MEETING on HQ-EDGE: class');
  act(() => host.querySelector<HTMLElement>('[aria-label="Make a block of 10.1.2.0/24"]')?.click());
  expect(make).toHaveBeenCalledWith('10.1.2.0/24');
});
