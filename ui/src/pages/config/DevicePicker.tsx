/**
 * Choosing the one device a view is about.
 *
 * The options come from `config.devices`, so what is on offer is exactly
 * what this feature knows about — and a device with nothing stored is
 * offered too, with "never captured" next to its name. Leaving it out would
 * hide precisely the devices somebody needs to go and back up.
 */

import type { ConfigKind, Coverage } from '@/api/types/config';
import { Combobox } from '@/design/Combobox';
import { plural } from '@/lib/format';
import { CAPTURE_WORD, captureState } from './vocab';

export interface DevicePickerProps {
  coverage: Coverage[] | undefined;
  value: string | null;
  onChange: (deviceId: string | null) => void;
  label?: string;
  /** Which of the two histories the versions are counted of. */
  kind?: ConfigKind;
}

export function DevicePicker({
  coverage,
  value,
  onChange,
  label = 'Device',
  kind = 'running',
}: DevicePickerProps) {
  const options = (coverage ?? [])
    .map((row) => ({
      value: row.device_id,
      label: `${row.name}${row.lab ? ' · LAB' : ''} — ${storedWords(row, kind)}`,
    }))
    .sort((a, b) => a.label.localeCompare(b.label));

  return (
    <Combobox
      size="sm"
      aria-label={label}
      placeholder="Choose a device"
      emptyText="No device of that name"
      clearable
      options={options}
      value={value}
      onChange={onChange}
    />
  );
}

/** What is stored of one of a device's two histories, in as few words as fit beside its name. */
function storedWords(row: Coverage, kind: ConfigKind): string {
  if (row[kind]) return plural(row[kind].versions, 'version');
  if (row.absent?.[kind]?.deleted) return 'deleted';
  const state = captureState(row);
  // The other history has something, or had: that says nothing about this one.
  if (state === 'captured' || state === 'deleted') return `no ${kind} configuration`;
  return CAPTURE_WORD[state].toLowerCase();
}
