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
 * A radio change has one device, so the card is open from the start. The first
 * plan it shows counts as read, as opening the ordinary card does; one that
 * replaces it under the reader's eyes does not until the card is opened again.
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
import { canApprove, hitKindLabel, RISK_LABEL, riskTone, type StepperRow } from '../change';
import card from '../DeviceCard.module.css';
import { missingSteps, type Underway } from '../live';
import { figureRows } from './figures';
import { FiguresView } from './FiguresView';
import { holdsOf } from './holds';
import { LedgerPanel } from './LedgerPanel';
import { Notice } from './Notice';
import { fallbackOf, orderOf } from './order';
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
  deviceState,
  hitsText,
  inSeconds,
  kindLabel,
  linkEffect,
  noUndo,
  operationWords,
  settingSentence,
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
  /** The steps that happened, and those still to come while it runs. */
  rows: readonly StepperRow[];
  /** Whether those are all there were. */
  how: Underway;
  /** When the plan stops counting. */
  lapse?: Lapse;
  /** Called once with the hash of each plan that counts as read. */
  onSeen?: (planHash: string) => void;
}

export function RadioCard({
  change,
  target,
  facts,
  protectedDevice,
  ledger,
  rows,
  how,
  lapse,
  onSeen,
}: RadioCardProps) {
  const [open, setOpen] = useState(true);
  const plan = target.plan ?? undefined;
  const result = target.result ?? undefined;
  const hits = plan?.protected_hits ?? [];
  const state = result && deviceState(result.state, change.state, how.status);
  const { device } = facts;

  const seen = useRef<string | null>(null);
  const markSeen = () => {
    if (!plan || seen.current === plan.plan_hash) return;
    seen.current = plan.plan_hash;
    onSeen?.(plan.plan_hash);
  };
  useEffect(() => {
    if (open && seen.current === null) markSeen();
  }, [plan?.plan_hash]);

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
          <span className={cx(card.name, styles.name)}>{device}</span>
          {facts.lab && <LabPill />}
          {protectedDevice && (
            <Tooltip content="A protected device: Nocturne never changes it unattended.">
              <Badge tone="crit">Protected device</Badge>
            </Tooltip>
          )}
          <span className={card.spacer} />
          <span className={card.count}>{plan ? kindLabel(facts) : `${kindLabel(facts)} · not planned yet`}</span>
          {plan && hits.length > 0 && (
            <Badge tone={change.approval ? 'neutral' : 'crit'} data-testid="hit-count">
              {hitsText(hits.length, change)}
            </Badge>
          )}
          {plan && <Badge tone={riskTone(plan.risk.level)}>{RISK_LABEL[plan.risk.level]}</Badge>}
          {state && <StatusPill tone={state.tone}>{state.label}</StatusPill>}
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
              rows={rows}
              how={how}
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

function Block({ title, children }: { title: ReactNode; children: ReactNode }) {
  return (
    <div className={card.block}>
      <h4 className={card.blockTitle}>{title}</h4>
      {children}
    </div>
  );
}

/** A device's name in a heading. Headings are set in capitals, and a name is what somebody chose, letter by letter. */
function Name({ children }: { children: string }) {
  return <span className={styles.asWritten}>{children}</span>;
}

// ------------------------------------------------------------- without a plan

/** What is known before there is a plan: what is asked for, the way to the device as last read, what is armed. */
function Unplanned({ change, facts, ledger }: { change: Change; facts: RadioFacts; ledger: LedgerRead }) {
  return (
    <>
      <Block title="What this will do">
        <p className={styles.lead}>{whatItDoes(facts)}</p>
      </Block>
      <StoredReach facts={facts} />
      <Block title="Armed reverts">
        <LedgerPanel read={ledger} facts={facts} change={change} />
      </Block>
    </>
  );
}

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
    <Block
      title={
        <>
          How <Name>{facts.device}</Name> is reached
        </>
      }
    >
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
  rows: readonly StepperRow[];
  how: Underway;
  ledger: LedgerRead;
  lapse?: Lapse;
}

