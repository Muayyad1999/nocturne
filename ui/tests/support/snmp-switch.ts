/**
 * A small managed switch on loopback, as far as SNMP sees one: its system group
 * and a few ports whose counters go up, read with GET, GETNEXT and GETBULK over
 * SNMPv2c. A login it does not know is met with silence, as a real agent does.
 *
 * The engine sends it real packets and cannot tell the difference, so a test
 * can follow a device from the form to its counters. It is plain Node, without
 * `snmpd`, because the suite runs on Windows too; that a real agent is read the
 * same way is what the tests of `nocturne-app` against `snmpd` are for.
 */

import { createSocket } from 'node:dgram';

export interface SnmpSwitchOptions {
  community: string;
  sysName: string;
  sysDescr: string;
  /** Default: a number no maker has. */
  sysObjectId?: string;
  /** How many ports it has. `0` is a login that may read the name and no port. */
  ports?: number;
  /** Default: one the system picks. */
  port?: number;
  address?: string;
}

export interface SnmpSwitch {
  readonly address: string;
  readonly port: number;
  /** How many times it was asked with the right community. */
  readonly asked: () => number;
  /** From now on it answers to this community and to no other. */
  setCommunity(community: string): void;
  stop(): Promise<void>;
}

// BER, as far as these three questions need it (RFC 3416, RFC 3417).
const INTEGER = 0x02;
const OCTET_STRING = 0x04;
const OBJECT_ID = 0x06;
const SEQUENCE = 0x30;
const COUNTER32 = 0x41;
const GAUGE32 = 0x42;
const TIME_TICKS = 0x43;
const COUNTER64 = 0x46;
const NO_SUCH_OBJECT = 0x80;
const END_OF_MIB_VIEW = 0x82;
const GET = 0xa0;
const GET_NEXT = 0xa1;
const RESPONSE = 0xa2;
const GET_BULK = 0xa5;

function encode(tag: number, ...content: Uint8Array[]): Buffer {
  const body = Buffer.concat(content);
  const length =
    body.length < 0x80
      ? [body.length]
      : body.length < 0x100
        ? [0x81, body.length]
        : [0x82, body.length >> 8, body.length & 0xff];
  return Buffer.concat([Buffer.from([tag, ...length]), body]);
}

/** One element of a message: its tag, and where its content starts and ends. */
function element(message: Buffer, at: number): { tag: number; start: number; end: number } {
  const first = message.readUInt8(at + 1);
  const extra = first < 0x80 ? 0 : first - 0x80;
  const length = extra === 0 ? first : message.readUIntBE(at + 2, extra);
  const start = at + 2 + extra;
  return { tag: message.readUInt8(at), start, end: start + length };
}

/** A whole number that is not negative, in as few bytes as it takes. */
function unsigned(tag: number, value: number): Buffer {
  const bytes: number[] = [];
  let left = Math.floor(value);
  do {
    bytes.unshift(left % 256);
    left = Math.floor(left / 256);
  } while (left > 0);
  // The first bit is the sign.
  if ((bytes[0] ?? 0) >= 0x80) bytes.unshift(0);
  return encode(tag, Buffer.from(bytes));
}

function objectId(oid: string): Buffer {
  const [first = 0, second = 0, ...rest] = oid.split('.').map(Number);
  const bytes = [first * 40 + second];
  for (const arc of rest) {
    const groups = [arc & 0x7f];
    for (let left = arc >>> 7; left > 0; left >>>= 7) groups.unshift((left & 0x7f) | 0x80);
    bytes.push(...groups);
  }
  return Buffer.from(bytes);
}

function arcs(encoded: Buffer): number[] {
  const first = encoded[0] ?? 0;
  const found = [Math.min(2, Math.floor(first / 40))];
  found.push(first - (found[0] ?? 0) * 40);
  let value = 0;
  for (const byte of encoded.subarray(1)) {
    value = value * 128 + (byte & 0x7f);
    if (byte < 0x80) {
      found.push(value);
      value = 0;
    }
  }
  return found;
}

/** The order a table is walked in: number by number, the shorter one first. */
function compare(a: readonly number[], b: readonly number[]): number {
  for (let at = 0; at < Math.min(a.length, b.length); at += 1) {
    const difference = (a[at] ?? 0) - (b[at] ?? 0);
    if (difference !== 0) return difference;
  }
  return a.length - b.length;
}

interface Entry {
  arcs: number[];
  name: Buffer;
  value: () => Buffer;
}

const text = (value: string) => () => encode(OCTET_STRING, Buffer.from(value));
const whole = (tag: number, value: number) => () => unsigned(tag, value);

