/**
 * Radios for a real engine to read.
 *
 * No device type that comes with Nocturne reads radios yet, and none of the
 * lab's models has one. So a radio here is a small telnet console on this
 * machine that prints its rows as JSON, and the device type that reads it is
 * one a person could have written (`docs/profiles.md`). Everything after the
 * socket is the real thing: the session, the collector, the store and
 * `nocturne-radio`.
 */

import { createServer, type Socket } from 'node:net';
import type { AddressInfo } from 'node:net';
import type { Rpc } from './seed';

const CONSOLE_TYPE = `
id: radio_console
name: Radio console
vendor: Test
description: A radio of the tests that prints its rows as they are.
maturity: experimental
interface_names: verbatim
cli:
  prompt: '^(?P<host>[\\w.\\-]{1,63})#\\s?$'
  errors: ['^% ']
config:
  syntax: ios
policy:
  read_only: ['^show ']
radio:
  stacks:
    wireless: {}
collect:
  radio:
    - {command: show radios, stack: wireless, parser: json}
  radio_peers:
    - {command: show radio peers, stack: wireless, parser: json}
`;

/** Adds the device type the consoles below are of. */
export async function radioType(rpc: Rpc): Promise<void> {
  await rpc('profiles.save', { yaml: CONSOLE_TYPE });
}

export interface RadioConsole {
  id: string;
  name: string;
  /** What it prints, as rows of the two kinds. */
  radios: object[];
  peers: object[];
  /** What it says instead, when its radios are asked for. */
  refuses: string | null;
  /** How long it thinks about each command. */
  delayMs: number;
  stop(): Promise<void>;
}

/** Starts a console and puts it into the inventory. */
export async function radioConsole(
  rpc: Rpc,
  name: string,
  { radios, peers, ...device }: { radios: object[]; peers: object[]; [field: string]: unknown },
): Promise<RadioConsole> {
  const console: RadioConsole = { id: '', name, radios, peers, refuses: null, delayMs: 0, stop: async () => undefined };
  const sockets = new Set<Socket>();
  const answer = (command: string): string => {
    if (command.startsWith('show radio') && console.refuses) return console.refuses;
    if (command === 'show radios') return JSON.stringify(console.radios);
    if (command === 'show radio peers') return JSON.stringify(console.peers);
    return '% Unknown command';
  };
  const server = createServer((socket) => {
    sockets.add(socket);
    socket.on('close', () => sockets.delete(socket));
    socket.on('error', () => socket.destroy());
    socket.write(`\r\n${name}#`);
    let typed = '';
    socket.on('data', (data) => {
      // Telnet's own three-byte negotiations are nobody's typing.
      const bytes = [...data].filter((byte, at, all) => byte !== 0xff && all[at - 1] !== 0xff && all[at - 2] !== 0xff);
      for (const byte of bytes) {
        if (byte !== 0x0d && byte !== 0x0a) {
          if (byte === 0) continue;
          typed += String.fromCharCode(byte);
          socket.write(Buffer.from([byte]));
          continue;
        }
        const command = typed.trim();
        typed = '';
        if (command === '') continue;
        setTimeout(() => {
          if (!socket.destroyed) socket.write(`\r\n${answer(command)}\r\n${name}#`);
        }, console.delayMs);
      }
    });
  });
  await new Promise<void>((ready) => server.listen(0, '127.0.0.1', ready));
  const { port } = server.address() as AddressInfo;
  const added = await rpc<{ id: string }>('devices.create', {
    name,
    address: '127.0.0.1',
    port,
    transport: 'telnet',
    profile: 'radio_console',
    ...device,
  });
  console.id = added.id;
  console.stop = () =>
    new Promise((stopped) => {
      for (const socket of sockets) socket.destroy();
      server.close(() => stopped());
    });
  return console;
}

const MASTER = '48:8f:5a:00:00:01';
const SLAVE = '48:8f:5a:00:00:02';

/** What the master of a link prints: an access point with one station. */
export function masterRows(name = 'HOUSE-7', frequency_mhz = 5180) {
  return {
    radios: [
      {
        interface: 'wlan1',
        role: 'master',
        mode: 'bridge',
        single_peer: true,
        enabled: true,
        mac: MASTER,
        frequency_mhz,
        width_mhz: 20,
        offset_mhz: 0,
        noise_floor_dbm: -103,
        managed_by: 'none',
      },
    ],
    peers: [{ interface: 'wlan1', peer_mac: SLAVE, peer_name: name, signal_dbm: -58, snr_db: 45, tx_rate_bps: 144_400_000 }],
  };
}

/** What its station prints. */
export function slaveRows(name = 'TOWER-A', frequency_mhz = 5180) {
  return {
    radios: [
      { interface: 'wlan1', role: 'slave', mode: 'station-bridge', enabled: true, mac: SLAVE, bssid: MASTER, frequency_mhz, managed_by: 'none' },
    ],
    peers: [{ interface: 'wlan1', peer_mac: MASTER, peer_name: name, signal_dbm: -61, snr_db: 42, tx_rate_bps: 130_000_000 }],
  };
}

/** Reads the radios as the button does, and waits until that is over. */
export async function readRadios(rpc: Rpc, times = 1): Promise<void> {
  for (let time = 0; time < times; time += 1) {
    const { job_id } = await rpc<{ job_id: string }>('radio.links.refresh', {});
    for (;;) {
      const { state } = await rpc<{ state: string }>('jobs.get', { id: job_id });
      if (state !== 'running') break;
      await new Promise((later) => setTimeout(later, 50));
    }
  }
}

/** Two routers of a lab that say of themselves, through a type of one's own, that they are a link. */
const LAB_TYPE = `
id: lab_radio
name: Lab radio
vendor: Test
description: A lab router that says of itself that it is one end of a radio link.
maturity: experimental
extends: cisco_ios
radio:
  stacks:
    wireless: {}
collect:
  radio:
    - command: show version
      stack: wireless
      parser: {regex: '(?m)^(?P<host>\\S+) uptime is'}
      map:
        interface: "'wlan1'"
        mode: "'bridge' if host == 'R1' else 'station-bridge'"
        role: "'master' if host == 'R1' else 'slave'"
        single_peer: "host == 'R1'"
        enabled: "true"
        managed_by: "'none'"
        mac: "'02:00:00:00:00:01' if host == 'R1' else '02:00:00:00:00:02'"
        bssid: "none if host == 'R1' else '02:00:00:00:00:01'"
        frequency_mhz: "5180"
        width_mhz: "20 if host == 'R1' else none"
        offset_mhz: "0 if host == 'R1' else none"
  radio_peers:
    - command: show version
      stack: wireless
      parser: {regex: '(?m)^(?P<host>\\S+) uptime is'}
      map:
        interface: "'wlan1'"
        peer_mac: "'02:00:00:00:00:02' if host == 'R1' else '02:00:00:00:00:01'"
        signal_dbm: "-58"
`;

/** A running lab called Hill with such a pair in it; its id. */
export async function radioLab(rpc: Rpc): Promise<string> {
  await rpc('profiles.save', { yaml: LAB_TYPE });
  const lab = await rpc<{ id: string }>('labs.create', { name: 'Hill', example: 'ospf_triangle' });
  await rpc('labs.start', { id: lab.id });
  const devices = await rpc<{ id: string; lab?: { node: string } | null }[]>('devices.list', {});
  for (const device of devices.filter(({ lab: of }) => of && ['R1', 'R2'].includes(of.node))) {
    await rpc('devices.update', { id: device.id, profile: 'lab_radio' });
  }
  return lab.id;
}
