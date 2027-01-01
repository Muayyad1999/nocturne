import { describe, expect, it } from 'vitest';
import type { Filled, PrefixFacts, ReadFrom } from '@/api/types/ipam';
import {
  factRows,
  fillTone,
  inside,
  limitText,
  notUnderstood,
  rangesText,
  readAt,
  sourcesOf,
  vlanText,
} from './block-facts';

const NOTHING: PrefixFacts = {
  range: null,
  gateway: null,
  vlan: null,
  dns: null,
  served_by: null,
  servers: [],
  relays: [],
  fill: null,
  within: [],
};

function read(device: string, place: string, read_at = 1): ReadFrom {
  return { device_id: device.toLowerCase(), device, place, read_at };
}

function configured<T>(value: T, over: Partial<Filled<T>> = {}): Filled<T> {
  return {
    value,
    from: 'configuration',
    read_from: [read('HQ-EDGE', 'STAFF')],
    differs: [],
    ...over,
  };
}

describe('the facts of a block', () => {
  it('asks for what nobody knows, and never calls it none', () => {
    const rows = factRows(NOTHING, false);
    expect(rows.map((row) => row.field)).toEqual(['vlan_id', 'gateway', 'dhcp', 'served_by', 'dns']);
    expect(rows.every((row) => row.value === null)).toBe(true);
  });

  it('does not ask a block that only holds others for a gateway', () => {
    const rows = factRows({ ...NOTHING, gateway: configured(['10.1.1.1']) }, true);
    expect(rows.map((row) => row.field)).toEqual(['gateway']);
  });

  it('keeps what was typed apart from what was read, and shows who says otherwise', () => {
    const facts: PrefixFacts = {
      ...NOTHING,
      gateway: configured(['10.1.1.254'], {
        from: 'plan',
        read_from: [],
        differs: [{ value: ['10.1.1.1'], read_from: [read('HQ-EDGE', 'STAFF')] }],
      }),
      vlan: configured({ vid: 20, name: 'STAFF-PCS' }),
    };
    const [vlan, gateway] = factRows(facts, true);
    expect(vlan?.value).toMatchObject({ text: '20 (STAFF-PCS)', typed: false });
    expect(vlan?.value?.sources[0]?.device).toBe('HQ-EDGE');
    expect(gateway?.value).toMatchObject({ text: '10.1.1.254', typed: true, sources: [] });
    expect(gateway?.differs[0]?.text).toBe('10.1.1.1');
  });

  it('names a router once, whatever it says it in', () => {
    const sources = sourcesOf([read('DS1', 'STAFF', 5), read('DS2', 'STAFF'), read('DS1', 'Vlan10', 7)]);
    expect(sources).toEqual([
      { device_id: 'ds1', device: 'DS1', places: ['STAFF', 'Vlan10'], read_at: 7 },
      { device_id: 'ds2', device: 'DS2', places: ['STAFF'], read_at: 1 },
    ]);
  });
});

it('a server that only serves the clients it knows has a range, and it is an empty one', () => {
  expect(rangesText([])).toBe('only to clients the server knows');
  const run = (last: number) => ({ start: `10.0.0.${last}`, end: `10.0.0.${last + 1}` });
  expect(rangesText([run(1), run(5)])).toBe('10.0.0.1 – 10.0.0.2, 10.0.0.5 – 10.0.0.6');
  expect(rangesText([1, 5, 9, 13, 17].map(run))).toMatch(/10\.0\.0\.10 and 2 more$/);
});

it('a VLAN nobody named is its number', () => {
  expect(vlanText({ vid: 7, name: null })).toBe('7');
});

it('a configuration of this morning is told by its hour, one of yesterday by its day', () => {
  const now = new Date(2027, 0, 2, 9, 0).getTime();
  expect(readAt(new Date(2027, 0, 2, 4, 10, 9).getTime(), now)).toBe('04:10');
  expect(readAt(new Date(2027, 0, 1, 4, 10, 9).getTime(), now)).toBe('2027-01-01 04:10');
});

it('a range is the colour of what it costs: full is red, at its limit amber', () => {
  const tone = (pct: number | null, limit_pct: number | null) => fillTone({ pct, limit_pct });
  expect([tone(50, 90), tone(90, 90), tone(100, 90), tone(95, null), tone(100, null)]).toEqual([
    'ok',
    'warn',
    'crit',
    'ok',
    'crit',
  ]);
  expect(tone(null, 90)).toBe('idle');
  expect(limitText({ limit_pct: 90 })).toContain('90%');
  expect(limitText({ limit_pct: null })).toContain('No alert');
});

it('names the lines of a server nobody understood', () => {
  const server = {
    device_id: 'r1',
    device: 'CORE',
    cidr: '10.1.1.0/24',
    ranges: null,
    gateways: [],
    dns: [],
    lease: { seconds: null, from: 'not_read' } as const,
    read_at: 1,
  };
  const facts = {
    ...NOTHING,
    servers: [
      { ...server, pool: 'A', not_understood: [] },
      { ...server, pool: 'B', not_understood: ['class', 'address range'] },
    ],
  };
  expect(notUnderstood(facts)).toEqual([
    { device_id: 'r1', device: 'CORE', pool: 'B', words: ['class', 'address range'] },
  ]);
});

it('an address is compared as one, and not as text', () => {
  const ranges = [{ start: '10.0.0.9', end: '10.0.0.100' }];
  expect(inside(ranges, '10.0.0.20')).toBe(true);
  expect(inside(ranges, '10.0.0.101')).toBe(false);
  expect(inside(ranges, '10.0.')).toBe(false);
});
