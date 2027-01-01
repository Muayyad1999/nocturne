import { describe, expect, it } from 'vitest';
import type { LabName, PrefixRow } from '@/api/types/ipam';
import {
  ancestorsOf,
  claimedText,
  contentsText,
  descendantsOf,
  goneText,
  groupPrefixes,
  isMeantToBeFull,
  labNamesOf,
  recordState,
  scopeOfSite,
  seenOn,
  siteLabel,
  sitesOf,
  utilisation,
  visibleRows,
} from './tree';

function prefix(over: Partial<PrefixRow> = {}): PrefixRow {
  return {
    id: over.cidr ?? 'p1',
    cidr: '10.0.0.0/24',
    name: '',
    description: '',
    tags: [],
    source: 'manual',
    discovered_from: [],
    created_at: 1_000,
    updated_at: 1_000,
    parent_id: null,
    depth: 0,
    children: 0,
    usable: 254,
    usable_text: '254',
    used: 0,
    reserved: 0,
    taken: 0,
    free: 254,
    util_pct: 0,
    util_known: true,
    documented: 0,
    observed: 0,
    child_coverage_pct: 0,
    devices: [],
    lab: null,
    ...over,
  };
}

const lab = (id: string, name: string | null, gone = false): LabName => ({ id, name, gone });
const names = (...labs: LabName[]) => new Map(labs.map((entry) => [entry.id, entry]));

describe('scopes', () => {
  it('reads a lab site as a namespace of its own, called by the name of the lab', () => {
    expect(scopeOfSite('lab:abc123', names(lab('abc123', 'Campus')))).toEqual({
      id: 'abc123',
      kind: 'lab',
      labId: 'abc123',
      label: 'Lab: Campus',
      gone: false,
    });
    expect(scopeOfSite('HQ').kind).toBe('production');
    expect(scopeOfSite(undefined).kind).toBe('production');
  });

  it('never shows the id of a lab, whatever is known about it', () => {
    const known = names(lab('x3yf9q', 'Branch', true), lab('k2m4aa', null, true), lab('p7', null));
    for (const id of ['x3yf9q', 'k2m4aa', 'p7', 'nobody-knows']) {
      expect(scopeOfSite(`lab:${id}`, known).label).not.toContain(id);
      expect(siteLabel(`lab:${id}`, known)).not.toContain(id);
      expect(siteLabel(`lab:${id}`)).not.toContain(id);
    }
    expect(scopeOfSite('lab:x3yf9q', known).label).toBe('Lab: Branch (deleted)');
    expect(scopeOfSite('lab:k2m4aa', known).label).toBe('A lab that was deleted');
  });

  it('does not call the real network documented, because half of it may not be', () => {
    expect(scopeOfSite('HQ').label).not.toMatch(/document/i);
  });

  it('shows a plain site as itself and no site as nothing at all', () => {
    expect(siteLabel('HQ')).toBe('HQ');
    expect(siteLabel(undefined)).toBeNull();
    expect(siteLabel('')).toBeNull();
    expect(siteLabel('lab:x', names(lab('x', 'Bench')))).toBe('Lab: Bench');
  });

  it('lists the sites in the answer, with lab roots named', () => {
    const rows = [
      prefix({ id: 'a', site: 'HQ' }),
      prefix({ id: 'b', site: 'HQ' }),
      prefix({ id: 'c', site: 'lab:x', lab: lab('x', 'Bench') }),
      prefix({ id: 'd' }),
    ];
    expect(sitesOf(rows)).toEqual([
      { value: 'HQ', label: 'HQ' },
      { value: 'lab:x', label: 'Lab: Bench' },
    ]);
  });

  it('takes the name of a living lab from the lab, and of a deleted one from its rows', () => {
    const known = labNamesOf(
      [{ id: 'live', name: 'Renamed today' }],
      [
        prefix({ lab: lab('live', 'Old name') }),
        prefix({ lab: lab('gone', 'Branch', true) }),
        prefix(),
      ],
    );
    expect(known.get('live')).toEqual(lab('live', 'Renamed today'));
    expect(known.get('gone')).toEqual(lab('gone', 'Branch', true));
    expect(known.size).toBe(2);
  });
});

