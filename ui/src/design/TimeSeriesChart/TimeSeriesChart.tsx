import { ChartLine, Copy, FileSpreadsheet, ImageDown, Share, Table as TableIcon } from 'lucide-react';
import {
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
  type KeyboardEvent,
} from 'react';
import {
  CaptureError,
  chartCsv,
  chartToPng,
  copyImageOrSave,
  fileStem,
  savePicture,
  tellImageCopied,
} from '@/lib/capture';
import { cx } from '@/lib/cx';
import { download, tellSaved } from '@/lib/download';
import { formatCount, type Numeric } from '@/lib/format';
import { formatDate, formatDateTime, formatTime } from '@/lib/time';
import { IconButton } from '../Button';
import { DropdownMenu } from '../DropdownMenu';
import { EmptyState } from '../EmptyState';
import type { MenuEntry } from '../Menu';
import { Skeleton } from '../Skeleton';
import { Table, type TableColumn } from '../Table';
import { useTokens } from '../theme';
import type { StatusTone } from '../tone';
import { formatReading, holeText, recordedAt } from './readings';
import styles from './TimeSeriesChart.module.css';
import uPlot from './uplot';

/** A slot of the categorical palette (`--series-1` … `--series-8`). */
export type SeriesSlot = 1 | 2 | 3 | 4 | 5 | 6 | 7 | 8;

export interface ChartSeries {
  /** Stable id of what is plotted (an interface, a device, a metric). */
  id: string;
  label: string;
  /** One value per timestamp. `null` is a gap: a missing sample is not drawn. */
  values: readonly (number | null)[];
  /**
   * The palette slot. Colour follows the entity: give the same thing the same
   * slot wherever it is plotted, so a filter never repaints the survivors.
   * Defaults to the series' position.
   */
  slot?: SeriesSlot;
  /**
   * A status colour instead of a palette slot, only for a series that *is* a
   * state (errors, drops). Never for telling ordinary series apart.
   */
  tone?: StatusTone;
}

/**
 * The chart's export menu. Off unless a screen asks for it.
 *
 * It offers a PNG of the chart (the plot with its title and legend, in the
 * theme on screen), the same picture on the clipboard, and the numbers as
 * CSV with gaps as empty cells. None of that stores anything. A screen that
 * can also *keep* the chart adds its own entry through `extra` — see
 * `useKeepAsEvidence` in `@/app/KeepAsEvidence`.
 */
export interface ChartExportMenu {
  /** The stem of the file names (`<stem>.png`, `<stem>.csv`). Defaults to the title. */
  filename?: string;
  /**
   * A line under the plot in the picture, for what the picture cannot show by
   * itself: gaps, coverage, where the numbers came from.
   */
  note?: string;
  /** Further entries, under a separator: "Keep as evidence…". */
  extra?: readonly MenuEntry[];
}

/** A moment something happened, on the chart's time axis: a move, a change. */
export interface ChartMark {
  /**
   * Milliseconds since the epoch. One outside the plotted times is not drawn.
   * A sample stands for the time up to the next one, the last of them too:
   * what happened in that time stands at the edge of the plot.
   */
  at: number;
  /** What happened, short: it is written at the top of the line, and in the tooltip. */
  label: string;
}

export interface TimeSeriesChartProps {
  /** Names what is plotted. A single series has no legend: the title is its name. */
  title: string;
  /** A line under the title: the unit, the device, the time range. */
  subtitle?: string;
  /** Sample times in milliseconds since the epoch, ascending. */
  timestamps: readonly number[];
  /**
   * Up to eight series, all in the same unit: one chart has one y-axis. More
   * are not drawn (the legend says how many), but the CSV has every one.
   */
  series: readonly ChartSeries[];
  /**
   * Formats a value for the axis, the tooltip and the table, e.g.
   * `formatRate`. Without one, a value keeps three significant digits below
   * a thousand (`formatReading`).
   */
  formatValue?: (value: Numeric) => string;
  /** Height of the plot including its time axis, in pixels. */
  height?: number;
  /** Lower bound of the y-axis. Defaults to zero (or the lowest value, if negative). */
  min?: number;
  /** Upper bound of the y-axis, e.g. 100 for a percentage. Defaults to the data. */
  max?: number;
  /** New data is on its way: the current picture is held, dimmed, instead of flashing a placeholder. */
  loading?: boolean;
  /** Label the time axis in UTC instead of local time. */
  utc?: boolean;
  /**
   * Moments drawn as dashed lines across the plot, for reading a line
   * against what was done to it. The tooltip, the table view and the chart's
   * description say them too.
   */
  marks?: readonly ChartMark[];
  /**
   * Adds an export menu to the header (PNG, copy image, CSV, and whatever
   * the screen adds). Absent by default: no existing chart changes.
   */
  exportMenu?: ChartExportMenu;
  className?: string;
}

