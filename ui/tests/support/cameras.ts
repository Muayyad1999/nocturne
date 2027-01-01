/**
 * A network with cameras, for the browser tests of cameras.
 *
 * Nothing here is invented for a screen: the lab simulates two switches that
 * can be asked and two small ones that cannot, forty hosts hang on them and
 * talk, and the switches learn their addresses as switches do. The two small
 * ones are then taken out of the inventory, because that is what they are on
 * the owner's network: boxes nobody can ask and nobody has written down.
 */

import type { Page } from '@playwright/test';
import { startBackend, type Backend, type BackendOptions } from './backend';

export type Rpc = <T = unknown>(method: string, params?: unknown) => Promise<T>;

export function rpcOf(backend: Backend): Rpc {
  return async <T>(method: string, params?: unknown) => {
    const response = await fetch(`${backend.url}/api/rpc`, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json', Authorization: `Bearer ${backend.token}` },
      body: JSON.stringify({ method, params: params ?? null }),
    });
    const envelope = (await response.json()) as
      | { ok: true; result: T }
      | { ok: false; error: { code: string; message: string } };
    if (!envelope.ok) throw new Error(`${method}: ${envelope.error.code}: ${envelope.error.message}`);
    return envelope.result;
  };
}

export async function jobDone<T = unknown>(rpc: Rpc, started: { job_id: string }): Promise<T> {
  for (let attempt = 0; attempt < 600; attempt += 1) {
    const job = await rpc<{ state: string; error?: string; result?: T }>('jobs.get', { id: started.job_id });
    if (job.state === 'succeeded') return job.result as T;
    if (job.state !== 'running') throw new Error(`job ${started.job_id}: ${job.state} ${job.error ?? ''}`);
    await new Promise((done) => setTimeout(done, 200));
  }
  throw new Error(`job ${started.job_id} did not end`);
}

/** A password and a user that stand in the pasted list, and may stand nowhere else. */
export const MARKED = { user: 'marked-user-kq7', password: 'marked-pass-Zq9x' };

const NET = '192.0.2';
export const ATTIC = 'ATTIC-B';

/** Names as people write them. */
const PLACES = [
  'Gate', 'Gate north', 'Barrier', 'Yard', 'Stairs', 'Workshop', 'Ramp', 'Till',
  'Corridor', 'Store', 'Server room', 'Lift',
];

interface Planned {
  name: string;
  /** The last figure of its address; none for one that is not connected yet. */
  host?: number;
  /** What the list says it hangs on, where it says something. */
  on?: string;
  port?: number;
  looks_at?: string;
}

/** The forty of the list: what each row says and where it really hangs. */
export const FORTY: readonly Planned[] = [
  // On ports of their own, of a switch that can be asked. The list is silent.
  ...PLACES.map((name, index) => ({ name: `${name} B`, host: 101 + index, looks_at: name })),
  // Behind the small switch in the attic, which the list knows by name.
  ...Array.from({ length: 14 }, (_, index) => ({
    name: `Attic ${index + 1}`,
    host: 121 + index,
    on: ATTIC,
    port: index + 1,
  })),
  // Behind a small switch nobody ever wrote down.
  ...Array.from({ length: 9 }, (_, index) => ({ name: `Hall ${index + 1}`, host: 141 + index })),
  // Written down, and on no switch of this network.
  ...Array.from({ length: 3 }, (_, index) => ({ name: `Away ${index + 1}`, host: 201 + index })),
  // Still in their boxes.
  { name: 'Spare 1' },
  { name: 'Spare 2' },
];

/** The list as somebody copies it out of a spreadsheet, passwords and all. */
export const SHEET = [
  ['No.', 'Camera Name', 'IP Address', 'Switch', 'Port', 'Looks at', 'User Name', 'Password'],
  ...FORTY.map((row, index) => [
    `${index + 1}`,
    row.name,
    row.host ? `${NET}.${row.host}` : '',
    row.on ?? '',
    row.port ? `${row.port}` : '',
    row.looks_at ?? '',
    MARKED.user,
    MARKED.password,
  ]),
]
  .map((cells) => cells.join('\t'))
  .join('\n');

/** Small switches say nothing of themselves to their neighbours. */
const SILENT = 'no cdp run\nno lldp run\nno spanning-tree vlan 1-4094\n';

const MANAGED = `ip domain-name cameras.lab
username admin privilege 15 secret nocturne
snmp-server community public RO
line vty 0 4
 login local
 transport input ssh telnet
`;

