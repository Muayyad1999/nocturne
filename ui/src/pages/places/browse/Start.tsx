/** The first minute: no place is written yet. What there is to begin with, and how long it takes. */

import { Plus, MapPinned, ScanText } from 'lucide-react';
import { useState } from 'react';
import { Link, useNavigate } from 'react-router';
import { Button } from '@/design/Button';
import { Card } from '@/design/Card';
import { EmptyState } from '@/design/EmptyState';
import { Icon, type LucideIcon } from '@/design/Icon';
import { useRpc } from '@/api/hooks';
import { plural } from '@/lib/format';
import { pagesOf } from '../pages';
import { ListThatWaits, PasteButton } from '../paste/PasteButton';
import { NO_PLACES } from '../shared/places';
import { GET_DEVICES } from '../shared/doors';
import { listed } from '../shared/text';
import { sitesToUse } from '../set/sheet';
import { useThings } from '../set/useThings';
import { NewPlace } from '../tree/NameField';
import styles from './Start.module.css';

interface Way {
  label: string;
  hint: string;
  icon: LucideIcon;
  to: string;
}

export function Start({ free }: { free: number }) {
  const navigate = useNavigate();
  const methods = useRpc<string[]>('app.methods');
  const { things } = useThings(NO_PLACES);
  const [making, setMaking] = useState(false);
  const { sites, things: named } = sitesToUse(things);

  const pages = pagesOf(methods.data)
    .flatMap((page) => (page.start ? [{ ...page.start, to: `/places/${page.path}` }] : []))
    .sort((a, b) => a.order - b.order);
  const ways: Way[] = [
    ...pages,
    ...(sites.length > 0
      ? [
          {
            label: sites.length === 1 ? 'Use the name in Site' : `Use the ${sites.length} names in Site`,
            hint: `${listed(sites)}: the inventory has them already, for ${plural(named, 'device')}. You see every row before it is saved; a few seconds.`,
            icon: ScanText,
            to: '/places/set?from=site&show=all',
          },
        ]
      : []),
  ];

  const byHand = making ? (
    <div className={styles.hand}>
      <NewPlace under={null} onClose={() => setMaking(false)} onMade={() => setMaking(false)} />
    </div>
  ) : (
    <Button variant="ghost" icon={Plus} onClick={() => setMaking(true)}>
      Make a building by hand
    </Button>
  );

  if (free === 0) {
    return (
      <div className={styles.start}>
        <ListThatWaits />
        <EmptyState
          icon={MapPinned}
          title="No devices yet"
          description="Places shows where things are once Nocturne knows them. Switches nobody can read are written down in one line each."
          action={
            <>
              <Button variant="primary" onClick={() => void navigate(GET_DEVICES.to)}>
                {GET_DEVICES.label}
              </Button>
              {/* Where most switches have no management there is nothing to find. */}
              <Button onClick={() => void navigate('/places/set')}>Write switches down</Button>
              <PasteButton size="md" />
              <Button onClick={() => void navigate('/lab')}>Practise in a lab</Button>
            </>
          }
        />
        {byHand}
      </div>
    );
  }
  return (
    <div className={styles.start}>
      <ListThatWaits />
      <EmptyState
        icon={MapPinned}
        title={free === 1 ? 'Your one device has no place yet' : `Your ${free} devices have no place yet`}
        description="Say once which building each switch is in. What hangs on it can be found from there."
      />
      <ul className={styles.ways}>
        {ways.map((way) => (
          <li key={way.to}>
            <Card className={styles.way}>
              <Icon icon={way.icon} size={16} />
              <Link to={way.to}>{way.label}</Link>
              <p>{way.hint}</p>
            </Card>
          </li>
        ))}
      </ul>
      {byHand}
    </div>
  );
}
