import { Plus } from 'lucide-react';
import { useRpc } from '@/api/hooks';
import type { CameraList } from '@/api/types/cameras/list';
import { Button } from '@/design/Button';
import type { FirstStep } from '../../frame/registry';
import { CAMERAS } from '../../words/first';
import styles from '../First.module.css';

function Cameras({ onAdd }: { onAdd: () => void }) {
  const list = useRpc<CameraList>('cameras.list', { limit: 1 }, { invalidateOn: ['cameras.changed'] });
  const total = list.data?.coverage?.total ?? 0;
  return (
    <>
      <p className={styles.lead}>{total > 0 ? CAMERAS.done(total) : CAMERAS.lead}</p>
      <div className={styles.actions}>
        <Button variant={total > 0 ? 'secondary' : 'primary'} icon={Plus} onClick={onAdd}>
          {CAMERAS.add}
        </Button>
      </div>
    </>
  );
}

export const step: FirstStep = {
  id: 'cameras',
  order: 20,
  title: CAMERAS.title,
  requires: 'cameras.add',
  Body: Cameras,
};
