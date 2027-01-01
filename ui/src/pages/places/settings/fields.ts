/** Fields of one's own: the key a record keeps a value under. */

import type { OwnField } from '../shared/useSettings';

/** From the name, as far as it has letters a key may have; it stays when the name changes. */
export function keyFor(name: string, fields: readonly OwnField[]): string {
  const taken = new Set(fields.map((field) => field.key));
  const plain = name
    .normalize('NFKD')
    .replace(/\p{M}+/gu, '')
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, '_')
    .replace(/^_+|_+$/g, '')
    .slice(0, 50);
  const first = plain || 'field';
  if (plain && !taken.has(first)) return first;
  for (let n = plain ? 2 : 1; ; n++) if (!taken.has(`${first}_${n}`)) return `${first}_${n}`;
}

/** What is wrong with a field, in words, before it is sent. */
export function fieldProblem(field: OwnField, others: readonly OwnField[]): string | null {
  const name = field.name.trim();
  if (name === '') return 'It needs a name.';
  if ([...name].length > 60) return 'At most 60 letters.';
  if (others.some((one) => one.name.trim().toLowerCase() === name.toLowerCase())) return 'There is a field of this name already.';
  if (field.kind === 'choice' && (field.choices ?? []).length === 0) return 'Say what there is to choose, one a line.';
  return null;
}
