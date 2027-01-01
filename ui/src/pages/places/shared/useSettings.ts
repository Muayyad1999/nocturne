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

/** `settings.get {section: 'places'}`: the keys that do something already. */
export interface PlacesSettings {
  fill_site: boolean;
  fade_after_days: number;
  keep_steps_days: number;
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
