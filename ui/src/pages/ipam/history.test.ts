import { describe, expect, it } from 'vitest';
import type { AddressHistory, Holder, Moment } from '@/api/types/ipam';
import {
  beforeText,
  cutText,
  endText,
  fromLocalInput,
  gapText,
  holdersBefore,
  holdersNow,
  holderTitle,
  keptText,
  makerText,
  momentWords,
  struckOffText,
  portWords,
  readByText,
  seenByText,
  spanText,
  stayText,
  toLocalInput,
  titledByMaker,
} from './history';

/** Noon of a day in December, by the clock of whoever runs the test. */
const NOON = new Date(2026, 11, 24, 12, 0, 0).getTime();
const MINUTE = 60_000;
const HOUR = 60 * MINUTE;
const DAY = 24 * HOUR;

function holder(over: Partial<Holder> = {}): Holder {
  return {
    mac: '00:11:22:33:44:55',
    vendor: null,
    private_mac: false,
    shared_by: null,
    name: null,
    name_from: null,
    device_id: null,
    kind: 'arp',
    first_seen: NOON - DAY,
    last_seen: NOON,
    until: null,
    current: true,
    seen_by: [],
    ...over,
  };
}

function moment(over: Partial<Moment> = {}): Moment {
  return {
    at: NOON,
    state: 'nobody_looking',
    holders: [],
    before: null,
    after: null,
    read_before: null,
    read_after: null,
    detail: '',
    ...over,
  };
}

function history(over: Partial<AddressHistory> = {}): AddressHistory {
  return {
    ip: '10.10.10.102',
    scope: '',
    lab: null,
    prefix_id: 'p1',
    cidr: '10.10.10.0/24',
    holders: [],
    total: 0,
    before: null,
    kept_since: NOON - 30 * DAY,
    keep_days: 400,
    private_kept_since: null,
    keep_private_days: 2,
    read_by: [],
    at: null,
    ...over,
  };
}

describe('from when until when', () => {
  it('somebody who is there has a beginning and no end', () => {
    const there = holder({ first_seen: NOON - 8 * HOUR, last_seen: NOON });
    expect(stayText(there)).toBe('since 2026-12-24 04:00:00');
    expect(endText(there, NOON + 3 * MINUTE)).toBe('there at the last reading, 3m ago');
  });

  it('somebody who is gone left between the last reading with them and the first without', () => {
    const gone = holder({
      first_seen: NOON - DAY,
      last_seen: NOON - 8 * HOUR,
      until: NOON - 7 * HOUR,
      current: false,
    });
    expect(stayText(gone)).toBe('2026-12-23 12:00:00 to 2026-12-24 04:00:00');
    expect(endText(gone, NOON)).toBe('gone at the reading of 2026-12-24 05:00:00');
  });

  it('"nobody has looked since" is not "gone"', () => {
    const last = holder({ current: false, until: null });
    expect(endText(last, NOON)).toBe('nobody has looked since');
  });

  it('seen once is a time, not a span from it to itself', () => {
    const once = holder({ first_seen: NOON, last_seen: NOON, until: NOON + HOUR, current: false });
    expect(stayText(once)).toBe('at 2026-12-24 12:00:00, in one reading');
  });

  it('writes the day once when it is the same day', () => {
    expect(spanText(NOON, NOON + 2 * HOUR)).toBe('2026-12-24 12:00:00 to 14:00:00');
    expect(spanText(NOON, NOON + DAY)).toBe('2026-12-24 12:00:00 to 2026-12-25 12:00:00');
  });
});

describe('where it is plugged in', () => {
  const port = {
    device_id: 'as1',
    device: 'AS1',
    interface: 'Fa0/2',
    vlan: 10,
    kind: 'access',
    seen_at: NOON,
  };

  it('says "plugged into" only of the port it is on', () => {
    expect(portWords(port)).toEqual({ before: 'plugged into', after: 'Fa0/2, VLAN 10' });
  });

  it('a port that leads to another switch is one it is somewhere behind', () => {
    const uplink = { ...port, interface: 'Gi0/1', vlan: undefined, kind: 'uplink' };
    expect(portWords(uplink)).toEqual({ before: 'somewhere behind', after: 'Gi0/1' });
  });
});

describe('who has it now', () => {
  const reader = holder({ mac: '02:00:00:00:00:02', name: 'Reader2' });
  const laptop = holder({ mac: '02:00:00:00:00:01', name: 'Staff-Laptop', current: false });

  it('names whoever the last reading showed, and the others are who had it', () => {
    const known = history({ holders: [reader, { ...laptop, until: NOON }] });
    expect(holdersNow(known, [])).toEqual({ holders: [reader], nobody: null });
    expect(holdersBefore(known).map((one) => one.name)).toEqual(['Staff-Laptop']);
  });

  it('in a dispute both are named, also the one the last reading did not show', () => {
    const known = history({ holders: [reader, { ...laptop, until: NOON }] });
    expect(holdersNow(known, [reader, laptop]).holders).toHaveLength(2);
  });

  it('nobody, nobody has looked since, and nobody ever looked are three answers', () => {
    const gone = history({ holders: [{ ...laptop, until: NOON }] });
    expect(holdersNow(gone, []).nobody).toBe('Nobody, at the last reading.');
    const unwatched = history({ holders: [{ ...laptop, until: null }] });
    expect(holdersNow(unwatched, []).nobody).toBe(
      'Nobody has looked since 2026-12-24 12:00:00. It was Staff-Laptop then.',
    );
    expect(holdersNow(history({ kept_since: null }), []).nobody).toContain('ever been read');
  });
});

