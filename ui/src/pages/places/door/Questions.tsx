/**
 * The one dialog a step may need: what was meant, why it is done all the
 * same, or whether it is still wanted. It shows one question and takes one
 * answer; what comes back from the door is shown in the same dialog.
 */

import { useState } from 'react';
import type { Candidate, Op, Problem } from '@/api/types/places/door';
import { Button } from '@/design/Button';
import { Dialog } from '@/design/Dialog';
import { Field } from '@/design/Field';
import { Input } from '@/design/Input';
import { plural } from '@/lib/format';
import { Name } from '../shared/Way';
import { When } from '../shared/When';
import { meaning, onlyReasons, wantReason, withoutStopped, withWayOut } from './answers';
import { ProblemList } from './Problems';
import { answer, type Question, useQuestion } from './question';
import styles from './Questions.module.css';

/** The most lines shown: beyond it nobody reads them one by one. */
const SHOWN = 30;

export function Questions() {
  const { question, busy } = useQuestion();
  if (!question) return null;
  return <Asked key={keyOf(question)} question={question} busy={busy} />;
}

/** Another answer of the door is another question: its fields start empty. */
const keys = new WeakMap<Question, number>();
let next = 0;
function keyOf(question: Question): number {
  let key = keys.get(question);
  if (key === undefined) {
    key = next++;
    keys.set(question, key);
  }
  return key;
}

function Asked({ question, busy }: { question: Question; busy: boolean }) {
  const [why, setWhy] = useState('');
  const { title, ops, applied, moved, goes } = question;
  const no = () => answer(null);

  if (moved) {
    return (
      <Dialog
        open
        onClose={no}
        title="Somebody was faster"
        description={`${title}: this was changed after you looked at it.`}
        footer={
          <>
            <Button onClick={no}>Leave it as it is now</Button>
            <Button
              variant="primary"
              data-autofocus=""
              loading={busy}
              onClick={() => answer({ ops: ops.map(withoutRev) })}
            >
              Do it all the same
            </Button>
          </>
        }
      >
        <ul className={styles.rows}>
          {moved.map((row) => (
            <li key={row.ref}>
              <Name>{row.name}</Name>
              <span className={styles.by}>
                {row.by ? ` ${row.by}` : ' somebody'}
                {row.at !== undefined && (
                  <>
                    , <When at={row.at} how="lately" />
                  </>
                )}
              </span>
            </li>
          ))}
        </ul>
      </Dialog>
    );
  }

  if (goes || !applied) {
    return (
      <Dialog
        open
        onClose={no}
        title={title}
        description={
          goes?.by === 'undo'
            ? 'This goes for good: no history has the text of a code or a password.'
            : goes?.forGood.length
              ? 'Undo brings back everything but the codes and passwords.'
              : 'Undo brings it back.'
        }
        footer={
          <>
            <Button onClick={no}>Cancel</Button>
            <Button variant="danger" loading={busy} onClick={() => answer({ ops: [...ops] })}>
              {goes?.by === 'undo' ? 'Take it back' : 'Do it'}
            </Button>
          </>
        }
      >
        <ul className={styles.rows}>{[...(goes?.forGood ?? []), ...(goes?.also ?? [])].map((text) => <li key={text}>{text}</li>)}</ul>
      </Dialog>
    );
  }

  const stops = applied.ops.filter((op) => (op.problems ?? []).some((problem) => problem.level !== 'look'));
  // What only builds on another that is stopped is no question of its own.
  const causes = stops.filter((op) => op.problems?.some((problem) => problem.level !== 'look' && problem.code !== 'needs_another'));
  const stopped = causes.length > 0 ? causes : stops;
  const reasons = onlyReasons(applied);
  const others = ops.length - applied.ops.filter((op) => op.status === 'stopped').length;
  const sameForAll = sameProblems(stopped.map((op) => op.problems ?? []));

  const meant = (said: string, candidate: Candidate, problem: Problem) => {
    // Those that were asked the very same: the port 5 of another switch was not.
    const at = stopped.filter((op) => op.problems?.some((other) => other.text === problem.text)).map((op) => op.i);
    answer({ ops: meaning(ops, said, candidate.ref, at) });
  };
  const wayOut = (i: number) => (way: Op, label: string) => {
    // Taken out of service is not removed, and merged is not renamed.
    const isOther = way.op !== ops[i]?.op && (way.op === 'gear.retire' || way.op === 'place.merge');
    answer({ ops: withWayOut(ops, i, way), ...(isOther ? { instead: label } : {}) });
  };

  return (
    <Dialog
      open
      onClose={no}
      title={title}
      description={
        reasons
          ? 'It can be done with a reason. The reason is kept with it.'
          : stopped.length === 1
            ? 'Nothing was changed yet: one thing is in the way.'
            : `Nothing was changed yet: ${plural(stopped.length, 'thing')} are in the way.`
      }
      footer={
        <>
          <Button onClick={no}>Cancel</Button>
          {!reasons && others > 0 && stops.length < ops.length && (
            <Button loading={busy} onClick={() => answer({ ops: withoutStopped(ops, applied) })}>
              Do the other {others}
            </Button>
          )}
          {reasons && (
            <Button
              variant="primary"
              loading={busy}
              disabled={why.trim() === ''}
              onClick={() =>
                answer({
                  ops: [...ops],
                  whys: Object.fromEntries(wantReason(applied).map((i) => [i, why.trim()])),
                })
              }
            >
              Do it
            </Button>
          )}
        </>
      }
    >
      <div className={styles.body}>
        {sameForAll ? (
          <ProblemList
            problems={sameForAll}
            disabled={busy}
            onMeant={meant}
            onWayOut={stopped.length === 1 ? wayOut(stopped[0]?.i ?? 0) : undefined}
          />
        ) : (
          stopped
            .slice(0, SHOWN)
            .map((op) => (
              <ProblemList
                key={op.i}
                problems={op.problems ?? []}
                disabled={busy}
                onMeant={meant}
                onWayOut={wayOut(op.i)}
              />
            ))
        )}
        {!sameForAll && stopped.length > SHOWN && (
          <p className={styles.by}>And {stopped.length - SHOWN} more like these.</p>
        )}
        {reasons && (
          <Field label="Why">
            <Input
              data-autofocus=""
              value={why}
              onChange={(event) => setWhy(event.target.value)}
              onKeyDown={(event) => {
                if (event.key !== 'Enter' || why.trim() === '' || busy) return;
                answer({
                  ops: [...ops],
                  whys: Object.fromEntries(wantReason(applied).map((i) => [i, why.trim()])),
                });
              }}
            />
          </Field>
        )}
      </div>
    </Dialog>
  );
}

/** The problems of all, where they are the very same: forty rows, one sentence. */
function sameProblems(all: readonly (readonly Problem[])[]): readonly Problem[] | null {
  const [first] = all;
  if (!first || all.length < 2) return null;
  const text = (problems: readonly Problem[]) => problems.map((problem) => problem.text).join('\n');
  return all.every((problems) => text(problems) === text(first)) ? first : null;
}

/** The same operation, whoever changed the row since. */
function withoutRev(op: Op): Op {
  if (!('rev' in op)) return op;
  const { rev: _, ...rest } = op;
  return rest as Op;
}
