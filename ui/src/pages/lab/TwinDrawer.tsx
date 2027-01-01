/**
 * A twin: a lab built from the real network, so a change can be rehearsed on
 * a copy before it touches anything.
 *
 * One press does the whole of it: the job reads and backs up what nobody has
 * read or backed up yet, builds the lab, starts it, logs in to each copy and
 * holds it beside its device. This drawer shows those seven steps fill in,
 * and then the accounting rather than a tick: the lines each copy took are
 * never said without what it does not have, every line the simulated device
 * refused is listed, its VLANs, interfaces and routes stand beside the
 * device's, and a device that could not be copied says why in the backend's
 * own words. A twin whose fidelity is not stated is a twin nobody should
 * trust.
 */

import {
  Circle,
  CircleCheck,
  CircleDashed,
  CircleStop,
  Copy,
  Square,
  TriangleExclamationPoint,
} from 'lucide-react';
import { keepPreviousData, useQuery } from '@tanstack/react-query';
import { useEffect, useMemo, useState } from 'react';
import { useNavigate } from 'react-router';
import { rpc } from '@/api/client';
import type { RpcError } from '@/api/errors';
import { rpcQueryKey, useRpc, useRpcMutation } from '@/api/hooks';
import type { DeviceRow, Job, ProfileList } from '@/api/types/core';
import type { TwinCopy, TwinForecast, TwinNode, TwinResult } from '@/api/types/lab';
import { Badge } from '@/design/Badge';
import { Button } from '@/design/Button';
import { Checkbox } from '@/design/Checkbox';
import { Drawer } from '@/design/Drawer';
import { EmptyState } from '@/design/EmptyState';
import { ErrorState } from '@/design/ErrorState';
import { Field } from '@/design/Field';
import { Icon } from '@/design/Icon';
import { Input } from '@/design/Input';
import { SearchInput } from '@/design/SearchInput';
import { Skeleton } from '@/design/Skeleton';
import { Spinner } from '@/design/Spinner';
import { plural } from '@/lib/format';
import { Comparison } from './Comparison';
import styles from './TwinDrawer.module.css';
import {
  emptyAfter,
  emptyBefore,
  isTrueCopy,
  isWhole,
  linesWords,
  prospectWords,
  signInWords,
  stoppedWords,
  tableTone,
  tableWords,
  twinSteps,
  type StepState,
} from './twin';

export interface TwinDrawerProps {
  open: boolean;
  onClose: () => void;
}

