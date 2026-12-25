import { describe, expect, it } from 'vitest';
import { apart, listed, middle } from './text';

describe('names in a sentence', () => {
  it('do not turn the words around them', () => {
    expect(apart('Closet 2A')).toBe('Closet 2A');
    expect(apart('مبنى ب')).toBe('\u2068مبنى ب\u2069');
    expect(apart('evil\u202Eexe')).toBe('\u2068evil\u202Eexe\u2069');
  });

  it('are listed, a few of them, and the rest counted', () => {
    expect(listed([])).toBe('');
    expect(listed(['A'])).toBe('A');
    expect(listed(['A', 'B'])).toBe('A and B');
    // "and 1 more" is as long as its name.
    expect(listed(['A', 'B', 'C', 'D'])).toBe('A, B, C and D');
    expect(listed(['A', 'B', 'C', 'D', 'E'])).toBe('A, B, C and 2 more');
  });

  it('lose their middle when they are too long, never their end', () => {
    expect(middle('ACCESS-SWITCH-BUILDING-B-FLOOR-2', 13)).toBe('ACCESS…LOOR-2');
    expect([...middle('ACCESS-SWITCH-BUILDING-B-FLOOR-2', 13)]).toHaveLength(13);
    expect(middle('SW-B2', 13)).toBe('SW-B2');
  });
});
