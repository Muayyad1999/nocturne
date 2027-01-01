/**
 * Every stored version of one history, newest first: its number, when it
 * came, the lines it changed and whose doing it was.
 *
 * The number is the device's own, counted from 1, and it is never given to
 * another version; so where versions have been deleted the list says which,
 * rather than jumping from 9 to 4 and leaving the reader to wonder.
 */

import { Ellipsis, Pin } from 'lucide-react';
import { useEffect, useRef, type KeyboardEvent } from 'react';
import { Link } from 'react-router';
import type { ConfigVersion, VersionChange } from '@/api/types/config';
import { Badge } from '@/design/Badge';
import { Button, IconButton } from '@/design/Button';
import { Checkbox } from '@/design/Checkbox';
import { DropdownMenu } from '@/design/DropdownMenu';
import { Icon } from '@/design/Icon';
import type { MenuEntry } from '@/design/Menu';
import { TimeAgo } from '@/design/TimeAgo';
import { Tooltip } from '@/design/Tooltip';
import { cx } from '@/lib/cx';
import { formatCount, plural } from '@/lib/format';
import { changeName, loadedWords, madeBy, noLongerKept, whyKept } from './wording';
import styles from './History.module.css';
import { originLabel } from './vocab';

export interface VersionListProps {
  /** Newest first, as far as they are loaded. */
  versions: readonly ConfigVersion[];
  /** How many there are, loaded or not. */
  total: number;
  /** The versions on screen: one, or the two that are compared. */
  shown: readonly number[];
  onOpen: (id: number) => void;
  /** The versions chosen for a comparison, at most two. */
  ticked: readonly number[];
  onTick: (id: number) => void;
  /** Loads older ones; left out when there are none. */
  onMore?: () => void;
  loadingMore: boolean;
  actions: readonly MenuEntry[];
}

export function VersionList({
  versions,
  total,
  shown,
  onOpen,
  ticked,
  onTick,
  onMore,
  loadingMore,
  actions,
}: VersionListProps) {
  const list = useRef<HTMLUListElement>(null);
  const oldest = versions.at(-1);

  // A link may lead to a version far down the list. Only the list moves: on a phone the
  // page has just brought the version that was opened into view, below it.
  const first = shown[0];
  useEffect(() => {
    const box = list.current?.getBoundingClientRect();
    const row = list.current?.querySelector('[data-on]')?.getBoundingClientRect();
    if (!list.current || !box || !row) return;
    if (row.top < box.top) list.current.scrollTop -= box.top - row.top;
    else if (row.bottom > box.bottom) list.current.scrollTop += row.bottom - box.bottom;
  }, [first]);

  /** Up and down walk through the versions; Enter opens the one with the focus. */
  const onKeyDown = (event: KeyboardEvent<HTMLUListElement>) => {
    if (event.key !== 'ArrowDown' && event.key !== 'ArrowUp') return;
    const buttons = [...(list.current?.querySelectorAll<HTMLElement>('[data-version-button]') ?? [])];
    const index = buttons.indexOf(event.target as HTMLElement);
    if (index < 0) return;
    event.preventDefault();
    buttons[index + (event.key === 'ArrowDown' ? 1 : -1)]?.focus();
  };

  return (
    <div className={styles.versions}>
      <div className={styles.versionsHead}>
        <span data-testid="version-count">{loadedWords(versions.length, total)}</span>
        {versions.length > 1 && (
          <span className={styles.hint}>
            {ticked.length === 1 ? 'Tick one more to compare' : 'Tick two to compare'}
          </span>
        )}
        <DropdownMenu
          aria-label="Actions for these versions"
          items={actions}
          placement="bottom-end"
          trigger={
            <IconButton icon={Ellipsis} size="sm" aria-label="Actions for these versions" className={styles.listMenu} />
          }
        />
      </div>
      <ul ref={list} className={styles.versionList} aria-label="Stored versions" onKeyDown={onKeyDown}>
        {versions.map((version, index) => {
          const older = versions[index + 1];
          const gap = older ? noLongerKept(version.number, older.number) : '';
          const on = shown.includes(version.id);
          const change = madeBy(version);
          return (
            <li key={version.id}>
              <div
                className={cx(styles.version, on && styles.versionOn)}
                data-testid="version-row"
                data-on={on || undefined}
              >
                <Checkbox
                  checked={ticked.includes(version.id)}
                  onChange={() => onTick(version.id)}
                  aria-label={`Compare version ${version.number}`}
                />
                <div className={styles.versionBody}>
                  <button
                    type="button"
                    className={styles.versionButton}
                    data-version-button
                    aria-current={on || undefined}
                    onClick={() => onOpen(version.id)}
                  >
                    <span className={styles.versionWhen}>
                      <span className={styles.versionNumber}>Version {version.number}</span>
                      {index === 0 && <Badge tone="accent">Newest</Badge>}
                      {version.pinned && (
                        <Tooltip content={`Pinned: ${whyKept(version)}`}>
                          <span className={styles.pin}>
                            <Icon icon={Pin} size={11} label="Pinned" />
                          </span>
                        </Tooltip>
                      )}
                      <TimeAgo at={version.first_seen} className={styles.versionTime} />
                    </span>
                    <span className={styles.versionMeta}>
                      <LinesChanged version={version} />
                      {!change && <span>{originLabel(version.origin)}</span>}
                    </span>
                  </button>
                  {change && <ChangeNote change={change} className={styles.versionChange} />}
                </div>
              </div>
              {gap && <p className={styles.gone}>{gap}</p>}
            </li>
          );
        })}
        {oldest && !onMore && oldest.number > 1 && (
          <li>
            <p className={styles.gone}>{noLongerKept(oldest.number, 0)}</p>
          </li>
        )}
        {onMore && (
          <li className={styles.more}>
            <Button size="sm" variant="ghost" loading={loadingMore} onClick={onMore}>
              Show older versions
            </Button>
          </li>
        )}
      </ul>
    </div>
  );
}

/** Lines added and removed; the size, for a version that has nothing before it. */
export function LinesChanged({
  version,
}: {
  version: Pick<ConfigVersion, 'added' | 'removed' | 'lines' | 'bytes' | 'previous_id'>;
}) {
  if (version.added === undefined || version.removed === undefined) {
    // Damaged: nobody will ever count it.
    if (version.bytes === undefined) return <span>cannot be read any more</span>;
    // Its size in the place of what it changed would be taken for that.
    if (version.previous_id !== undefined) return <span>not counted yet</span>;
    return <span>{plural(version.lines, 'line')}</span>;
  }
  return (
    <span className={styles.delta} data-testid="version-delta">
      <span aria-hidden data-kind="add">
        +{formatCount(version.added)}
      </span>
      <span aria-hidden data-kind="remove">
        −{formatCount(version.removed)}
      </span>
      <span className="visually-hidden">
        {plural(version.added, 'line')} added, {formatCount(version.removed)} removed
      </span>
    </span>
  );
}

/** Whose doing a version was, with the way there. */
export function ChangeNote({ change, className }: { change: VersionChange; className?: string }) {
  const words = change.role === 'saved' ? 'Saved by' : change.role === 'after' ? 'After' : 'Before';
  if (change.gone) {
    return (
      <span className={className} data-testid="version-change">
        {words} a change that has been deleted since
      </span>
    );
  }
  return (
    <span className={className} data-testid="version-change">
      {words}{' '}
      <Link to={`/changes/${encodeURIComponent(change.id)}`} title={change.title}>
        {changeName(change)}
      </Link>
      {change.state === 'rolled_back' && change.role === 'after' && ', which was rolled back'}
    </span>
  );
}
