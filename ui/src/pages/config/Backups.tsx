/**
 * Who is backed up, who is not, and what the last backup did.
 *
 * The table is the coverage report (`config.devices`): one row per device,
 * with five states that are never blurred into one another — captured, never
 * captured, captured and deleted since, could not be read, and deliberately
 * not backed up. A device with no stored configuration says so in words; it
 * does not show a zero.
 */

import { AlertTriangle, Camera, FileClock, GitCompare, HardDriveDownload, SaveOff, X } from 'lucide-react';
import type { ConfigKind, Coverage, UnsavedReport } from '@/api/types/config';
import type { Job } from '@/api/types/core';
import { Badge } from '@/design/Badge';
import { Button } from '@/design/Button';
import { EmptyState } from '@/design/EmptyState';
import { ErrorState } from '@/design/ErrorState';
import { Icon } from '@/design/Icon';
import { Panel } from '@/design/Panel';
import { ProgressBar } from '@/design/ProgressBar';
import { LabPill, StatusPill } from '@/design/StatusPill';
import { Table, type TableColumn } from '@/design/Table';
import { TimeAgo } from '@/design/TimeAgo';
import { Tooltip } from '@/design/Tooltip';
import { formatCount, plural } from '@/lib/format';
import styles from './Backups.module.css';
import {
  BACKUP_STATE_TONE,
  BACKUP_STATE_WORD,
  backupRows,
  CAPTURE_TONE,
  CAPTURE_WORD,
  captureSentence,
  captureState,
  whyNothing,
} from './vocab';

export interface BackupsTabProps {
  coverage: Coverage[] | undefined;
  loading: boolean;
  error: unknown;
  onRetry: () => void;
  unsaved: UnsavedReport | undefined;
  selected: ReadonlySet<string>;
  onSelected: (ids: Set<string>) => void;
  /** Opens a device's history. */
  onOpen: (deviceId: string) => void;
  /** Opens what a device runs and has not saved. */
  onUnsaved: (deviceId: string) => void;
  /** Opens a comparison with another device, still to be chosen when left out. */
  onCompare: (deviceId: string, other?: string) => void;
  onBackUp: (deviceIds: readonly string[], kinds?: readonly ConfigKind[]) => void;
  job: Job | undefined;
  running: boolean;
  onCancel: () => void;
  onDismiss: () => void;
}

