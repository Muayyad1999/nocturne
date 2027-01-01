/**
 * One scan: what it set out to do, how far it got, and what answered.
 *
 * While it runs, finds appear as `discovery.found` streams them, the job's
 * progress comes from `jobs.changed`, and Stop cancels the job (what was
 * found is kept). Afterwards the header shows the counters the scan recorded
 * as it ran, labelled so; the table shows where each find stands *now*,
 * because the engine re-reads that against the inventory and the ignore list
 * on every read.
 *
 * Selecting finds offers the two acts that change anything — add (through
 * the preview) and ignore — and both act only on finds that are new, saying
 * which of the selection they leave out and why. *Add every new find* does the
 * same for all of them at once, the ones past the loaded page included.
 */

import { Ban, ChevronDown, ChevronRight, CirclePlus, CircleStop, Radar, SearchX, Waypoints } from 'lucide-react';
import { useMemo, useState, type ReactNode, type RefObject } from 'react';
import { useNavigate } from 'react-router';
import type { Found, Scan } from '@/api/types/discovery';
import { Button } from '@/design/Button';
import { Checkbox } from '@/design/Checkbox';
import { EmptyState } from '@/design/EmptyState';
import { ErrorState } from '@/design/ErrorState';
import { Icon } from '@/design/Icon';
import { ProgressBar } from '@/design/ProgressBar';
import { SearchInput } from '@/design/SearchInput';
import { Skeleton } from '@/design/Skeleton';
import { StatusPill } from '@/design/StatusPill';
import { TimeAgo } from '@/design/TimeAgo';
import { toast } from '@/design/Toast';
import { Toolbar, ToolbarSpacer } from '@/design/Toolbar';
import { formatCount, formatDuration, plural } from '@/lib/format';
import { formatTime } from '@/lib/time';
import { AddDialog, type AddWhat } from './AddDialog';
import { PAGE, useScanFinds, useScanJob, useStopScan } from './data';
import { FindDrawer } from './FindDrawer';
import { FindsTable } from './FindsTable';
import { IgnoreDialog } from './IgnoreDialog';
import {
  beyondReachLine,
  countersOf,
  coverageLine,
  kindLabel,
  MAX_PAGE,
  mergeFinds,
  nextLimit,
  noEchoLine,
  progressLine,
  progressOf,
  stateLabel,
  stateTone,
  unreadLine,
} from './live';
import { findKey, leftOut, selectionPlan, standing, tickedWith } from './reading';
import { Questions } from '@/pages/places/door/Questions';
import styles from './Discovery.module.css';

export interface ScanViewProps {
  scanId: string;
  searchRef: RefObject<HTMLInputElement | null>;
  onNewScan: () => void;
}

/** Why a scan's table is empty, in a sentence that does not claim more than the scan knows. */
function emptyFor(scan: Scan, filtered: boolean, onClear: () => void, onNewScan: () => void): ReactNode {
  if (filtered) {
    return (
      <EmptyState
        size="compact"
        icon={SearchX}
        title="No find matches"
        description="Nothing this scan found matches the search or the filter."
        action={
          <Button size="sm" onClick={onClear}>
            Clear the filters
          </Button>
        }
      />
    );
  }
  if (scan.state === 'running') {
    return (
      <EmptyState
        size="compact"
        icon={Radar}
        title="Nothing has answered yet"
        description="Finds appear here as they answer."
      />
    );
  }
  // One that ended early says so first: that no device was read, or none named
  // anybody, is then not what an empty list shows.
  if (scan.kind === 'crawl' && scan.state !== 'finished') {
    return (
      <EmptyState
        size="compact"
        icon={Waypoints}
        title={`${stateLabel(scan.state)} before it found anything`}
        description="That says nothing about what the devices know. How far it got is under “What it did”."
      />
    );
  }
  if (scan.kind === 'crawl') {
    return scan.devices_read === 0 ? (
      <EmptyState
        size="compact"
        icon={Waypoints}
        title="No device could be read"
        description="So nothing is known about who their neighbours are. The reasons are under “What it did”."
      />
    ) : (
      <EmptyState
        size="compact"
        icon={Waypoints}
        title="The devices read named nobody"
        description="No neighbour, ARP or route entry with an address came back. A device whose profile collects no neighbour table reports none; what each device returned is under “What it did”."
      />
    );
  }
  return (
    <EmptyState
      size="compact"
      icon={Radar}
      title={scan.state === 'finished' ? 'Nothing answered' : `${stateLabel(scan.state)} before anything answered`}
      description={`No address in ${scan.targets} answered what was sent. That is not proof nothing is there: a host may ignore every probe a sweep sends.`}
      action={
        <Button size="sm" onClick={onNewScan}>
          New scan
        </Button>
      }
    />
  );
}

