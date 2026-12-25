/**
 * What is said about a refused host key, and the comparison with what
 * somebody pasted from the device.
 *
 * The key is a throw-away one made with `ssh-keygen`; its three forms are the
 * ones OpenSSH printed for it.
 */

import { describe, expect, it } from 'vitest';
import type { HostKeyOwner, PresentedHostKey, RefusedHostKey } from '@/api/types/core';
import { addressOf, blocksOf, commandsOf, hostKeyId, isIn, isTyped, nameToType, whose } from './words';

const KEY: PresentedHostKey = {
  algorithm: 'ssh-ed25519',
  fingerprint: 'SHA256:vZ388R2E/DPiwEdX9Pv1hDnj+Qnp/Zk+W+sh3YG6s2E',
  md5: '43:91:80:e6:6b:1f:e3:48:5a:19:e7:b3:67:57:39:41',
  openssh: 'ssh-ed25519 AAAAC3NzaC1lZDI1NTE5AAAAIM7q/jmkgz76eXeq8eupPGaSgAE0fnzcvFEp153QhXhz',
};

function refused(names: string[], patch: Partial<RefusedHostKey> = {}): RefusedHostKey {
  return {
    host: '192.0.2.10',
    port: 22,
    presented: KEY,
    since: 0,
    at: 0,
    devices: names.map((name, index): HostKeyOwner => ({ id: `d${index}`, name, command: 'show ip ssh' })),
    ...patch,
  };
}

describe('whose key it is', () => {
  it('is the device at the address, or the address itself', () => {
    expect(whose(refused(['EDGE-1']))).toBe('EDGE-1');
    expect(whose(refused([]))).toBe('192.0.2.10');
    expect(whose(refused([], { port: 2222 }))).toBe('192.0.2.10:2222');
    expect(whose(refused(['A', 'B']))).toBe('A and B');
    expect(whose(refused(['A', 'B', 'C']))).toBe('A, B and C');
    expect(whose(refused(['A', 'B', 'C', 'D', 'E']))).toBe('A, B and 3 more');
  });

  it('writes an IPv6 address with a port so that the two can be told apart', () => {
    expect(addressOf({ host: '2001:db8::1', port: 22 })).toBe('2001:db8::1');
    expect(addressOf({ host: '2001:db8::1', port: 830 })).toBe('[2001:db8::1]:830');
    expect(hostKeyId({ host: 'Edge-1.Example.net' })).toBe(hostKeyId({ host: 'edge-1.example.net', port: 22 }));
  });

  it('asks for the name of the one device, and for the address when that says more', () => {
    expect(nameToType(refused(['EDGE-1']))).toBe('EDGE-1');
    // One of two names would not say which device was meant.
    expect(nameToType(refused(['A', 'B']))).toBe('192.0.2.10');
    expect(nameToType(refused([]))).toBe('192.0.2.10');
    expect(isTyped(' edge-1 ', 'EDGE-1')).toBe(true);
    expect(isTyped('EDGE', 'EDGE-1')).toBe(false);
    expect(isTyped('', 'EDGE-1')).toBe(false);
  });

  it('names each command once', () => {
    expect(commandsOf(refused(['A', 'B']))).toEqual(['show ip ssh']);
    expect(commandsOf(refused([]))).toEqual([]);
  });
});

describe('a fingerprint', () => {
  it('is read in blocks of four and loses nothing by it', () => {
    const { kind, blocks } = blocksOf(KEY.fingerprint);
    expect(kind).toBe('SHA256:');
    expect(blocks.slice(0, -1).every((block) => block.length === 4)).toBe(true);
    expect(kind + blocks.join('')).toBe(KEY.fingerprint);
    expect(blocksOf(KEY.md5 ?? '').blocks.join('')).toBe(KEY.md5);
  });
});

describe('what somebody pasted from the device', () => {
  const [, blob = ''] = KEY.openssh.split(' ');
  const hex = [...atob(KEY.fingerprint.slice('SHA256:'.length))]
    .map((byte) => byte.charCodeAt(0).toString(16).padStart(2, '0'))
    .join('');

  it('is found in every form a device prints it in', () => {
    // `ssh-keygen -lf`
    expect(isIn(`256 ${KEY.fingerprint} root@edge (ED25519)`, KEY)).toBe(true);
    // `show ip ssh`: the key itself, broken where the console is full
    expect(isIn(`IOS Keys in SECSH format(ssh-rsa, base64 encoded):\n${blob.slice(0, 40)}\n${blob.slice(40)}\n`, KEY)).toBe(true);
    // Old firmware
    expect(isIn(`md5 ${KEY.md5}`, KEY)).toBe(true);
    expect(isIn(KEY.md5?.replaceAll(':', ' ').toUpperCase() ?? '', KEY)).toBe(true);
    // A hexadecimal digest, in groups as some print it
    expect(isIn(`SHA256 ${hex.match(/.{1,8}/g)?.join(' ').toUpperCase()}`, KEY)).toBe(true);
  });

  it('is not the same key because it begins the same', () => {
    expect(isIn(KEY.fingerprint.slice(0, -2), KEY)).toBe(false);
    expect(isIn(blob.slice(0, -4), KEY)).toBe(false);
    expect(isIn(KEY.md5?.slice(0, 23) ?? '', KEY)).toBe(false);
    expect(isIn('% Invalid input detected', KEY)).toBe(false);
  });

  it('says nothing before anything was pasted', () => {
    expect(isIn('', KEY)).toBeNull();
    expect(isIn(' \n ', KEY)).toBeNull();
  });

  it('does not mistake a key without an MD5 form for one that matches everything', () => {
    const { md5: _left, ...without } = KEY;
    expect(isIn('anything at all', without)).toBe(false);
  });
});
