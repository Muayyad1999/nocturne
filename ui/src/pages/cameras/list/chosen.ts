/**
 * Lists of cameras that only live as long as this window: the 57 rows of a
 * list that was just taken in, the 12 names somebody pasted. Their address
 * carries a word and not five hundred ids.
 */

import { create } from 'zustand';
import { readStored, storageKey, writeStored } from '@/lib/storage';

interface Chosen {
  name: string;
  ids: readonly string[];
}

const useChosen = create<{ lists: Readonly<Record<string, Chosen>>; next: number }>(() => ({
  lists: {},
  next: 1,
}));

/** Keeps a list under a word and answers with the address that shows it. */
export function showOnly(name: string, ids: readonly string[]): string {
  const { next } = useChosen.getState();
  useChosen.setState(({ lists }) => ({ lists: { ...lists, [`l${next}`]: { name, ids } }, next: next + 1 }));
  return `/cameras?shown=l${next}&by=none`;
}

export function useChosenList(key: string | undefined): Chosen | undefined {
  return useChosen((state) => (key ? state.lists[key] : undefined));
}

// ---------------------------------------------------- selections with a name

/** A filter somebody gave a name. */
export interface Kept {
  name: string;
  /** The query of its address: `place=Building+B&word=silent`. */
  query: string;
}

const KEPT = storageKey('cameras.kept');

function isKept(value: unknown): value is Kept[] {
  return (
    Array.isArray(value) &&
    value.every((one: unknown) => {
      const { name, query } = (one ?? {}) as Partial<Kept>;
      return typeof name === 'string' && typeof query === 'string';
    })
  );
}

export const useKept = create<{ kept: readonly Kept[] }>(() => ({ kept: readStored(KEPT, isKept) ?? [] }));

function keepAll(kept: readonly Kept[]): void {
  writeStored(KEPT, kept);
  useKept.setState({ kept });
}

/** Keeps it; the same name once more is the new one. */
export function keep(name: string, query: string): void {
  const others = useKept.getState().kept.filter((one) => one.name.toLowerCase() !== name.toLowerCase());
  keepAll([...others, { name, query }].sort((a, b) => a.name.localeCompare(b.name)));
}

export function forgetKept(name: string): void {
  keepAll(useKept.getState().kept.filter((one) => one.name !== name));
}
