/**
 * Choosing a device of the inventory, by its name.
 *
 * With an empty inventory this was a text field that asked for "an inventory
 * device id", which is what the ledger stores and nothing anybody has. It is
 * a list whatever is in it: the device that is on record stays in it when it
 * cannot be named, or saving something else would take it off; and when there
 * is nothing to choose, the line under it says why and what comes first.
 */

import { Field } from '@/design/Field';
import { Select } from '@/design/Select';
import { useDeviceNamer, useDevices } from './data';

export interface DeviceFieldProps {
  label: string;
  /** What it is for, while there is something to choose. */
  hint: string;
  /** The device's id, or nothing. */
  value: string;
  onChange: (id: string) => void;
}

export function DeviceField({ label, hint, value, onChange }: DeviceFieldProps) {
  const { devices, reading } = useDevices();
  const nameOf = useDeviceNamer();
  const listed = devices ?? [];
  const known = value === '' || listed.some((device) => device.id === value);

  return (
    <Field
      label={label}
      hint={
        devices === null
          ? reading
            ? 'The devices of the inventory are being read.'
            : 'The inventory could not be read, so no other device can be chosen now.'
          : listed.length === 0
            ? 'There is no device in the inventory yet. Add the router under Devices first, then choose it here.'
            : hint
      }
    >
      <Select
        value={value}
        onChange={(event) => onChange(event.target.value)}
        options={[
          { value: '', label: 'None recorded' },
          ...(known ? [] : [{ value, label: nameOf(value) }]),
          ...listed.map((device) => ({ value: device.id, label: device.name })),
        ]}
      />
    </Field>
  );
}
