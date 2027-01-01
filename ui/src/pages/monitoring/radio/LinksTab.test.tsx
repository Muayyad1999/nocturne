// @vitest-environment happy-dom
/**
 * Monitoring → Radio links: what a row says, what stands beside the rows, and
 * what a list with nothing in it tells a person to do.
 */

import { act } from 'react';
import { Route, Routes, useSearchParams } from 'react-router';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { LinkSummary } from '@/api/types/radio';
import { notifications, useToasts } from '@/design/Toast';
import { evaluation, link, manyLinks, NOW, Refusal, type RadioWorld } from '../../../../tests/support/radio';
import { emit, newWorld } from '../../../../tests/support/radioClient';
import { control, controls, field, fill, later, mount, press, rowsOf, text, unmount, where } from '../../../../tests/support/radioScreen';
import { RadioLinkPage, RadioTab } from '.';
import { UNVERIFIED } from './words';

vi.mock('@/api/client', async () => (await import('../../../../tests/support/radioClient')).client);
// A link's own page is only passed through here, and its charts need a canvas.
vi.mock('../MetricChart', () => ({ MetricChart: () => null }));

let world: RadioWorld;

beforeEach(() => {
  world = newWorld();
});
afterEach(() => {
  unmount();
  notifications.clear();
});

const open = (search = '') => mount(<RadioTab />, `/monitoring/radio${search}`);
/** The list and a link's own page in one place, as Monitoring has them. */
function Monitoring() {
  const [search, setSearch] = useSearchParams();
  const id = search.get('link');
  return id ? <RadioLinkPage id={id} onBack={() => setSearch({})} /> : <RadioTab />;
}
const names = () => rowsOf('Radio links').map((cells) => (cells[0] ?? '').split('Controls')[0]);

function row(name: string): string[] {
  const found = rowsOf('Radio links').find((cells) => cells[0]?.startsWith(name));
  if (!found) throw new Error(`there is no row ${name}`);
  return found;
}

/** Changes what the list is told of one link. */
function told(id: string, over: Partial<LinkSummary>): void {
  Object.assign(world.find(id).summary, over);
}

