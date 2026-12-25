import { describe, expect, it } from 'vitest';
import { type Choice, NewPlaces, sameChoice } from './choice';

const floor = (kind: 'floor' | 'room' = 'floor'): Choice => ({
  is: 'new',
  under: 'place:hq',
  levels: [
    { name: 'Building D', kind: 'building' },
    { name: 'Floor 1', kind },
  ],
});
const building: Choice = { is: 'new', under: 'place:hq', levels: [{ name: 'building  d', kind: 'building' }] };

describe('new places of one step', () => {
  it('are made once, a parent before what is in it, however many rows name them', () => {
    const made = new NewPlaces();
    const said = [floor(), building, floor('room'), { is: 'place', ref: 'place:c' } as const].map((choice) =>
      made.said(choice as Extract<Choice, { is: 'new' | 'place' }>),
    );
    expect(said).toEqual(['tmp:new2', 'tmp:new1', 'tmp:new2', 'place:c']);
    expect(made.ops).toEqual([
      { op: 'place.save', tmp: 'new1', name: 'Building D', kind: 'building', parent: 'place:hq' },
      { op: 'place.save', tmp: 'new2', name: 'Floor 1', kind: 'floor', parent: 'tmp:new1' },
    ]);
  });

  it('at the top have no parent', () => {
    const made = new NewPlaces();
    made.said({ is: 'new', under: null, levels: [{ name: 'Annex', kind: 'building' }] });
    expect(made.ops).toEqual([{ op: 'place.save', tmp: 'new1', name: 'Annex', kind: 'building' }]);
  });

  it('are one choice whatever kind each row assumed', () => {
    expect(sameChoice(floor(), floor('room'))).toBe(true);
    expect(sameChoice(floor(), building)).toBe(false);
    expect(sameChoice(null, building)).toBe(false);
  });
});
