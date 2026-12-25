/**
 * The device a radio change is written for: the plan a person approves it by,
 * and afterwards the record of how it went.
 *
 * It takes the place of the ordinary device card, whose plan is lines and a
 * predicted configuration. A radio change has neither: it has an order of
 * steps with waits between them, a way to the device that may run through the
 * link it is about to take down, and a revert the device carries out by
 * itself. Those are what this shows, from the plan and nothing else.
 *
 * Opening it tells the approve bar that this plan has been read, as the
 * ordinary card does, and a plan that is replaced while it is open does not.
 */

import { ArrowRight, ChevronRight, ShieldAlert, TriangleAlert } from 'lucide-react';
import { useEffect, useRef, useState, type ReactNode } from 'react';
import { Link } from 'react-router';
import { useHasMethod, useRpc } from '@/api/hooks';
import type { Change, ChangesReach, Plan, RadioPlan, Target, TargetResult } from '@/api/types/changes';
import type { ProfileList } from '@/api/types/core';
import { Badge } from '@/design/Badge';
import { Button } from '@/design/Button';
import { CodeBlock } from '@/design/CodeBlock';
import { ErrorState } from '@/design/ErrorState';
import { Skeleton } from '@/design/Skeleton';
import { LabPill, StatusPill } from '@/design/StatusPill';
import { Tooltip } from '@/design/Tooltip';
import { cx } from '@/lib/cx';
import { plural } from '@/lib/format';
import { formatDateTime } from '@/lib/time';
import { ApplyStepper, Checks } from '../ApplyStepper';
import { CommandList } from '../CommandList';
import { hitKindLabel, RISK_LABEL, riskTone, targetStateTone } from '../change';
import card from '../DeviceCard.module.css';
import { figureRows } from './figures';
import { FiguresView } from './FiguresView';
import { holdsOf } from './holds';
import { LedgerPanel } from './LedgerPanel';
import { Notice } from './Notice';
import { fallbackOf, orderOf, radioStepper } from './order';
import { FallbackView, OrderView } from './OrderView';
import { DrillResult, ProofLine } from './ProofLine';
import { ReachView } from './ReachView';
import { coverageText } from './survey';
import { SurveyResult } from './SurveyResult';
import { keyFigures, timingOf, type Lapse } from './timing';
import { TimesView } from './TimesView';
import type { LedgerRead } from './useLedger';
import {
  airText,
  anythingSent,
  inSeconds,
  kindLabel,
  linkEffect,
  noUndo,
  operationWords,
  planningSentence,
  SETTING_OPENED,
  targetStateLabel,
  whatItDoes,
  type RadioFacts,
} from './words';
import styles from './radio.module.css';

export interface RadioCardProps {
  change: Change;
  target: Target;
  facts: RadioFacts;
  /** The device is marked protected: no change to it is ever unattended. */
  protectedDevice: boolean;
  /** What is armed on either end, read once for the card and the approval. */
  ledger: LedgerRead;
  /** When the plan stops counting. */
  lapse?: Lapse;
  defaultOpen?: boolean;
  /** Called with the plan's hash the first time the card is opened. */
  onSeen?: (planHash: string) => void;
}

