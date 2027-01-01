/** What follows from a place, and how long what is known stays fresh. */

import { Switch } from '@/design/Switch';
import { NumberSetting } from '@/pages/settings/Connections';
import { Group, Setting } from '@/pages/settings/parts';
import type { GroupProps, SettingsGroup } from './PlacesSettings';

const FILL = "Fill the inventory's Site";

function Counts({ value, section, errorFor }: GroupProps) {
  return (
    <Group title="What a place says" description="The inventory has a Site for each device; a place can fill it.">
      <Setting
        narrow
        label={FILL}
        help="When a device gets a place and its Site is empty, the name of the building is written into it, for filters and reports that go by it. You see it before you save, and Undo takes it back."
        error={errorFor('fill_site')}
        saved={section.justSaved === 'fill_site'}
      >
        <Switch aria-label={FILL} checked={value.fill_site} onChange={(event) => section.set({ fill_site: event.target.checked })} />
      </Setting>
      <NumberSetting
        label="The pen fades after"
        help="What somebody wrote and nobody looked at again for so long is shown with a faded pen. Nothing is removed."
        unit="days"
        min={1}
        max={3650}
        value={value.fade_after_days}
        saved={section.justSaved === 'fade_after_days'}
        error={errorFor('fade_after_days')}
        onCommit={(fade_after_days) => section.set({ fade_after_days })}
      />
    </Group>
  );
}

export const group: SettingsGroup = { order: 20, Body: Counts };
