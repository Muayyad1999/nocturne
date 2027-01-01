/**
 * What the latest evaluation says to do with the link, in a sentence, with
 * what that sentence stands on and what is missing from it.
 *
 * The figure is never shown without what it means and which end it was
 * computed from: "+22%" on its own reads as a promise, and on a radio whose
 * survey decodes networks and measures no airtime it is an upper limit.
 */

import { ArrowRightLeft, ListPlus, Radio, RefreshCw, Shuffle } from 'lucide-react';
import { useHasMethod, useRpcMutation } from '@/api/hooks';
import type { Channel, Evaluation, LedgerGuard, LinkControl, LinkDetail, Move, RadioSettings } from '@/api/types/radio';
import { Button } from '@/design/Button';
import { EmptyState } from '@/design/EmptyState';
import { Panel } from '@/design/Panel';
import { StatusPill } from '@/design/StatusPill';
import { TimeAgo } from '@/design/TimeAgo';
import { plural } from '@/lib/format';
import type { Asked } from './Asks';
import { homeOf, toPrepare, whyNoChoice, whyNoMove, whyNoPrepare, whyNotThere, type Names } from './can';
import { usePlansChanges } from './data';
import { AskButtons, type AskEntry } from './parts';
import styles from './Radio.module.css';
import {
  airText,
  channelOf,
  channelText,
  heldRow,
  HOURS,
  MEASURES,
  megahertz,
  needText,
  radarFacts,
  recommendation,
  sameChannel,
  sentence,
  type Recommendation as Said,
} from './words';

/** Under every recommendation, word for word as the specification has it. */
export const BY_ITSELF =
  'Nocturne does not change this link by itself: every change is a plan you approve in Changes.';

const PILL: Record<Said['tone'], string> = {
  ok: 'No move',
  info: 'Proposal',
  warn: 'Held',
  crit: 'Failed',
  idle: 'None',
  maint: 'None',
};

export interface RecommendationProps {
  detail: LinkDetail;
  names: Names;
  moves: readonly Move[] | undefined;
  ledger: readonly LedgerGuard[] | undefined;
  settings: RadioSettings | undefined;
  onAsk: (asked: Asked) => void;
}

export function RecommendationPanel({ detail, names, moves, ledger, settings, onAsk }: RecommendationProps) {
  const canEvaluate = useHasMethod('radio.evaluate') === true;
  const plans = usePlansChanges();
  const evaluate = useRpcMutation<Evaluation, { link_id: string }>('radio.evaluate', {
    invalidates: ['radio.'],
    errorToast: 'The link could not be evaluated',
  });
  const { evaluation, link } = detail;

  return (
    <Panel
      title="Recommendation"
      actions={
        canEvaluate ? (
          <Button
            size="sm"
            variant="ghost"
            icon={RefreshCw}
            loading={evaluate.isPending}
            onClick={() => evaluate.mutate({ link_id: link.id })}
          >
            Evaluate now
          </Button>
        ) : undefined
      }
    >
      <div className={styles.stack}>
        {evaluation ? (
          <Verdict evaluation={evaluation} names={names} control={link.control} now={channelOf(detail.ends[0].radio)} />
        ) : (
          <NoEvaluation evaluated={link.policy.evaluate} canEvaluate={canEvaluate} settings={settings} />
        )}
        <Requests detail={detail} names={names} moves={moves} ledger={ledger} onAsk={onAsk} />
        {/* Where no change of a link can be planned, none is ever there to approve. */}
        {plans && <p className={styles.quiet}>{BY_ITSELF}</p>}
      </div>
    </Panel>
  );
}

function NoEvaluation({
  evaluated,
  canEvaluate,
  settings,
}: {
  evaluated: boolean;
  canEvaluate: boolean;
  settings: RadioSettings | undefined;
}) {
  const [title, description] = !canEvaluate
    ? ['No recommendation in this build', 'This copy of Nocturne reads radio links and works out no recommendation for them.']
    : !evaluated
      ? ['This link is not evaluated', 'Evaluation is switched off in the settings of this link.']
      : settings?.enabled === false
        ? ['Links are not evaluated', 'The radio feature is switched off in its settings, so links are evaluated only when you ask.']
        : [
            'Not evaluated yet',
            settings?.evaluate_at
              ? `Every link is evaluated each day at ${settings.evaluate_at}, and whenever a survey of it is stored.`
              : 'Every link is evaluated once a day, and whenever a survey of it is stored.',
          ];
  return <EmptyState size="compact" icon={Radio} title={title ?? ''} description={description} />;
}

