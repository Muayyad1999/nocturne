/** The sheet with its own way back: what is not saved yet is taken back here. */

import { useCallback, useEffect, useReducer, useState } from 'react';
import { keepDraft, onDraftElsewhere, readDraft, sameDraft } from './draft';
import { countOf, EMPTY_SHEET, type Sheet } from './sheet';

interface State {
  now: Sheet;
  past: readonly Sheet[];
  future: readonly Sheet[];
}

type Action = { do: 'set'; next: (sheet: Sheet) => Sheet } | { do: 'undo' } | { do: 'redo' } | { do: 'reset'; next: (sheet: Sheet) => Sheet };

const KEPT = 200;

export function sheetReducer(state: State, action: Action): State {
  switch (action.do) {
    case 'set': {
      const now = action.next(state.now);
      if (now === state.now) return state;
      return { now, past: [...state.past, state.now].slice(-KEPT), future: [] };
    }
    case 'undo': {
      const before = state.past.at(-1);
      if (!before) return state;
      return { now: before, past: state.past.slice(0, -1), future: [state.now, ...state.future] };
    }
    case 'redo': {
      const [next, ...future] = state.future;
      if (!next) return state;
      return { now: next, past: [...state.past, state.now], future };
    }
    case 'reset':
      return { now: action.next(state.now), past: [], future: [] };
  }
}

export function useSheet() {
  const [left] = useState(readDraft);
  const [state, dispatch] = useReducer(sheetReducer, {
    now: left?.sheet ?? EMPTY_SHEET,
    past: [],
    future: [],
  } satisfies State);
  const { now: sheet } = state;
  useEffect(() => keepDraft(sheet), [sheet]);
  useEffect(
    () =>
      onDraftElsewhere((before, next) =>
        dispatch({
          do: 'set',
          // Only where this window shows what the other one started from: what
          // somebody chose here and the other did not see is theirs.
          next: (now) =>
            sameDraft(now, before) && !sameDraft(now, next)
              ? { ...next, last: now.last, counted: Math.max(now.counted, next.counted) }
              : now,
        }),
      ),
    [],
  );

  return {
    sheet,
    /** When the draft that was found here was left; null once it is changed. */
    leftAt: left && sheet === left.sheet && countOf(sheet) > 0 ? left.at : null,
    canUndo: state.past.length > 0,
    canRedo: state.future.length > 0,
    change: useCallback((next: (sheet: Sheet) => Sheet) => dispatch({ do: 'set', next }), []),
    undo: useCallback(() => dispatch({ do: 'undo' }), []),
    redo: useCallback(() => dispatch({ do: 'redo' }), []),
    /** Nothing before it can be taken back: it was saved, or thrown away. */
    reset: useCallback((next: (sheet: Sheet) => Sheet) => dispatch({ do: 'reset', next }), []),
  };
}
