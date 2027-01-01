/**
 * What a search of the device list finds, and what Enter in it opens.
 *
 * The list is generous: `sw12` also shows SW102, and a site or a profile
 * finds its devices. Enter is not, because nobody reads a list they press
 * Enter in: it opens only what was typed, or somebody who has no SW12 works
 * on SW102 without noticing.
 */

import { fuzzyFilter } from '@/lib/fuzzy';
import type { InventoryDevice } from './inventory';

/** Spaces and dashes are how a name is spelled and not which one it is. */
function bare(text: string): string {
  return text.toLowerCase().replace(/[\s\p{Pd}]/gu, '');
}

/** How well `name` holds what was typed, 0 best; null when it does not. */
function held(typed: string, name: string): number | null {
  if (name.toLowerCase() === typed.trim().toLowerCase()) return 0;
  const wanted = bare(typed);
  const at = wanted === '' ? -1 : bare(name).indexOf(wanted);
  if (at < 0) return null;
  if (at > 0) return 3;
  return bare(name) === wanted ? 1 : 2;
}

/**
 * Whether a whole address was typed. It is not a piece of a name then: what
 * discovery found without one is called by its address, or carries it, and
 * 10.0.0.1 is inside of 10.0.0.10.
 */
export function isWholeAddress(typed: string): boolean {
  const text = typed.trim();
  return /^\d{1,3}(\.\d{1,3}){3}$/.test(text) || (/^[\da-f:.]+$/i.test(text) && text.split(':').length > 2);
}

export interface Found {
  /** What to list: the names that hold what was typed, the best first, then the rest. */
  devices: InventoryDevice[];
  /** What Enter opens: the first of the list, or nothing where it is only like what was typed. */
  entered: InventoryDevice | null;
}

export function findDevices(all: readonly InventoryDevice[], typed: string): Found {
  if (typed.trim() === '') return { devices: [...all], entered: null };

  // A whole address is as good as a name, as long as it is one device's.
  const at = all.filter((device) => device.address.toLowerCase() === typed.trim().toLowerCase());
  const theOneAt = at.length === 1 ? at[0] : undefined;
  const ranked = all
    .map((device) => ({ device, rank: held(typed, device.name) }))
    .filter((entry): entry is { device: InventoryDevice; rank: number } => entry.rank !== null)
    // Of two that begin alike the shorter one is closer to what was typed.
    .sort((a, b) => a.rank - b.rank || a.device.name.length - b.device.name.length);
  const named = ranked.map((entry) => entry.device);

  let entered: InventoryDevice | undefined;
  if (ranked[0]?.rank === 0) entered = named[0];
  else if (isWholeAddress(typed)) entered = theOneAt;
  else entered = named[0] ?? theOneAt;

  const exact = new Set([...(entered ? [entered] : []), ...(isWholeAddress(typed) ? at : []), ...named, ...at]);
  const like = fuzzyFilter(all, typed, {
    text: (device) => device.name,
    keywords: (device) => [device.address, device.site, device.role, device.profile, ...device.tags],
  })
    .map((result) => result.item)
    .filter((device) => !exact.has(device));
  return {
    devices: [...exact, ...like],
    entered: entered ?? null,
  };
}
