import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import { GEAR_LABELS, guessKind, KIND_WORDS, nextKind, PLACE_KIND_ORDER, PLACE_KINDS } from './kinds';

const engine = (path: string) =>
  readFileSync(new URL(`../../../../../crates/nocturne-cabling/src/${path}`, import.meta.url), 'utf8');

describe('the kind a new place is assumed to be', () => {
  it('knows the words the engine knows, in its order', () => {
    // The page shows the kind before Enter; the engine assumes one where a
    // paste says none. Two lists that drift apart are two answers.
    const table = /const WORDS[^=]*= &\[([\s\S]*?)\n\];/.exec(engine('ident/kind.rs'))?.[1] ?? '';
    const words = [...table.matchAll(/\("([a-z]+)", PlaceKind::([A-Za-z]+)\)/g)].map((match) => [
      match[1],
      match[2]?.toLowerCase(),
    ]);
    expect(words.length).toBeGreaterThan(40);
    expect(KIND_WORDS).toEqual(words);
  });

  it.each([
    ['Building D', undefined, 'building'],
    ['Gebäude 4', undefined, 'building'],
    ['Gebaeudeteil Nord', undefined, 'building'],
    ['Floor 1', undefined, 'floor'],
    ['2nd floor', undefined, 'floor'],
    ['Closet 2A', undefined, 'closet'],
    ['Server room', undefined, 'closet'],
    ['Store room', undefined, 'store'],
    ['Rack 1', undefined, 'rack'],
    ['Branch 014', undefined, 'site'],
    ['Room 114', undefined, 'room'],
    ['Warehouse', undefined, 'building'],
    ['A', undefined, 'building'],
    ['2', 'building', 'floor'],
    ['114', 'floor', 'room'],
    ['1', 'closet', 'rack'],
    ['North', 'mast', 'area'],
  ] as const)('%s under %s is a %s', (name, parent, kind) => {
    expect(guessKind(name, parent)).toBe(kind);
  });

  it('is changed one after the other, round and round', () => {
    let kind = PLACE_KIND_ORDER[0] ?? 'site';
    for (let i = 0; i < PLACE_KIND_ORDER.length; i++) kind = nextKind(kind, 1);
    expect(kind).toBe(PLACE_KIND_ORDER[0]);
    expect(nextKind('site', -1)).toBe('rack');
    expect(new Set(PLACE_KIND_ORDER)).toEqual(new Set(Object.keys(PLACE_KINDS)));
  });
});

describe('what a thing is called', () => {
  it('is what the engine calls it', () => {
    const table = /gear_kinds! \{([\s\S]*?)\n\}/.exec(engine('model/kinds.rs'))?.[1] ?? '';
    const labels = Object.fromEntries(
      [...table.matchAll(/^\s+[A-Z][A-Za-z]+ "([a-z_]+)" "([^"]+)"/gm)].map((match) => [match[1], match[2]]),
    );
    expect(Object.keys(labels).length).toBeGreaterThan(50);
    expect(GEAR_LABELS).toEqual(labels);
  });
});
