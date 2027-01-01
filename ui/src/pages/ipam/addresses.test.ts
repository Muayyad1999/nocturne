import { describe, expect, it } from 'vitest';
import type {
  Address,
  Disagreement,
  Filled,
  NextAddresses,
  NextAddressSkipped,
  Observation,
  Taken,
} from '@/api/types/ipam';
import {
  addressHits,
  addressState,
  DEVICE_GONE,
  disagreementText,
  documentedText,
  gridCounts,
  gridScopeText,
  groupDisagreements,
  nextAddressSummary,
  planMarks,
  rangeText,
  seenText,
  sightingNote,
  skippedLines,
  STATE_WORDS,
  stateMeaning,
} from './addresses';

function observation(over: Partial<Observation> = {}): Observation {
  return {
    ip: '10.10.10.2',
    kind: 'interface',
    device_id: 'd-ds1',
    device: 'Campus/DS1',
    interface: 'Vlan10',
    scope: '',
    first_seen: 1_000,
    last_seen: 2_000,
    collected_at: 2_000,
    collector: 'cli',
    current: true,
    ...over,
  };
}

/** The shape `ipam.prefix.get` sends for an address nothing is known about. */
function address(over: Partial<Address> = {}): Address {
  return {
    ip: '10.10.10.4',
    scope: '',
    prefix_id: 'p1',
    status: 'free',
    hostname: null,
    description: null,
    device_id: null,
    interface: null,
    mac: null,
    vendor: null,
    source: 'manual',
    first_seen: null,
    last_seen: null,
    documented_at: null,
    tags: [],
    documented: false,
    observed: false,
    observations: [],
    disagreements: [],
    holders: [],
    taken: [],
    ...over,
  };
}

const shared: Taken = {
  why: 'hsrp',
  first: '10.10.10.1',
  last: '10.10.10.1',
  device_id: 'd-ds1',
  device: 'Campus/DS1',
  interface: 'Vlan10',
  group: '10',
  read_at: 2_000,
  says: 'the HSRP address of group 10 on Campus/DS1 (Vlan10)',
};

describe('the states of an address', () => {
  it('tells documented, seen, both and neither apart', () => {
    expect(addressState(address())).toBe('unknown');
    expect(addressState(address({ documented: true, status: 'active' }))).toBe('documented');
    expect(addressState(address({ observed: true, status: 'active' }))).toBe('observed');
    expect(addressState(address({ documented: true, observed: true, status: 'active' }))).toBe(
      'both',
    );
    // A conflict is louder than either half of the row.
    expect(addressState(address({ documented: true, observed: true, status: 'conflict' }))).toBe(
      'conflict',
    );
  });

  it('an address only a configuration speaks for is neither unknown nor in use', () => {
    const silent = address({ ip: '10.10.10.1', status: 'taken', taken: [shared] });
    expect(addressState(silent)).toBe('taken');
    expect(STATE_WORDS.taken.meaning).toContain('It is not free');
    // On an interface that is shut down it is in a table, and answers nobody.
    expect(addressState({ ...silent, observed: true })).toBe('taken');
    // Somebody wrote it down as well: that is what the plan is for.
    expect(addressState({ ...silent, documented: true, status: 'reserved' })).toBe('documented');
  });

  it('never calls an address with nothing known about it free', () => {
    const words = STATE_WORDS.unknown;
    expect(words.label).not.toMatch(/free|available/i);
    expect(words.meaning).toContain('not the same as knowing it is free');
  });

  it('counts every state, including the ones that are zero', () => {
    const counts = gridCounts([
      address(),
      address({ ip: '10.10.10.2', documented: true, observed: true, status: 'active' }),
      address({ ip: '10.10.10.3', observed: true, status: 'active' }),
      address({ ip: '10.10.10.9', documented: true, status: 'reserved' }),
      address({ ip: '10.10.10.150', documented: true, status: 'dhcp' }),
      address({ ip: '10.10.10.1', status: 'taken', taken: [shared] }),
    ]);
    expect(counts).toEqual({
      total: 6,
      both: 1,
      documented: 2,
      observed: 1,
      taken: 1,
      unknown: 1,
      conflict: 0,
      reserved: 1,
      dhcp: 1,
    });
    // An empty block still reports each state as a measured zero.
    expect(gridCounts([])).toEqual({
      total: 0,
      both: 0,
      documented: 0,
      observed: 0,
      taken: 0,
      unknown: 0,
      conflict: 0,
      reserved: 0,
      dhcp: 0,
    });
  });

  it('says whether the list is the whole block or only what is known', () => {
    const counts = gridCounts([address()]);
    expect(gridScopeText(true, counts)).toBe('Every address of the block: 1 rows');
    expect(gridScopeText(false, counts)).toBe('1 addresses with a record or a sighting');
  });
});