describe('the containment tree', () => {
  it('keeps a lab’s blocks in a root of their own, production first', () => {
    const groups = groupPrefixes([
      prefix({ id: 'lab1', cidr: '10.10.10.0/24', site: 'lab:x', source: 'discovered' }),
      prefix({ id: 'hq', cidr: '10.20.0.0/16', site: 'HQ' }),
      prefix({ id: 'hq-child', cidr: '10.20.1.0/24', site: 'HQ', parent_id: 'hq', depth: 1 }),
    ]);
    expect(groups.map((group) => group.scope.kind)).toEqual(['production', 'lab']);
    expect(groups[0]?.roots.map((root) => root.row.id)).toEqual(['hq']);
    expect(groups[0]?.roots[0]?.children.map((child) => child.row.id)).toEqual(['hq-child']);
    expect(groups[0]?.total).toBe(2);
    expect(groups[0]?.discovered).toBe(0);
    expect(groups[1]?.total).toBe(1);
    expect(groups[1]?.discovered).toBe(1);
  });

  it('shows a prefix whose parent was filtered out as a root rather than dropping it', () => {
    // `ipam.prefixes {flat: true}` answers with matches only, so a child can
    // arrive without its parent. Losing it would hide a block that exists.
    const groups = groupPrefixes([
      prefix({ id: 'child', cidr: '10.20.1.0/24', site: 'HQ', parent_id: 'absent', depth: 1 }),
    ]);
    expect(groups[0]?.roots.map((root) => root.row.id)).toEqual(['child']);
    expect(visibleRows(groups[0]!, new Set())[0]?.depth).toBe(0);
  });

  it('draws nothing under a collapsed prefix, and counts the children it has', () => {
    const groups = groupPrefixes([
      prefix({ id: 'root', cidr: '10.0.0.0/8' }),
      prefix({ id: 'mid', cidr: '10.1.0.0/16', parent_id: 'root', depth: 1 }),
      prefix({ id: 'leaf', cidr: '10.1.1.0/24', parent_id: 'mid', depth: 2 }),
    ]);
    const group = groups[0]!;
    expect(visibleRows(group, new Set()).map((entry) => [entry.row.id, entry.depth])).toEqual([
      ['root', 0],
      ['mid', 1],
      ['leaf', 2],
    ]);
    expect(visibleRows(group, new Set(['mid'])).map((entry) => entry.row.id)).toEqual([
      'root',
      'mid',
    ]);
    expect(visibleRows(group, new Set())[0]?.children).toBe(1);
    expect(descendantsOf(group, 'root')).toEqual(['mid', 'leaf']);
    expect(descendantsOf(group, 'leaf')).toEqual([]);
  });

  it('knows which branches to open so that a block can be seen', () => {
    const rows = [
      prefix({ id: 'a', cidr: '10.0.0.0/8' }),
      prefix({ id: 'b', cidr: '10.1.0.0/16', parent_id: 'a' }),
      prefix({ id: 'c', cidr: '10.1.2.0/24', parent_id: 'b' }),
      prefix({ id: 'd', cidr: '10.9.0.0/16', parent_id: 'not in this answer' }),
    ];
    expect(ancestorsOf(rows, 'c')).toEqual(['b', 'a']);
    expect(ancestorsOf(rows, 'a')).toEqual([]);
    expect(ancestorsOf(rows, 'gone')).toEqual([]);
  });

  it('puts what is left of a deleted lab after the labs that are there', () => {
    const groups = groupPrefixes([
      prefix({ id: 'a', site: 'lab:a', lab: lab('a', 'Alpha', true) }),
      prefix({ id: 'z', site: 'lab:z', lab: lab('z', 'Zulu') }),
      prefix({ id: 'hq', site: 'HQ' }),
    ]);
    expect(groups.map((group) => group.scope.label)).toEqual([
      'Your network',
      'Lab: Zulu',
      'Lab: Alpha (deleted)',
    ]);
  });

  it('has no groups at all for an empty answer, rather than an empty production root', () => {
    expect(groupPrefixes([])).toEqual([]);
  });
});

