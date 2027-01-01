import { expect, it } from 'vitest';
import { placesOf } from '../shared/places';
import { campus } from '../shared/testing';
import { topMost } from './usePlaceActions';

it('moves what is in a selected place with it, and never out of it', () => {
  const places = placesOf({ places: campus() });
  const at = (...ids: string[]) => ids.flatMap((id) => places.byId.get(id) ?? []);
  // The closet is two levels below the building: the floor between is not selected.
  expect(topMost(at('b', 'b2a', 'c1')).map((placed) => placed.row.id)).toEqual(['b', 'c1']);
  expect(topMost(at('b2a', 'c1a')).map((placed) => placed.row.id)).toEqual(['b2a', 'c1a']);
});
