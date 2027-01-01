/** The two fields of the tree: a new place's name, and another name for one that is there. */

import { useEffect, useRef, useState, type KeyboardEvent } from 'react';
import type { PlaceKind, Ref } from '@/api/types/places/door';
import { Input } from '@/design/Input';
import { Select } from '@/design/Select';
import { useLate } from '../door/useLate';
import { revOf, usePlaceActions } from '../place/usePlaceActions';
import { cleanName, nameProblem } from '../shared/fold';
import { guessKind, PLACE_KIND_ORDER, PLACE_KINDS } from '../shared/kinds';
import type { Placed } from '../shared/places';
import { isRange, namesOf } from '../shared/range';
import { listed } from '../shared/text';
import styles from './NameField.module.css';

/** What stands in a field for a new place: one name, or as many as its brackets count. */
export function readNames(text: string): { names: string[]; why?: string } {
  const read = namesOf(text);
  if (!read.ok) return { names: [], why: read.why };
  const names = read.names.map(cleanName);
  const why = names.map(nameProblem).find((problem) => problem !== null);
  return why ? { names, why } : { names };
}

const KINDS = PLACE_KIND_ORDER.map((kind) => ({ value: kind, label: PLACE_KINDS[kind].label }));

export interface NewPlaceProps {
  /** What it will be in; null at the top. */
  under: Placed | null;
  onClose: () => void;
  /** What was made, in the order of the names. */
  onMade: (refs: Ref[]) => void;
}

export function NewPlace({ under, onClose, onMade }: NewPlaceProps) {
  const actions = usePlaceActions();
  const [text, setText] = useState('');
  const [kind, setKind] = useState<PlaceKind | null>(null);
  const [wrong, setWrong] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const boxRef = useRef<HTMLDivElement>(null);
  const inputRef = useRef<HTMLInputElement>(null);
  useEffect(() => inputRef.current?.focus(), []);

  const { names, why } = readNames(text);
  const guessed = guessKind(names[0] ?? '', under?.row.kind);
  const shown = kind ?? guessed;
  const isMany = isRange(text) && why === undefined;

  const late = useLate([text, shown], onClose);

  const make = async () => {
    if (busy) return;
    if (why) {
      setWrong(why);
      return;
    }
    setBusy(true);
    const outcome = await actions.make(under, names, shown, late());
    setBusy(false);
    if (outcome.is !== 'done') {
      inputRef.current?.focus();
      return;
    }
    onMade(outcome.applied.ops.map((op) => op.ref).filter((ref) => ref !== undefined));
  };

  const onKeyDown = (event: KeyboardEvent) => {
    if (event.key === 'Enter') void make();
    else if (event.key === 'Escape') onClose();
    else return;
    event.preventDefault();
    event.stopPropagation();
  };

  return (
    <div
      ref={boxRef}
      className={styles.make}
      role="group"
      aria-label={under ? `New place in ${under.row.name}` : 'New place'}
      onKeyDown={onKeyDown}
      onBlur={(event) => {
        // Left empty it was not meant; with a name in it, it waits.
        if (text.trim() === '' && !boxRef.current?.contains(event.relatedTarget)) onClose();
      }}
    >
      <div className={styles.fields}>
        <Input
          ref={inputRef}
          size="sm"
          dir="auto"
          aria-label="Name of the new place"
          aria-describedby="new-place-note"
          placeholder={under ? 'Floor 2, or Floor [0-4]' : 'Building B'}
          invalid={wrong !== null}
          disabled={busy}
          value={text}
          onChange={(event) => {
            setText(event.target.value);
            setWrong(null);
          }}
        />
        <Select
          size="sm"
          className={styles.kind}
          aria-label="Kind of the new place"
          options={KINDS}
          value={shown}
          onChange={(event) => setKind(event.target.value as PlaceKind)}
        />
      </div>
      <p id="new-place-note" className={styles.note} data-wrong={wrong !== null || undefined} aria-live="polite">
        {wrong ??
          (text.trim() === ''
            ? 'Enter makes it. Brackets count: Floor [0-4]'
            : isMany
              ? `Enter makes ${names.length} ${names.length === 1 ? PLACE_KINDS[shown].label : PLACE_KINDS[shown].many}: ${listed(names, 5)}`
              : (why ?? `Enter makes ${PLACE_KINDS[shown].a}`))}
      </p>
    </div>
  );
}

export function RenamePlace({ placed, onClose }: { placed: Placed; onClose: () => void }) {
  const actions = usePlaceActions();
  const { name } = placed.row;
  const [text, setText] = useState(name);
  const [wrong, setWrong] = useState<string | null>(null);
  const inputRef = useRef<HTMLInputElement>(null);
  const done = useRef(false);
  /** As the place was when its name was opened, so that a faster hand is noticed. */
  const rev = useRef<Promise<number | undefined>>(undefined);
  useEffect(() => {
    rev.current = revOf(placed.row.ref);
    inputRef.current?.select();
  }, [placed.row.ref]);

  const late = useLate(text, onClose);

  const save = async () => {
    const next = cleanName(text);
    if (done.current) return;
    if (next === name) {
      onClose();
      return;
    }
    const problem = nameProblem(next);
    if (problem) {
      setWrong(problem);
      return;
    }
    done.current = true;
    const outcome = await actions.rename(placed, next, await rev.current, late());
    if (outcome.is === 'done') onClose();
    else {
      // What was typed stays; the field is where one goes on.
      done.current = false;
      inputRef.current?.focus();
    }
  };

  return (
    <Input
      ref={inputRef}
      size="sm"
      dir="auto"
      autoFocus
      aria-label={`Name of ${name}`}
      invalid={wrong !== null}
      title={wrong ?? undefined}
      value={text}
      onChange={(event) => {
        setText(event.target.value);
        setWrong(null);
      }}
      onKeyDown={(event) => {
        if (event.key === 'Enter') void save();
        else if (event.key === 'Escape') {
          done.current = true;
          onClose();
        } else return;
        event.preventDefault();
        event.stopPropagation();
      }}
      onBlur={() => void save()}
    />
  );
}
