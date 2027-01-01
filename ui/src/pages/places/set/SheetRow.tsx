/** One row of the sheet: a thing, and the place it has or gets. */

import { Pencil, TriangleAlert, Undo2, X } from 'lucide-react';
import { memo, type Ref } from 'react';
import type { Candidate, GearKind, Op, Problem } from '@/api/types/places/door';
import { IconButton } from '@/design/Button';
import { Checkbox } from '@/design/Checkbox';
import { Icon } from '@/design/Icon';
import { ProblemList } from '../door/Problems';
import type { Choice } from '../pick/choice';
import { PlacePicker, type PlacePickerHandle, type PlacePickerProps } from '../pick/PlacePicker';
import { GEAR_LABELS, gearIcon } from '../shared/kinds';
import { KeepOffMark } from '../shared/state';
import { apart } from '../shared/text';
import { Name } from '../shared/Way';
import { When } from '../shared/When';
import styles from './SetBuildings.module.css';

export interface SheetRowProps {
  row: string;
  /** 1 and up, below the head. */
  index: number;
  name: string;
  kind: GearKind;
  hint: string;
  site: string;
  /** The place as text; empty where it has none. */
  place: string;
  /** The place it had, where that is another. */
  before?: string;
  isChanged: boolean;
  /** Somebody else changed it after it was chosen here. */
  isOvertaken: boolean;
  /** Who that was and when, where that is known. */
  wroteBy?: string;
  wroteAt?: number;
  /** Written down here: not there yet. */
  isBox: boolean;
  isSelected: boolean;
  keepOff: boolean;
  problems?: readonly Problem[];
  /** Set on the one row that is being worked on. */
  picker?: Omit<PlacePickerProps, 'onChange' | 'onEnter' | 'onMove' | 'value'> & {
    value: Choice | null;
    pickerRef: Ref<PlacePickerHandle>;
  };
  on: SheetRowHandlers;
}

export interface SheetRowHandlers extends Record<string, (...args: never[]) => void> {
  open: (row: string) => void;
  take: (row: string, choice: Choice | null) => void;
  enter: (row: string) => void;
  move: (row: string, delta: 1 | -1, extend: boolean) => void;
  select: (row: string, range: boolean) => void;
  restore: (row: string) => void;
  edit: (row: string) => void;
  meant: (row: string, said: string, candidate: Candidate) => void;
  wayOut: (row: string, op: Op) => void;
  left: (row: string, text: string) => void;
}

export const SheetRow = memo(function SheetRow({
  row,
  index,
  name,
  kind,
  hint,
  site,
  place,
  before,
  isChanged,
  isOvertaken,
  wroteBy,
  wroteAt,
  isBox,
  isSelected,
  keepOff,
  problems,
  picker,
  on,
}: SheetRowProps) {
  return (
    <div
      role="row"
      aria-rowindex={index + 1}
      aria-selected={isSelected}
      className={styles.row}
      data-row={row}
      data-active={picker ? '' : undefined}
      data-changed={isChanged || undefined}
      data-selected={isSelected || undefined}
    >
      <span role="cell" className={styles.check}>
        <Checkbox
          // With the keyboard, Shift and an arrow select: forty stops of the
          // Tab key between the field and Save would help nobody.
          tabIndex={-1}
          aria-label={`Select ${apart(name)}`}
          checked={isSelected}
          onChange={() => undefined}
          onClick={(event) => on.select(row, event.shiftKey)}
        />
      </span>
      <span role="cell" className={styles.name} onClick={(event) => on.select(row, event.shiftKey)}>
        <Icon icon={gearIcon(kind)} size={14} className={styles.kindIcon} label={GEAR_LABELS[kind]} />
        <span className={styles.nameText} title={apart(name)}>
          <Name>{name}</Name>
        </span>
        {keepOff && <KeepOffMark />}
        {isBox && <span className={styles.new}>new</span>}
        <span className={styles.hintBelow}>{hint}</span>
      </span>
      <span role="cell" className={styles.hint} title={hint}>
        {hint}
      </span>
      <span role="cell" className={styles.site} title={site ? `Site: ${site}` : undefined}>
        <Name>{site}</Name>
      </span>
      <span role="cell" className={styles.place}>
        {picker ? (
          <PlacePicker
            {...picker}
            ref={picker.pickerRef}
            aria-label={`Place of ${apart(name)}`}
            onChange={(choice) => on.take(row, choice)}
            onEnter={() => on.enter(row)}
            onMove={(delta, extend) => on.move(row, delta, extend)}
            onLeave={(text) => on.left(row, text)}
          />
        ) : (
          <button
            type="button"
            tabIndex={-1}
            className={styles.placeText}
            aria-label={`Place of ${apart(name)}: ${place ? apart(place) : 'none yet'}`}
            title={place ? apart(place) : undefined}
            onClick={() => on.open(row)}
          >
            {place ? <Name>{place}</Name> : <span className={styles.none}>No place yet</span>}
          </button>
        )}
        {before !== undefined && (
          <span className={styles.before}>
            was <Name>{before}</Name>
          </span>
        )}
      </span>
      <span role="cell" className={styles.end}>
        {isBox && (
          <IconButton size="sm" tabIndex={-1} icon={Pencil} aria-label={`Edit ${apart(name)}`} onClick={() => on.edit(row)} />
        )}
        {(isBox || isChanged) && (
          <IconButton
            size="sm"
            tabIndex={-1}
            icon={isBox ? X : Undo2}
            aria-label={isBox ? `Leave out ${apart(name)}` : `Leave ${apart(name)} as it was`}
            onClick={() => on.restore(row)}
          />
        )}
      </span>
      {isOvertaken && (
        <div role="cell" className={styles.overtaken}>
          <Icon icon={TriangleAlert} size={14} />
          <span>
            {before === undefined ? 'It was taken out of its place' : 'Its place was changed'} after you chose
            {wroteBy !== undefined && wroteAt !== undefined && (
              <>
                : <Name>{wroteBy}</Name>, <When at={wroteAt} how="lately" />
              </>
            )}
            . Saving puts your choice in its place.
          </span>
        </div>
      )}
      {problems && problems.length > 0 && (
        <div role="cell" className={styles.problems}>
          <ProblemList
            problems={problems}
            onMeant={(said, candidate) => on.meant(row, said, candidate)}
            onWayOut={(op) => on.wayOut(row, op)}
          />
        </div>
      )}
    </div>
  );
});