describe('a row of the list', () => {
  it('has both ends, how each is reached, the channel, and every figure at the two of them', async () => {
    await open();
    const [name, state, ends, channel, signal, snr, quality, moved] = row('TOWER-A – TOWER-B');
    expect(name).toMatch(/Controls both ends$/);
    expect(state).toContain('5795/40, a trial');
    expect(ends).toBe('Master: TOWER-A wlan1 · directlySlave: TOWER-B wlan1 · through its own link');
    expect(channel).toContain('5755/40');
    expect(signal).toMatch(/58\sdBm.*61\sdBm/);
    expect(snr).toMatch(/44\sdB.*41\sdB/);
    expect(quality).toBe('91%84%');
    expect(moved).toMatch(/^13h ago/);
  });

  it('never has a recommendation without what it is worth, in the same cell', async () => {
    await open();
    expect(row('TOWER-A – TOWER-B')[1]).toMatch(/one end, assumptions, unchecked, 8h ago$/);
    const said = [...document.querySelectorAll('[title]')].map((element) => element.getAttribute('title') ?? '');
    expect(said).toContain(
      'A trial of 5795/40, with an expected gain of +22% of the link’s need, or of its top rate where that is not known. Computed from one end only. It rests on assumptions. It was computed from reads that have not been checked against a real device. Evaluated 8h ago.',
    );
  });

  it('says whom a recommendation is for where Nocturne cannot write the master', async () => {
    told('rl-tower', { control: 'slave_only' });
    await open();
    const said = [...document.querySelectorAll('[data-row="rl-tower"] [title]')].map((element) => element.getAttribute('title') ?? '');
    expect(said).toContain('A better channel was found, for whoever controls the master to set.');
    expect(said.join(' ')).toContain('It is for whoever controls the master: Nocturne cannot write that radio.');
    expect(said.join(' ')).not.toContain('until you approve a plan');
  });

  it('says why nothing is done with a link that is held', async () => {
    await open();
    expect(row('MAST-2 – SCHOOL-ROOF')[1]).toContain('MAST-2 chooses its own channel, so Nocturne watches this link');
  });

  it('says that a link is seen from one end, and what the other is, as far as anybody knows', async () => {
    await open();
    const [name, , ends, , signal, , quality] = row('GATE-N wlan1 – barn-cpe');
    expect(name).toContain('Controls the master · one end seen');
    expect(ends).toContain('Slave: barn-cpe · not found in the inventory');
    // Its signal is known, because the master is told of it; its quality is not.
    expect(signal).toMatch(/58\sdBm.*60\sdBm/);
    expect(quality).toBe('91%—');
  });

  it('says of figures that are old how old they are, in words and at the figure', async () => {
    await open();
    // SCHOOL-ROOF was last read five hours ago; its figures are of then.
    expect(row('MAST-2 – SCHOOL-ROOF')[2]).toBe('Master: MAST-2 wlan1 · across another linkSlave: SCHOOL-ROOF wlan1 · last read 5h ago');
    const cells = [...document.querySelectorAll('[data-row="rl-school"] [title^="At the "]')].map((cell) => cell.getAttribute('title'));
    expect(cells).toEqual(['At the master', 'At the slave, read 5h ago', 'At the master', 'At the slave, read 5h ago', 'At the master', 'At the slave, read 5h ago']);
  });

  it('has only the frequency where no width was read, and says so', async () => {
    told('rl-barn', { channel: null, frequency_mhz: 5500 });
    told('rl-depot', { channel: null, frequency_mhz: null });
    await open();
    expect(row('GATE-N wlan1 – barn-cpe')[3]).toMatch(/^5500\sMHz.*width not read$/);
    expect(row('HQ-ROOF wlan1 – DEPOT wlan1')[3]).toBe('—');
  });

  it('does not call the read that found a link a move', async () => {
    await open();
    expect(row('GATE-N wlan1 – barn-cpe')[7]).toBe('None seensince 12d ago');
    expect(row('lab-w1 – lab-w2')[7]).toBe('Nonerecorded');
  });

  it('opens its link and keeps the filters it was opened from', async () => {
    await open('?state=held');
    await press('MAST-2 – SCHOOL-ROOF');
    expect(where()).toBe('/monitoring/radio?state=held&link=rl-school');
  });
});

describe('a backend whose rows do not carry the last move', () => {
  beforeEach(() => {
    for (const { summary } of world.links) delete summary.last_move;
  });

  it('is asked for it, one move for each row', async () => {
    await open();
    expect(world.asked('radio.history')).toHaveLength(world.links.length);
    expect(new Set(world.asked('radio.history').map((params) => params['limit']))).toEqual(new Set([1]));
    expect(row('TOWER-A – TOWER-B')[7]).toMatch(/^13h ago/);
  });

  it('leaves the others alone when one link has moved', async () => {
    await open();
    const before = world.calls.length;
    emit('radio.moved', { link_id: 'rl-barn' });
    await later(100);
    expect(world.calls.slice(before).filter((call) => call.method === 'radio.history').map((call) => call.params['link_id'])).toEqual(['rl-barn']);
  });

  it('is not said to have no move when it could not be asked', async () => {
    world.overrides['radio.history'] = () => {
      throw new Refusal('internal', 'the store is busy');
    };
    await open();
    expect(row('TOWER-A – TOWER-B')[7]).toBe('Not read');
  });
});

describe('a read that was never checked against a real device', () => {
  const marked = () => rowsOf('Radio links').filter((cells) => cells[3]?.includes('unchecked')).map((cells) => cells[0]);

  it('is said once above the list when it concerns every link in it', async () => {
    world.links = [world.find('rl-tower'), world.find('rl-barn')];
    await open();
    expect(text()).toContain(UNVERIFIED);
    expect(marked()).toEqual([]);
  });

  it('is marked where only some links are concerned', async () => {
    await open();
    expect(text()).toContain('It concerns the links marked unchecked.');
    // The depot is not, and the lab link never was: its radios are simulated.
    expect(marked()).toHaveLength(3);
    expect(marked().some((name) => name?.startsWith('HQ-ROOF'))).toBe(false);
  });

  it('is not said of a list it does not concern', async () => {
    world.links = [world.find('rl-depot'), world.find('rl-lab')];
    await open();
    expect(text()).not.toContain(UNVERIFIED);
  });
});

