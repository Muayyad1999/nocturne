/** The two trays below the tree: what has no place, and what needs none. */

import { CircleCheck, CloudOff, ListChecks } from 'lucide-react';
import { useNavigate } from 'react-router';
import { Button } from '@/design/Button';
import { EmptyState } from '@/design/EmptyState';
import type { Places } from '../shared/places';
import { ThingsTable } from './ThingsTable';
import styles from './Tray.module.css';

export function Tray({ which, places }: { which: 'without' | 'nowhere'; places: Places }) {
  const navigate = useNavigate();
  const isFree = which === 'without';
  return (
    <div className={styles.tray}>
      <p className={styles.says}>
        {isFree
          ? 'Nobody wrote where these are, and nothing says it. Select some and press P, or drag them onto a place in the tree.'
          : 'Of these it was said that they have no place: they are virtual, in the cloud, or move about.'}
      </p>
      <ThingsTable
        asked={{ tray: isFree ? 'without_place' : 'nowhere' }}
        places={places}
        file={isFree ? 'Without a place' : 'No place needed'}
        empty={
          isFree ? (
            <EmptyState size="compact" icon={CircleCheck} title="Everything has its place" />
          ) : (
            <EmptyState size="compact" icon={CloudOff} title="Of nothing it was said that it has no place" />
          )
        }
      >
        {isFree && (
          <Button size="sm" icon={ListChecks} onClick={() => void navigate('/places/set')}>
            Set buildings
          </Button>
        )}
      </ThingsTable>
    </div>
  );
}
