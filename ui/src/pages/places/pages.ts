/**
 * The pages of Places, each found in its own folder: a folder with a `page.ts`
 * is a page, and nothing else has to be changed for it to be reached.
 *
 * What needs a method this build does not answer is not shown at all.
 */

import type { ComponentType } from 'react';
import type { LucideIcon } from '@/design/Icon';

export interface PlacesPage {
  /** The first part of its address after `/places/`. */
  path: string;
  load: () => Promise<{ default: ComponentType }>;
  /** Where it stands among the pages on top; missing: it is reached by a button. */
  tab?: { label: string; order: number };
  /** An RPC method it cannot do without. */
  requires?: string;
  /** A way to begin, for whoever has no places yet. */
  start?: { label: string; hint: string; icon: LucideIcon; order: number };
}

const found = import.meta.glob<{ page: PlacesPage }>('./*/page.ts', { eager: true });

export const PAGES: readonly PlacesPage[] = Object.values(found).map((module) => module.page);

/** Those that this build can answer; none of the others while that is not known. */
export function pagesOf(methods: readonly string[] | undefined): PlacesPage[] {
  return PAGES.filter((page) => page.requires === undefined || methods?.includes(page.requires) === true);
}
