/**
 * One chart of one or more series, with the holes left in.
 *
 * `metrics.query_many` answers with only the buckets that have something in
 * them. `alignSeries` puts the answers on one axis and marks what is missing;
 * uPlot lifts the pen there, and the line under the chart says how much of the
 * range was never recorded — a hole in a line is easy to miss, and the
 * difference between "nothing happened" and "nothing was measured" is the
 * whole point. A line the backend holds nothing of at all (`recorded: false`)
 * is said apart again: that is not a quiet stretch but nothing known.
 */

import { CircleQuestionMark, Unplug } from 'lucide-react';
import { useRpc } from '@/api/hooks';
import type { MetricSeries, SeriesRef } from '@/api/types/monitor';
import { ErrorState } from '@/design/ErrorState';
import { Icon } from '@/design/Icon';
import { TimeSeriesChart, type ChartMark, type ChartSeries, type SeriesSlot } from '@/design/TimeSeriesChart';
import { formatCount, formatDuration } from '@/lib/format';
import { formatTime } from '@/lib/time';
import styles from './Monitoring.module.css';
import { alignSeries, unrecorded } from './series';
import { metricFormat, metricMax, metricRoom, seriesLabel } from './vocab';

export interface ChartLine extends SeriesRef {
  /** What this line is called in the legend. Defaults to the metric and instance. */
  label?: string;
  /** Keeps a line the same colour wherever it is drawn. */
  slot?: SeriesSlot;
}

export interface MetricChartProps {
  title: string;
  subtitle?: string;
  /** Up to eight lines, all of the same metric family: one chart, one y-axis. */
  lines: readonly ChartLine[];
  /** The metric whose unit the axis is in. Defaults to the first line's. */
  unitOf?: string;
  since: number;
  until?: number;
  step_s: number;
  height?: number;
  /** Refetch when these event topics fire. */
  invalidateOn?: string[];
  /** What was done to the thing measured, marked on the time axis. */
  marks?: readonly ChartMark[];
}

export function MetricChart({
  title,
  subtitle,
  lines,
  unitOf,
  since,
  until,
  step_s,
  height = 200,
  invalidateOn = ['monitor.polled'],
  marks,
}: MetricChartProps) {
  const params = {
    series: lines.map(({ device_id, metric, instance }) => ({ device_id, metric, instance: instance ?? '' })),
    since,
    until,
    step_s,
  };
  const query = useRpc<MetricSeries[]>('metrics.query_many', params, {
    enabled: lines.length > 0,
    invalidateOn,
  });

  if (query.isError) {
    return (
      <ErrorState
        size="compact"
        title={`${title} could not be read`}
        error={query.error}
        onRetry={() => void query.refetch()}
      />
    );
  }

  const answers = query.data ?? [];
  const { timestamps, values, gaps } = alignSeries(answers);
  const metric = unitOf ?? lines[0]?.metric ?? '';
  const series: ChartSeries[] = lines.map((line, index) => ({
    id: `${line.device_id}:${line.metric}:${line.instance ?? ''}`,
    label: line.label ?? seriesLabel(line.metric, line.instance ?? ''),
    values: values[index] ?? [],
    slot: line.slot,
  }));

  const room = metricRoom(metric);
  const recorded = room === undefined ? [] : values.flat().filter((value) => value !== null);

  const missing = gaps.reduce((total, gap) => total + (gap.to - gap.from), 0);
  const unknown = unrecorded(series, answers).map((line) => line.label);

  return (
    <div className={styles.chartCard}>
      <TimeSeriesChart
        title={title}
        subtitle={subtitle}
        timestamps={timestamps}
        series={series}
        formatValue={metricFormat(metric)}
        min={room !== undefined && recorded.length > 0 ? Math.min(...recorded) - room : undefined}
        max={room !== undefined && recorded.length > 0 ? Math.max(...recorded) + room : metricMax(metric)}
        marks={marks}
        height={height}
        // Only the first load: a refetch on every poll would make the picture
        // blink once a minute for no reason.
        loading={query.isPending}
      />
      {gaps.length > 0 && (
        <p className={styles.gaps} data-testid="chart-gaps">
          <Icon icon={Unplug} size={12} className={styles.gapsIcon} />
          {gaps.length === 1
            ? `A gap of ${formatDuration(missing)} at ${formatTime(gaps[0]?.from)}: nothing was recorded then.`
            : `${formatCount(gaps.length)} gaps, ${formatDuration(missing)} in all: nothing was recorded then.`}
        </p>
      )}
      {unknown.length > 0 && (
        <p className={styles.gaps} data-testid="chart-unrecorded">
          <Icon icon={CircleQuestionMark} size={12} className={styles.gapsIcon} />
          {`Nothing is held of ${unknown.join(', ')}: never recorded, or all of it has aged out. That is not a quiet stretch — nothing is known.`}
        </p>
      )}
    </div>
  );
}
