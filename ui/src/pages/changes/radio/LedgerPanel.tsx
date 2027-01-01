/**
 * The reverts still armed on a link's two radios, and the way to be rid of
 * one that was left behind.
 *
 * Removing one is a change like any other: the button plans it and opens its
 * page, and nothing is sent until a person has read and approved it there.
 * What it is, what it would put back and when it was due are the engine's own
 * record from the plan that armed it, not something read off the device.
 */

import { useQueryClient } from '@tanstack/react-query';
import { RefreshCw, Trash } from 'lucide-react';
import { useEffect, useState } from 'react';
import { Link, useNavigate } from 'react-router';
import type { RpcError } from '@/api/errors';
import { invalidateMethods, useRpc, useRpcMutation } from '@/api/hooks';
import type {
  Change,
  ChangeCreatedWithJob,
  ChangesCreateParams,
  ChangesGuardsCheckParams,
  ChangeView,
  JobStarted,
} from '@/api/types/changes';
import type { Job } from '@/api/types/core';
import { Button } from '@/design/Button';
import { confirm } from '@/design/Dialog';
import { ErrorState } from '@/design/ErrorState';
import { Skeleton } from '@/design/Skeleton';
import { StatusPill } from '@/design/StatusPill';
import { toast } from '@/design/Toast';
import type { StatusTone } from '@/design/tone';
import { plural } from '@/lib/format';
import { linkedFrom } from '../change';
import {
  ledgerTime,
  standingOf,
  wouldDo,
  type LedgerRow,
  type Standing,
} from './ledger';
import type { LedgerRead } from './useLedger';
import { asSentence, startPeer, type RadioFacts } from './words';
import styles from './radio.module.css';

const STANDING: Record<Standing, { tone: StatusTone; label: string }> = {
  'at work': { tone: 'info', label: 'At work' },
  'left behind': { tone: 'warn', label: 'Left behind' },
  'being removed': { tone: 'info', label: 'This change removes it' },
  loading: { tone: 'idle', label: 'Reading its change…' },
  'not known': { tone: 'idle', label: 'Its change could not be read' },
};

export interface LedgerPanelProps {
  read: LedgerRead;
  facts: RadioFacts;
  change: Pick<Change, 'id' | 'state'>;
}

export function LedgerPanel({ read, facts, change }: LedgerPanelProps) {
  const { device, peer } = facts;
  const ends = peer.deviceId !== undefined || peer.mac !== undefined ? `${device} or on ${peer.name}` : device;
  switch (read.status) {
    case 'absent':
      return (
        <p className={styles.text} data-testid="ledger">
          This engine keeps no list of the reverts it arms, so whether one was left on {ends} cannot be told here.
        </p>
      );
    case 'loading':
      return <Skeleton width="100%" height={48} shape="block" />;
    case 'unreadable':
      return (
        <div data-testid="ledger">
          <ErrorState
            size="compact"
            title="The list of armed reverts could not be read"
            error={read.error}
            onRetry={read.retry}
          />
          <p className={styles.text}>Whether a revert is armed on {ends} is not known until it is.</p>
        </div>
      );
    case 'read': {
      const { open, closed } = read.ledger;
      const old = read.failed && (
        <div data-testid="ledger-old">
          <ErrorState
            size="compact"
            title="The list of armed reverts could not be read again"
            error={read.failed.error}
            onRetry={read.failed.retry}
          />
          <p className={styles.text}>What follows is what it held before, and may be over by now.</p>
        </div>
      );
      const before = closed > 0 ? ` ${plural(closed, 'earlier one')} ${closed === 1 ? 'was' : 'were'} read as gone.` : '';
      if (open.length === 0) {
        return (
          <>
            {old}
            <p className={styles.text} data-testid="ledger">
              No revert of Nocturne’s is armed on {ends}, by its own record.{before}
            </p>
          </>
        );
      }
      return (
        <div className={styles.entries} data-testid="ledger">
          {old}
          <p className={styles.text}>
            A revert counts as armed until a read of its device shows it gone. Until then Nocturne refuses every radio
            change that involves that device, except its removal and, where the revert can do no harm, a move home.
            While its line is in the device’s configuration, every other change to that device is refused as well.
            {before}
          </p>
          {(['device', 'peer'] as const).map((end) => {
            const rows = open.filter((row) => row.end === end);
            return rows.length === 0 ? null : (
              <End
                key={end}
                rows={rows}
                name={end === 'device' ? device : peer.name}
                other={end === 'peer'}
                facts={facts}
                change={change}
                listFailed={read.failed !== undefined}
              />
            );
          })}
        </div>
      );
    }
  }
}

interface EndProps {
  rows: readonly LedgerRow[];
  name: string;
  /** The far end of the link, and not the device this change is written for. */
  other: boolean;
  facts: RadioFacts;
  change: Pick<Change, 'id' | 'state'>;
  /** What is shown is an old list: it could not be read again. */
  listFailed: boolean;
}

/** One device with what is armed on it. */
function End({ rows, name, other, facts, change, listFailed }: EndProps) {
  const ask = rows.find((row) => row.removeOn !== undefined)?.removeOn;
  return (
    <section className={styles.end} aria-label={`Reverts armed on ${name}`}>
      <div className={styles.endHead}>
        <strong>{name}</strong>
        {other && <span>the other end of this link</span>}
        <span className={styles.push} />
        {ask !== undefined && <ReadAgain deviceId={ask} name={name} listFailed={listFailed} />}
      </div>
      {ask === undefined && (
        <p className={styles.text}>
          {startPeer({ name, read: false })} is not in the inventory any more. Add it again to read it, or to remove
          what is armed on it.
        </p>
      )}
      {rows.map((row) => (
        <Entry key={`${row.entry.device_id}/${row.entry.name}`} row={row} name={name} facts={facts} change={change} />
      ))}
    </section>
  );
}