function Verdict({
  evaluation,
  names,
  control,
  now,
}: {
  evaluation: Evaluation;
  names: Names;
  control: LinkControl;
  /** The channel the link is on, as last read. */
  now: Channel | null;
}) {
  const said = recommendation(evaluation, control);
  const { basis, held_by, findings } = evaluation;
  const radar = radarFacts(evaluation);
  const was = evaluation.ok ? evaluation.current?.channel : undefined;

  return (
    <>
      <div className={styles.verdict}>
        <StatusPill tone={said.tone}>{said.tone === 'info' && evaluation.trial ? 'Trial' : PILL[said.tone]}</StatusPill>
        <p className={styles.verdictText}>{said.sentence}</p>
      </div>
      <p className={styles.quiet} data-testid="evaluated-at">
        Evaluated <TimeAgo at={evaluation.at} />
        {/* Every evaluation of this version says why it came out as it did. */}
        {evaluation.ok && evaluation.why == null && ' by an earlier version of Nocturne, which recorded less of it'}.
      </p>
      {was && now && !sameChannel(was, now) && (
        // An evaluation is made once a day, and a link can move in between.
        <p className={styles.text}>
          <strong>
            This was worked out while the link was on {channelText(was)}. It is on {channelText(now)} now
          </strong>
          , so none of it is about the present channel.
        </p>
      )}
      {said.grounds.map((ground) => (
        <p key={ground} className={styles.text}>
          {airText(ground)}
        </p>
      ))}

      {evaluation.ok && (
        <div className={styles.standing}>
          {held_by.length > 0 && (
            <section className={styles.wide}>
              <h4>What the evidence lacks</h4>
              <Lines items={held_by} say={heldRow} />
            </section>
          )}
          {findings.length > 0 && (
            <section className={styles.wide}>
              <h4>Found on the way</h4>
              <Lines items={findings.map((finding) => finding.text)} />
            </section>
          )}
          {basis.assumed.length > 0 && (
            <section>
              <h4>Assumed, because nobody measured it</h4>
              <Lines items={basis.assumed} />
            </section>
          )}
          {radar.length > 0 && (
            <section>
              <h4>Radar</h4>
              <ul className={styles.list}>
                {radar.map((fact) => (
                  <li key={fact}>{fact}</li>
                ))}
              </ul>
            </section>
          )}
          <section>
            <h4>What the link must carry</h4>
            <p className={styles.text}>{needText(evaluation)}</p>
          </section>
          <section>
            <h4>Computed from</h4>
            <Basis evaluation={evaluation} names={names} />
          </section>
        </div>
      )}
    </>
  );
}

function Lines({ items, say = sentence }: { items: readonly string[]; say?: (item: string) => string }) {
  return (
    <ul className={styles.list}>
      {items.map((item) => (
        <li key={item}>{say(item)}</li>
      ))}
    </ul>
  );
}

function Basis({ evaluation, names }: { evaluation: Evaluation; names: Names }) {
  const { surveys, passive, not_available } = evaluation.basis;
  return (
    <ul className={styles.list}>
      {surveys.length === 0 ? (
        <li>No survey: what is on other channels is not known, which is not the same as quiet.</li>
      ) : (
        surveys.map((survey) => (
          <li key={survey.survey_id}>
            A survey at {names[survey.end === 'master' ? 0 : 1]} <TimeAgo at={survey.at} />, in {HOURS[survey.hours]} (
            {MEASURES[survey.measures].label.toLowerCase()}
            {survey.coverage_known ? '' : ', coverage not known'}
            {survey.unverified ? ', unchecked read' : ''}).
          </li>
        ))
      )}
      <li>
        {passive.from === 'none'
          ? 'No recorded reads: monitoring held none for this link.'
          : `${plural(passive.samples, 'recorded read')} over ${plural(passive.window_days, 'day')}, with busy hours on ${plural(passive.busy_hour_days, 'day')}.`}
      </li>
      {not_available.length > 0 && <li>Without {airText(not_available.join(', '))}: these radios have no such figure.</li>}
    </ul>
  );
}

/**
 * The moves a person can ask for from here, each with the reason where it
 * cannot be made. None where Nocturne cannot write the master: what is
 * recommended there is for whoever can, and no button could ever do it.
 */
function Requests({
  detail,
  names,
  moves,
  ledger,
  onAsk,
}: Omit<RecommendationProps, 'settings'>) {
  const { evaluation, link } = detail;
  const canMove = useHasMethod('radio.retune.propose') === true && link.control !== 'slave_only';
  const canPrepare = useHasMethod('radio.prepare.propose') === true && link.control !== 'master_only';
  if (!canMove && !canPrepare) return null;

  const best = evaluation?.ok && evaluation.decision === 'proposal' ? evaluation.best : null;
  const home = homeOf(moves);
  const never = whyNoMove(detail, names, ledger, home);
  const there = best ? (never ?? whyNotThere(detail, names, best, home, ledger)) : null;
  const missing = toPrepare(detail);

  const steps: AskEntry[] = [
    ...(missing && canPrepare
      ? [
          {
            label: `Add ${megahertz(missing.control_mhz)} to the slave’s list…`,
            icon: ListPlus,
            why: whyNoPrepare(detail, names, ledger),
            onClick: () => onAsk({ kind: 'prepare', add: [missing.control_mhz] }),
          },
        ]
      : []),
    ...(best && canMove
      ? [
          {
            label: `Move to ${channelText(best)}…`,
            icon: ArrowRightLeft,
            why: there,
            onClick: () => onAsk({ kind: 'move', to: best }),
          },
        ]
      : []),
  ];
  // The slave is made ready first: moved before that, it would not follow. A
  // channel it need not be made ready for comes before a better one it must.
  if (best && !sameChannel(best, missing)) steps.reverse();

  const entries: AskEntry[] = [
    ...steps.map((step, index) => ({ ...step, variant: index === 0 ? ('primary' as const) : ('secondary' as const) })),
    ...(canMove
      ? [
          {
            label: 'Move to another channel…',
            icon: Shuffle,
            why: never ?? whyNoChoice(detail, names),
            onClick: () => onAsk({ kind: 'move', to: null }),
          },
        ]
      : []),
  ];
  return entries.length > 0 ? <AskButtons entries={entries} /> : null;
}
