import { describe, expect, it } from 'vitest';
import type { Applied } from '@/api/types/places/door';
import type { Choice } from '../pick/choice';
import { placesOf } from '../shared/places';
import { campus } from '../shared/testing';
import {
  afterSaving,
  addBox,
  choose,
  countOf,
  dropBox,
  EMPTY_SHEET,
  fromSites,
  isOvertaken,
  meanBox,
  namesakes,
  opsOf,
  placeOf,
  problemsOf,
  rowProblems,
  savedWords,
  settleSheet,
  sitesToUse,
  stoppedRows,
  type Sheet,
  type Thing,
  wayOutOfBox,
  without,
  writtenRows,
} from './sheet';

const b: Choice = { is: 'place', ref: 'place:b' };
const d: Choice = {
  is: 'new',
  under: 'place:hq',
  levels: [
    { name: 'Building D', kind: 'building' },
    { name: 'Floor 1', kind: 'floor' },
  ],
};
/** Nothing the door names is written down. */
const page = { isThere: () => false, textOf: () => '' };
const free = (key: string) => ({ key, was: null });
const thing = (ref: string, site = '', was: Choice | null = null): Thing => ({
  ref,
  name: ref,
  kind: 'switch',
  hint: '',
  site,
  was,
});

describe('the sheet of Set buildings', () => {
  it('counts only what would be written', () => {
    let sheet = choose(EMPTY_SHEET, [free('gear:1'), free('gear:2')], b);
    expect(countOf(sheet)).toBe(2);
    // Back to where it is already: no change.
    sheet = choose(sheet, [{ key: 'gear:1', was: b }], b);
    expect(countOf(sheet)).toBe(1);
    expect(placeOf(sheet, { key: 'gear:1', was: b })).toEqual(b);
    sheet = choose(sheet, [{ key: 'gear:1', was: b }], null);
    expect(placeOf(sheet, { key: 'gear:1', was: b })).toBeNull();
    expect(opsOf(sheet).ops[1]).toEqual({ op: 'gear.save', ref: 'gear:1', place: null });
  });

  it('knows when somebody else gave a row another place after it was chosen', () => {
    const c: Choice = { is: 'place', ref: 'place:c' };
    const sheet = choose(EMPTY_SHEET, [{ key: 'gear:1', was: null }], b);
    const overtaken = (on: Sheet, was: Choice | null) => isOvertaken(on, { key: 'gear:1', was });
    expect(overtaken(sheet, null)).toBe(false);
    expect(overtaken(sheet, c)).toBe(true);
    // They chose the same, or it was chosen again knowing of it.
    expect(overtaken(sheet, b)).toBe(false);
    expect(overtaken(choose(sheet, [{ key: 'gear:1', was: c }], b), c)).toBe(false);
  });

  it('says of nothing that it has a place when it has none', () => {
    const words = (sheet: Sheet) => savedWords(sheet, (key) => key, () => 'HQ / Building B');
    const box = (sheet: Sheet, name: string, place: Choice | null) => addBox(sheet, { name, ports: '', on: '' }, place);
    const written = box(EMPTY_SHEET, 'ATTIC', null);
    expect(words(written)).toBe('box:1 is written down');
    expect(words(box(written, 'CELLAR', null))).toBe('2 things are saved');
    expect(words(box(written, 'CELLAR', b))).toBe('2 things are saved, 1 of them with a place');
    expect(words(choose(EMPTY_SHEET, [free('SW-1')], b))).toBe('SW-1: HQ / Building B');
    expect(words(choose(EMPTY_SHEET, [free('SW-1'), free('SW-2')], b))).toBe('2 things have their place');
    expect(words(choose(EMPTY_SHEET, [{ key: 'SW-1', was: b }], null))).toBe('SW-1 is out of its place');
  });

  it('is one list of operations, with each new place in it once and first', () => {
    const sheet = choose(choose(EMPTY_SHEET, [free('gear:1'), free('gear:2')], d), [free('gear:3')], b);
    const made = opsOf(sheet);
    expect(made.ops).toEqual([
      { op: 'place.save', tmp: 'new1', name: 'Building D', kind: 'building', parent: 'place:hq' },
      { op: 'place.save', tmp: 'new2', name: 'Floor 1', kind: 'floor', parent: 'tmp:new1' },
      { op: 'gear.put', ref: 'gear:1', place: 'tmp:new2' },
      { op: 'gear.put', ref: 'gear:2', place: 'tmp:new2' },
      { op: 'gear.put', ref: 'gear:3', place: 'place:b' },
    ]);
    // A building that cannot be made is the trouble of every row in it.
    expect(made.rows.slice(0, 2)).toEqual([
      ['gear:1', 'gear:2'],
      ['gear:1', 'gear:2'],
    ]);
  });

  it('writes down a switch nobody can read, with what it hangs on, in the same step', () => {
    const sheet = addBox(EMPTY_SHEET, { name: ' ATTIC-B ', ports: '8 ports', on: ' SW-CORE Gi1/0/5 ' }, d);
    expect(opsOf(sheet).ops.slice(2)).toEqual([
      { op: 'gear.save', tmp: 'box1', kind: 'unmanaged_switch', name: 'ATTIC-B', ports: '8', place: 'tmp:new2' },
      { op: 'cable.connect', a: 'SW-CORE Gi1/0/5', b: 'tmp:box1' },
    ]);
  });

  it('leaves empty what nobody knows about it, instead of guessing', () => {
    const sheet = addBox(EMPTY_SHEET, { name: 'ATTIC-B', ports: '', on: '' }, null);
    expect(opsOf(sheet).ops).toEqual([{ op: 'gear.save', tmp: 'box1', kind: 'unmanaged_switch', name: 'ATTIC-B' }]);
  });

  it('never gives two boxes one key, also after one was dropped', () => {
    const box = { name: 'X', ports: '', on: '' };
    let sheet = addBox(addBox(EMPTY_SHEET, box, b), box, b);
    sheet = addBox(dropBox(sheet, 'box:1'), box, null);
    expect(sheet.boxes.map((one) => one.key)).toEqual(['box:2', 'box:3']);
    expect(sheet.chosen.has('box:1')).toBe(false);
  });

  it('holds back a whole row when one half of it is stopped: no box without its cable', () => {
    const sheet = addBox(choose(EMPTY_SHEET, [free('gear:1')], b), { name: 'ATTIC-B', ports: '8', on: 'SW-CORE 99' }, b);
    const made = opsOf(sheet);
    const stop = { level: 'stop' as const, code: 'no_such_port' as const, text: 'SW-CORE has no port 99.' };
    const look = { level: 'look' as const, code: 'port_not_read' as const, text: 'not read' };
    const answer: Applied = {
      hash: 'h',
      counts: { new: 1, changed: 1, same: 0, stopped: 1 },
      ops: [
        { i: 0, status: 'changed', problems: [look] },
        { i: 1, status: 'new' },
        { i: 2, status: 'stopped', problems: [stop] },
      ],
    };
    const problems = problemsOf(answer, made);
    expect(problems.get('box:1')).toEqual([stop]);
    const held = stoppedRows(problems);
    expect([...held]).toEqual(['box:1']);
    expect(opsOf(sheet, held).ops).toEqual([{ op: 'gear.put', ref: 'gear:1', place: 'place:b' }]);
    // What was written goes, what was not stays to be put right.
    const rest = without(sheet, writtenRows(opsOf(sheet, held).ops));
    expect([countOf(rest), rest.boxes.length]).toEqual([1, 1]);
    expect(countOf(without(sheet, writtenRows(made.ops)))).toBe(0);
  });

  it('keeps what was chosen while the answer was on its way, and makes nothing a second time', () => {
    const saved = addBox(choose(EMPTY_SHEET, [free('gear:1'), free('gear:2')], b), { name: 'ATTIC-B', ports: '8', on: '' }, b);
    const now = choose(choose(saved, [free('gear:2')], d), [free('gear:3'), free('box:1')], d);
    const rest = afterSaving(now, saved, writtenRows(opsOf(saved).ops));
    expect([...rest.chosen]).toEqual([
      ['gear:2', d],
      ['gear:3', d],
    ]);
    expect(rest.boxes).toEqual([]);
    // What this sheet wrote itself is not said to be somebody else's change.
    expect(isOvertaken(rest, { key: 'gear:2', was: saved.chosen.get('gear:2') ?? null })).toBe(false);
  });

  it('does not hold back a row that only wants a reason: that is asked once, for all', () => {
    const reason = { level: 'reason' as const, code: 'keep_off' as const, text: 'Do not touch.' };
    expect(stoppedRows(new Map([['gear:1', [reason]]])).size).toBe(0);
  });

  it('hangs a box on what was meant, after the way out that was chosen', () => {
    const way = { op: 'cable.remove' as const, ref: 'cable:9' };
    const sheet = addBox(EMPTY_SHEET, { name: 'ATTIC-B', ports: '', on: 'CORE 5', onRef: 'port:x', first: [way] }, null);
    expect(opsOf(sheet).ops.slice(1)).toEqual([way, { op: 'cable.connect', a: 'port:x', b: 'tmp:box1' }]);
  });

  const box = (name: string, on: string) => ({ name, ports: '', on });

  it('connects boxes after all of them are made: one can hang on another that stands below it', () => {
    const sheet = addBox(addBox(EMPTY_SHEET, box('ATTIC-B', 'ATTIC-A 8'), null), box('ATTIC-A', ''), null);
    const made = opsOf(sheet);
    expect(made.ops.map((op) => op.op)).toEqual(['gear.save', 'gear.save', 'cable.connect']);
    expect(made.rows).toEqual([['box:1'], ['box:2'], ['box:1']]);
  });

  it('keeps the port behind a name that was not understood, and calls one of this sheet by its name', () => {
    const sheet = addBox(addBox(EMPTY_SHEET, box('ATTIC-A', ''), null), box('ATTIC-B', 'ATIC 8'), null);
    const core = meanBox(sheet, 'box:2', 'ATIC', { ref: 'gear:core', name: 'SW-CORE' }, true);
    expect(core.boxes[1]).toMatchObject({ on: 'SW-CORE 8', onRef: 'gear:core 8' });
    // The door made ATTIC-A for a moment only to look: that reference is gone.
    const again = meanBox(sheet, 'box:2', 'ATIC', { ref: 'gear:for-a-moment', name: 'ATTIC-A' }, false);
    expect(opsOf(again).ops.at(-1)).toEqual({ op: 'cable.connect', a: 'ATTIC-A 8', b: 'tmp:box2' });
  });

  it('sends a way out that moves the old cable here with the box it is moved to', () => {
    const sheet = wayOutOfBox(addBox(EMPTY_SHEET, box('ATTIC-B', 'SW-CORE 5'), null), 'box:1', {
      op: 'cable.move_end',
      ref: 'cable:old',
      end: 'b',
      to: 'gear:for-a-moment',
    });
    expect(opsOf(sheet).ops[1]).toEqual({ op: 'cable.move_end', ref: 'cable:old', end: 'b', to: 'tmp:box1' });
  });

  it('lets a box wait for the one it hangs on, and never offers it to hang on itself', () => {
    let sheet = addBox(EMPTY_SHEET, box('ATTIC-A', 'NOWHERE 1'), null);
    sheet = addBox(sheet, box('ATTIC-B', 'ATTIC-A 8'), null);
    sheet = addBox(sheet, box('ATTIC-C', 'attic b 2'), null);
    sheet = addBox(sheet, box('ATTIC-D', 'SW-CORE 7'), null);
    const made = opsOf(sheet);
    const near = [
      { ref: 'gear:1', name: 'ATTIC-A' },
      { ref: 'gear:2', name: 'NOWHERE-2' },
    ];
    const answer: Applied = {
      hash: 'h',
      counts: { new: 0, changed: 0, same: 0, stopped: 1 },
      ops: [{ i: 4, status: 'stopped', problems: [{ level: 'stop', code: 'not_found', text: 'No.', said: 'NOWHERE', near }] }],
    };
    const problems = rowProblems(answer, made, sheet, page);
    expect(problems.get('box:1')?.[0]?.near?.map((one) => one.name)).toEqual(['NOWHERE-2']);
    expect([...stoppedRows(problems)]).toEqual(['box:1', 'box:2', 'box:3']);
    expect(problems.get('box:3')?.[0]?.text).toMatch(/ATTIC-B/);
  });
});

