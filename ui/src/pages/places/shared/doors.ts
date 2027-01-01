/** Ways to other pages that not every build has. */

import { DESTINATIONS } from '@/app/destinations';

const discovery = DESTINATIONS.find((entry) => entry.id === 'discovery');

/**
 * Where devices come from: the page that finds them, where this build has
 * one, else the inventory. A door that leads nowhere is worse than none.
 */
export const GET_DEVICES: { to: string; label: string } = discovery
  ? { to: discovery.path, label: 'Find devices' }
  : { to: '/devices', label: 'Add devices' };

export const placePath = (id: string, query = '') => `/places/p/${encodeURIComponent(id)}${query}`;

/** The page of a record, where it has one of its own; nothing for the others. */
export function refPath(ref: string): string | null {
  if (ref.startsWith('place:')) return placePath(ref.slice('place:'.length));
  if (ref.startsWith('gear:dev:')) return `/devices/${encodeURIComponent(ref.slice('gear:dev:'.length))}`;
  return null;
}