describe('the filters', () => {
  it('are asked of the backend, and are in the address so that Back finds them', async () => {
    await open();
    await fill('State', 'held');
    expect(where()).toBe('/monitoring/radio?state=held');
    expect(world.asked('radio.links').at(-1)).toMatchObject({ state: 'held' });
    expect(names()).toEqual(['MAST-2 – SCHOOL-ROOF']);
    expect(text()).toContain('1 of 5 links');
  });

  it('are taken from an address that was opened, except what is no filter', async () => {
    await open('?control=master_only&state=broken&site=gate%20north');
    expect(world.asked('radio.links').at(-1)).toEqual({ control: 'master_only', site: 'gate north', limit: 500 });
    expect(names()).toEqual(['GATE-N wlan1 – barn-cpe']);
  });

  it('keep a site in sight that no device has any more: it is why the list is empty', async () => {
    await open('?site=old%20depot');
    expect(field('Site').value).toBe('old depot');
    expect(text()).toContain('No link matches');
    await press('Show every link');
    expect(where()).toBe('/monitoring/radio');
    expect(names()).toHaveLength(5);
  });

  it('find a link by a radio’s address and by the name only the other end knows', async () => {
    await open();
    await fill('Search radio links', '48:8F:5A:00:00:04');
    expect(names()).toEqual(['GATE-N wlan1 – barn-cpe']);
    await fill('Search radio links', 'school');
    expect(names()).toEqual(['MAST-2 – SCHOOL-ROOF']);
    expect(text()).toContain('1 of 5 links');
  });

  it('say how many links are in each state that wants a person', async () => {
    await open();
    const options = [...(field('State') as HTMLSelectElement).options].map((option) => option.textContent);
    expect(options).toContain('Held (1)');
    expect(options).toContain('Settled');
  });
});

describe('what stands beside the links', () => {
  it('is the masters with several peers, which are no links', async () => {
    await open();
    expect(rowsOf('Masters with several peers')).toEqual([
      ['SECTOR-1', 'wlan2', '23'],
      ['GATE-N', 'wlan2', '4'],
    ]);
  });

  it('is every device whose radios could not be read, each with its own reason', async () => {
    await open();
    const rows = rowsOf('Devices whose radios were not read').map((cells) => cells.slice(0, 3).join(' | '));
    expect(rows).toEqual([
      'SCHOOL-ROOF | The read failed | The session to SCHOOL-ROOF timed out after 10 s.',
      'lab-w1 | Not read: held by a radio change | —',
      'lab-w2 | Not read: held by a radio change | —',
      'FAR-HILL | Not read yet | —',
    ]);
    expect(text()).toContain('1 is of a type whose radios are not collected');
  });

  it('is what the feature worked out and cannot do by itself: a planned move back waits for a person', async () => {
    world.status = {
      ...world.status,
      planned: [{ link_id: 'rl-tower', change_id: 'ch-9', what: 'move TOWER-A back to 5795/40', why: 'the link did worse than before the move' }],
      refused: [{ link_id: 'rl-depot', what: 'move HQ-ROOF back to 5190/40', why: 'its list does not allow that channel now', what_to_do: 'choose another channel by hand' }],
    };
    await open();
    expect(text()).toContain('Planned, and waiting for you: move TOWER-A back to 5795/40');
    expect(control('Open the plan').getAttribute('href')).toBe('/changes/ch-9');
    expect(text()).toContain('Could not be planned: move HQ-ROOF back to 5190/40');
    expect(text()).toContain('Choose another channel by hand.');
  });

  it('is not silently nothing when it could not be asked: a move back may be waiting', async () => {
    world.overrides['radio.status'] = () => {
      throw new Refusal('internal', 'the store is busy');
    };
    await open();
    expect(names()).toHaveLength(5);
    expect(text()).toContain('Whether a move back was planned, and waits for you in Changes, could not be read (the store is busy).');
    delete world.overrides['radio.status'];
    world.status = { ...world.status, planned: [{ link_id: 'rl-tower', change_id: 'ch-9', what: 'move TOWER-A back to 5795/40', why: 'the link did worse' }] };
    await press('Try again');
    expect(text()).not.toContain('could not be read (the store');
    expect(control('Open the plan')).toBeDefined();
  });
});

