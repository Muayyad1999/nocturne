// @vitest-environment happy-dom
/**
 * The side panels where a real network and a lab have the same addresses: an
 * answer says which of them it is about, and offers the other.
 */

import { act } from 'react';
import { createRoot, type Root } from 'react-dom/client';
import { MemoryRouter } from 'react-router';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { RpcError } from '@/api/errors';
import type {
  Graph,
  InNetwork,
  LabNetwork,
  Located,
  Location,
  Node,
  Trace,
} from '@/api/types/topology';
import { HostPanel, type HostPanelProps } from './HostPanel';
import { Inspector } from './Inspector';
import { PathPanel, type PathPanelProps } from './PathPanel';
import { Warnings } from './Warnings';

// What a device is connected to; nothing here is a device.
vi.mock('@/api/hooks', () => ({
  useRpc: () => ({ data: undefined, isPending: false, isError: false, error: null }),
}));

// Which building that is, is said by Places, which has its own tests: here it
// counts which port it is asked about, and that it knows when that is of a lab.
vi.mock('@/pages/places/at/FoundPlace', () => ({
  FoundPlace: ({ query, port, isLab }: { query: string; port: { device: string }; isLab: boolean }) => (
    <i>{`[place of ${query} at ${port.device}, ${isLab ? 'a lab' : 'real'}]`}</i>
  ),
}));

const campus: LabNetwork = { lab_id: 'l1', name: 'Campus' };

let root: Root | null = null;
let host: HTMLElement | null = null;

function render(element: React.ReactElement): void {
  if (!host) {
    host = document.createElement('div');
    document.body.append(host);
    root = createRoot(host);
  }
  act(() => root?.render(element));
}

/** The words on the screen, one space between any two. */
function words(): string {
  return (host?.textContent ?? '').replace(/\s+/g, ' ');
}

/** Press a button the way the keyboard does: it has the focus while it is pressed. */
function press(name: string): void {
  const found = [...document.querySelectorAll('button')].find(
    (candidate) => (candidate.getAttribute('aria-label') ?? candidate.textContent) === name,
  );
  if (!found) throw new Error(`no button called “${name}”`);
  act(() => {
    found.focus();
    found.click();
  });
}

/** The words of what has the focus; the whole page when nothing has. */
function focused(): string {
  return document.activeElement?.textContent ?? '';
}

