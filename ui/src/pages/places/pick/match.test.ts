import { describe, expect, it } from 'vitest';
import { placesOf, wayTo, withPlanned } from '../shared/places';
import { campus, row } from '../shared/testing';
import { choiceText, plannedOf } from './choice';
import { certain, choiceOf, type PickLine, pickLines, splitWay, type Wanted } from './match';

const places = placesOf({ places: campus() });

function shown(line: PickLine): string {
  if (line.line === 'nowhere') return `- ${line.nowhere}`;
  if (line.line === 'make') {
    const names = line.levels.map((level) => `${level.name} (${level.kind})`).join(' / ');
    return `+ ${names} in ${line.under ? wayTo(line.under) : 'the top'}`;
  }
  const near = line.because === 'near' ? '? ' : '';
  return near + line.placed.row.name + (line.also ? ` = ${line.also}` : '');
}

const pick = (text: string, more: Partial<Wanted> = {}) =>
  pickLines({ places, text, nowhere: false, ...more }).lines.map(shown);

describe('the picker finds a place', () => {
  it.each([
    ['closet 2a', 'Closet 2A'],
    ['CLOSET2A', 'Closet 2A'],
    ['2a', 'Closet 2A'],
    ['building b / closet 2a', 'Closet 2A'],
    ['b/2a', 'Closet 2A'],
    ['b 2a', 'Closet 2A'],
    ['2a building b', 'Closet 2A'],
    ['hq > building c > floor 1', 'Floor 1'],
    ['mast', 'Hill mast'],
  ])('by %s', (text, name) => {
    expect(pick(text)[0]).toBe(name);
  });

  it('by its old name, its short name and its number, and says by which', () => {
    expect(pick('room 114')[0]).toBe('Closet 2A = Room 114');
    expect(pick('1.07')[0]).toBe('Closet 1 = 1.07');
    // "B" is what Building B is called for short; that is as good as its name.
    expect(pick('b')[0]).toBe('Building B = B');
  });

  it('with one letter, before what only begins with it', () => {
    const three = placesOf({ places: ['A', 'B', 'C'].map((letter) => row(letter, 'building', `Building ${letter}`)) });
    const first = (text: string) => pickLines({ places: three, text, nowhere: false }).lines.map(shown)[0];
    expect([first('b'), first('c'), first('a')]).toEqual(['Building B', 'Building C', 'Building A']);
    const numbered = placesOf({ places: [row('1', 'building', 'Building 1'), row('f', 'floor', 'Floor 2', '1'), row('2', 'building', 'Building 2')] });
    expect(pickLines({ places: numbered, text: '2', nowhere: false }).lines.map(shown)[0]).toBe('Building 2');
  });

  it('puts what was used last first, then the stars, then the tree', () => {
    expect(pick('', { recent: ['place:c1a'], favourites: ['place:c1a', 'place:b2a'] })).toEqual([
      'Closet 1',
      'Closet 2A',
      'HQ',
      'Building B',
      'Floor 2',
      'Building C',
      'Floor 1',
      'Hill mast',
    ]);
    // Of two that fit alike, the one used last.
    expect(pick('floor')[0]).toBe('Floor 2');
    expect(pick('floor', { recent: ['place:c1'] })[0]).toBe('Floor 1');
  });

  it('leaves out closed places and those of a lab, unless the lab is asked about', () => {
    expect(pick('old mill', { make: false })).toEqual([]);
    expect(pick('closet 1', { make: false })).toEqual(['Closet 1']);
    expect(pick('closet 1', { make: false, lab: 'demo' })).toEqual(['Closet 1']);
    expect(pick('building', { make: false, lab: 'demo' })).toEqual([]);
  });

  it('says how many more there are than it lists', () => {
    const many = placesOf({ places: Array.from({ length: 80 }, (_, at) => row(`r${at}`, 'room', `Room ${at + 100}`)) });
    const picked = pickLines({ places: many, text: 'room', make: false, nowhere: false, most: 50 });
    expect([picked.lines.length, picked.more]).toEqual([50, 30]);
  });
});

