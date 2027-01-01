/**
 * What the door has to ask a person before a step can be written: which of
 * two things was meant, a reason, or whether it is still wanted now that
 * somebody changed the row. One question at a time, shown by `Questions`.
 */

import { create } from 'zustand';
import type { Applied, MovedRow, Op } from '@/api/types/places/door';

export interface Question {
  /** What was to be done: "Move 12 things to Building B". */
  title: string;
  ops: readonly Op[];
  /** What stops it … */
  applied?: Applied;
  /** … or who was faster. */
  moved?: readonly MovedRow[];
  /** Nothing stops it, but this goes with it: for good, or until Undo. `by`: it is an Undo itself. */
  goes?: { forGood: readonly string[]; also: readonly string[]; by?: 'undo' };
}

/** The operations to send instead, with reasons by their number; null: leave it. */
export type Answer = {
  ops: Op[];
  whys?: Record<number, string>;
  /** Something else is done than was asked for, in the words of its button. */
  instead?: string;
} | null;

interface Asking {
  question: Question | null;
  /** The answer was sent and its result is awaited. */
  busy: boolean;
}

export const useQuestion = create<Asking>(() => ({ question: null, busy: false }));

let resolve: ((answer: Answer) => void) | null = null;

/** Puts the question; the last one, if it is still open, is answered with no. */
export function ask(question: Question): Promise<Answer> {
  resolve?.(null);
  useQuestion.setState({ question, busy: false });
  return new Promise((done) => {
    resolve = done;
  });
}

export function answer(given: Answer): void {
  const done = resolve;
  resolve = null;
  if (given === null) useQuestion.setState({ question: null, busy: false });
  else useQuestion.setState({ busy: true });
  done?.(given);
}

/** The step is written, or given up: nothing is asked any more. */
export function settled(): void {
  if (!resolve) useQuestion.setState({ question: null, busy: false });
}