export function RadioCard({
  change,
  target,
  facts,
  protectedDevice,
  ledger,
  lapse,
  defaultOpen = false,
  onSeen,
}: RadioCardProps) {
  const [open, setOpen] = useState(defaultOpen);
  const plan = target.plan ?? undefined;
  const result = target.result ?? undefined;
  const hits = plan?.protected_hits ?? [];
  const { device } = facts;

  // The same two rules as the ordinary card: opening it is what "the plan was
  // read" means, and a plan that arrives while it is open was not asked for.
  const seen = useRef<string | null>(null);
  const markSeen = () => {
    if (!plan || seen.current === plan.plan_hash) return;
    seen.current = plan.plan_hash;
    onSeen?.(plan.plan_hash);
  };
  const opened = useRef(false);
  useEffect(() => {
    if (!defaultOpen || opened.current) return;
    opened.current = true;
    setOpen(true);
    markSeen();
  }, [defaultOpen, plan?.plan_hash]);

  return (
    <section className={card.card} data-open={open || undefined} data-testid="device-card" data-kind="radio">
      <h3 className={card.heading}>
        <button
          type="button"
          className={cx(card.summary, styles.summary)}
          aria-expanded={open}
          onClick={() => {
            if (!open) markSeen();
            setOpen((was) => !was);
          }}
        >
          <ChevronRight className={card.chevron} size={14} aria-hidden />
          <span className={card.name}>{device}</span>
          {facts.lab && <LabPill />}
          {protectedDevice && (
            <Tooltip content="A protected device: Nocturne never changes it unattended.">
              <Badge tone="crit">Protected device</Badge>
            </Tooltip>
          )}
          <span className={card.spacer} />
          <span className={card.count}>{plan ? kindLabel(facts) : `${kindLabel(facts)} · not planned yet`}</span>
          {plan && hits.length > 0 && (
            <Badge tone="crit" data-testid="hit-count">
              {plural(hits.length, 'protected resource')}
            </Badge>
          )}
          {plan && <Badge tone={riskTone(plan.risk.level)}>{RISK_LABEL[plan.risk.level]}</Badge>}
          {result && <StatusPill tone={targetStateTone(result.state)}>{targetStateLabel(result.state)}</StatusPill>}
        </button>
      </h3>

      {open && (
        <div className={cx(card.body, styles.body)}>
          {plan && facts.plan ? (
            <Planned
              change={change}
              target={target}
              facts={facts}
              plan={plan}
              radio={facts.plan}
              result={result}
              ledger={ledger}
              lapse={lapse}
            />
          ) : (
            <Unplanned change={change} facts={facts} ledger={ledger} />
          )}
        </div>
      )}
    </section>
  );
}

function Block({ title, children }: { title: string; children: ReactNode }) {
  return (
    <div className={card.block}>
      <h4 className={card.blockTitle}>{title}</h4>
      {children}
    </div>
  );
}

// ------------------------------------------------------------- without a plan

/** What is known before there is a plan: what is asked for, the way to the device as last read, what is armed. */
function Unplanned({ change, facts, ledger }: { change: Change; facts: RadioFacts; ledger: LedgerRead }) {
  return (
    <>
      <div className={card.block}>
        <p className={styles.lead}>{whatItDoes(facts)}</p>
        <p className={styles.text}>
          Nothing has been worked out for {facts.device} yet. {PLANNING_FIRST[facts.step]} {planningSentence(facts)}
        </p>
      </div>
      <StoredReach facts={facts} />
      <Block title="Armed reverts">
        <LedgerPanel read={ledger} facts={facts} change={change} />
      </Block>
    </>
  );
}

const PLANNING_FIRST: Record<RadioFacts['step'], string> = {
  retune: 'Planning works out the exact lines, the deadlines and the way back.',
  prepare: 'Planning works out the exact lines and the way back.',
  survey: 'Planning works out what the survey covers and how long the link may be down.',
  drill: 'Planning works out the exact lines and what the test can touch.',
  guard_remove: 'Planning works out the one line that removes it.',
};

/** The way to the device from the stored reads: a plan walks it again. */
function StoredReach({ facts }: { facts: RadioFacts }) {
  const known = useHasMethod('changes.reach');
  const reach = useRpc<ChangesReach>(
    'changes.reach',
    { device_id: facts.deviceId, interface: facts.interface },
    { enabled: known === true && facts.interface !== undefined },
  );
  if (known !== true || facts.interface === undefined) return null;
  return (
    <Block title={`How ${facts.device} is reached`}>
      {reach.data ? (
        <ReachView
          reach={{
            value: reach.data.reach,
            via: reach.data.via,
            evidence: reach.data.evidence,
            not_seen: reach.data.not_seen,
            last_test: reach.data.last_test,
          }}
          device={facts.device}
          asOf={reach.data.as_of}
        />
      ) : reach.error ? (
        <ErrorState
          size="compact"
          title={`How ${facts.device} is reached could not be worked out`}
          error={reach.error}
          onRetry={() => void reach.refetch()}
        />
      ) : (
        <Skeleton width="100%" height={64} shape="block" />
      )}
    </Block>
  );
}

