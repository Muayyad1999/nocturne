/** What the link has been doing, with every move marked on the time axis. */

import { ChartLine } from 'lucide-react';
import { useState } from 'react';
import type { SeriesSummary } from '@/api/types/monitor';
import type { LinkDetail, Move } from '@/api/types/radio';
import type { RpcError } from '@/api/errors';
import { useHasMethod, useRpc } from '@/api/hooks';
import { EmptyState } from '@/design/EmptyState';
import { ErrorState } from '@/design/ErrorState';
import { Panel } from '@/design/Panel';
import { Select } from '@/design/Select';
import { Skeleton } from '@/design/Skeleton';
import type { ChartMark } from '@/design/TimeSeriesChart';
import { useNow } from '@/lib/useNow';
import { MetricChart } from '../MetricChart';
import shared from '../Monitoring.module.css';
import { range, RANGES } from '../series';
import type { Names, Side } from './can';
import { linkCharts, reportedSides, type LinkChart, type Recorded } from './lines';
import { NotRead } from './parts';
import styles from './Radio.module.css';
import { doesNotExist, isFirstSeen, movedTo, stackText, type Figure } from './words';

/** Radios are read every few minutes: a range of an hour or less is a handful of points. */
const LONG_ENOUGH = RANGES.filter((entry) => entry.span >= 6 * 3_600_000);
const FIRST = '24h';
/**
 * Seconds per point up to a day. Finer than the reads are apart: with one
 * bucket a read, a read that is a few seconds late leaves an empty bucket,
 * which is drawn as a hole although nothing was missed.
 */
const FINE_S = 60;

/** Which figure of `not_available` a chart is of. */
const FIGURE: Record<string, Figure> = { signal: 'signal', snr: 'snr', quality: 'quality', rate: 'rates' };

export function moveMarks(moves: readonly Move[] | undefined): ChartMark[] {
  return (moves ?? []).filter((move) => !isFirstSeen(move)).map((move) => ({ at: move.at, label: `to ${movedTo(move)}` }));
}

export function useRecorded(detail: LinkDetail): {
  recorded: Recorded;
  pending: boolean;
  /** The ends of which it is not known what was recorded. */
  unread: Side[];
  error: RpcError | null;
  refetch: () => void;
} {
  const [master, slave] = detail.ends.map(({ end }) => end.device_id ?? null) as [string | null, string | null];
  const first = useRpc<SeriesSummary[]>('metrics.series', { device_id: master }, { enabled: master !== null });
  const second = useRpc<SeriesSummary[]>('metrics.series', { device_id: slave }, { enabled: slave !== null });
  return {
    recorded: [first.data, second.data],
    pending: (master !== null && first.isPending) || (slave !== null && second.isPending),
    unread: ([0, 1] as const).filter((side) => [first, second][side]?.data === undefined && [master, slave][side] !== null),
    error: (first.data ? null : first.error) ?? (second.data ? null : second.error),
    refetch: () => {
      if (master !== null) void first.refetch();
      if (slave !== null) void second.refetch();
    },
  };
}

export function LinkCharts({ detail, names, moves }: { detail: LinkDetail; names: Names; moves: readonly Move[] | undefined }) {
  const [rangeId, setRangeId] = useState(FIRST);
  // The monitor records what the radios say, and its part of it can be missing.
  const recording = useHasMethod('monitor.radio') !== false;
  const span = range(rangeId);
  // The window starts where it did until a twenty-fourth of it has gone by:
  // a start that moved with every read would be a new question each time,
  // and the picture would blink. New samples come into the same one.
  const since = useNow(span.span / 24) - span.span;
  const { recorded, pending, unread, error, refetch } = useRecorded(detail);
  const charts = linkCharts(detail, names, recorded);
  const drawn = charts.filter((chart) => chart.lines.length > 0);
  const marks = moveMarks(moves);

  return (
    <Panel
      title="History of the signal"
      actions={
        <Select
          size="sm"
          className={shared.control}
          aria-label="Time range"
          options={LONG_ENOUGH.map((entry) => ({ value: entry.id, label: entry.label }))}
          value={rangeId}
          onChange={(event) => setRangeId(event.target.value)}
        />
      }
    >
      {pending ? (
        <Skeleton shape="block" height={220} />
      ) : error && drawn.length === 0 ? (
        <ErrorState size="compact" title="What was recorded could not be read" error={error} onRetry={refetch} />
      ) : drawn.length === 0 ? (
        <EmptyState
          size="compact"
          icon={ChartLine}
          title={recording ? 'Nothing is recorded of this link yet' : 'This copy of Nocturne records no radio figures'}
          description={
            recording
              ? 'Its figures are recorded each time its radios are read. The charts fill from the first read on.'
              : 'It shows what the radios said at the latest read, above, and keeps nothing of the reads before it.'
          }
        />
      ) : (
        <div className={styles.stack}>
          <div className={styles.charts}>
            {drawn.map((chart) => (
              <MetricChart
                key={chart.id}
                title={chart.title}
                subtitle={chart.of}
                lines={chart.lines}
                unitOf={chart.metric}
                since={since}
                step_s={span.span <= 24 * 3_600_000 ? FINE_S : span.step_s}
                marks={marks}
                height={180}
                // The page asks again when one of these two devices was read.
                invalidateOn={[]}
              />
            ))}
          </div>
          <NotRead
            what={`What ${unread.map((side) => names[side]).join(' and ')} recorded`}
            query={{ data: undefined, error, dataUpdatedAt: 0, refetch }}
          />
          {reportedSides(charts).map((side) => (
            <p key={side} className={styles.quiet}>
              {names[side]} (reported): what {names[side === 0 ? 1 : 0]} records of it.
              {!unread.includes(side) && ' It has no such series of its own.'}
            </p>
          ))}
          <NotDrawn charts={charts} detail={detail} unread={unread.length > 0} />
        </div>
      )}
    </Panel>
  );
}

/** The charts that are not there, each with the reason: an absent chart looks like a page that forgot it. */
function NotDrawn({ charts, detail, unread }: { charts: readonly LinkChart[]; detail: LinkDetail; unread: boolean }) {
  // One of the two quality figures is always missing: a protocol has one or the other.
  const quality = charts.some((chart) => (chart.id === 'quality' || chart.id === 'per') && chart.lines.length > 0);
  const missing = charts.filter((chart) => chart.lines.length === 0 && chart.id !== 'per' && !(chart.id === 'quality' && quality));
  if (missing.length === 0) return null;

  const radios = detail.ends.filter(({ radio }) => radio != null);
  const reason = (chart: LinkChart): string => {
    const figure = FIGURE[chart.id];
    const none = figure && radios.length > 0 && radios.every((status) => doesNotExist(figure, status.not_available));
    const [first] = radios;
    if (none && first?.radio) return `no such figure on ${stackText(first.radio)}`;
    return unread ? 'what was recorded of it could not be read' : 'nothing recorded yet';
  };
  return (
    <p className={styles.quiet}>
      Not charted: {missing.map((chart) => `${chart.title.toLowerCase()} (${reason(chart)})`).join(', ')}.
    </p>
  );
}
