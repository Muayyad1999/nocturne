import { describe, expect, it } from 'vitest';
import type { CliKind, NodePorts, NodeView } from '@/api/types/lab';
import {
  CABLE_OFF,
  cableHint,
  cancelEnd,
  clickNode,
  consoleRefusal,
  defaultInterface,
  portChoices,
} from './cabling';

function node(name: string, cli: CliKind = 'ios'): NodeView {
  return {
    id: 1,
    name,
    hostname: name,
    model: 'router',
    kind: 'router',
    x: 0,
    y: 0,
    powered: true,
    cli,
    interfaces: [],
    mgmt_ip: null,
  };
}

function ports(free: string[], total = free.length, console: string | null = 'Console'): NodePorts {
  return { free, total, console };
}

const R1 = node('R1');
const R2 = node('R2');
const ROOM = ports(['GigabitEthernet0/0', 'GigabitEthernet0/1']);

describe('the cable tool', () => {
  it('does nothing while it is off', () => {
    expect(clickNode(CABLE_OFF, R1, ROOM)).toEqual({ tool: CABLE_OFF });
  });

  it('takes the first end, then asks for the cable on the second', () => {
    const first = clickNode({ mode: 'armed' }, R1, ROOM);
    expect(first.tool).toEqual({ mode: 'from', node: 'R1' });
    expect(first.connect).toBeUndefined();

    const second = clickNode(first.tool, R2, ROOM);
    expect(second.connect).toEqual({ a: 'R1', b: 'R2' });
    // The tool stays on, so a second cable is two more clicks.
    expect(second.tool).toEqual({ mode: 'armed' });
  });

  it('refuses a node whose every port is cabled, and says how many that are', () => {
    const one = clickNode({ mode: 'armed' }, node('PC1', 'host'), ports([], 1, null));
    expect(one.connect).toBeUndefined();
    expect(one.refused).toContain('PC1 has no free port: its one port is cabled');
    // The first end is not lost because of a click on a full node.
    expect(one.tool).toEqual({ mode: 'armed' });
    expect(clickNode({ mode: 'armed' }, R1, ports([], 4)).refused).toContain('all 4 of its ports');
  });

  it('does not take an interface for a port: a node with VLAN interfaces only has none', () => {
    const subject = node('RADIO');
    subject.interfaces = [
      {
        name: 'Vlan10',
        short: 'Vl10',
        link: null,
        admin_up: true,
        oper_up: true,
        light: 'off',
        ip: '10.0.10.1/24',
        mode: 'routed',
        description: '',
      },
    ];
    expect(clickNode({ mode: 'armed' }, subject, ports([], 0)).refused).toBe(
      'RADIO has no port a cable can be put into.',
    );
  });

  it('refuses a cable from a node to itself', () => {
    const step = clickNode({ mode: 'from', node: 'R1' }, R1, ROOM);
    expect(step.refused).toBe('A cable needs two different nodes.');
    expect(step.connect).toBeUndefined();
    expect(step.tool).toEqual({ mode: 'from', node: 'R1' });
  });

  it('forgets the first end on a click in open space, but keeps cabling', () => {
    expect(cancelEnd({ mode: 'from', node: 'R1' })).toEqual({ mode: 'armed' });
    expect(cancelEnd({ mode: 'armed' })).toEqual({ mode: 'armed' });
    expect(cancelEnd(CABLE_OFF)).toEqual(CABLE_OFF);
  });

  it('says what it is waiting for', () => {
    expect(cableHint(CABLE_OFF)).toBeNull();
    expect(cableHint({ mode: 'armed' })).toContain('Click the first device');
    expect(cableHint({ mode: 'from', node: 'SW1' })).toContain('Cabling from SW1');
  });
});

describe('the port a cable would take', () => {
  it('is the first free one', () => {
    expect(defaultInterface(ROOM, 'auto')).toBe('GigabitEthernet0/0');
  });

  it('prefers a Gigabit port for fibre, as the backend does', () => {
    const subject = ports(['FastEthernet0/1', 'GigabitEthernet0/1']);
    expect(defaultInterface(subject, 'fiber')).toBe('GigabitEthernet0/1');
    expect(defaultInterface(subject, 'copper')).toBe('FastEthernet0/1');
  });

  it('is the console port for a console cable, and only while nothing is in it', () => {
    expect(defaultInterface(ports([], 1, 'RS232'), 'console')).toBe('RS232');
    expect(defaultInterface(ports(['GigabitEthernet0'], 1, null), 'console')).toBeNull();
    expect(portChoices(ROOM, 'console')).toEqual(['Console']);
  });

  it('is nothing when every port is taken', () => {
    expect(defaultInterface(ports([], 1), 'auto')).toBeNull();
  });
});

describe('consoleRefusal', () => {
  it('explains that a node without a command line has no console port', () => {
    expect(consoleRefusal(node('AP1', 'none'), ports([], 1, null))).toContain('no console port');
  });

  it('says when the console port has a cable in it', () => {
    expect(consoleRefusal(R1, ports([], 1, null))).toBe('The console port of R1 has a cable in it.');
  });

  it('has nothing to say about a node that has a free one', () => {
    expect(consoleRefusal(R1, ROOM)).toBeNull();
  });
});
