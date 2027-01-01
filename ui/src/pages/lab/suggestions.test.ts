import { describe, expect, it } from 'vitest';
import type { IfView, LabSnapshot, LinkView, NodeKind, NodeView } from '@/api/types/lab';
import { RpcError } from '@/api/errors';
import type { Job } from '@/api/types/core';
import type { Located } from '@/api/types/topology';
import { cableLink, consoleLink, firstSeen, hostLink, readingOf, whatToTry } from './suggestions';

function node(id: number, name: string, kind: NodeKind, ip: string | null = null): NodeView {
  const port: IfView = {
    name: 'Ethernet0',
    short: 'Et0',
    link: null,
    admin_up: true,
    oper_up: true,
    light: 'green',
    ip,
    mode: 'host',
    description: '',
  };
  return {
    id,
    name,
    hostname: name,
    model: kind,
    kind,
    x: 0,
    y: 0,
    powered: true,
    cli: 'ios',
    interfaces: [port],
    mgmt_ip: null,
  };
}

function link(id: number, a: number, b: number, up = true): LinkView {
  const light = up ? 'green' : 'red';
  return { id, a, a_if: 'x', b, b_if: 'y', cable: 'auto', up, a_light: light, b_light: light, bps_ab: 0, bps_ba: 0 };
}

function lab(nodes: NodeView[], links: LinkView[]) {
  const snapshot: LabSnapshot = { name: 'Campus', description: '', now: 0, nodes, links, notes: [] };
  return { snapshot, devices: Object.fromEntries(nodes.map((item) => [item.name, `d${item.id}`])) };
}

const DS1 = node(1, 'DS1', 'l3_switch');
const DS2 = node(2, 'DS2', 'l3_switch');
const AS1 = node(3, 'AS1', 'switch');
const PC1 = node(4, 'PC1', 'pc', '10.10.10.101/24');

describe('what to try in a running lab', () => {
  it('is a switch, a cable it can do without, and the PCs with an address', () => {
    const found = whatToTry(lab([DS1, DS2, AS1, PC1, node(5, 'PC2', 'pc')], [link(7, 3, 1), link(8, 2, 3)]));
    expect(found).toEqual({
      login: 'AS1',
      cable: { id: 7, from: 'AS1', to: 'DS1', other: 'DS2' },
      hosts: [{ name: 'PC1', address: '10.10.10.101' }],
    });
  });

  it('offers no cable whose loss would cut the switch off', () => {
    const both = [link(7, 3, 1), link(9, 1, 3)];
    expect(whatToTry(lab([DS1, AS1], both)).cable).toBeNull();
    const down = [link(7, 3, 1), link(8, 3, 2, false)];
    expect(whatToTry(lab([DS1, DS2, AS1], down)).cable).toBeNull();
  });

  it('offers no switch that is powered off', () => {
    expect(whatToTry(lab([{ ...AS1, powered: false }], [])).login).toBeNull();
  });

  it('waits for the reading of this lab and not for that of another', () => {
    const job = (id: string, device_ids: string[]) => ({ id, device_ids }) as Job;
    const jobs = [job('other', ['x1']), job('mine', ['d3', 'd1']), job('older', ['d3'])];
    expect(readingOf(jobs, { AS1: 'd3' })?.id).toBe('mine');
    expect(readingOf(jobs, { AS1: 'd9' })).toBeUndefined();
  });

  it('asks for the first PC that was seen, and takes no failure for "nobody saw one"', async () => {
    const hosts = [
      { name: 'PC1', address: '10.0.0.1' },
      { name: 'PC2', address: '10.0.0.2' },
    ];
    const located = (best: number | null, kind = 'access') =>
      ({ best, locations: [{ kind }] }) as Located;
    const unknown = () => Promise.reject(new RpcError('not_found', 'no ARP table has it'));
    expect(
      await firstSeen(hosts, (address) =>
        address === '10.0.0.2' ? Promise.resolve(located(0)) : unknown(),
      ),
    ).toBe(hosts[1]);
    expect(await firstSeen(hosts, unknown)).toBeNull();
    expect(await firstSeen(hosts, () => Promise.resolve(located(null)))).toBeNull();
    // A guess at a port on the way is no place it is plugged in.
    expect(await firstSeen(hosts, () => Promise.resolve(located(0, 'trunk')))).toBeNull();
    expect(
      await firstSeen(hosts, (address) =>
        Promise.resolve(located(0, address === '10.0.0.1' ? 'uplink' : 'access')),
      ),
    ).toBe(hosts[1]);
    await expect(
      firstSeen(hosts, () => Promise.reject(new RpcError('unavailable', 'the store is busy'))),
    ).rejects.toThrow('the store is busy');
  });

  it('leads to the place itself', () => {
    expect(consoleLink('l1', 'AS 1')).toBe('/lab/l1?console=AS%201');
    expect(cableLink('l1', 7)).toBe('/lab/l1?cable=7');
    // In the lab: the real network can have the same address.
    expect(hostLink('l1', '10.0.0.1')).toBe('/topology?find=10.0.0.1&lab=l1');
  });
});
