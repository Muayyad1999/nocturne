import { describe, expect, it } from 'vitest';
import type { CameraOne } from '@/api/types/cameras/one';
import { rowOf, whereOf } from '../testing';
import { draftOf, editOf } from './edit';

const row = rowOf('Gate', { number: 14, address: '192.0.2.14', tags: ['outside'] });
const one: CameraOne = {
  camera: {
    device_id: row.device_id,
    rev: 7,
    number: 14,
    state: 'in_use',
    label: { mac: '3c:ef:8c:00:00:0e', model: 'X-100', how: 'import', by: 'owner', at: 1 },
    mount: { height_m: 4.5 },
  },
  device: {
    port: 554,
    notes: '',
    site: '',
    watched: true,
    credential_id: null,
    lab: null,
    created_at: 1,
  },
  row,
  identity: null,
  where: { ...whereOf(), text: '', how: [] },
  reading: { read: 1, of: 1 },
  names: {},
  readings: [],
  lenses: [],
  logins: [],
  may: [],
};

describe('the form of one camera', () => {
  const before = draftOf(one);

  it('sends only what was changed, so that nobody else is written over', () => {
    expect(editOf(one, before, before).edit.set).toEqual({});
    const { edit } = editOf(one, before, { ...before, looks_at: ' Gate 3 ' });
    expect(edit).toEqual({ device_id: 'gate', rev: 7, set: { looks_at: 'Gate 3' } });
  });

  it('takes a thing away with nothing, and keeps the rest of its label', () => {
    const { edit } = editOf(one, before, { ...before, number: '', model: '' });
    expect(edit.set).toEqual({ number: null, label: { mac: '3c:ef:8c:00:00:0e' } });
    expect(editOf(one, before, { ...before, model: '', mac: '' }).edit.set.label).toBeNull();
  });

  it('reads a height with a comma and refuses what is no number', () => {
    expect(editOf(one, before, { ...before, height: '3,5' }).edit.set.mount).toEqual({ height_m: 3.5 });
    const { wrong } = editOf(one, before, { ...before, height: 'high', number: '1.5', name: ' ' });
    expect(Object.keys(wrong).sort()).toEqual(['height', 'name', 'number']);
  });

  it('can take the address away: a camera behind a recorder has none', () => {
    expect(editOf(one, before, { ...before, address: '' }).edit.set).toEqual({ address: '' });
  });
});
