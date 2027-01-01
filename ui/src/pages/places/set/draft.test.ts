// @vitest-environment happy-dom
import { beforeEach, describe, expect, it } from 'vitest';
import { storageKey } from '@/lib/storage';
import { keepDraft, readDraft } from './draft';
import { addBox, choose, EMPTY_SHEET, opsOf } from './sheet';

beforeEach(() => localStorage.clear());

describe('what was not saved', () => {
  it('is there again after the page was closed, and goes on where it was', () => {
    const chosen = choose(EMPTY_SHEET, [{ key: 'gear:1', was: null }], { is: 'place', ref: 'place:b' });
    const sheet = addBox(addBox(chosen, { name: 'A', ports: '8', on: 'SW-1 7' }, null), { name: 'B', ports: '', on: '' }, null);
    keepDraft(sheet, 1000);
    const left = readDraft();
    expect(left?.at).toBe(1000);
    expect(left && opsOf(left.sheet)).toEqual(opsOf(sheet));
    // Where it was when it was chosen, to see whether somebody changed it since.
    expect(left?.sheet.seen.get('gear:1')).toBeNull();
    expect(left && addBox(left.sheet, { name: 'C', ports: '', on: '' }, null).boxes.at(-1)?.key).toBe('box:3');
  });

  it('is gone once everything is saved', () => {
    keepDraft(choose(EMPTY_SHEET, [{ key: 'gear:1', was: null }], { is: 'place', ref: 'place:b' }));
    keepDraft(EMPTY_SHEET);
    expect(readDraft()).toBeNull();
    expect(localStorage.length).toBe(0);
  });

  it('is read as an older version left it', () => {
    localStorage.setItem(storageKey('places.set'), '{"v":1,"at":1,"chosen":[["gear:1",{"is":"place","ref":"place:b"}]],"boxes":[]}');
    expect(readDraft()?.sheet.chosen.size).toBe(1);
    expect(readDraft()?.sheet.seen.size).toBe(0);
  });

  it('is left alone when it is not what this version wrote', () => {
    for (const text of ['no json', '{"v":2}', '{"v":1,"at":1,"chosen":[["gear:1",{"is":"new"}]],"boxes":[]}']) {
      localStorage.setItem(storageKey('places.set'), text);
      expect(readDraft()).toBeNull();
    }
  });
});