describe('a place that was made by now', () => {
  it('is meant by the rows that were to make it, and made again once it is gone', () => {
    const sheet = choose(EMPTY_SHEET, [free('gear:1'), free('gear:2')], d);
    const before = placesOf({ places: campus() });
    expect(settleSheet(sheet, before)).toBe(sheet);

    const half = placesOf({ places: [...campus(), { id: 'd', ref: 'place:d', kind: 'building', name: 'building  D', parent: 'place:hq', devices: 1 }] });
    expect(opsOf(settleSheet(sheet, half)).ops[0]).toMatchObject({ op: 'place.save', name: 'Floor 1', parent: 'place:d' });

    const whole = placesOf({
      places: [
        ...campus(),
        { id: 'd', ref: 'place:d', kind: 'building', name: 'Building D', parent: 'place:hq', devices: 1 },
        { id: 'd1', ref: 'place:d1', kind: 'floor', name: 'Floor 1', parent: 'place:d', devices: 1 },
      ],
    });
    const settled = settleSheet(sheet, whole);
    expect(opsOf(settled).ops).toEqual([
      { op: 'gear.put', ref: 'gear:1', place: 'place:d1' },
      { op: 'gear.put', ref: 'gear:2', place: 'place:d1' },
    ]);
    expect(settled.last).toEqual({ is: 'place', ref: 'place:d1' });
  });

  it('is never one of a lab that is called the same', () => {
    const sheet = choose(EMPTY_SHEET, [free('gear:1')], { is: 'new', under: null, levels: [{ name: 'Practice', kind: 'building' }] });
    const places = placesOf({ places: [{ id: 'p', ref: 'place:p', kind: 'building', name: 'Practice', lab_id: 'l', devices: 0 }] });
    expect(settleSheet(sheet, places)).toBe(sheet);
  });
});

