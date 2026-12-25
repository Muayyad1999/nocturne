/**
 * Reading a find must not say more than the find does. Every record here is
 * an answer recorded from a real engine (`recorded.fixture.ts`); the few
 * variations are a recorded record with one field changed, and say so.
 */

import { describe, expect, it } from 'vitest';
import type { Found } from '@/api/types/discovery';
import * as recorded from './recorded.fixture';
import {
  CRAWL_LAB_ONLY,
  CRAWL_MANAGED,
  CRAWL_REFUSED,
  CRAWL_SILENT,
  SNMP_IDENTIFIED,
  SNMP_ONLY,
  SWEEP_IGNORED,
  SWEEP_MANAGED,
  SWEEP_NEW,
  SWEEP_TELNET_NEW,
} from './recorded.fixture';
import {
  evidenceGroups,
  findKey,
  identity,
  leftOut,
  liveness,
  methodLabel,
  names,
  portsLabel,
  rttLabel,
  selectionPlan,
  sourceLabel,
  standing,
  viaLabel,
} from './reading';

describe('where a find stands', () => {
  it('is new, in the inventory, only in a lab or ignored, as the engine re-read it', () => {
    expect(standing(SWEEP_NEW)).toBe('new');
    expect(standing(SWEEP_MANAGED)).toBe('managed');
    expect(standing(CRAWL_LAB_ONLY)).toBe('lab');
    expect(standing(SWEEP_IGNORED)).toBe('ignored');
  });

  it('reads a lab’s own device as in the inventory, which it is', () => {
    expect(CRAWL_MANAGED.lab_id).not.toBeNull();
    expect(standing(CRAWL_MANAGED)).toBe('managed');
  });

  it('reads an address inside a lab as that, also when the ignore list has the address', () => {
    // The ignore list is about addresses on the real network; the preview
    // gives the lab as the reason first, so the table must too.
    expect(standing({ ...CRAWL_LAB_ONLY, ignored: true })).toBe('lab');
  });

  it('reads an ignored address that is also in the inventory as in the inventory, as the preview does', () => {
    // A recorded ignored find, given a device: the preview skips it as
    // "already in the inventory", so the table must say the same.
    const both = { ...SWEEP_IGNORED, device_id: 'g55k22bfsw6lthl7', device_name: '127.77.0.4' };
    expect(standing(both)).toBe('managed');
  });
});

describe('what tells two finds apart', () => {
  it('is the lab as well as the address', () => {
    const outside = { address: CRAWL_LAB_ONLY.address, lab_id: null };
    expect(findKey(CRAWL_LAB_ONLY)).not.toBe(findKey(outside));
    expect(findKey(outside)).toBe(CRAWL_LAB_ONLY.address);
  });
});

