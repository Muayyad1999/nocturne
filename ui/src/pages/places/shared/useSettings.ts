/** What Places was told in the settings, as far as these pages go by it. */

import { useHasMethod, useRpc } from '@/api/hooks';

export type OwnFieldKind = 'text' | 'number' | 'date' | 'choice' | 'address' | 'person';

/** A field of one's own; a record keeps its value under `key`. */
export interface OwnField {
  key: string;
  name: string;
  kind: OwnFieldKind;
  choices?: string[];
}

/** What a port or a thing may be for; a record keeps its id. */
export interface Use {
  id: string;
  name: string;
}

/** The name of what something is for; one that was taken out of the settings is told by its id. */
export const useName = (id: string, uses: readonly Use[]) => uses.find((use) => use.id === id)?.name ?? id;

/** `settings.get {section: 'places'}`: the keys that do something already. */
export interface PlacesSettings {
  fill_site: boolean;
  fade_after_days: number;
  keep_steps_days: number;
  uses: Use[];
  fields: OwnField[];
}

export function useSettings(): PlacesSettings | undefined {
  const canRead = useHasMethod('settings.get') === true;
  return useRpc<PlacesSettings>(
    'settings.get',
    { section: 'places' },
    { enabled: canRead, invalidateOn: ['settings.changed'] },
  ).data;
}