function lab() {
  const device = (name: string, model: string, config: string, x: number, y: number) => ({
    name,
    model,
    x,
    y,
    startup_config: `hostname ${name}\n${config}`,
    ...(model === 'switch-l3' || config.includes('vty') ? { rsa_key_bits: 2048 } : {}),
  });
  const hosts = FORTY.flatMap((row, index) =>
    row.host && row.host < 200
      ? [
          {
            name: `cam-${row.host}`,
            model: 'pc',
            x: 40 * index,
            y: 600,
            host: { ip: `${NET}.${row.host}`, mask: '255.255.255.0', gateway: `${NET}.1` },
          },
        ]
      : [],
  );
  const link = (a: string, aPort: string, b: string, bPort: string) => ({
    a: { node: a, interface: aPort },
    b: { node: b, interface: bPort },
    cable: 'auto',
  });
  const portOf = (host: number): [string, string] => {
    if (host < 120) return ['SW-B2', `FastEthernet0/${host - 100}`];
    if (host < 140) return [ATTIC, `FastEthernet0/${host - 120}`];
    return ['SMALL', `FastEthernet0/${host - 140}`];
  };
  return {
    name: 'Cameras',
    description: 'Cameras behind switches that can be asked and small ones that cannot',
    seed: 14,
    nodes: [
      device(
        'SW-CORE',
        'switch-l3',
        `interface Vlan1\n ip address ${NET}.1 255.255.255.0\n no shutdown\nip routing\n${MANAGED}`,
        400,
        100,
      ),
      device(
        'SW-B2',
        'switch',
        `interface Vlan1\n ip address ${NET}.2 255.255.255.0\n no shutdown\nip default-gateway ${NET}.1\n${MANAGED}`,
        200,
        300,
      ),
      device(ATTIC, 'switch', SILENT, 200, 450),
      device('SMALL', 'switch', SILENT, 700, 300),
      ...hosts,
    ],
    links: [
      link('SW-CORE', 'GigabitEthernet1/0/24', 'SW-B2', 'GigabitEthernet0/1'),
      link('SW-B2', 'FastEthernet0/20', ATTIC, 'GigabitEthernet0/1'),
      link('SW-CORE', 'GigabitEthernet1/0/8', 'SMALL', 'GigabitEthernet0/1'),
      ...hosts.map((host) => {
        const [node, port] = portOf(Number(host.name.slice(4)));
        return link(host.name, 'Ethernet0', node, port);
      }),
    ],
    notes: [],
    // Cameras that send nothing are learnt by nobody.
    flows: hosts.map((host) => ({
      name: host.name,
      src: host.name,
      dst_ip: `${NET}.1`,
      bps: 2_000_000,
      enabled: true,
    })),
  };
}

export interface World {
  backend: Backend;
  rpc: Rpc;
  /** Ids of the switches that can be asked. */
  switches: Record<'SW-CORE' | 'SW-B2', string>;
}

/** The network runs, its two switches are in the inventory, and nothing was read. */
export async function startNetwork(options: BackendOptions = {}): Promise<World> {
  const backend = await startBackend(options);
  try {
    const rpc = rpcOf(backend);
    const { id } = await rpc<{ id: string }>('labs.import', { name: 'Cameras', spec: lab() });
    await rpc('labs.start', { id });
    const devices = await rpc<{ id: string; name: string }[]>('devices.list');
    const byName = (name: string) => {
      const found = devices.find((device) => device.name === name);
      if (!found) throw new Error(`no ${name} among ${devices.map((device) => device.name).join(', ')}`);
      return found.id;
    };
    for (const box of [ATTIC, 'SMALL']) await rpc('devices.delete', { id: byName(box) });
    return { backend, rpc, switches: { 'SW-CORE': byName('SW-CORE'), 'SW-B2': byName('SW-B2') } };
  } catch (error) {
    await backend.stop();
    throw error;
  }
}

/** Reads the tables until every camera that talks was learnt. */
export async function readSwitches({ rpc, switches }: World): Promise<void> {
  const talking = FORTY.filter((row) => row.host && row.host < 200).length;
  for (let attempt = 0; attempt < 30; attempt += 1) {
    await jobDone(
      rpc,
      await rpc('collect.run', {
        device_ids: Object.values(switches),
        kinds: ['mac_table', 'arp', 'neighbors', 'interfaces'],
      }),
    );
    const learnt = await rpc<{ rows: unknown[] } | null>('collect.get', {
      id: switches['SW-CORE'],
      kind: 'arp',
    });
    if ((learnt?.rows.length ?? 0) >= talking) return;
    await new Promise((done) => setTimeout(done, 1_000));
  }
  throw new Error('the switches did not learn every camera');
}

// ------------------------------------------------------------------ walking

/** A screen that names cameras. Each delivery lists its own in `tests/cameras/`. */
export interface Stop {
  name: string;
  /** Opens it, from wherever the page is. */
  open: (page: Page, world: World) => Promise<void>;
  /** What of it belongs to one camera: a row, a card, a tile. */
  each: string;
}

/** Counts what a person does: a key, a click, one thing typed. */
export interface Hands {
  click: (name: string | RegExp, role?: 'button' | 'link' | 'menuitem' | 'treeitem') => Promise<void>;
  key: (key: string) => Promise<void>;
  /** Types into what has the focus, or into the field of that label. */
  write: (text: string, field?: string) => Promise<void>;
}

/** One of the sixteen tasks, from the first page of the program. */
export interface Task {
  name: string;
  /** The most it may take. */
  presses: number;
  run: (hands: Hands, page: Page, world: World) => Promise<void>;
  /** What is so afterwards. */
  done: (page: Page, world: World) => Promise<void>;
}
