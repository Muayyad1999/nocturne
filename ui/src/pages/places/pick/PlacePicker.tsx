/**
 * The field a place is chosen in, wherever that is.
 *
 * One field and a list. What was used last stands first; the whole way is
 * under each name; an old name finds it too. What is not there yet is offered
 * as the last lines, "Make Building D / Floor 1", with the kind assumed for
 * each level: Alt and an arrow change the kind of the level the cursor is in.
 * The very last answer is that the thing has no place at all.
 *
 * It only chooses. What the choice makes true is written by whoever asked, in
 * one step with what goes there ({@link NewPlaces}).
 */

import { ChevronsUpDown, CloudOff, Plus, Star, X } from 'lucide-react';
import {
  useEffect,
  useId,
  useImperativeHandle,
  useMemo,
  useRef,
  useState,
  type KeyboardEvent,
  type Ref as ReactRef,
} from 'react';
import type { PlaceKind, Ref } from '@/api/types/places/door';
import { useFieldControl, useFieldInvalid } from '@/design/Field';
import { Icon } from '@/design/Icon';
import { useLayer } from '@/design/overlay/layers';
import { Portal } from '@/design/overlay/Portal';
import { useFloating } from '@/design/overlay/useFloating';
import { toast } from '@/design/Toast';
import { cx } from '@/lib/cx';
import { nextKind, PLACE_KIND_ORDER, PLACE_KINDS } from '../shared/kinds';
import { above, type Placed, type Places, wayTo } from '../shared/places';
import { apart } from '../shared/text';
import { Name, Way, WayAbove } from '../shared/Way';
import { type Choice, choiceText, NOWHERE_WORDS, sameChoice } from './choice';
import { certain, choiceOf, type MakeLine, type PickLine, pickLines, splitWay, type Wanted } from './match';
import styles from './PlacePicker.module.css';

export interface PlacePickerHandle {
  focus: () => void;
  /** Focuses the field and opens its list: what a press on it does. */
  open: () => void;
}

export interface PlacePickerProps {
  places: Places;
  value: Choice | null;
  /** A line was taken, or the field was emptied (`null`). */
  onChange: (choice: Choice | null) => void;
  /**
   * After Enter took what there was to take: a sheet goes to the next row.
   * `took`: a choice was handed on just now, or a line was pressed. Whoever
   * writes on Enter waits for the next one then: what this press chose has not
   * been seen in the field yet, and `value` is still the one before.
   */
  onEnter?: (took: boolean) => void;
  /** An arrow while the list is closed: a sheet goes to another row; with Shift it selects. */
  onMove?: (delta: 1 | -1, extend: boolean) => void;
  /**
   * Hand on a line that is chosen already too: several rows are meant, and
   * only the one this field stands in has that place.
   */
  forSeveral?: boolean;
  /** What Enter takes while nothing is typed: the place of the row above. */
  offer?: Choice | null;
  recent?: readonly Ref[];
  favourites?: readonly Ref[];
  beside?: Placed;
  /** May a place be made here (yes). */
  make?: boolean;
  /** Is "it has no place" an answer here (yes). */
  nowhere?: boolean;
  lab?: string;
  except?: (placed: Placed) => boolean;
  placeholder?: string;
  clearable?: boolean;
  disabled?: boolean;
  invalid?: boolean;
  size?: 'sm' | 'md';
  id?: string;
  'aria-label'?: string;
  'aria-describedby'?: string;
  className?: string;
  ref?: ReactRef<PlacePickerHandle>;
}