function contents(options: SnmpSwitchOptions, started: number): Entry[] {
  const seconds = () => (Date.now() - started) / 1000;
  // Up for a day already, and counting.
  const upTime = () => unsigned(TIME_TICKS, 8_640_000 + seconds() * 100);
  const ports = options.ports ?? 4;
  const objects: [string, () => Buffer][] = [
    ['1.3.6.1.2.1.1.1.0', text(options.sysDescr)],
    ['1.3.6.1.2.1.1.2.0', () => encode(OBJECT_ID, objectId(options.sysObjectId ?? '1.3.6.1.4.1.99999.1'))],
    ['1.3.6.1.2.1.1.3.0', upTime],
    ['1.3.6.1.2.1.1.5.0', text(options.sysName)],
  ];
  if (ports > 0) objects.push(['1.3.6.1.2.1.2.1.0', whole(INTEGER, ports)]);
  for (let port = 1; port <= ports; port += 1) {
    // Port 1 is the busy one, the last has nothing in it.
    const up = port < ports ? 1 : 2;
    const octets = (rate: number) => (up === 1 ? 1_000_000 * port + seconds() * rate : 0);
    const row = (column: string, value: () => Buffer): [string, () => Buffer] => [
      `1.3.6.1.2.1.${column}.${port}`,
      value,
    ];
    objects.push(
      row('2.2.1.1', whole(INTEGER, port)),
      row('2.2.1.2', text(`Gigabit Ethernet Port ${port}`)),
      row('2.2.1.3', whole(INTEGER, 6)),
      row('2.2.1.5', whole(GAUGE32, 1_000_000_000)),
      row('2.2.1.7', whole(INTEGER, 1)),
      row('2.2.1.8', whole(INTEGER, up)),
      row('2.2.1.10', () => unsigned(COUNTER32, octets(120_000 / port))),
      row('2.2.1.13', whole(COUNTER32, 0)),
      row('2.2.1.14', whole(COUNTER32, 0)),
      row('2.2.1.16', () => unsigned(COUNTER32, octets(480_000 / port))),
      row('2.2.1.19', whole(COUNTER32, 0)),
      row('2.2.1.20', whole(COUNTER32, 0)),
      row('31.1.1.1.1', text(`port${port}`)),
      row('31.1.1.1.6', () => unsigned(COUNTER64, octets(120_000 / port))),
      row('31.1.1.1.10', () => unsigned(COUNTER64, octets(480_000 / port))),
      row('31.1.1.1.15', whole(GAUGE32, 1000)),
      row('31.1.1.1.18', text(port === 1 ? 'uplink to the core' : '')),
    );
  }
  return objects
    .map(([oid, value]) => ({ arcs: oid.split('.').map(Number), name: objectId(oid), value }))
    .sort((a, b) => compare(a.arcs, b.arcs));
}

/** Starts the switch; `stop()` pulls its plug. */
export async function startSnmpSwitch(options: SnmpSwitchOptions): Promise<SnmpSwitch> {
  const address = options.address ?? '127.0.0.1';
  const entries = contents(options, Date.now());
  let community = options.community;
  let asked = 0;

  /** The object after `name`, and what is said where there is none. */
  const next = (name: Buffer): { name: Buffer; binding: Buffer } => {
    const from = arcs(name);
    const entry = entries.find((candidate) => compare(candidate.arcs, from) > 0);
    return entry
      ? { name: entry.name, binding: binding(entry.name, entry.value()) }
      : { name, binding: binding(name, encode(END_OF_MIB_VIEW)) };
  };
  const binding = (name: Buffer, value: Buffer) => encode(SEQUENCE, encode(OBJECT_ID, name), value);

  const socket = createSocket('udp4');
  socket.on('message', (message, peer) => {
    const envelope = element(message, 0);
    const version = element(message, envelope.start);
    const login = element(message, version.end);
    if (message.toString('utf8', login.start, login.end) !== community) return;
    asked += 1;

    const request = element(message, login.end);
    const id = element(message, request.start);
    // For GETBULK these two are how many are asked once, and how often the rest.
    const first = element(message, id.end);
    const second = element(message, first.end);
    const once = message.readUIntBE(first.start, first.end - first.start);
    const often = message.readUIntBE(second.start, second.end - second.start);
    const list = element(message, second.end);

    const names: Buffer[] = [];
    for (let at = list.start; at < list.end; ) {
      const pair = element(message, at);
      const name = element(message, pair.start);
      names.push(message.subarray(name.start, name.end));
      at = pair.end;
    }

    const answers: Buffer[] = [];
    if (request.tag === GET) {
      for (const name of names) {
        const entry = entries.find((candidate) => candidate.name.equals(name));
        answers.push(binding(name, entry?.value() ?? encode(NO_SUCH_OBJECT)));
      }
    } else if (request.tag === GET_NEXT) {
      for (const name of names) answers.push(next(name).binding);
    } else if (request.tag === GET_BULK) {
      for (const name of names.slice(0, once)) answers.push(next(name).binding);
      let row = names.slice(once);
      for (let turn = 0; turn < often; turn += 1) {
        const found = row.map(next);
        answers.push(...found.map((one) => one.binding));
        row = found.map((one) => one.name);
      }
    } else return;

    const zero = unsigned(INTEGER, 0);
    const response = encode(
      SEQUENCE,
      message.subarray(envelope.start, login.end),
      encode(RESPONSE, message.subarray(request.start, id.end), zero, zero, encode(SEQUENCE, ...answers)),
    );
    socket.send(response, peer.port, peer.address);
  });
  await new Promise<void>((bound, failed) => {
    socket.once('error', failed);
    socket.bind(options.port ?? 0, address, bound);
  });

  return {
    address,
    port: socket.address().port,
    asked: () => asked,
    setCommunity: (now) => {
      community = now;
    },
    stop: () => new Promise((closed) => socket.close(() => closed())),
  };
}