const SLOT_TOKENS = [
  '--series-1',
  '--series-2',
  '--series-3',
  '--series-4',
  '--series-5',
  '--series-6',
  '--series-7',
  '--series-8',
] as const;
const TOKENS = [
  ...SLOT_TOKENS,
  '--chart-grid',
  '--chart-axis',
  '--chart-label',
  '--ok',
  '--warn',
  '--crit',
  '--info',
  '--idle',
  '--maint',
] as const;

const PICTURE_TOKENS = ['--text-1', '--text-3'] as const;

const MAX_SERIES = SLOT_TOKENS.length;
/** Direct labels at the line ends are only legible for a few series. */
const MAX_DIRECT_LABELS = 4;
/** The share of the width those labels may take from the plot: past it the legend names the lines alone. */
const MAX_LABEL_SHARE = 0.25;
const AXIS_FONT = "11px 'Inter Variable', system-ui, sans-serif";
/** The least room between two dates on the axis, in pixels. */
const DATE_GAP = 8;
const LABEL_HEIGHT = 14;
const MINUTE_MS = 60_000;
const DAY_MS = 86_400_000;

function withAlpha(hex: string, alpha: number): string {
  const [r, g, b] = [1, 3, 5].map((start) => Number.parseInt(hex.slice(start, start + 2), 16));
  return `rgba(${r}, ${g}, ${b}, ${alpha})`;
}

/** The first opaque background behind an element: what the chart is drawn on. */
function surfaceColor(element: Element): string {
  for (let node: Element | null = element; node; node = node.parentElement) {
    const { backgroundColor } = getComputedStyle(node);
    if (backgroundColor && backgroundColor !== 'transparent' && !/,\s*0\)$/.test(backgroundColor)) {
      return backgroundColor;
    }
  }
  return 'transparent';
}

function textWidth(text: string): number {
  const context = document.createElement('canvas').getContext('2d');
  if (!context) return text.length * 6;
  context.font = AXIS_FONT;
  return context.measureText(text).width;
}

/** Room above the plot for the labels of the marks, in pixels: on it they would cover the data. */
const MARK_ROOM = 24;
/** More marks than a chart's spoken description can name and still be listened to. */
const MAX_MARKS_TOLD = 5;

/**
 * The marks that fall in the time the samples stand for. The last sample has
 * no next one to end its time, so it gets as much as the one before it had:
 * otherwise the newest mark, which a person is most likely to be looking for,
 * would be missing until another sample came.
 */
function within(marks: readonly ChartMark[], timestamps: ArrayLike<number>): ChartMark[] {
  const first = timestamps[0];
  const last = timestamps[timestamps.length - 1];
  if (first === undefined || last === undefined) return [];
  const spacing = last - (timestamps[timestamps.length - 2] ?? last);
  return marks.filter((mark) => mark.at >= first && mark.at <= last + spacing);
}

/**
 * A dashed line at each mark that falls inside the plot, with its label above
 * the plot. A label that would run into the one before it is left out: the
 * line stays, and the tooltip has the words.
 */
