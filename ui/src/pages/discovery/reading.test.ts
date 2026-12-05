/**
 * Reading a find must not say more than the find does. Every record here is
 * an answer recorded from a real engine (`recorded.fixture.ts`); the few
 * variations are a recorded record with one field changed, and say so.
 */

import { describe, expect, it } from 'vitest';
import {
  CRAWL_MANAGED,
  CRAWL_SILENT,
  SNMP_IDENTIFIED,
  SWEEP_IGNORED,
  SWEEP_MANAGED,
  SWEEP_NEW,
  SWEEP_TELNET_NEW,
} from './recorded.fixture';
import {
  evidenceGroups,
  identity,
  leftOut,
  liveness,
  methodLabel,
  names,
  portsLabel,
  rttLabel,
  selectionPlan,
  standing,
  viaLabel,
} from './reading';

describe('where a find stands', () => {
  it('is new, in the inventory or ignored, as the engine re-read it', () => {
    expect(standing(SWEEP_NEW)).toBe('new');
    expect(standing(SWEEP_MANAGED)).toBe('managed');
    expect(standing(SWEEP_IGNORED)).toBe('ignored');
  });

  it('reads an ignored address that is also in the inventory as in the inventory, as the preview does', () => {
    // A recorded ignored find, given a device: the preview skips it as
    // "already in the inventory", so the table must say the same.
    const both = { ...SWEEP_IGNORED, device_id: 'g55k22bfsw6lthl7', device_name: '127.77.0.4' };
    expect(standing(both)).toBe('managed');
  });
});

describe('how a find is known to be there', () => {
  it('names the probe that proved it alive, with its round trip', () => {
    const live = liveness(SWEEP_NEW);
    expect(live).toMatchObject({ kind: 'answered', label: 'TCP 42937' });
    expect(live.kind === 'answered' && live.rttMs).toBe(SWEEP_NEW.rtt_ms);
    expect(live.detail).toBe('accepted a TCP connection on port 42937');
  });

  it('says a probed crawl candidate did not answer, in the engine’s words', () => {
    const live = liveness(CRAWL_SILENT);
    expect(live.kind).toBe('silent');
    expect(live.detail).toBe('did not answer any probe; `Campus/DS1` has it in its arp table');
  });

  it('never calls a managed crawl candidate silent: nothing was sent to it', () => {
    // `alive: false` on both records; only the evidence tells them apart.
    expect(CRAWL_MANAGED.alive).toBe(false);
    const live = liveness(CRAWL_MANAGED);
    expect(live.kind).toBe('not_probed');
    expect(live.label).toBe('Not probed');
    expect(live.detail).toContain('Already in the inventory as Campus/AS3');
    expect(live.detail).toContain('nothing was sent to it');
  });

  it('spells every `via` the engine uses', () => {
    expect(['icmp', 'tcp/22', 'arp', 'snmp', 'neighbor'].map(viaLabel)).toEqual([
      'Echo',
      'TCP 22',
      'ARP',
      'SNMP',
      'Neighbour table',
    ]);
    expect(viaLabel('udp/161')).toBe('udp/161');
  });
});

describe('what a find is', () => {
  it('is the profile the registry matched, and how', () => {
    const what = identity(SNMP_IDENTIFIED);
    expect(what).toMatchObject({ kind: 'profile', id: 'linux', name: 'Linux', method: 'snmp' });
    expect(what.kind === 'profile' && what.evidence).toContain('sysDescr: Linux lab-snmp-host');
    expect(methodLabel('snmp')).toBe('from SNMP');
    expect(methodLabel('banner')).toBe('from the SSH banner');
  });

  it('is not called unknown when nothing was asked of it', () => {
    // Already managed, never probed: no detect rule was given anything.
    expect(identity(CRAWL_MANAGED)).toEqual({ kind: 'not_asked' });
    // Probed and silent: asked, and nothing matched.
    expect(identity(CRAWL_SILENT)).toEqual({ kind: 'unknown' });
  });

  it('is unknown when nothing matched, whatever its open ports say', () => {
    // An SSH server answered on an open port, and still no type is claimed.
    expect(SWEEP_NEW.open_ports[0]?.banner).toMatch(/^SSH-2\.0-/);
    expect(identity(SWEEP_NEW)).toEqual({ kind: 'unknown' });
    expect(identity(SWEEP_TELNET_NEW)).toEqual({ kind: 'unknown' });
  });
});

describe('a round trip', () => {
  it('reads as people read one, never as no time at all', () => {
    expect(rttLabel(0.022)).toBe('<0.1 ms');
    expect(rttLabel(SWEEP_NEW.rtt_ms ?? Number.NaN)).toBe('0.1 ms');
    expect(rttLabel(9.94)).toBe('9.9 ms');
    expect(rttLabel(126.476)).toBe('126 ms');
  });
});

describe('the names of a find', () => {
  it('keeps its own name and its reverse-DNS name apart', () => {
    expect(names(SNMP_IDENTIFIED)).toEqual({ own: 'lab-snmp-host', dns: null });
    // Recorded with no SNMP and no DNS answer: neither name is made up from the other.
    expect(names(SWEEP_NEW)).toEqual({ own: null, dns: null });
  });
});

describe('open ports', () => {
  it('are listed by number with the service the number usually means', () => {
    expect(portsLabel(SWEEP_NEW.open_ports)).toBe('42937');
    expect(
      portsLabel([
        { port: 443, service: 'https', banner: null },
        { port: 22, service: 'ssh', banner: 'SSH-2.0-OpenSSH_9.6' },
      ]),
    ).toBe('22 ssh · 443 https');
  });
});

describe('the evidence of a find', () => {
  it('is grouped by field in the order the probes said it', () => {
    const groups = evidenceGroups(SWEEP_MANAGED.evidence);
    expect(groups.map((group) => group.field)).toEqual([
      'alive',
      'open_ports',
      'suggested.name',
      'suggested.transport',
      'device_id',
    ]);
    expect(groups.map((group) => group.label)).toEqual([
      'Answered',
      'Open ports',
      'Name it would get',
      'Transport it would get',
      'Inventory',
    ]);
    // Every line is kept: grouping drops nothing.
    expect(groups.flatMap((group) => group.lines)).toHaveLength(SWEEP_MANAGED.evidence.length);
  });
});

describe('a selection', () => {
  const rows = [SWEEP_MANAGED, SWEEP_TELNET_NEW, SWEEP_IGNORED];

  it('acts only on new finds and says what it leaves out', () => {
    const plan = selectionPlan(rows, new Set(rows.map((row) => row.address)));
    expect(plan).toEqual({ actionable: ['127.77.0.3'], managed: 1, ignored: 1 });
    expect(leftOut(plan)).toBe('Leaves out 1 already in the inventory and 1 ignored.');
  });

  it('counts only finds that are on screen', () => {
    const plan = selectionPlan([SWEEP_TELNET_NEW], new Set(['127.77.0.3', '127.77.0.2', '10.0.0.1']));
    expect(plan).toEqual({ actionable: ['127.77.0.3'], managed: 0, ignored: 0 });
    expect(leftOut(plan)).toBeNull();
  });
});
