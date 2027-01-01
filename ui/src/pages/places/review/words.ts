/** What is done with a finding, and what the message says of it. */

import type { Finding } from '@/api/types/places/review';
import { plural } from '@/lib/format';

/** The words of spec-physical.md, "Written and seen", as chips say them. */
const WORDS: Record<string, string> = {
  moved: 'Moved',
  other_thing: 'Another thing',
  nothing_there: 'Nothing there',
  not_written: 'Not written',
  same_name: 'One name twice',
  site_differs: 'Site says otherwise',
  device_gone: 'Device gone',
  site_without_building: 'Site without a building',
};

/** A word that came with a later delivery is read as it stands. */
export function wordLabel(word: string): string {
  const known = WORDS[word];
  if (known) return known;
  const text = word.replaceAll('_', ' ');
  return text.charAt(0).toUpperCase() + text.slice(1);
}

export const LEANS: Record<NonNullable<Finding['leans']>, string> = {
  written: 'Probably the record is right.',
  seen: 'Probably the network is right.',
  cannot_tell: 'Which is right cannot be told from here.',
};

/** How many are settled at once without being shown first. */
export const AT_ONCE = 20;

export const DO_WORDS = {
  take: (n: number) => `Take what is seen for ${plural(n, 'finding')}`,
  keep: (n: number) => `Keep what is written for ${plural(n, 'finding')}`,
  ignore: (n: number) => `Ignore ${plural(n, 'finding')}`,
} as const;

/** Where the cursor goes when rows are settled: to the next that stays. */
export function nextAfter(keys: readonly string[], settled: ReadonlySet<string>, cursor: string | null): string | null {
  const from = cursor === null ? 0 : keys.indexOf(cursor);
  const stays = (key: string) => !settled.has(key);
  return keys.slice(Math.max(0, from)).find(stays) ?? keys.slice(0, Math.max(0, from)).findLast(stays) ?? null;
}
