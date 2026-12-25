/**
 * What the band and the dialog say stands still while the vault is locked:
 * what is configured, counted, and nothing else.
 */

import { describe, expect, it } from 'vitest';
import type { Credential } from '@/api/types/core';
import type { ChannelRow } from '@/api/types/monitor';
import { standsStill, standstillOf } from './standstill';

function credential(patch: Partial<Credential>): Credential {
  return {
    id: 'c1',
    name: 'Campus',
    username: 'netops',
    has_password: false,
    has_enable_secret: false,
    has_private_key: false,
    has_passphrase: false,
    snmp: { version: 'v2c', has_community: false, has_auth_password: false, has_priv_password: false },
    ...patch,
  } as Credential;
}

const community = credential({
  snmp: { version: 'v2c', has_community: true, has_auth_password: false, has_priv_password: false } as Credential['snmp'],
});

function channel(patch: Partial<ChannelRow>): ChannelRow {
  return { id: 'n1', name: 'Night shift', kind: 'slack', enabled: true, locked: true, held: 0, ...patch } as ChannelRow;
}

const said = (credentials?: Credential[], channels?: ChannelRow[]) => standsStill(standstillOf(credentials, channels));

describe('what stands still while the vault is locked', () => {
  it('is the logins, SNMP and the channels whose secrets are behind the lock', () => {
    const password = credential({ has_password: true });
    expect(said([password, community], [channel({}), channel({ id: 'n2' }), channel({ id: 'n3' })])).toBe(
      'devices cannot be logged in to, SNMP is not read, and 3 notification channels send nothing',
    );
    expect(said([password], [])).toBe('devices cannot be logged in to');
    expect(said([credential({ has_private_key: true }), community], [])).toBe(
      'devices cannot be logged in to and SNMP is not read',
    );
    expect(said([], [channel({})])).toBe('1 notification channel sends nothing');
  });

  it('counts the notices that wait, and no channel that is off or needs no secret', () => {
    const channels = [
      channel({ held: 2 }),
      channel({ id: 'n2', held: 1 }),
      channel({ id: 'n3', enabled: false, held: 0 }),
      channel({ id: 'n4', locked: false }),
    ];
    expect(said([], channels)).toBe('2 notification channels send nothing (3 notices wait)');
    expect(said([], [channel({ held: 1 })])).toBe('1 notification channel sends nothing (1 notice waits)');
  });

  it('claims nothing that was not looked at, and does not pretend that nothing is affected', () => {
    // Neither list has come: not known is not the same as nothing.
    expect(said()).toBe('nothing that needs a stored password can run');
    // A build without monitoring has no channels to ask for.
    expect(said([], undefined)).toBe('nothing that needs a stored password can run');
    expect(said([credential({ has_password: true })], undefined)).toBe('devices cannot be logged in to');
    // Looked at, and there is nothing yet.
    expect(said([credential({})], [])).toBe('no password can be stored or used');
  });
});
