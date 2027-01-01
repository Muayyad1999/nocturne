import { describe, expect, it } from 'vitest';
import type { InventoryDevice } from './inventory';
import { findDevices } from './search';

const device = (name: string, address = '', site = '') =>
  ({ id: name, name, address, site, role: '', profile: '', tags: [] }) as unknown as InventoryDevice;

/** The names listed for `typed`, and the one Enter opens. */
function search(typed: string, ...devices: InventoryDevice[]) {
  const found = findDevices(devices, typed);
  return { listed: found.devices.map((entry) => entry.name), entered: found.entered?.name ?? null };
}

describe('what Enter in the search of the terminal opens', () => {
  it('opens no device whose name is merely like what was typed, and lists it', () => {
    expect(search('sw12', device('SW102'))).toEqual({ listed: ['SW102'], entered: null });
    // Nor one that only its site found.
    expect(search('basra', device('SW1', '', 'Basra'))).toEqual({ listed: ['SW1'], entered: null });
  });

  it('takes the name itself before one that begins with it, and that before one that holds it', () => {
    const all = [device('EDGE-SW1'), device('SW102'), device('SW10'), device('SW1')];
    expect(search('sw1', ...all)).toEqual({ listed: ['SW1', 'SW10', 'SW102', 'EDGE-SW1'], entered: 'SW1' });
    expect(search('sw1', ...all.slice(0, 3)).entered).toBe('SW10');
    expect(search('sw1', ...all.slice(0, 1)).entered).toBe('EDGE-SW1');
  });

  it('puts one that holds it above one that is only like it', () => {
    expect(search('sw12', device('SW1-2000-CORE'), device('S-W-X12'), device('BLDG-SW12')).listed).toEqual([
      'SW1-2000-CORE',
      'BLDG-SW12',
      'S-W-X12',
    ]);
  });

  it('counts no spaces and no dashes, on either side', () => {
    expect(search('sw 12', device('SW-12')).entered).toBe('SW-12');
    expect(search('sw-12', device('Floor SW12')).entered).toBe('Floor SW12');
    // Spelled just so, it is the one that is spelled just so.
    expect(search('sw-12', device('SW12'), device('SW-12')).entered).toBe('SW-12');
    // A dash alone is no name.
    expect(search('-', device('SW-12')).entered).toBeNull();
  });

  it('opens the one device of a whole address, and none of two', () => {
    const all = [device('A', '10.0.0.10'), device('B', '10.0.0.1')];
    expect(search('10.0.0.1', ...all)).toEqual({ listed: ['B', 'A'], entered: 'B' });
    expect(search('10.0.0', ...all).entered).toBeNull();
    expect(search('10.0.0.1', ...all, device('C', '10.0.0.1')).entered).toBeNull();
  });

  it('takes a whole address for that address, and not for a piece of a name that has a longer one', () => {
    // What discovery calls a device that gave no name, or one of several.
    const found = [device('10.0.0.10', '10.0.0.10'), device('router (10.0.0.11)', '10.0.0.11')];
    const core = device('CORE', '10.0.0.1');
    expect(search('10.0.0.1', ...found, core).entered).toBe('CORE');
    expect(search('10.0.0.1', ...found, core).listed[0]).toBe('CORE');
    expect(search('10.0.0.1', ...found)).toEqual({ listed: ['10.0.0.10', 'router (10.0.0.11)'], entered: null });
    expect(search('10.0.0.1', ...found, core, device('TWIN', '10.0.0.1')).entered).toBeNull();
    expect(search('2001:db8::1', device('2001:db8::10', '2001:db8::10'))).toMatchObject({ entered: null });
    // A piece of an address finds the names that begin with it, as any piece of a name does.
    expect(search('10.0.0', ...found).entered).toBe('10.0.0.10');
  });

  it('opens nothing for an empty field', () => {
    expect(search(' ', device('SW1'))).toEqual({ listed: ['SW1'], entered: null });
  });
});
