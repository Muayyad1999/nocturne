/**
 * What the new-scan drawer sends. The settings are the ones a real engine
 * answered with nothing changed (`recorded.fixture.ts`).
 */

import { describe, expect, it } from 'vitest';
import { SETTINGS } from './recorded.fixture';
import {
  buildCrawl,
  buildScan,
  depthChoices,
  emptyCrawl,
  emptySweep,
  parseBounded,
  portsHint,
  portsProblem,
  shownPorts,
  withTarget,
} from './requests';

const sweep = (change: Partial<ReturnType<typeof emptySweep>>) => ({
  ...emptySweep(),
  targets: '10.0.0.0/24',
  ...change,
});

describe('the ports of a sweep', () => {
  it('leaves `ports` out while the field shows the settings’ list untouched', () => {
    const form = sweep({});
    expect(shownPorts(form, SETTINGS)).toBe('22,23,80,443,161,8291');
    const built = buildScan(form, SETTINGS);
    expect(built.ok && 'ports' in built.request).toBe(false);
  });

  it('sends an emptied field as "", which the engine reads as no port probing', () => {
    const built = buildScan(sweep({ ports: '' }), SETTINGS);
    expect(built).toMatchObject({ ok: true, request: { ports: '', icmp: true } });
  });

  it('sends what was typed, as typed', () => {
    const built = buildScan(sweep({ ports: ' 22, 8000-8010 ' }), SETTINGS);
    expect(built.ok && built.request.ports).toBe('22, 8000-8010');
  });

  it('refuses no ports, no echo requests and no SNMP, since nothing could answer', () => {
    const built = buildScan(sweep({ ports: '', icmp: false }), SETTINGS);
    expect(built).toEqual({
      ok: false,
      errors: { ports: 'With no ports, no echo requests and no SNMP credential, nothing could answer.' },
    });
  });

  it('needs neither ports nor echo requests once an SNMP credential is chosen: every address is asked', () => {
    const built = buildScan(sweep({ ports: '', icmp: false, snmpCredentialIds: ['ro'] }), SETTINGS);
    expect(built).toMatchObject({
      ok: true,
      request: { ports: '', icmp: false, snmp_credential_ids: ['ro'] },
    });
  });

  it('says what is left that could find anything when none is tried', () => {
    const hint = (change: Parameters<typeof sweep>[0]) => {
      const form = sweep(change);
      return portsHint(form, SETTINGS);
    };
    expect(hint({})).toMatch(/^The settings’ ports/);
    expect(hint({ ports: '22' })).toBe('Tried on every address. Empty: none.');
    expect(hint({ ports: '' })).toBe('Empty: no port is tried, so only echo requests can find anything.');
    expect(hint({ ports: '', snmpCredentialIds: ['ro'] })).toBe(
      'Empty: no port is tried, so only echo requests and SNMP can find anything.',
    );
    expect(hint({ ports: '', icmp: false, snmpCredentialIds: ['ro'] })).toBe(
      'Empty: no port is tried, so only SNMP can find anything.',
    );
    expect(hint({ ports: '', icmp: false })).toBe('Empty: no port is tried, and nothing else is sent either.');
  });

  it('does not say that no port is tried while nobody has read which the settings name', () => {
    // Left out of the request, so the engine takes the settings' list, whatever it is.
    const untouched = sweep({});
    expect(portsHint(untouched, undefined)).toBe('The settings’ ports, which have not been read yet. Type a list to choose others.');
    expect(portsHint(untouched, { ...SETTINGS, ports: '' })).toBe(
      'Empty: no port is tried, so only echo requests can find anything.',
    );
    // What the person typed is known whatever the settings say.
    expect(portsHint(sweep({ ports: '22' }), undefined)).toBe('Tried on every address. Empty: none.');
  });

  it('refuses what no list can hold, and leaves the rest to the engine, which knows more than numbers', () => {
    expect(portsProblem('22/tcp')).toMatch(/Ports, ranges or service names/);
    expect(portsProblem('10.0.0.1:22')).toMatch(/Ports, ranges or service names/);
    for (const known of ['22, 23 ,8000-8010', 'ssh,https', '22 80 443', 'common', 'top100', '']) {
      expect(portsProblem(known), known).toBeNull();
    }
  });
});

