import { describe, expect, it } from 'vitest';
import { csvCell, csvFile, pasteText } from './csv';

describe('a list that leaves the page', () => {
  it('makes no formula of a name', () => {
    expect(csvCell('=HYPERLINK("http://x","SW-1")')).toBe('"\'=HYPERLINK(""http://x"",""SW-1"")"');
    expect(csvCell('+49 30 1234')).toBe("'+49 30 1234");
    expect(csvCell(' @SUM(1)')).toBe("' @SUM(1)");
    expect(csvCell('-12.5')).toBe('-12.5');
  });

  it('keeps a comma, a quote and a line break in their cell', () => {
    expect(csvCell('Room 1, left')).toBe('"Room 1, left"');
    expect(csvCell('the "old" one')).toBe('"the ""old"" one"');
    expect(csvCell('one\r\ntwo')).toBe('"one\ntwo"');
  });

  it('leaves out what turns the direction of the text after it', () => {
    expect(csvCell('SW\u202e1')).toBe('SW1');
  });

  it('has its heads first, and says how its letters are written', () => {
    expect(csvFile(['Name', 'Place'], [['SW-1', 'Gebäude B']])).toBe('\ufeffName,Place\r\nSW-1,Gebäude B\r\n');
    expect(pasteText(['Name', 'Place'], [['SW\t1', 'B']])).toBe('Name\tPlace\nSW 1\tB');
  });

  it('makes no formula where it is pasted either, and leaves a telephone number as one writes it', () => {
    const cells = ['=HYPERLINK("http://x","SW-1")', "+cmd|' /C calc'!A0", '@SUM(1)', '+49 (30) 1234-5', '-60'];
    expect(pasteText(['A'], cells.map((cell) => [cell])).split('\n').slice(1)).toEqual([
      '\'=HYPERLINK("http://x","SW-1")',
      "'+cmd|' /C calc'!A0",
      "'@SUM(1)",
      '+49 (30) 1234-5',
      '-60',
    ]);
  });
});
