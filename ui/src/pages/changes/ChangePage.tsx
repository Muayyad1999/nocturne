/**
 * One change, from the commands nobody has read yet to the record of what
 * happened on every device.
 *
 * The page's whole job is that nothing is applied that a person has not seen
 * in its final form. Three rules it keeps, in order of importance:
 *
 * 1. A protected resource is confirmed by typing the device's name. Never a
 *    tick box (see `ApproveBar`).
 * 2. An approval is bound to the plans it was given (`approval.binding`). If
 *    the plans stored now are not the ones that were signed, this page
 *    refuses to apply and says so — it does not quietly plan again.
 * 3. Nothing is applied from the browser. The page calls `changes.apply`;
 *    the engine decides. When the engine refuses, its own sentence is what
 *    is shown, because only the engine knows why.
 *
 * "Roll back…" sends nothing either: `changes.rollback` answers a new change
 * that takes the devices back, worked out from what they hold now, and the
 * page opens it — to be read, approved and applied like any other.
 *
 * A radio change goes through the same three rules with words, a card and a
 * statement of its own (`radio/`): the sentences written for configuration
 * lines are untrue of a link that goes down and has to come back.
 */

import {
  CircleX,
  GitPullRequestArrow,
  Play,
  RefreshCw,
  ShieldAlert,
  Trash,
  TriangleAlert,
  Undo2,
} from 'lucide-react';
import { useEffect, useMemo, useRef, useState } from 'react';
import { Link, useNavigate } from 'react-router';
import { useRpc, useRpcMutation } from '@/api/hooks';
import type { RpcError } from '@/api/errors';
import type {
  ChangeCancelled,
  ChangeCreatedWithJob,
  ChangeDeleted,
  ChangeIdParams,
  ChangeView,
  ChangesRollbackParams,
  ChangesSettings,
} from '@/api/types/changes';
import type { AuditList, DeviceRow, Job, JobCancelled } from '@/api/types/core';
import { registerCommand } from '@/app/CommandPalette/commands';
import { usePageHeader } from '@/app/Header';
import { Page } from '@/app/Page';
import { Badge } from '@/design/Badge';
import { Button } from '@/design/Button';
import { confirm } from '@/design/Dialog';
import { ErrorState } from '@/design/ErrorState';
import { Panel } from '@/design/Panel';
import { ProgressBar } from '@/design/ProgressBar';
import { Skeleton } from '@/design/Skeleton';
import { StatusPill } from '@/design/StatusPill';
import { TimeAgo } from '@/design/TimeAgo';
import { toast } from '@/design/Toast';
import { Toolbar, ToolbarSpacer } from '@/design/Toolbar';
import { Tooltip } from '@/design/Tooltip';
import { formatDateTime } from '@/lib/time';
import { ApproveBar } from './ApproveBar';
import {
  approvalRequest,
  binding,
  namedTargets,
  pruneReview,
  type ReviewState,
} from './approval';
import { plural } from '@/lib/format';
import { useNow } from '@/lib/useNow';
import {
  canApprove,
  canCancel,
  canPlan,
  isFinished,
  linkedFrom,
  openUndo,
  ORIGIN_LABEL,
  planRefusal,
  RISK_LABEL,
  riskTone,
  rollbackCandidates,
  STATE_LABEL,
  stateSentence,
  stateTone,
  undoNotices,
} from './change';
import { DeviceCard } from './DeviceCard';
import { underway, underwayOn, withSteps } from './live';
import { radioStepper, stoppedAt } from './radio/order';
import { RadioCard } from './radio/RadioCard';
import { applyLead, approveLead, statementOf, type ArmedThere } from './radio/statement';
import { lapseOf } from './radio/timing';
import { useLedger } from './radio/useLedger';
import {
  canUndo,
  hitsText,
  nowSentence,
  planningSentence,
  radioFacts,
  radioNotices,
  radioOutcome,
  radioStep,
  stateSentence as radioStateSentence,
  stopSentence,
  undoQuestion,
} from './radio/words';
import { describeOutcome, reportOutcome, useChangeJob, useReadAfter } from './useChangeJob';
import styles from './ChangePage.module.css';

const EMPTY_REVIEW: ReviewState = { seen: new Set<string>(), declared: false };

/** Worst-first ordering, to pick the risk the header shows. */
const RISK_ORDER = ['low', 'medium', 'high', 'critical'] as const;

