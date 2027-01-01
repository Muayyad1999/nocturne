/**
 * The rows of a list, with what becomes of each, and a menu over each column.
 *
 * One stop for the Tab key: the arrows go from cell to cell, Enter or F2 puts
 * a cell right, Delete leaves a row out and takes it back. The buttons of the
 * row one is in come next with Tab; those of the other rows do not.
 */

import { type FocusEvent, useEffect, useEffectEvent, useRef, useState, type KeyboardEvent } from 'react';
import type { ColumnAs, PlacesReading, ReadCell, ReadColumn, ReadRow, RowStatus } from '@/api/types/places/read';
import { Button } from '@/design/Button';
import { Select } from '@/design/Select';
import { formatCount } from '@/lib/format';
import { BECAUSE, columnName, STATUS } from './words';
import styles from './paste.module.css';

/** Rows that were written, or never were rows: they cannot be left out. */
const NOT_TO_LEAVE: readonly RowStatus[] = ['skipped'];

export interface RowsProps {
  reading: PlacesReading;
  rows: readonly ReadRow[];
  disabled: boolean;
  /** The row to go to, and how often it was asked for: pressed twice is twice. */
  goTo: { n: number; times: number } | null;
  onColumn: (index: number, as: ColumnAs | null) => void;
  onCell: (n: number, column: number, text: string | null) => void;
  onLeave: (n: number, leave: boolean) => void;
  onTake: (take: { column: number } | { row: number }, yes: boolean) => void;
}

interface At {
  n: number;
  /** The index of the column; -1: what becomes of the row. */
  column: number;
}

