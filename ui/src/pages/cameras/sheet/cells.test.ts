import { describe, expect, it } from 'vitest';
import { cellOf, paste, pastedCells } from './cells';

describe('a grid to paste into', () => {
  it('leaves one plain text to the cell itself', () => {
    expect(pastedCells('Gate north')).toBeNull();
    expect(pastedCells('Gate north\n')).toBeNull();
  });

  it('takes a column of a spreadsheet, an empty cell in it included', () => {
    expect(pastedCells('Building B\r\n\r\nBuilding C\r\n')).toEqual([['Building B'], [''], ['Building C']]);
  });

  it('lays cells from where they were pasted and counts what reaches over the edge', () => {
    const { values, left } = paste(
      { a: { name: 'old', port: '1' } },
      [
        ['Gate', '7', 'over'],
        ['Yard', '8', ''],
        ['Roof', '9'],
      ],
      { row: 0, column: 0 },
      ['a', 'b'],
      ['name', 'port'],
    );
    expect(cellOf(values, 'a', 'name')).toBe('Gate');
    expect(cellOf(values, 'b', 'port')).toBe('8');
    expect(left).toBe(3);
  });
});
