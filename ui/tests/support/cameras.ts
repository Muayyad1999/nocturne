/**
 * A network with cameras, for the browser tests of cameras.
 *
 * The engine is the real one, and it reads two switches as it reads any: it
 * connects, signs in, sends the commands of their device type and takes the
 * answer apart. The switches are small consoles served from the test itself
 * that print their tables the way the recordings under
 * `crates/nocturne-drivers/tests/profiles/cisco_ios/captures` look. Behind
 * them are two boxes nobody can ask, and forty cameras nobody signs in to.
 *
 * Not a lab: a lab's switches say nothing about cameras outside of it, which
 * is right, and a list out of a spreadsheet is about the real ones.
 */

import { createServer, type Server, type Socket } from 'node:net';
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
const ATTIC = 'ATTIC-B';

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

const LOGIN = { username: 'netops', password: 'nocturne' };
const DOTTED = (host: number) => `3cef.8c00.01${host.toString(16).padStart(2, '0')}`;

/** Where each address is learnt, by the switch nearest to it. */
const nearest = (host: number): ['SW-B2' | 'SW-CORE', string] =>
  host < 120
    ? ['SW-B2', `Gi1/0/${host - 100}`]
    : host < 140
      ? ['SW-B2', 'Gi1/0/20']
      : ['SW-CORE', 'Gi1/0/8'];

/** The port between the two switches, on either side. */
const UPLINK = 24;
const TALKING = FORTY.flatMap((row) => (row.host && row.host < 200 ? [row.host] : []));

function tables(name: 'SW-B2' | 'SW-CORE'): Record<string, string[]> {
  const other = name === 'SW-B2' ? 'SW-CORE' : 'SW-B2';
  const learnt = TALKING.map((host) => {
    const [at, port] = nearest(host);
    return `   1    ${DOTTED(host)}    DYNAMIC     ${at === name ? port : `Gi1/0/${UPLINK}`}`;
  });
  return {
    'show version': [
      'Cisco IOS Software, C3560E Software (C3560E-UNIVERSALK9-M), Version 12.2(55)SE10, RELEASE SOFTWARE (fc2)',
      `${name} uptime is 3 weeks, 2 days, 4 hours, 11 minutes`,
    ],
    'show mac address-table': [
      '          Mac Address Table',
      '-------------------------------------------',
      '',
      'Vlan    Mac Address       Type        Ports',
      '----    -----------       --------    -----',
      ' All    0180.c200.000f    STATIC      CPU',
      ...learnt,
      `Total Mac Addresses for this criterion: ${learnt.length + 1}`,
    ],
    'show ip arp': [
      'Protocol  Address          Age (min)  Hardware Addr   Type   Interface',
      // Only the core routes; the other one knows nobody's address.
      ...(name === 'SW-CORE'
        ? TALKING.map((host) => `Internet  ${NET}.${host}            3   ${DOTTED(host)}  ARPA   Vlan1`)
        : []),
    ],
    'show cdp neighbors detail': [
      '-------------------------',
      `Device ID: ${other}`,
      'Entry address(es): ',
      `  IP address: ${NET}.${other === 'SW-CORE' ? 1 : 2}`,
      'Platform: cisco WS-C3560X-24P,  Capabilities: Switch IGMP ',
      `Interface: GigabitEthernet1/0/${UPLINK},  Port ID (outgoing port): GigabitEthernet1/0/${UPLINK}`,
      'Holdtime : 154 sec',
      '',
      'Version :',
      'Cisco IOS Software, C3560E Software (C3560E-UNIVERSALK9-M), Version 12.2(55)SE10, RELEASE SOFTWARE (fc2)',
      '',
      'advertisement version: 2',
      "VTP Management Domain: ''",
      'Native VLAN: 1',
      'Duplex: full',
    ],
    'show interfaces': Array.from({ length: UPLINK }, (_, index) => [
      `GigabitEthernet1/0/${index + 1} is up, line protocol is up (connected)`,
      '  Hardware is Gigabit Ethernet, address is 0014.1c57.a401 (bia 0014.1c57.a401)',
      '  MTU 1500 bytes, BW 1000000 Kbit, DLY 10 usec,',
      '     reliability 255/255, txload 1/255, rxload 1/255',
      '  Encapsulation ARPA, loopback not set',
      '  Full-duplex, 1000Mb/s, media type is 10/100/1000BaseTX',
    ]).flat(),
  };
}

