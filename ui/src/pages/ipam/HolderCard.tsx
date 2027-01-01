/**
 * One holder of an address: who, with which MAC, by whom made, plugged in
 * where, and from when until when.
 *
 * Every part of it leads somewhere, because "02:4e:43:10:0f:01" is where the
 * work begins and not where it ends: the name to the device, the MAC to
 * everything else that has it, the port to the switch.
 */

import { Link } from 'react-router';
import type { Holder } from '@/api/types/ipam';
import { TimeAgo } from '@/design/TimeAgo';
import { cx } from '@/lib/cx';
import styles from './HolderCard.module.css';
import {
  endText,
  holderTitle,
  makerText,
  portWords,
  seenByText,
  stayText,
  titledByMaker,
} from './history';
import { useNowFor } from './useNowFor';

/** The page of a device. */
export function devicePath(id: string): string {
  return `/devices/${encodeURIComponent(id)}`;
}

export interface HolderCardProps {
  holder: Holder;
  /** In a lab every MAC is made up, and none of them has a maker. */
  inLab: boolean;
  /** Looks for everything that has this MAC. */
  onFindMac: (mac: string) => void;
  /** Leaves out in whose table it was seen, where that is said beside it. */
  brief?: boolean;
  className?: string;
}

export function HolderCard({ holder, inLab, onFindMac, brief = false, className }: HolderCardProps) {
  const now = useNowFor(holder.last_seen);
  const { mac, port } = holder;
  const title = holderTitle(holder);
  const words = port ? portWords(port) : null;

  return (
    <div className={cx(styles.card, className)} data-current={holder.current || undefined}>
      <p className={styles.title}>
        {holder.device_id ? <Link to={devicePath(holder.device_id)}>{title}</Link> : title}
        {holder.name_from === 'record' && <span className={styles.quiet}> as somebody wrote it down</span>}
      </p>
      <p className={styles.line}>
        {mac === null ? (
          <span className={styles.quiet}>The device did not say with which MAC.</span>
        ) : (
          <>
            <button
              type="button"
              className={styles.mac}
              title="Everything that has this MAC"
              onClick={() => onFindMac(mac)}
            >
              {mac}
            </button>
            {!titledByMaker(holder) && (
              <span className={styles.quiet}>{makerText(holder, inLab)}</span>
            )}
          </>
        )}
      </p>
      {port && words && (
        <p className={styles.line}>
          {words.before} <Link to={devicePath(port.device_id)}>{port.device}</Link>{' '}
          <span className={styles.mono}>{words.after}</span>{' '}
          {/* A port of last week sends somebody to the wrong cupboard. */}
          <span className={styles.quiet}>
            by a table read <TimeAgo at={port.seen_at} />
          </span>
        </p>
      )}
      {!port && holder.port_unknown && <p className={styles.quiet}>{holder.port_unknown}</p>}
      <p className={styles.line}>{stayText(holder)}</p>
      <p className={styles.quiet}>{endText(holder, now)}</p>
      {!brief && holder.seen_by.length > 0 && (
        <p className={styles.quiet}>{holder.seen_by.map(seenByText).join(' · ')}</p>
      )}
    </div>
  );
}