export function BackupsTab({
  coverage,
  loading,
  error,
  onRetry,
  unsaved,
  selected,
  onSelected,
  onOpen,
  onUnsaved,
  onCompare,
  onBackUp,
  job,
  running,
  onCancel,
  onDismiss,
}: BackupsTabProps) {
  if (error) {
    return <ErrorState title="The backup coverage could not be read" error={error} onRetry={onRetry} />;
  }

  const rows = coverage ?? [];
  const chosen = rows.filter((row) => selected.has(row.device_id));
  const waiting = new Set(unsaved?.devices.map((device) => device.device_id));

  // As wide as the longest name needs: cut short, "Campus/access-sw-1" and "-sw-2" read the
  // same. At most what a window of 1280 has to spare without a column scrolling out of it.
  const needed = rows.reduce((most, row) => Math.max(most, 24 + 9 * row.name.length + (row.lab ? 60 : 0)), 170);
  const nameWidth = Math.min(245, needed);

  const columns: readonly TableColumn<Coverage>[] = [
    {
      id: 'name',
      header: 'Device',
      width: nameWidth,
      required: true,
      cell: (row) => (
        <span className={styles.name}>
          <span className={styles.nameText} title={row.name}>
            {row.name}
          </span>
          {row.lab && <LabPill />}
        </span>
      ),
      sortValue: (row) => row.name.toLowerCase(),
    },
    {
      id: 'state',
      header: 'Backup',
      width: 160,
      cell: (row) => {
        const state = captureState(row);
        return (
          <Tooltip content={captureSentence(row)}>
            <StatusPill tone={CAPTURE_TONE[state]}>{CAPTURE_WORD[state]}</StatusPill>
          </Tooltip>
        );
      },
      sortValue: (row) => captureState(row),
    },
    {
      id: 'last',
      header: 'Last capture',
      width: 124,
      cell: (row) =>
        row.running ? (
          <TimeAgo at={row.running.fetched_at} />
        ) : (
          <span className={styles.never}>{row.absent?.running?.deleted ? 'deleted' : 'never'}</span>
        ),
      sortValue: (row) => row.running?.fetched_at ?? 0,
    },
    {
      id: 'lines',
      header: 'Lines',
      align: 'right',
      width: 84,
      mono: true,
      cell: (row) => (row.running ? formatCount(row.running.lines) : <span className={styles.never}>—</span>),
      sortValue: (row) => row.running?.lines ?? -1,
    },
    {
      id: 'versions',
      header: 'Versions',
      align: 'right',
      width: 102,
      mono: true,
      // Of the running configuration. The startup configuration is a history of
      // its own: counted together, one saved change looks like two.
      cell: (row) =>
        row.running ? formatCount(row.running.versions) : <span className={styles.never}>none</span>,
      sortValue: (row) => row.running?.versions ?? 0,
    },
    {
      id: 'changed',
      header: 'Changed',
      width: 104,
      cell: (row) =>
        row.last_change_at ? <TimeAgo at={row.last_change_at} /> : <span className={styles.never}>—</span>,
      sortValue: (row) => row.last_change_at ?? 0,
    },
    {
      id: 'startup',
      header: 'Startup',
      width: 130,
      defaultHidden: true,
      cell: (row) =>
        row.startup ? (
          <TimeAgo at={row.startup.fetched_at} />
        ) : row.saves_itself ? (
          <Tooltip content="This device keeps what is entered by itself: it has no startup configuration.">
            <span className={styles.never}>has none</span>
          </Tooltip>
        ) : (
          <Tooltip
            content={[
              'No startup configuration is stored, so unsaved changes cannot be told from here.',
              ...whyNothing(row, 'startup'),
            ].join(' ')}
          >
            <span className={styles.never}>{row.absent?.startup?.deleted ? 'deleted' : 'not read'}</span>
          </Tooltip>
        ),
      sortValue: (row) => row.startup?.fetched_at ?? 0,
    },
    {
      id: 'profile',
      header: 'Device type',
      width: 140,
      defaultHidden: true,
      cell: (row) => row.profile || <span className={styles.never}>unknown</span>,
      sortValue: (row) => row.profile,
    },
    {
      id: 'problem',
      header: 'Last problem',
      cell: (row) =>
        row.last_error ? (
          <span className={styles.problem} title={row.last_error}>
            <Icon icon={AlertTriangle} size={12} />
            {row.last_error}
          </span>
        ) : row.skipped ? (
          <span className={styles.skipped} title={row.skipped}>
            {row.skipped}
          </span>
        ) : (
          ''
        ),
      sortValue: (row) => row.last_error ?? row.skipped ?? '',
    },
  ];

  return (
    <div className={styles.backups}>
      {job && <JobReport job={job} running={running} onCancel={onCancel} onDismiss={onDismiss} coverage={rows} />}

      {unsaved && <Unsaved report={unsaved} onOpen={onUnsaved} />}

      {chosen.length === 2 && chosen[0] && chosen[1] && (
        <div className={styles.pair} data-testid="compare-pair">
          <Button
            size="sm"
            icon={GitCompare}
            onClick={() => onCompare(chosen[0]!.device_id, chosen[1]!.device_id)}
          >
            Compare {chosen[0].name} with {chosen[1].name}
          </Button>
        </div>
      )}

      <Table
        id="config.coverage"
        aria-label="Backup coverage"
        columns={columns}
        rows={rows}
        rowKey={(row) => row.device_id}
        loading={loading}
        density="compact"
        defaultSort={{ columnId: 'state', direction: 'asc' }}
        selection={{ selected, onChange: onSelected }}
        onRowActivate={(row) => onOpen(row.device_id)}
        rowActions={(row) => [
          { label: 'Open its history', icon: FileClock, onSelect: () => onOpen(row.device_id) },
          {
            label: 'Compare with another device…',
            icon: GitCompare,
            disabled: !row.running,
            onSelect: () => onCompare(row.device_id),
          },
          ...(waiting.has(row.device_id)
            ? [
                {
                  label: 'Show its unsaved lines',
                  icon: SaveOff,
                  onSelect: () => onUnsaved(row.device_id),
                },
              ]
            : []),
          { label: 'Back up now', icon: Camera, onSelect: () => onBackUp([row.device_id]) },
          {
            label: 'Back up the running configuration only',
            onSelect: () => onBackUp([row.device_id], ['running']),
          },
        ]}
        maxHeight="62vh"
        empty={
          <EmptyState
            icon={HardDriveDownload}
            title="No devices in the inventory"
            description="Add a device, or create a lab, and Nocturne can start keeping its configuration."
            size="compact"
          />
        }
      />
    </div>
  );
}

