/**
 * One pasted list while somebody looks at it.
 *
 * The engine has the list and reads it anew with every answer; this holds the
 * last answer and sends what was said, one after the other: two answers given
 * quickly are two changes of the same list, and the second must not be read
 * without the first.
 */

import { useCallback, useEffect, useRef, useState } from 'react';
import { rpc } from '@/api/client';
import { type RpcError, toRpcError } from '@/api/errors';
import type { PlacesReading, ReadChoices, ReadParams } from '@/api/types/places/read';
import { type Look, OPEN, statusesOf } from './words';

/** What a list is read from. Not kept: it may have passwords in it. */
export type Source = Pick<ReadParams, 'text' | 'file'>;

/** As many rows as one answer has; a longer list is asked for in parts. */
export const PART = 500;

/** What can be said of a list that is there: also how its file was saved. */
export type Said = ReadChoices & Pick<ReadParams, 'encoding'>;

export interface View {
  look: Look;
  /** Where the part that is shown begins, in the rows that are shown. */
  offset: number;
}

export interface Reading {
  reading: PlacesReading | null;
  /** The whole list is in the answer: nothing has to be asked for to show it otherwise. */
  isWhole: boolean;
  view: View;
  busy: boolean;
  error: RpcError | null;
  /**
   * It waited for more than an hour, was pushed out by newer ones, or was let
   * go because a text in it was forgotten; then `error` says so.
   */
  isGone: boolean;
  begin: (source: Source, said?: ReadChoices) => Promise<PlacesReading | null>;
  resume: (id: string) => Promise<PlacesReading | null>;
  /** Says something about the list: only what changed. */
  say: (said: Said) => Promise<PlacesReading | null>;
  look: (view: View) => void;
  /** As it stands now: after it was written, or somebody else wrote. */
  again: () => Promise<PlacesReading | null>;
  /** Back to the field to paste in. */
  clear: () => void;
}

const countOf = (reading: PlacesReading) => Object.values(reading.counts).reduce((sum, count) => sum + count, 0);

/** What to show first: the rows with something open, and everything where there are none. */
export function firstLook(reading: PlacesReading): Look {
  return OPEN.some((status) => reading.counts[status] > 0) ? 'open' : 'all';
}

export function useReading(): Reading {
  const [state, setState] = useState<{ reading: PlacesReading | null; isWhole: boolean; view: View }>({
    reading: null,
    isWhole: true,
    view: { look: 'all', offset: 0 },
  });
  const [waiting, setWaiting] = useState(0);
  const [error, setError] = useState<RpcError | null>(null);
  const [isGone, setGone] = useState(false);
  const latest = useRef(state);
  const turn = useRef<Promise<unknown>>(Promise.resolve());
  /** Another list was begun, or the page left: what is still on its way is of no interest. */
  const age = useRef(0);
  useEffect(() => () => void age.current++, []);

  const send = useCallback((make: () => { params: ReadParams; view: View | null }): Promise<PlacesReading | null> => {
    const mine = age.current;
    setWaiting((count) => count + 1);
    const work = turn.current.then(async () => {
      if (age.current !== mine) return null;
      const { params, view } = make();
      const read = async (look: Look, offset: number) => {
        const show = statusesOf(look);
        const more = latest.current.isWhole && view !== null ? {} : { ...(show ? { show } : {}), offset };
        return rpc<PlacesReading>('places.read', { ...params, ...more, limit: PART });
      };
      try {
        let reading = await read(view?.look ?? 'all', view?.offset ?? 0);
        let isWhole = reading.rows.length === countOf(reading);
        // A list that was whole is asked for without saying which rows.
        const got = latest.current.isWhole || view === null ? { look: 'all', offset: 0 } : view;
        let next = view ?? { look: firstLook(reading), offset: 0 };
        // The last question is answered: what was behind it is shown, and not
        // an empty list.
        if (next.look === 'open' && firstLook(reading) === 'all') next = { look: 'all', offset: 0 };
        const isOther = next.look !== got.look || next.offset !== got.offset;
        if (!isWhole && isOther) {
          const show = statusesOf(next.look);
          reading = await rpc<PlacesReading>('places.read', { id: reading.id, ...(show ? { show } : {}), offset: next.offset, limit: PART });
          isWhole = false;
        }
        if (age.current !== mine) return null;
        latest.current = { reading, isWhole, view: next };
        setState(latest.current);
        setError(null);
        setGone(false);
        return reading;
      } catch (thrown) {
        if (age.current !== mine) return null;
        const failed = toRpcError(thrown);
        setError(failed);
        setGone((failed.code === 'not_found' || failed.code === 'conflict') && params.id !== undefined);
        return null;
      }
    });
    turn.current = work;
    return work.finally(() => setWaiting((count) => count - 1));
  }, []);

  const begin = useCallback(
    (source: Source, said: ReadChoices = {}) => {
      age.current++;
      latest.current = { reading: null, isWhole: true, view: { look: 'all', offset: 0 } };
      return send(() => ({ params: { ...source, ...said }, view: null }));
    },
    [send],
  );
  const resume = useCallback(
    (id: string) => {
      age.current++;
      latest.current = { reading: null, isWhole: true, view: { look: 'all', offset: 0 } };
      return send(() => ({ params: { id }, view: null }));
    },
    [send],
  );
  const say = useCallback(
    (said: Said) =>
      send(() => ({ params: { id: latest.current.reading?.id ?? '', ...said }, view: latest.current.view })),
    [send],
  );
  const again = useCallback(() => say({}), [say]);
  const look = useCallback(
    (view: View) => {
      if (!latest.current.isWhole) {
        void send(() => ({ params: { id: latest.current.reading?.id ?? '' }, view }));
        return;
      }
      latest.current = { ...latest.current, view };
      setState(latest.current);
    },
    [send],
  );
  const clear = useCallback(() => {
    age.current++;
    latest.current = { reading: null, isWhole: true, view: { look: 'all', offset: 0 } };
    setState(latest.current);
    setError(null);
    setGone(false);
  }, []);

  return { ...state, busy: waiting > 0, error, isGone, begin, resume, say, look, again, clear };
}