export interface ChangePageProps {
  id: string;
}

export default function ChangePage({ id }: ChangePageProps) {
  const navigate = useNavigate();
  const [typed, setTyped] = useState<ReadonlyMap<string, string>>(new Map());
  const [review, setReview] = useState<ReviewState>(EMPTY_REVIEW);
  const [note, setNote] = useState('');
  /** A refusal this page made itself, not one the engine sent. */
  const [refusal, setRefusal] = useState<string | null>(null);

  const change = useRpc<ChangeView>(
    'changes.get',
    { id },
    { invalidateOn: ['changes.changed', 'changes.progress'] },
  );
  // The other end of an undo link: the change this one undoes, and this
  // one's latest undo. Read with the default view, like the change itself.
  const undoesId = change.data?.undoes;
  const undoneById = change.data?.undone_by;
  const undoes = useRpc<ChangeView>(
    'changes.get',
    { id: undoesId },
    { enabled: Boolean(undoesId), invalidateOn: ['changes.changed'] },
  );
  const undoneBy = useRpc<ChangeView>(
    'changes.get',
    { id: undoneById },
    { enabled: Boolean(undoneById), invalidateOn: ['changes.changed'] },
  );
  const devices = useRpc<DeviceRow[]>('devices.list', undefined, {
    invalidateOn: ['devices.changed'],
  });
  const audit = useRpc<AuditList>(
    'audit.list',
    { text: 'changes.', limit: 300 },
    { invalidateOn: ['audit.appended'] },
  );

  const jobId = change.data?.job_id;
  const applyJob = useRpc<Job>(
    'jobs.get',
    { id: jobId },
    { enabled: Boolean(jobId), invalidateOn: ['jobs.changed', 'changes.progress'] },
  );
  // Its job has ended and the change reads as if it were still at work. The two
  // are read one after the other, so the change is read once more before this
  // says that nobody drives it (`underway`).
  const endedJob =
    change.data?.state === 'applying' && applyJob.data?.id === jobId && applyJob.data?.state !== 'running'
      ? applyJob.data?.id
      : undefined;
  const readAfter = useReadAfter(endedJob, id);
  const names = useMemo(
    () => new Map((devices.data ?? []).map((device) => [device.id, device.name])),
    [devices.data],
  );
  // Everything below reads the change with the steps of a device that is
  // being worked on in it: the engine writes them there only afterwards.
  const data = useMemo(
    () => change.data && withSteps(change.data, applyJob.data, names),
    [change.data, applyJob.data, names],
  );
  const deviceById = useMemo(
    () => new Map((devices.data ?? []).map((device) => [device.id, device])),
    [devices.data],
  );
  const targets = useMemo(
    () => (data ? namedTargets(data, names) : []),
    [data, names],
  );

  // A radio change has exactly one device, and everything said about it comes
  // from these facts; every other change has none.
  const only = data?.targets.length === 1 ? data.targets[0] : undefined;
  const settings = useRpc<ChangesSettings>(
    'settings.get',
    { section: 'changes' },
    { enabled: only !== undefined && radioStep(only) !== undefined, invalidateOn: ['settings.changed'] },
  );
  const writesAllowed = settings.data?.allow_unverified_writes;
  const radio = useMemo(
    () =>
      data && only
        ? radioFacts(data, only, names, Boolean(deviceById.get(only.device_id)?.lab), writesAllowed)
        : undefined,
    [data, only, names, deviceById, writesAllowed],
  );
  const inventory = useMemo(
    () => (devices.data ? new Set(devices.data.map((device) => device.id)) : undefined),
    [devices.data],
  );
  const ledger = useLedger(radio, inventory);
  const now = useNow(60_000);

  // A plan that was replaced takes its review with it: nothing the person
  // read about the old plan says anything about the new one.
  useEffect(() => {
    setReview((was) => {
      const next = pruneReview(was, targets);
      return next.seen.size === was.seen.size && next.declared === was.declared ? was : next;
    });
  }, [targets]);

  // …and the page says so out loud, because a plan that changes while
  // somebody is reading it is the one thing this screen must never let past
  // quietly.
  const [replaced, setReplaced] = useState(false);
  const planned = targets.length > 0 && targets.every((entry) => entry.plan !== undefined);
  const hashes = targets.map((entry) => entry.plan?.plan_hash ?? '').join('|');
  const firstHashes = useRef<string | null>(null);
  useEffect(() => {
    if (!planned) return;
    if (firstHashes.current === null) {
      firstHashes.current = hashes;
      return;
    }
    if (firstHashes.current !== hashes) {
      firstHashes.current = hashes;
      setReplaced(true);
      // A name was typed for what the old plan found, not for what this one did.
      setTyped(new Map());
    }
  }, [hashes, planned]);

  const planning = useChangeJob('changes.plan', id, {
    onFinished: (finished, job) => {
      const failed = finished.targets.filter((target) => target.plan == null);
      if (failed.length > 0) {
        toast.warning(`${plural(failed.length, 'device')} could not be planned`);
      } else if (job.state !== 'succeeded') {
        // Stopped before it wrote anything down: the plans are the ones from before.
        toast.warning('Planning was stopped', { description: 'Nothing was worked out: what is shown is from before.' });
      } else {
        toast.success('Planned', {
          description: `Read the ${radio ? 'plan' : 'commands'} below before approving.`,
        });
      }
    },
  });
  const applying = useChangeJob('changes.apply', id, {
    onFinished: (finished) => reportOutcome(radio ? radioOutcome(finished, radio) : describeOutcome(finished)),
  });
  const undo = useRpcMutation<ChangeCreatedWithJob, ChangesRollbackParams>('changes.rollback', {
    invalidates: ['changes.'],
    errorToast: 'The undo could not be worked out',
  });

  const approve = useRpcMutation<ChangeView, Record<string, unknown>>('changes.approve', {
    invalidates: ['changes.'],
    errorToast: false,
  });
  const unapprove = useRpcMutation<ChangeView, ChangeIdParams>('changes.unapprove', {
    invalidates: ['changes.'],
  });
  const cancel = useRpcMutation<ChangeCancelled, ChangeIdParams>('changes.cancel', {
    invalidates: ['changes.'],
  });
  const remove = useRpcMutation<ChangeDeleted, ChangeIdParams>('changes.delete', {
    invalidates: ['changes.'],
  });

  const stopPlanning = useRpcMutation<JobCancelled, { id: string }>('jobs.cancel');

  usePageHeader({
    title: data?.title ?? 'Change',
    breadcrumbs: [{ label: 'Changes', to: '/changes' }],
  });

  useEffect(() => {
    if (!data || !canPlan(data.state)) return;
    return registerCommand({
      id: 'changes.plan-again',
      title: 'Plan this change again',
      group: 'Changes',
      icon: RefreshCw,
      run: () => planning.start(),
    });
  }, [data?.state]);

  if (change.error) {
    return (
      <Page>
        <ErrorState
          title="This change could not be read"
          error={change.error}
          onRetry={() => void change.refetch()}
          actions={<Button onClick={() => void navigate('/changes')}>Back to the list</Button>}
        />
      </Page>
    );
  }

  if (!data) {
    return (
      <Page>
        <div className={styles.loading} aria-label="Loading the change">
          <Skeleton width={320} height={24} />
          <Skeleton width="100%" height={72} shape="block" />
          <Skeleton width="100%" height={160} shape="block" />
        </div>
      </Page>
    );
  }

  const radioPlan = radio ? (only?.plan ?? undefined) : undefined;
  const lapse =
    radioPlan && (data.state === 'planned' || data.state === 'approved')
      ? lapseOf(radioPlan.planned_at, settings.data?.radio?.plan_valid_h, now)
      : undefined;
  // What a name is typed for is not taken from a list that may be over.
  const armed: ArmedThere =
    ledger.status === 'loading' || (ledger.status === 'read' && !ledger.failed) ? ledger : { status: 'not known' };
  // A change that was only just made is planned by a job this page did not
  // start: an undo, the removal of a revert, a move another screen proposed.
  // The change names that job, so the page follows it all the same.
  const theirs =
    applyJob.data?.kind === 'changes.plan' && applyJob.data.state === 'running' ? applyJob.data : undefined;
  const isPlanning = planning.running || planning.starting || theirs !== undefined;
  const planJob = planning.running ? planning.job : theirs;
  const refused = isPlanning ? undefined : planRefusal(data, applyJob.data);

  const bound = binding(data, names);
  const approvedButStale = data.state === 'approved' && !bound.bound;
  const undoneByLinked = linkedFrom(undoneBy.data, undoneBy.error as RpcError | null);
  const undoesLinked = linkedFrom(undoes.data, undoes.error as RpcError | null);
  const ownNotices = undoNotices(data, undoesLinked, undoneByLinked);
  const notices = radio
    ? radioNotices(ownNotices, radio, data.state, { undoes: undoesLinked, undoneBy: undoneByLinked })
    : ownNotices;
  // While an undo is waiting the engine refuses another, so it is not offered:
  // the notice above points at the one there is.
  const undoable =
    (data.undone_by && openUndo(undoneByLinked)) || (radio && !canUndo(radio, data))
      ? []
      : rollbackCandidates(data);
  const stopped = radio && data.state === 'failed' ? stoppedAt(only?.result ?? undefined) : undefined;
  const driftFailed =
    !radio &&
    data.targets.some((target) =>
      target.result?.steps.some((step) => step.name === 'drift check' && !step.ok),
    );
  const running = data.state === 'applying';
  const how = underway(data, applyJob, readAfter);
  // Nobody drives a radio change that Nocturne was closed in the middle of:
  // the engine finds it when it starts, and marks it by what it then reads.
  const interrupted = radio !== undefined && how.status === 'interrupted';
  const radioRows = radio && radioStepper(only?.result ?? undefined, radio, how.status === 'known');
  const stepsDone = radioRows?.filter((row) => row.at !== undefined).length;
  const applyError = (applying.error ?? null) as RpcError | null;
  const approveError = (approve.error ?? null) as RpcError | null;

  const history = (audit.data?.entries ?? []).filter(
    (entry) => (entry.body as { change_id?: string } | undefined)?.change_id === id,
  );

  const doApply = () => {
    // The screen's own guard in front of the engine's. An approval that no
    // longer covers the stored plans is never turned into an apply here.
    const check = binding(data, names);
    if (!check.bound) {
      setRefusal(check.reason ?? 'This approval does not cover the plans that are stored now.');
      return;
    }
    setRefusal(null);
    applying.start();
  };

  const doApprove = (thenApply: boolean) => {
    const request = approvalRequest(targets, typed);
    approve.mutate(
      { id, ...request, note: note.trim() || undefined },
      {
        onSuccess: (approved) => {
          toast.success(`Approved on ${plural(approved.targets.length, 'device')}`);
          if (thenApply) applying.start();
        },
      },
    );
  };

  const risk = targets
    .map((entry) => entry.plan?.risk.level)
    .reduce<(typeof RISK_ORDER)[number] | undefined>(
      (worst, level) =>
        level && (!worst || RISK_ORDER.indexOf(level) > RISK_ORDER.indexOf(worst)) ? level : worst,
      undefined,
    );
  const hits = targets.reduce((total, entry) => total + (entry.plan?.protected_hits.length ?? 0), 0);

  return (
    <Page>
      <Toolbar>
        <ToolbarSpacer />
        {canPlan(data.state) && (
          <Button
            icon={RefreshCw}
            loading={isPlanning}
            onClick={() => planning.start()}
          >
            {data.state === 'draft' ? 'Plan' : 'Plan again'}
          </Button>
        )}
        {undoable.length > 0 && !running && (
          <Button
            icon={Undo2}
            loading={undo.isPending}
            onClick={async () => {
              const where = undoable.map((deviceId) => names.get(deviceId) ?? deviceId);
              const ok = await confirm({
                title: `Plan the way back on ${plural(undoable.length, 'device')}?`,
                description: `Nocturne reads ${where.join(', ')} and works out the commands that take each of them back to the configuration it had before this change. They become a new change, opened next: nothing is sent until it is approved and applied, like any other change.`,
                ...(radio && undoQuestion(radio)),
                confirmLabel: 'Plan the undo',
              });
              if (!ok) return;
              undo.mutate(
                { id },
                {
                  onSuccess: (created) => {
                    toast.success('The undo is being planned', {
                      description: `Nothing has been sent. Read its ${radio ? 'plan' : 'commands'}, then approve it.`,
                    });
                    void navigate(`/changes/${created.change.id}`);
                  },
                },
              );
            }}
          >
            Roll back…
          </Button>
        )}
        {canCancel(data.state) && !interrupted && (
          <Button
            icon={CircleX}
            loading={cancel.isPending}
            onClick={async () => {
              const ok = await confirm({
                title: running ? 'Stop applying this change?' : 'Cancel this change?',
                description: running
                  ? radio
                    ? stopSentence(radio)
                    : 'The device being configured right now finishes or is rolled back; the ones after it are skipped. No device is left half-configured.'
                  : 'The change is kept as a record, but it will not be applied.',
                confirmLabel: running ? 'Stop' : 'Cancel the change',
                cancelLabel: 'Keep going',
                tone: 'danger',
              });
              if (ok) cancel.mutate({ id });
            }}
          >
            {running ? 'Stop' : 'Cancel'}
          </Button>
        )}
        {isFinished(data.state) && (
          <Button
            icon={Trash}
            variant="ghost"
            loading={remove.isPending}
            onClick={async () => {
              const ok = await confirm({
                title: `Delete “${data.title}”?`,
                description:
                  'The record of this change goes, including the commands that were sent. The audit trail keeps the fact that it existed.',
                confirmLabel: 'Delete',
                tone: 'danger',
                confirmText: data.title,
              });
              if (ok) remove.mutate({ id }, { onSuccess: () => void navigate('/changes') });
            }}
          >
            Delete
          </Button>
        )}
      </Toolbar>

      <div className={styles.page}>
        <header className={styles.intro}>
          <div className={styles.headline}>
            {interrupted ? (
              <StatusPill tone="warn">Interrupted</StatusPill>
            ) : (
              <StatusPill tone={stateTone(data.state)}>{STATE_LABEL[data.state]}</StatusPill>
            )}
            {risk && <Badge tone={riskTone(risk)}>{RISK_LABEL[risk]}</Badge>}
            {hits > 0 && (
              <Tooltip
                content={
                  radio
                    ? 'What this change can take down or could not check: the device has to be named to approve it.'
                    : 'Management or access resources: every one of these devices has to be named to approve the change.'
                }
              >
                <Badge tone={radio && data.approval ? 'neutral' : 'crit'}>
                  {radio ? hitsText(hits, data) : plural(hits, 'protected resource')}
                </Badge>
              </Tooltip>
            )}
            {data.origin === 'assistant' && (
              <Tooltip content="Drafted by the assistant. It is applied only once a person approves it here.">
                <Badge tone="ai">Assistant</Badge>
              </Tooltip>
            )}
            {data.ticket && <span className={styles.ticket}>{data.ticket}</span>}
          </div>
          <p className={styles.sentence} data-testid="state-sentence">
            {radio
              ? radioStateSentence(data.state, radio, only?.result ?? undefined, {
                  lapsed: lapse?.lapsed,
                  how: how.status,
                })
              : stateSentence(data)}
          </p>
          {data.description !== '' && <p className={styles.description}>{data.description}</p>}
          <p className={styles.meta}>
            {data.origin !== 'user' && <>{ORIGIN_LABEL[data.origin]} · </>}
            Created <TimeAgo at={data.created_at} /> by {data.created_by}
            {data.approval && (
              <>
                {' '}
                · approved by {data.approval.by} at {formatDateTime(data.approval.at)}
                {data.approval.confirmed_devices.length > 0 && (
                  <> · {data.approval.confirmed_devices.join(', ')} confirmed by name</>
                )}
              </>
            )}
          </p>
        </header>

        {notices.map((notice) => (
          <section
            key={notice.role}
            className={styles.banner}
            data-tone={notice.tone}
            aria-label={notice.role === 'undo' ? 'What this change undoes' : 'The undo of this change'}
            data-testid={notice.role === 'undo' ? 'undoes' : 'undone-by'}
          >
            <div className={styles.bannerText}>
              <strong>
                {notice.headline}
                {notice.linkText !== undefined && (
                  <>
                    {' '}
                    <Link to={`/changes/${notice.id}`}>{notice.linkText}</Link>
                  </>
                )}
              </strong>
              <span>{notice.sentence}</span>
            </div>
          </section>
        ))}

        {isPlanning && (
          <section className={styles.banner} data-tone="info" aria-label="Planning">
            <div className={styles.bannerText}>
              <strong>Working out the {radio ? 'plan' : 'commands'}</strong>
              <span>
                {radio
                  ? planningSentence(radio)
                  : `Reading the running configuration of ${plural(data.targets.length, 'device')}. Nothing is changed.`}
              </span>
            </div>
            <ProgressBar
              className={styles.bannerBar}
              value={planJob?.done}
              max={planJob?.total || data.targets.length}
            />
            <Button
              size="sm"
              onClick={() => (theirs ? stopPlanning.mutate({ id: theirs.id }) : planning.cancel())}
            >
              Cancel
            </Button>
          </section>
        )}

        {(planning.error || refused !== undefined) && (
          <section className={styles.banner} data-tone="crit" aria-label="Planning failed">
            <div className={styles.bannerText}>
              <strong>The change could not be planned</strong>
              <span data-testid="plan-error">{planning.error?.message ?? refused}</span>
            </div>
          </section>
        )}

        {interrupted && radio && radioRows && (
          <section className={styles.banner} data-tone="warn" aria-label="Interrupted">
            <div className={styles.bannerText}>
              <strong>Interrupted</strong>
              <span>{nowSentence(radioRows, radio, how)}</span>
            </div>
          </section>
        )}

        {running && !interrupted && (
          <section className={styles.banner} data-tone="info" aria-label="Applying">
            <div className={styles.bannerText}>
              <strong>Applying</strong>
              <span>
                {radio && radioRows
                  ? nowSentence(radioRows, radio, how)
                  : applyJob.data?.message ||
                    `Backup, drift check, send, settle, verify — on ${plural(data.targets.length, 'device')}.`}
              </span>
            </div>
            {/* The job counts devices. A radio change has one, with minutes of
                waiting on it, so its bar counts the steps instead. */}
            <ProgressBar
              className={styles.bannerBar}
              value={radioRows ? (how.status === 'known' ? stepsDone : undefined) : applyJob.data?.done}
              max={radioRows ? radioRows.length : applyJob.data?.total || data.targets.length}
              valueText={
                radioRows && how.status === 'known' ? `${stepsDone} of ${plural(radioRows.length, 'step')}` : undefined
              }
            />
            <Button
              size="sm"
              onClick={async () => {
                const ok = await confirm({
                  title: 'Stop applying this change?',
                  description: radio
                    ? stopSentence(radio)
                    : 'The device being configured right now finishes or is rolled back; the ones after it are skipped.',
                  confirmLabel: 'Stop',
                  cancelLabel: 'Keep going',
                  tone: 'danger',
                });
                if (ok) cancel.mutate({ id });
              }}
            >
              Stop
            </Button>
          </section>
        )}

        {driftFailed && (
          <section className={styles.banner} data-tone="warn" aria-label="Stale plan">
            <div className={styles.bannerText}>
              <strong>The plan was out of date</strong>
              <span>
                The configuration of a device changed after this was planned, so nothing was sent to
                it. Plan it again, read what is different, and approve the new plan.
              </span>
            </div>
            <Button size="sm" icon={RefreshCw} onClick={() => planning.start()}>
              Plan again
            </Button>
          </section>
        )}

        {stopped && (
          <section
            className={styles.banner}
            data-tone="warn"
            aria-label="Stopped before anything was sent"
            data-testid="stopped"
          >
            <div className={styles.bannerText}>
              <strong>It stopped at “{stopped.label}”, before anything was sent</strong>
              <span>{stopped.detail}</span>
            </div>
            <Button size="sm" icon={RefreshCw} onClick={() => planning.start()}>
              Plan again
            </Button>
          </section>
        )}

        {lapse?.lapsed && (
          <section
            className={styles.banner}
            data-tone="warn"
            aria-label="The plan has lapsed"
            data-testid="lapsed"
          >
            <div className={styles.bannerText}>
              <strong>This plan has lapsed</strong>
              <span>
                It was worked out at {formatDateTime(lapse.at - lapse.hours * 3_600_000)} and counts for{' '}
                {plural(lapse.hours, 'hour')}: a radio moves on, and what was read of it then may no longer hold.
                Plan it again, and read and approve the new plan.
              </span>
            </div>
            <Button size="sm" icon={RefreshCw} onClick={() => planning.start()}>
              Plan again
            </Button>
          </section>
        )}

        {replaced && canApprove(data.state) && (
          <section
            className={styles.banner}
            data-tone="warn"
            aria-label="The plans were replaced"
            data-testid="plans-replaced"
          >
            <div className={styles.bannerText}>
              <strong>
                {radio ? 'This plan was' : 'These plans were'} worked out again while this page was open
              </strong>
              <span>
                {radio
                  ? 'The plan below is not the one that was here a moment ago, so whatever was read or approved before no longer counts. Read it again.'
                  : 'The commands below are not the ones that were here a moment ago, so whatever was read or approved before no longer counts. Read them again.'}
              </span>
            </div>
            <Button size="sm" onClick={() => setReplaced(false)}>
              Understood
            </Button>
          </section>
        )}

        {approvedButStale && (
          <section
            className={styles.banner}
            data-tone="crit"
            aria-label="The approval no longer matches"
            data-testid="stale-approval"
          >
            <div className={styles.bannerText}>
              <strong>This approval is not for the plans stored now</strong>
              <span>{bound.reason}</span>
            </div>
            <Button size="sm" icon={RefreshCw} onClick={() => planning.start()}>
              Plan again
            </Button>
          </section>
        )}

        {refusal && (
          <p className={styles.refusal} role="alert" data-testid="apply-refused">
            <ShieldAlert size={14} aria-hidden /> {refusal}
          </p>
        )}

        <div className={styles.cards}>
          {data.targets.map((target) => {
            const device = deviceById.get(target.device_id);
            const seen = (hash: string) =>
              setReview((was) =>
                was.seen.has(hash) ? was : { ...was, seen: new Set([...was.seen, hash]) },
              );
            if (radio && radioRows) {
              return (
                <RadioCard
                  key={target.device_id}
                  change={data}
                  target={target}
                  facts={radio}
                  protectedDevice={Boolean(device?.protected)}
                  rows={radioRows}
                  how={how}
                  ledger={ledger}
                  lapse={lapse}
                  onSeen={seen}
                />
              );
            }
            return (
              <DeviceCard
                key={target.device_id}
                change={data}
                target={target}
                name={names.get(target.device_id) ?? target.device_id}
                lab={Boolean(device?.lab)}
                protectedDevice={Boolean(device?.protected)}
                defaultOpen={data.targets.length === 1 && data.state !== 'draft'}
                onSeen={seen}
                how={underwayOn(how, applyJob.data, target)}
              />
            );
          })}
        </div>

        {canApprove(data.state) && (
          <ApproveBar
            targets={targets}
            risk={risk}
            typed={typed}
            onTyped={(deviceId, value) =>
              setTyped((was) => new Map(was).set(deviceId, value))
            }
            review={review}
            onDeclare={(declared) => setReview((was) => ({ ...was, declared }))}
            note={note}
            onNote={setNote}
            onApprove={doApprove}
            pending={approve.isPending || applying.starting}
            error={approveError}
            lead={radio && approveLead(radio, risk, lapse)}
            statement={radio && radioPlan && statementOf(radio, radioPlan, armed)}
            unread={radio && 'Read the plan above again, then tick “I have reviewed the plans”.'}
          />
        )}

        {data.state === 'approved' && (
          <section className={styles.applyBar} aria-label="Apply">
            <div className={styles.applyText}>
              <strong>Approved by {data.approval?.by ?? 'somebody'}</strong>
              <span>
                {!bound.bound
                  ? bound.reason
                  : radio
                    ? applyLead(radio, lapse)
                    : `Bound to ${plural(data.approval?.plan_hashes.length ?? 0, 'plan')}. Applying connects to each device, backs it up, checks it has not drifted, sends the commands and verifies — and rolls back if it does not verify.`}
              </span>
            </div>
            <ToolbarSpacer />
            <Button onClick={() => unapprove.mutate({ id })} loading={unapprove.isPending}>
              Withdraw the approval
            </Button>
            <Button
              variant="primary"
              icon={Play}
              disabled={!bound.bound}
              loading={applying.starting || applying.running}
              onClick={doApply}
            >
              Apply to {plural(data.targets.length, 'device')}
            </Button>
          </section>
        )}

        {applyError && (
          <p className={styles.refusal} role="alert" data-testid="apply-error">
            <TriangleAlert size={14} aria-hidden /> {applyError.message}
          </p>
        )}

        {history.length > 0 && (
          <Panel title="History" collapsible defaultCollapsed storageId="changes.history">
            <ol className={styles.history} aria-label="What happened to this change">
              {history.map((entry) => (
                <li key={entry.id} className={styles.historyItem}>
                  <span className={styles.historyAt}>{formatDateTime(entry.ts)}</span>
                  <span className={styles.historySource}>{entry.source}</span>
                  <span className={styles.historyMessage}>{entry.message}</span>
                </li>
              ))}
            </ol>
          </Panel>
        )}

        {data.targets.length === 0 && (
          <p className={styles.sentence}>
            <GitPullRequestArrow size={14} aria-hidden /> This change has no devices.
          </p>
        )}
      </div>
    </Page>
  );
}