export function ScanView({ scanId, searchRef, onNewScan }: ScanViewProps) {
  const [onlyNew, setOnlyNew] = useState(false);
  const [query, setQuery] = useState('');
  const [limit, setLimit] = useState(PAGE);
  // Both hold `findKey`s: one address can be two finds of a crawl.
  const [selected, setSelected] = useState<ReadonlySet<string>>(new Set());
  const [openKey, setOpenKey] = useState<string | null>(null);
  const [adding, setAdding] = useState<AddWhat | null>(null);
  const [ignoring, setIgnoring] = useState<string[] | null>(null);
  const [logOpen, setLogOpen] = useState(false);

  const navigate = useNavigate();
  const finds = useScanFinds(scanId, { onlyNew, query, limit });
  const scan = finds.read?.scan;
  const running = scan?.state === 'running';
  const job = useScanJob(scan?.job_id ?? '', running || logOpen);
  const stop = useStopScan();

  const rows = useMemo(
    () => mergeFinds(finds.read?.hosts ?? [], finds.streamed),
    [finds.read, finds.streamed],
  );
  const total = Math.max(finds.read?.total ?? 0, rows.length);
  const plan = selectionPlan(rows, selected);
  const chosen = plan.actionable.length + plan.managed + plan.lab + plan.ignored;
  const openFound: Found | null = openKey ? (rows.find((row) => findKey(row) === openKey) ?? null) : null;
  // Whether to offer "every new find". What it covers is the engine's to say,
  // in the preview: there may be more of them than the page that is loaded.
  const anyNew = rows.some((row) => standing(row) === 'new');

  if (finds.error) {
    if (finds.error.code === 'not_found') {
      return (
        <EmptyState
          icon={SearchX}
          title="This scan is no longer kept"
          description="It was deleted, or the engine let it go to keep only the newest scans."
          action={<Button onClick={() => void navigate('/discovery')}>Open the newest scan</Button>}
        />
      );
    }
    return <ErrorState title="This scan could not be read" error={finds.error} onRetry={finds.refetch} />;
  }

  if (!scan) {
    return (
      <div className={styles.view} aria-busy="true" aria-label="Reading the scan">
        <Skeleton width={320} />
        <Skeleton width={480} />
        <Skeleton shape="block" height={32} />
        <Skeleton shape="block" height={280} />
      </div>
    );
  }

  const counters = countersOf(scan);
  const progress = running ? progressOf(job.data) : null;
  const coverage = coverageLine(rows.length, total);
  const unread = running ? null : unreadLine(scan);
  const beyond = beyondReachLine(scan);
  const noEcho = noEchoLine(scan);
  const more = nextLimit(limit, total);
  const clearFilters = () => {
    setQuery('');
    setOnlyNew(false);
  };
  const stopScan = () => {
    if (!scan.job_id) return;
    stop.mutate({ id: scan.job_id });
  };

  return (
    <section className={styles.view} aria-labelledby="discovery-scan-title">
      <header className={styles.scanHeader}>
        <div className={styles.scanTitle}>
          <Icon icon={scan.kind === 'crawl' ? Waypoints : Radar} size={16} className={styles.kindIcon} />
          <h2 id="discovery-scan-title" className={styles.targets} title={scan.targets}>
            {scan.targets || '(nothing named)'}
          </h2>
          <StatusPill tone={stateTone(scan.state)}>{stateLabel(scan.state)}</StatusPill>
        </div>
        <p className={styles.sub}>
          {kindLabel(scan.kind)} · started <TimeAgo at={scan.started_at} />
          {scan.finished_at != null && (
            <>
              {' '}
              · ended {formatTime(scan.finished_at)}, after{' '}
              {formatDuration(Math.max(0, scan.finished_at - scan.started_at))}
            </>
          )}
          {scan.note && <span className={styles.note}> · {scan.note}</span>}
        </p>

        {counters && (
          <>
            <dl className={styles.counters} aria-label="What the scan recorded when it ended">
              {counters.map((counter) => (
                <div key={counter.label} className={styles.counter} title={counter.detail}>
                  <dt>{counter.label}</dt>
                  <dd>{counter.value}</dd>
                </div>
              ))}
            </dl>
            <p className={styles.quiet}>
              Counted when it ended. The table says where each find stands now.
            </p>
          </>
        )}

        {running && (
          <div className={styles.progress} role="status" aria-live="polite">
            <ProgressBar
              className={styles.progressBar}
              aria-label="Scan progress"
              value={progress && progress.total > 0 ? progress.done : undefined}
              max={progress && progress.total > 0 ? progress.total : undefined}
              valueText={progress ? progressLine(scan.kind, progress) : undefined}
            />
            <span className={styles.progressText}>
              {progress ? progressLine(scan.kind, progress) : 'Starting'}
              {' · '}
              {plural(rows.length, 'find')} so far
              {progress?.message && <span className={styles.quiet}> · {progress.message}</span>}
            </span>
            <Button size="sm" icon={CircleStop} loading={stop.isPending} disabled={!scan.job_id} onClick={stopScan}>
              Stop
            </Button>
          </div>
        )}
        {running && !finds.streaming && (
          <p className={styles.notice}>
            More hosts have answered than the engine streams one by one; the list is re-read as the
            scan goes instead.
          </p>
        )}
        {scan.state === 'failed' && (
          <p className={styles.failure} role="alert">
            It failed: {scan.error ?? 'the engine gave no reason'}. What answered before that is
            listed below.
          </p>
        )}
        {scan.state === 'cancelled' && (
          <p className={styles.notice}>
            {scan.kind === 'crawl'
              ? 'Stopped by request before every device and address it met was looked at. What it had found is kept.'
              : `Stopped by request after probing ${plural(scan.probed, 'address', 'addresses')} of ${formatCount(scan.planned)}. What answered until then is kept.`}
          </p>
        )}
        {noEcho && <p className={styles.caution}>{noEcho}</p>}
        {unread && <p className={styles.caution}>{unread}</p>}
        {beyond && <p className={styles.caution}>{beyond}</p>}
        {scan.allow_public && (
          <p className={styles.notice}>This scan covered public address space, as it was asked to.</p>
        )}

        <ScanLog
          open={logOpen}
          onToggle={() => setLogOpen((value) => !value)}
          job={job.data}
          missing={job.error?.code === 'not_found'}
          error={job.error && job.error.code !== 'not_found' ? job.error.message : null}
          pending={job.isPending && (running || logOpen)}
        />
      </header>

      <Toolbar>
        <SearchInput
          ref={searchRef}
          size="sm"
          className={styles.search}
          aria-label="Search the finds"
          placeholder="Address, name, vendor, banner…"
          value={query}
          onChange={(value) => {
            setQuery(value);
            setLimit(PAGE);
          }}
        />
        <Checkbox
          checked={onlyNew}
          onChange={(event) => {
            setOnlyNew(event.target.checked);
            setLimit(PAGE);
          }}
        >
          Only new
        </Checkbox>
        <ToolbarSpacer />
        <span className={styles.count}>{coverage ?? plural(rows.length, 'find')}</span>
        {anyNew && chosen === 0 && (
          <Button size="sm" icon={CirclePlus} onClick={() => setAdding('all')}>
            Add every new find…
          </Button>
        )}
      </Toolbar>

      {chosen > 0 ? (
        <div className={styles.bulk} role="region" aria-label="Actions for the selected finds">
          <span className={styles.bulkCount}>{formatCount(chosen)} selected</span>
          {leftOut(plan) && <span className={styles.quiet}>{leftOut(plan)}</span>}
          <Button
            size="sm"
            icon={CirclePlus}
            disabled={plan.actionable.length === 0}
            onClick={() => setAdding(plan.actionable)}
          >
            {plan.actionable.length === 0 ? 'Add…' : `Add ${formatCount(plan.actionable.length)}…`}
          </Button>
          <Button
            size="sm"
            icon={Ban}
            disabled={plan.actionable.length === 0}
            onClick={() => setIgnoring(plan.actionable)}
          >
            {plan.actionable.length === 0 ? 'Ignore…' : `Ignore ${formatCount(plan.actionable.length)}…`}
          </Button>
          <ToolbarSpacer />
          <Button size="sm" variant="ghost" onClick={() => setSelected(new Set())}>
            Clear selection
          </Button>
        </div>
      ) : (
        rows.length > 0 && (
          <p className={styles.hint}>
            {anyNew
              ? 'Tick the finds to add to the inventory or to ignore. Nothing joins the inventory until you add it.'
              : 'None of these can be added: each is in the inventory, on the ignore list, or only in a lab.'}
          </p>
        )
      )}

      <div className={styles.tableArea}>
        <FindsTable
          kind={scan.kind}
          rows={rows}
          loading={finds.isPending}
          selected={selected}
          onSelect={(ticked) => setSelected((before) => tickedWith(before, rows.map(findKey), ticked))}
          onOpen={(found) => setOpenKey(findKey(found))}
          onAdd={(addresses) => setAdding(addresses)}
          onIgnore={(addresses) => setIgnoring(addresses)}
          empty={emptyFor(scan, onlyNew || query.trim() !== '', clearFilters, onNewScan)}
        />
      </div>

      {(more !== null || (limit >= MAX_PAGE && total > limit)) && (
        <div className={styles.more}>
          {more !== null ? (
            <Button size="sm" onClick={() => setLimit(more)}>
              Load {formatCount(Math.min(PAGE, total - rows.length))} more
            </Button>
          ) : (
            <span className={styles.quiet}>
              The engine gives at most {formatCount(MAX_PAGE)} finds at a time: narrow the list with
              the search or Only new.
            </span>
          )}
        </div>
      )}

      <FindDrawer
        found={openFound}
        onClose={() => setOpenKey(null)}
        onAdd={(addresses) => {
          setOpenKey(null);
          setAdding(addresses);
        }}
        onIgnore={(addresses) => {
          setOpenKey(null);
          setIgnoring(addresses);
        }}
      />
      <AddDialog
        open={adding !== null}
        scanId={scan.id}
        what={adding ?? NONE}
        running={running}
        onClose={() => setAdding(null)}
        onAdded={() => setSelected(new Set())}
      />
      <Questions />
      <IgnoreDialog
        open={ignoring !== null}
        addresses={ignoring ?? NONE}
        onClose={() => setIgnoring(null)}
        onIgnored={(addresses) => {
          setIgnoring(null);
          setSelected(new Set());
          toast.success(`Ignored ${plural(addresses.length, 'address', 'addresses')}`, {
            description: 'No scan will offer them as new again. The Ignore list can take them back.',
          });
        }}
      />
    </section>
  );
}

