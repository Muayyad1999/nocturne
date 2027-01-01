/**
 * Writing, as every page of Places does it: at once, with Undo in the message
 * instead of "are you sure" before it.
 *
 * What stops a step is asked where that helps (`Questions`), and handed back
 * where the page shows it beside what was typed (`quiet`).
 */

import { useQueryClient } from '@tanstack/react-query';
import { useMemo } from 'react';
import { create } from 'zustand';
import { invalidateMethods } from '@/api/hooks';
import type { Applied, ApplyParams, Op, Problem, SetParams, SetResult } from '@/api/types/places/door';
import type { KeptRow, Undone } from '@/api/types/places/history';
import { toast } from '@/design/Toast';
import { type Choice, NewPlaces } from '../pick/choice';
import { wroteMyself } from '../shared/useHeld';
import { apart, listed } from '../shared/text';
import { withoutStopped } from './answers';
import { ask, settled } from './question';
import { type MadeStep, steps, useSteps } from './steps';
import { takeBack } from './takeBack';
import { looksOf, type Outcome, stopsOf, write } from './write';

export interface Words<A extends Applied = Applied> {
  /** What it is, for the question and the history: "Move 3 things to Building B". */
  title: string;
  /** What is said when it is written; the title where it is missing. */
  done?: string | ((applied: A) => string);
  /** One more sentence. */
  more?: (applied: A) => string | undefined;
  /** The page shows itself what stopped it, beside what was typed. */
  quiet?: boolean;
  /**
   * It failed, which the caller was told, and was written after all by *Try
   * again* in the message: what the caller does with `done` is still to be done.
   */
  late?: (outcome: Extract<Outcome<A>, { is: 'done' }>) => void;
}

/** How many writes are on their way, over all pages: for "Saving…". */
const useWriting = create<{ count: number }>(() => ({ count: 0 }));

export function useIsWriting(): boolean {
  return useWriting((state) => state.count > 0);
}

/**
 * Writes of which nobody knows whether they arrived. Whoever presses *Save*
 * again means the same one, as with *Try again* in the message: sent as a new
 * one it would be written twice where only the answer got lost.
 *
 * Forgotten after a minute and with every other step: by then the same words
 * can be a new wish, and the answer to the old one would say "saved" of
 * something that is no longer so.
 */
const unsure = new Map<string, { again: () => Promise<Outcome>; at: number }>();
const UNSURE_MS = 60_000;

async function send<A extends Applied>(
  method: string,
  params: { once?: string },
  again?: () => Promise<Outcome<A>>,
): Promise<Outcome<A>> {
  const key = `${method} ${JSON.stringify(params)}`;
  const before = unsure.get(key);
  const same = before && Date.now() - before.at < UNSURE_MS ? (before.again as () => Promise<Outcome<A>>) : undefined;
  const first = again ?? same ?? (() => write<A>(method, params));
  const outcome = await first();
  if (outcome.is !== 'failed') {
    unsure.delete(key);
    return outcome;
  }
  unsure.set(key, { again: outcome.again, at: Date.now() });
  return { ...outcome, again: () => send<A>(method, params, outcome.again) };
}

async function counted<T>(work: () => Promise<T>): Promise<T> {
  useWriting.setState((state) => ({ count: state.count + 1 }));
  try {
    return await work();
  } finally {
    useWriting.setState((state) => ({ count: state.count - 1 }));
  }
}

/**
 * The keys pressed twice mean two steps: the second press waits until the
 * first is answered, or it would ask for the same step once more.
 */
let turn: Promise<unknown> = Promise.resolve();
function inTurn(work: () => Promise<void>): Promise<void> {
  const mine = turn.then(work);
  turn = mine.catch(() => undefined);
  return mine;
}

