/** The small pieces the list and a link's page share. */

import { Bell, CalendarClock, CircleAlert, OctagonAlert, TriangleAlert } from 'lucide-react';
import { useId, type ReactNode } from 'react';
import { Link } from 'react-router';
import type { RadioStatusSummary } from '@/api/types/radio';
import { Badge } from '@/design/Badge';
import { Button, type ButtonProps } from '@/design/Button';
import { Card } from '@/design/Card';
import { Icon } from '@/design/Icon';
import { TimeAgo } from '@/design/TimeAgo';
import { cx } from '@/lib/cx';
import shared from '../Monitoring.module.css';
import { severityLabel, severityTone } from '../vocab';
import styles from './Radio.module.css';
import { airText, sentence, UNVERIFIED } from './words';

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
      <span>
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

/** Why nothing is done with a link. */
export function HeldBy({ reasons }: { reasons: readonly string[] }) {
  return (
    <Notice kind="held" title="Held: nothing is done with this link">
      {reasons.length === 0 ? (
        <p className={styles.quiet}>The backend gave no reason.</p>
      ) : (
        <ul className={cx(styles.list, styles.quiet)}>
          {reasons.map((reason) => (
            <li key={reason}>{sentence(airText(reason))}</li>
          ))}
        </ul>
      )}
    </Notice>
  );
}

export interface NoticesProps {
  status: RadioStatusSummary | undefined;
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
export function Notices({ status, linkId, nameOf }: NoticesProps) {
  if (!status) return null;
  const about = <T extends { link_id: string }>(entries: readonly T[]) =>
    linkId === undefined ? entries : entries.filter((entry) => entry.link_id === linkId);
  const planned = about(status.planned);
  const refused = about(status.refused);
  const alerts = about(status.alerts ?? []);

  return (
    <>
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
          <p className={styles.quiet}>{sentence(airText(entry.why))} It is sent only when you approve it.</p>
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
          <p className={styles.quiet}>{sentence(airText(entry.why))}</p>
          <p className={styles.text}>{sentence(airText(entry.what_to_do))}</p>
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
                    <span>{sentence(airText(alert.text))}</span>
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
 * A button that may not be available, with the reason beside it. In sight
 * and not only in a tooltip: a disabled button takes no focus, so whoever
 * needs the reason most would not get it.
 */
export function AskButton({ why, children, ...rest }: Omit<ButtonProps, 'disabled'> & { why: string | null }) {
  const id = useId();
  return (
    <div className={styles.action}>
      <Button size="sm" {...rest} disabled={why !== null} aria-describedby={why ? id : undefined}>
        {children}
      </Button>
      {why && (
        <span id={id} className={styles.why}>
          {why}
        </span>
      )}
    </div>
  );
}