// ---------------------------------------------------------------- with a plan

interface PlannedProps {
  change: Change;
  target: Target;
  facts: RadioFacts;
  plan: Plan;
  radio: RadioPlan;
  result: TargetResult | undefined;
  ledger: LedgerRead;
  lapse?: Lapse;
}

function Planned({ change, target, facts, plan, radio, result, ledger, lapse }: PlannedProps) {
  const { device, peer, step } = facts;
  const profiles = useRpc<ProfileList>('profiles.list');
  const os = profiles.data?.profiles.find((profile) => profile.id === plan.profile)?.os;
  const realDevice = os ? `a real ${os} device` : 'a real device of this type';

  const ran = result !== undefined && anythingSent(result) === true;
  const steps = orderOf(facts, plan);
  const fallback = fallbackOf(facts, plan);
  const timing = timingOf(facts);
  const holds = holdsOf(facts, ran);
  const assumed = facts.verify?.assumed ?? [];
  const engine = radio.engine ?? undefined;
  const claimed = engine ? engine.claimed : change.radio?.claimed;
  const figures = figureRows(claimed, engine?.recomputed);
  const read = [...radio.notes, ...plan.warnings];
  const effect = linkEffect(facts);

  return (
    <>
      {(radio.unverified.length > 0 || radio.setting_opened) && (
        <Notice tone="warn" testId="radio-unverified">
          {radio.unverified.length > 0 && (
            <>
              <strong>Parts of this plan have not been checked against {realDevice}</strong>
              <ul className={styles.bullets}>
                {radio.unverified.map((name) => (
                  <li key={name}>{operationWords(name)}</li>
                ))}
              </ul>
            </>
          )}
          {radio.setting_opened && <span>{SETTING_OPENED}</span>}
        </Notice>
      )}

      <Block title="What this does">
        <p className={styles.lead}>{whatItDoes(facts)}</p>
        {effect && <p className={styles.text}>{effect}</p>}
        {radio.coverage && (
          <p className={styles.text} data-testid="survey-coverage">
            {coverageText(radio.coverage, 'before')}
          </p>
        )}
        <KeyFigures facts={facts} />
      </Block>

      {read.length > 0 && (
        <Block title="Read before you approve">
          <ul className={card.reasons} data-testid="plan-warnings">
            {read.map((sentence, index) => (
              <li key={`${index}-${sentence}`}>{sentence}</li>
            ))}
          </ul>
        </Block>
      )}

      {(result || change.state === 'applying') && (
        <Outcome change={change} facts={facts} result={result} realDevice={realDevice}>
          <h5 className={card.subTitle}>Armed reverts</h5>
          <LedgerPanel read={ledger} facts={facts} change={change} />
        </Outcome>
      )}

      <Block title="Step by step">
        <OrderView steps={steps} label={`Steps of this change on ${device}`} proof={<ProofLine facts={facts} />} />
      </Block>

      {fallback && (
        <Block title={fallback.title}>
          <FallbackView fallback={fallback} device={device} />
        </Block>
      )}

      <Block title={`How ${device} is reached`}>
        <ReachView reach={radio.reach} device={device} />
      </Block>

      {timing && (
        <Block title="How long it may take">
          <TimesView timing={timing} label={`Deadlines of this change on ${device}`} />
        </Block>
      )}

      <Block title="What has to hold">
        <ul className={card.reasons} data-testid="radio-holds">
          {holds.map((hold) => (
            <li key={hold.id} data-hold={hold.id}>
              {hold.text}
            </li>
          ))}
        </ul>
        {assumed.length > 0 && (
          <Notice tone="idle" testId="radio-assumed">
            <strong>Assumed, because it could not be read</strong>
            <ul className={styles.bullets}>
              {assumed.map((name) => (
                <li key={name}>{name}</li>
              ))}
            </ul>
          </Notice>
        )}
      </Block>

      <Block title="What changes in the configuration">
        {radio.changes.length > 0 ? (
          <>
            <dl className={styles.changes} data-testid="radio-changes">
              {radio.changes.map((change) => (
                <div key={change.property} className={styles.property}>
                  <dt>{change.property}</dt>
                  <dd>
                    <span className={styles.was}>{airText(change.from) || 'not set'}</span>
                    <ArrowRight size={12} role="img" aria-label="becomes" />
                    <span>{airText(change.to) || 'not set'}</span>
                  </dd>
                </div>
              ))}
            </dl>
            <p className={styles.text}>
              Nothing else on {device} changes{peer.read ? `, and nothing at all on ${peer.name}: it is only read` : ''}.
            </p>
          </>
        ) : (
          <p className={styles.text}>Nothing in the configuration of the radio changes.</p>
        )}
      </Block>

      {figures.length > 0 && (
        <Block title="The figures behind it">
          <FiguresView rows={figures} agrees={engine?.agrees} />
        </Block>
      )}

      <Block title="Risk">
        <div className={card.riskRow}>
          <StatusPill tone={riskTone(plan.risk.level)}>{RISK_LABEL[plan.risk.level]}</StatusPill>
        </div>
        <ul className={card.reasons}>
          {plan.risk.reasons.map((reason) => (
            <li key={reason}>{reason}</li>
          ))}
        </ul>
      </Block>

      {plan.protected_hits.length > 0 && (
        <Block title={`Found in this plan — ${device} must be named to approve it`}>
          <ul className={card.hits}>
            {plan.protected_hits.map((hit, index) => (
              <li key={`${hit.kind}-${index}`} className={card.hit} data-testid="protected-hit">
                <span className={card.hitHead}>
                  <ShieldAlert size={14} aria-hidden />
                  <strong>{hitKindLabel(hit.kind)}</strong>
                  <span className={card.hitSubject}>{hit.subject}</span>
                </span>
                {hit.command !== '' && <code className={card.hitCommand}>{hit.command}</code>}
                <span className={card.hitWhy}>{hit.why}</span>
              </li>
            ))}
          </ul>
        </Block>
      )}

      {!result && change.state !== 'applying' && (
        <Block title="Armed reverts">
          <LedgerPanel read={ledger} facts={facts} change={change} />
        </Block>
      )}

      {result && result.transcript !== '' && <Transcript device={device} transcript={result.transcript} />}

      <dl className={cx(card.block, card.facts)}>
        <Fact label="Plan" mono testId="plan-hash">
          {plan.plan_hash.slice(0, 12)}
        </Fact>
        <Fact label="Planned at">
          {formatDateTime(plan.planned_at)}
          {lapse && `, counts for ${plural(lapse.hours, 'hour')}`}
        </Fact>
        <Fact label="Read from" mono>
          version {plan.base_version_id} · {plan.base_sha256.slice(0, 12)}
        </Fact>
        {result?.after_version_id != null && (
          <Fact label="Afterwards" mono>
            version {result.after_version_id}
          </Fact>
        )}
        <Fact label="Device type" mono>
          {plan.profile} · {plan.maturity}
        </Fact>
        <Fact label="Radio" mono>
          {[radio.interface, radio.role, radio.stack].filter((part) => part !== '').join(' · ')}
        </Fact>
        {engine && (
          <Fact label="Input of the figures" mono>
            {engine.input_hash.slice(0, 12)}
          </Fact>
        )}
        <Fact label="Device">
          <Link to={`/devices/${target.device_id}`}>Open {device}</Link>
        </Fact>
        {step !== 'guard_remove' && peer.deviceId !== undefined && (
          <Fact label="The other end">
            <Link to={`/devices/${peer.deviceId}`}>Open {peer.name}</Link>
          </Fact>
        )}
      </dl>
    </>
  );
}

