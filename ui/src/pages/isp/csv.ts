/**
 * A table as a file a spreadsheet opens. No React in here.
 *
 * It begins with a byte order mark, or a spreadsheet on Windows reads every
 * Arabic name as noise. And a cell somebody typed is a word and never a
 * formula: one that begins like a formula gets an apostrophe in front, except
 * for a telephone number, which begins with a plus and computes nothing.
 */

const FORMULA = /^[=+\-@\t\r]/;
const TO_QUOTE = /[",\r\n]/;
const PHONE = /^\+[\d\s()./-]+$/;

function cell(value: string | number | null): string {
  const text = value === null ? '' : String(value);
  const safe =
    typeof value === 'string' && FORMULA.test(text) && !PHONE.test(text) ? `'${text}` : text;
  return TO_QUOTE.test(safe) ? `"${safe.replaceAll('"', '""')}"` : safe;
}

export function csvText(
  header: readonly string[],
  rows: readonly (readonly (string | number | null)[])[],
): string {
  return `\ufeff${[header, ...rows].map((row) => row.map(cell).join(',')).join('\r\n')}\r\n`;
}
