/** What saving would do, asked again a moment after each change. */

import { useCallback, useEffect, useRef, useState } from 'react';
import type { RpcError } from '@/api/errors';
import type { Applied } from '@/api/types/places/door';
import { write } from '../door/write';
import type { SheetOps } from './sheet';

/** Somebody who types a name should not be told that half of it is unknown. */
const PAUSE_MS = 350;

export interface Preview {
  of: SheetOps;
  applied: Applied;
}

export function usePreview(made: SheetOps, fillSite: boolean | undefined, version: unknown) {
  const [preview, setPreview] = useState<Preview | null>(null);
  const [error, setError] = useState<RpcError | null>(null);
  /** The newest question: an older one that is answered later says nothing. */
  const asked = useRef(0);

  const ask = useCallback(async (): Promise<Preview | null> => {
    const mine = ++asked.current;
    const params = { ops: made.ops, dry_run: true, ...(fillSite === undefined ? {} : { fill_site: fillSite }) };
    const outcome = await write<Applied>('places.apply', params);
    const isNewest = mine === asked.current;
    if (outcome.is === 'done' || outcome.is === 'stopped') {
      const answer = { of: made, applied: outcome.applied };
      if (isNewest) {
        setPreview(answer);
        setError(null);
      }
      return answer;
    }
    if (isNewest && outcome.is === 'failed') setError(outcome.error);
    return null;
  }, [made, fillSite]);

  useEffect(() => {
    if (made.ops.length === 0) {
      setPreview(null);
      setError(null);
      return;
    }
    const timer = setTimeout(() => void ask(), PAUSE_MS);
    return () => {
      clearTimeout(timer);
      asked.current += 1;
    };
  }, [made, ask, version]);

  /**
   * What is known of exactly these rows: asked now where the last answer is
   * of others, as it is right after a row was corrected. Null: nobody knows.
   */
  const check = useCallback(
    async () => (preview?.of === made ? preview : ask()),
    [preview, made, ask],
  );

  return { preview, error, check };
}