export function PlacePicker({
  places,
  value,
  onChange,
  onEnter,
  onMove,
  forSeveral = false,
  offer = null,
  recent,
  favourites,
  beside,
  make = true,
  nowhere = true,
  lab,
  except,
  placeholder = 'Building, floor or closet',
  clearable = false,
  disabled = false,
  invalid,
  size = 'md',
  className,
  ref,
  ...rest
}: PlacePickerProps) {
  const [open, setOpen] = useState(false);
  /** Null while the field shows what is chosen; a text once somebody types. */
  const [text, setText] = useState<string | null>(null);
  /** -1 while no line is taken by Enter. */
  const [active, setActive] = useState(0);
  const [kinds, setKinds] = useState<Readonly<Record<number, PlaceKind>>>({});
  const [said, setSaid] = useState('');
  const boxRef = useRef<HTMLDivElement>(null);
  const inputRef = useRef<HTMLInputElement>(null);
  const listRef = useRef<HTMLDivElement>(null);
  const listId = useId();
  const fieldInvalid = useFieldInvalid();
  const control = useFieldControl(rest);
  const isInvalid = invalid ?? fieldInvalid;

  const wanted: Wanted = { places, text: text ?? '', recent, favourites, beside, make, nowhere, lab, except, kinds };
  const picked = useMemo(
    () => (open ? pickLines(wanted) : { lines: [], more: 0 }),
    // The object above is made anew each time; these are what is in it.
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [open, places, text, recent, favourites, beside, make, nowhere, lab, except, kinds],
  );
  const { lines } = picked;
  const current = active >= 0 ? lines[Math.min(active, lines.length - 1)] : undefined;
  const optionId = (at: number) => `${listId}-${at}`;

  const close = () => {
    setOpen(false);
    setText(null);
    setKinds({});
    setSaid('');
  };
  const { style } = useFloating(open, boxRef, listRef, { matchWidth: true, offset: 4 });
  useLayer(open, listRef, { onEscape: close, onPressOutside: () => leave(), trigger: boxRef });

  useEffect(() => {
    if (open) listRef.current?.querySelector('[data-active]')?.scrollIntoView({ block: 'nearest' });
  }, [open, current]);

  const show = () => {
    if (disabled || open) return;
    setOpen(true);
    // On what is chosen, else on what is offered, so that arrows go on from
    // there. What is chosen may be too far down to be listed: then no line is
    // taken by Enter, or looking at the list would change the choice.
    const chosen = value ?? offer;
    const at = chosen ? pickLines({ ...wanted, text: '' }).lines.findIndex((line) => sameChoice(choiceOf(line), chosen)) : 0;
    setActive(at);
  };

  useImperativeHandle(ref, () => ({
    focus: () => inputRef.current?.focus(),
    open: () => {
      inputRef.current?.focus();
      show();
    },
  }));

  /** Whether the choice was handed on: one that stands there already is not. */
  const take = (choice: Choice | null): boolean => {
    const isNew = forSeveral || !sameChoice(choice, value);
    if (isNew) onChange(choice);
    close();
    return isNew;
  };

  /** Leaving with a text in the field: taken where it is certain, and else said that it was not. */
  const leave = () => {
    if (text === null) {
      setOpen(false);
      return;
    }
    if (text.trim() === '') take(null);
    else {
      const choice = certain(wanted);
      if (choice) take(choice);
      else {
        close();
        // The text is gone from the field: whoever went on with the mouse
        // would find out when the thing is nowhere.
        toast.info(`“${apart(text.trim())}” was not chosen`, {
          description: 'The place is as it was. Enter, or a press on a line of the list, chooses a place or makes it.',
        });
      }
    }
  };

  const changeKind = (level: number, line: MakeLine, kind: PlaceKind) => {
    setKinds((before) => {
      // What was assumed for the levels above stays as it was shown.
      const shown = Object.fromEntries(line.levels.slice(0, level).map((one, at) => [at, one.kind]));
      return { ...shown, ...before, [level]: kind };
    });
    setSaid(`${apart(line.levels[level]?.name ?? '')}: ${PLACE_KINDS[kind].label}`);
  };

  /** Which of the levels to be made the cursor stands in. */
  const levelAtCursor = (line: MakeLine): number => {
    const typed = text ?? '';
    const caret = inputRef.current?.selectionStart ?? typed.length;
    const parts = splitWay(typed).length;
    const before = Math.max(1, splitWay(`${typed.slice(0, caret)}x`).length);
    return Math.min(line.levels.length - 1, Math.max(0, before - 1 - (parts - line.levels.length)));
  };

  const onKeyDown = (event: KeyboardEvent<HTMLInputElement>) => {
    if (event.nativeEvent.isComposing) return;
    if ((event.ctrlKey || event.metaKey) && !event.altKey) {
      // While somebody types, taking back is of the text. Else these keys are
      // the page's; what stands here with the list open goes along.
      if (event.key.toLowerCase() === 'z' && text !== null) event.stopPropagation();
      if (event.key === 'Enter' && open && text !== null && current) take(choiceOf(current));
      return;
    }
    const arrow = event.key === 'ArrowDown' ? 1 : event.key === 'ArrowUp' ? -1 : 0;
    if (arrow !== 0 && event.altKey) {
      if (!open) show();
      else if (current?.line === 'make') {
        const level = levelAtCursor(current);
        changeKind(level, current, nextKind(current.levels[level]?.kind ?? 'building', arrow));
      }
    } else if (arrow !== 0) {
      if (open) {
        if (lines.length > 0) {
          const from = current ? Math.min(active, lines.length - 1) : arrow === 1 ? -1 : 0;
          setActive((from + arrow + lines.length) % lines.length);
        }
      } else if (onMove) onMove(arrow, event.shiftKey);
      else show();
    } else if (event.key === 'Enter') {
      if (event.repeat) {
        // One press, one row: a key held down would run through all of them.
        event.preventDefault();
        return;
      }
      let took = false;
      if (open && current) took = take(choiceOf(current));
      else if (text !== null && text.trim() === '') took = take(null);
      else if (text !== null) {
        // Nothing fits: it stays, and the list says why.
        event.preventDefault();
        return;
      } else if (open) close();
      else if (value === null && offer) took = take(offer);
      // Nothing to take: it is not our key, a form may want it.
      else if (!onEnter) return;
      onEnter?.(took);
    } else return;
    event.preventDefault();
  };

  const shown = value ? choiceText(value, places) : '';
  const offered = offer && !value && !disabled ? choiceText(offer, places) : null;

  return (
    <>
      <div
        ref={boxRef}
        className={cx(styles.box, className)}
        data-control=""
        data-size={size}
        data-invalid={isInvalid || undefined}
        data-disabled={disabled || undefined}
        data-offered={offered !== null || undefined}
      >
        <input
          {...control}
          ref={inputRef}
          className={styles.input}
          data-control-native=""
          role="combobox"
          aria-expanded={open}
          aria-controls={open ? listId : undefined}
          aria-activedescendant={open && current ? optionId(lines.indexOf(current)) : undefined}
          aria-autocomplete="list"
          aria-invalid={isInvalid || undefined}
          autoComplete="off"
          spellCheck={false}
          dir="auto"
          disabled={disabled}
          placeholder={offered ?? placeholder}
          title={text === null && shown ? apart(shown) : undefined}
          value={text ?? shown}
          onChange={(event) => {
            const next = event.target.value;
            setText(next);
            // A field that was just emptied means "none", until a line is chosen.
            setActive(next.trim() === '' ? -1 : 0);
            setOpen(true);
          }}
          onFocus={(event) => event.currentTarget.select()}
          onPointerDown={show}
          onKeyDown={onKeyDown}
          onBlur={(event) => {
            // The list of kinds is part of the field.
            if (!listRef.current?.contains(event.relatedTarget)) leave();
          }}
        />
        {offered !== null && text === null && (
          <span className={styles.enter} aria-hidden="true">
            Enter
          </span>
        )}
        {clearable && value && !disabled && (
          <button
            type="button"
            className={styles.clear}
            aria-label="Clear the place"
            // Keeps the focus: a press here is not leaving the field.
            onPointerDown={(event) => event.preventDefault()}
            onClick={() => {
              take(null);
              inputRef.current?.focus();
            }}
          >
            <Icon icon={X} size={12} />
          </button>
        )}
        <Icon icon={ChevronsUpDown} size={14} className={styles.chevron} />
      </div>

      {open && (
        <Portal>
          <div
            ref={listRef}
            className={styles.popup}
            style={style}
            // The focus stays in the field while the list is pressed.
            onPointerDown={(event) => event.preventDefault()}
          >
            <div id={listId} role="listbox" aria-label={rest['aria-label'] ?? 'Places'} className={styles.list}>
              {lines.map((line, at) => (
                <Option
                  key={keyOf(line)}
                  id={optionId(at)}
                  line={line}
                  chosen={value !== null && sameChoice(choiceOf(line), value)}
                  active={line === current}
                  onPoint={() => {
                    if (at !== active) setActive(at);
                  }}
                  onTake={() => {
                    take(choiceOf(line));
                    onEnter?.(true);
                  }}
                  onKind={(level, kind) => {
                    if (line.line !== 'make') return;
                    setActive(at);
                    changeKind(level, line, kind);
                    inputRef.current?.focus();
                  }}
                />
              ))}
            </div>
            {picked.more > 0 && <p className={styles.note}>{picked.more} more fit: type on to find one.</p>}
            {picked.why && (
              <p className={styles.note} data-tone="warn">
                {picked.why}
              </p>
            )}
            {lines.length === 0 && !picked.why && (
              <p className={styles.note}>
                {places.all.length === 0 && text === null
                  ? 'No places yet. Type the name of the first one.'
                  : 'No place is called that.'}
              </p>
            )}
            {current?.line === 'make' && (
              <p className={styles.note}>
                <kbd>Alt</kbd> <kbd>↓</kbd> changes the kind
              </p>
            )}
            <span className="visually-hidden" aria-live="polite">
              {said}
            </span>
          </div>
        </Portal>
      )}
    </>
  );
}