describe('a radio that is no end of a link', () => {
  const lone = '[aria-label="Radios that are no end of a link"]';
  const offers = (interfaceName: string) => {
    const row = [...document.querySelectorAll(`${lone} tbody tr`)].find((entry) => text(entry).includes(interfaceName));
    if (!row) throw new Error(`no row of ${interfaceName}`);
    return controls('Row actions', row);
  };

  it('is there with its reason, and can be paired from its own row', async () => {
    await open();
    expect(rowsOf('Radios that are no end of a link').map((cells) => cells[3])).toContain(
      'One station, and nothing says that this access point serves only one: save the link by hand if guard-hut (4c:5e:0c:00:07:01) is its other end.',
    );
    await act(async () => offers('DEPOT')[0]?.click());
    await later();
    await press('Pair by hand…', document.querySelector('[role="menu"]')!);
    expect(text()).toContain('The other end is connected to guard-hut');
    // One that is neither a master nor a slave is no end of anything.
    expect(offers('HQ-ROOF')).toEqual([]);
  });

  it('is in sight from the start when there is no link to look at, and folded away below links', async () => {
    const shown = () => !document.querySelector(lone)?.closest('[hidden]');
    await open();
    expect(shown()).toBe(false);
    unmount();
    world.links = [];
    await open();
    expect(shown()).toBe(true);
  });

  it('stays chosen in the form where the monitor’s list of that device lacks it', async () => {
    world.lone = [{ ...world.lone[0]!, interface: 'wlan9' }];
    await open();
    await act(async () => offers('DEPOT')[0]?.click());
    await later();
    await press('Pair by hand…', document.querySelector('[role="menu"]')!);
    // What is in sight is what would be saved.
    const shown = [...document.querySelectorAll<HTMLSelectElement>('[role="dialog"] select')].map((entry) => entry.selectedOptions[0]?.textContent);
    expect(shown).toContain('wlan2');
  });

  it('offers nothing in a build that cannot save a pair', async () => {
    world.methods.delete('radio.link.save');
    await open();
    expect(offers('DEPOT')).toEqual([]);
  });
});

