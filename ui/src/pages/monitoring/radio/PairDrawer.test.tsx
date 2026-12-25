// @vitest-environment happy-dom
/** Two radios paired by a person: what is asked of them, and what is sent. */

import { act } from 'react';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { Refusal, type RadioWorld } from '../../../../tests/support/radio';
import { newWorld } from '../../../../tests/support/radioClient';
import { control, fill, later, mount, press, text, unmount, where } from '../../../../tests/support/radioScreen';
import { PairDrawer } from './PairDrawer';

vi.mock('@/api/client', async () => (await import('../../../../tests/support/radioClient')).client);

let world: RadioWorld;
const close = vi.fn();

beforeEach(() => {
  world = newWorld();
  close.mockClear();
});
afterEach(unmount);

const open = () => mount(<PairDrawer onClose={close} />, '/monitoring/radio?state=held');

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