function drawMarks(plot: uPlot, marks: readonly ChartMark[], color: string): void {
  if (marks.length === 0) return;
  const ratio = window.devicePixelRatio || 1;
  const { left, top, width, height } = plot.bbox;
  const { ctx } = plot;
  let free = left;
  ctx.save();
  ctx.strokeStyle = color;
  ctx.fillStyle = color;
  ctx.lineWidth = 1.5 * ratio;
  ctx.setLineDash([6 * ratio, 4 * ratio]);
  ctx.font = AXIS_FONT.replace(/^\d+px/, `${11 * ratio}px`);
  // The axes were drawn just before, and leave their own alignment behind.
  ctx.textAlign = 'left';
  ctx.textBaseline = 'bottom';
  const times = plot.data[0];
  const last = times[times.length - 1] ?? 0;
  for (const mark of within(marks, times).sort((a, b) => a.at - b.at)) {
    const x = plot.valToPos(Math.min(mark.at, last), 'x', true);
    if (!(x >= left && x <= left + width)) continue;
    ctx.beginPath();
    ctx.moveTo(x, top);
    ctx.lineTo(x, top + height);
    ctx.stroke();
    const wide = ctx.measureText(mark.label).width;
    // Over its line, moved in where it would leave the plot.
    const start = Math.min(Math.max(x - wide / 2, left), left + width - wide);
    if (start < free) continue;
    ctx.fillText(mark.label, start, top - 5 * ratio);
    free = start + wide + 8 * ratio;
  }
  ctx.restore();
}

/**
 * The marks between the sample before `index` and the one at it: what the
 * tooltip there names. At the last one also those after it: of `marks`, which
 * are within the plot, no other sample is left to name them.
 */
function marksAt(marks: readonly ChartMark[], timestamps: readonly number[], index: number): ChartMark[] {
  const at = timestamps[index];
  if (at === undefined) return [];
  const until = index === timestamps.length - 1 ? Number.POSITIVE_INFINITY : at;
  const since = index === 0 ? Number.NEGATIVE_INFINITY : (timestamps[index - 1] ?? Number.NEGATIVE_INFINITY);
  return marks.filter((mark) => mark.at > since && mark.at <= until);
}

interface Hover {
  index: number;
  /** Crosshair position in pixels from the plot container's left edge. */
  left: number;
  flip: boolean;
}

interface EndLabel {
  id: string;
  label: string;
  top: number;
}

/**
 * A time series line chart (uPlot). One y-axis, hairline grid, a crosshair
 * with a tooltip that lists every series, a legend for two or more series,
 * and a table view of the same numbers. The arrow keys move the crosshair.
 *
 * Filters and time ranges belong to the page, above the charts they scope.
 */