describe('a list with nothing in it', () => {
  beforeEach(() => {
    world.links = [];
    world.sectors = [];
    world.unpaired = [];
  });

  it('says that nothing was read yet, and offers to read it', async () => {
    world.coverage = world.coverage.map((entry) => ({ ...entry, state: 'never' as const, at: null }));
    await open();
    expect(text()).toContain('The radios have not been read yet');
    const [, offered] = controls('Read the radios…');
    expect(offered, 'the button in the middle of the empty list').toBeDefined();
    // Filters over nothing are in the way of the one thing there is to do.
    expect(document.querySelector('input[aria-label="Search radio links"]')).toBeNull();
  });

  it('promises no link by itself where the settings switch the feature off', async () => {
    world.settings = { ...world.settings, enabled: false };
    await open();
    expect(text()).toContain('Radio links are switched off in the settings, so none is listed by itself.');
    expect(text()).not.toContain('A link is listed by itself when');
  });

  it('does not offer to read it once more while that is being done', async () => {
    world.coverage = world.coverage.map((entry) => ({ ...entry, state: 'never' as const, at: null }));
    await open();
    const [, offered] = controls('Read the radios…');
    await act(async () => offered?.click());
    await later();
    await press('Read now');
    expect(controls('Read the radios…')).toHaveLength(1);
  });

  it('sends a person to the device types where none of them can read a radio, and offers no read that would be refused', async () => {
    world.typesRead = false;
    world.coverage = world.coverage.map((entry) => ({ ...entry, state: 'unsupported' as const, at: null }));
    await open();
    expect(text()).toContain('This version of Nocturne cannot read radios yet');
    expect(control('Open the device types').getAttribute('href')).toBe('/settings/device-types');
    expect(controls('Read the radios…')).toEqual([]);
    expect(text()).not.toContain('No point-to-point link was found');
  });

  it('offers no read either where a type can, and no device is known to be of it', async () => {
    world.coverage = world.coverage.map((entry, index) =>
      index === 0
        ? { ...entry, state: 'never' as const, at: null, error: 'what kind of device it is has not been found out yet' }
        : { ...entry, state: 'unsupported' as const, at: null },
    );
    await open();
    expect(text()).toContain('has not been found out yet, and radios are read only where the device type is known');
    expect(control('Go to Devices').getAttribute('href')).toBe('/devices');
    expect(controls('Read the radios…')).toEqual([]);
  });

  it('says that nobody reads the radios unasked where nothing does', async () => {
    world.methods.delete('monitor.radio');
    world.coverage = world.coverage.map((entry) => ({ ...entry, state: 'never' as const, at: null }));
    await open();
    expect(text()).toContain('does not read radios by itself');
    expect(text()).not.toContain('at its next turn');
  });

  it('offers no read to a build that has none', async () => {
    world.methods.delete('radio.links.refresh');
    world.coverage = world.coverage.map((entry) => ({ ...entry, state: 'never' as const, at: null }));
    await open();
    expect(controls('Read the radios…')).toEqual([]);
  });

  it('is not what a filter leaves: that is a list with nothing that matches', async () => {
    await open('?state=held');
    expect(text()).toContain('No link matches');
    expect(text()).not.toContain('No point-to-point link was found');
  });
});

describe('a list that could not be read', () => {
  const fail = () => {
    world.overrides['radio.links'] = () => {
      throw new Refusal('internal', 'the store is busy');
    };
  };

  it('says why, and can be asked for again', async () => {
    fail();
    await open();
    expect(text()).toContain('The radio links could not be loaded');
    expect(text()).toContain('the store is busy');
    delete world.overrides['radio.links'];
    await press('Try again');
    expect(names()).toHaveLength(5);
  });

  it('keeps what it had, and says how old that is', async () => {
    await open();
    fail();
    await later(5 * 60_000);
    expect(names()).toHaveLength(5);
    expect(text()).toMatch(/The list could not be read again \(the store is busy\)\. What is shown is from 5m ago\./);
  });

  it('says that the rest is missing when only the first page came', async () => {
    const page = { rows: [world.find('rl-tower').summary], not_point_to_point: [], coverage: { devices: [] } };
    world.overrides['radio.links'] = ({ cursor }) => {
      if (cursor) throw new Refusal('internal', 'the store is busy');
      return { ...page, next_cursor: 'more' };
    };
    await open();
    expect(text()).toContain('Showing the first 1: the rest could not be read.');
    expect(control('Try again')).toBeDefined();
  });
});

describe('what can be done from the list', () => {
  it('reads the radios only after it said what that does', async () => {
    await open();
    await press('Read the radios…');
    expect(text()).toContain('Nothing is changed on them.');
    expect(world.asked('radio.links.refresh')).toEqual([]);
    await press('Read now');
    expect(world.asked('radio.links.refresh')).toEqual([{}]);
  });

  it('says how far a reading of every device is, for as long as it runs', async () => {
    await open();
    await press('Read the radios…');
    await press('Read now');
    Object.assign(world.reading!, { done: 3 });
    emit('jobs.changed', world.reading);
    await later(1_000);
    // One of the twelve is of a type whose radios nobody can read.
    expect(control('Reading… 3 of 11 devices done').getAttribute('href')).toBe('/ops/jobs?job=job-1');
    // The words are hidden behind the spinner; what it is called is not.
    expect(control('Read the radios…').getAttribute('aria-busy')).toBe('true');
    await press('Read the radios…');
    expect(controls('Read now'), 'a second reading while the first runs').toEqual([]);
  });

  it('is nothing that this build lacks', async () => {
    for (const method of ['radio.link.save', 'radio.links.refresh']) world.methods.delete(method);
    await open();
    expect(controls('Pair by hand…')).toEqual([]);
    expect(controls('Read the radios…')).toEqual([]);
    expect([...world.unknown]).toEqual([]);
  });
});

