import { useRpc } from '@/api/hooks';
import type { CameraList } from '@/api/types/cameras/list';
import { Button } from '@/design/Button';
import type { FirstStep } from '../../frame/registry';
import { useOffers } from '../../offers';
import { CROWDED } from '../../words/first';
import styles from '../First.module.css';

function Crowded() {
  const list = useRpc<CameraList>('cameras.list', { limit: 1 }, { invalidateOn: ['cameras.changed'] });
  const offers = useOffers();
  const behind = list.data?.coverage?.groups.find((group) => group.group === 'behind');
  if (!behind) return <p className={styles.lead}>{CROWDED.none}</p>;
  return (
    <>
      <p className={styles.lead}>
        {CROWDED.lead} {behind.text}.
      </p>
      <div className={styles.actions}>
        {behind.fix?.map((offer) => (
          <Button key={offer.label} loading={offers.busy} onClick={() => void offers.run(offer)}>
            {offer.label}
          </Button>
        ))}
      </div>
    </>
  );
}

export const step: FirstStep = {
  id: 'crowded',
  order: 50,
  title: CROWDED.title,
  requires: 'cameras.list',
  Body: Crowded,
};
