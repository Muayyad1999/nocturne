/** What the list does not say, one question for all the rows alike. */

import { useMemo, useState, type FormEvent } from 'react';
import type { GearKind } from '@/api/types/places/door';
import type { ReadQuestion } from '@/api/types/places/read';
import { Button } from '@/design/Button';
import { Input } from '@/design/Input';
import { Select } from '@/design/Select';
import { plural } from '@/lib/format';
import type { Choice } from '../pick/choice';
import { PlacePicker } from '../pick/PlacePicker';
import { GEAR_LABELS } from '../shared/kinds';
import type { Places } from '../shared/places';
import { Suggest } from '../shared/Suggest';
import { listed } from '../shared/text';
import { suggestHolders } from '../set/hangsOn';
import type { Thing } from '../set/sheet';
import { useThings } from '../set/useThings';
import { answerLabel, givenText, isOpen, rowsText } from './words';
import styles from './paste.module.css';

/** So many questions are asked at once: more at a time is a wall, and one answer often settles others. */
const AT_ONCE = 8;

export interface ListQuestionsProps {
  questions: readonly ReadQuestion[];
  places: Places;
  lab?: string;
  disabled: boolean;
  /** Rows that wait for one of those the questions are about. */
  behind: readonly number[] | null;
  onAnswer: (ask: string, answer: string | null) => void;
  /** Shows the first row a question is about. */
  onRow: (n: number) => void;
}

export function ListQuestions({ questions, places, lab, disabled, behind, onAnswer, onRow }: ListQuestionsProps) {
  const { things } = useThings(places);
  const names = useMemo(() => new Map(things.map((thing) => [thing.ref, thing.name])), [things]);
  const open = questions.filter(isOpen);
  const given = questions.filter((question) => !isOpen(question));
  /** One that was answered and is asked once more. */
  const [again, setAgain] = useState<string | null>(null);
  const named = (answer: string) =>
    answer.startsWith('kind:')
      ? (GEAR_LABELS[answer.slice('kind:'.length) as GearKind] ?? answer)
      : (names.get(answer) ?? places.byRef.get(answer)?.row.name ?? answer);

  if (questions.length === 0) return null;
  const card = (question: ReadQuestion) => (
    <Question
      key={question.ask}
      question={question}
      places={places}
      lab={lab}
      things={things}
      disabled={disabled}
      onRow={onRow}
      onAnswer={(answer) => {
        setAgain(null);
        onAnswer(question.ask, answer);
      }}
    />
  );
  return (
    <section className={styles.questions} aria-label="Questions">
      {open.slice(0, AT_ONCE).map(card)}
      {open.length > AT_ONCE && (
        <p className={styles.quiet}>and {open.length - AT_ONCE} more, when these are answered</p>
      )}
      {open.length > 0 && behind !== null && behind.length > 0 && (
        <p className={styles.quiet}>
          {plural(behind.length, 'more row')} {behind.length === 1 ? 'waits' : 'wait'} only for these: {listed(behind.map(String), 6)}.
        </p>
      )}
      {given.length > 0 && (
        <ul className={styles.given} aria-label="Answered">
          {given.map((question) =>
            question.ask === again ? (
              <li key={question.ask}>{card(question)}</li>
            ) : (
              <li key={question.ask}>
                <span>
                  {question.text} <strong dir="auto">{givenText(question, named)}</strong>
                  <span className={styles.quiet}>
                    {' '}
                    {question.answer === undefined ? '(assumed)' : ''} {rowsText(question)}
                  </span>
                </span>
                <Button size="sm" variant="ghost" disabled={disabled} onClick={() => setAgain(question.ask)}>
                  Change
                </Button>
                {question.answer !== undefined && (
                  <Button size="sm" variant="ghost" disabled={disabled} onClick={() => onAnswer(question.ask, null)}>
                    Take back
                  </Button>
                )}
              </li>
            ),
          )}
        </ul>
      )}
    </section>
  );
}

interface QuestionProps {
  question: ReadQuestion;
  places: Places;
  lab?: string | undefined;
  things: readonly Thing[];
  disabled: boolean;
  onAnswer: (answer: string) => void;
  onRow: (n: number) => void;
}

