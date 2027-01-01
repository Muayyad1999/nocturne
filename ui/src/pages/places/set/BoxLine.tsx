/**
 * "A switch nobody can read", in one line: its name, how many ports, where it
 * is, what it hangs on. Most switches of a campus are of this sort, and one of
 * them must not cost more than one that answers.
 */

import { Plus } from 'lucide-react';
import { useImperativeHandle, useMemo, useRef, useState, type FormEvent, type Ref } from 'react';
import { useRpc } from '@/api/hooks';
import type { Interface, Stored } from '@/api/types/core';
import { Button } from '@/design/Button';
import { Input } from '@/design/Input';
import type { Choice } from '../pick/choice';
import { PlacePicker, type PlacePickerHandle, type PlacePickerProps } from '../pick/PlacePicker';
import { nameProblem } from '../shared/fold';
import { Suggest, type SuggestHandle } from '../shared/Suggest';
import { type Holder, holderIn, suggestHolders, suggestPorts } from './hangsOn';
import type { Box } from './sheet';
import styles from './SetBuildings.module.css';

export interface BoxDraft {
  name: string;
  ports: string;
  on: string;
  place: Choice | null;
}

export const NO_BOX: BoxDraft = { name: '', ports: '', on: '', place: null };

export interface BoxLineHandle {
  focus: () => void;
  /** Puts what is typed on the sheet; false where its name will not do, which is said. */
  add: () => boolean;
}

export interface BoxLineProps {
  draft: BoxDraft;
  onDraft: (draft: BoxDraft) => void;
  onAdd: (box: Omit<Box, 'key'>, place: Choice | null) => void;
  holders: readonly Holder[];
  /** What the picker needs to know, as in the rows. */
  picker: Pick<PlacePickerProps, 'places' | 'recent' | 'favourites' | 'offer' | 'beside'>;
  ref?: Ref<BoxLineHandle>;
}

export function BoxLine({ draft, onDraft, onAdd, holders, picker, ref }: BoxLineProps) {
  const [problem, setProblem] = useState<string | null>(null);
  const nameRef = useRef<HTMLInputElement>(null);
  const placeRef = useRef<PlacePickerHandle>(null);
  const onRef = useRef<SuggestHandle>(null);

  const { name, ports, on, place } = draft;
  const named = useMemo(() => holderIn(on, holders), [on, holders]);
  const interfaces = useRpc<Stored<'interfaces'> | null>(
    'collect.get',
    { id: named?.holder.deviceId, kind: 'interfaces' },
    { enabled: named?.holder.deviceId !== undefined },
  );
  const suggestions = useMemo(
    () =>
      named
        ? suggestPorts(named.rest, named.holder, interfaces.data?.rows as Interface[] | undefined)
        : suggestHolders(on, holders),
    [named, interfaces.data, on, holders],
  );

  const add = (): boolean => {
    const wrong = nameProblem(name);
    setProblem(wrong);
    if (wrong) {
      nameRef.current?.focus();
      return false;
    }
    onAdd({ name, ports, on }, place);
    onDraft(NO_BOX);
    nameRef.current?.focus();
    return true;
  };
  const submit = (event: FormEvent) => {
    event.preventDefault();
    add();
  };
  useImperativeHandle(ref, () => ({ focus: () => nameRef.current?.focus(), add }));

  return (
    <form className={styles.box} aria-label="A switch nobody can read" onSubmit={submit}>
      <span className={styles.boxTitle}>A switch nobody can read</span>
      <Input
        ref={nameRef}
        className={styles.boxName}
        aria-label="Name of the switch"
        aria-describedby={problem ? 'box-problem' : undefined}
        invalid={problem !== null}
        placeholder="Name, as on its label"
        dir="auto"
        value={name}
        onChange={(event) => {
          setProblem(null);
          onDraft({ ...draft, name: event.target.value });
        }}
      />
      <Input
        className={styles.boxPorts}
        aria-label="How many ports"
        placeholder="Ports"
        title="8, or 8p+2c: eight with power and two without"
        value={ports}
        onChange={(event) => onDraft({ ...draft, ports: event.target.value })}
      />
      <PlacePicker
        {...picker}
        ref={placeRef}
        className={styles.boxPlace}
        aria-label="Place of the switch"
        placeholder="Building"
        value={place}
        onChange={(choice) => onDraft({ ...draft, place: choice })}
        onEnter={() => onRef.current?.focus()}
      />
      <Suggest
        ref={onRef}
        className={styles.boxOn}
        aria-label="Hangs on"
        placeholder="Hangs on, e.g. SW-CORE Gi1/0/5"
        value={on}
        suggestions={suggestions}
        onChange={(text) => onDraft({ ...draft, on: text })}
        onEnter={() => void add()}
      />
      <Button type="submit" icon={Plus}>
        Add
      </Button>
      {problem && (
        <span id="box-problem" role="alert" className={styles.boxProblem}>
          {problem}
        </span>
      )}
    </form>
  );
}