function Entry({
  row: { entry, removeOn },
  name,
  facts,
  change,
}: {
  row: LedgerRow;
  name: string;
  facts: RadioFacts;
  change: Pick<Change, 'id' | 'state'>;
}) {
  const navigate = useNavigate();
  const armedBy = useRpc<ChangeView>(
    'changes.get',
    { id: entry.change_id },
    { invalidateOn: ['changes.changed'] },
  );
  const linked = linkedFrom(armedBy.data, armedBy.error as RpcError | null);
  const removal =
    facts.intent?.type === 'radio_guard_remove' ? { name: facts.intent.name, state: change.state } : undefined;
  const standing = standingOf(entry, linked, removal);
  const create = useRpcMutation<Change | ChangeCreatedWithJob, ChangesCreateParams>('changes.create', {
    invalidates: ['changes.'],
    errorToast: 'The removal could not be planned',
  });

  const remove = async (deviceId: string) => {
    const ok = await confirm({
      title: `Plan the removal of this revert from ${name}?`,
      description: `It would ${wouldDo(entry)}. Removing it is one line, sent at once whatever its next run is, and cannot be undone. Nocturne reads ${name} and works out the plan as a new change, opened next: nothing is sent until it is approved and applied.`,
      confirmLabel: 'Plan the removal',
    });
    if (!ok) return;
    create.mutate(
      {
        title: `Remove the leftover revert on ${name}`,
        targets: [{ device_id: deviceId, intent: { type: 'radio_guard_remove', name: entry.name } }],
        plan: true,
      },
      {
        onSuccess: (created) => {
          toast.success('The removal is being planned', {
            description: 'Nothing has been sent. Read the plan, then approve it.',
          });
          void navigate(`/changes/${'change' in created ? created.change.id : created.id}`);
        },
      },
    );
  };

  return (
    <div className={styles.entry} data-testid="armed-revert" data-standing={standing}>
      <div className={styles.entryHead}>
        <StatusPill tone={STANDING[standing].tone}>{STANDING[standing].label}</StatusPill>
        <span className={styles.entryName}>{entry.name}</span>
      </div>
      <p className={styles.text}>It would {wouldDo(entry)}.</p>
      <p className={styles.text}>
        Armed at {ledgerTime(entry.armed_at, facts.lab)}
        {entry.change_id === change.id ? (
          ' by this change'
        ) : linked.status === 'found' ? (
          <>
            {' '}
            by <Link to={`/changes/${entry.change_id}`}>{linked.change.title}</Link>
          </>
        ) : linked.status === 'missing' ? (
          ' by a change that has since been deleted'
        ) : null}
        , due at {ledgerTime(entry.due_at, facts.lab)}. If the device has restarted since, it runs one interval after it
        started.
      </p>
      {linked.status === 'unreadable' && (
        <p className={styles.text}>The change that armed it could not be read: {asSentence(linked.message)}</p>
      )}
      {standing === 'left behind' && removeOn !== undefined && (
        <div className={styles.actions}>
          <Button size="sm" icon={Trash} loading={create.isPending} onClick={() => void remove(removeOn)}>
            Remove the leftover revert…
          </Button>
        </div>
      )}
    </div>
  );
}

/** Reads the device, which is what closes an entry whose revert has run. */
function ReadAgain({ deviceId, name, listFailed }: { deviceId: string; name: string; listFailed: boolean }) {
  const queryClient = useQueryClient();
  const [jobId, setJobId] = useState<string>();
  /** The job after which the list was asked for again: only then does an entry that is still here mean anything. */
  const [listed, setListed] = useState<string>();
  const check = useRpcMutation<JobStarted, ChangesGuardsCheckParams>('changes.guards.check', { errorToast: false });
  const job = useRpc<Job>('jobs.get', { id: jobId }, { enabled: jobId !== undefined, invalidateOn: ['jobs.changed'] });
  const state = job.data?.state;
  const ended = state !== undefined && state !== 'running';

  // The read may have closed the entry this is shown for, and no event says so.
  useEffect(() => {
    if (ended) void invalidateMethods(queryClient, ['changes.guards']).then(() => setListed(jobId));
  }, [ended, jobId, queryClient]);

  const reading = check.isPending || state === 'running' || (jobId !== undefined && !job.data && !job.error);
  const failure = check.error?.message ?? job.error?.message ?? (state === 'failed' ? job.data?.error : undefined);
  return (
    <>
      <span role="status">
        {reading
          ? `Reading ${name}…`
          : failure != null || state === 'failed'
            ? `${name} could not be read${failure ? `: ${asSentence(failure)}` : '.'} Whether the revert is still there is not known.`
            : state === 'cancelled'
              ? 'The read was cancelled.'
              : ended && listed === jobId
                ? listFailed
                  ? `${name} was read, but the list could not be: whether the revert is still there is not known.`
                  : `${name} was read: the revert is still there.`
                : ''}
      </span>
      <Button
        size="sm"
        variant="ghost"
        icon={RefreshCw}
        loading={reading}
        // A button does not wrap, and the device's name may be longer than the
        // card is wide. It stands on the device's own line; who hears only the
        // button gets the name from here.
        aria-label={`Read again: ${name}`}
        onClick={() => {
          setJobId(undefined);
          check.mutate({ device_id: deviceId }, { onSuccess: (started) => setJobId(started.job_id) });
        }}
      >
        Read again
      </Button>
    </>
  );
}
