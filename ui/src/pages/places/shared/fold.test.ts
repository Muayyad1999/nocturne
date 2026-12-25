import { describe, expect, it } from 'vitest';
import { doorName, fold, nameProblem, sameDoor, sameFold } from './fold';

describe('a name is found however it is typed', () => {
  // The examples of the engine's own test (`ident/fold.rs`): the two must
  // agree, or a place is found in one of them only.
  it.each([
    ['swb2', 'SW-B2'],
    ['sw b2', 'SW-B2'],
    ['SW_B2', 'sw-b2'],
    ['gebaude', 'Gebäude'],
    ['gebaeude', 'Gebäude'],
    ['Gebäude', 'GEBAEUDE'],
    ['strasse', 'Straße'],
    ['STRASSE 3', 'Straße 3'],
    ['malmo', 'Malmö'],
    ['aarhus', 'Århus'],
    ['kobenhavn', 'København'],
    ['koebenhavn', 'København'],
    ['lodz', 'Łódź'],
    ['istanbul', 'İstanbul'],
    ['etage 3', 'Étage 3'],
    ['room 3', 'Ｒｏｏｍ ３'],
    ['غرفة 3', 'غرفة ٣'],
    ['μονάδα', 'ΜΟΝΆΔΑ'],
    ['building b', 'Building\u200B B\u202E'],
  ])('%s finds %s', (typed, name) => {
    expect(sameFold(typed, name), `${JSON.stringify(fold(typed))} ${JSON.stringify(fold(name))}`).toBe(true);
  });

  it.each([
    ['Room 12', 'Room 1-2'],
    ['Room 12', 'Room 1 2'],
    ['1/0/5', '10/5'],
    ['Floor 1.2', 'Floor 12'],
    ['SW-1', 'SW-11'],
    ['が', 'か'],
    ['', '- -'],
  ])('%s is not %s', (one, other) => {
    expect(sameFold(one, other)).toBe(false);
  });

  it('keeps a separator between two digits, and only there', () => {
    expect(fold('SW-1-2').key).toBe('sw1-2');
    expect(fold('- - ').key).toBe('');
  });
});

describe('two doors', () => {
  it('are one name only when they read alike', () => {
    expect(sameDoor('Building B', ' building  b\n')).toBe(true);
    expect(sameDoor('Closet 2', 'Closet\u200B 2')).toBe(true);
    expect(sameDoor('Room 1-2', 'Room 12')).toBe(false);
    expect(sameDoor('Gebäude', 'Gebaude')).toBe(false);
    expect(doorName('  A \t B ')).toBe('a b');
  });
});

describe('a name', () => {
  it('is something somebody can see, and at most 200 characters', () => {
    expect(nameProblem('Closet 2A')).toBeNull();
    expect(nameProblem('<script>alert(1)</script>')).toBeNull();
    expect(nameProblem('ä'.repeat(200))).toBeNull();
    for (const empty of ['', ' \n', '\u200B\u202E']) expect(nameProblem(empty)).toMatch(/needs a name/);
    expect(nameProblem('a'.repeat(201))).toMatch(/201 characters; 200/);
  });
});
