/**
 * The tabs on the page of a place, each found in its own folder: a folder with
 * a `tab.ts` is a tab, and a delivery that brings one changes nothing here.
 */

import type { ComponentType } from 'react';
import type { Placed, Places } from '../shared/places';

export interface PlaceTabProps {
  placed: Placed;
  places: Places;
}

export interface PlaceTab {
  id: string;
  label: string;
  order: number;
  load: () => Promise<{ default: ComponentType<PlaceTabProps> }>;
  /** An RPC method it cannot do without. */
  requires?: string;
  /** Whether this place has one: a closet has racks, a campus has none. */
  fits?: (placed: Placed) => boolean;
  /** Stands beside its label. */
  count?: (placed: Placed) => number;
}

const found = import.meta.glob<{ tab: PlaceTab }>('../*/tab.ts', { eager: true });

export const TABS: readonly PlaceTab[] = Object.values(found)
  .map((module) => module.tab)
  .sort((a, b) => a.order - b.order);

export function tabsOf(placed: Placed, methods: readonly string[] | undefined): PlaceTab[] {
  return TABS.filter(
    (tab) =>
      (tab.requires === undefined || methods?.includes(tab.requires) === true) && (tab.fits?.(placed) ?? true),
  );
}
