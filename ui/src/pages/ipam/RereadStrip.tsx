/**
 * What the re-reading of the devices is doing, and what came of it.
 *
 * It stands above the screen and not in a toast: "seven of nine answered" is
 * where the next walk to a cupboard begins, and it stays until it is put away.
 */

import { CircleAlert, CircleCheck, X } from 'lucide-react';
import { Link } from 'react-router';
import type { RereadOutcome } from '@/api/types/ipam';
import { Button, IconButton } from '@/design/Button';
import { Icon } from '@/design/Icon';
import { ProgressBar } from '@/design/ProgressBar';
import { formatCount } from '@/lib/format';
import type { Rereading } from './data';
import { devicePath } from './HolderCard';
import { groupByReason, rereadWords, type ReasonGroup } from './reread';
import styles from './RereadStrip.module.css';

export function RereadStrip({ reading }: { reading: Rereading }) {
  const { running, job, outcome, failure, stopped, stop, dismiss, start } = reading;

  if (running) {
    const known = job !== undefined && job.total > 0;
    const count = known ? `${formatCount(job.done)} of ${formatCount(job.total)}` : '';
    return (
      <section className={styles.strip} aria-label="Reading the devices">
        <div className={styles.head}>
          <p className={styles.title}>
            Reading the devices{known && <span className={styles.count}> {count}</span>}
          </p>
          <p className={styles.message}>{job?.message}</p>
          <Button size="sm" variant="ghost" disabled={job === undefined} onClick={stop}>
            Stop
          </Button>
        </div>
        <ProgressBar
          size="sm"
          value={known ? job.done : undefined}
          max={known ? job.total : undefined}
          valueText={known ? `${count} devices` : undefined}
          aria-label="Devices read"
        />
      </section>
    );
  }

  if (failure !== null) {
    return (
      <Outcome
        tone="crit"
        title="The devices were not read"
        text={failure.message}
        groups={[{ title: null, groups: groupByReason(notAsked(failure.details)) }]}
        onClose={dismiss}
        again={{ label: 'Try again', run: () => start() }}
      />
    );
  }
  if (stopped) {
    return (
      <Outcome
        tone="idle"
        title="Stopped"
        text="The tables that had been read by then count. The others are as old as they were."
        groups={[]}
        onClose={dismiss}
        again={{ label: 'Read them all', run: () => start() }}
      />
    );
  }
  if (outcome === null) return null;

  const words = rereadWords(outcome);
  return (
    <Outcome
      tone={words.tone}
      title={words.title}
      text={words.changed}
      groups={words.sections}
      onClose={dismiss}
      // Asking the silent ones once more is what somebody does next.
      again={
        outcome.not_answered.length > 0
          ? {
              label: 'Ask those again',
              run: () => start(outcome.not_answered.map((device) => device.device_id)),
            }
          : undefined
      }
    />
  );
}

/** The devices a refusal names, each with its reason. */
function notAsked(details: unknown): RereadOutcome[] {
  if (typeof details !== 'object' || details === null) return [];
  const rows = (details as { not_asked?: unknown }).not_asked;
  return Array.isArray(rows) ? (rows as RereadOutcome[]) : [];
}

function Outcome({
  tone,
  title,
  text,
  groups,
  onClose,
  again,
}: {
  tone: string;
  title: string;
  text: string;
  groups: readonly { title: string | null; groups: readonly ReasonGroup[] }[];
  onClose: () => void;
  again?: { label: string; run: () => void };
}) {
  return (
    <section className={styles.strip} data-tone={tone} aria-label="What came of reading the devices">
      <div className={styles.head}>
        <Icon icon={tone === 'ok' ? CircleCheck : CircleAlert} size={14} />
        <p className={styles.title} role="status">
          {title}
        </p>
        <p className={styles.message}>{text}</p>
        {again && (
          <Button size="sm" variant="ghost" onClick={again.run}>
            {again.label}
          </Button>
        )}
        <IconButton size="sm" variant="ghost" icon={X} aria-label="Put this away" onClick={onClose} />
      </div>
      {groups.map(({ title: heading, groups: reasons }) =>
        reasons.length === 0 ? null : (
          <div key={heading ?? ''} className={styles.section}>
            {heading !== null && <h3 className={styles.heading}>{heading}</h3>}
            <ul className={styles.reasons}>
              {reasons.map(({ reason, devices }) => (
                <li key={reason}>
                  <Devices devices={devices} /> <span className={styles.reason}>{reason}</span>
                </li>
              ))}
            </ul>
          </div>
        ),
      )}
    </section>
  );
}

const NAMED = 6;

function Devices({ devices }: { devices: ReasonGroup['devices'] }) {
  const rest = devices.length - NAMED;
  return (
    <>
      {devices.slice(0, NAMED).map(({ id, name }, index) => (
        <span key={id}>
          {index > 0 && ', '}
          <Link to={devicePath(id)}>{name}</Link>
        </span>
      ))}
      {rest > 0 && ` and ${formatCount(rest)} more`}:
    </>
  );
}
