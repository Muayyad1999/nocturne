import { describe, expect, it } from 'vitest';
import type { FaultRow } from '@/api/types/lab';
import { FAULTS, faultOf, faultsAt, faultsFor, placeOfFault, type FaultDraft } from './faults';

const draft: FaultDraft = { kind: 'link_down', link: null, node: null, port: null, amount: '' };

describe('the form that breaks something', () => {
  it('offers for a cable what happens to cables, and for a device the rest', () => {
    const cable = faultsFor({ kind: 'link', id: 1 }).map((choice) => choice.kind);
    const device = faultsFor({ kind: 'node', id: 1 }).map((choice) => choice.kind);
    expect(cable).toEqual(['link_down', 'packet_loss', 'flapping', 'duplex_mismatch']);
    expect(device).toEqual(['interface_errors', 'high_cpu', 'power_off']);
    expect(faultsFor(null)).toHaveLength(FAULTS.length);
  });

  it('writes each as the lab takes it', () => {
    expect(faultOf({ ...draft, link: 4 })).toEqual({ fault: { link_down: { link: 4 } } });
    expect(faultOf({ ...draft, kind: 'packet_loss', link: 4, amount: ' 30 ' })).toEqual({
      fault: { packet_loss: { link: 4, percent: 30 } },
    });
    expect(
      faultOf({ ...draft, kind: 'interface_errors', node: 2, port: 'GigabitEthernet0/1', amount: '5' }),
    ).toEqual({ fault: { interface_errors: { node: 2, interface: 'GigabitEthernet0/1', crc_per_s: 5 } } });
    expect(faultOf({ ...draft, kind: 'power_off', node: 2 })).toEqual({ fault: { power_off: { node: 2 } } });
  });

  it('says what is missing, and where', () => {
    expect(faultOf(draft)).toMatchObject({ field: 'link' });
    expect(faultOf({ ...draft, kind: 'high_cpu', amount: '50' })).toMatchObject({ field: 'node' });
    expect(faultOf({ ...draft, kind: 'interface_errors', node: 1, amount: '5' })).toMatchObject({
      field: 'interface',
    });
    for (const amount of ['', '0', '101', '5.5', '-1', 'many']) {
      expect(faultOf({ ...draft, kind: 'packet_loss', link: 1, amount })).toMatchObject({ field: 'percent' });
    }
  });
});

it('a fault is drawn where it is, also one this page does not offer', () => {
  const rows: FaultRow[] = [
    { id: 1, fault: { flapping: { link: 3, period_s: 5 } }, at: '', what: '' },
    { id: 2, fault: { interface_errors: { node: 3, interface: 'x', crc_per_s: 1 } }, at: '', what: '' },
    { id: 3, fault: { guard_runs_late: { node: 3, by_s: 60 } }, at: '', what: '' },
    { id: 4, fault: { interferer: { source: { node: 'mast' } } }, at: '', what: '' },
  ];
  expect(faultsAt(rows, { kind: 'link', id: 3 }).map((row) => row.id)).toEqual([1]);
  expect(faultsAt(rows, { kind: 'node', id: 3 }).map((row) => row.id)).toEqual([2, 3]);
  expect(placeOfFault(rows[3]!.fault)).toBeNull();
});