describe('a time that never happened is not an old time', () => {
  const now = 10_000_000;

  it('returns nothing for an address that was never seen, rather than 1970', () => {
    expect(seenText(address(), now)).toBeNull();
    expect(seenText(address({ observed: true, last_seen: now - 60_000 }), now)).toBe('1m ago');
  });

  it('returns nothing for an address with no record, rather than 1970', () => {
    expect(documentedText(address({ observed: true }), now)).toBeNull();
    // A record always carries the time it was written; a row that is only a
    // sighting carries null, and must not be read as the epoch.
    expect(documentedText(address({ documented: true, documented_at: null }), now)).toBeNull();
    expect(documentedText(address({ documented: true, documented_at: now - 3_600_000 }), now)).toBe(
      '1h ago',
    );
  });
});

describe('a disagreement shows both sides and the evidence', () => {
  const now = 2_000_000;

  it('names the two devices, and never shows an id for one that is gone', () => {
    const disagreement: Disagreement = {
      field: 'device',
      documented: 'd-as1',
      observed: 'd-ds1',
      documented_name: 'Campus/AS1',
      observed_name: 'Campus/DS1',
      device_id: 'd-ds1',
      device: 'Campus/DS1',
      interface: 'Vlan10',
      collected_at: now - 120_000,
    };
    expect(disagreementText(disagreement, now)).toEqual({
      field: 'device',
      documented: 'Campus/AS1',
      observed: 'Campus/DS1',
      evidence: 'Campus/DS1 (Vlan10), read 2m ago',
    });
    const { documented_name: _gone, ...orphan } = disagreement;
    expect(disagreementText(orphan, now).documented).toBe(DEVICE_GONE);
    expect(JSON.stringify(disagreementText(orphan, now))).not.toContain('d-as1');
  });

  it('leaves a MAC or an interface disagreement exactly as the backend wrote it', () => {
    const disagreement: Disagreement = {
      field: 'mac',
      documented: 'aa:bb:cc:dd:ee:ff',
      observed: '02:4e:43:d0:fd:40',
      device_id: 'd-ds1',
      device: 'Campus/DS1',
      interface: 'Vlan10',
      collected_at: now,
    };
    const text = disagreementText(disagreement, now);
    expect(text.documented).toBe('aa:bb:cc:dd:ee:ff');
    expect(text.observed).toBe('02:4e:43:d0:fd:40');
  });
});

describe('one contradiction, however many devices saw it', () => {
  const now = 2_000_000;

  function mac(device: string, at: number): Disagreement {
    return {
      field: 'mac',
      documented: 'aa:bb:cc:dd:ee:ff',
      observed: '02:4e:43:d0:fd:40',
      device_id: device,
      device,
      interface: 'Vlan10',
      collected_at: at,
    };
  }

  it('groups the same written-versus-seen pair and keeps every piece of evidence', () => {
    // The backend reports one row per *observation*, so three sightings of one
    // wrong MAC arrive as three identical disagreements.
    const grouped = groupDisagreements(
      [mac('DS1', now), mac('DS2', now - 60_000), mac('DS1', now)],
      now,
    );
    expect(grouped).toHaveLength(1);
    expect(grouped[0]?.documented).toBe('aa:bb:cc:dd:ee:ff');
    // The repeated sighting from DS1 at the same time is one line, not two.
    expect(grouped[0]?.evidence).toEqual([
      'DS1 (Vlan10), read just now',
      'DS2 (Vlan10), read 1m ago',
    ]);
  });

  it('keeps two different fields apart', () => {
    const device: Disagreement = {
      field: 'device',
      documented: 'd-as1',
      observed: 'd-ds1',
      documented_name: 'Campus/AS1',
      observed_name: 'Campus/DS1',
      device_id: 'd-ds1',
      device: 'Campus/DS1',
      interface: 'Vlan10',
      collected_at: now,
    };
    const grouped = groupDisagreements([mac('DS1', now), device], now);
    expect(grouped.map((entry) => entry.field)).toEqual(['mac', 'device']);
    expect(grouped[1]?.documented).toBe('Campus/AS1');
  });

  it('says the right thing about an address that is documented, seen and wrong', () => {
    const agreeing = address({ documented: true, observed: true, status: 'active' });
    expect(stateMeaning(agreeing)).toBe(STATE_WORDS.both.meaning);
    const disagreeing = address({
      documented: true,
      observed: true,
      status: 'active',
      disagreements: [mac('DS1', now)],
    });
    expect(stateMeaning(disagreeing)).toContain('but not as it was written');
    expect(stateMeaning(disagreeing)).not.toContain('where it should be');
  });
});