function Fact({
  label,
  mono = false,
  testId,
  children,
}: {
  label: string;
  mono?: boolean;
  testId?: string;
  children: ReactNode;
}) {
  return (
    <div>
      <dt>{label}</dt>
      <dd className={cx(mono && card.mono)} data-testid={testId}>
        {children}
      </dd>
    </div>
  );
}

function KeyFigures({ facts }: { facts: RadioFacts }) {
  const figures = keyFigures(facts);
  if (figures.length === 0) return null;
  return (
    <dl className={styles.figures} data-testid="radio-figures">
      {figures.map((figure) => (
        <div key={figure.id} className={styles.figure} data-figure={figure.id}>
          <dt>{figure.label}</dt>
          <dd>
            <span className={styles.figureValue}>{inSeconds(figure.seconds)}</span>
            <span className={styles.figureNote}>{figure.note}</span>
          </dd>
        </div>
      ))}
    </dl>
  );
}

/** How it went, or how far it is. `children`: what is still armed, which is part of how a radio change ends. */
function Outcome({
  change,
  facts,
  result,
  realDevice,
  children,
}: {
  change: Change;
  facts: RadioFacts;
  result: TargetResult | undefined;
  realDevice: string;
  children: ReactNode;
}) {
  const { device } = facts;
  const running = change.state === 'applying';
  const none = noUndo(facts);
  const sent = result?.sent ?? [];
  return (
    <Block title={running ? 'How far it is' : 'How it went'}>
      <ApplyStepper
        result={result}
        rows={radioStepper(result, facts)}
        guard={facts.plan?.guard != null}
        label={`Pipeline on ${device}`}
      />
      {result?.error && (
        <p className={card.callout} data-tone="crit" data-testid="target-error">
          <TriangleAlert size={14} aria-hidden /> {result.error}
        </p>
      )}
      {result && result.verification.length > 0 && (
        <>
          <h5 className={card.subTitle}>Checks after the change</h5>
          <Checks checks={result.verification} label={`Checks on ${device}`} />
        </>
      )}
      {facts.step === 'drill' && change.state === 'applied' && (
        <>
          <h5 className={card.subTitle}>What the test found</h5>
          <DrillResult facts={facts} changeId={change.id} />
        </>
      )}
      {result?.survey && (
        <>
          <h5 className={card.subTitle}>What was heard</h5>
          <SurveyResult survey={result.survey} realDevice={realDevice} />
        </>
      )}
      {change.state === 'applied' && none && <p className={styles.text}>{none}</p>}
      {children}
      {result && (
        <>
          <h5 className={card.subTitle}>What was sent</h5>
          {sent.length > 0 ? (
            <CommandList
              commands={sent.map((line) => line.command)}
              sent={sent}
              label={`Lines sent to ${device}`}
            />
          ) : (
            <p className={styles.text}>
              {running || anythingSent(result) === false
                ? `Nothing ${running ? 'yet' : 'was sent'}.`
                : 'No line is on record, although a step that sends one was tried. The steps above say how far it came.'}
            </p>
          )}
        </>
      )}
    </Block>
  );
}

function Transcript({ device, transcript }: { device: string; transcript: string }) {
  const [shown, setShown] = useState(false);
  return (
    <Block title="Session transcript">
      {shown ? (
        <CodeBlock code={transcript} maxHeight={360} title={`${device}: what went over the wire (redacted)`} />
      ) : (
        <div className={styles.actions}>
          <Button size="sm" variant="secondary" onClick={() => setShown(true)}>
            Show the transcript
          </Button>
        </div>
      )}
    </Block>
  );
}
