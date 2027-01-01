/** The small pieces the list and a link's page share. */

import { Bell, CalendarClock, CircleAlert, OctagonAlert, RefreshCw, TriangleAlert } from 'lucide-react';
import { useId, type ReactNode } from 'react';
import { Link } from 'react-router';
import type { Job } from '@/api/types/core';
import type { RpcError } from '@/api/errors';
import type { RadioStatusSummary } from '@/api/types/radio';
import { Badge } from '@/design/Badge';
import { Button, type ButtonProps } from '@/design/Button';
import { Card } from '@/design/Card';
import { Icon } from '@/design/Icon';
import { TimeAgo } from '@/design/TimeAgo';
import { cx } from '@/lib/cx';
import { formatCount } from '@/lib/format';
import shared from '../Monitoring.module.css';
import { severityLabel, severityTone } from '../vocab';
import styles from './Radio.module.css';
import { airText, instruction, sentence, UNVERIFIED } from './words';

/** Two short lines in one cell of a table. */
export function Two({
  first,
  second,
  align,
}: {
  first: ReactNode;
  second?: ReactNode;
  align?: 'right';
}) {
  return (
    <span className={styles.two} data-align={align}>
      <span className={styles.line}>{first}</span>
      <span className={cx(styles.line, styles.small)}>{second}</span>
    </span>
  );
}

/**
 * Said above everything made from a read whose parser has met no real
 * device's output. `what` names the reads and operations, where they are
 * known; `some`: only the marked rows are concerned.
 */
export function Unverified({ what, some }: { what?: readonly string[]; some?: string }) {
  return (
    <div className={styles.unverified} role="note">
      <Icon icon={TriangleAlert} size={14} />
      <span className={styles.unverifiedText}>
        {UNVERIFIED} {some ?? 'Compare a figure with the device itself before you rely on it.'}
      </span>
      {what && what.length > 0 && (
        <details>
          <summary>What has not been checked</summary>
          <ul className={styles.list}>
            {what.map((entry) => (
              <li key={entry}>{airText(entry)}</li>
            ))}
          </ul>
        </details>
      )}
    </div>
  );
}

function Notice({
  kind,
  title,
  children,
  action,
}: {
  kind: 'planned' | 'refused' | 'held';
  title: ReactNode;
  children?: ReactNode;
  action?: ReactNode;
}) {
  const icon = kind === 'planned' ? CalendarClock : kind === 'held' ? CircleAlert : OctagonAlert;
  return (
    <Card padding="sm" className={styles.notice} data-kind={kind}>
      <Icon icon={icon} size={16} className={styles.noticeIcon} />
      <div className={styles.noticeBody}>
        <div className={styles.noticeTitle}>{title}</div>
        {children}
      </div>
      {action}
    </Card>
  );
}

/** As much of a query as is needed to say that it failed. */
export interface Asking<T = unknown> {
  data: T | undefined;
  error: RpcError | null;
  dataUpdatedAt: number;
  refetch: () => unknown;
}

/**
 * Said where something would stand if it could have been read: with nothing
 * in its place a question that failed looks like the answer "there is none".
 * `what` is what is not known, as the beginning of a sentence.
 */
export function NotRead({ what, query: { data, error, dataUpdatedAt, refetch } }: { what: string; query: Asking }) {
  if (!error) return null;
  return (
    <div className={cx(shared.error, styles.notRead)} role="status">
      <span>
        {what} could not be read{data !== undefined && ' again'} ({airText(error.message)}).
        {data !== undefined && (
          <>
            {' '}
            What is shown is from <TimeAgo at={dataUpdatedAt} />.
          </>
        )}
      </span>
      <Button size="sm" onClick={() => void refetch()}>
        Try again
      </Button>
    </div>
  );
}

/** Why nothing is done with a link, and what a person can do about it. */
export function HeldBy({ reasons, action }: { reasons: readonly string[]; action?: ReactNode }) {
  return (
    <Notice kind="held" title="Held: nothing is done with this link" action={action}>
      {reasons.length === 0 ? (
        <p className={styles.quiet}>The backend gave no reason.</p>
      ) : (
        <ul className={cx(styles.list, styles.quiet)}>
          {reasons.map((reason) => (
            <li key={reason}>{sentence(reason)}</li>
          ))}
        </ul>
      )}
    </Notice>
  );
}

export interface NoticesProps {
  status: Asking<RadioStatusSummary>;
  /** Only what is about this link. */
  linkId?: string;
  /** Names a link where they are listed together. */
  nameOf?: (linkId: string) => ReactNode;
}

/**
 * What the feature worked out by itself and cannot do by itself: a move back
 * that is planned and waits for a person, one that could not be planned with
 * what to do instead, and, in a build with no alerting, the alerts that have
 * nowhere else to go.
 */