function Question({ question, places, lab, things, disabled, onAnswer, onRow }: QuestionProps) {
  const { text, answers, free, count, rows } = question;
  const now = question.answer ?? question.taken;
  return (
    <div className={styles.question} role="group" aria-label={text}>
      <p className={styles.asks} dir="auto">
        {text}
      </p>
      {rows[0] !== undefined && (
        <button type="button" className={styles.rowsLink} onClick={() => onRow(rows[0] ?? 0)}>
          {rowsText({ count, rows })}
        </button>
      )}
      <div className={styles.answers}>
        {answers.map((one) => (
          <span key={one.answer} className={styles.answer}>
            <Button
              size="sm"
              disabled={disabled}
              aria-pressed={one.answer === now || undefined}
              onClick={() => onAnswer(one.answer)}
            >
              <span dir="auto">{answerLabel(one, count)}</span>
            </Button>
            {one.line && (
              <span className={styles.quiet} dir="auto">
                {one.line}
              </span>
            )}
          </span>
        ))}
        {free && <Free how={free} places={places} lab={lab} things={things} disabled={disabled} onAnswer={onAnswer} />}
      </div>
    </div>
  );
}

const KINDS = Object.entries(GEAR_LABELS)
  .filter(([kind]) => kind !== 'unknown')
  .sort(([, a], [, b]) => a.localeCompare(b));

/** An answer that is not among those offered. */
function Free({
  how,
  places,
  lab,
  things,
  disabled,
  onAnswer,
}: Pick<QuestionProps, 'places' | 'lab' | 'things' | 'disabled' | 'onAnswer'> & { how: NonNullable<ReadQuestion['free']> }) {
  const [text, setText] = useState('');
  const [place, setPlace] = useState<Choice | null>(null);
  const submit = (event: FormEvent) => {
    event.preventDefault();
    if (text.trim() !== '') onAnswer(`=${text.trim()}`);
  };
  if (how === 'kind') {
    return (
      <Select
        size="sm"
        className={styles.free}
        aria-label="Another kind"
        disabled={disabled}
        value=""
        onChange={(event) => event.target.value !== '' && onAnswer(`kind:${event.target.value}`)}
      >
        <option value="">Another kind…</option>
        {KINDS.map(([kind, label]) => (
          <option key={kind} value={kind}>
            {label}
          </option>
        ))}
      </Select>
    );
  }
  if (how === 'place') {
    return (
      <PlacePicker
        size="sm"
        className={styles.free}
        aria-label="Another place"
        placeholder="Another place"
        places={places}
        lab={lab}
        make={false}
        nowhere={false}
        disabled={disabled}
        value={place}
        onChange={(choice) => {
          setPlace(choice);
          if (choice?.is === 'place') onAnswer(choice.ref);
        }}
      />
    );
  }
  if (how === 'thing') return <AnyThing things={things} disabled={disabled} onAnswer={onAnswer} />;
  return (
    <form className={styles.freeText} onSubmit={submit}>
      <Input
        size="sm"
        className={styles.free}
        aria-label="It should say"
        placeholder="It should say"
        dir="auto"
        disabled={disabled}
        value={text}
        onChange={(event) => setText(event.target.value)}
      />
      <Button size="sm" type="submit" disabled={disabled || text.trim() === ''}>
        Take it
      </Button>
    </form>
  );
}

function AnyThing({ things, disabled, onAnswer }: Pick<QuestionProps, 'things' | 'disabled' | 'onAnswer'>) {
  const [text, setText] = useState('');
  const holders = useMemo(() => things.map(({ name, hint }) => ({ name, hint })), [things]);
  const called = things.filter((thing) => thing.name.toLowerCase() === text.trim().toLowerCase());
  const [only] = called;
  const take = () => {
    if (only && called.length === 1) onAnswer(only.ref);
  };
  return (
    <span className={styles.freeText}>
      <Suggest
        className={styles.free}
        aria-label="Another thing"
        placeholder="Another thing"
        disabled={disabled}
        value={text}
        onChange={setText}
        suggestions={text.trim() === '' ? [] : suggestHolders(text, holders).map(({ more: _, ...one }) => ({ ...one, text: one.text.trim() }))}
        onEnter={take}
      />
      <Button size="sm" disabled={disabled || called.length !== 1} title={called.length > 1 ? `${called.length} things have this name` : undefined} onClick={take}>
        Take it
      </Button>
    </span>
  );
}
