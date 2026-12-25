/**
 * How far this link has come: what has been shown to work on it, and what the
 * next step needs. The change engine keeps these records and enforces the
 * steps; the page only shows them.
 */

import { Circle, CircleCheck, CircleDot } from 'lucide-react';
import { Link } from 'react-router';
import type { LinkDetail, Proof, Rung } from '@/api/types/radio';
import { Badge } from '@/design/Badge';
import { Icon } from '@/design/Icon';
import { Panel } from '@/design/Panel';
import { TimeAgo } from '@/design/TimeAgo';
import { formatDuration } from '@/lib/format';
import shared from '../Monitoring.module.css';
import type { Names } from './can';
import styles from './Radio.module.css';
import { airText, REACH_LABEL, sentence } from './words';

const RUNGS: readonly { title: string; detail: string }[] = [
  { title: 'Observe', detail: 'The link is read, charted and evaluated. This needs nothing.' },
  {
    title: 'Survey',
    detail: 'You approve a survey of an end that is reached directly. It informs the recommendation; no change waits for one.',
  },
  {
    title: 'Test the revert',
    detail: 'The order that undoes a change by itself is shown to run on the master, and on the slave if its list is to be changed.',
  },
  {
    title: 'Supervised moves',
    detail: 'You approve each move, every time. There is no step after this one: nothing is changed without a person.',
  },
];

/** Which proofs belong under which rung. */
const PROVES: Record<Proof['kind'], number> = { survey: 1, guard: 2, prepare: 2, retune: 3 };

export function Ladder({ detail, names }: { detail: LinkDetail; names: Names }) {
  const done = new Map<number, Rung>(detail.ladder.map((rung) => [rung.rung, rung]));
  // Surveys inform and gate nothing, so the next step may be past one that was not taken.
  const next = RUNGS.findIndex((_, rung) => rung !== 1 && done.get(rung)?.done === false);

  return (
    <Panel title="What has been shown to work">
      <ol className={styles.ladder}>
        {RUNGS.map(({ title, detail: what }, index) => {
          const rung = done.get(index);
          const proofs = detail.proofs.filter((proof) => PROVES[proof.kind] === index).sort((a, b) => b.at - a.at);
          return (
            <li
              key={title}
              className={styles.rung}
              data-done={rung?.done || undefined}
              data-next={index === next || undefined}
              aria-current={index === next ? 'step' : undefined}
            >
              <Icon icon={rung?.done ? CircleCheck : index === next ? CircleDot : Circle} size={20} className={styles.rungIcon} />
              <div className={styles.stackTight}>
                <div className={styles.rungHead}>
                  {title}
                  <Badge tone={rung?.done ? 'ok' : index === next ? 'accent' : 'neutral'} variant="outline">
                    {rung === undefined ? 'not known' : rung.done ? 'done' : index === next ? 'next' : 'not yet'}
                  </Badge>
                </div>
                <p className={styles.quiet}>{what}</p>
                {rung && !rung.done && rung.missing && (
                  <p className={styles.text}>Missing: {sentence(airText(rung.missing))}</p>
                )}
                {proofs.length > 0 && (
                  <ul className={styles.list}>
                    {proofs.map((proof) => (
                      <ProofLine key={proof.id} proof={proof} detail={detail} names={names} />
                    ))}
                  </ul>
                )}
              </div>
            </li>
          );
        })}
      </ol>
    </Panel>
  );
}

const PROOF: Record<Proof['kind'], string> = {
  guard: 'Revert tested',
  prepare: 'List changed',
  retune: 'Moved',
  survey: 'Surveyed',
};

function ProofLine({ proof, detail, names }: { proof: Proof; detail: LinkDetail; names: Names }) {
  const side = detail.ends.findIndex(({ end }) => end.device_id === proof.device_id);
  const where = side === -1 ? `another device (${proof.interface})` : names[side as 0 | 1];
  const measured = measuredText(proof);
  return (
    <li className={styles.proof} data-invalid={!proof.valid || undefined}>
      <Link className={shared.deviceLink} to={`/changes/${encodeURIComponent(proof.change_id)}`}>
        {PROOF[proof.kind]}
      </Link>{' '}
      on {where} <TimeAgo at={proof.at} />, software {proof.software}, as {proof.account},{' '}
      {lowerFirst(REACH_LABEL[proof.reach])}.
      {proof.kind === 'guard' && ` ${stagesText(proof)}`}
      {measured && ` ${measured}`}
      {!proof.valid && (
        <>
          {' '}
          <strong>
            No longer counts
            {proof.invalid_because ? `: ${sentence(airText(proof.invalid_because))}` : '.'}
          </strong>
        </>
      )}
    </li>
  );
}

function lowerFirst(text: string): string {
  return text.charAt(0).toLowerCase() + text.slice(1);
}

/** A test may stop short of the radio itself, and must not read like one that did not. */
function stagesText({ stages, real_line_from }: Proof): string {
  if (!stages.frame) return 'The order did not run as it should.';
  if (stages.real_line) return 'The order ran on time and set the radio to its own values.';
  if (real_line_from) {
    return 'The order ran on time. The line that sets the radio was not run here: it was seen to work on another radio of the same role and software.';
  }
  return 'The order ran on time. The line that sets the radio was not tried, so this is half a proof.';
}

function measuredText({ kind, measured }: Proof): string | null {
  const parts = [
    measured.fired_after_s != null ? `it ran after ${seconds(measured.fired_after_s)}` : null,
    measured.follow_s != null ? `the slave followed in ${seconds(measured.follow_s)}` : null,
    measured.management_return_s != null ? `the device answered again after ${seconds(measured.management_return_s)}` : null,
    measured.outage_s != null ? `the link was down for ${seconds(measured.outage_s)}` : null,
    kind === 'guard' && measured.blinked != null
      ? measured.blinked
        ? 'the radio restarted'
        : 'the radio did not restart'
      : null,
  ].filter((part) => part !== null);
  if (parts.length === 0) return null;
  return `Measured: ${parts.join('; ')}.`;
}

function seconds(value: number): string {
  return formatDuration(value * 1000);
}