export function TimeSeriesChart({
  title,
  subtitle,
  timestamps,
  series: allSeries,
  formatValue = formatReading,
  height = 220,
  min,
  max,
  loading = false,
  utc = false,
  marks,
  exportMenu,
  className,
}: TimeSeriesChartProps) {
  const series = allSeries.slice(0, MAX_SERIES);
  const notShown = allSeries.length - series.length;
  const tokens = useTokens(TOKENS);
  // The picture's own text. Read apart from TOKENS, which the plot is built from.
  const ink = useTokens(PICTURE_TOKENS);
  const colors = series.map((entry, index) =>
    entry.tone ? tokens[`--${entry.tone}`] : tokens[SLOT_TOKENS[(entry.slot ?? index + 1) - 1] ?? '--series-1'],
  );

  const [view, setView] = useState<'chart' | 'table'>('chart');
  const [hidden, setHidden] = useState<ReadonlySet<string>>(new Set());
  const [hover, setHover] = useState<Hover | null>(null);
  const [endLabels, setEndLabels] = useState<EndLabel[]>([]);
  const [focused, setFocused] = useState(false);

  const plotRef = useRef<HTMLDivElement>(null);
  const chart = useRef<uPlot | null>(null);
  const format = useRef(formatValue);
  const drawnMarks = useRef(marks);
  useEffect(() => {
    format.current = formatValue;
    drawnMarks.current = marks;
  });
  // The marks are on the plot's own canvas, so that a picture of the chart has
  // them too. A new mark is no new data: the plot is only drawn again.
  const markKey = JSON.stringify(marks ?? []);
  const drawnMarkKey = useRef(markKey);
  useEffect(() => {
    if (drawnMarkKey.current === markKey) return;
    drawnMarkKey.current = markKey;
    chart.current?.redraw(false);
  }, [markKey]);

  const data: uPlot.AlignedData = [
    timestamps as number[],
    ...series.map((entry) => entry.values as (number | null)[]),
  ];
  /** The columns the plot currently shows, to tell new data from a mere re-render. */
  const plotted = useRef<uPlot.AlignedData | null>(null);

  const empty = timestamps.length === 0;
  const directLabels = series.length >= 2 && series.length <= MAX_DIRECT_LABELS;
  const firstTime = timestamps[0];
  const lastTime = timestamps.at(-1);
  const plottedMarks = within(marks ?? [], timestamps);
  const marked = plottedMarks.length > 0;
  // What the plot is built from. When this changes the plot is rebuilt;
  // when only the data changes it is updated in place.
  const structure = JSON.stringify({
    series: series.map((entry) => [entry.id, entry.label]),
    colors,
    tokens,
    height,
    min,
    max,
    utc,
    directLabels,
    marked,
  });

  useLayoutEffect(() => {
    const container = plotRef.current;
    if (!container || view !== 'chart' || empty) return;

    const surface = surfaceColor(container);
    const single = series.length === 1;
    const labelRoom = directLabels
      ? Math.ceil(Math.max(...series.map((entry) => textWidth(entry.label)))) + 14
      : 0;
    // Asked at every size the plot takes, not once: a window is made narrower.
    const labelled = (self: uPlot) => labelRoom > 0 && labelRoom <= self.width * MAX_LABEL_SHARE;

    const plot = new uPlot(
      {
        width: container.clientWidth,
        height,
        ms: 1,
        padding: [marked ? MARK_ROOM : 10, (self) => (labelled(self) ? labelRoom : 12), 0, 0],
        legend: { show: false },
        tzDate: utc ? (timestamp) => uPlot.tzDate(new Date(timestamp), 'Etc/UTC') : undefined,
        cursor: {
          x: true,
          y: false,
          drag: { x: false, y: false },
          points: {
            size: 8,
            width: 2,
            stroke: surface,
            fill: (_self, seriesIndex) => colors[seriesIndex - 1] ?? 'transparent',
          },
        },
        scales: {
          x: { time: true },
          y: {
            range: (_self, dataMin, dataMax) => {
              const low = min ?? Math.min(0, dataMin ?? 0);
              const high = max ?? (dataMax ?? low + 1);
              // A little headroom, so the highest line never touches the frame.
              return [low, max ?? high + (high - low || 1) * 0.1];
            },
          },
        },
        series: [
          {},
          ...series.map((entry, index) => {
            const color = colors[index] ?? 'transparent';
            return {
              label: entry.label,
              stroke: color,
              width: 2,
              cap: 'round' as const,
              // A lone series gets a faint wash; several would only muddy each
              // other, and on an axis that leaves zero out its height would
              // stand for nothing.
              fill: single && (min ?? 0) <= 0 && (max ?? 0) >= 0 ? withAlpha(color, 0.1) : undefined,
              points: { size: 8, width: 2, stroke: surface, fill: color },
            };
          }),
        ],
        axes: [
          {
            stroke: tokens['--chart-label'],
            font: AXIS_FONT,
            // Room for two lines: the time, and the date where the day changes.
            size: 42,
            gap: 6,
            grid: { show: false },
            ticks: { show: false },
            border: { show: true, stroke: tokens['--chart-axis'], width: 1 },
            values: (_self, splits, _axisIndex, space, increment) => {
              let previousDay = '';
              return splits.map((timestamp, index) => {
                const day = formatDate(timestamp, { utc });
                if (increment >= DAY_MS) return day.slice(5);
                const time = formatTime(timestamp, { utc }).slice(0, increment < MINUTE_MS ? 8 : 5);
                const dayChanged = day !== previousDay;
                previousDay = day;
                // Midnight right after the first tick: two dates in the room of
                // one run together. The later one says which day this was.
                const next = splits[index + 1];
                const crowded =
                  next !== undefined && formatDate(next, { utc }) !== day && space < textWidth(day) + DATE_GAP;
                return dayChanged && !crowded ? `${time}\n${day}` : time;
              });
            },
          },
          {
            stroke: tokens['--chart-label'],
            font: AXIS_FONT,
            gap: 8,
            // Solid hairlines, one step off the surface: the data is the only loud thing.
            grid: { stroke: tokens['--chart-grid'], width: 1 },
            ticks: { show: false },
            values: (_self, splits) => splits.map((value) => format.current(value)),
            // Wide enough for the longest tick label, measured.
            size: (self, values, axisIndex, cycle) => {
              const axis = self.axes[axisIndex] as uPlot.Axis & { _size?: number };
              if (cycle > 1 && axis._size !== undefined) return axis._size;
              const longest = (values ?? []).reduce((a, b) => (b.length > a.length ? b : a), '');
              return Math.ceil(textWidth(longest)) + 14;
            },
          },
        ],
        hooks: {
          setCursor: [
            (self) => {
              const { idx, left } = self.cursor;
              if (idx == null || left == null || left < 0) {
                setHover(null);
                return;
              }
              const ratio = window.devicePixelRatio || 1;
              setHover({
                index: idx,
                left: self.bbox.left / ratio + left,
                flip: left > self.bbox.width / ratio / 2,
              });
            },
          ],
          // After the axes and before the lines: the data stays on top.
          drawAxes: [(self) => drawMarks(self, drawnMarks.current ?? [], tokens['--chart-label'])],
          draw: [
            (self) => {
              if (!directLabels) return;
              const ratio = window.devicePixelRatio || 1;
              const labels: EndLabel[] = [];
              series.forEach((entry, index) => {
                if (self.series[index + 1]?.show === false) return;
                const last = entry.values.findLast((value) => value !== null);
                if (last == null) return;
                labels.push({
                  id: entry.id,
                  label: entry.label,
                  top: self.bbox.top / ratio + self.valToPos(last, 'y') - LABEL_HEIGHT / 2,
                });
              });
              // Labels that would overlap are left out altogether: stacked or
              // nudged labels drift away from their lines. The legend remains.
              const sorted = [...labels].sort((a, b) => a.top - b.top);
              const collide = sorted.some((label, index) => {
                const previous = sorted[index - 1];
                return previous !== undefined && label.top - previous.top < LABEL_HEIGHT;
              });
              const next = collide || !labelled(self) ? [] : labels;
              setEndLabels((current) => (JSON.stringify(current) === JSON.stringify(next) ? current : next));
            },
          ],
        },
      },
      data,
      container,
    );
    chart.current = plot;
    plotted.current = data;

    const observer = new ResizeObserver(() => {
      if (container.clientWidth > 0) plot.setSize({ width: container.clientWidth, height });
    });
    observer.observe(container);
    // Axis text is drawn on a canvas: draw again once the font has loaded.
    void document.fonts.ready.then(() => chart.current === plot && plot.redraw());

    return () => {
      observer.disconnect();
      plot.destroy();
      chart.current = null;
      setHover(null);
      setEndLabels([]);
    };
    // `structure` stands for every value the plot is built from.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [structure, view, empty]);

  // New data updates the plot in place; the frame, zoom and cursor stay.
  useEffect(() => {
    const plot = chart.current;
    const previous = plotted.current;
    if (!plot || !previous) return;
    const unchanged = previous.length === data.length && previous.every((column, index) => column === data[index]);
    if (unchanged) return;
    plot.setData(data);
    plotted.current = data;
  });

  useEffect(() => {
    series.forEach((entry, index) => {
      chart.current?.setSeries(index + 1, { show: !hidden.has(entry.id) });
    });
    // `structure` covers the list of series.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [hidden, structure, view]);

  const moveCursor = (index: number | null) => {
    const plot = chart.current;
    if (!plot) return;
    const timestamp = index === null ? undefined : timestamps[index];
    if (timestamp === undefined) {
      plot.setCursor({ left: -10, top: -10 });
      return;
    }
    const ratio = window.devicePixelRatio || 1;
    plot.setCursor({ left: plot.valToPos(timestamp, 'x'), top: plot.bbox.height / ratio / 2 });
  };

  const onKeyDown = (event: KeyboardEvent<HTMLDivElement>) => {
    const lastIndex = timestamps.length - 1;
    const current = hover?.index ?? lastIndex;
    const step = event.shiftKey ? 10 : 1;
    if (event.key === 'ArrowLeft') moveCursor(Math.max(0, current - step));
    else if (event.key === 'ArrowRight') moveCursor(Math.min(lastIndex, hover ? current + step : current));
    else if (event.key === 'Home') moveCursor(0);
    else if (event.key === 'End') moveCursor(lastIndex);
    else if (event.key === 'Escape' && hover) moveCursor(null);
    else return;
    event.preventDefault();
  };

  const markText =
    plottedMarks.length > MAX_MARKS_TOLD
      ? ` ${formatCount(plottedMarks.length)} moments are marked: the table names each.`
      : plottedMarks.map((mark) => ` Marked at ${formatDateTime(mark.at, { utc })}: ${mark.label}.`).join('');
  const hoverTime = hover ? timestamps[hover.index] : undefined;

  // The table view: the same numbers, one row per sample. A row is its index.
  // A time with nothing recorded in any series is the one a screen puts in a
  // hole to lift the pen: it stays a row, so the hole shows in the numbers
  // too, but it reads as the hole it is, not as a time that was sampled.
  const tableColumns: TableColumn<number>[] = [
    {
      id: 'time',
      header: utc ? 'Time (UTC)' : 'Time',
      width: 170,
      cell: (index) =>
        recordedAt(allSeries, index) ? (
          formatDateTime(timestamps[index], { utc })
        ) : (
          <span className={styles.hole}>{holeText(timestamps, allSeries, index)}</span>
        ),
      sortValue: (index) => timestamps[index],
    },
    ...(plottedMarks.length > 0
      ? [
          {
            id: 'marks',
            header: 'Marked',
            cell: (index: number) =>
              marksAt(plottedMarks, timestamps, index)
                .map((mark) => mark.label)
                .join(', '),
          },
        ]
      : []),
    ...series.map((entry) => ({
      id: entry.id,
      header: entry.label,
      align: 'right' as const,
      cell: (index: number) => formatValue(entry.values[index]),
      sortValue: (index: number) => entry.values[index],
    })),
  ];
  // A run of such times is one hole, and one row: the first of the run.
  const tableRows = useMemo(
    () =>
      timestamps.flatMap((_, index) =>
        recordedAt(allSeries, index) || index === 0 || recordedAt(allSeries, index - 1) ? [index] : [],
      ),
    [timestamps, allSeries],
  );

  /**
   * The chart as a picture: the plot's own canvas, as it is on screen, with
   * the title and the legend of the series that are drawn. Made when asked
   * for, from what is plotted at that moment.
   */
  const picture = (): Promise<Blob> => {
    const plot = chart.current;
    const container = plotRef.current;
    if (!plot || !container) {
      return Promise.reject(new CaptureError('Show the chart rather than the table to make a picture of it.'));
    }
    return chartToPng({
      plot: plot.ctx.canvas,
      title,
      subtitle,
      legend:
        series.length >= 2
          ? series.flatMap((entry, index) =>
              hidden.has(entry.id) ? [] : [{ label: entry.label, color: colors[index] ?? ink['--text-1'] }],
            )
          : undefined,
      note: exportMenu?.note,
      colors: { background: surfaceColor(container), text: ink['--text-1'], muted: ink['--text-3'] },
    });
  };

  const stem = fileStem(exportMenu?.filename ?? title);
  const exportItems: MenuEntry[] = exportMenu
    ? [
        {
          label: 'Save as PNG',
          icon: ImageDown,
          disabled: view !== 'chart',
          onSelect: () => void savePicture(picture(), `${stem}.png`).then(tellSaved),
        },
        {
          label: 'Copy image',
          icon: Copy,
          disabled: view !== 'chart',
          // Called inside the click, with the promise of the picture: see `copyImageOrSave`.
          onSelect: () => void copyImageOrSave(picture(), `${stem}.png`).then(tellImageCopied),
        },
        {
          label: 'Save numbers as CSV',
          icon: FileSpreadsheet,
          // Every series, hidden or not, drawn or past the eight a chart can
          // draw: the file is the numbers, not the view.
          onSelect: () =>
            download(`${stem}.csv`, chartCsv({ timestamps, series: allSeries }), 'text/csv;charset=utf-8'),
        },
        ...(exportMenu.extra && exportMenu.extra.length > 0
          ? [{ type: 'separator' } as const, ...exportMenu.extra]
          : []),
      ]
    : [];

  return (
    <figure className={cx(styles.chart, className)}>
      <div className={styles.header}>
        <figcaption className={styles.caption}>
          <span className={styles.title}>{title}</span>
          {subtitle && <span className={styles.subtitle}>{subtitle}</span>}
        </figcaption>
        {!empty && exportMenu && (
          <DropdownMenu
            aria-label={`Export ${title}`}
            placement="bottom-end"
            items={exportItems}
            trigger={<IconButton icon={Share} size="sm" aria-label="Export this chart" tooltipPlacement="left" />}
          />
        )}
        {!empty && (
          <IconButton
            icon={view === 'chart' ? TableIcon : ChartLine}
            size="sm"
            aria-label={view === 'chart' ? 'Show as table' : 'Show as chart'}
            tooltipPlacement="left"
            onClick={() => setView(view === 'chart' ? 'table' : 'chart')}
          />
        )}
      </div>

      {series.length >= 2 && view === 'chart' && !empty && (
        <ul className={styles.legend} aria-label="Series">
          {series.map((entry, index) => (
            <li key={entry.id}>
              <button
                type="button"
                className={styles.legendItem}
                aria-pressed={!hidden.has(entry.id)}
                title={hidden.has(entry.id) ? `Show ${entry.label}` : `Hide ${entry.label}`}
                onClick={() => {
                  const next = new Set(hidden);
                  if (!next.delete(entry.id)) next.add(entry.id);
                  setHidden(next);
                }}
              >
                {/* A line key, like the mark it stands for. The colour is on the key, never on the text. */}
                <span className={styles.key} style={{ background: colors[index] }} />
                {entry.label}
              </button>
            </li>
          ))}
          {notShown > 0 && (
            <li className={styles.overflow}>
              {formatCount(notShown)} more not shown: a chart reads up to {MAX_SERIES} series. Narrow the
              selection or split it into several charts.
              {exportMenu && ' The numbers saved as CSV have every one of them.'}
            </li>
          )}
        </ul>
      )}

      {empty ? (
        <div className={styles.placeholder} style={{ height }}>
          {loading ? (
            <Skeleton shape="block" height="100%" />
          ) : (
            <EmptyState
              size="compact"
              icon={ChartLine}
              title="No data in this range"
              description="Nothing was recorded for the selected time range."
            />
          )}
        </div>
      ) : view === 'table' ? (
        <Table
          aria-label={title}
          columns={tableColumns}
          rows={tableRows}
          rowKey={String}
          maxHeight={height}
          defaultSort={{ columnId: 'time', direction: 'desc' }}
          empty={null}
        />
      ) : (
        <div
          ref={plotRef}
          className={styles.plot}
          style={{ height }}
          data-stale={loading || undefined}
          role="group"
          tabIndex={0}
          aria-label={`${title}: line chart, ${formatCount(series.length)} series, ${formatCount(timestamps.length)} points from ${formatDateTime(firstTime, { utc })} to ${formatDateTime(lastTime, { utc })}.${markText} Use the arrow keys to read values, or show it as a table.`}
          onKeyDown={onKeyDown}
          onFocus={() => {
            setFocused(true);
            if (!hover) moveCursor(timestamps.length - 1);
          }}
          onBlur={() => {
            setFocused(false);
            moveCursor(null);
          }}
        >
          {endLabels.map((label) => (
            <span key={label.id} className={styles.endLabel} style={{ top: label.top }} aria-hidden="true">
              {label.label}
            </span>
          ))}
          {hover && hoverTime !== undefined && (
            <div
              className={styles.tooltip}
              style={{ left: hover.left }}
              data-flip={hover.flip || undefined}
              // Read out while navigating with the keyboard, silent under a moving pointer.
              aria-live={focused ? 'polite' : 'off'}
            >
              {recordedAt(allSeries, hover.index) ? (
                <>
                  <div className={styles.tooltipTime}>
                    {formatDateTime(hoverTime, { utc })}
                    {utc && ' UTC'}
                  </div>
                  {marksAt(plottedMarks, timestamps, hover.index).map((mark) => (
                    <div key={`${mark.at}:${mark.label}`} className={styles.tooltipLabel} data-mark="">
                      {formatTime(mark.at, { utc })} {mark.label}
                    </div>
                  ))}
                  {series.map((entry, index) =>
                    hidden.has(entry.id) ? null : (
                      <div key={entry.id} className={styles.tooltipRow}>
                        <span className={styles.key} style={{ background: colors[index] }} />
                        {/* The value leads; the reader already knows which series. */}
                        <span className={styles.tooltipValue}>{formatValue(entry.values[hover.index])}</span>
                        <span className={styles.tooltipLabel}>{entry.label}</span>
                      </div>
                    ),
                  )}
                </>
              ) : (
                // The time the pen is lifted at was never sampled: the hole is what is read out.
                <div className={styles.tooltipTime} data-hole="">
                  {holeText(timestamps, allSeries, hover.index)}
                </div>
              )}
            </div>
          )}
        </div>
      )}
    </figure>
  );
}
