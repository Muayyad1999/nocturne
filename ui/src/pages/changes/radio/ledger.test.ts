import { describe, expect, it } from 'vitest';
import type { GuardEntry } from '@/api/types/changes';
import {
  guardEntry,
  MAC_A,
  MAC_B,
  NOW,
  PREPARE,
  TOWER_A,
  TOWER_B,
} from '../../../../tests/support/radioChanges';
import { ledgerOf, ledgerTime, standingOf, wouldDo } from './ledger';
import type { PeerEnd } from './words';

const PEER: PeerEnd = { name: 'TOWER-B', deviceId: TOWER_B, mac: MAC_B, read: true };
const INVENTORY = new Set([TOWER_A, TOWER_B]);
const own = (over: Partial<GuardEntry> = {}) =>
  guardEntry({ device_id: TOWER_A, mac: MAC_A, name: 'nocturne-guard-own2own2own2own2', ...over });

describe('whose reverts a change shows', () => {
  it('shows the written device’s and the far end’s, and nobody else’s', () => {
    const stranger = guardEntry({ device_id: 'someoneelse', mac: '02:00:5E:10:00:99' });
    const ledger = ledgerOf(TOWER_A, PEER, [own()], [own(), guardEntry(), stranger], INVENTORY);
    expect(ledger.open.map((row) => [row.end, row.entry.device_id])).toEqual([
      ['device', TOWER_A],
      ['peer', TOWER_B],
    ]);
  });

  it('finds the far end’s by its radio, when the device it was written for has left the inventory', () => {
    const orphan = guardEntry({ device_id: 'deletedsince', mac: '0200.5e10.000b' });
    const [row] = ledgerOf(TOWER_A, PEER, [], [orphan], INVENTORY).open;
    expect(row?.end).toBe('peer');
    // The radio is in the inventory again under another id: that is the one to ask.
    expect(row?.removeOn).toBe(TOWER_B);
  });

  it('writes a removal for the card’s device when the engine listed an entry of its radio under another id', () => {
    const moved = own({ device_id: 'deletedsince' });
    expect(ledgerOf(TOWER_A, PEER, [moved], [moved], INVENTORY).open[0]?.removeOn).toBe(TOWER_A);
  });

  it('offers no device to remove it from when neither the entry nor the radio is in the inventory', () => {
    const bare: PeerEnd = { name: `the radio ${MAC_B}`, mac: MAC_B, read: false };
    const orphan = guardEntry({ device_id: 'deletedsince' });
    const [row] = ledgerOf(TOWER_A, bare, [], [orphan], INVENTORY).open;
    expect(row?.entry).toBe(orphan);
    expect(row?.removeOn).toBeUndefined();
  });

  it('goes by the entry’s own device while the inventory has not been read, instead of calling it gone', () => {
    const [row] = ledgerOf(TOWER_A, PEER, [], [guardEntry()], undefined).open;
    expect(row?.removeOn).toBe(TOWER_B);
  });

  it('counts the ones a read has shown gone, and does not list them as armed', () => {
    const ledger = ledgerOf(
      TOWER_A,
      PEER,
      [own({ open: false })],
      [own({ open: false }), guardEntry({ open: false }), guardEntry({ name: 'nocturne-guard-other2other2othe' })],
      INVENTORY,
    );
    expect(ledger.closed).toBe(2);
    expect(ledger.open).toHaveLength(1);
  });

  it('puts the latest first', () => {
    const early = own({ name: 'nocturne-guard-a', armed_at: NOW - 3_000 });
    const late = own({ name: 'nocturne-guard-b', armed_at: NOW - 1_000 });
    expect(ledgerOf(TOWER_A, PEER, [early, late], [], INVENTORY).open.map((row) => row.entry.name)).toEqual([
      'nocturne-guard-b',
      'nocturne-guard-a',
    ]);
  });
});

describe('what an open entry is', () => {
  const found = (state: 'applying' | 'applied' | 'failed') =>
    ({ status: 'found', change: { id: PREPARE, title: 'x', state } }) as const;

  it('is a dead-man at work while its change is being applied, and left behind afterwards', () => {
    expect(standingOf(guardEntry(), found('applying'), undefined)).toBe('at work');
    expect(standingOf(guardEntry(), found('failed'), undefined)).toBe('left behind');
    expect(standingOf(guardEntry(), { status: 'missing' }, undefined)).toBe('left behind');
  });

  it('is not called left behind while its change is being read, nor when that could not be read', () => {
    expect(standingOf(guardEntry(), { status: 'loading' }, undefined)).toBe('loading');
    expect(standingOf(guardEntry(), { status: 'unreadable', message: 'no' }, undefined)).toBe('not known');
  });

  it('is not offered for removal on the change that removes it, unless that one ended without doing so', () => {
    const entry = guardEntry();
    expect(standingOf(entry, found('failed'), { name: entry.name, state: 'planned' })).toBe('being removed');
    expect(standingOf(entry, found('failed'), { name: entry.name, state: 'failed' })).toBe('left behind');
    expect(standingOf(entry, found('failed'), { name: 'another', state: 'planned' })).toBe('left behind');
  });
});

describe('what a revert would do', () => {
  it('names each property and what it goes back to', () => {
    expect(wouldDo(guardEntry())).toBe('put scan-list back to default,5745');
  });

  it('shows a value as text that cannot turn the line around it', () => {
    expect(wouldDo({ restores: [{ property: 'scan-list', value: '57\u202e45' }] })).toBe('put scan-list back to 57\ufffd45');
  });

  it('says so when it changes nothing on the radio', () => {
    expect(wouldDo({ restores: [] })).toMatch(/^change nothing on the radio/);
  });
});

describe('the times of the ledger', () => {
  it('never shows a lab’s clock as a time of day', () => {
    expect(ledgerTime(125_000, true)).toBe('2m 5s after the lab started');
    expect(ledgerTime(Date.UTC(2024, 0, 1, 3, 0), true)).toMatch(/2024.*by the lab’s clock$/);
    expect(ledgerTime(NOW, false)).not.toMatch(/lab/);
  });
});
