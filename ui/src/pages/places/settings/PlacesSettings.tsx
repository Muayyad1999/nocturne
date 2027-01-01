/**
 * Settings → Places. Each group is a file of its own beside this one
 * (`*.group.tsx`), so a delivery that brings settings adds a file. A setting
 * stands here only once it does something.
 */

import type { ComponentType } from 'react';
import { ErrorState } from '@/design/ErrorState';
import { Skeleton } from '@/design/Skeleton';
import { type SettingsSectionState, useSettingsSection } from '@/pages/settings/parts';
import settings from '@/pages/settings/Settings.module.css';
import type { PlacesSettings as Values } from '../shared/useSettings';

export interface GroupProps {
  value: Values;
  section: SettingsSectionState<Values>;
  /** What was wrong with a value of this key. */
  errorFor: (key: string) => string | undefined;
}

export interface SettingsGroup {
  order: number;
  Body: ComponentType<GroupProps>;
}

const GROUPS = Object.values(import.meta.glob<{ group: SettingsGroup }>('./*.group.tsx', { eager: true }))
  .map((module) => module.group)
  .sort((a, b) => a.order - b.order);

export function PlacesSettings() {
  const section = useSettingsSection<Values>('places');
  const { value } = section;
  if (section.error && !value) {
    return <ErrorState title="These settings could not be read" error={section.error} onRetry={section.refetch} />;
  }
  if (!value) return <Skeleton height={260} shape="block" />;
  const errorFor = (key: string) => (section.saveError?.key === key ? section.saveError.message : undefined);
  return (
    <div className={settings.stack}>
      {GROUPS.map(({ order, Body }) => (
        <Body key={order} value={value} section={section} errorFor={errorFor} />
      ))}
    </div>
  );
}
