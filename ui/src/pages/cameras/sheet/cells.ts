/** What is typed and pasted into a grid of cells, apart from how it looks. */

export type SheetValues = Readonly<Record<string, Readonly<Record<string, string>>>>;

export function cellOf(values: SheetValues, row: string, column: string): string {
  return values[row]?.[column] ?? '';
}

export function withCell(values: SheetValues, row: string, column: string, text: string): SheetValues {
  return { ...values, [row]: { ...values[row], [column]: text } };
}

/** The cells of a piece of a spreadsheet; null where it is one plain text. */
export function pastedCells(text: string): string[][] | null {
  const lines = text.replace(/\r\n?/g, '\n').replace(/\n+$/, '').split('\n');
  if (lines.length === 1 && !lines[0]?.includes('\t')) return null;
  return lines.map((line) => line.split('\t').map((cell) => cell.trim()));
}

/**
 * Lays pasted cells over the grid from the cell they were pasted into. What
 * reaches over the edge is counted, never silently lost.
 */
export function paste(
  values: SheetValues,
  cells: readonly (readonly string[])[],
  at: { row: number; column: number },
  rows: readonly string[],
  columns: readonly string[],
): { values: SheetValues; left: number } {
  let next = values;
  let left = 0;
  cells.forEach((line, down) => {
    const row = rows[at.row + down];
    line.forEach((cell, across) => {
      const column = columns[at.column + across];
      if (row === undefined || column === undefined) {
        if (cell !== '') left += 1;
      } else {
        next = withCell(next, row, column, cell);
      }
    });
  });
  return { values: next, left };
}