describe('the tab', () => {
  it('says of two radios paired by hand, where no type reads any, that this version cannot, and claims to have seen neither', async () => {
    world.typesRead = false;
    world.coverage = world.coverage.map((entry) => ({ ...entry, state: 'unsupported' as const, at: null }));
    world.links = [world.find('rl-tower')];
    const [{ summary }] = world.links as [(typeof world.links)[number]];
    Object.assign(summary, { one_sided: true, control: 'none' });
    for (const end of [summary.master, summary.slave]) Object.assign(end, { read_at: null, manageable: 'read_only' });
    await open();
    expect(names()).toHaveLength(1);
    expect(text()).toContain('This version of Nocturne cannot read radios yet, so nothing is known of a link but what was entered by hand.');
    expect(text()).toContain('neither end read');
    expect(text()).not.toContain('one end seen');
    expect(text()).toContain('not writable');
    unmount();
    for (const method of [...world.methods].filter((it) => /^radio\..*(request|propose)$/.test(it))) world.methods.delete(method);
    await open();
    expect(text()).toContain('Neither end read');
    // Where no radio can be written, that these two cannot be is no news.
    expect(text()).not.toContain('not writable');
  });

  it('does not show a link once more that was deleted while its own page was open', async () => {
    await mount(<Monitoring />);
    expect(names()).toHaveLength(5);
    await press('TOWER-A – TOWER-B');
    world.links = world.links.filter(({ detail }) => detail.link.id !== 'rl-tower');
    emit('radio.link.changed', { id: 'rl-tower', change: 'deleted' });
    await later(3_000);
    await press('Show every link');
    await later(100);
    expect(names()).toHaveLength(4);
    expect(names()).not.toContain('TOWER-A – TOWER-B');
  });

  it('follows the inventory: a device that is added is asked about at once', async () => {
    await open();
    const before = world.asked('radio.links').length;
    emit('devices.changed', { id: 'd-new', change: 'created' });
    await later(3_000);
    expect(world.asked('radio.links').length).toBe(before + 1);
  });

  it('says so in a build without radio links, and asks for none', async () => {
    world.methods.delete('radio.links');
    await mount(
      <Routes>
        <Route path="*" element={<RadioTab />} />
      </Routes>,
    );
    expect(text()).toContain('Radio links are not in this build');
    expect(world.asked('radio.links')).toEqual([]);
  });

  it('is there as soon as links can be listed, whatever else is still to come', async () => {
    const first = ['radio.links', 'radio.link.get', 'radio.link.save', 'radio.link.delete', 'radio.links.refresh', 'radio.history'];
    for (const method of world.methods) {
      if (method.startsWith('radio.') && !first.includes(method)) world.methods.delete(method);
    }
    // The address came from a version that could filter by it: here nobody could undo that.
    await mount(
      <Routes>
        <Route path="*" element={<RadioTab />} />
      </Routes>,
      '/monitoring/radio?control=none&state=proposal',
    );
    expect(names()).toHaveLength(5);
    // No state is offered that no link can be in.
    const states = [...document.querySelectorAll<HTMLOptionElement>('select[aria-label="State"] option')];
    expect(states.map(({ value }) => value)).toEqual(['', 'observing', 'held']);
    expect(world.asked('radio.status')).toEqual([]);
    expect([...world.unknown]).toEqual([]);
    // Nobody controls a link whose changes cannot be asked for, or evaluates one where nothing does.
    expect(text()).not.toContain('Controls');
    expect(text()).not.toContain('Not evaluated');
    expect(text()).toContain('Both ends seen');
  });

  it.each([true, false])('says that a way is not known only where ways are worked out (%s)', async (told) => {
    world.links = [
      link({
        id: 'rl-new',
        master: { name: 'NORTH', device_id: 'd-north', mac: '48:8f:5a:00:00:01' },
        slave: { name: 'SOUTH', device_id: 'd-south', mac: '48:8f:5a:00:00:02' },
      }),
    ];
    for (const { summary } of world.links) {
      for (const end of [summary.master, summary.slave]) Object.assign(end, { manageable: 'yes', reach: 'unknown' });
    }
    if (!told) world.methods.delete('changes.reach');
    await open();
    expect(names()).toHaveLength(1);
    expect(text().includes('way not known')).toBe(told);
  });
});

