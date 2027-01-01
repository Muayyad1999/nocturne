import { QueryClient } from '@tanstack/react-query';
import { subscribe } from './client';
import { useConnection } from './connection';

/**
 * The query client for RPC data.
 *
 * - `networkMode: 'always'`: the engine is local (or on the LAN); whether the
 *   machine has internet access says nothing about whether it can be reached.
 * - No automatic retries: a failed call is shown with a Retry button rather
 *   than silently repeated against a device that may be struggling.
 * - Data stays fresh for a few seconds; backend events (`invalidateOn`) are
 *   what normally trigger a refetch.
 */
export function createQueryClient(): QueryClient {
  return new QueryClient({
    defaultOptions: {
      queries: {
        networkMode: 'always',
        retry: false,
        staleTime: 10_000,
      },
      mutations: {
        networkMode: 'always',
        retry: false,
      },
    },
  });
}

/** How long a refetch may take before a further notice of dropped events starts another beside it. */
export const LAG_REFETCH_MS = 5_000;

/**
 * Refetches everything whenever events may have been missed: the server says
 * it dropped some (`events.lagged`), or the event stream came back after a
 * break. Returns a function that undoes the binding.
 */
export function bindQueryClient(queryClient: QueryClient): () => void {
  let bound = true;

  const refetchAll = async () => {
    // A query whose first answer is still on its way is not asked again by
    // `invalidateQueries`. That answer may have been taken before what was
    // missed, or never come over a connection that is gone; so it is let go.
    await queryClient.cancelQueries({
      predicate: (query) => query.state.data === undefined && query.state.fetchStatus !== 'idle',
    });
    if (bound) await queryClient.invalidateQueries();
  };

  // A page that cannot keep up is told so at nearly every event. Beginning
  // anew each time, it would never be shown anything and be one more thing the
  // engine has to keep up with: the refetch under way is let finish, and one
  // more follows it.
  let refetching = false;
  let again = false;
  const onLagged = async () => {
    again = true;
    if (refetching) return;
    refetching = true;
    while (again && bound) {
      again = false;
      let timer: ReturnType<typeof setTimeout> | undefined;
      const longEnough = new Promise<void>((resolve) => {
        timer = setTimeout(resolve, LAG_REFETCH_MS);
      });
      await Promise.race([refetchAll().catch(() => undefined), longEnough]);
      clearTimeout(timer);
    }
    refetching = false;
  };

  const stopLagged = subscribe('events.lagged', () => void onLagged());

  let hasBeenOnline = false;
  const stopConnection = useConnection.subscribe((connection, previous) => {
    if (connection.state !== 'online' || previous.state === 'online') return;
    // Calls can be answered while the stream cannot be opened: what was read
    // before a first connection that took several tries is as old as that.
    if (hasBeenOnline || previous.state === 'offline') void refetchAll();
    hasBeenOnline = true;
  });

  return () => {
    bound = false;
    stopLagged();
    stopConnection();
  };
}