function Planned({ change, target, facts, plan, radio, result, rows, how, ledger, lapse }: PlannedProps) {
  const { device, step } = facts;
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
  const setting = settingSentence(change.state, facts);
  const waiting = canApprove(change.state);
  const started = result !== undefined || change.state === 'applying';

  return (
    <>
      {/* Once it runs, what a person comes here for is how far it is or how it
          ended. The plan follows as the record of what was approved. */}
      {started && (
        <Outcome change={change} facts={facts} result={result} rows={rows} how={how} realDevice={realDevice}>
          <h5 className={card.subTitle}>Armed reverts</h5>
          <LedgerPanel read={ledger} facts={facts} change={change} />
        </Outcome>
      )}

      {(radio.unverified.length > 0 || setting) && (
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
          {setting && <span>{setting}</span>}
        </Notice>
      )}

      <Block title="What this does">
        <p className={styles.lead}>{whatItDoes(facts)}</p>
        {effect && <p className={styles.text}>{effect}</p>}
        {radio.coverage && (
          <p className={styles.text} data-testid="survey-coverage">
            {coverageText(radio.coverage, 'planned')}
          </p>
        )}
        <KeyFigures facts={facts} />
      </Block>

      {read.length > 0 && (
        <Block title={waiting ? 'Read before you approve' : 'What the plan warned of'}>
          <ul className={styles.bullets} data-testid="plan-warnings">
            {read.map((sentence, index) => (
              <li key={`${index}-${sentence}`}>{sentence}</li>
            ))}
          </ul>
        </Block>
      )}

      <div className={styles.columns} data-single={(steps.length === 0 && !fallback) || undefined}>
        {(steps.length > 0 || fallback) && (
          <div className={styles.column}>
            {steps.length > 0 && (
              <Block title="Step by step">
                <OrderView
                  steps={steps}
                  label={`Steps of this change on ${device}`}
                  proof={<ProofLine facts={facts} />}
                />
              </Block>
            )}
            {fallback && (
              <Block title={fallback.title}>
                <FallbackView fallback={fallback} device={device} />
              </Block>
            )}
          </div>
        )}

        <div className={styles.column}>
          <Block
            title={
              <>
                How <Name>{device}</Name> is reached
              </>
            }
          >
            <ReachView reach={radio.reach} device={device} />
          </Block>
          {timing && (
            <Block title="How long it may take">
              <TimesView timing={timing} label={`Deadlines of this change on ${device}`} />
            </Block>
          )}
          {holds.length > 0 && (
            <Block title="What has to hold">
              <ul className={styles.bullets} data-testid="radio-holds">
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
          )}
          <Block title="What changes in the configuration">
            <ConfigurationChanges radio={radio} facts={facts} />
          </Block>
        </div>
      </div>

      {figures.length > 0 && (
        <Block title="The figures behind it">
          <FiguresView rows={figures} agrees={engine?.agrees} />
        </Block>
      )}

      <Block title="Risk">
        <div className={card.riskRow}>
          <StatusPill tone={riskTone(plan.risk.level)}>{RISK_LABEL[plan.risk.level]}</StatusPill>
        </div>
        <ul className={styles.bullets}>
          {plan.risk.reasons.map((reason) => (
            <li key={reason}>{reason}</li>
          ))}
        </ul>
      </Block>

      {plan.protected_hits.length > 0 && (
        <Block
          title={
            change.approval || waiting ? (
              <>
                Found in this plan — <Name>{device}</Name> {change.approval ? 'was' : 'must be'} named to approve it
              </>
            ) : (
              'Found in this plan'
            )
          }
        >
          <ul className={card.hits}>
            {plan.protected_hits.map((hit, index) => (
              <li key={`${hit.kind}-${index}`} className={card.hit} data-testid="protected-hit">
                <span className={cx(card.hitHead, styles.hitHead)}>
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

      {!started && (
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
        {step !== 'guard_remove' && facts.peer.deviceId !== undefined && (
          <Fact label="The other end">
            <Link to={`/devices/${facts.peer.deviceId}`}>Open {facts.peer.name}</Link>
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

/** A property's value as the configuration has it. One the device leaves out has none. */
function propertyText(value: string | null | undefined): string {
  return airText(String(value ?? '')) || 'not set';
}

/** The prediction of a radio change: a list of properties, and nothing besides them. */
function ConfigurationChanges({ radio, facts: { device, peer } }: { radio: RadioPlan; facts: RadioFacts }) {
  if (radio.changes.length === 0) {
    return <p className={styles.text}>Nothing in the configuration of the radio changes.</p>;
  }
  return (
    <>
      <dl className={styles.changes} data-testid="radio-changes">
        {radio.changes.map((change) => (
          <div key={change.property} className={styles.property}>
            <dt>{change.property}</dt>
            <dd>
              <span className={styles.was}>{propertyText(change.from)}</span>
              <ArrowRight size={12} role="img" aria-label="becomes" />
              <span>{propertyText(change.to)}</span>
            </dd>
          </div>
        ))}
      </dl>
      <p className={styles.text}>
        Nothing else on {device} changes{peer.read ? `, and nothing at all on ${peer.name}: it is only read` : ''}.
      </p>
    </>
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
  rows,
  how,
  realDevice,
  children,
}: {
  change: Change;
  facts: RadioFacts;
  result: TargetResult | undefined;
  rows: readonly StepperRow[];
  how: Underway;
  realDevice: string;
  children: ReactNode;
}) {
  const { device } = facts;
  const running = change.state === 'applying';
  const none = noUndo(facts, change);
  const sent = result?.sent ?? [];
  // A plan without a line had none to send, whatever the record holds.
  const tried = facts.nothing ? false : anythingSent(result);
  const missing = running ? missingSteps(how, rows.length > 0) : undefined;
  return (
    <Block title={!running ? 'How it went' : how.status === 'interrupted' ? 'How far it came' : 'How far it is'}>
      <ApplyStepper
        result={result}
        rows={rows}
        guard={facts.plan?.guard != null}
        label={`Pipeline on ${device}`}
      />
      {missing && <p className={styles.text}>{missing}</p>}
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
              {running
                ? 'Each line, and what the device answered, is on record here once the change has ended.'
                : tried === undefined
                  ? 'No line is on record, and no step either: whether anything was sent is not known.'
                  : tried
                    ? 'No line is on record, although a step that sends one was tried. The steps above say how far it came.'
                    : 'Nothing was sent.'}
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