describe('the address hits of a search', () => {
  const inLab = (ip: string, over: Partial<Address> = {}) =>
    address({
      ip,
      scope: 'lab:x',
      documented: true,
      observed: true,
      status: 'active',
      hostname: 'gw-staff',
      prefix_id: 'lab-block',
      observations: [observation({ ip, scope: 'lab:x' })],
      ...over,
    });
  /** What `ipam.search` adds for a whole typed address: the real network, empty. */
  const typedInProduction = (ip: string) => address({ ip, prefix_id: null });

  it('drops the empty row the backend adds beside a real hit', () => {
    const hits = addressHits([inLab('10.10.10.2'), typedInProduction('10.10.10.2')]);
    expect(hits).toHaveLength(1);
    expect(hits[0]?.address.scope).toBe('lab:x');
    expect(hits[0]?.known).toBe(true);
  });

  it('keeps the empty row when nothing knows the address anywhere', () => {
    // "Nothing is known about this address" is the answer to that search.
    const hits = addressHits([typedInProduction('192.0.2.9')]);
    expect(hits).toHaveLength(1);
    expect(hits[0]?.known).toBe(false);
  });

  it('an address only a configuration speaks for is known', () => {
    const hits = addressHits([
      address({ ip: '10.10.10.1', scope: 'lab:x', status: 'taken', taken: [shared] }),
      typedInProduction('10.10.10.1'),
    ]);
    expect(hits.map((hit) => hit.address.scope)).toEqual(['lab:x']);
  });

  it('lists one address known in two namespaces as two hits', () => {
    const hits = addressHits([
      inLab('10.10.10.2'),
      address({
        ip: '10.10.10.2',
        documented: true,
        status: 'active',
        hostname: 'production gw',
        prefix_id: 'hq',
      }),
    ]);
    expect(hits.map((hit) => hit.address.scope).sort()).toEqual(['', 'lab:x']);
  });

  it('collapses the same address and namespace, keeping the row that knows something', () => {
    const hits = addressHits([
      address({ ip: '10.10.10.2', scope: 'lab:x', prefix_id: 'lab-block' }),
      inLab('10.10.10.2'),
    ]);
    expect(hits).toHaveLength(1);
    expect(hits[0]?.address.hostname).toBe('gw-staff');
  });

  it('leaves unrelated addresses alone', () => {
    const hits = addressHits([inLab('10.10.10.2'), typedInProduction('10.20.1.50')]);
    expect(hits.map((hit) => hit.address.ip)).toEqual(['10.10.10.2', '10.20.1.50']);
  });
});

describe('what is marked on the grid', () => {
  function typed<T>(value: T): Filled<T> {
    return { value, from: 'plan', read_from: [], differs: [] };
  }

  it('marks the documented gateway and the documented DHCP range, and nothing else', () => {
    const mark = planMarks({
      gateway: typed(['10.20.1.1']),
      range: typed([{ start: '10.20.1.100', end: '10.20.1.200' }]),
      within: [],
    });
    expect(mark('10.20.1.1')).toBe('gateway');
    expect(mark('10.20.1.100')).toBe('dhcp');
    expect(mark('10.20.1.150')).toBe('dhcp');
    expect(mark('10.20.1.200')).toBe('dhcp');
    expect(mark('10.20.1.201')).toBeNull();
    expect(mark('10.20.1.99')).toBeNull();
    expect(mark('10.20.1.2')).toBeNull();
  });

  it('marks what a server hands out in several runs, and not what it leaves out', () => {
    const mark = planMarks({
      gateway: null,
      range: typed([
        { start: '10.20.1.10', end: '10.20.1.19' },
        { start: '10.20.1.30', end: '10.20.1.39' },
      ]),
      within: [],
    });
    expect(mark('10.20.1.15')).toBe('dhcp');
    expect(mark('10.20.1.25')).toBeNull();
    expect(mark('10.20.1.30')).toBe('dhcp');
  });

  it('marks what is handed out in a network that has no block of its own', () => {
    const range = [{ start: '10.20.1.10', end: '10.20.1.19' }];
    const within = [{ cidr: '10.20.1.0/24', range, servers: [], fill: null }];
    const mark = planMarks({ gateway: null, range: null, within });
    expect(mark('10.20.1.15')).toBe('dhcp');
    expect(mark('10.20.1.25')).toBeNull();
  });

  it('marks nothing at all for a block of which neither is known', () => {
    expect(planMarks({ gateway: null, range: null, within: [] })('10.20.1.1')).toBeNull();
  });

  it('works on IPv6, where a range is not a string comparison', () => {
    const mark = planMarks({
      gateway: typed(['2001:db8::1']),
      range: typed([{ start: '2001:db8::10', end: '2001:db8::100' }]),
      within: [],
    });
    expect(mark('2001:db8::1')).toBe('gateway');
    // ::20 is above ::100 as text and below it as an address.
    expect(mark('2001:db8::20')).toBe('dhcp');
    expect(mark('2001:db8::101')).toBeNull();
  });
});

