/**
 * How the written device is reached, and what that rests on: the walk hop by
 * hop in the engine's own sentences, the links it could not ask, and what the
 * last move of this radio showed.
 *
 * A reach that was worked out, one a test contradicted and one with a gap in
 * it are three different things, and each says which it is.
 */

import { Link } from 'react-router';
import type { RadioPlanReach } from '@/api/types/changes';
import { StatusPill } from '@/design/StatusPill';
import { TimeAgo } from '@/design/TimeAgo';
import { formatDateTime } from '@/lib/time';
import { Notice } from './Notice';
import { asSentence, REACH_LABEL, REACH_TONE, reachSentence } from './words';
import styles from './radio.module.css';

export interface ReachViewProps {
  reach: RadioPlanReach;
  /** The written device's name. */
  device: string;
  /** Worked out from stored reads and not for a plan: when the reads were made, where there were any. */
  asOf?: number | null;
}

export function ReachView({ reach, device, asOf }: ReachViewProps) {
  const test = reach.last_test ?? undefined;
  return (
    <>
      <div className={styles.actions}>
        <StatusPill tone={REACH_TONE[reach.value]} data-testid="reach">
          {REACH_LABEL[reach.value]}
        </StatusPill>
        {asOf != null && (
          <span className={styles.text}>
            as of {formatDateTime(asOf)} (<TimeAgo at={asOf} />), from stored reads; a plan reads again
          </span>
        )}
      </div>
      <p className={styles.text}>{reachSentence(reach.value, device, reach.via ?? undefined)}</p>

      {test && !test.passed && (
        <Notice tone="warn" testId="reach-test">
          <strong>
            <Link to={`/changes/${test.change_id}`}>The retune of {formatDateTime(test.at)}</Link> did not
            show {device} answering while its link was down
          </strong>
          <span>
            {asSentence(test.seen)} If {device} is reached through its link, this retune will be put back the same way.
          </span>
        </Notice>
      )}
      {test?.passed && (
        <p className={styles.text} data-testid="reach-test">
          <Link to={`/changes/${test.change_id}`}>The retune of {formatDateTime(test.at)}</Link> showed{' '}
          {device} answering while its link was down.
        </p>
      )}

      {reach.evidence.length > 0 ? (
        <ol className={styles.walk} aria-label={`The way from ${device} to Nocturne, hop by hop`}>
          {reach.evidence.map((hop, index) => (
            <li key={`${index}-${hop}`}>{hop}</li>
          ))}
        </ol>
      ) : (
        <p className={styles.text}>The engine gave no evidence for this.</p>
      )}

      {reach.not_seen.length > 0 && (
        <Notice tone="warn" testId="reach-not-seen">
          <strong>Not seen: {reach.not_seen.join(', ')}</strong>
          <span>If one of these is on the way, Nocturne cannot tell.</span>
        </Notice>
      )}
    </>
  );
}
