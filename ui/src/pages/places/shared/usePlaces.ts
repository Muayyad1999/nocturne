/** What every page of Places reads: the tree, and what one keeps for oneself. */

import { useQuery, useQueryClient, type UseQueryResult } from '@tanstack/react-query';
import { useCallback, useMemo, useRef } from 'react';
import { rpc } from '@/api/client';
import type { RpcError } from '@/api/errors';
import { INVALIDATION_WINDOW_MS, rpcQueryKey, useEvent, useRpc } from '@/api/hooks';
import type { Ref } from '@/api/types/places/door';
import type { Mine, MineSet, PlaceList, Rows } from '@/api/types/places/tree';
import { toast } from '@/design/Toast';
import { type Places, placesOf } from './places';

/** How things do changes by itself; what somebody writes comes by event. */
export const HEALTH_MS = 15_000;

export interface PlacesQuery {
  places: Places;
  /** The answer itself, with the counts of the two trays. */
  list: PlaceList | undefined;
  query: UseQueryResult<PlaceList, RpcError>;
}

export function usePlaces({ enabled = true }: { enabled?: boolean } = {}): PlacesQuery {
  const query = useRpc<PlaceList>('places.list', {}, {
    enabled,
    invalidateOn: ['places.changed', 'devices.changed'],
    refetchInterval: HEALTH_MS,
  });
  const places = useMemo(() => placesOf(query.data), [query.data]);
  return { places, list: query.data, query };
}

/** Favourites, the last places used, and what each page shows. */
export function useMine() {
  const queryClient = useQueryClient();
  const query = useRpc<Mine>('places.mine', {}, { invalidateOn: ['places.changed'] });
  const set = useCallback(
    async (change: MineSet) => {
      const key = rpcQueryKey('places.mine', {});
      const before = queryClient.getQueryData<Mine>(key);
      if (before) {
        // A star is lit when it is pressed, not when the answer is there.
        queryClient.setQueryData<Mine>(key, {
          ...before,
          ...(change.favourites ? { favourites: change.favourites } : {}),
          shows: { ...before.shows, ...change.shows },
          views: { ...before.views, ...change.views },
        });
      }
      try {
        queryClient.setQueryData<Mine>(key, await rpc<Mine>('places.mine', { set: change }));
      } catch (error) {
        queryClient.setQueryData(key, before);
        toast.error('Not kept', { description: (error as RpcError).message });
      }
    },
    [queryClient],
  );
  const favourites = query.data?.favourites;
  const star = useCallback(
    (ref: Ref) => {
      const now = favourites ?? [];
      void set({ favourites: now.includes(ref) ? now.filter((one) => one !== ref) : [...now, ref] });
    },
    [favourites, set],
  );
  return { mine: query.data, set, star };
}

/** The most rows a page of an answer may have. */
const PAGE = 2000;

/** Every page of a list, one after the other. */
export async function allRows<T>(method: string, params: object): Promise<T[]> {
  const rows: T[] = [];
  let cursor: string | undefined;
  do {
    const page: Rows<T> = await rpc<Rows<T>>(method, { ...params, limit: PAGE, ...(cursor ? { cursor } : {}) });
    rows.push(...page.rows);
    cursor = page.next;
  } while (cursor);
  return rows;
}

/** A whole list, renewed when something is written. */
export function useAllRows<T>(
  method: string,
  asked: readonly object[],
  {
    enabled = true,
    also,
    health = false,
  }: {
    enabled?: boolean;
    /** One more event after which it is read again. */
    also?: string;
    /** It says how things do: read as often as the tree, so that the two never disagree for long. */
    health?: boolean;
  } = {},
): UseQueryResult<T[], RpcError> {
  const queryClient = useQueryClient();
  const queryKey = [method, { all: asked }];
  // A search of the network adds two hundred devices in a few seconds, each
  // with an event: the list is read once for what comes together.
  const waits = useRef(false);
  const again = () => {
    if (waits.current) return;
    waits.current = true;
    setTimeout(() => {
      waits.current = false;
      void queryClient.invalidateQueries({ queryKey, exact: true });
    }, INVALIDATION_WINDOW_MS);
  };
  useEvent('places.changed', again);
  useEvent(also ?? 'places.changed', () => also && again());
  return useQuery<T[], RpcError>({
    queryKey,
    queryFn: async () => (await Promise.all(asked.map((params) => allRows<T>(method, params)))).flat(),
    enabled,
    ...(health ? { refetchInterval: HEALTH_MS } : {}),
  });
}
