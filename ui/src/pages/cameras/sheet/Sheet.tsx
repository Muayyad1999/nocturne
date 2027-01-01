/**
 * A small grid to type into and to paste a column of a spreadsheet into:
 * names of forty cameras, buildings of twelve switches, ports of a box.
 */

import { useId, type ClipboardEvent, type KeyboardEvent, type ReactNode, useRef } from 'react';
import { toast } from '@/design/Toast';
import { SHEET } from '../words/sheet';
import { cellOf, paste, pastedCells, withCell, type SheetValues } from './sheet';
import styles from './Sheet.module.css';

export interface SheetColumn {
  id: string;
  header: string;
  /** In pixels; the others share what is left. */
  width?: number;
  /** Names already in use, offered while typing. */
  suggest?: readonly string[];
  mono?: boolean;
  placeholder?: string;
  inputMode?: 'numeric' | 'decimal';
}

export interface SheetRow {
  key: string;
  /** What the row is about; read with every cell of it. */
  label: string;
  /** Shown before the cells, one for each of `lead`. */
  lead?: readonly ReactNode[];
}

export interface SheetProps {
  'aria-label': string;
  /** Headings of what stands before the cells. */
  lead?: readonly { header: string; width?: number }[];
  columns: readonly SheetColumn[];
  rows: readonly SheetRow[];
  values: SheetValues;
  onChange: (values: SheetValues) => void;
  /** Why a cell was refused: `row column` → the reason. */
  errors?: ReadonlyMap<string, string>;
  disabled?: boolean;
}

export const errorKey = (row: string, column: string) => `${row} ${column}`;

export function Sheet({
  lead = [],
  columns,
  rows,
  values,
  onChange,
  errors,
  disabled,
  ...rest
}: SheetProps) {
  const id = useId();
  const table = useRef<HTMLTableElement>(null);

  const focus = (row: number, column: number) => {
    const input = table.current?.querySelector<HTMLInputElement>(`[data-cell="${row} ${column}"]`);
    input?.focus();
    input?.select();
  };

  const onKeyDown = (event: KeyboardEvent<HTMLInputElement>, row: number, column: number) => {
    if (event.nativeEvent.isComposing || event.altKey || event.ctrlKey || event.metaKey) return;
    // With names on offer the arrows belong to the list of them.
    const offering = Boolean(columns[column]?.suggest?.length);
    if (event.key === 'Enter') focus(event.shiftKey ? row - 1 : row + 1, column);
    else if (event.key === 'ArrowDown' && !offering) focus(row + 1, column);
    else if (event.key === 'ArrowUp' && !offering) focus(row - 1, column);
    else return;
    event.preventDefault();
  };

  const onPaste = (event: ClipboardEvent<HTMLInputElement>, row: number, column: number) => {
    const cells = pastedCells(event.clipboardData.getData('text/plain'));
    if (!cells) return;
    event.preventDefault();
    const pasted = paste(
      values,
      cells,
      { row, column },
      rows.map((one) => one.key),
      columns.map((one) => one.id),
    );
    onChange(pasted.values);
    if (pasted.left > 0) toast.warning(SHEET.left(pasted.left));
  };

  return (
    <div className={styles.scroll}>
      <table
        ref={table}
        className={styles.sheet}
        // Narrower than this it scrolls: a cell one cannot read is no cell.
        style={{ minWidth: [...lead, ...columns].reduce((sum, one) => sum + (one.width ?? 120), 0) }}
        aria-label={rest['aria-label']}>
        <thead>
          <tr>
            {lead.map((column) => (
              <th key={column.header} scope="col" style={{ width: column.width }}>
                {column.header}
              </th>
            ))}
            {columns.map((column) => (
              <th key={column.id} scope="col" style={{ width: column.width }}>
                {column.header}
              </th>
            ))}
          </tr>
        </thead>
        <tbody>
          {rows.map((row, rowIndex) => (
            <tr key={row.key}>
              {lead.map((column, index) => (
                <td key={column.header} className={styles.lead}>
                  {row.lead?.[index]}
                </td>
              ))}
              {columns.map((column, columnIndex) => {
                const error = errors?.get(errorKey(row.key, column.id));
                return (
                  <td key={column.id} className={styles.cell} data-invalid={error ? true : undefined}>
                    <input
                      className={column.mono ? 'mono' : undefined}
                      data-cell={`${rowIndex} ${columnIndex}`}
                      aria-label={`${column.header}, ${row.label}`}
                      aria-invalid={error ? true : undefined}
                      aria-describedby={error ? `${id}-${row.key}-${column.id}` : undefined}
                      list={column.suggest?.length ? `${id}-${column.id}` : undefined}
                      placeholder={column.placeholder}
                      inputMode={column.inputMode}
                      autoComplete="off"
                      spellCheck={false}
                      disabled={disabled}
                      value={cellOf(values, row.key, column.id)}
                      onChange={(event) => onChange(withCell(values, row.key, column.id, event.target.value))}
                      onKeyDown={(event) => onKeyDown(event, rowIndex, columnIndex)}
                      onPaste={(event) => onPaste(event, rowIndex, columnIndex)}
                    />
                    {error && (
                      <span id={`${id}-${row.key}-${column.id}`} className={styles.error} role="alert">
                        {error}
                      </span>
                    )}
                  </td>
                );
              })}
            </tr>
          ))}
        </tbody>
      </table>
      {columns.map((column) =>
        column.suggest?.length ? (
          <datalist key={column.id} id={`${id}-${column.id}`}>
            {column.suggest.map((name) => (
              <option key={name} value={name} />
            ))}
          </datalist>
        ) : null,
      )}
    </div>
  );
}
