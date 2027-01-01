/**
 * Things the palette finds besides commands: a camera by its number. Each
 * file here exports `finder`; a build without its method does not ask it.
 */

import type { Command } from '../commands';

export interface Found {
  /** Not answered yet for exactly this text. */
  pending: boolean;
  commands: Command[];
  /** They stand before the commands: a number names a thing, not an action. */
  first: boolean;
}

export interface Finder {
  title: string;
  /** A hook: called in every render, with the empty text while nothing is typed. */
  useFound: (query: string) => Found;
}

export const FINDERS: readonly Finder[] = Object.values(
  import.meta.glob<Finder>(['./*.tsx', '!./*.test.tsx'], { eager: true, import: 'finder' }),
);
