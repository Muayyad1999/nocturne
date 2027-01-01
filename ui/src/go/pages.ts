/**
 * The pages of the phone, each found in its own folder: a folder with a
 * `page.ts` is a page. Nothing else has to be changed for a new one.
 */

import type { ComponentType } from 'react';
import type { LucideIcon } from '@/design/Icon';

export interface GoPage {
  /** The first part of its address after `/go/`. */
  path: string;
  load: () => Promise<{ default: ComponentType }>;
  /** An RPC method it cannot do without. */
  requires?: string;
  /** Its button in the bar at the bottom; missing: one gets there from another page. */
  bar?: { label: string; icon: LucideIcon; order: number };
}

const found = import.meta.glob<{ page: GoPage }>('./*/page.ts', { eager: true });

export const GO_PAGES: readonly GoPage[] = Object.values(found).map((module) => module.page);

/** The buttons of the bar: only what this build can do. */
export function barOf(methods: readonly string[] | undefined): GoPage[] {
  return GO_PAGES.filter(
    (page) => page.bar !== undefined && (page.requires === undefined || methods?.includes(page.requires) === true),
  ).sort((a, b) => (a.bar?.order ?? 0) - (b.bar?.order ?? 0));
}
