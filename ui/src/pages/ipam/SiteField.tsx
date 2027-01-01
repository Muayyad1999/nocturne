/**
 * Where a block or a VLAN belongs: a label of one's own, such as "HQ", or the
 * lab it is in.
 *
 * The engine writes a lab as `lab:<id>`, and that marker is for the machine: a
 * person reads the lab's name. It is not a label either, so it cannot be typed
 * over, or a simulated block would turn up in the real network.
 */

import { Field } from '@/design/Field';
import { Input } from '@/design/Input';
import { labIdOf, siteLabel, type LabNames } from './tree';

export interface SiteFieldProps {
  /** As the engine has it. */
  value: string;
  onChange: (site: string) => void;
  labNames: LabNames;
  /** What is on record stays where it is. */
  fixed?: boolean;
}

export function SiteField({ value, onChange, labNames, fixed = false }: SiteFieldProps) {
  const inLab = labIdOf(value) !== null;
  return (
    <Field label="Site" hint={inLab ? 'Labs keep their own addresses, apart from your network.' : undefined}>
      <Input
        value={inLab ? (siteLabel(value, labNames) ?? '') : value}
        onChange={(event) => onChange(event.target.value)}
        placeholder="HQ"
        disabled={fixed || inLab}
      />
    </Field>
  );
}
