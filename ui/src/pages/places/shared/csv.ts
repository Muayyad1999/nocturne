/**
 * A list as it leaves the page: a file a spreadsheet opens, or lines to
 * paste. By the same rules as the files the engine writes
 * (`nocturne-cabling/src/escape`): a name is a text, whatever it looks like.
 */

const LINE_END = /\r\n|[\n\r\u000b\u000c\u0085\u2028\u2029]/g;
/** What nobody can see, and what turns the direction of the text after it. */
const UNSEEN = /[\u0000-\u0009\u000e-\u001f\u007f-\u0084\u0086-\u009f\u202a-\u202e\u2066-\u2069\ufdd0-\ufdef\ufffe\uffff]/g;

/** Where a spreadsheet begins to calculate, in letters of either width. */
const CALCULATES = /^\s*[=+\-@＝＋－＠]/;

/**
 * One cell. `=HYPERLINK(…)` would be calculated: an apostrophe before it is
 * how a spreadsheet marks a text. A number stays one, also below zero.
 */
export function csvCell(text: string): string {
  const clean = text.replace(LINE_END, '\n').replace(/\t/g, ' ').replace(UNSEEN, '');
  const calculates = CALCULATES.test(clean);
  const isNumber = /^-\d+(\.\d+)?([eE][+-]?\d+)?$/.test(clean);
  const safe = calculates && !isNumber ? `'${clean}` : clean;
  return /[,;"\n|]/.test(safe) || safe.trim() !== safe ? `"${safe.replace(/"/g, '""')}"` : safe;
}

/** The whole file, with its heads; a spreadsheet reads the letters right by the mark in front. */
export function csvFile(heads: readonly string[], rows: readonly (readonly string[])[]): string {
  const line = (cells: readonly string[]) => (cells.length === 1 && cells[0] === '' ? '""' : cells.map(csvCell).join(','));
  return `\ufeff${[heads, ...rows].map((cells) => `${line(cells)}\r\n`).join('')}`;
}

/**
 * The same to be pasted into a sheet, a mail or a chat: a tab between. What a
 * sheet would calculate is marked here too; `+49 30 1234` stays, because in a
 * mail it is read, and in a sheet it does nothing.
 */
export function pasteText(heads: readonly string[], rows: readonly (readonly string[])[]): string {
  const cell = (text: string) => {
    const clean = text.replace(LINE_END, ' ').replace(/\t/g, ' ').replace(UNSEEN, '');
    return CALCULATES.test(clean) && !/^\s*[+\-＋－][\d\s().,/-]*$/.test(clean) ? `'${clean}` : clean;
  };
  return [heads, ...rows].map((cells) => cells.map(cell).join('\t')).join('\n');
}
