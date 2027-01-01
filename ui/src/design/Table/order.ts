/** The order rows stand in, once they are sorted: under headings, and held still. */

/** An order that is kept although the rows were read again. */
export interface HeldOrder {
  /** What was asked for when it was taken: another question has another order. */
  of: string;
  keys: readonly string[];
}

/** `rows` in the held order; those it does not know come last, as they are. */
export function holdOrder<T>(
  rows: readonly T[],
  rowKey: (row: T) => string,
  held: HeldOrder | null,
): readonly T[] {
  if (!held) return rows;
  const at = new Map(held.keys.map((key, index) => [key, index]));
  const last = held.keys.length;
  // `sort` is stable, so the new ones keep the order among themselves.
  return [...rows].sort((a, b) => (at.get(rowKey(a)) ?? last) - (at.get(rowKey(b)) ?? last));
}

interface Grouping<T> {
  of: (row: T) => string;
  order: readonly string[];
}

/** The rows of each group together, the groups in their order. */
export function inGroups<T>(rows: readonly T[], groups: Grouping<T> | undefined): readonly T[] {
  if (!groups) return rows;
  const members = new Map<string, T[]>(groups.order.map((key) => [key, []]));
  for (const row of rows) {
    const key = groups.of(row);
    const group = members.get(key);
    if (group) group.push(row);
    else members.set(key, [row]);
  }
  return [...members.values()].flat();
}

export type TableEntry<T> =
  | { kind: 'heading'; key: string; rows: readonly T[] }
  | { kind: 'row'; row: T; index: number };

/** The lines of the table: each group's heading before its first row. */
export function entriesOf<T>(
  rows: readonly T[],
  groupOf: ((row: T) => string) | undefined,
): { entries: TableEntry<T>[]; entryOfRow: number[] } {
  const entries: TableEntry<T>[] = [];
  const entryOfRow: number[] = [];
  let members: T[] = [];
  let current: string | undefined;
  rows.forEach((row, index) => {
    const key = groupOf?.(row);
    if (key !== undefined && key !== current) {
      current = key;
      members = [];
      entries.push({ kind: 'heading', key, rows: members });
    }
    members.push(row);
    entryOfRow.push(entries.length);
    entries.push({ kind: 'row', row, index });
  });
  return { entries, entryOfRow };
}
