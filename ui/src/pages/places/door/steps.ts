/**
 * The steps made in this window, for `mod+Z` and `mod+Shift+Z`.
 *
 * Only these: one's own last step is taken back with two keys, a colleague's
 * never by accident. Anything older is in the history, where it is shown
 * before it is taken back.
 */

import { create } from 'zustand';

export interface MadeStep {
  step: number;
  /** "SW-B2 to Building B". */
  title: string;
  /** Where this one took another back: which. */
  tookBack?: number;
}

interface Steps {
  /** The last one at the end. */
  made: readonly MadeStep[];
  /** Taken back, by the step that did it: taking that back does it again. */
  takenBack: readonly MadeStep[];
}

/** More than anybody takes back one by one. */
const KEPT = 50;

export const useSteps = create<Steps>(() => ({ made: [], takenBack: [] }));

export const steps = {
  /** Something new was done, so what was taken back cannot be done again. */
  made(step: MadeStep): void {
    useSteps.setState((state) => ({ made: [...state.made, step].slice(-KEPT), takenBack: [] }));
  },
  /** `step` was taken back by `by`. */
  takenBack(step: number, by: MadeStep): void {
    useSteps.setState((state) => ({
      made: state.made.filter((one) => one.step !== step),
      takenBack: [...state.takenBack.filter((one) => one.step !== step), { ...by, tookBack: step }].slice(-KEPT),
    }));
  },
  /** The step `back` that had taken one back was itself taken back, by `by`. */
  doneAgain(back: number, by: MadeStep): void {
    useSteps.setState((state) => ({
      made: [...state.made, by].slice(-KEPT),
      takenBack: state.takenBack.filter((one) => one.step !== back),
    }));
  },
  forget(): void {
    useSteps.setState({ made: [], takenBack: [] });
  },
};
