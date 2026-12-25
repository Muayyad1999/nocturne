/**
 * The choices the drawer and the add dialog offer, and what they send. The
 * suggestion and the settings are answers recorded from a real engine
 * (`recorded.fixture.ts`); the credentials are shaped as `credentials.list`
 * answers them, which never includes a secret.
 */

import { describe, expect, it } from 'vitest';
import type { Credential } from '@/api/types/core';
import { addParams } from './AddDialog';
import { SETTINGS, SUGGESTIONS } from './recorded.fixture';
import { snmpCredentials, snmpLabel, suggestionProblem } from './ScanDrawer';

function credential(name: string, version: string): Credential {
  return {
    id: name,
    name,
    username: version ? '' : 'netops',
    has_password: version === '',
    has_enable_secret: false,
    has_private_key: false,
    has_passphrase: false,
    snmp: {
      version,
      has_community: version === 'v2c' || version === 'v1',
      user: version === 'v3' ? 'monitor' : '',
      auth_protocol: version === 'v3' ? 'sha256' : '',
      has_auth_password: version === 'v3',
      priv_protocol: version === 'v3' ? 'aes128' : '',
      has_priv_password: version === 'v3',
    },
    notes: '',
    created_at: 0,
    updated_at: 0,
  };
}

describe('the SNMP credentials a scan may offer', () => {
  it('are the ones that hold a community or a v3 user, named by version only', () => {
    const all = [credential('Switches CLI', ''), credential('Lab read-only community', 'v2c'), credential('Core v3', 'v3')];
    const offered = snmpCredentials(all);
    expect(offered.map((entry) => entry.name)).toEqual(['Lab read-only community', 'Core v3']);
    expect(offered.map(snmpLabel)).toEqual(['SNMPv2c', 'SNMPv3']);
  });
});

describe('a suggested network', () => {
  it('outside private space is not one click away while public scans are off', () => {
    const [network] = SUGGESTIONS.networks;
    expect(network?.needs_allow_public).toBe(true);
    expect(network && suggestionProblem(network, SETTINGS)).toMatch(/Outside private address space/);
    expect(network && suggestionProblem(network, { ...SETTINGS, allow_public: true })).toBeNull();
  });

  it('larger than one scan may cover says so', () => {
    const [network] = SUGGESTIONS.networks;
    const big = network && { ...network, needs_allow_public: false, too_large: true, hosts: 65_534 };
    expect(big && suggestionProblem(big, SETTINGS)).toMatch(/more than one scan may cover/);
  });
});

describe('what the add sends', () => {
  const empty = { site: '', role: '', tags: [], credentialId: '', transport: '' as const };

  it('is the ticked addresses and nothing the person did not set', () => {
    expect(addParams('lrblrouwzthbezuq', ['127.77.0.3'], empty)).toEqual({
      scan_id: 'lrblrouwzthbezuq',
      addresses: ['127.77.0.3'],
      defaults: {},
    });
  });

  it('carries the site, a lower-cased role, the tags, the credential and a transport override', () => {
    const params = addParams('s', ['127.77.0.2'], {
      site: ' HQ ',
      role: 'Access',
      tags: ['found'],
      credentialId: 'e2yjaadrudpfucls',
      transport: 'ssh',
    });
    expect(params.defaults).toEqual({
      site: 'HQ',
      role: 'access',
      tags: ['found'],
      credential_id: 'e2yjaadrudpfucls',
      transport: 'ssh',
    });
  });
});
