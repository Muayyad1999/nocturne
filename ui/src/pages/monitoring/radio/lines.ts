/**
 * Which recorded series belong to which end of a link, and what each line of
 * a chart is called.
 *
 * The first colour is the master and the second the slave, on every chart
 * and in the strip of the week. Where an end's own series is not there (it
 * is not in the inventory, or not read), the other end often records what it
 * is told of it: that line keeps the colour of the end it is about and says
 * who reported it.
 */

import type { MetricName, SeriesSummary } from '@/api/types/monitor';
import type { LinkDetail } from '@/api/types/radio';
import type { SeriesSlot } from '@/design/TimeSeriesChart';
import type { Names, Side } from './can';
import { plainMac } from './words';

export interface LinkLine {
  device_id: string;
  metric: string;
  instance: string;
  label: string;
  slot: SeriesSlot;
  /** The end this line is about, where it is the other one that recorded it. */
  reported?: Side;
}

export interface LinkChart {
  id: string;
  title: string;
  /** What a line of it is of: a figure of a link has a direction. */
  of?: string;
  metric: MetricName;
  lines: LinkLine[];
}

/** The series each end's device has recorded; `undefined`: not known yet, or no such device. */
export type Recorded = readonly [SeriesSummary[] | undefined, SeriesSummary[] | undefined];

const SLOT: readonly [SeriesSlot, SeriesSlot] = [1, 2];

/** The instance of a radio's own series: its interface, as the store has it. */
export function radioInstance(detail: LinkDetail, side: Side): string | null {
  const { end, radio } = detail.ends[side];
  return radio?.interface ?? end.interface ?? null;
}

/**
 * The series one end keeps of its peer. Its instance names the interface and
 * the peer's MAC, in whichever way the device writes a MAC, so it is looked
 * for and not built. A radio keeps the series of every peer it ever had.
 */
export function peerSeries(
  detail: LinkDetail,
  side: Side,
  recorded: Recorded,
  metric: MetricName,
): SeriesSummary | undefined {
  const own = radioInstance(detail, side);
  const mine = (recorded[side] ?? []).filter(
    (entry) => entry.metric === metric && (own === null || entry.instance.startsWith(`${own}|`)),
  );
  const far = detail.ends[side === 0 ? 1 : 0];
  const macs = new Set(
    [far.end.mac, far.radio?.mac, detail.ends[side].peer?.peer_mac].map(plainMac).filter(Boolean),
  );
  return mine.find((entry) => macs.has(plainMac(entry.instance.slice(entry.instance.lastIndexOf('|') + 1))));
}

interface Wanted {
  id: string;
  title: string;
  /** Which of a link's two directions a line is of, where a figure has one. */
  of?: string;
  /** What each end records of itself. */
  metric: MetricName;
  /** What the other end records of the same thing. */
  told?: MetricName;
}

const OF_PEERS: readonly Wanted[] = [
  { id: 'signal', title: 'Signal', of: 'as each end receives it', metric: 'radio.signal_dbm', told: 'radio.remote_signal_dbm' },
  { id: 'snr', title: 'Signal-to-noise', of: 'where it is received', metric: 'radio.snr_db' },
  { id: 'quality', title: 'Quality', of: 'of what each end sends', metric: 'radio.quality_tx_pct', told: 'radio.quality_rx_pct' },
  { id: 'per', title: 'Packet error rate', metric: 'radio.per_pct' },
  { id: 'rate', title: 'Rate in use', of: 'by the end that sends', metric: 'radio.tx_rate_bps', told: 'radio.rx_rate_bps' },
];

/** The charts of a link, each with the lines there is anything recorded for. */
export function linkCharts(detail: LinkDetail, names: Names, recorded: Recorded): LinkChart[] {
  const charts = OF_PEERS.map(({ id, title, of, metric, told }): LinkChart => {
    const lines = ([0, 1] as const).flatMap((side): LinkLine[] => {
      const other = side === 0 ? 1 : 0;
      const own = peerSeries(detail, side, recorded, metric);
      const ownDevice = detail.ends[side].end.device_id;
      if (own && ownDevice) {
        return [{ device_id: ownDevice, metric, instance: own.instance, label: names[side], slot: SLOT[side] }];
      }
      const report = told && peerSeries(detail, other, recorded, told);
      const otherDevice = detail.ends[other].end.device_id;
      if (told && report && otherDevice) {
        return [
          {
            device_id: otherDevice,
            metric: told,
            instance: report.instance,
            label: `${names[side]} (reported)`,
            slot: SLOT[side],
            reported: side,
          },
        ];
      }
      return [];
    });
    return { id, title, of, metric, lines };
  });

  // A slave is on the frequency of its master: two lines would lie on each
  // other, and only the one drawn last would be seen.
  const frequency = ([0, 1] as const).flatMap((side): LinkLine[] => {
    const instance = radioInstance(detail, side);
    const device = detail.ends[side].end.device_id;
    const held = (recorded[side] ?? []).some((entry) => entry.metric === 'radio.freq_mhz' && entry.instance === instance);
    return device && instance && held
      ? [{ device_id: device, metric: 'radio.freq_mhz', instance, label: names[side], slot: SLOT[side] }]
      : [];
  });
  const [on] = frequency;
  return [
    ...charts,
    {
      id: 'frequency',
      title: 'Frequency',
      of: on ? `of ${on.label}` : undefined,
      metric: 'radio.freq_mhz',
      lines: on ? [on] : [],
    },
  ];
}

/** Which ends have a line that the other end reported, not they themselves. */
export function reportedSides(charts: readonly LinkChart[]): Side[] {
  return ([0, 1] as const).filter((side) => charts.some(({ lines }) => lines.some((line) => line.reported === side)));
}
