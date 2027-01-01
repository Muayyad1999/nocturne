/** Fields of one's own, in a form and as they are read. */

import { Field } from '@/design/Field';
import { Input } from '@/design/Input';
import { Select } from '@/design/Select';
import { dayOf } from './days';
import type { OwnField } from './useSettings';

const text = (value: unknown): string =>
  value === undefined || value === null ? '' : typeof value === 'string' ? value : String(value as number);

/** The values as the form has them, by key. */
export function ownTexts(fields: readonly OwnField[], values: Record<string, unknown> | undefined) {
  return Object.fromEntries(fields.map((field) => [field.key, text(values?.[field.key])]));
}

/** What was changed, as it is sent; nothing where nothing was. */
export function ownChanges(
  fields: readonly OwnField[],
  before: Record<string, unknown> | undefined,
  now: Readonly<Record<string, string>>,
): { fields?: Record<string, unknown> } {
  const changed: Record<string, unknown> = {};
  for (const field of fields) {
    const typed = (now[field.key] ?? '').trim();
    if (typed === text(before?.[field.key])) continue;
    const number = Number(typed.replace(',', '.'));
    changed[field.key] = typed === '' ? null : field.kind === 'number' && Number.isFinite(number) ? number : typed;
  }
  return Object.keys(changed).length > 0 ? { fields: changed } : {};
}

/** As it is read: a day in words, the rest as it was typed. */
export function ownShown(field: OwnField, value: unknown): string {
  const shown = text(value);
  const day = field.kind === 'date' ? /^(\d{4})-(\d{2})-(\d{2})$/.exec(shown) : null;
  return day ? dayOf(new Date(Number(day[1]), Number(day[2]) - 1, Number(day[3])).getTime()) : shown;
}

export interface OwnFieldsProps {
  fields: readonly OwnField[];
  values: Readonly<Record<string, string>>;
  onChange: (values: Record<string, string>) => void;
}

export function OwnFields({ fields, values, onChange }: OwnFieldsProps) {
  return fields.map((field) => {
    const value = values[field.key] ?? '';
    const set = (next: string) => onChange({ ...values, [field.key]: next });
    return (
      <Field key={field.key} label={field.name}>
        {field.kind === 'choice' ? (
          <Select
            value={value}
            options={[
              { value: '', label: 'not known' },
              ...[...new Set([...(field.choices ?? []), ...(value ? [value] : [])])].map((one) => ({ value: one, label: one })),
            ]}
            onChange={(event) => set(event.target.value)}
          />
        ) : (
          <Input
            dir="auto"
            type={field.kind === 'date' ? 'date' : 'text'}
            inputMode={field.kind === 'number' ? 'decimal' : undefined}
            mono={field.kind === 'address'}
            maxLength={500}
            value={value}
            onChange={(event) => set(event.target.value)}
          />
        )}
      </Field>
    );
  });
}