describe('a next-free answer', () => {
  const nothingSkipped: NextAddressSkipped = {
    network: 0,
    broadcast: 0,
    anycast: 0,
    gateway: 0,
    dhcp_range: 0,
    documented: 0,
    seen_on_an_interface: 0,
    seen_in_arp: 0,
    taken: 0,
    too_few_together: 0,
    asked_to_skip: 0,
  };

  function answer(over: Partial<NextAddresses> = {}): NextAddresses {
    return {
      prefix_id: 'p1',
      cidr: '10.10.10.0/24',
      addresses: ['10.10.10.4'],
      exhausted: false,
      skipped: nothingSkipped,
      taken: [],
      widest: null,
      not_read: [],
      handed_out: [],
      dhcp_not_read: [],
      basis: '16 sightings in this prefix',
      seen_until: null,
      ...over,
    };
  }

  it('lists only the exclusions that applied, so nothing reads as a reason when it is zero', () => {
    const skipped = {
      ...nothingSkipped,
      network: 1,
      broadcast: 1,
      seen_on_an_interface: 2,
      seen_in_arp: 1,
      taken: 4,
      too_few_together: 9,
    };
    expect(skippedLines(answer({ skipped })).map((line) => [line.label, line.count])).toEqual([
      ['network address', 1],
      ['broadcast address', 1],
      ['configured on an interface', 2],
      ['answered in ARP recently', 1],
      ['spoken for by a configuration', 4],
      ['too few of them side by side', 9],
    ]);
    expect(skippedLines(answer())).toEqual([]);
  });

  it('says when the block ran out instead of pretending the count was the ask', () => {
    expect(nextAddressSummary(answer({ addresses: ['a', 'b'] }))).toBe('2 addresses');
    expect(nextAddressSummary(answer({ addresses: ['a'], exhausted: true }))).toContain(
      'the block ran out',
    );
  });

  it('says how wide the widest gap is when ten side by side do not fit', () => {
    const text = nextAddressSummary(
      answer({
        addresses: [],
        exhausted: true,
        widest: { start: '10.10.10.4', end: '10.10.10.9', count: 6, count_text: '6' },
      }),
    );
    expect(text).toContain('10.10.10.4 – 10.10.10.9');
    expect(text).toContain('6 addresses');
  });

  it('an empty answer is a sentence, not "0 addresses"', () => {
    expect(nextAddressSummary(answer({ addresses: [], exhausted: true }))).toMatch(/^None\./);
  });

  it('a run of one is one address, not a range from it to itself', () => {
    expect(rangeText('10.0.0.1', '10.0.0.1')).toBe('10.0.0.1');
    expect(rangeText('10.0.0.1', '10.0.0.3')).toBe('10.0.0.1 – 10.0.0.3');
  });
});

describe('sightings', () => {
  it('says what makes a sighting count for less, the strongest reason first', () => {
    expect(sightingNote(observation())).toBeNull();
    expect(sightingNote(observation({ current: false }))).toBe('no longer in that table');
    expect(sightingNote(observation({ fixed: true }))).toBe('an entry that never ages');
    // A neighbour still holds the entry of an interface that was shut down:
    // the table is right about the past and wrong about now.
    expect(sightingNote(observation({ left_over: true }))).toBe(
      'from before the interface was shut down',
    );
    expect(sightingNote(observation({ kind: 'interface', admin_up: false, current: false }))).toBe(
      'the interface is shut down',
    );
  });

  it('keeps the kind of each sighting, because an interface outweighs an ARP entry', () => {
    const row = address({
      observed: true,
      status: 'active',
      observations: [observation(), observation({ kind: 'arp', device: 'Campus/DS2' })],
    });
    expect(row.observations.map((entry) => entry.kind)).toEqual(['interface', 'arp']);
  });
});
