/**
 * The last seven days, hour by hour: when each end was read, and on which
 * channel.
 *
 * An hour is told by its height as well as its colour, and by words where the
 * pointer or the arrow keys stand on it. An hour with nothing recorded is an
 * empty place and never a low bar: it is not known, and a recommendation that
 * needs that hour does not have it.
 */

import { useState, type CSSProperties, type KeyboardEvent, type PointerEvent } from 'react';
import { useRpc } from '@/api/hooks';
import type { MetricSeries, SeriesRef } from '@/api/types/monitor';
import type { LinkDetail, Survey } from '@/api/types/radio';
import { Skeleton } from '@/design/Skeleton';
import { formatCount } from '@/lib/format';
import { formatTime } from '@/lib/time';
import { useNow } from '@/lib/useNow';
import type { Names, Side } from './can';
import { radioInstance } from './lines';
import { NotRead } from './parts';
import styles from './Radio.module.css';
import { classifyHours, countKinds, groupByDay, HOUR, HOUR_KIND, hoursOfTheWeek, HOURS_SHOWN, type HourKind } from './week';

const KINDS: readonly HourKind[] = ['here', 'elsewhere', 'unplaced', 'alone', 'none'];

const dayName = new Intl.DateTimeFormat(undefined, { weekday: 'short', day: 'numeric' });
const dayInFull = new Intl.DateTimeFormat(undefined, { weekday: 'long', day: 'numeric', month: 'short' });

interface Lane {
  side: Side;
  kinds: HourKind[];
  /** Hours in which a survey of this end was started, by index: a mark is only for one that worked. */
  surveys: Map<number, Survey>;
}

export function WeekStrip({
  detail,
  names,
  surveys,
}: {
  detail: LinkDetail;
  names: Names;
  surveys: readonly Survey[];
}) {
  const now = useNow(HOUR);
  const hours = hoursOfTheWeek(now);
  const [cursor, setCursor] = useState<number | null>(null);

  const asked = ([0, 1] as const).flatMap((side) => {
    const device_id = detail.ends[side].end.device_id;
    const instance = radioInstance(detail, side);
    return device_id && instance ? [{ side, device_id, instance }] : [];
  });
  const series: SeriesRef[] = asked.flatMap(({ device_id, instance }) => [
    { device_id, metric: 'radio.freq_mhz', instance },
    { device_id, metric: 'radio.peers', instance },
  ]);
  const query = useRpc<MetricSeries[]>(
    'metrics.query_many',
    { series, since: hours[0], step_s: HOUR / 1000 },
    { enabled: series.length > 0 },
  );

  if (series.length > 0 && query.isPending) return <Skeleton shape="block" height={72} />;
  const unread = <NotRead what="Which hours were read" query={query} />;
  if (query.isError && !query.data) return unread;

  const channel = detail.ends[0].radio?.frequency_mhz ?? detail.ends[1].radio?.frequency_mhz;
  const lanes: Lane[] = asked.map(({ side }, index) => ({
    side,
    kinds: classifyHours(
      hours,
      { frequency: query.data?.[index * 2], peers: query.data?.[index * 2 + 1] },
      channel,
    ),
    surveys: new Map(
      surveys
        .filter((survey) => survey.end === (side === 0 ? 'master' : 'slave'))
        // Of two in one hour the one that worked is told.
        .sort((a, b) => Number(a.ok) - Number(b.ok))
        .map((survey) => [hourIndex(hours, survey.started_at), survey] as const)
        .filter(([hour]) => hour !== -1),
    ),
  }));
  const notRead = ([0, 1] as const).filter((side) => !asked.some((entry) => entry.side === side));

  const move = (to: number) => setCursor(Math.min(HOURS_SHOWN - 1, Math.max(0, to)));
  const onKeyDown = (event: KeyboardEvent) => {
    const at = cursor ?? HOURS_SHOWN - 1;
    const steps: Record<string, number> = {
      ArrowLeft: cursor === null ? at : at - 1,
      ArrowRight: at + 1,
      PageUp: at - 24,
      PageDown: at + 24,
      Home: 0,
      End: HOURS_SHOWN - 1,
    };
    const to = steps[event.key];
    if (to === undefined) return;
    event.preventDefault();
    move(to);
  };
  const onPointer = (event: PointerEvent) => {
    const hour = (event.target as HTMLElement).closest<HTMLElement>('[data-hour]')?.dataset['hour'];
    if (hour !== undefined) setCursor(Number(hour));
  };

  return (
    <div className={styles.stack}>
      {unread}
      {lanes.length > 0 && (
        <>
          <ul className={styles.legend} aria-label="What the strip shows">
            {lanes.map(({ side }, index) => (
              <li key={side}>
                <span className={styles.swatch} data-side={side} aria-hidden="true" />
                {names[side]}
                {lanes.length > 1 && (index === 0 ? ' (upper line)' : ' (lower line)')}
              </li>
            ))}
            {KINDS.filter((kind) => lanes.some((lane) => lane.kinds.includes(kind))).map((kind) => (
              <li key={kind}>
                <span className={styles.key} data-kind={kind} aria-hidden="true">
                  <span className={styles.hour} data-kind={kind} />
                </span>
                {HOUR_KIND[kind]}
              </li>
            ))}
            {lanes.some((lane) => [...lane.surveys.values()].some((survey) => survey.ok)) && (
              <li>
                <span className={styles.surveyKey} aria-hidden="true" />A survey
              </li>
            )}
          </ul>
          <div
            className={styles.week}
            role="group"
            tabIndex={0}
            aria-label={`The hours of the last seven days that were read. ${lanes.map((lane) => summary(lane, names)).join(' ')} Use the arrow keys to read an hour, Page Up and Page Down for a day.`}
            onKeyDown={onKeyDown}
            onPointerMove={onPointer}
            onPointerLeave={() => setCursor(null)}
            onBlur={() => setCursor(null)}
          >
            {groupByDay(hours).map((day) => (
              <div
                key={day.at}
                className={styles.day}
                // Too little of a day for its name to stand over it.
                data-part={day.hours.length < 6 || undefined}
                style={{ flex: `${day.hours.length} 1 0` }}
              >
                <span className={styles.dayName}>{dayName.format(day.at)}</span>
                {lanes.map((lane) => (
                  <div key={lane.side} className={styles.lane} data-side={lane.side}>
                    {day.hours.map((index) => (
                      <span
                        key={index}
                        className={styles.hour}
                        style={{ '--hour': new Date(hours[index] ?? 0).getHours() } as CSSProperties}
                        data-hour={index}
                        data-kind={lane.kinds[index]}
                        data-survey={lane.surveys.get(index)?.ok || undefined}
                        data-cursor={cursor === index || undefined}
                      />
                    ))}
                  </div>
                ))}
              </div>
            ))}
          </div>
          <p className={styles.readout} aria-live="polite" data-testid="week-readout">
            {cursor === null ? lanes.map((lane) => summary(lane, names)).join(' ') : readout(hours, cursor, lanes, names)}
          </p>
        </>
      )}
      {notRead.map((side) => (
        <p key={side} className={styles.quiet}>
          {detail.ends[side].end.device_id
            ? `${names[side]}: its radio was never read, so no hour of it is known.`
            : `${names[side]} was not found in the inventory: nothing is read from this end, at any hour.`}
        </p>
      ))}
    </div>
  );
}

