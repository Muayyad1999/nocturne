/** Lists that were read and not written yet: "Your list of 14:05, 4 rows wait for an answer" [Go on]. */

import { useState } from 'react';
import { rpc } from '@/api/client';
import { toRpcError } from '@/api/errors';
import { useHasMethod, useRpc } from '@/api/hooks';
import type { WaitingReading } from '@/api/types/places/read';
import type { Rows } from '@/api/types/places/tree';
import { Button } from '@/design/Button';
import { toast } from '@/design/Toast';
import { Name } from '../shared/Way';
import { When } from '../shared/When';
import { toWrite, waitingText } from './words';
import styles from './paste.module.css';

/** Those of which something is left to do: a list that is written and has nothing open is done. */
export const isLeftToDo = (one: WaitingReading) => {
  const { write, leave } = toWrite(one.counts);
  return write + leave - one.counts.left > 0;
};

export function useWaiting() {
  const isThere = useHasMethod('places.readings') === true;
  // Nobody is told by an event when a list's hour is over.
  const query = useRpc<Rows<WaitingReading>>('places.readings', {}, { enabled: isThere, refetchInterval: 60_000, invalidateOn: ['places.changed'] });
  return { ...query, lists: (query.data?.rows ?? []).filter(isLeftToDo) };
}

export function Waiting({ onGoOn }: { onGoOn: (id: string) => void }) {
  const { lists, refetch } = useWaiting();
  const [dropping, setDropping] = useState<string | null>(null);
  const forget = async (id: string) => {
    setDropping(id);
    try {
      await rpc('places.readings', { drop: id });
      await refetch();
    } catch (thrown) {
      toast.error('Not forgotten', { description: toRpcError(thrown).message });
    }
    setDropping(null);
  };
  if (lists.length === 0) return null;
  return (
    <ul className={styles.waiting} aria-label="Lists that wait">
      {lists.map((one) => (
        <li key={one.id}>
          <p>
            <strong>{waitingText(one)}</strong>
            <span className={styles.quiet}>
              <Name>{one.begins}</Name> · waits until <When at={one.until} />
            </span>
          </p>
          <Button size="sm" variant="primary" onClick={() => onGoOn(one.id)}>
            Go on
          </Button>
          <Button size="sm" variant="ghost" loading={dropping === one.id} onClick={() => void forget(one.id)}>
            Forget it
          </Button>
        </li>
      ))}
    </ul>
  );
}
