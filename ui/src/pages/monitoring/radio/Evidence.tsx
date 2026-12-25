/**
 * What is known of this link beside its present figures: the hours it was
 * read, and the surveys that say what is on the channels it is not on.
 */

import { RadioTower } from 'lucide-react';
import { useState } from 'react';
import type { LinkDetail, Survey } from '@/api/types/radio';
import { Badge } from '@/design/Badge';
import { EmptyState } from '@/design/EmptyState';
import { ErrorState } from '@/design/ErrorState';
import { Panel } from '@/design/Panel';
import { Skeleton } from '@/design/Skeleton';
import { Table, type TableColumn } from '@/design/Table';
import { TimeAgo } from '@/design/TimeAgo';
import { formatDateTime } from '@/lib/time';
import shared from '../Monitoring.module.css';
import { whyNoSurvey, type Names, type Side } from './can';
import type { useSurveys } from './data';
import styles from './Radio.module.css';
import { SurveyDrawer } from './SurveyDrawer';
import { WeekStrip } from './WeekStrip';
import { airText, coverageText, HOURS, MEASURES, outageText, sentence } from './words';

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
      width: 150,
      sortValue: (row) => row.end,
      cell: (row) => names[row.end === 'master' ? 0 : 1],
    },
    {
      id: 'hours',
      header: 'Hours',
      width: 130,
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
      width: 130,
      sortValue: (row) => MEASURES[row.measures].label,
      cell: (row) => <span title={MEASURES[row.measures].detail}>{MEASURES[row.measures].label}</span>,
    },
    {
      id: 'coverage',
      header: 'Coverage',
      width: 140,
      cell: (row) => (
        <span title={row.covered.known ? row.covered.control_mhz.join(', ') : 'What it walked cannot be shown, so it rules no channel in.'}>
          {coverageText(row)}
        </span>
      ),
    },
    { id: 'outage', header: 'Outage', width: 150, sortValue: (row) => row.outage_s ?? null, cell: outageText },
    {
      id: 'result',
      header: 'Result',
      cell: (row) => {
        if (row.ok) return row.unverified ? <Badge variant="outline">unchecked read</Badge> : 'Stored';
        const reason = `Failed: ${row.error ? sentence(airText(row.error)) : 'no reason was given.'}`;
        return <span title={reason}>{reason}</span>;
      },
    },
  ];

  return (
    <Panel title="Evidence">
      <div className={styles.stackWide}>
        <section className={styles.stack}>
          <h4 className={styles.heading}>Hours read in the last seven days</h4>
          <WeekStrip detail={detail} names={names} surveys={rows} />
          {lab && (
            <p className={styles.quiet}>
              These are hours of this computer’s clock. A lab runs on its own time, and its evaluations count the lab’s
              hours.
            </p>
          )}
        </section>

        <section className={styles.stack}>
          <h4 className={styles.heading}>Surveys</h4>
          {surveys.isError && !surveys.data ? (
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
              {rows.length === 0 && (
                <EmptyState
                  size="compact"
                  icon={RadioTower}
                  title="Never surveyed"
                  description="What is on the channels this link is not on is unknown, which is not the same as quiet."
                />
              )}
              {([0, 1] as const).map((side) => (
                <NeverSurveyed key={side} detail={detail} side={side} names={names} surveys={rows} />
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
}: {
  detail: LinkDetail;
  side: Side;
  names: Names;
  surveys: readonly Survey[];
}) {
  const mine = surveys.filter((survey) => survey.end === (side === 0 ? 'master' : 'slave'));
  const good = mine.find((survey) => survey.ok);
  if (good) return null;
  const blind = detail.reach[side].reach !== 'direct' || detail.ends[side].end.manageable !== 'yes';
  // With no survey at either end the empty state has said it; only why it
  // stays that way is left to say.
  if (surveys.length === 0 && !blind) return null;
  const failed = mine[0];
  return (
    <p className={styles.quiet}>
      {names[side]}{' '}
      {failed ? (
        <>
          has no survey that worked; the last try was <TimeAgo at={failed.started_at} />
        </>
      ) : (
        'was never surveyed'
      )}
      : what is on other channels there is unknown, not quiet.
      {blind && ` ${whyNoSurvey(detail, side, names) ?? ''}`}
    </p>
  );
}
