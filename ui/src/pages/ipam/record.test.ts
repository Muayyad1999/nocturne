import { describe, expect, it } from 'vitest';
import { RpcError } from '@/api/errors';
import type { DeviceRow } from '@/api/types/core';
import type { Holder, SeenBy } from '@/api/types/ipam';
import { deviceChoices, fromNetwork, namesText, refusedField, widestGap } from './record';

const seen = (over: Partial<SeenBy> = {}): SeenBy => ({
  device_id: 'ds1',
  device: 'DS1',
  interface: 'Vlan10',
  kind: 'arp',
  first_seen: 1,
  last_seen: 2,
  until: null,
  current: true,
  ...over,
});

const holder = (over: Partial<Holder> = {}): Holder => ({
  mac: '02:4e:43:d0:fd:40',
  vendor: null,
  private_mac: true,
  shared_by: null,
  name: null,
  name_from: null,
  device_id: null,
  kind: 'arp',
  first_seen: 1,
  last_seen: 2,
  until: null,
  current: true,
  seen_by: [seen()],
  ...over,
});

const device = (id: string, over: Partial<DeviceRow> = {}): DeviceRow =>
  ({ id, name: id.toUpperCase(), address: '10.0.0.1', lab: null, ...over }) as DeviceRow;

describe('copying what the network shows into a record', () => {
  it('an interface brings its device along, with the port and the MAC', () => {
    const own = fromNetwork(
      holder({
        name: 'DS2',
        device_id: 'ds2',
        kind: 'interface',
        seen_by: [seen(), seen({ device_id: 'ds2', device: 'DS2', interface: 'Vlan30', kind: 'interface' })],
      }),
    );
    expect(own).toMatchObject({ device: 'ds2', interface: 'Vlan30', mac: '02:4e:43:d0:fd:40' });
    expect(own.says).toBe('DS2 has it on Vlan30 · 02:4e:43:d0:fd:40');
  });

  it('the router in whose table it was seen is not whose it is', () => {
    const stranger = fromNetwork(holder());
    expect(stranger.device).toBeNull();
    expect(stranger.interface).toBeNull();
    expect(stranger.says).not.toContain('DS1');
  });

  it('a device of the inventory that only answered brings itself and no port', () => {
    const known = fromNetwork(holder({ name: 'Printer1', device_id: 'p1' }));
    expect(known).toMatchObject({ kind: 'ARP', device: 'p1', interface: null });
    expect(known.says).toBe('Printer1 answers for it · 02:4e:43:d0:fd:40');
  });
});

describe('the list the device is taken from', () => {
  const inLab = device('r1', { lab: { lab_id: 'x', node: 'R1' } });

  it('is the devices of the same namespace', () => {
    const devices = [device('ds1'), inLab];
    expect(deviceChoices(devices, '', null).map((choice) => choice.value)).toEqual(['ds1']);
    expect(deviceChoices(devices, 'lab:x', null).map((choice) => choice.value)).toEqual(['r1']);
  });

  it('keeps the one a record names although the inventory has lost it', () => {
    const choices = deviceChoices([device('ds1')], '', 'x3yf9q');
    expect(choices.at(-1)).toEqual({
      value: 'x3yf9q',
      label: 'a device that is no longer in the inventory',
    });
  });
});

describe('a refusal', () => {
  it('names the field it is about, and what there is instead', () => {
    const widest = { start: '10.0.0.4', end: '10.0.0.9', count: 6, count_text: '6' };
    const refused = new RpcError('conflict', 'no', { field: 'count', widest });
    expect(refusedField(refused)).toBe('count');
    expect(widestGap(refused)).toEqual(widest);
  });

  it('without a field it belongs to the whole form', () => {
    expect(refusedField(new RpcError('internal', 'no'))).toBeNull();
    expect(widestGap(null)).toBeNull();
  });
});

describe('ten of them', () => {
  it('have ten names', () => {
    expect(namesText(' printer ', 10)).toBe('printer-1 to printer-10');
    expect(namesText('printer', 1)).toBeNull();
    expect(namesText('', 10)).toBeNull();
  });
});