function hourIndex(hours: readonly number[], at: number): number {
  return hours.findIndex((hour) => at >= hour && at < hour + HOUR);
}

function summary({ side, kinds }: Lane, names: Names): string {
  const counts = countKinds(kinds);
  const rest = [
    counts.elsewhere > 0 ? `${formatCount(counts.elsewhere)} on another channel` : null,
    counts.unplaced > 0 ? `${formatCount(counts.unplaced)} with the channel not known` : null,
    counts.alone > 0 ? `${formatCount(counts.alone)} with no peer registered` : null,
    counts.none > 0 ? `${formatCount(counts.none)} with nothing recorded` : null,
  ].filter((part) => part !== null);
  return `${names[side]}: ${formatCount(counts.here)} of ${formatCount(kinds.length)} hours read on this channel${
    rest.length > 0 ? `, ${rest.join(', ')}` : ''
  }.`;
}

function readout(hours: readonly number[], index: number, lanes: readonly Lane[], names: Names): string {
  const at = hours[index] ?? 0;
  const hour = `${dayInFull.format(at)}, ${short(at)} to ${short(at + HOUR)}.`;
  const ends = lanes.map(({ side, kinds, surveys }) => {
    const kind = HOUR_KIND[kinds[index] ?? 'none'];
    const survey = surveys.get(index);
    return `${names[side]}: ${kind.charAt(0).toLowerCase()}${kind.slice(1)}${
      survey ? `, ${survey.ok ? 'surveyed at' : 'a survey failed at'} ${short(survey.started_at)}` : ''
    }.`;
  });
  return [hour, ...ends].join(' ');
}

/** `21:04`: the seconds say nothing in a strip of hours. */
function short(at: number): string {
  return formatTime(at).slice(0, 5);
}