export function TwinDrawer({ open, onClose }: TwinDrawerProps) {
  const navigate = useNavigate();
  const devices = useRpc<DeviceRow[]>('devices.list', undefined, {
    enabled: open,
    invalidateOn: ['devices.changed'],
  });
  const [query, setQuery] = useState('');
  const [chosen, setChosen] = useState<ReadonlySet<string>>(new Set());
  const [name, setName] = useState('');
  const [jobId, setJobId] = useState<string | null>(null);

  const twin = useRpcMutation<{ job_id: string }, { device_ids: string[]; name?: string }>(
    'labs.twin',
    { errorToast: 'The twin was not built' },
  );
  const cancel = useRpcMutation<unknown, { id: string }>('jobs.cancel', {
    invalidates: ['jobs.'],
    errorToast: 'The job was not stopped',
  });
  const job = useRpc<Job>(
    'jobs.get',
    { id: jobId },
    { enabled: jobId !== null, invalidateOn: ['jobs.changed', 'jobs.log'] },
  );
  // A twin under way belongs to the engine, not to this window: whoever opens
  // the drawer while one is being built sees that one. It is asked each time
  // the drawer opens and never taken from the cache, where a job that ended
  // long ago goes on running.
  useEffect(() => {
    if (!open) return;
    let here = true;
    rpc<Job[]>('jobs.list', { kind: 'labs.twin', state: 'running', limit: 1 }).then(
      (jobs) => {
        const found = jobs[0]?.id;
        if (here && found !== undefined) setJobId((current) => current ?? found);
      },
      // Then the devices are there to choose from, as without one under way.
      () => undefined,
    );
    return () => {
      here = false;
    };
  }, [open]);

  // `cisco_ios` is what a file is called; people call it Cisco IOS.
  const profiles = useRpc<ProfileList>('profiles.list', undefined, { enabled: open });
  const typeName = (id: string) =>
    id === '' ? 'type not set' : (profiles.data?.profiles.find((row) => row.id === id)?.name ?? id);

  // A lab device is already simulated; the backend refuses to twin one, so it
  // is not offered.
  const real = useMemo(
    () => (devices.data ?? []).filter((device) => device.lab == null),
    [devices.data],
  );
  const shown = useMemo(() => {
    const needle = query.trim().toLowerCase();
    if (needle === '') return real;
    return real.filter((device) =>
      [device.name, device.address, device.site, device.role, typeName(device.profile)].some((field) =>
        field?.toLowerCase().includes(needle),
      ),
    );
  }, [real, query]);

  // One that was deleted while this is open is not chosen any more.
  const ids = real.filter((device) => chosen.has(device.id)).map((device) => device.id);
  // What the press would do, before it is pressed: the last answer stays while
  // the next is on its way, or every tick would make the lines jump.
  const asked = { device_ids: ids };
  const preview = useQuery<TwinForecast[], RpcError>({
    queryKey: rpcQueryKey('labs.twin.preview', asked),
    queryFn: () => rpc<TwinForecast[]>('labs.twin.preview', asked),
    enabled: open && jobId === null && ids.length > 0,
    placeholderData: keepPreviousData,
    staleTime: 0,
  });
  const foretold = new Map(
    (preview.data ?? []).filter((of) => ids.includes(of.device_id)).map((of) => [of.device_id, of]),
  );
  const signIn = signInWords([...foretold.values()]);
  const hollow = emptyBefore([...foretold.values()]);

  const result = job.data?.state === 'succeeded' ? (job.data.result as TwinResult | null) : null;
  const running = job.data?.state === 'running';

  const forget = () => {
    setJobId(null);
    setChosen(new Set());
    setQuery('');
    setName('');
  };
  const close = () => {
    // The job goes on without this drawer, and is found again by the next one.
    forget();
    onClose();
  };

  return (
    <Drawer
      open={open}
      onClose={close}
      size="lg"
      title="Build a lab from the real network"
      description="A copy of devices you manage, in the simulator: their interfaces, VLANs and configuration, and the cables between them."
      footer={
        result ? (
          <>
            <Button onClick={close}>Close</Button>
            <Button
              variant="primary"
              onClick={() => {
                close();
                void navigate(`/lab/${result.lab_id}`);
              }}
            >
              Open {result.name}
            </Button>
          </>
        ) : jobId !== null && job.data && !running ? (
          <>
            <Button onClick={close}>Close</Button>
            <Button variant="primary" onClick={forget}>
              Choose devices again
            </Button>
          </>
        ) : jobId !== null ? (
          <>
            <Button onClick={close} title="The lab goes on being built, and appears in the list">
              Close
            </Button>
            <Button
              icon={Square}
              loading={cancel.isPending}
              disabled={!running}
              onClick={() => cancel.mutate({ id: jobId })}
            >
              Stop
            </Button>
          </>
        ) : (
          <>
            <Button onClick={close}>Cancel</Button>
            <Button
              variant="primary"
              icon={Copy}
              loading={twin.isPending}
              disabled={ids.length === 0}
              onClick={() =>
                twin.mutate(
                  {
                    device_ids: ids,
                    ...(name.trim() === '' ? {} : { name: name.trim() }),
                  },
                  { onSuccess: (started) => setJobId(started.job_id) },
                )
              }
            >
              Build the twin
            </Button>
          </>
        )
      }
    >
      {jobId === null ? (
        <>
          <p className={styles.caveat}>
            Nocturne reads and backs up what it does not know of these devices yet, then builds the
            lab, starts it and logs in to each copy with its device’s login. Nothing is changed on a
            real device. What a copy does not have of its device is listed when it is done.
          </p>

          <Field label="Name" hint="A unique name; “Twin” by default.">
            <Input value={name} placeholder="Twin" onChange={(event) => setName(event.target.value)} />
          </Field>

          <div className={styles.pickerHead}>
            <SearchInput value={query} onChange={setQuery} aria-label="Search devices" />
            <span className={styles.count}>
              {ids.length} of {real.length} selected
            </span>
          </div>

          {devices.isPending && <Skeleton height={200} shape="block" />}
          {devices.error && (
            <ErrorState
              title="The inventory could not be read"
              error={devices.error}
              onRetry={() => void devices.refetch()}
              size="compact"
            />
          )}
          {devices.data && real.length === 0 && (
            <EmptyState
              icon={Copy}
              size="compact"
              title="There is nothing to twin yet"
              description="Every device in this inventory is a simulated one. Add a real device, then a copy of it can be built here."
            />
          )}
          {real.length > 0 && shown.length === 0 && (
            <p className={styles.nothing}>No device matches “{query.trim()}”.</p>
          )}
          {shown.length > 0 && (
            <ul className={styles.devices}>
              {shown.map((device) => (
                <li key={device.id} className={styles.device}>
                  <Checkbox
                    checked={chosen.has(device.id)}
                    onChange={(event) => {
                      const next = new Set(chosen);
                      if (event.target.checked) next.add(device.id);
                      else next.delete(device.id);
                      setChosen(next);
                    }}
                  >
                    <span className={styles.deviceName}>{device.name}</span>
                    <span className={styles.deviceMeta}>
                      {device.address || 'no address'} · {typeName(device.profile)}
                      {device.site ? ` · ${device.site}` : ''}
                    </span>
                  </Checkbox>
                  {foretold.has(device.id) && (
                    <p className={styles.prospect} data-copy={foretold.get(device.id)?.copy}>
                      {prospectWords(foretold.get(device.id) as TwinForecast)}
                    </p>
                  )}
                </li>
              ))}
            </ul>
          )}
          <div role="status">
            {ids.length > 0 && preview.error ? (
              <p className={styles.before}>What the copies will be could not be asked: {preview.error.message}</p>
            ) : (
              <>
                {signIn !== '' && <p className={styles.before}>{signIn}</p>}
                {hollow !== '' && (
                  <p className={styles.before} data-warn>
                    {hollow}
                  </p>
                )}
              </>
            )}
          </div>
        </>
      ) : (
        <TwinProgress
          job={job.data}
          error={job.error}
          onRetry={() => void job.refetch()}
          result={result}
        />
      )}
    </Drawer>
  );
}