describe('how a find is known to be there', () => {
  it('names the probe that proved it alive, with its round trip', () => {
    const port = SWEEP_NEW.open_ports[0]?.port;
    const live = liveness(SWEEP_NEW);
    expect(live).toMatchObject({ kind: 'answered', label: `TCP ${port}` });
    expect(live.kind === 'answered' && live.rttMs).toBe(SWEEP_NEW.rtt_ms);
    expect(live.detail).toBe(`accepted a TCP connection on port ${port}`);
  });

  it('says a probed crawl candidate did not answer, in the engine’s words', () => {
    const live = liveness(CRAWL_SILENT);
    expect(live.kind).toBe('silent');
    expect(live.detail).toBe('did not answer any probe; `SW1` has it in its cdp table');
  });

  it('says an agent answered when nothing else did', () => {
    const live = liveness(SNMP_ONLY);
    expect(live).toMatchObject({ kind: 'answered', label: 'SNMP', rttMs: null });
    expect(live.detail).toMatch(/^answered SNMP; no echo request was sent/);
  });

  it('never calls a find silent that nothing was sent to, and says why it was not, in the engine’s words', () => {
    // `alive: false` on all of them, as on the silent one; only the evidence
    // tells them apart.
    const reasons: [Found, RegExp][] = [
      [CRAWL_MANAGED, /is a simulated device, so .* exists only inside its lab/],
      [CRAWL_LAB_ONLY, /is a simulated device, so .* exists only inside its lab/],
      [CRAWL_REFUSED, /is a public address, and Settings → Discovery does not allow/],
    ];
    for (const [found, why] of reasons) {
      expect(found.alive).toBe(false);
      const live = liveness(found);
      expect(live).toMatchObject({ kind: 'not_probed', label: 'Not probed' });
      expect(live.detail).toMatch(why);
      expect(live.detail).toContain('nothing was sent to it');
    }
  });

  it('says a device on the real network was not probed because it is managed already', () => {
    // The recorded managed find, as a crawl outside any lab reports one: the
    // engine writes no line for it, so the reason is put together here.
    const outside: Found = {
      ...CRAWL_MANAGED,
      lab_id: null,
      evidence: CRAWL_MANAGED.evidence.filter((line) => line.field !== 'lab_id'),
    };
    expect(liveness(outside)).toEqual({
      kind: 'not_probed',
      label: 'Not probed',
      detail: `Already in the inventory as ${CRAWL_MANAGED.device_name}; Campus/DS1 told us about it, so nothing was sent to it.`,
    });
  });

  it('does not repeat what an old crawl claimed about a lab address', () => {
    // Before lab addresses were kept off the real network, whatever answered
    // there was taken for the lab's device. The engine marks such a record
    // when it is read (`scan::refresh`), and says so on the lab line.
    const said = 'whatever it says answered was not the lab';
    const old: Found = {
      ...CRAWL_LAB_ONLY,
      alive: true,
      via: 'tcp/80',
      rtt_ms: 0.4,
      evidence: [
        { field: 'alive', source: 'tcp/80', detail: 'accepted a TCP connection on port 80' },
        { field: 'lab_id', source: 'lab', detail: said },
      ],
    };
    expect(liveness(old)).toEqual({ kind: 'answered', label: 'Not the lab', rttMs: null, detail: said });
    expect(standing(old)).toBe('lab');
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
    // Never probed: no detect rule was given anything.
    expect(identity(CRAWL_MANAGED)).toEqual({ kind: 'not_asked' });
    expect(identity(CRAWL_LAB_ONLY)).toEqual({ kind: 'not_asked' });
    expect(identity(CRAWL_REFUSED)).toEqual({ kind: 'not_asked' });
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
    expect(rttLabel(0.086)).toBe('0.1 ms');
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
    expect(portsLabel(SWEEP_NEW.open_ports)).toBe(String(SWEEP_NEW.open_ports[0]?.port));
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

  it('names what every recorded line rests on in words, and leaves no engine word as it is', () => {
    const finds = Object.values(recorded).filter(
      (value): value is Found => typeof value === 'object' && 'evidence' in value,
    );
    const lines = finds.flatMap((found) => found.evidence);
    expect(lines.length).toBeGreaterThan(20);
    for (const line of lines) {
      const label = sourceLabel(line.source);
      expect(label, line.source).not.toBe('');
      // `inventory`, `lab` and `settings` are words already; the rest are not.
      if (!['inventory', 'lab', 'settings'].includes(line.source)) {
        expect(label, line.source).not.toBe(line.source);
      }
    }
    expect(sourceLabel('tcp/22')).toBe('TCP 22');
    expect(sourceLabel('default')).toBe('not measured');
    expect(sourceLabel('user')).toBe('your choice');
    expect(sourceLabel('something-new')).toBe('something-new');
  });

  it('never cites a probe that was not sent', () => {
    // The consoles were swept without echo requests and without 22 or 23.
    for (const found of [SWEEP_NEW, SWEEP_TELNET_NEW]) {
      const sources = found.evidence.map((line) => line.source);
      expect(sources).not.toContain('icmp');
      expect(sources).toContain('address');
      expect(sources).toContain('default');
    }
  });
});

describe('a selection', () => {
  const rows = [SWEEP_MANAGED, SWEEP_TELNET_NEW, SWEEP_IGNORED];

  it('acts only on new finds and says what it leaves out', () => {
    const plan = selectionPlan(rows, new Set(rows.map(findKey)));
    expect(plan).toEqual({ actionable: ['127.77.0.3'], managed: 1, lab: 0, ignored: 1 });
    expect(leftOut(plan)).toBe('Leaves out 1 already in the inventory and 1 ignored.');
  });

  it('never acts on an address inside a lab, nor on its twin on the real network unless that is ticked', () => {
    const outside: Found = { ...SWEEP_TELNET_NEW, address: CRAWL_LAB_ONLY.address };
    const both = [outside, CRAWL_LAB_ONLY];
    const onlyLab = selectionPlan(both, new Set([findKey(CRAWL_LAB_ONLY)]));
    expect(onlyLab).toEqual({ actionable: [], managed: 0, lab: 1, ignored: 0 });
    expect(leftOut(onlyLab)).toBe('Leaves out 1 only in a lab.');
    const all = selectionPlan([...both, ...rows], new Set([...both, ...rows].map(findKey)));
    expect(all.actionable).toEqual([outside.address, '127.77.0.3']);
    expect(leftOut(all)).toBe('Leaves out 1 already in the inventory, 1 only in a lab and 1 ignored.');
  });

  it('counts only finds that are on screen', () => {
    const plan = selectionPlan([SWEEP_TELNET_NEW], new Set(['127.77.0.3', '127.77.0.2', '10.0.0.1']));
    expect(plan).toEqual({ actionable: ['127.77.0.3'], managed: 0, lab: 0, ignored: 0 });
    expect(leftOut(plan)).toBeNull();
  });
});
