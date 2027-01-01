/**
 * The building of something that was found on a port.
 *
 * Where the thing itself is, only `places.where` can say. Until a build
 * answers it, this says what somebody wrote of the switch, as a sentence about
 * the switch: what hangs on a small switch behind that port can be in another
 * building, and the words must not claim more.
 */

import { Building2 } from 'lucide-react';
import { Link } from 'react-router';
import { useHasMethod, useRpc } from '@/api/hooks';
import type { WhereAnswer, WhereParams } from '@/api/types/places/where';
import { Icon } from '@/design/Icon';
import { placePath } from '../shared/doors';
import { Known } from '../shared/Known';
import { Name, Way } from '../shared/Way';
import styles from './at.module.css';
import { useWhere } from './useWhere';
import { fromBuilding } from './words';

export interface FoundPlaceProps {
  /** What was found, as it was asked for: an address. */
  query: string;
  /** The port it is on. */
  port: { device_id: string; device: string; macs_on_port: number };
  /** Nothing of a lab is in a building. */
  isLab?: boolean;
  /** The pages of a phone have their own address of a place. */
  pathOf?: (placeId: string) => string;
}

export function FoundPlace({ query, port, isLab = false, pathOf = placePath }: FoundPlaceProps) {
  const canAsk = useHasMethod('places.where') === true && !isLab;
  const asked = useRpc<WhereAnswer>('places.where', { queries: [query] } satisfies WhereParams, {
    enabled: canAsk,
    invalidateOn: ['places.changed'],
  });
  const of = useWhere(isLab ? [] : [port.device_id]);
  const itself = asked.data?.rows[0];
  const row = of.rows?.get(port.device_id);

  if (itself?.place) {
    return (
      <p className={styles.found}>
        <Icon icon={Building2} size={14} />
        <Link className={styles.link} to={pathOf(itself.place.id)}>
          <Way names={fromBuilding({ place: { ...itself.place, ref: '', from: 'written' } })} />
        </Link>
        <Known basis={itself.place.basis} />
        {!itself.place.sure && <span className={styles.muted}>probably</span>}
      </p>
    );
  }
  if (isLab || !of.offered) return null;
  if (of.error && !of.rows) {
    return (
      <p className={styles.found}>
        <span className={styles.muted}>The place of {port.device} could not be read: {of.error.message}</span>
      </p>
    );
  }
  if (!row) return null;
  return (
    <p className={styles.found}>
      <Icon icon={Building2} size={14} />
      {row.place ? (
        <span className={styles.text}>
          <Name>{port.device}</Name> is in{' '}
          <Link className={styles.link} to={pathOf(row.place.id)}>
            <Way names={fromBuilding(row)} />
          </Link>
          {row.at && (
            <>
              , <Name>{row.at}</Name>
            </>
          )}{' '}
          <Known basis={row.place.basis} />
          <span className={styles.muted}>
            {' '}
            {port.macs_on_port > 1
              ? `${port.macs_on_port} addresses are on this port: with a small switch behind it, this one can be somewhere else.`
              : 'It is on this port or behind it: a switch without management in between is not seen, and can be somewhere else.'}
          </span>
        </span>
      ) : (
        <span className={styles.text}>
          Nobody wrote where <Link className={styles.link} to={`/devices/${encodeURIComponent(port.device_id)}`}>{port.device}</Link> is.
        </span>
      )}
    </p>
  );
}
