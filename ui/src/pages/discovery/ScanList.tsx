/**
 * The scans the engine keeps, newest first.
 *
 * Each row is a link (a person opens last week's sweep in a second tab to
 * compare), with a delete button beside it. The line under the targets is
 * what the scan found *when it ran*: "new then", because the inventory and
 * the ignore list have moved since and only the open scan's table is re-read
 * against them.
 */

import { Radar, Trash, Waypoints } from 'lucide-react';
import { useEffect, useRef } from 'react';
import { Link } from 'react-router';
import type { Scan } from '@/api/types/discovery';
import { IconButton } from '@/design/Button';
import { Icon } from '@/design/Icon';
import { Skeleton } from '@/design/Skeleton';
import { StatusPill } from '@/design/StatusPill';
import { TimeAgo } from '@/design/TimeAgo';
import { kindLabel, scanLine, stateLabel, stateTone } from './live';
import styles from './ScanList.module.css';

export interface ScanListProps {
  scans: readonly Scan[];
  selectedId: string | null;
  onDelete: (scan: Scan) => void;
}

export function ScanList({ scans, selectedId, onDelete }: ScanListProps) {
  const listRef = useRef<HTMLUListElement>(null);
  // Beside the dock the list is a short strip above the open scan, and the
  // open one must not be the one hidden below its fold.
  useEffect(() => {
    listRef.current?.querySelector('[aria-current="page"]')?.scrollIntoView({ block: 'nearest' });
  }, [selectedId]);

  return (
    <ul ref={listRef} className={styles.list} aria-label="Scans kept">
      {scans.map((scan) => {
        const label = scan.targets || '(nothing named)';
        return (
          <li key={scan.id} className={styles.item} data-selected={scan.id === selectedId || undefined}>
            <Link
              className={styles.link}
              to={`/discovery/${scan.id}`}
              aria-current={scan.id === selectedId ? 'page' : undefined}
              aria-label={`${kindLabel(scan.kind)} of ${label}, ${stateLabel(scan.state)}`}
            >
              <span className={styles.top}>
                <Icon icon={scan.kind === 'crawl' ? Waypoints : Radar} size={14} className={styles.kind} />
                <span className={styles.targets} title={label}>
                  {label}
                </span>
              </span>
              {scan.note && (
                <span className={styles.note} title={scan.note}>
                  {scan.note}
                </span>
              )}
              <span className={styles.meta}>
                <StatusPill tone={stateTone(scan.state)}>{stateLabel(scan.state)}</StatusPill>
                <TimeAgo at={scan.started_at} className={styles.when} />
              </span>
              <span className={styles.line}>{scanLine(scan)}</span>
            </Link>
            <IconButton
              icon={Trash}
              size="sm"
              variant="ghost"
              className={styles.delete}
              aria-label={`Delete the ${kindLabel(scan.kind).toLowerCase()} of ${label}`}
              onClick={() => onDelete(scan)}
            />
          </li>
        );
      })}
    </ul>
  );
}

export function ScanListSkeleton() {
  return (
    <div className={styles.list} aria-label="Loading the scans" aria-busy="true">
      {[0, 1, 2].map((key) => (
        <div key={key} className={styles.skeleton}>
          <Skeleton width="70%" />
          <Skeleton width="45%" />
        </div>
      ))}
    </div>
  );
}
