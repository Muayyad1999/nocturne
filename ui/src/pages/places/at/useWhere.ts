/** Where the devices of somebody else's list are: `places.of`, for any number of them. */

import { useQuery, useQueryClient } from '@tanstack/react-query';
import { useEffect, useMemo } from 'react';
import { rpc } from '@/api/client';
import type { RpcError } from '@/api/errors';
import { scheduleInvalidation, useEvent, useHasMethod } from '@/api/hooks';
import type { Ref } from '@/api/types/places/door';
import type { OfRow, Rows } from '@/api/types/places/tree';
import { useFade } from '../shared/Known';
import { useSettings } from '../shared/useSettings';

/** What one question may ask for. */
const MOST = 2000;

export const refOfDevice = (id: string): Ref => `gear:dev:${id}`;

export interface Where {
  /** This build knows places at all. */
  offered: boolean;
  /** By device id; a device of which nothing is written has an empty row. */
  rows: ReadonlyMap<string, OfRow> | undefined;
  error: RpcError | null;
  refetch: () => void;
}

export function useWhere(deviceIds: readonly string[]): Where {
  const offered = useHasMethod('places.of') === true;
  const queryClient = useQueryClient();
  const queryKey = ['places.of', { device_ids: deviceIds }];
  const query = useQuery<OfRow[], RpcError>({
    queryKey,
    queryFn: async () => {
      const rows: OfRow[] = [];
      for (let from = 0; from < deviceIds.length; from += MOST) {
        const page = await rpc<Rows<OfRow>>('places.of', { device_ids: deviceIds.slice(from, from + MOST) });
        rows.push(...page.rows);
      }
      return rows;
    },
    enabled: offered && deviceIds.length > 0,
    // One device more is another question: what is known stays until it is answered.
    placeholderData: (before) => before,
  });
  // Once for a burst: forty devices that are added one by one are forty events.
  const readAgain = () => scheduleInvalidation(queryClient, queryKey);
  useEvent('places.changed', readAgain);
  // The name of the switch something hangs on is the inventory's.
  useEvent('devices.changed', readAgain);
  const settings = useSettings();
  useEffect(() => {
    if (settings) useFade.setState({ days: settings.fade_after_days });
  }, [settings]);

  const rows = useMemo(
    () => query.data && new Map(query.data.flatMap((row) => (row.device_id === undefined ? [] : [[row.device_id, row] as const]))),
    [query.data],
  );
  return { offered, rows, error: query.error, refetch: () => void query.refetch() };
}
