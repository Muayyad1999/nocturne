/**
 * A camera for the browser tests: a web page behind a login by digest that
 * counts wrong tries and locks, in clear or behind a certificate it makes
 * itself. It is as small as it can be and was written from what makers
 * publish; it is no proof that a real camera is signed in to.
 */

import { createHash, generateKeyPairSync, randomBytes, sign } from 'node:crypto';
import { createServer, type RequestListener, type Server } from 'node:http';
import { createServer as createSecureServer } from 'node:https';
import type { AddressInfo } from 'node:net';

export const CAMERA_LOGIN = { username: 'guard', password: 'not-a-real-password' };

const FACTS = JSON.stringify({
  Response: {
    ResponseURL: '/LAPI/V1.0/System/DeviceInfo',
    StatusCode: 0,
    StatusString: 'Succeed',
    ResponseCode: 0,
    Data: { DeviceName: 'gate', DeviceModel: 'X1', SerialNumber: '1' },
  },
});

const md5 = (text: string) => createHash('md5').update(text).digest('hex');

// -------------------------------------------------------- its certificate

const der = (tag: number, ...inside: Buffer[]): Buffer => {
  const body = Buffer.concat(inside);
  const length = body.length < 128 ? [body.length] : [0x82, body.length >> 8, body.length & 255];
  return Buffer.concat([Buffer.from([tag, ...length]), body]);
};

/** One of version 1, as small devices write them: no extensions, signed by itself. */
function newCertificate(): { key: string; cert: string } {
  const { privateKey, publicKey } = generateKeyPairSync('ec', { namedCurve: 'P-256' });
  const byEcdsa = der(0x30, der(0x06, Buffer.from('2a8648ce3d040302', 'hex')));
  const name = der(0x30, der(0x31, der(0x30, der(0x06, Buffer.from('550403', 'hex')), der(0x0c, Buffer.from('camera')))));
  const valid = der(0x30, der(0x17, Buffer.from('250101000000Z')), der(0x17, Buffer.from('450101000000Z')));
  const number = Buffer.concat([Buffer.from([1]), randomBytes(7)]);
  const key = publicKey.export({ type: 'spki', format: 'der' });
  const signed = der(0x30, der(0x02, number), byEcdsa, name, valid, name, key);
  const whole = der(0x30, signed, byEcdsa, der(0x03, Buffer.from([0]), sign('sha256', signed, privateKey)));
  const lines = whole.toString('base64').match(/.{1,64}/g) ?? [];
  return {
    key: privateKey.export({ type: 'pkcs8', format: 'pem' }).toString(),
    cert: ['-----BEGIN CERTIFICATE-----', ...lines, '-----END CERTIFICATE-----', ''].join('\n'),
  };
}

// --------------------------------------------------------------- the camera

export interface Camera {
  readonly port: number;
  /** Wrong logins it has counted. */
  wrong: () => number;
  /** Questions that came with a login. */
  signed: () => number;
  /** As after a reset: the same camera with another certificate. */
  resets: () => Promise<void>;
  close: () => Promise<void>;
}

/** Starts one on this machine. `locksAfter` wrong logins it takes none for the rest of the test. */
export async function startCamera({ tls = true, locksAfter = 5, host = '127.0.0.1' } = {}): Promise<Camera> {
  const nonces = new Set<string>();
  // With a serial number in it, as makers do: by this two at one address are told apart.
  const realm = `Login to ${randomBytes(8).toString('hex').replace(/^..../, '4F0A')}`;
  let wrong = 0;
  let signed = 0;

  const answer: RequestListener = (request, response) => {
    request.resume();
    const given = Object.fromEntries(
      [...(request.headers.authorization ?? '').matchAll(/(\w+)="?([^",]+)"?/g)].map(([, name, value]) => [name, value]),
    ) as Record<string, string>;
    const refuse = () => {
      const nonce = randomBytes(12).toString('hex');
      nonces.add(nonce);
      response.writeHead(401, { 'WWW-Authenticate': `Digest realm="${realm}", qop="auth", nonce="${nonce}"` });
      response.end();
    };
    if (!given.response || !nonces.has(given.nonce ?? '')) return refuse();
    signed += 1;
    const { username, password } = CAMERA_LOGIN;
    const key = md5(`${username}:${realm}:${password}`);
    const question = md5(`${request.method}:${request.url}`);
    const right = md5([key, given.nonce, given.nc, given.cnonce, given.qop, question].join(':'));
    if (wrong >= locksAfter || given.username !== username || given.response !== right) {
      wrong += 1;
      return refuse();
    }
    response.writeHead(200, { 'Content-Type': 'application/json' });
    response.end(FACTS);
  };

  const listen = (at: number) =>
    new Promise<Server>((done, failed) => {
      const server = tls ? createSecureServer(newCertificate(), answer) : createServer(answer);
      server.once('error', failed);
      server.listen(at, host, () => done(server));
    });
  const stop = (server: Server) =>
    new Promise<void>((done) => {
      server.close(() => done());
      server.closeAllConnections();
    });

  let server = await listen(0);
  const { port } = server.address() as AddressInfo;
  return {
    port,
    wrong: () => wrong,
    signed: () => signed,
    resets: async () => {
      await stop(server);
      server = await listen(port);
    },
    close: () => stop(server),
  };
}