describe('two switches of one name on the sheet', () => {
  const box = (name: string, on = '') => ({ name, ports: '', on });
  const two = () => {
    let sheet = addBox(addBox(EMPTY_SHEET, box('CAB'), b), box('cab'), b);
    sheet = addBox(sheet, box('LAST', 'CAB 3'), null);
    return sheet;
  };
  const several = (i: number): Applied => ({
    hash: 'h',
    counts: { new: 0, changed: 0, same: 0, stopped: 1 },
    ops: [
      {
        i,
        status: 'stopped',
        problems: [
          {
            level: 'stop',
            code: 'several',
            text: 'Which one?',
            said: 'CAB',
            candidates: [
              { ref: 'gear:for-a-moment', name: 'cab' },
              { ref: 'gear:for-another', name: 'CAB' },
              { ref: 'gear:there', name: 'CAB', line: 'Building A' },
            ],
          },
        ],
      },
    ],
  });
  const words = { isThere: (ref: string) => ref === 'gear:there', textOf: () => 'Building B' };

  it('are told apart by where they stand, and either can be meant', () => {
    const sheet = two();
    const offered = rowProblems(several(3), opsOf(sheet), sheet, words).get('box:3')?.[0]?.candidates ?? [];
    expect(offered).toEqual([
      { ref: 'tmp:box1', name: 'CAB', line: 'line 1 of this page · Building B' },
      { ref: 'tmp:box2', name: 'cab', line: 'line 2 of this page · Building B' },
      { ref: 'gear:there', name: 'CAB', line: 'Building A' },
    ]);
    // One of them can hang on the other, and is never offered itself.
    const own = { ...several(3), ops: several(0).ops };
    expect(rowProblems(own, opsOf(sheet), sheet, words).get('box:1')?.[0]?.candidates?.map((one) => one.ref)).toEqual(['tmp:box2', 'gear:there']);
    const [, second] = offered;
    if (!second) throw new Error('only one was offered');
    const meant = meanBox(sheet, 'box:3', 'CAB', second, true);
    expect(opsOf(meant).ops.at(-1)).toEqual({ op: 'cable.connect', a: 'tmp:box2 3', b: 'tmp:box3' });

    // It waits for the one that was meant, and for no other.
    const made = opsOf(meant);
    const stops = (i: number): Applied => ({ ...several(3), ops: [{ i, status: 'stopped', problems: [{ level: 'stop', code: 'range', text: 'No.' }] }] });
    expect([...stoppedRows(rowProblems(stops(0), made, meant, words))]).toEqual(['box:1']);
    expect([...stoppedRows(rowProblems(stops(1), made, meant, words))]).toEqual(['box:2', 'box:3']);

    // Once that one is off the sheet, its name has to say it again.
    for (const rest of [dropBox(meant, 'box:2'), without(meant, new Set(['box:2']))]) {
      expect(opsOf(rest).ops.at(-1)).toEqual({ op: 'cable.connect', a: 'cab 3', b: 'tmp:box3' });
    }
  });

  it('are pointed out, as is one that is there already, and nothing is stopped by it', () => {
    const found = namesakes(two().boxes, [{ ...thing('gear:9'), name: 'last', hint: '10.0.0.9' }]);
    expect([...found.keys()]).toEqual(['box:2', 'box:3']);
    expect(found.get('box:3')?.text).toBe('last (10.0.0.9) is there already. Saved, this is one more.');
    expect(stoppedRows(new Map([...found].map(([key, problem]) => [key, [problem]])))).toEqual(new Set());
  });

  it('say only what is wrong with the row itself', () => {
    const sheet = choose(EMPTY_SHEET, [free('gear:1')], d);
    const answer: Applied = {
      hash: 'h',
      counts: { new: 0, changed: 0, same: 0, stopped: 2 },
      ops: [
        { i: 0, status: 'stopped', problems: [{ level: 'stop', code: 'same_name', text: 'HQ has a Building D already.' }] },
        { i: 2, status: 'stopped', problems: [{ level: 'stop', code: 'needs_another', text: 'It needs `tmp:new2`.' }] },
      ],
    };
    expect(rowProblems(answer, opsOf(sheet), sheet, words).get('gear:1')?.map((one) => one.code)).toEqual(['same_name']);
  });
});

describe('the names in Site', () => {
  const places = placesOf({ places: campus() });

  it('become places: the one of that name, else one new building for all that say it', () => {
    const things = [
      thing('gear:1', 'building b'),
      thing('gear:2', 'Annex'),
      thing('gear:3', ' annex '),
      thing('gear:4'),
      thing('gear:5', 'Annex', b),
    ];
    const sheet = fromSites(EMPTY_SHEET, things, places);
    expect(opsOf(sheet).ops).toEqual([
      { op: 'place.save', tmp: 'new1', name: 'Annex', kind: 'building', parent: 'place:hq' },
      { op: 'gear.put', ref: 'gear:1', place: 'place:b' },
      { op: 'gear.put', ref: 'gear:2', place: 'tmp:new1' },
      { op: 'gear.put', ref: 'gear:3', place: 'tmp:new1' },
    ]);
    expect(sitesToUse(things)).toEqual({ sites: ['building b', 'Annex'], things: 3 });
  });

  it('never replace what somebody chose already', () => {
    const chosen = choose(EMPTY_SHEET, [free('gear:1')], d);
    expect(fromSites(chosen, [thing('gear:1', 'Annex')], places).chosen.get('gear:1')).toEqual(d);
  });
});
