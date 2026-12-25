import { describe, expect, it } from 'vitest';
import { nearest } from './near';

const near = (typed: string, names: string[]) => nearest(typed, names, (name) => name);

describe('a slip of the finger', () => {
  it('finds its name', () => {
    const names = ['SW-CORE', 'SW-CORE-2', 'SW-B2', 'SW-B3', 'Building B', 'Closet 2A'];
    expect(near('SW-COER', names)).toEqual(['SW-CORE']);
    expect(near('SW-CORRE', names)).toEqual(['SW-CORE']);
    expect(near('Buidling B', names)).toEqual(['Building B']);
    expect(near('Closset 2A', names)).toEqual(['Closet 2A']);
  });

  it('never turns one number, or one letter alone, into another', () => {
    expect(near('SW-B9', ['SW-B2', 'SW-B3'])).toEqual([]);
    expect(near('Floor 3', ['Floor 2', 'Floor 13'])).toEqual([]);
    expect(near('Building D', ['Building B', 'Building C'])).toEqual([]);
    expect(near('Closet 2A', ['Closet 2B', 'Closet 2'])).toEqual([]);
    expect(near('Room 12', ['Room 21'])).toEqual([]);
    expect(near('Romo 12', ['Room 12', 'Room 21'])).toEqual(['Room 12']);
    expect(near('SW-1-CORRE', ['SW-1-CORE', 'SW-2-CORE'])).toEqual(['SW-1-CORE']);
  });

  it('says nothing about words too short to be one', () => {
    expect(near('B2', ['B3', 'C2'])).toEqual([]);
    expect(near('', ['A'])).toEqual([]);
  });
});