interface TwinProgressProps {
  job: Job | undefined;
  error: RpcError | null;
  onRetry: () => void;
  result: TwinResult | null;
}

function TwinProgress({ job, error, onRetry, result }: TwinProgressProps) {
  if (!job) {
    return error ? (
      <ErrorState title="The job could not be read" error={error} onRetry={onRetry} size="compact" />
    ) : (
      <Skeleton height={120} shape="block" />
    );
  }
  if (result) return <TwinReport result={result} />;

  return (
    <div className={styles.progress}>
      {job.state === 'failed' && (
        <ErrorState title="No twin was built" error={job.error ?? 'the job failed'} size="compact" />
      )}
      {job.state === 'cancelled' && (
        <p className={styles.caveat} role="status">
          Stopped. {stoppedWords(job)}
        </p>
      )}
      <Steps job={job} />
      {job.log.length > 0 && (
        <>
          <h3 className={styles.heading}>What was found</h3>
          <ul className={styles.log}>
            {job.log.map((line, index) => (
              <li key={index} data-level={line.level}>
                {line.message}
              </li>
            ))}
          </ul>
        </>
      )}
    </div>
  );
}

const STEP_ICON: Record<Exclude<StepState, 'now'>, typeof Circle> = {
  done: CircleCheck,
  waiting: CircleDashed,
  stopped: CircleStop,
};

const STEP_WORD: Record<StepState, string> = {
  done: 'done',
  now: 'under way',
  waiting: 'not begun',
  stopped: 'ended here',
};

function Steps({ job }: { job: Job }) {
  const steps = twinSteps(job);
  const now = steps.find((step) => step.state === 'now');
  return (
    <>
      <p className="visually-hidden" role="status">
        {now ? `${now.label} ${now.detail}` : ''}
      </p>
      <ol className={styles.steps} aria-label="Building the twin">
        {steps.map((step) => (
          <li key={step.label} data-state={step.state} aria-current={step.state === 'now' ? 'step' : undefined}>
            {step.state === 'now' ? <Spinner size={14} /> : <Icon icon={STEP_ICON[step.state]} size={14} />}
            <span>{step.label}</span>
            <span className="visually-hidden">{STEP_WORD[step.state]}</span>
            {step.detail && <span className={styles.count}>{step.detail}</span>}
          </li>
        ))}
      </ol>
    </>
  );
}

