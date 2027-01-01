/**
 * What is known and what is not, in numbers that add up. Each number is a
 * filter, and beside it stands what makes it smaller.
 */

import { Ellipsis } from 'lucide-react';
import type { Coverage, CoverageCount, CoverageGroup } from '@/api/types/cameras/list';
import type { Offer, Reading } from '@/api/types/cameras/place';
import { Button, IconButton } from '@/design/Button';
import { DropdownMenu } from '@/design/DropdownMenu';
import { Popover } from '@/design/Popover';
import { Spinner } from '@/design/Spinner';
import { TimeAgo } from '@/design/TimeAgo';
import { Link } from 'react-router';
import { useNarrow } from '../frame/useNarrow';
import { useOffers } from '../offers';
import { COUNTING } from '../words/list';
import { READING, readingLine } from '../words/place';
import styles from './List.module.css';

export interface CountingLineProps {
  coverage: Coverage;
  reading: Reading;
  active: string | undefined;
  onGroup: (group: CoverageGroup | null) => void;
}

export function CountingLine({ coverage, reading, active, onGroup }: CountingLineProps) {
  const offers = useOffers();
  const narrow = useNarrow();
  const groups = (
    <ul className={styles.groups}>
      {coverage.groups.map((group) => (
        <Group
          key={group.group}
          group={group}
          active={active === group.group}
          busy={offers.busy}
          onPick={() => onGroup(active === group.group ? null : group.group)}
          onFix={(offer) => void offers.run(offer)}
        />
      ))}
    </ul>
  );
  return (
    <section className={styles.counting} aria-live="polite" aria-atomic="false">
      <p className={styles.countingText} dir="auto">
        <strong>{coverage.groups.length > 1 ? coverage.head : coverage.text}</strong> <ReadingLine reading={reading} />
      </p>
      {coverage.groups.length > 1 &&
        // On a phone the cameras come first, and the numbers are a press away.
        (narrow ? (
          <details open={active !== undefined || undefined}>
            <summary>{COUNTING.parts}</summary>
            {groups}
          </details>
        ) : (
          groups
        ))}
    </section>
  );
}

interface GroupProps {
  group: CoverageCount;
  active: boolean;
  busy: boolean;
  onPick: () => void;
  onFix: (offer: Offer) => void;
}

function Group({ group, active, busy, onPick, onFix }: GroupProps) {
  const [first, ...more] = group.fix ?? [];
  return (
    <li className={styles.group} data-active={active || undefined}>
      <button type="button" className={styles.groupText} dir="auto" aria-pressed={active} onClick={onPick}>
        {group.text}
      </button>
      {first && (
        <Button size="sm" variant="ghost" loading={busy} onClick={() => onFix(first)}>
          {first.label}
        </Button>
      )}
      {more.length > 0 && (
        <DropdownMenu
          aria-label={group.text}
          trigger={<IconButton icon={Ellipsis} size="sm" aria-label={group.text} tooltip={false} />}
          items={more.map((offer) => ({ label: offer.label, onSelect: () => onFix(offer) }))}
        />
      )}
    </li>
  );
}

/** How much was looked at, how old it is, and who could not be asked. */
export function ReadingLine({ reading }: { reading: Reading }) {
  const notRead = reading.not_read ?? [];
  return (
    <span className={styles.reading}>
      {reading.asking && <Spinner size={12} label={null} />}
      <span>{readingLine(reading)}</span>
      {reading.oldest_at !== undefined && reading.read > 0 && (
        <span>
          {READING.oldest} <TimeAgo at={reading.oldest_at} />
        </span>
      )}
      {notRead.length > 0 && (
        <Popover
          aria-label={READING.notReadTitle}
          trigger={
            <button type="button" className={styles.textButton}>
              {READING.notRead(notRead.length)}
            </button>
          }
        >
          {(close) => (
            <div className={styles.notRead}>
              <p>{READING.notReadHelp}</p>
              <ul>
                {notRead.map((one) => (
                  <li key={one.device_id}>
                    <Link to={`/devices/${one.device_id}`} onClick={close}>
                      {one.name}
                    </Link>{' '}
                    <span className={styles.muted}>{one.why}</span>
                  </li>
                ))}
              </ul>
            </div>
          )}
        </Popover>
      )}
    </span>
  );
}