describe('who it is', () => {
  it('goes by its name, then by its maker, and says when nobody knows', () => {
    expect(holderTitle(holder({ name: 'Reader2', vendor: 'Zebra' }))).toBe('Reader2');
    expect(holderTitle(holder({ vendor: 'Zebra' }))).toBe('A device by Zebra');
    expect(holderTitle(holder())).toBe('A device nobody has named');
    expect(holderTitle(holder({ shared_by: 'HSRP' }))).toBe('Shared by HSRP routers');
    expect(holderTitle(holder({ shared_by: 'cluster' }))).toBe('Shared by the machines of a cluster');
  });

  it('names the maker once: in the title, or beside the MAC', () => {
    expect(titledByMaker(holder({ vendor: 'Zebra' }))).toBe(true);
    expect(titledByMaker(holder({ name: 'Reader2', vendor: 'Zebra' }))).toBe(false);
    expect(titledByMaker(holder({ shared_by: 'HSRP', vendor: 'Cisco' }))).toBe(false);
    expect(titledByMaker(holder())).toBe(false);
  });

  it('a made-up MAC has no maker to look for', () => {
    expect(makerText(holder({ private_mac: true }), false)).toContain('as phones do');
    // In a lab every MAC is made up, and none of them is a phone's.
    expect(makerText(holder({ private_mac: true }), true)).toBe('made up by the lab');
    expect(makerText(holder(), false)).toBe('maker unknown');
    expect(makerText(holder({ shared_by: 'VRRP', private_mac: true }), false)).toContain('VRRP');
    expect(makerText(holder({ shared_by: 'cluster' }), false)).toBe('the MAC of a group');
  });

  it('tells a table that shows it from an interface that has it', () => {
    const seen = {
      device_id: 'd',
      device: 'DS1',
      interface: 'Vlan10',
      first_seen: NOON,
      last_seen: NOON,
      until: null,
      current: true,
    };
    expect(seenByText({ ...seen, kind: 'arp' })).toBe('in the table of DS1 (Vlan10)');
    expect(seenByText({ ...seen, kind: 'interface' })).toBe('configured on DS1 (Vlan10)');
    expect(seenByText({ ...seen, kind: 'arp', interface: '' })).toBe('in the table of DS1');
  });
});

describe('who had it at a moment', () => {
  it('has a title of its own for each of the five answers', () => {
    const titles = (['held', 'changing', 'nobody', 'nobody_looking', 'not_kept'] as const).map(
      (state) => momentWords(moment({ state })).title,
    );
    expect(new Set(titles).size).toBe(5);
    expect(momentWords(moment({ state: 'nobody' })).title).toBe('Nobody had it');
    expect(momentWords(moment({ state: 'nobody_looking' })).title).toBe('Nobody was looking then');
  });

  it('gives the readings on both sides of a gap, or the one there is', () => {
    expect(gapText(moment({ read_before: NOON - HOUR, read_after: NOON + HOUR }))).toBe(
      'Read at 2026-12-24 11:00:00 and then not until 2026-12-24 13:00:00.',
    );
    expect(gapText(moment({ read_before: NOON - HOUR }))).toContain('Last read before that');
    expect(gapText(moment({ read_after: NOON + HOUR }))).toContain('First read after that');
    expect(gapText(moment())).toBeNull();
  });

  it('reads the clock on the wall, and gives it back as it was typed', () => {
    const typed = fromLocalInput('2026-12-24T14:20');
    expect(typed).toBe(new Date(2026, 11, 24, 14, 20).getTime());
    expect(toLocalInput(typed ?? 0)).toBe('2026-12-24T14:20');
    // Half a date is not midnight of some day.
    expect(fromLocalInput('')).toBeNull();
    expect(fromLocalInput('2026-12')).not.toBe(NOON);
    expect(fromLocalInput('yesterday')).toBeNull();
  });
});

describe('the list', () => {
  it('says since when it is kept, and says nothing was read instead of "nobody"', () => {
    expect(keptText(history())).toBe('Kept since 2026-11-24, and for 400 days.');
    expect(keptText(history({ kept_since: null }))).toContain('has ever been read');
    // Nobody is missing from a list that is younger than that.
    expect(struckOffText(history())).toBeNull();
    expect(struckOffText(history({ private_kept_since: NOON - 31 * DAY }))).toBeNull();
    expect(struckOffText(history({ private_kept_since: NOON - 2 * DAY }))).toContain(
      'kept for 2 days',
    );
  });

  it('says that it is cut, and by how much', () => {
    expect(cutText(history({ holders: [holder()], total: 1 }))).toBeNull();
    expect(cutText(history({ holders: [holder(), holder()], total: 212 }))).toBe(
      'The newest 2 of 212 holders.',
    );
  });

  it('what an older version knew names nobody', () => {
    const text = beforeText({ from: NOON - DAY, to: NOON, device_id: 'd', device: 'DS1' });
    expect(text).toContain('in the table of DS1');
    expect(text).toContain('By whom was not kept');
  });

  it('names the routers whose tables would show it, and how often they were read', () => {
    const lines = readByText(
      history({
        read_by: [
          { device_id: 'd', device: 'DS1', first: NOON - DAY, last: NOON - 3 * MINUTE, readings: 212 },
        ],
      }),
      NOON,
    );
    expect(lines).toEqual(['DS1: read 212 times since 2026-12-23, last 3m ago']);
  });
});