export function Rows({ reading, rows, disabled, goTo, onColumn, onCell, onLeave, onTake }: RowsProps) {
  const { columns, choices } = reading;
  const gridRef = useRef<HTMLTableSectionElement>(null);
  const [at, setAt] = useState<At | null>(null);
  const [editing, setEditing] = useState<At | null>(null);
  const first = rows[0];
  /** Which line one was in: a row that leaves the list leaves one in the next. */
  const [line, setLine] = useState(0);
  const now = at === null ? -1 : rows.findIndex((row) => row.n === at.n);
  if (now >= 0 && now !== line) setLine(now);
  const instead = rows[Math.min(line, rows.length - 1)] ?? first;
  const here: At | null = now >= 0 ? at : instead ? { n: instead.n, column: at?.column ?? -1 } : null;
  const taken = { columns: new Set(choices.take?.columns ?? []), rows: new Set(choices.take?.rows ?? []) };

  const focus = ({ n, column }: At) => gridRef.current?.querySelector<HTMLElement>(`[data-at="${n}:${column}"]`)?.focus();
  const go = (to: At) => {
    setAt(to);
    focus(to);
  };
  useEffect(() => {
    if (!goTo) return;
    const to = { n: goTo.n, column: -1 };
    setAt(to);
    const row = gridRef.current?.querySelector<HTMLElement>(`[data-at="${to.n}:-1"]`);
    row?.scrollIntoView({ block: 'center' });
    row?.focus();
  }, [goTo]);

  /** The focus is in the grid, or was until what had it went or was switched off. */
  const isIn = useRef(false);
  const onBlur = (event: FocusEvent<HTMLElement>) => {
    const { target, relatedTarget } = event;
    if (relatedTarget ? !event.currentTarget.contains(relatedTarget) : target.isConnected && !target.matches(':disabled')) isIn.current = false;
  };
  const stay = useEffectEvent(() => {
    if (!isIn.current || disabled || here === null || (document.activeElement ?? document.body) !== document.body) return;
    go(here);
  });
  useEffect(() => stay(), [rows, disabled]);

  const onKeyDown = (event: KeyboardEvent<HTMLElement>) => {
    // A field or a button in the grid has its own keys.
    if (here === null || !(event.target as HTMLElement).hasAttribute('data-at') || event.ctrlKey || event.metaKey || event.altKey) return;
    const from = rows.findIndex((row) => row.n === here.n);
    const row = rows[from];
    if (!row) return;
    const order = [-1, ...columns.map((column) => column.index)];
    const place = order.indexOf(here.column);
    // In a page that is read from the right, the next column is on the left.
    const isRtl = getComputedStyle(event.currentTarget).direction === 'rtl';
    const side = event.key === 'ArrowRight' ? 1 : event.key === 'ArrowLeft' ? -1 : 0;
    const down = { ArrowDown: 1, ArrowUp: -1, PageDown: 10, PageUp: -10 }[event.key] ?? 0;
    if (side !== 0) {
      const column = order[place + (isRtl ? -side : side)];
      if (column !== undefined) go({ n: here.n, column });
    } else if (down !== 0) {
      const next = rows[Math.min(rows.length - 1, Math.max(0, from + down))];
      if (next) go({ n: next.n, column: here.column });
    } else if (event.key === 'Home') go({ n: event.shiftKey ? (first?.n ?? here.n) : here.n, column: -1 });
    else if (event.key === 'End') go({ n: here.n, column: order.at(-1) ?? -1 });
    else if ((event.key === 'Enter' || event.key === 'F2') && here.column >= 0 && canEdit(row, here.column)) setEditing(here);
    else if (event.key === 'Delete' && !disabled && !NOT_TO_LEAVE.includes(row.status)) onLeave(row.n, row.status !== 'left');
    else return;
    event.preventDefault();
  };
  const canEdit = (row: ReadRow, column: number) =>
    !disabled && !(row.cells.find((cell) => cell.column === column)?.held ?? false);

  return (
    <div className={styles.grid} role="region" aria-label="The list" tabIndex={-1}>
      <table role="grid" aria-rowcount={rows.length + 1} aria-busy={disabled || undefined}>
        <thead>
          <tr>
            <th scope="col" className={styles.what}>
              What becomes of it
            </th>
            {columns.map((column) => (
              <Head
                key={column.index}
                column={column}
                menu={reading.menu}
                disabled={disabled}
                isTaken={taken.columns.has(column.index) || choices.take?.all === true}
                onColumn={onColumn}
                onTake={onTake}
              />
            ))}
          </tr>
        </thead>
        <tbody ref={gridRef} onKeyDown={onKeyDown} onFocus={() => void (isIn.current = true)} onBlur={onBlur}>
          {rows.map((row) => (
            <tr key={row.n} data-status={row.status}>
              <th
                scope="row"
                className={styles.what}
                data-at={`${row.n}:-1`}
                tabIndex={here?.n === row.n && here.column === -1 ? 0 : -1}
                onFocus={(event) => event.target === event.currentTarget && setAt({ n: row.n, column: -1 })}
              >
                <What row={row} isHere={here?.n === row.n} disabled={disabled} isTaken={taken.rows.has(row.n)} onLeave={onLeave} onTake={onTake} />
              </th>
              {columns.length === 0 && <Cells row={row} />}
              {columns.map((column) => {
                const cell = row.cells.find((one) => one.column === column.index);
                const isHere = here?.n === row.n && here.column === column.index;
                const isEditing = editing?.n === row.n && editing.column === column.index;
                return (
                  <td
                    key={column.index}
                    data-at={`${row.n}:${column.index}`}
                    data-label={columnName(column)}
                    data-ask={(cell?.ask !== undefined && row.status === 'ask') || undefined}
                    data-wrong={cell?.problem !== undefined || undefined}
                    data-left={column.as === 'leave' || undefined}
                    tabIndex={isHere ? 0 : -1}
                    onFocus={(event) => event.target === event.currentTarget && setAt({ n: row.n, column: column.index })}
                    onDoubleClick={() => canEdit(row, column.index) && setEditing({ n: row.n, column: column.index })}
                  >
                    {isEditing ? (
                      <Edit
                        label={`${columnName(column)}, row ${row.n}`}
                        text={cell?.text ?? ''}
                        onDone={(text) => {
                          setEditing(null);
                          if (text !== null && text !== (cell?.text ?? '')) onCell(row.n, column.index, text);
                          // After the field is gone, or the focus would go with it.
                          requestAnimationFrame(() => focus({ n: row.n, column: column.index }));
                        }}
                      />
                    ) : (
                      cell && (
                        <Cell
                          cell={cell}
                          isHere={isHere}
                          disabled={disabled}
                          onBack={cell.from === 'you' ? () => onCell(row.n, column.index, null) : undefined}
                        />
                      )
                    )}
                  </td>
                );
              })}
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}

function Head({
  column,
  menu,
  disabled,
  isTaken,
  onColumn,
  onTake,
}: {
  column: ReadColumn;
  menu: PlacesReading['menu'];
  disabled: boolean;
  isTaken: boolean;
  onColumn: RowsProps['onColumn'];
  onTake: RowsProps['onTake'];
}) {
  const name = columnName(column);
  const { field } = column;
  const isField = column.as.startsWith('field:');
  return (
    <th scope="col" data-left={column.as === 'leave' || undefined}>
      <span className={styles.heading} dir="auto" title={column.sample.join('\n') || undefined}>
        {name}
      </span>
      <Select
        size="sm"
        aria-label={`${name} is`}
        title={BECAUSE[column.because]}
        disabled={disabled}
        value={column.as}
        onChange={(event) => onColumn(column.index, event.target.value === '' ? null : event.target.value)}
      >
        {column.offers
          ? column.offers.map((as) => (
              <option key={as} value={as}>
                {offerLabel(as, menu)}
              </option>
            ))
          : menu.map((group) => {
              const options = group.columns.map((one) => (
                <option key={one.as} value={one.as}>
                  {one.label}
                </option>
              ));
              // What stands above all groups has no heading.
              return group.group === '' ? (
                options
              ) : (
                <optgroup key={group.group} label={group.group}>
                  {options}
                </optgroup>
              );
            })}
        {field && !inMenu(`field:${field.key}`, menu) && (
          <optgroup label="A field of its own">
            <option value={`field:${field.key}`}>
              {field.name} ({FIELD_WORDS[field.kind]})
            </option>
          </optgroup>
        )}
        {/* What it is must stand in the field also where the menu does not have it. */}
        {!isOffered(column, menu) && <option value={column.as}>{isField ? column.as.slice('field:'.length) : offerLabel(column.as, menu)}</option>}
        {column.because === 'you' && <option value="">As it was guessed</option>}
      </Select>
      {column.secret && <span className={styles.secret}>Held back: looks like {column.secret}</span>}
      {column.note && <span className={styles.quiet}>{column.note}</span>}
      {(column.differs > 0 || isTaken) && (
        <Button
          size="sm"
          variant="ghost"
          disabled={disabled}
          aria-pressed={isTaken}
          onClick={() => onTake({ column: column.index }, !isTaken)}
        >
          {isTaken ? 'Keep what is written' : `${formatCount(column.differs)} ${column.differs === 1 ? 'differs' : 'differ'}: take the list’s`}
        </Button>
      )}
    </th>
  );
}

const FIELD_WORDS = { text: 'text', number: 'number', date: 'date', choice: 'choice', address: 'address', person: 'person' } as const;

function isOffered(column: ReadColumn, menu: PlacesReading['menu']): boolean {
  if (column.field && column.as === `field:${column.field.key}`) return true;
  return column.offers ? column.offers.includes(column.as) : inMenu(column.as, menu);
}

const inMenu = (as: ColumnAs, menu: PlacesReading['menu']) => menu.some((group) => group.columns.some((one) => one.as === as));

export function offerLabel(as: ColumnAs, menu: PlacesReading['menu']): string {
  if (as.startsWith('vault:')) return `To the vault, as “${as.slice('vault:'.length)}”`;
  for (const group of menu) for (const one of group.columns) if (one.as === as) return one.label;
  return as === 'leave' ? 'Leave it out' : as === 'credentials' ? 'To Credentials' : as;
}

function What({
  row,
  isHere,
  disabled,
  isTaken,
  onLeave,
  onTake,
}: {
  row: ReadRow;
  /** The arrows stand in this row. */
  isHere: boolean;
  disabled: boolean;
  isTaken: boolean;
  onLeave: RowsProps['onLeave'];
  onTake: RowsProps['onTake'];
}) {
  const { sign, word, tone } = STATUS[row.status];
  const problems = (row.problems ?? []).filter((problem) => problem.text !== row.say);
  const differs = row.cells.some((cell) => cell.there !== undefined);
  return (
    <>
      <span className={styles.row}>
        <span className={styles.number}>{row.n}</span>
        <span className={styles.sign} data-tone={tone} role="img" aria-label={word} title={word}>
          {sign}
        </span>
        <span className={styles.say} dir="auto">
          {row.say}
        </span>
      </span>
      {problems.map(({ text, level, code }) => (
        <span key={text} className={styles.problem} data-level={level} data-code={code} dir="auto">
          {text}
        </span>
      ))}
      {(row.pairs ?? []).some((pair) => pair.taken) && (
        <ul className={styles.pairs}>
          {(row.pairs ?? [])
            .filter((pair) => pair.taken)
            .map((pair) => (
              <li key={`${pair.a} ${pair.b}`}>
                {pair.a} to {pair.b}: {pair.taken}
              </li>
            ))}
        </ul>
      )}
      <span className={styles.rowButtons}>
        {!NOT_TO_LEAVE.includes(row.status) && (
          <Button size="sm" variant="ghost" tabIndex={isHere ? 0 : -1} disabled={disabled} onClick={() => onLeave(row.n, row.status !== 'left')}>
            {row.status === 'left' ? 'Take it after all' : 'Leave it out'}
          </Button>
        )}
        {(differs || isTaken) && (
          <Button size="sm" variant="ghost" tabIndex={isHere ? 0 : -1} disabled={disabled} onClick={() => onTake({ row: row.n }, !isTaken)}>
            {isTaken ? 'Keep what is written' : 'Take the list’s'}
          </Button>
        )}
      </span>
    </>
  );
}

/** A whole line: it has no columns, and what it was. */
function Cells({ row }: { row: ReadRow }) {
  return (
    <td dir="auto">
      {row.cells.map((cell) => (
        <Cell key={cell.column} cell={cell} disabled />
      ))}
    </td>
  );
}

function Cell({ cell, isHere = false, disabled, onBack }: { cell: ReadCell; isHere?: boolean; disabled: boolean; onBack?: (() => void) | undefined }) {
  if (cell.held) {
    return <span className={styles.held}>held back: it reads like a password</span>;
  }
  return (
    <>
      <span dir="auto" data-from={cell.from} className={styles.text}>
        {cell.text}
      </span>
      {cell.from === 'above' && <span className={styles.quiet}>as above</span>}
      {cell.means !== undefined && cell.means !== cell.text && (
        <span className={styles.means} dir="auto">
          {cell.means}
        </span>
      )}
      {cell.there !== undefined && (
        <span className={styles.there}>
          {cell.taken ? 'instead of' : 'written:'} <bdi>{cell.there}</bdi>
        </span>
      )}
      {cell.problem && (
        <span className={styles.problem} dir="auto">
          {cell.problem}
        </span>
      )}
      {onBack && (
        <button type="button" className={styles.back} tabIndex={isHere ? 0 : -1} disabled={disabled} onClick={onBack}>
          as it came
        </button>
      )}
    </>
  );
}

function Edit({ label, text, onDone }: { label: string; text: string; onDone: (text: string | null) => void }) {
  const [now, setNow] = useState(text);
  // Leaving the field by Escape removes it, and its blur must not save.
  const isDone = useRef(false);
  const done = (to: string | null) => {
    if (isDone.current) return;
    isDone.current = true;
    onDone(to);
  };
  return (
    <input
      className={styles.edit}
      aria-label={label}
      autoFocus
      dir="auto"
      spellCheck={false}
      value={now}
      onFocus={(event) => event.target.select()}
      onChange={(event) => setNow(event.target.value)}
      onBlur={() => done(now)}
      onKeyDown={(event) => {
        if (event.nativeEvent.isComposing) return;
        if (event.key === 'Enter') done(now);
        else if (event.key === 'Escape') done(null);
        else return;
        event.preventDefault();
        event.stopPropagation();
      }}
    />
  );
}