function keyOf(line: PickLine): string {
  if (line.line === 'place') return line.placed.row.ref;
  if (line.line === 'nowhere') return `nowhere:${line.nowhere}`;
  return `make:${line.under?.row.ref ?? ''}`;
}

interface OptionProps {
  id: string;
  line: PickLine;
  chosen: boolean;
  active: boolean;
  onPoint: () => void;
  onTake: () => void;
  onKind: (level: number, kind: PlaceKind) => void;
}

function Option({ id, line, chosen, active, onPoint, onTake, onKind }: OptionProps) {
  const option = {
    id,
    role: 'option',
    'aria-selected': chosen,
    'data-active': active || undefined,
    className: styles.option,
    onClick: onTake,
    onPointerMove: onPoint,
  } as const;

  if (line.line === 'nowhere') {
    return (
      <div {...option}>
        <Icon icon={CloudOff} size={14} className={styles.icon} />
        <span className={styles.name}>It has no place: {NOWHERE_WORDS[line.nowhere]}</span>
      </div>
    );
  }

  if (line.line === 'make') {
    return (
      <div {...option}>
        <Icon icon={Plus} size={14} className={styles.icon} />
        <span className={styles.lines}>
          <span className={styles.make}>
            Make{' '}
            {line.levels.map((level, at) => (
              <span key={at} className={styles.level}>
                {at > 0 && <span className={styles.gap}>/</span>}
                <span className={styles.name}>
                  <Name>{level.name}</Name>
                </span>
                <KindOf name={level.name} kind={level.kind} onChange={(kind) => onKind(at, kind)} />
              </span>
            ))}
          </span>
          <span className={styles.way}>
            {line.under ? (
              <>
                in <Way names={[...above(line.under), line.under].map((one) => one.row.name)} />
              </>
            ) : (
              'at the top'
            )}
          </span>
        </span>
      </div>
    );
  }

  const { placed } = line;
  const kind = PLACE_KINDS[placed.row.kind];
  return (
    <div {...option} title={apart(wayTo(placed))}>
      <Icon icon={kind.icon} size={14} className={styles.icon} />
      <span className={styles.lines}>
        <span className={styles.name}>
          {line.because === 'near' && <span className={styles.near}>Did you mean </span>}
          <Name>{placed.row.name}</Name>
          {line.because === 'near' && <span className={styles.near}>?</span>}
        </span>
        <span className={styles.way}>
          {placed.parent ? <WayAbove placed={placed} /> : kind.label}
          {line.also && (
            <>
              {' · also '}
              <Name>{line.also}</Name>
            </>
          )}
        </span>
      </span>
      {placed.planned && <span className={styles.mark}>new</span>}
      {line.because === 'recent' && <span className={styles.mark}>used last</span>}
      {line.because === 'star' && <Icon icon={Star} size={12} className={styles.star} label="With a star" />}
    </div>
  );
}

/** The assumed kind of a level, to be changed with the pointer. */
function KindOf({ name, kind, onChange }: { name: string; kind: PlaceKind; onChange: (kind: PlaceKind) => void }) {
  return (
    <select
      className={styles.kind}
      aria-label={`Kind of ${name}`}
      value={kind}
      tabIndex={-1}
      onClick={(event) => event.stopPropagation()}
      // The list keeps the focus in the field; this control needs its press.
      onPointerDown={(event) => event.stopPropagation()}
      onChange={(event) => onChange(event.target.value as PlaceKind)}
    >
      {PLACE_KIND_ORDER.map((one) => (
        <option key={one} value={one}>
          {PLACE_KINDS[one].label}
        </option>
      ))}
    </select>
  );
}
