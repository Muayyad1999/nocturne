/**
 * A small SNMP agent on loopback, for the screens that find or watch a device
 * over SNMP.
 *
 * It speaks enough of SNMPv2c to be found: a GET of the system group with the
 * right community is answered, one with any other community is met with
 * silence, as a real agent does. The engine sends it real packets and cannot
 * tell the difference; `snmpd` is not needed, so the test that uses it runs
 * wherever the suite does.
 */

import { createSocket } from 'node:dgram';

export interface SnmpAgent {
  readonly port: number;
  stop(): Promise<void>;
}

export interface SnmpAgentOptions {
  address: string;
  /** Default: one the system picks. */
  port?: number;
  community: string;
  sysName: string;
  sysDescr: string;
  sysObjectId: string;
}

// BER, as far as a GET needs it (RFC 3416, RFC 3417).
const INTEGER = 0x02;
const OCTET_STRING = 0x04;
const OBJECT_ID = 0x06;
const SEQUENCE = 0x30;
const TIME_TICKS = 0x43;
const NO_SUCH_OBJECT = 0x80;
const GET_REQUEST = 0xa0;
const RESPONSE = 0xa2;

/** One element of a message: its tag, and where its content starts and ends. */
function element(message: Buffer, at: number): { tag: number; start: number; end: number } {
  const first = message.readUInt8(at + 1);
  const extra = first < 0x80 ? 0 : first - 0x80;
  const length = extra === 0 ? first : message.readUIntBE(at + 2, extra);
  const start = at + 2 + extra;
  return { tag: message.readUInt8(at), start, end: start + length };
}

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

/** Starts an agent; `stop()` closes its port. */
export async function startSnmpAgent(options: SnmpAgentOptions): Promise<SnmpAgent> {
  const upTime = Buffer.alloc(4);
  upTime.writeUInt32BE(8_640_000); // a day, in hundredths of a second
  const system = new Map(
    (
      [
        ['1.3.6.1.2.1.1.1.0', encode(OCTET_STRING, Buffer.from(options.sysDescr))],
        ['1.3.6.1.2.1.1.2.0', encode(OBJECT_ID, objectId(options.sysObjectId))],
        ['1.3.6.1.2.1.1.3.0', encode(TIME_TICKS, upTime)],
        ['1.3.6.1.2.1.1.5.0', encode(OCTET_STRING, Buffer.from(options.sysName))],
      ] as const
    ).map(([oid, value]) => [objectId(oid).toString('hex'), value]),
  );

  const socket = createSocket('udp4');
  socket.on('message', (message, peer) => {
    const envelope = element(message, 0);
    const version = element(message, envelope.start);
    const community = element(message, version.end);
    const request = element(message, community.end);
    if (message.toString('utf8', community.start, community.end) !== options.community) return;
    if (request.tag !== GET_REQUEST) return;
    const id = element(message, request.start);
    const errorIndex = element(message, element(message, id.end).end);
    const asked = element(message, errorIndex.end);

    const answers: Buffer[] = [];
    for (let at = asked.start; at < asked.end; ) {
      const binding = element(message, at);
      const name = element(message, binding.start);
      const value = system.get(message.toString('hex', name.start, name.end)) ?? encode(NO_SUCH_OBJECT);
      answers.push(encode(SEQUENCE, message.subarray(binding.start, name.end), value));
      at = binding.end;
    }
    const zero = encode(INTEGER, Buffer.from([0]));
    const response = encode(
      SEQUENCE,
      message.subarray(envelope.start, community.end),
      encode(RESPONSE, message.subarray(request.start, id.end), zero, zero, encode(SEQUENCE, ...answers)),
    );
    socket.send(response, peer.port, peer.address);
  });
  await new Promise<void>((bound, failed) => {
    socket.once('error', failed);
    socket.bind(options.port ?? 0, options.address, bound);
  });
  return {
    port: socket.address().port,
    stop: () => new Promise((closed) => socket.close(() => closed())),
  };
}
