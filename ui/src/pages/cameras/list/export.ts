/** The list as a sheet, as it stands on the screen. */

import type { CameraRow } from '@/api/types/cameras/list';
import type { TableView } from '@/design/Table';
import type { CameraColumn } from '../frame/registry';

/**
 * Comma or semicolon, whichever the spreadsheets of this region take apart:
 * where a decimal number is written with a comma, a comma between cells would
 * cut every figure in two, and the programs there expect a semicolon.
 */
export function separatorOf(locale?: string): ',' | ';' {
  const point = new Intl.NumberFormat(locale)
    .formatToParts(1.5)
    .find((part) => part.type === 'decimal')?.value;
  return point === ',' ? ';' : ',';
}

/**
 * One cell. A name may come from a device or from somebody's list, and a
 * spreadsheet runs what begins with one of these signs, also after a blank:
 * an apostrophe in front makes it a text. Whole numbers stay numbers.
 */
function cell(text: string, separator: string): string {
  const guarded = /^\s*[=+\-@\t\r]/.test(text) ? `'${text}` : text;
  return guarded.includes(separator) || /["\r\n]/.test(guarded)
    ? `"${guarded.replaceAll('"', '""')}"`
    : guarded;
}

/** The rows and columns that are shown, in the order they stand in. */
export function sheetOf(
  rows: readonly CameraRow[],
  columns: readonly CameraColumn[],
  view: TableView,
  only: ReadonlySet<string> | null,
  separator = separatorOf(),
): string {
  const byId = new Map(columns.map((column) => [column.id, column]));
  const byKey = new Map(rows.map((row) => [row.device_id, row]));
  const shown = view.columns.flatMap((id) => byId.get(id) ?? []);
  const lines = [shown.map((column) => cell(column.header, separator)).join(separator)];
  for (const key of view.keys) {
    const row = byKey.get(key);
    if (!row || (only && !only.has(key))) continue;
    lines.push(shown.map((column) => cell(column.text(row), separator)).join(separator));
  }
  // The mark at the beginning tells a spreadsheet that names are in UTF-8.
  return `\uFEFF${lines.join('\r\n')}\r\n`;
}