export function Notices({ status: asked, linkId, nameOf }: NoticesProps) {
  const unread = <NotRead what="Whether a move back was planned, and waits for you in Changes," query={asked} />;
  const status = asked.data;
  if (!status) return unread;
  const about = <T extends { link_id: string }>(entries: readonly T[]) =>
    linkId === undefined ? entries : entries.filter((entry) => entry.link_id === linkId);
  const planned = about(status.planned);
  const refused = about(status.refused);
  const alerts = about(status.alerts ?? []);

  return (
    <>
      {unread}
      {planned.map((entry) => (
        <Notice
          key={`${entry.link_id}:${entry.change_id}`}
          kind="planned"
          title={
            <>
              Planned, and waiting for you: {airText(entry.what)}
              {nameOf && <> ({nameOf(entry.link_id)})</>}
            </>
          }
          action={
            <Link className={shared.deviceLink} to={`/changes/${encodeURIComponent(entry.change_id)}`}>
              Open the plan
            </Link>
          }
        >
          <p className={styles.quiet}>{sentence(entry.why)} It is sent only when you approve it.</p>
        </Notice>
      ))}

      {refused.map((entry) => (
        <Notice
          key={`${entry.link_id}:${entry.what}`}
          kind="refused"
          title={
            <>
              Could not be planned: {airText(entry.what)}
              {nameOf && <> ({nameOf(entry.link_id)})</>}
            </>
          }
        >
          <p className={styles.quiet}>{sentence(entry.why)}</p>
          <p className={styles.text}>{instruction(entry.what_to_do)}</p>
        </Notice>
      ))}

      {alerts.length > 0 && (
        <Card padding="sm" className={styles.notice} data-kind="held">
          <Icon icon={Bell} size={16} className={styles.noticeIcon} />
          <div className={styles.noticeBody}>
            <div className={styles.noticeTitle}>
              This build raises no alerts, so these are told here and nowhere else
            </div>
            <ul className={cx(styles.list, styles.quiet)}>
              {alerts.map((alert) => (
                <li key={`${alert.link_id}:${alert.at}:${alert.text}`}>
                  <span className={styles.row}>
                    <Badge tone={severityTone(alert.severity)}>{severityLabel(alert.severity)}</Badge>
                    <span>{sentence(alert.text)}</span>
                    {nameOf && <span>{nameOf(alert.link_id)}</span>}
                    <TimeAgo at={alert.at} />
                  </span>
                </li>
              ))}
            </ul>
          </div>
        </Card>
      )}
    </>
  );
}

/**
 * Asks for a reading of the radios. Sixty of them take minutes, so while it
 * runs it says beside the button how far it is, and leads to the job, where
 * what it met is written down and where it can be cancelled.
 */
export function ReadButton({
  label,
  reading: { pending, job },
  onRead,
}: {
  label: string;
  reading: { pending: boolean; job: Job | null };
  onRead: () => void;
}) {
  return (
    <>
      {job && (
        <Link className={shared.deviceLink} to={`/ops/jobs?job=${encodeURIComponent(job.id)}`}>
          Reading…{job.total > 1 && ` ${formatCount(job.done)} of ${formatCount(job.total)} devices done`}
        </Link>
      )}
      <Button
        size="sm"
        icon={RefreshCw}
        loading={pending}
        // A busy button hides its words, and its name goes with them.
        aria-label={pending ? label : undefined}
        onClick={onRead}
      >
        {label}
      </Button>
    </>
  );
}

export interface AskEntry extends Pick<ButtonProps, 'variant' | 'icon' | 'onClick'> {
  label: string;
  /** Why it cannot be asked for, or `null` when it can. */
  why: string | null;
}

/**
 * Buttons that may not be available, with the reason beside them. In sight
 * and not only in a tooltip: a disabled button takes no focus, so whoever
 * needs the reason most would not get it. Neighbours that one thing stops
 * share the sentence that says so.
 */
export function AskButtons({ entries }: { entries: readonly AskEntry[] }) {
  const id = useId();
  const groups: AskEntry[][] = [];
  for (const entry of entries) {
    const last = groups.at(-1);
    if (last?.[0]?.why === entry.why && last) last.push(entry);
    else groups.push([entry]);
  }
  return (
    <div className={styles.actions}>
      {groups.map((group, index) => {
        const why = group[0]?.why ?? null;
        const reason = `${id}-${index}`;
        return (
          <div key={group.map((entry) => entry.label).join()} className={styles.action}>
            {group.map(({ label, why: _, ...button }) => (
              <Button key={label} size="sm" {...button} disabled={why !== null} aria-describedby={why ? reason : undefined}>
                {label}
              </Button>
            ))}
            {why && (
              <span id={reason} className={styles.why}>
                {why}
              </span>
            )}
          </div>
        );
      })}
    </div>
  );
}
