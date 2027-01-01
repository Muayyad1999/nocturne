import { describe, expect, it } from 'vitest';
import type { Interface } from '@/api/types/core';
import { countPorts, type Holder, holderIn, holdersOf, suggestHolders, suggestPorts } from './hangsOn';

const holders: Holder[] = [
  { name: 'SW-CORE', hint: 'C9300', deviceId: '1' },
  { name: 'SW-CORE 2', hint: 'C9300', deviceId: '2' },
  { name: 'ATTIC-B', hint: 'unmanaged switch', ports: '8p+2c' },
];
const port = (name: string, description = '', oper_up = false) => ({ name, description, oper_up }) as Interface;

describe('Hangs on', () => {
  it('knows which switch is meant however its name is typed, the longest first', () => {
    expect(holderIn('sw core gi1/0/5', holders)).toMatchObject({ holder: { deviceId: '1' }, rest: 'gi1/0/5' });
    expect(holderIn('SW-CORE 2 7', holders)).toMatchObject({ holder: { deviceId: '2' }, rest: '7' });
    expect(holderIn('attic-b:3', holders)).toMatchObject({ holder: { name: 'ATTIC-B' }, rest: '3' });
    expect(holderIn('SW-COR', holders)).toBeNull();
  });

  it('suggests switches by any word of their name', () => {
    expect(suggestHolders('core', holders).map((one) => one.text)).toEqual(['SW-CORE ', 'SW-CORE 2 ']);
    expect(suggestHolders('b', holders).map((one) => one.text)).toEqual(['ATTIC-B ']);
  });

  it('means port 5 by a 5, and leaves out what no cord goes into', () => {
    const core = holders[0] as Holder;
    const ports = ['Gi1/0/1', 'Gi1/0/5', 'Gi1/0/15', 'Vlan5', 'Po5'].map((name) => port(name));
    expect(suggestPorts('5', core, ports).map((one) => one.text)).toEqual(['SW-CORE Gi1/0/5', 'SW-CORE Gi1/0/15']);
    expect(suggestPorts('', core, ports)).toHaveLength(3);
  });

  it('finds a port by what stands on it, and says whether it is up', () => {
    const ports = [port('Gi1/0/1', 'uplink'), port('Gi1/0/2', 'to attic', true)];
    expect(suggestPorts('attic', holders[0] as Holder, ports)).toEqual([
      { text: 'SW-CORE Gi1/0/2', hint: 'to attic · up' },
    ]);
  });

  it('knows the ports of a box that is written down, also of one that is not saved yet', () => {
    const attic = { ref: 'gear:1', name: 'ATTIC-A', kind: 'unmanaged_switch' as const, hint: '', site: '', was: null, ports: '4p+1' };
    const camera = { ...attic, name: 'CAM-1', kind: 'camera' as const };
    const all = holdersOf([attic, camera], [{ key: 'box:1', name: 'ATTIC-B', ports: '3 ports', on: '' }]);
    const last = (typed: string) => {
      const named = holderIn(typed, all);
      return named && suggestPorts(named.rest, named.holder, undefined).at(-1)?.text;
    };
    expect(last('attic-a ')).toBe('ATTIC-A 5');
    expect(last('attic-b ')).toBe('ATTIC-B 3');
    expect(holderIn('CAM-1 ', all)).toBeNull();
  });

  it('counts the ports of a box, and suggests nothing where nobody counted them', () => {
    expect([countPorts('8p+2c'), countPorts('16'), countPorts('many'), countPorts(undefined)]).toEqual([10, 16, 0, 0]);
    expect(suggestPorts('1', holders[2] as Holder, undefined).map((one) => one.text)).toEqual(['ATTIC-B 1', 'ATTIC-B 10']);
    expect(suggestPorts('', { name: 'X', hint: '' }, undefined)).toEqual([]);
  });
});