/** A switch as its console shows it: a login, a prompt, and its tables. */
function consoleOf(name: 'SW-B2' | 'SW-CORE', sockets: Set<Socket>): Server {
  const answers = tables(name);
  return createServer((socket) => {
    sockets.add(socket);
    socket.on('close', () => sockets.delete(socket));
    socket.on('error', () => undefined);
    let asking: 'user' | 'password' | 'command' = 'user';
    let typed = '';
    const prompt = () => socket.write(`${name}#`);
    socket.write('\r\nUser Access Verification\r\n\r\nUsername: ');
    const take = (line: string) => {
      if (asking === 'user') {
        asking = 'password';
        socket.write('\r\nPassword: ');
      } else if (asking === 'password') {
        if (line === LOGIN.password) {
          asking = 'command';
          socket.write('\r\n');
          prompt();
        } else {
          asking = 'user';
          socket.write('\r\n% Login invalid\r\n\r\nUsername: ');
        }
      } else {
        socket.write(`${line}\r\n`);
        const command = line.trim();
        const answer = answers[command] ?? (/^(terminal|$)/.test(command) ? [] : ["% Invalid input detected at '^' marker."]);
        for (const out of answer) socket.write(`${out}\r\n`);
        prompt();
      }
    };
    socket.on('data', (bytes) => {
      for (const sign of bytes.toString('latin1')) {
        if (sign === '\r') {
          take(typed);
          typed = '';
        } else if (sign >= ' ' && sign <= '~') typed += sign;
      }
    });
  });
}

export interface World {
  backend: Backend;
  rpc: Rpc;
  /** Ids of the switches that can be asked. */
  switches: Record<'SW-CORE' | 'SW-B2', string>;
  stop: () => Promise<void>;
}

/** The network runs, its two switches are in the inventory, and nothing was read. */
export async function startNetwork(options: BackendOptions = {}): Promise<World> {
  const sockets = new Set<Socket>();
  const servers: Server[] = [];
  const backend = await startBackend(options);
  const stop = async () => {
    await backend.stop();
    for (const socket of sockets) socket.destroy();
    await Promise.all(servers.map((server) => new Promise((done) => server.close(done))));
  };
  try {
    const rpc = rpcOf(backend);
    const login = await rpc<{ id: string }>('credentials.create', { name: 'Switches', ...LOGIN });
    const add = async (name: 'SW-B2' | 'SW-CORE', address: string) => {
      const server = consoleOf(name, sockets);
      servers.push(server);
      await new Promise<void>((done, failed) => {
        server.once('error', failed);
        server.listen(0, address, done);
      });
      const at = server.address();
      const device = await rpc<{ id: string }>('devices.create', {
        name,
        address,
        port: typeof at === 'object' ? at?.port : undefined,
        transport: 'telnet',
        profile: 'cisco_ios',
        role: 'switch',
        credential_id: login.id,
        monitor: { enabled: false },
      });
      return device.id;
    };
    return {
      backend,
      rpc,
      switches: { 'SW-CORE': await add('SW-CORE', '127.0.0.1'), 'SW-B2': await add('SW-B2', '127.0.0.2') },
      stop,
    };
  } catch (error) {
    await stop();
    throw error;
  }
}

/** Reads the tables of both switches, as the button on the first page does. */
export async function readSwitches({ rpc, switches }: World): Promise<void> {
  await jobDone(
    rpc,
    await rpc('collect.run', {
      device_ids: Object.values(switches),
      kinds: ['mac_table', 'arp', 'neighbors', 'interfaces'],
    }),
  );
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