/** What differs between a device's running and startup configurations. */
function Unsaved({ report, onOpen }: { report: UnsavedReport; onOpen: (deviceId: string) => void }) {
  if (report.devices.length === 0 && report.not_comparable.length === 0) return null;

  return (
    <Panel
      title="Unsaved changes"
      storageId="config.unsaved"
      collapsible
      defaultCollapsed={report.devices.length === 0}
      actions={
        report.devices.length > 0 ? (
          <Badge tone="warn">{plural(report.devices.length, 'device')}</Badge>
        ) : (
          <Badge tone="ok">{plural(report.saved, 'device')} saved</Badge>
        )
      }
    >
      {report.devices.length > 0 ? (
        <ul className={styles.unsaved}>
          {report.devices.map((device) => (
            <li key={device.device_id}>
              <button
                type="button"
                className={styles.linkish}
                aria-label={`Show the unsaved lines of ${device.name}`}
                onClick={() => onOpen(device.device_id)}
              >
                {device.name}
              </button>
              {device.lab && <LabPill />}
              <span className={styles.unsavedDiff}>
                <span data-kind="add">+{device.added}</span>
                <span data-kind="remove">−{device.removed}</span>
              </span>
              <span className={styles.quiet}>
                running and startup last read <TimeAgo at={device.fetched_at} />
              </span>
            </li>
          ))}
        </ul>
      ) : (
        <p className={styles.quiet}>
          Every device whose two configurations could be read has them in step.
        </p>
      )}
      {report.not_comparable.length > 0 && (
        <p className={styles.quiet} data-testid="not-comparable">
          Not known for {plural(report.not_comparable.length, 'device')}: {report.not_comparable[0]?.name} —{' '}
          {report.not_comparable[0]?.reason}
          {report.not_comparable.length > 1 && ` (and ${report.not_comparable.length - 1} more)`}
        </p>
      )}
    </Panel>
  );
}

/** The job, device by device: what was stored, what was skipped, what failed. */
function JobReport({
  job,
  running,
  onCancel,
  onDismiss,
  coverage,
}: {
  job: Job;
  running: boolean;
  onCancel: () => void;
  onDismiss: () => void;
  coverage: readonly Coverage[];
}) {
  const nameOf = (deviceId: string) => coverage.find((row) => row.device_id === deviceId)?.name;
  const rows = backupRows(job, nameOf);
  const failed = rows.filter((row) => row.state === 'failed').length;

  return (
    <Panel
      title={job.title}
      actions={
        <div className={styles.jobActions}>
          {running ? (
            <>
              <span className={styles.quiet}>
                {job.message || `${formatCount(job.done)} of ${formatCount(job.total)}`}
              </span>
              <Button size="sm" variant="ghost" icon={X} onClick={onCancel}>
                Cancel
              </Button>
            </>
          ) : (
            <>
              <StatusPill tone={job.state !== 'succeeded' ? 'crit' : failed > 0 ? 'warn' : 'ok'}>
                {failed > 0 ? `${plural(failed, 'device')} failed` : job.state === 'succeeded' ? 'Done' : job.state}
              </StatusPill>
              <Button size="sm" variant="ghost" onClick={onDismiss}>
                Dismiss
              </Button>
            </>
          )}
        </div>
      }
    >
      {running && <ProgressBar
          value={job.done}
          max={Math.max(job.total, 1)}
          aria-label="Backup progress"
          valueText={`${job.done} of ${job.total} devices`}
        />}
      <ul className={styles.jobRows} data-testid="backup-outcomes">
        {rows.map((row) => (
          <li key={row.device_id} data-testid="backup-outcome">
            <StatusPill tone={BACKUP_STATE_TONE[row.state]}>{BACKUP_STATE_WORD[row.state]}</StatusPill>
            <span className={styles.jobDevice}>{row.name ?? row.device_id}</span>
            <span className={styles.jobDetail}>
              {row.detail}
              {row.notes.map((note) => (
                <span key={note} className={styles.jobNote}>
                  <Icon icon={AlertTriangle} size={11} />
                  {note}
                </span>
              ))}
            </span>
          </li>
        ))}
      </ul>
      {rows.length === 0 && (
        <p className={styles.quiet}>
          <Icon icon={job.state === 'running' ? Camera : FileClock} size={12} /> Nothing has been reported
          per device yet.
        </p>
      )}
    </Panel>
  );
}
