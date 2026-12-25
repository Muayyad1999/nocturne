/**
 * The choices the drawer and the add dialog offer, and what they send. The
 * suggestion and the settings are answers recorded from a real engine
 * (`recorded.fixture.ts`); the credentials are shaped as `credentials.list`
 * answers them, which never includes a secret.
 */

import { describe, expect, it } from 'vitest';
import type { Credential } from '@/api/types/core';
import { addParams, confirmedParams, EMPTY_DEFAULTS, watchLabel } from './AddDialog';
import {
  PREVIEW_ALL,
  PREVIEW_SKIPS,
  PREVIEW_SNMP,
  PREVIEW_UNMONITORED,
  SETTINGS,
  SUGGESTIONS,
} from './recorded.fixture';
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
  it('is the ticked addresses and nothing the person did not set', () => {
    expect(addParams('s', ['127.77.0.3'], EMPTY_DEFAULTS)).toEqual({
      scan_id: 's',
      addresses: ['127.77.0.3'],
      defaults: {},
    });
  });

  it('says that the devices are not to be monitored, and says nothing when they are', () => {
    expect(EMPTY_DEFAULTS.monitor).toBe(true);
    const off = addParams('s', ['127.77.0.3'], { ...EMPTY_DEFAULTS, monitor: false });
    expect(off.defaults).toEqual({ monitor: false });
  });

  it('asks for every new find in so many words, and never with an empty list', () => {
    const params = addParams(PREVIEW_ALL.scan_id, 'all', EMPTY_DEFAULTS);
    expect(params).toEqual({ scan_id: PREVIEW_ALL.scan_id, all: true, defaults: {} });
    expect('addresses' in params).toBe(false);
  });

  it('adds exactly what the preview of every new find listed, not what is new by then', () => {
    const params = addParams(PREVIEW_ALL.scan_id, 'all', { ...EMPTY_DEFAULTS, site: 'HQ' });
    const confirmed = confirmedParams(params, PREVIEW_ALL);
    expect(PREVIEW_ALL.new).toBeGreaterThan(1);
    expect(confirmed).toEqual({
      scan_id: PREVIEW_ALL.scan_id,
      addresses: PREVIEW_ALL.rows.map((row) => row.address),
      defaults: { site: 'HQ' },
    });
    // Ticked finds are sent as ticked: the engine says why it skips one.
    const ticked = addParams(PREVIEW_SKIPS.scan_id, ['127.77.0.2', '127.77.0.4'], EMPTY_DEFAULTS);
    expect(confirmedParams(ticked, PREVIEW_SKIPS)).toBe(ticked);
  });

  it('carries the site, a lower-cased role, the tags, the credential and a transport override', () => {
    const params = addParams('s', ['127.77.0.2'], {
      site: ' HQ ',
      role: 'Access',
      tags: ['found'],
      credentialId: 'e2yjaadrudpfucls',
      transport: 'ssh',
      monitor: true,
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

describe('how an added device will be watched', () => {
  const watched = (preview: typeof PREVIEW_SNMP) => {
    const [row] = preview.rows;
    if (!row) throw new Error('the recorded preview has no row');
    return watchLabel(row);
  };

  it('names SNMP, and the port when the agent answered on another one than usual', () => {
    expect(PREVIEW_SNMP.rows[0]).toMatchObject({ monitor: true, monitor_snmp: true, snmp_port: 1161 });
    expect(watched(PREVIEW_SNMP).label).toBe('ping, SNMP :1161');
    expect(watchLabel({ monitor: true, monitor_snmp: true, snmp_port: null }).label).toBe('ping, SNMP');
    expect(watched(PREVIEW_ALL).label).toBe('ping');
  });

  it('says so when it will not be', () => {
    expect(PREVIEW_UNMONITORED.rows[0]).toMatchObject({ monitor: false, monitor_snmp: true });
    expect(watched(PREVIEW_UNMONITORED).label).toBe('not monitored');
    expect(watched(PREVIEW_UNMONITORED).detail).toMatch(/set up for ping and SNMP/);
  });
});
