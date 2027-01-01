/**
 * The groups of *Settings → Cameras*. A file `<name>.tsx` beside this one
 * exports `group`; nobody edits a list somebody else has open.
 */

import type { ComponentType } from 'react';

export interface SettingGroup {
  id: string;
  order: number;
  /** A method it needs. */
  requires?: string;
  Body: ComponentType;
}

export const SETTING_GROUPS: readonly SettingGroup[] = Object.values(
  import.meta.glob<SettingGroup>(['./*.tsx', '!./*.test.tsx'], { eager: true, import: 'group' }),
).sort((a, b) => a.order - b.order);