describe('a name from the air', () => {
  it('cannot rearrange the row it stands in', async () => {
    world.links = [
      link({
        id: 'rl-odd',
        master: { name: 'A', device_id: 'd-tower-a', mac: '48:8f:5a:00:00:01' },
        slave: { name: 'cpe\u202etxt.exe', mac: '48:8f:5a:00:00:02' },
      }),
    ];
    await open();
    expect(text()).not.toContain('\u202e');
    expect(row('A – cpe')[2]).toContain('cpe\ufffdtxt.exe');
  });
});

describe('an evaluation of a link that proposes nothing', () => {
  it('is told by its time and by what it came to, a failed one included', async () => {
    told('rl-barn', {
      last_evaluation: { at: NOW - 3_600_000, ok: false, decision: 'stay', best: null, gain: null, one_sided: true, assumed: false, trial: false, unverified: true },
    });
    await open();
    expect(row('HQ-ROOF wlan1 – DEPOT wlan1')[1]).toContain('Evaluated 8h ago: stay on this channel');
    expect(row('GATE-N wlan1 – barn-cpe')[1]).toContain('Evaluated 1h ago: it failed');
    expect(row('lab-w1 – lab-w2')[1]).toContain('Not evaluated');
  });

  it('is made on request from the row, and one that failed is not told as one that was made', async () => {
    world.links = manyLinks(1);
    world.overrides['radio.evaluate'] = () => evaluation('rl-0', { ok: false, error: 'no traffic was read' });
    await open();
    await press('Row actions', document.querySelector('[data-row="rl-0"]')!);
    await press('Evaluate now');
    expect(world.asked('radio.evaluate')).toEqual([{ link_id: 'rl-0' }]);
    expect(useToasts.getState().history.map(({ tone, title, description }) => [tone, title, description])).toEqual([
      ['error', 'BTS-0000 – CPE-0000 could not be evaluated', 'no traffic was read'],
    ]);
  });

  it('is told for every link when several are asked for before the first has ended', async () => {
    world.links = manyLinks(3);
    world.overrides['radio.evaluate'] = async ({ link_id }) => {
      if (link_id === 'rl-2') throw new Refusal('internal', 'the store is busy');
      await new Promise((done) => setTimeout(done, link_id === 'rl-0' ? 3_000 : 1_000));
      return evaluation(String(link_id));
    };
    await open();
    for (const id of ['rl-0', 'rl-1', 'rl-2']) {
      await press('Row actions', document.querySelector(`[data-row="${id}"]`)!);
      await press('Evaluate now');
    }
    await later(4_000);
    const said = useToasts.getState().history.map(({ tone, title, description }) => [tone, title, description]);
    expect(said).toHaveLength(3);
    expect(said).toEqual(
      expect.arrayContaining([
        ['success', 'BTS-0000 – CPE-0000 was evaluated', undefined],
        ['success', 'BTS-0001 – CPE-0001 was evaluated', undefined],
        ['error', 'BTS-0002 – CPE-0002 could not be evaluated', 'the store is busy'],
      ]),
    );
  });
});
