/** What saving would do, asked again a moment after each change. */

import { useEffect, useState } from 'react';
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

  useEffect(() => {
    if (made.ops.length === 0) {
      setPreview(null);
      setError(null);
      return;
    }
    let isCurrent = true;
    const timer = setTimeout(() => {
      const params = { ops: made.ops, dry_run: true, ...(fillSite === undefined ? {} : { fill_site: fillSite }) };
      void write<Applied>('places.apply', params).then((outcome) => {
        if (!isCurrent) return;
        if (outcome.is === 'done' || outcome.is === 'stopped') {
          setPreview({ of: made, applied: outcome.applied });
          setError(null);
        } else if (outcome.is === 'failed') setError(outcome.error);
      });
    }, PAUSE_MS);
    return () => {
      isCurrent = false;
      clearTimeout(timer);
    };
  }, [made, fillSite, version]);

  return { preview, error };
}
