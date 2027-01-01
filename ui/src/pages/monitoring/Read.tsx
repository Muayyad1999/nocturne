import type { UseQueryResult } from '@tanstack/react-query';
import type { ReactNode } from 'react';
import type { RpcError } from '@/api/errors';
import { ErrorState } from '@/design/ErrorState';
import { formatTimeOrDate } from '@/lib/time';

/**
 * A list, unless it could not be read: a failed read must not look like an
 * empty one — "No channels" would be a lie nobody can see through. Rows read
 * before the failure stay, with the time they are from.
 */
export function Read({ query, what, children }: { query: UseQueryResult<unknown, RpcError>; what: string; children: ReactNode }) {
  const known = query.data !== undefined;
  return (
    <>
      {query.isError && (
        <ErrorState
          size="compact"
          title={
            known
              ? `The ${what} could not be read again. They are shown as they were at ${formatTimeOrDate(query.dataUpdatedAt)}`
              : `The ${what} could not be read`
          }
          error={query.error}
          onRetry={() => void query.refetch()}
        />
      )}
      {(known || !query.isError) && children}
    </>
  );
}
