/**
 * What is known of this link beside its present figures: the hours it was
 * read, and the surveys that say what is on the channels it is not on.
 */

import { useState } from 'react';
import { useHasMethod } from '@/api/hooks';
import type { LinkDetail, Survey } from '@/api/types/radio';
import { Badge } from '@/design/Badge';
import { ErrorState } from '@/design/ErrorState';
import { Panel } from '@/design/Panel';
import { Skeleton } from '@/design/Skeleton';
import { Table, type TableColumn } from '@/design/Table';
import { TimeAgo } from '@/design/TimeAgo';
import { formatDateTime } from '@/lib/time';
import shared from '../Monitoring.module.css';
import { whyNoSurvey, type Names, type Side } from './can';
import type { useSurveys } from './data';
import { NotRead } from './parts';
import styles from './Radio.module.css';
import { SurveyDrawer } from './SurveyDrawer';
import { WeekStrip } from './WeekStrip';
import { coverageText, ended, HOURS, MEASURES, outageText } from './words';

export function EvidencePanel({
  detail,
  names,
  surveys,
  lab,
}: {
  detail: LinkDetail;
  names: Names;
  surveys: ReturnType<typeof useSurveys>;
  lab: boolean;
}) {
  const [open, setOpen] = useState<Survey | null>(null);
  const taken = useHasMethod('radio.surveys');
  const recording = useHasMethod('monitor.radio') !== false;
  const rows = surveys.data?.rows ?? [];
  // Which hours a survey is of is worked out against the link's own traffic,
  // by the evaluation that used it.
  const hours = new Map(detail.evaluation?.ok ? detail.evaluation.basis.surveys.map((entry) => [entry.survey_id, entry.hours]) : []);

  const columns: TableColumn<Survey>[] = [
    {
      id: 'at',
      header: 'When',
      width: 150,
      sortValue: (row) => row.started_at,
      cell: (row) => (
        <button type="button" className={shared.linkButton} onClick={() => setOpen(row)}>
          {formatDateTime(row.started_at).slice(0, 16)}
        </button>
      ),
    },
    {
      id: 'end',
      header: 'End',
      width: 130,
      sortValue: (row) => row.end,
      cell: (row) => names[row.end === 'master' ? 0 : 1],
    },
    {
      id: 'hours',
      header: 'Hours',
      width: 120,
      sortValue: (row) => hours.get(row.id) ?? null,
      cell: (row) => {
        const when = hours.get(row.id);
        return when ? (
          capital(HOURS[when])
        ) : (
          <span className={styles.absent} title="The latest evaluation did not use this survey, so nobody has compared its hour with the link’s traffic.">
            Not worked out
          </span>
        );
      },
    },
    {
      id: 'kind',
      header: 'Measured',
      width: 110,
      sortValue: (row) => MEASURES[row.measures].label,
      cell: (row) => <span title={MEASURES[row.measures].detail}>{MEASURES[row.measures].label}</span>,
    },
    {
      id: 'coverage',
      header: 'Coverage',
      width: 164,
      cell: (row) => (
        <span title={row.covered.known ? row.covered.control_mhz.join(', ') : 'What it walked cannot be shown, so it rules no channel in.'}>
          {coverageText(row)}
        </span>
      ),
    },
    { id: 'outage', header: 'Outage', width: 176, sortValue: (row) => row.outage_s ?? null, cell: outageText },
    {
      id: 'result',
      header: 'Result',
      cell: (row) => {
        if (row.ok) return row.unverified ? <Badge variant="outline">unchecked read</Badge> : 'Stored';
        const reason = `Failed: ${row.error ? ended(row.error) : 'no reason was given.'}`;
        return <span title={reason}>{reason}</span>;
      },
    },
  ];

  return (
    <Panel title="Evidence">
      <div className={styles.stackWide}>
        <section className={styles.stack}>
          <h4 className={styles.heading}>Hours read in the last seven days</h4>
          {recording ? (
            <WeekStrip detail={detail} names={names} surveys={rows} />
          ) : (
            <p className={styles.text}>
              This copy of Nocturne keeps no record of the hours in which a radio was read, so the hours this link was on
              its channel cannot be told.
            </p>
          )}
          {recording && lab && (
            <p className={styles.quiet}>
              These are hours of this computer’s clock. A lab runs on its own time, and its evaluations count the lab’s
              hours.
            </p>
          )}
        </section>

        <section className={styles.stack}>
          <h4 className={styles.heading}>Surveys</h4>
          {taken === false ? (
            <p className={styles.text}>
              This copy of Nocturne takes no surveys. What is on the channels this link does not use is unknown, which is
              not the same as quiet.
            </p>
          ) : surveys.isError && !surveys.data ? (
            <ErrorState
              size="compact"
              title="The surveys could not be read"
              error={surveys.error}
              onRetry={() => void surveys.refetch()}
            />
          ) : surveys.isPending ? (
            <Skeleton shape="block" height={64} />
          ) : (
            <>
              <NotRead what="The surveys" query={surveys} />
              {rows.length > 0 && (
                <Table
                  aria-label="Surveys of this link"
                  columns={columns}
                  rows={rows}
                  rowKey={(row) => row.id}
                  defaultSort={{ columnId: 'at', direction: 'desc' }}
                  onRowActivate={setOpen}
                  maxHeight={280}
                  empty={null}
                />
              )}
              {surveys.data?.next_cursor && <p className={styles.quiet}>Only the latest {rows.length} are shown.</p>}
              {([0, 1] as const).map((side) => (
                <NeverSurveyed key={side} detail={detail} side={side} names={names} surveys={rows} more={Boolean(surveys.data?.next_cursor)} />
              ))}
            </>
          )}
        </section>
      </div>
      {open && <SurveyDrawer survey={open} names={names} onClose={() => setOpen(null)} />}
    </Panel>
  );
}

function capital(text: string): string {
  return text.charAt(0).toUpperCase() + text.slice(1);
}

/** An end with no survey, and whether it can have one: a blind end stays blind. */
function NeverSurveyed({
  detail,
  side,
  names,
  surveys,
  more,
}: {
  detail: LinkDetail;
  side: Side;
  names: Names;
  surveys: readonly Survey[];
  /** There are older ones, which were not asked for. */
  more: boolean;
}) {
  const mine = surveys.filter((survey) => survey.end === (side === 0 ? 'master' : 'slave'));
  const good = mine.find((survey) => survey.ok);
  if (good) return null;
  const blind = detail.reach[side].reach !== 'direct' || detail.ends[side].end.manageable !== 'yes';
  const failed = mine[0];
  return (
    <p className={styles.text}>
      <strong>
        {failed ? (
          <>
            {names[side]} has no survey that worked{more && ` among the latest ${surveys.length}`}; the last try was <TimeAgo at={failed.started_at} />.
          </>
        ) : (
          more ? `None of the latest ${surveys.length} surveys is of ${names[side]}.` : `${names[side]} was never surveyed.`
        )}
      </strong>{' '}
      What is on other channels there is unknown, which is not the same as quiet.
      {blind && ` ${whyNoSurvey(detail, side, names) ?? ''}`}
    </p>
  );
}
