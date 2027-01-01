/**
 * The drawer of an alert that stands in a list on the page under it: the
 * Alerts tab's table, and the open alerts of one device.
 *
 * The list's row is there at once, and gone as soon as the alert has left the
 * list — resolved, where only open ones are listed. So the alert is read by
 * itself as well: a drawer that went on with the row it was opened from would
 * say "Firing", and offer to resolve it, about one that is over.
 */

import type { UseQueryResult } from '@tanstack/react-query';
import type { RpcError } from '@/api/errors';
import type { Alert } from '@/api/types/monitor';
import { AlertDrawer } from './AlertDrawer';
import { useAlert } from './data';

export interface OpenAlertProps {
  id: string;
  /** The list on the page, which need not have the alert in it. */
  listed: UseQueryResult<Alert[], RpcError>;
  onClose: () => void;
}

export function OpenAlert({ id, listed, onClose }: OpenAlertProps) {
  const row = listed.data?.find((alert) => alert.id === id);
  const read = useAlert(id);
  // Both answers follow the same events; the later one is how it stands.
  const byRow = row !== undefined && (!read.data || listed.dataUpdatedAt > read.dataUpdatedAt);
  // A refusal says nothing about what was read after it.
  const outdated = byRow && listed.dataUpdatedAt >= read.errorUpdatedAt;
  return (
    <AlertDrawer
      // A note typed for one alert is never another's.
      key={id}
      alert={byRow ? row : read.data}
      readAt={(byRow ? listed : read).dataUpdatedAt}
      error={outdated ? null : read.error}
      onRetry={() => void read.refetch()}
      onClose={onClose}
    />
  );
}
