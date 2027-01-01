import { describe, expect, it } from 'vitest';
import { placesOf } from '../shared/places';
import { campus } from '../shared/testing';
import { canTake } from './placeMenu';

describe('a place that is dragged onto another', () => {
  const { byId } = placesOf({ places: campus() });
  const at = (id: string) => {
    const placed = byId.get(id);
    if (!placed) throw new Error(`no place ${id}`);
    return placed;
  };

  it('goes neither into itself nor into what is in it', () => {
    expect(canTake(at('m'), [at('b2')])).toBe(true);
    expect(canTake(at('b2'), [at('b2')])).toBe(false);
    expect(canTake(at('b2a'), [at('b2')])).toBe(false);
    // One of several is enough.
    expect(canTake(at('b2a'), [at('m'), at('b')])).toBe(false);
  });

  it('does not go into what is closed', () => expect(canTake(at('old'), [at('b2')])).toBe(false));
});
