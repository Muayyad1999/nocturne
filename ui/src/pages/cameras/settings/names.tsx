import { useState } from 'react';
import { ErrorState } from '@/design/ErrorState';
import { Input } from '@/design/Input';
import { Skeleton } from '@/design/Skeleton';
import { Group, Setting, useSettingsSection } from '@/pages/settings/parts';
import { SETTINGS } from '../words/settings';
import type { SettingGroup } from './groups';

interface CamerasSettings {
  name_pattern?: string;
}

/** What the pattern makes of `Building B`, `Gate` and 3, as the engine fills it in. */
export function exampleOf(pattern: string): string {
  const parts: Record<string, string> = { building: 'Building B', looks_at: 'Gate' };
  return pattern
    .replace(/\{(\w+)(?::(\d))?\}/g, (whole, name: string, digits?: string) =>
      name === 'number' ? '3'.padStart(Number(digits ?? 1), '0') : (parts[name] ?? whole),
    )
    .split(/\s+/)
    .filter(Boolean)
    .join(' ');
}

function Names() {
  const section = useSettingsSection<CamerasSettings>('cameras');
  const [typed, setTyped] = useState<string>();
  if (section.error) {
    return <ErrorState title={SETTINGS.loadFailed} error={section.error} onRetry={section.refetch} />;
  }
  if (section.loading || !section.value) return <Skeleton height={96} shape="block" />;
  const saved = section.value.name_pattern ?? '';
  const pattern = typed ?? saved;
  const commit = () => {
    const next = pattern.trim();
    if (next !== '' && next !== saved) section.set({ name_pattern: next });
    if (next === '') setTyped(undefined);
  };
  return (
    <Group title={SETTINGS.names} description={SETTINGS.namesHelp}>
      <Setting
        label={SETTINGS.pattern}
        help={`${SETTINGS.patternHelp} ${SETTINGS.example(exampleOf(pattern))}`}
        error={section.saveError?.message}
        saved={section.justSaved === 'name_pattern'}
      >
        <Input
          mono
          size="sm"
          aria-label={SETTINGS.pattern}
          invalid={section.saveError !== null}
          value={pattern}
          onChange={(event) => setTyped(event.target.value)}
          onBlur={commit}
          onKeyDown={(event) => {
            if (event.key === 'Enter') event.currentTarget.blur();
          }}
        />
      </Setting>
    </Group>
  );
}

export const group: SettingGroup = { id: 'names', order: 10, requires: 'cameras.list', Body: Names };
