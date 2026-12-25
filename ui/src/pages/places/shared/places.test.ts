import { describe, expect, it } from 'vitest';
import { buildingOf, isUnder, placesOf, wayTo, withPlanned } from './places';
import { campus, row } from './testing';

describe('the tree', () => {
  it('knows the way to each place, and what is closed because of the place above', () => {
    const places = placesOf({ places: [...campus(), row('attic', 'closet', 'Attic', 'old')] });
    const closet = places.byId.get('b2a');
    if (!closet) throw new Error('no closet');
    expect(wayTo(closet)).toBe('HQ / Building B / Floor 2 / Closet 2A');
    expect(buildingOf(closet)?.row.name).toBe('Building B');
    expect(places.byId.get('attic')?.closed).toBe(true);
    expect(places.byId.get('b2a')?.closed).toBe(false);
    expect(places.top.map((placed) => placed.row.id)).toEqual(['hq', 'm', 'old', 'lab']);
  });

  it('shows a place whose parent is not in the answer, at the top', () => {
    const places = placesOf({ places: [row('x', 'closet', 'Closet X', 'nobody-knows')] });
    expect(places.top.map((placed) => placed.row.name)).toEqual(['Closet X']);
  });

  it('does not hang on two places that name each other', () => {
    const places = placesOf({ places: [row('a', 'room', 'A', 'b'), row('b', 'room', 'B', 'a')] });
    expect(places.all).toHaveLength(2);
  });
});

describe('a place that is chosen and not saved yet', () => {
  it('stands in the tree for the next row, once', () => {
    const under = { under: 'place:hq', levels: [{ name: 'Building D', kind: 'building' as const }] };
    const deeper = { under: 'place:hq', levels: [...under.levels, { name: 'Floor 1', kind: 'floor' as const }] };
    const places = withPlanned(placesOf({ places: campus() }), [under, deeper, under]);
    const made = places.all.filter((placed) => placed.planned);
    expect(made.map(wayTo)).toEqual(['HQ / Building D', 'HQ / Building D / Floor 1']);
    const [building, floor] = made;
    if (!building || !floor) throw new Error('nothing planned');
    expect(isUnder(floor, building)).toBe(true);
    expect(floor.planned?.levels).toHaveLength(2);
  });
});