/** How true each copy is, and what nobody could copy. */
export function TwinReport({ result }: { result: TwinResult }) {
  const perfect = result.nodes.every(isTrueCopy) && result.refused.length === 0;
  const hollow = emptyAfter(result.nodes);

  return (
    <div className={styles.result}>
      <header className={styles.verdict} data-ok={perfect || undefined}>
        <Icon icon={perfect ? CircleCheck : TriangleExclamationPoint} size={16} />
        <strong>
          {result.name}: {plural(result.nodes.length, 'device')}, {plural(result.links.length, 'cable')}
        </strong>
      </header>

      {hollow !== '' && <p className={styles.caveat}>{hollow}</p>}

      {result.not_started && (
        <p className={styles.caveat}>
          The lab is built, and it does not run: {result.not_started}. Its copies are read and backed up
          when it is started.
        </p>
      )}

      {result.nodes.map((node) => (
        <Copied key={node.device_id} node={node} labId={result.lab_id} />
      ))}

      {result.refused.length > 0 && (
        <section className={styles.node}>
          <h3 className={styles.heading}>Not copied</h3>
          <ul className={styles.refused}>
            {result.refused.map((refusal) => (
              <li key={refusal.device_id}>
                <strong>{refusal.device}</strong>: {refusal.reason}
              </li>
            ))}
          </ul>
        </section>
      )}
    </div>
  );
}

function Copied({ node, labId }: { node: TwinNode; labId: string }) {
  const [beside, setBeside] = useState(false);

  return (
    <section className={styles.node} aria-label={node.device}>
      <header className={styles.nodeHead}>
        <span className={styles.nodeName}>
          {node.device} → {node.node}
        </span>
        <Badge>{node.model_label}</Badge>
      </header>

      <p className={styles.lines} data-ok={isWhole(node) || undefined}>
        It took {linesWords(node)} of the {node.config_source} configuration
        {node.missing.length === 0 ? '.' : ', and does not have:'}
      </p>
      {node.missing.length > 0 && (
        <ul className={styles.missing}>
          {node.missing.map((line) => (
            <li key={line}>{line}</li>
          ))}
        </ul>
      )}

      {node.rejected.length > 0 && (
        <details className={styles.rejected}>
          <summary>{plural(node.rejected.length, 'line')} the simulator would not take</summary>
          <ul>
            {node.rejected.map((line, index) => (
              <li key={index}>
                <code>{line.line}</code>
                <span>{line.error}</span>
              </li>
            ))}
          </ul>
        </details>
      )}

      {node.copy && (
        <>
          <CopyState copy={node.copy} empty={node.accepted === 0} />
          <ul className={styles.tables}>
            {node.copy.tables.map((table) => (
              <li key={table.kind}>
                <code>{table.command}</code>
                <Badge tone={tableTone(table)}>{tableWords(table)}</Badge>
              </li>
            ))}
          </ul>
          <Button size="sm" aria-expanded={beside} onClick={() => setBeside(!beside)}>
            {beside ? 'Hide the two sides' : 'Show both side by side'}
          </Button>
          {beside && (
            <div className={styles.beside}>
              <Comparison labId={labId} node={node.node} />
            </div>
          )}
        </>
      )}
    </section>
  );
}

/**
 * Whether the copy can be worked with, and if not, why. One that took no line
 * of its device's configuration is `empty`: it asks for no login and has
 * nothing to work with, however well it was read.
 */
function CopyState({ copy, empty }: { copy: TwinCopy; empty: boolean }) {
  const wrong: string[] = [];
  if (copy.opened) {
    wrong.push(
      `Its device’s login does not work on the copy, so its console was opened and asks for no login. What the copy said: ${copy.opened}`,
    );
  }
  if (copy.error) wrong.push(`Nothing could be read from the copy: ${copy.error}`);
  wrong.push(...copy.problems.map((problem) => `Could not be read from the copy: ${problem}`));
  if (copy.not_backed_up) wrong.push(`The copy has no backup yet: ${copy.not_backed_up}`);

  if (wrong.length === 0 && empty) {
    return <p className={styles.lines}>It was read and backed up as it is: an empty device of this name.</p>;
  }
  if (wrong.length === 0) {
    return (
      <p className={styles.ready}>
        <Icon icon={CircleCheck} size={13} /> Ready to work with: it takes its device’s login, and has been
        read and backed up.
      </p>
    );
  }
  return (
    <ul className={styles.missing}>
      {wrong.map((line) => (
        <li key={line}>{line}</li>
      ))}
    </ul>
  );
}