export interface Door {
  /** Writes one step. */
  apply: (params: ApplyParams & { ops: Op[] }, words: Words) => Promise<Outcome>;
  /** Puts things into a place, which is made on the way where it is new. */
  put: (things: readonly { ref: string; name: string }[], to: Choice, toName: string, late?: () => void) => Promise<Outcome>;
  /** Takes a step back, and says so. */
  undo: (step: number, title: string) => Promise<boolean>;
  /** The last step made in this window; nothing where there is none. */
  undoLast: () => Promise<void>;
  /**
   * Another method whose writing ends in the door and answers as `places.apply`
   * does. Nothing is asked on the way: what stops it is said.
   */
  send: (method: string, params: object, words: Words) => Promise<Outcome>;
  /** What was last taken back, done again. */
  redoLast: () => Promise<void>;
}

/** What ends a record can take something along that no Undo brings back. */
const canLose = ({ op }: Op) => op === 'place.remove' || op === 'place.merge' || op === 'gear.remove' || op === 'contact.remove';

const CODES_TO_SAY = new Set(['same_name_elsewhere', 'looks_secret', 'port_not_read', 'others_too', 'gone']);

export function useDoor(): Door {
  const queryClient = useQueryClient();

  return useMemo(() => {
    const refresh = async () => {
      await invalidateMethods(queryClient, ['places.', 'review.', 'devices.']);
      wroteMyself();
    };

    /** Known to `mod+Z` from the moment it is written, not when the lists are read again. */
    const note = (applied: Applied, title: string) => {
      unsure.clear();
      if (applied.step !== undefined) steps.made({ step: applied.step, title });
    };

    const say = <A extends Applied>(applied: A, words: Words<A>) => {
      const step = applied.step;
      if (step === undefined) {
        // Everything was so already. Saying "saved" would be a lie.
        toast.info('Nothing to change', { description: words.title });
        return;
      }
      const said = typeof words.done === 'function' ? words.done(applied) : (words.done ?? words.title);
      const looks = looksOf(applied).filter((problem) => CODES_TO_SAY.has(problem.code));
      const more = [words.more?.(applied), looks[0]?.text].filter((text) => text).join(' ');
      toast.success(said, {
        ...(more ? { description: more } : {}),
        action: { label: 'Undo', onSelect: () => void undo(step, words.title) },
        // Longer than a glance: Undo is what stands instead of a question.
        duration: 10_000,
      });
    };

    const failed = <A extends Applied>(
      outcome: Extract<Outcome<A>, { is: 'failed' }>,
      words: Words<A>,
      sent?: readonly Op[],
    ) => {
      const { code, message } = outcome.error;
      // It went out and nothing came back: "not saved" would be a guess.
      const isUnknown = code === 'unavailable' || code === 'timeout';
      toast.error(`${isUnknown ? 'No answer' : 'Not saved'}: ${words.title}`, {
        description: isUnknown ? `${message} It may be saved all the same: trying again writes it once, not twice.` : message,
        action: {
          label: 'Try again',
          onSelect: () =>
            void counted(outcome.again).then(async (next) => {
              if (next.is === 'done') {
                note(next.applied, words.title);
                await refresh();
                say(next.applied, words);
                words.late?.(sent ? { ...next, sent } : next);
              } else if (next.is === 'failed') failed(next, words, sent);
              else if (next.is !== 'left') toast.error(`Not saved: ${words.title}`, { description: next.text });
            }),
        },
      });
    };

    /**
     * What of these operations goes for good is said before it goes, also where
     * they are what somebody answered to a first question. `null`: nothing does,
     * or it is meant to.
     */
    const looked = async (params: ApplyParams & { ops: Op[] }, title: string, isFirst: boolean): Promise<Outcome | null> => {
      const look = await counted(() => write<Applied>('places.apply', { ...params, dry_run: true }));
      if (look.is !== 'done') return look;
      if (stopsOf(look.applied).length > 0) return { is: 'stopped', text: '', applied: look.applied };
      const texts = (code: Problem['code']) =>
        looksOf(look.applied)
          .filter((problem) => problem.code === code)
          .map((problem) => problem.text);
      const forGood = texts('for_good');
      // What goes along was said by the way out that was pressed.
      const also = isFirst ? texts('also_goes') : [];
      if (forGood.length + also.length === 0) return null;
      const given = await ask({ title, ops: params.ops, goes: { forGood, also } });
      return given ? null : { is: 'left' };
    };

    /** Sends, asks, sends again, until it is written or somebody says no. */
    const run = async <A extends Applied>(
      method: 'places.apply' | 'places.set',
      first: object,
      ops: readonly Op[],
      asked: Words<A>,
      rest: Omit<ApplyParams, 'ops'> = {},
    ): Promise<Outcome<A>> => {
      let words = asked;
      let sent = ops;
      let isFirst = true;
      let hasLooked = true;
      const attempt = async (by: string, params: object): Promise<Outcome<A>> => {
        if (sent.some(canLose)) {
          const look = await looked({ ...rest, ...params, ops: [...sent] }, words.title, isFirst);
          hasLooked = look?.is !== 'failed';
          if (look) return look as Outcome<A>;
        }
        return counted(() => send<A>(by, params));
      };
      let outcome = await attempt(method, first);
      while (!words.quiet && (outcome.is === 'stopped' || outcome.is === 'moved')) {
        const given = await ask({
          title: words.title,
          ops: sent,
          ...(outcome.is === 'stopped' ? { applied: outcome.applied } : { moved: outcome.rows }),
        });
        if (!given) return { is: 'left' };
        sent = given.ops;
        isFirst = false;
        if (given.instead !== undefined) {
          const { done: _done, ...others } = words;
          words = { ...others, title: given.instead, more: () => `Instead of: ${asked.title}.` };
        }
        // Only `places.apply` knows reasons and ways out, and it can do what
        // `places.set` can; what differs is what the answer counts.
        outcome = await attempt('places.apply', { ...rest, ops: given.ops, whys: given.whys } satisfies ApplyParams);
      }
      settled();
      if (outcome.is === 'done') {
        outcome = { ...outcome, sent };
        note(outcome.applied, words.title);
        await refresh();
        say(outcome.applied, words);
      } else if (outcome.is === 'failed' && !words.quiet) {
        if (hasLooked) failed(outcome, words, sent);
        else {
          // Whether something goes for good is not known: then nothing goes,
          // and trying again begins with looking.
          toast.error(`Not saved: ${words.title}`, {
            description: outcome.error.message,
            action: {
              label: 'Try again',
              onSelect: () =>
                void run<A>('places.apply', { ...rest, ops: sent }, sent, words, rest).then(
                  (next) => next.is === 'done' && words.late?.(next),
                ),
            },
          });
        }
      }
      return outcome;
    };

    const undo = async (
      step: number,
      title: string,
      only?: string[],
      again: () => Promise<Outcome<Undone>> = () => takeBack(step, title, only),
    ): Promise<boolean> => {
      const outcome = await counted(again);
      settled();
      if (outcome.is === 'done') {
        const { applied } = outcome;
        // What is done again after this is meant as a new one.
        unsure.clear();
        const back: MadeStep = { step: applied.step ?? step, title };
        steps.takenBack(step, back);
        await refresh();
        toast.success('Taken back', {
          description: [title, applied.for_good.length > 0 ? `Gone for good: ${listed(applied.for_good)}.` : '']
            .filter(Boolean)
            .join('. '),
        });
        return true;
      }
      if (outcome.is === 'failed') {
        const kept = (outcome.error.details as { kept?: KeptRow[]; rest?: string[] } | undefined)?.kept ?? [];
        const rows = (outcome.error.details as { rest?: string[] } | undefined)?.rest ?? [];
        toast.error(kept.length > 0 ? `Not taken back: ${title}` : 'Not taken back', {
          description:
            kept.length > 0
              ? kept
                  .slice(0, 3)
                  .map((row) => `${apart(row.name)}: ${row.why}`)
                  .join('. ')
              : outcome.error.message,
          ...(kept.length > 0 && rows.length > 0
            ? {
                action: {
                  label: `Take back the other ${rows.length}`,
                  onSelect: () => void undo(step, title, rows),
                },
              }
            : kept.length === 0
              ? {
                  // The very same one: where only the answer got lost it is taken back already.
                  action: { label: 'Try again', onSelect: () => void undo(step, title, only, outcome.again) },
                }
              : {}),
        });
        return false;
      }
      if (outcome.is !== 'left') toast.error('Not taken back', { description: outcome.text });
      return false;
    };

    const door: Door = {
      async apply(params, words) {
        const { ops, ...rest } = params;
        return run('places.apply', params, ops, words, rest);
      },

      async put(things, to, toName, late) {
        const made = new NewPlaces();
        const refs = things.map((thing) => thing.ref);
        const target = to.is === 'nowhere' ? { nowhere: to.nowhere } : { place: made.said(to) };
        const ops: Op[] = [...made.ops, ...refs.map((ref): Op => ({ op: 'gear.put', ref, ...target }))];
        const [only] = things;
        const what = things.length === 1 && only ? apart(only.name) : `${things.length} things`;
        const words: Words<SetResult> = {
          ...(late ? { late } : {}),
          title: to.is === 'nowhere' ? `${what}: ${toName}` : `${what} to ${toName}`,
          done:
            to.is === 'nowhere'
              ? `${what}: ${toName}`
              : `${what} ${things.length === 1 ? 'is' : 'are'} in ${toName}`,
          more: (applied) => {
            const { behind, sites_filled: filled } = applied;
            return [
              behind ? `${behind === 1 ? '1 thing behind it has' : `${behind} things behind have`} a building now.` : '',
              filled ? `Site was filled for ${filled}.` : '',
            ]
              .filter(Boolean)
              .join(' ');
          },
        };
        // An existing place goes through `places.set`, which also counts what
        // follows; one that is made on the way is exact only as operations.
        if (to.is === 'new') {
          return run<SetResult>('places.apply', { ops } satisfies ApplyParams, ops, words);
        }
        const params: SetParams = { things: refs, to: to.is === 'place' ? to.ref : { nowhere: to.nowhere } };
        return run<SetResult>('places.set', params, ops, words);
      },

      async send(method, params, words) {
        const outcome = await counted(() => send<Applied>(method, params));
        if (outcome.is === 'done') {
          note(outcome.applied, words.title);
          await refresh();
          say(outcome.applied, words);
        } else if (outcome.is === 'failed') {
          // Sending the same again would be refused again: the page says what to do.
          if (!(words.quiet && ['conflict', 'not_found'].includes(outcome.error.code))) failed(outcome, words);
        } else if (outcome.is !== 'left') toast.error(`Not saved: ${words.title}`, { description: outcome.text });
        return outcome;
      },

      undo: (step, title) => undo(step, title),

      undoLast: () =>
        inTurn(async () => {
          const last = useSteps.getState().made.at(-1);
          if (last) await undo(last.step, last.title);
          else toast.info('Nothing to take back', { description: 'Earlier steps, and those of others, are in the history.' });
        }),

      redoLast: () => inTurn(async () => {
        const last = useSteps.getState().takenBack.at(-1);
        if (!last) return;
        const outcome = await counted(() => takeBack(last.step, last.title));
        settled();
        if (outcome.is === 'left') return;
        if (outcome.is !== 'done') {
          const why = outcome.is === 'failed' ? outcome.error.message : outcome.text;
          toast.error(`Not done again: ${last.title}`, { description: why });
          return;
        }
        unsure.clear();
        steps.doneAgain(last.step, { step: outcome.applied.step ?? last.step, title: last.title });
        await refresh();
        toast.success('Done again', { description: last.title });
      }),
    };
    return door;
  }, [queryClient]);
}

/** The operations of an outcome that can still be done, and how many cannot. */
export function stillPossible(ops: readonly Op[], applied: Applied): { ops: Op[]; stopped: number } {
  const possible = withoutStopped(ops, applied);
  return { ops: possible, stopped: new Set(stopsOf(applied).map((stop) => stop.i)).size };
}
