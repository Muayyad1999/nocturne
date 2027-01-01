/** The tab *Things* of a place: what is in it, and in the places below it. */

import { Boxes } from 'lucide-react';
import { useSearchParams } from 'react-router';
import { Button } from '@/design/Button';
import { EmptyState } from '@/design/EmptyState';
import { Switch } from '@/design/Switch';
import type { PlaceTabProps } from '../place/tabs';
import { ThingsTable } from './ThingsTable';

export function Things({ placed, places }: PlaceTabProps) {
  const [params, setParams] = useSearchParams();
  const hasBelow = placed.children.length > 0;
  // A building shows what is in it; that its switches stand on floors is no
  // reason to show an empty list first.
  const isDeep = hasBelow && params.get('deep') !== 'no';
  const setDeep = (deep: boolean) =>
    setParams(
      (before) => {
        const next = new URLSearchParams(before);
        if (deep) next.delete('deep');
        else next.set('deep', 'no');
        return next;
      },
      { replace: true },
    );
  return (
    <ThingsTable
      asked={{ ref: placed.row.ref, ...(isDeep ? { deep: true } : {}) }}
      places={places}
      placed={placed}
      file={`Things in ${placed.row.name}`}
      empty={
        <EmptyState
          size="compact"
          icon={Boxes}
          title={isDeep || !hasBelow ? 'Nothing is in it yet' : 'Nothing stands here itself'}
          description={
            isDeep || !hasBelow
              ? 'Drag things onto it in the tree, choose it as their place, or add one nobody can read.'
              : 'What is in it is in the places below.'
          }
          action={
            hasBelow && !isDeep ? (
              <Button size="sm" onClick={() => setDeep(true)}>
                Show what is below
              </Button>
            ) : undefined
          }
        />
      }
    >
      {hasBelow && (
        <Switch checked={isDeep} onChange={(event) => setDeep(event.target.checked)}>
          Also below
        </Switch>
      )}
    </ThingsTable>
  );
}