describe('utilisation', () => {
  it('reports a measured zero as a zero', () => {
    const reading = utilisation(prefix({ used: 0, free: 254, util_pct: 0 }));
    expect(reading).toMatchObject({ known: true, pct: 0, claimed: 0, free: 254, tone: 'idle' });
  });

  it('refuses to turn an unknowable percentage into 0 %', () => {
    const reading = utilisation(
      prefix({
        cidr: '2001:db8::/64',
        util_known: false,
        // What the backend sends for a /64: `usable` has already lost
        // precision as a JSON number, `usable_text` has not.
        usable: 18_446_744_073_709_551_615,
        usable_text: '18446744073709551615',
        util_pct: 0,
        used: 3,
      }),
    );
    expect(reading.known).toBe(false);
    expect(reading).not.toHaveProperty('pct');
    expect(reading).toMatchObject({ usableText: '18446744073709551615', used: 3 });
  });

  it('calls a full block full and a busy block busy', () => {
    // The tone only exists where a percentage does, which is the point of the
    // two shapes: reading it has to go through the `known` branch.
    const toneOf = (row: PrefixRow) => {
      const reading = utilisation(row);
      return reading.known ? reading.tone : null;
    };
    expect(toneOf(prefix({ used: 254, util_pct: 100, free: 0 }))).toBe('crit');
    expect(toneOf(prefix({ used: 200, util_pct: 78.7 }))).toBe('warn');
    expect(toneOf(prefix({ used: 7, util_pct: 2.8 }))).toBe('ok');
    expect(toneOf(prefix({ util_known: false, usable_text: '18446744073709551615' }))).toBeNull();
  });

  it('a link between two routers and a loopback are meant to be full, and are not red', () => {
    const full = (cidr: string) => {
      const reading = utilisation(prefix({ cidr, used: 2, util_pct: 100, free: 0 }));
      return reading.known ? [reading.tone, reading.meantFull] : null;
    };
    for (const cidr of ['10.0.0.0/30', '10.0.0.0/31', '10.255.0.1/32', '2001:db8::/127']) {
      expect(full(cidr)).toEqual(['idle', true]);
      expect(isMeantToBeFull(cidr)).toBe(true);
    }
    // Five to eight addresses is a small office with a printer too many.
    expect(full('10.0.0.0/29')).toEqual(['crit', false]);
    expect(full('2001:db8::/120')).toEqual(['crit', false]);
  });

  it('gives the count that the percentage is made of', () => {
    expect(claimedText(prefix({ used: 5, reserved: 1, taken: 2 }))).toBe(
      'in use or spoken for — 8 of 254 usable addresses',
    );
    // Reserved and never seen: not in use, and not nothing either.
    expect(claimedText(prefix({ used: 0, reserved: 1 }))).toBe(
      'in use or spoken for — 1 of 254 usable addresses',
    );
    expect(claimedText(prefix({ used: 5 }))).toBe('in use — 5 of 254 usable addresses');
  });

  it('counts what is documented and what was seen as two different numbers', () => {
    expect(contentsText(prefix({ documented: 0, observed: 7 }))).toBe(
      '0 documented · 7 seen on the network',
    );
    expect(contentsText(prefix({ documented: 2, observed: 0, reserved: 1 }))).toBe(
      '2 documented · 0 seen on the network · 1 reserved',
    );
    expect(contentsText(prefix({ documented: 2, observed: 5, taken: 3 }))).toBe(
      '2 documented · 5 seen on the network · 3 spoken for without answering',
    );
  });
});

describe('a block of a lab that is gone', () => {
  it('says whose it was, and why it is still here', () => {
    const lab: LabName = { id: 'x3yf9q', name: 'Branch', gone: true };
    expect(goneText(prefix({ site: 'lab:x3yf9q', lab }))).toBe(
      'The lab Branch is deleted, and its devices with it. This block is still here because somebody wrote it down; nothing will answer in it again.',
    );
    // Nothing that is left knows its name: then without one, and never its id.
    const nameless = goneText(prefix({ site: 'lab:x3yf9q', lab: { ...lab, name: null } }));
    expect(nameless).toMatch(/^The lab it belonged to is deleted/);
    expect(goneText(prefix({ site: 'lab:x3yf9q', lab: { ...lab, gone: false } }))).toBeNull();
    expect(goneText(prefix({ site: 'HQ' }))).toBeNull();
  });
});

describe('a record and a discovery are not the same thing', () => {
  it('says which one a block is, and what that claims', () => {
    expect(recordState(prefix({ source: 'manual' })).kind).toBe('documented');
    const discovered = recordState(prefix({ source: 'discovered' }));
    expect(discovered.kind).toBe('discovered');
    expect(discovered.meaning).toContain('Nobody has documented it');
  });

  it('names the interfaces a discovered block was inferred from, and caps the list', () => {
    const sighting = (device: string, iface: string) => ({
      device_id: device,
      device,
      interface: iface,
      cidr: '10.0.0.1/30',
      collected_at: 5,
    });
    expect(
      seenOn(
        prefix({
          source: 'discovered',
          discovered_from: [sighting('DS1', 'Gi1/0/1'), sighting('EDGE', 'Gi0/1')],
        }),
      ),
    ).toBe('Seen on DS1 (Gi1/0/1), EDGE (Gi0/1)');
    expect(
      seenOn(
        prefix({
          source: 'discovered',
          discovered_from: [
            sighting('a', 'Gi0'),
            sighting('b', 'Gi1'),
            sighting('c', 'Gi2'),
            sighting('d', 'Gi3'),
          ],
        }),
      ),
    ).toContain('and 1 more');
    // Nothing to show is null, never "Seen on".
    expect(seenOn(prefix())).toBeNull();
  });
});