describe('the bounds of a sweep', () => {
  it('refuses a rate above the settings’ instead of letting the engine narrow it silently', () => {
    const built = buildScan(sweep({ rate: '501' }), SETTINGS);
    expect(built).toEqual({
      ok: false,
      errors: { rate: 'The settings allow at most 500 probes per second.' },
    });
    const within = buildScan(sweep({ rate: '20' }), SETTINGS);
    expect(within.ok && within.request.rate).toBe(20);
  });

  it('leaves every number out that was left empty: the settings decide', () => {
    const built = buildScan(sweep({}), SETTINGS);
    expect(built.ok && Object.keys(built.request).sort()).toEqual([
      'icmp',
      'identify_ssh',
      'resolve_names',
      'snmp_credential_ids',
      'targets',
    ]);
  });

  it('says what a port is instead of counting ports', () => {
    for (const snmpPort of ['snmp', '0', '65536']) {
      const built = buildScan(sweep({ snmpPort }), SETTINGS);
      expect(built, snmpPort).toEqual({ ok: false, errors: { snmpPort: 'A port number, from 1 to 65535.' } });
    }
    const built = buildScan(sweep({ snmpPort: '1161' }), SETTINGS);
    expect(built.ok && built.request.snmp_port).toBe(1161);
  });

  it('checks a whole number and its range', () => {
    expect(parseBounded('', { min: 1, max: 10, unit: 'things' })).toEqual({ value: undefined });
    expect(parseBounded('2.5', { min: 1, max: 10, unit: 'things' })).toEqual({ error: 'A whole number of things.' });
    expect(parseBounded('0', { min: 1, max: 10, unit: 'things' })).toEqual({ error: 'At least 1 things.' });
    // Numbers are grouped with a narrow space that never breaks, as everywhere else (`lib/format`).
    expect(parseBounded('4097', { min: 1, max: 4096, unit: 'addresses', bound: 'The settings' })).toEqual({
      error: 'The settings allow at most 4\u202f096 addresses.',
    });
  });
});

describe('a sweep request', () => {
  it('needs targets', () => {
    const built = buildScan(sweep({ targets: '  ' }), SETTINGS);
    expect(built.ok).toBe(false);
    expect(!built.ok && built.errors.targets).toMatch(/Name what to sweep/);
  });

  it('offers the SNMP credentials in the order chosen, and public space only when asked', () => {
    const built = buildScan(sweep({ snmpCredentialIds: ['b', 'a'], note: ' second floor ' }), SETTINGS);
    expect(built).toMatchObject({
      ok: true,
      request: { snmp_credential_ids: ['b', 'a'], note: 'second floor' },
    });
    expect(built.ok && 'allow_public' in built.request).toBe(false);
    const wide = buildScan(sweep({ allowPublic: true }), SETTINGS);
    expect(wide.ok && wide.request.allow_public).toBe(true);
  });

  it('adds a suggested network to what is typed, once', () => {
    expect(withTarget('', '192.0.2.0/24')).toBe('192.0.2.0/24');
    expect(withTarget('10.0.0.0/24', '192.0.2.0/24')).toBe('10.0.0.0/24\n192.0.2.0/24');
    expect(withTarget('10.0.0.0/24, 192.0.2.0/24', '192.0.2.0/24')).toBe('10.0.0.0/24, 192.0.2.0/24');
  });
});

describe('a crawl request', () => {
  it('starts from the engine’s own defaults', () => {
    expect(emptyCrawl()).toMatchObject({
      depth: 2,
      add: false,
      useArp: true,
      useRoutes: false,
      allowPublic: false,
    });
  });

  it('asks for public address space only when that is ticked', () => {
    const asked = buildCrawl({ ...emptyCrawl(), seedIds: ['x'], allowPublic: true }, SETTINGS);
    expect(asked.ok && asked.request.allow_public).toBe(true);
    const plain = buildCrawl({ ...emptyCrawl(), seedIds: ['x'] }, SETTINGS);
    expect(plain.ok && 'allow_public' in plain.request).toBe(false);
  });

  it('never leaves its seeds to the engine, which would take every device', () => {
    const built = buildCrawl(emptyCrawl(), SETTINGS);
    expect(built).toEqual({ ok: false, errors: { seeds: 'Choose the devices to start from.' } });
  });

  it('names its seeds and leaves empty ports to the settings', () => {
    const built = buildCrawl({ ...emptyCrawl(), seedIds: ['gukstkgkhz7m6kag'], depth: 1, useArp: false }, SETTINGS);
    expect(built).toEqual({
      ok: true,
      request: {
        seed_device_ids: ['gukstkgkhz7m6kag'],
        depth: 1,
        credential_ids: [],
        add: false,
        use_arp: false,
        use_routes: false,
      },
    });
  });

  it('goes no deeper than the settings allow', () => {
    expect(depthChoices(SETTINGS)).toEqual([1, 2, 3]);
    const built = buildCrawl({ ...emptyCrawl(), seedIds: ['x'], depth: 4 }, SETTINGS);
    expect(built).toEqual({ ok: false, errors: { depth: 'Between 1 and 3 levels.' } });
  });
});