beforeEach(() => {
  (globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;
});

afterEach(() => {
  act(() => root?.unmount());
  host?.remove();
  root = null;
  host = null;
});

function node(id: string, extra: Partial<Node> = {}): Node {
  return {
    id,
    kind: 'switch',
    name: id,
    device_id: id,
    lab: false,
    status: 'up',
    unmanaged: false,
    x: 0,
    y: 0,
    pinned: false,
    ...extra,
  };
}

function graph(nodes: Node[], extra: Partial<Graph> = {}): Graph {
  return {
    nodes,
    links: [],
    groups: [],
    warnings: [],
    stats: { devices: nodes.length, links: 0, unmanaged: 0, stale_devices: 0, endpoints: 0 },
    generated_at: 0,
    data_age: {},
    layer: 'physical',
    view: 'default',
    ...extra,
  };
}

const simulated = (id: string, extra: Partial<Node> = {}) =>
  node(id, { lab: true, network: campus, ...extra });

function location(device: string): Location {
  return {
    device_id: device,
    device,
    interface: 'GigabitEthernet1/0/5',
    vlan: 10,
    kind: 'access',
    seen_at: 0,
    macs_on_port: 1,
    entry_kind: 'dynamic',
    why: 'the port is configured as an access port',
  };
}

function located(network: InNetwork, also_in: InNetwork[], device: string): Located {
  return {
    network,
    also_in,
    ip: '10.1.10.55',
    locations: [location(device)],
    best: 0,
    how: [],
  };
}

describe('find a host', () => {
  const asked: InNetwork[] = [];
  const panel = (props: Partial<HostPanelProps>) => (
    <HostPanel
      query="10.1.10.55"
      located={undefined}
      pending={false}
      error={null}
      nodes={[node('SW1'), simulated('Campus/SW1')]}
      onSelectDevice={() => undefined}
      onLook={(network) => asked.push(network)}
      {...props}
    />
  );

  beforeEach(() => {
    asked.length = 0;
  });

  it('says whose port it is, and offers the lab that has the address too', () => {
    render(panel({ located: located(null, [campus], 'SW1') }));
    expect(words()).toContain('This is about the real network.');
    expect(words()).toContain('The lab Campus has this address too.');
    expect(words()).toContain('[place of 10.1.10.55 at SW1, real]');
    press('Look there, in the lab Campus');
    expect(asked).toEqual([campus]);
  });

  it('marks the answer of a lab as one, and leads back to the real network', () => {
    render(panel({ located: located(campus, [null], 'Campus/SW1') }));
    expect(words()).toContain('LAB');
    expect(words()).toContain('This is about the lab Campus.');
    expect(words()).toContain('The real network has this address too.');
    expect(words()).toContain('[place of 10.1.10.55 at Campus/SW1, a lab]');
    press('Look there, in the real network');
    expect(asked).toEqual([null]);
  });

  it('offers the lab when the real network has never seen the address', () => {
    const error = new RpcError('not_found', 'no collected ARP table of this network has it', {
      query: '10.1.10.55',
      step: 'arp',
      network: null,
      also_in: [campus],
    });
    render(panel({ error }));
    expect(words()).toContain('Nothing found for “10.1.10.55”');
    expect(words()).toContain('no collected ARP table of this network has it');
    // Not "too": the real network is the one that does not have it.
    expect(words()).toContain('The lab Campus has this address.');
    press('Look there, in the lab Campus');
    expect(asked).toEqual([campus]);
  });

  it('does not say that a lab has a MAC address too that the real network has never seen', () => {
    // Anything that is written like a MAC address is one, so this is no error:
    // it is an answer with no address and no port in it.
    const unseen: Located = {
      network: null,
      also_in: [campus],
      mac: '00:1b:21:aa:00:55',
      locations: [],
      how: [],
    };
    render(panel({ query: '001b.21aa.0055', located: unseen }));
    expect(words()).toContain('The lab Campus has this address.');
    // An ARP table that names it is enough, and so is a port.
    render(panel({ query: '001b.21aa.0055', located: { ...unseen, ip: '10.1.10.55' } }));
    expect(words()).toContain('The lab Campus has this address too.');
    const learnt = { ...unseen, locations: [location('SW1')] };
    render(panel({ query: '001b.21aa.0055', located: learnt }));
    expect(words()).toContain('The lab Campus has this address too.');
    // A device is there by its name, whether any port has seen it or not.
    render(panel({ query: 'SW1', located: unseen }));
    expect(words()).toContain('The lab Campus has a device of this name too.');
  });

  it('does not say whose the last answer was while the next one is on its way', () => {
    render(panel({ located: located(null, [campus], 'SW1'), pending: true }));
    expect(words()).not.toContain('This is about');
    expect(words()).not.toContain('Look there');
    // Nor that nothing was found: that was said of the question before.
    render(panel({ error: new RpcError('not_found', 'nobody has it'), pending: true }));
    expect(words()).not.toContain('Nothing found');
    expect(words()).not.toContain('nobody has it');
  });

  it('says nothing about networks where there is only a lab', () => {
    render(
      panel({ located: located(campus, [], 'Campus/SW1'), nodes: [simulated('Campus/SW1')] }),
    );
    expect(words()).toContain('The port it decided on');
    expect(words()).not.toContain('This is about');
    expect(document.querySelector('[aria-label="Which network this is about"]')).toBeNull();
  });

  it('says that an answer is a lab’s although no other network could have given it', () => {
    render(panel({ located: located(campus, [], 'Campus/SW1') }));
    expect(words()).toContain('This is about the lab Campus.');
    expect(words()).not.toContain('Look there');
  });

  it('says that a port is real where the drawing is of nothing but a lab', () => {
    render(panel({ located: located(null, [], 'SW1'), nodes: [simulated('Campus/SW1')] }));
    expect(words()).toContain('This is about the real network.');
    // Beside real devices that goes without saying.
    render(panel({ located: located(null, [], 'SW1') }));
    expect(words()).not.toContain('This is about');
  });

  it('goes on from the new answer, because the button that was pressed went with the old one', () => {
    render(panel({ located: located(null, [campus], 'SW1') }));
    press('Look there, in the lab Campus');
    render(panel({ pending: true }));
    render(panel({ located: located(campus, [null], 'Campus/SW1') }));
    expect(focused()).toBe('LABThis is about the lab Campus.');
    // The other one is still in the cache, and there without a wait.
    press('Look there, in the real network');
    render(panel({ located: located(null, [campus], 'SW1') }));
    expect(focused()).toBe('This is about the real network.');
  });

  it('takes the focus from nobody who has gone on to something else', () => {
    const field = document.createElement('input');
    document.body.append(field);
    render(panel({ located: located(null, [campus], 'SW1') }));
    press('Look there, in the lab Campus');
    render(panel({ pending: true }));
    field.focus();
    render(panel({ located: located(campus, [null], 'Campus/SW1') }));
    expect(document.activeElement).toBe(field);
    field.remove();
    // Nor does an answer to a question that was asked in the search box.
    render(panel({ pending: true }));
    render(panel({ located: located(campus, [null], 'Campus/SW1') }));
    expect(document.activeElement).toBe(document.body);
  });

  it('shows a plain failure as it is, with nothing to look for elsewhere', () => {
    render(panel({ error: new RpcError('unavailable', 'Nocturne is not reachable.') }));
    expect(words()).toContain('Nocturne is not reachable.');
    expect(words()).not.toContain('This is about');
  });
});

describe('trace a path', () => {
  const trace = (network: InNetwork, also_in: InNetwork[]): Trace => ({
    network,
    also_in,
    from: 'SW1',
    to: 'SW2',
    hops: [],
    complete: true,
    notes: [],
  });
  const panel = (props: Partial<PathPanelProps>) => (
    <PathPanel
      graph={graph([node('SW1'), simulated('Campus/SW1')])}
      from="SW1"
      to="SW2"
      onFrom={() => undefined}
      onTo={() => undefined}
      asked
      trace={undefined}
      pending={false}
      error={null}
      onTrace={() => undefined}
      onClear={() => undefined}
      onLook={() => undefined}
      {...props}
    />
  );

  it('offers to follow it in the lab that has both ends too', () => {
    const asked: InNetwork[] = [];
    render(panel({ trace: trace(null, [campus]), onLook: (network) => asked.push(network) }));
    expect(words()).toContain('This is about the real network.');
    expect(words()).toContain('The lab Campus has both ends too.');
    press('Look there, in the lab Campus');
    expect(asked).toEqual([campus]);
  });

  it('goes on from the path that was followed there', () => {
    render(panel({ trace: trace(null, [campus]) }));
    press('Look there, in the lab Campus');
    render(panel({ pending: true }));
    render(panel({ trace: trace(campus, [null]) }));
    expect(focused()).toBe('LABThis is about the lab Campus.');
  });

  it('does not say that a lab has both ends too when the path did not arrive', () => {
    const stopped = { ...trace(null, [campus]), complete: false, stopped_because: 'no route' };
    render(panel({ trace: stopped }));
    expect(words()).toContain('The lab Campus has both ends.');
  });

  it('says that a path is in a lab, and says nothing where there is only the lab', () => {
    render(panel({ trace: trace(campus, []) }));
    expect(words()).toContain('This is about the lab Campus.');
    render(panel({ trace: trace(campus, []), graph: graph([simulated('Campus/SW1')]) }));
    expect(words()).not.toContain('This is about');
  });
});

describe('something that is not in the inventory', () => {
  const added: string[] = [];
  const nothing = () => undefined;
  const inspector = (seen: Node) => (
    <MemoryRouter>
      <Inspector
        graph={graph([seen])}
        node={seen}
        link={null}
        onClose={nothing}
        onTraceFrom={nothing}
        onTraceBetween={nothing}
        onPin={nothing}
        onAddToInventory={(node) => added.push(node.name)}
        onDeleteManual={nothing}
        onSelectNode={nothing}
      />
    </MemoryRouter>
  );
  const seen = (id: string, extra: Partial<Node> = {}): Node => {
    const { device_id: _none, ...neighbour } = node(id, { name: 'ap-lobby', unmanaged: true });
    return { ...neighbour, ...extra };
  };

  it('can be added where a real switch reported it', () => {
    render(inspector(seen('u:ap-lobby')));
    expect(words()).toContain('A neighbour protocol reported this device');
    press('Add as a device…');
    expect(added).toEqual(['ap-lobby']);
  });

  it('is the lab’s where only a lab has seen it, and there is nothing to add', () => {
    render(inspector(seen('u:ap-lobby@l1', { lab: true, network: campus })));
    expect(words()).toContain('A device of the lab Campus reported this neighbour.');
    expect(words()).not.toContain('Add as a device…');
  });
});

describe('how old the data is', () => {
  const day = 86_400_000;
  const band = (nodes: Node[]) => (
    <Warnings
      graph={graph(nodes, {
        data_age: { oldest_at: 1 },
        stats: {
          devices: nodes.length,
          links: 0,
          unmanaged: 0,
          stale_devices: nodes.filter((entry) => entry.stale).length,
          endpoints: 0,
        },
      })}
      staleAfterHours={24}
      now={3 * day}
      onRefresh={() => undefined}
      refreshing={false}
    />
  );

  it('says that it is a lab whose data is old, and not the real network', () => {
    render(
      band([
        node('SW1'),
        simulated('Campus/SW1', { stale: true }),
        simulated('Campus/SW2', { stale: true }),
      ]),
    );
    expect(words()).toContain('2 devices past the 24-hour limit, all in the lab Campus.');
  });

  it('makes no such claim when a real device is among them, or there is only the lab', () => {
    render(band([node('SW1', { stale: true }), simulated('Campus/SW1', { stale: true })]));
    expect(words()).toContain('2 devices past the 24-hour limit.');
    render(band([simulated('Campus/SW1', { stale: true })]));
    expect(words()).toContain('1 device past the 24-hour limit.');
  });
});