const NONE: readonly string[] = [];

function ScanLog({
  open,
  onToggle,
  job,
  missing,
  error,
  pending,
}: {
  open: boolean;
  onToggle: () => void;
  job: { log: { ts: number; level: string; message: string }[]; log_dropped: number } | undefined;
  missing: boolean;
  error: string | null;
  pending: boolean;
}) {
  return (
    <div className={styles.log}>
      <Button
        size="sm"
        variant="ghost"
        icon={open ? ChevronDown : ChevronRight}
        aria-expanded={open}
        aria-controls="discovery-scan-log"
        onClick={onToggle}
      >
        What it did
      </Button>
      {open && (
        <div id="discovery-scan-log" className={styles.logBody}>
          {missing ? (
            <p className={styles.quiet}>The log of this scan is no longer kept: its job was cleared.</p>
          ) : error ? (
            <p className={styles.quiet}>The log could not be read: {error}</p>
          ) : pending || !job ? (
            <Skeleton width="60%" />
          ) : job.log.length === 0 ? (
            <p className={styles.quiet}>The job wrote nothing to its log.</p>
          ) : (
            <ol className={styles.logLines} aria-label="The scan's log">
              {job.log_dropped > 0 && (
                <li className={styles.quiet}>{plural(job.log_dropped, 'line')} dropped from the middle of a long log</li>
              )}
              {job.log.map((line, index) => (
                <li key={`${line.ts}-${index}`} className={styles.logLine} data-level={line.level}>
                  <span className={styles.logTime}>{formatTime(line.ts)}</span>
                  <span className={styles.logLevel}>{line.level}</span>
                  <span>{line.message}</span>
                </li>
              ))}
            </ol>
          )}
        </div>
      )}
    </div>
  );
}
