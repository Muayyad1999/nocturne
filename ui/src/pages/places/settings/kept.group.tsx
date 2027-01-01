/** How long a step can be taken back. */

import { NumberSetting } from '@/pages/settings/Connections';
import { Group } from '@/pages/settings/parts';
import type { GroupProps, SettingsGroup } from './PlacesSettings';

function Kept({ value, section, errorFor }: GroupProps) {
  return (
    <Group title="Kept for how long" description="The line in the history, who and when, always stays.">
      <NumberSetting
        label="Steps can be taken back for"
        help="What stood in a record before a step is kept so long. Shorter: old steps can no longer be undone or looked into."
        unit="days"
        min={30}
        max={36500}
        value={value.keep_steps_days}
        saved={section.justSaved === 'keep_steps_days'}
        error={errorFor('keep_steps_days')}
        onCommit={(keep_steps_days) => section.set({ keep_steps_days })}
      />
    </Group>
  );
}

export const group: SettingsGroup = { order: 90, Body: Kept };