describe('the picker offers to make a place', () => {
  it('with the kind of each level, only the missing ones, under what is there', () => {
    expect(pick('Building D / Floor 1')).toEqual(['+ Building D (building) / Floor 1 (floor) in HQ', '+ Building D (building) / Floor 1 (floor) in the top']);
    expect(pick('Building B / Floor 3 / Closet 3A')).toEqual(['+ Floor 3 (floor) / Closet 3A (closet) in HQ / Building B']);
  });

  it('never where something is called that already', () => {
    expect(pick('building b').some((line) => line.startsWith('+'))).toBe(false);
    expect(pick('building b / floor 2').some((line) => line.startsWith('+'))).toBe(false);
  });

  it('after the names nearly like it, so nobody makes Buidling B beside Building B', () => {
    const lines = pick('Buidling B');
    expect(lines[0]).toBe('? Building B');
    expect(lines[1]).toMatch(/^\+ Buidling B/);
  });

  it('before a name in which the number goes on: Building 1 is not Building 10', () => {
    const ten = placesOf({ places: [row('10', 'building', 'Building 10'), row('d', 'building', 'Block Delta')] });
    const lines = (text: string) => pickLines({ places: ten, text, nowhere: false }).lines.map(shown);
    expect(lines('Building 1')).toEqual(['+ Building 1 (building) in the top', 'Building 10']);
    expect(lines('Block D')).toEqual(['+ Block D (building) in the top', 'Block Delta']);
    // A word that is still being typed is a beginning like any other.
    expect(lines('Buil')[0]).toBe('Building 10');
    expect(lines('Block De')[0]).toBe('Block Delta');
  });

  it('in the building that was chosen last, when a floor is typed alone', () => {
    expect(pick('Floor 9')[0]).toMatch(/^\+ Floor 9 \(floor\)/);
    expect(pick('Floor 9', { beside: places.byId.get('c1a') })[0]).toBe('+ Floor 9 (floor) in HQ / Building C');
    expect(pick('Closet 9', { beside: places.byId.get('c1a') })[0]).toBe('+ Closet 9 (closet) in HQ / Building C / Floor 1');
  });

  it('with the kind somebody chose instead', () => {
    expect(pick('Building D / Floor 1', { kinds: { 1: 'room' } })[0]).toBe('+ Building D (building) / Floor 1 (room) in HQ');
  });

  it('and says why where the text cannot be a place', () => {
    const picked = pickLines({ places, text: 'Floor [5-9]', nowhere: false });
    expect(picked.lines).toEqual([]);
    expect(picked.why).toMatch(/one place/);
    expect(pickLines({ places, text: 'x'.repeat(201), nowhere: false }).why).toMatch(/201 characters/);
  });

  it('finds what another row is about to make, and goes on under it', () => {
    const first = pickLines({ places, text: 'Building D', nowhere: false }).lines[0];
    if (!first) throw new Error('nothing to make');
    const more = withPlanned(places, plannedOf([choiceOf(first)]));
    const again = pickLines({ places: more, text: 'building d', nowhere: false }).lines;
    expect(again.map(shown)).toEqual(['Building D']);
    expect(again.map(choiceOf)).toEqual([choiceOf(first)]);

    const floor = pickLines({ places: more, text: 'Building D / Floor 1', nowhere: false }).lines[0];
    if (!floor) throw new Error('nothing under it');
    expect(choiceOf(floor)).toEqual({
      is: 'new',
      under: 'place:hq',
      levels: [
        { name: 'Building D', kind: 'building' },
        { name: 'Floor 1', kind: 'floor' },
      ],
    });
    expect(choiceText(choiceOf(floor), places)).toBe('HQ / Building D / Floor 1');
  });
});

describe('it has no place', () => {
  it('is the last answer of the list, and is found by its words', () => {
    const lines = pickLines({ places, text: '' }).lines.map(shown);
    expect(lines.slice(-3)).toEqual(['- virtual', '- cloud', '- moves']);
    expect(pick('cloud', { nowhere: true, make: false })).toEqual(['- cloud']);
    expect(pick('no place', { nowhere: true, make: false })).toEqual(['- virtual', '- cloud', '- moves']);
  });
});

describe('a text left in the field', () => {
  it('is taken only where it names one place without a doubt', () => {
    const left = (text: string) => certain({ places, text });
    expect(left('building b')).toEqual({ is: 'place', ref: 'place:b' });
    expect(left('Building B/Closet 2A')).toEqual({ is: 'place', ref: 'place:b2a' });
    // One of the letters more would be another place: nothing is guessed.
    expect(left('buil')).toBeNull();
    expect(left('Building D')).toBeNull();
    const twins = placesOf({ places: [...campus(), row('c2', 'closet', 'Closet 2A', 'c')] });
    expect(certain({ places: twins, text: 'closet 2a' })).toBeNull();
    expect(certain({ places: twins, text: 'building c / closet 2a' })).toEqual({ is: 'place', ref: 'place:c2' });
  });

  it('is cut at its slashes only where they part words', () => {
    expect(splitWay('Room 1/2')).toEqual(['Room 1/2']);
    expect(splitWay('Room 1/2 / Rack 3')).toEqual(['Room 1/2', 'Rack 3']);
    expect(splitWay('Building B/')).toEqual(['Building B']);
  });
});
