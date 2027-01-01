// @vitest-environment happy-dom
/** Two radios paired by a person: what is asked of them, and what is sent. */

import { act } from 'react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { Refusal, type RadioWorld } from '../../../../tests/support/radio';
import { newWorld } from '../../../../tests/support/radioClient';
import { control, controls, field, fill, later, mount, press, text, unmount, where } from '../../../../tests/support/radioScreen';
import type { PairFrom } from './linkForm';
import { PairDrawer } from './PairDrawer';

vi.mock('@/api/client', async () => (await import('../../../../tests/support/radioClient')).client);

let world: RadioWorld;
const close = vi.fn();

beforeEach(() => {
  world = newWorld();
  close.mockClear();
});
afterEach(unmount);

const open = (from?: PairFrom) => mount(<PairDrawer from={from} onClose={close} />, '/monitoring/radio?state=held');

/** Chooses a device of the inventory in the list of one end. */
async function device(end: 0 | 1, name: string): Promise<void> {
  const input = document.querySelectorAll<HTMLInputElement>('input[role="combobox"]')[end];
  if (!input) throw new Error('there is no such list');
  await fill(input, name);
  const option = [...document.querySelectorAll<HTMLElement>('[role="option"]')].find((entry) => entry.textContent?.startsWith(name));
  if (!option) throw new Error(`“${name}” is not offered`);
  await act(async () => option.click());
  await later();
}

describe('a pair made by hand', () => {
  it('says what is missing only once somebody has tried, and sends nothing until it is there', async () => {
    await open();
    expect(text()).not.toContain('Choose the device.');
    await press('Pair them');
    expect(text()).toContain('Choose the device.');
    expect(world.asked('radio.link.save')).toEqual([]);
  });

  it('is not said to be checked where nothing reads radios', async () => {
    await open();
    expect(text()).toContain('Nocturne checks the pair against what it reads');
    unmount();
    world.typesRead = false;
    await open();
    expect(text()).toContain('cannot read radios yet, so the pair is kept as you enter it and checked against nothing');
    expect(text()).not.toContain('Nocturne checks the pair');
  });

  it('is of a radio that was read and one that is known by its address, master first, and opens the link', async () => {
    await open();
    await device(0, 'TOWER-A');
    // The radios of that device were read, so they are offered by name.
    await fill('Radio interface', 'wlan1');
    await fill('Where the slave is', 'other');
    await fill('MAC address of its radio', '48:8F:5A:11:22:33');
    await fill('What to call it', 'barn');
    await press('Pair them');
    expect(world.asked('radio.link.save')).toEqual([
      { ends: [{ device_id: 'd-tower-a', interface: 'wlan1' }, { mac: '48:8F:5A:11:22:33', seen_as: 'barn' }] },
    ]);
    expect(close).toHaveBeenCalledOnce();
    // The filters of the list are kept, for the way back.
    expect(where()).toBe('/monitoring/radio?state=held&link=rl-made');
  });

  it('says of a device with no radio to choose what is known of its radios', async () => {
    world.coverage = world.coverage.map((entry) => (entry.device_id === 'd-core' ? { ...entry, state: 'no_radio' as const } : entry));
    await open();
    await device(0, 'CORE-SW1');
    expect(text()).toContain('This device had no radio when it was last read.');
    await device(0, 'FAR-HILL');
    expect(text()).toContain('No radio has been read on this device yet. Type its interface as the device names it.');
  });

  it('takes the one radio that the first is connected to, without anybody typing its address', async () => {
    await open({ device_id: 'd-depot', interface: 'wlan2', role: 'master' });
    expect(text()).toContain('The other end is connected to guard-hut, 4C:5E:0C:00:07:01, and to nothing else');
    await press('Use this radio');
    // It stands in the form, where it can still be changed, and is not offered again.
    expect(controls('Use this radio')).toEqual([]);
    await press('Pair them');
    expect(world.asked('radio.link.save')).toEqual([
      { ends: [{ device_id: 'd-depot', interface: 'wlan2' }, { mac: '4C:5E:0C:00:07:01', seen_as: 'guard-hut' }] },
    ]);
  });

  it('puts a slave in its own place, and the master it is connected to in the other', async () => {
    world.lone = world.lone.map((radio) => ({ ...radio, role: 'slave' }));
    await open({ device_id: 'd-depot', interface: 'wlan2', role: 'slave' });
    await press('Use this radio');
    await press('Pair them');
    expect(world.asked('radio.link.save')).toEqual([
      { ends: [{ mac: '4C:5E:0C:00:07:01', seen_as: 'guard-hut' }, { device_id: 'd-depot', interface: 'wlan2' }] },
    ]);
  });

  it('offers no other end where there are several, none, or one somebody has given already', async () => {
    const [radio] = world.lone;
    const [peer] = radio?.peers ?? [];
    if (!radio || !peer) throw new Error('the lone radio has a peer');
    const at = { device_id: 'd-depot', interface: 'wlan2', role: 'master' };
    for (const peers of [[peer, { ...peer, peer_mac: '4C:5E:0C:00:07:02' }], []]) {
      world.lone = [{ ...radio, peers }];
      await open(at);
      expect(field('Radio interface').value).toBe('wlan2');
      expect(controls('Use this radio')).toEqual([]);
      unmount();
    }
    world.lone = [radio];
    await open(at);
    expect(controls('Use this radio')).toHaveLength(1);
    await device(1, 'TOWER-A');
    expect(controls('Use this radio')).toEqual([]);
  });

  it('stays open, with the reason, when it is refused', async () => {
    world.overrides['radio.link.save'] = () => {
      throw new Refusal('conflict', 'wlan1 of TOWER-A is an end of another link already');
    };
    await open();
    await device(0, 'TOWER-A');
    await fill('Radio interface', 'wlan1');
    await fill('Where the slave is', 'other');
    await fill('MAC address of its radio', '48:8F:5A:11:22:33');
    await press('Pair them');
    expect(text()).toContain('Not paired: wlan1 of TOWER-A is an end of another link already');
    expect(close).not.toHaveBeenCalled();
    expect(control('Pair them')).toBeDefined();
  });
});
