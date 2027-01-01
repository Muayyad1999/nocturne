/**
 * The figures of one end of a link, as the page shows them.
 *
 * A figure that is not there says why, because the reasons ask for different
 * things: a stack without it (nothing to do), no peer registered (the link is
 * down), a read that failed or has not happened. And where an end cannot be
 * read at all, the other end often reports what it is told of it: that is
 * shown under the name of the end that said it.
 */

import type { EndStatus } from '@/api/types/radio';
import { formatDuration, formatPercent, formatRate } from '@/lib/format';
import { channelOf, channelText, dbm, decibels, doesNotExist, megahertz, stackText, type Figure } from './words';

export interface EndFigure {
  label: string;
  /** One reading, or one for each direction. Absent: `why` says what is in its place. */
  value?: string | readonly string[];
  /** What else is known of the figure: its chains, who reported it. */
  note?: string;
  why?: string;
}

/** Why an end has no figure from its own peer row. What went wrong with a read is said once, above the figures. */
function whyAbsent(figure: Figure, { radio, peer, not_available }: EndStatus): string {
  if (radio && doesNotExist(figure, not_available)) return `No such figure on ${stackText(radio)}`;
  if (radio && !peer && radio.peers === 0) return 'No peer is registered';
  return 'Not read';
}

function kilometres(metres: number): string {
  return metres < 1000 ? `${metres}\u00a0m` : `${Math.round(metres / 100) / 10}\u00a0km`;
}

/** `-61,-62` as the device prints it, with the minus sign every other figure here has. */
function chains(text: string): string {
  return text.split(',').map((entry) => entry.trim().replace('-', '\u2212')).join(', ');
}

/** Both directions of a figure, a line each, where either is known. */
function bothWays(
  sending: number | null | undefined,
  receiving: number | null | undefined,
  format: (value: number) => string,
): readonly string[] | undefined {
  const lines = [
    sending == null ? null : `${format(sending)} sending`,
    receiving == null ? null : `${format(receiving)} receiving`,
  ].filter((line) => line !== null);
  return lines.length === 0 ? undefined : lines;
}

/** The figures of `status`, the end `other` is linked to. `otherName` is what this page calls it. */
export function figuresOf(status: EndStatus, other: EndStatus, otherName: string): EndFigure[] {
  const { radio, peer } = status;
  const told = other.peer;
  const reported = `as ${otherName} reports it`;

  const signal: EndFigure =
    peer?.signal_dbm != null
      ? {
          label: 'Signal it receives',
          value: dbm(peer.signal_dbm),
          note: peer.signal_chains ? `per chain ${chains(peer.signal_chains)}` : undefined,
        }
      : told?.remote_signal_dbm != null
        ? { label: 'Signal it receives', value: dbm(told.remote_signal_dbm), note: reported }
        : { label: 'Signal it receives', why: whyAbsent('signal', status) };
  // Nobody can ask it anything: all there is to say of it is what it told the other end.
  const { manageable } = status.end;
  if (manageable === 'not_in_inventory' || (manageable === 'read_only' && !radio && !peer)) return signal.value === undefined ? [] : [signal];

  const floor = radio?.noise_floor_dbm ?? peer?.noise_floor_dbm;
  const quality =
    peer?.quality_kind === 'per'
      ? { label: 'Packet error rate', value: bothWays(peer.tx_quality_pct, peer.rx_quality_pct, (value) => formatPercent(value)) }
      : { label: 'Quality', value: bothWays(peer?.tx_quality_pct, peer?.rx_quality_pct, (value) => formatPercent(value)) };
  const rates = bothWays(peer?.tx_rate_bps, peer?.rx_rate_bps, formatRate);
  const channel = channelOf(radio);

  return [
    signal,
    peer?.snr_db != null
      ? { label: 'Signal-to-noise', value: decibels(peer.snr_db) }
      : { label: 'Signal-to-noise', why: whyAbsent('snr', status) },
    quality.value ? quality : { label: quality.label, why: whyAbsent('quality', status) },
    rates ? { label: 'Rate in use', value: rates } : { label: 'Rate in use', why: whyAbsent('rates', status) },
    channel
      ? {
          label: 'Channel',
          value: channelText(channel),
          // The number the device's own configuration shows.
          note: channel.offset_mhz === 0 ? undefined : `control ${megahertz(channel.control_mhz)}`,
        }
      : radio?.frequency_mhz != null
        ? {
            label: 'Channel',
            value: megahertz(radio.frequency_mhz),
            note: radio.role === 'slave' ? 'a slave has no width of its own' : 'its width was not read',
          }
        : { label: 'Channel', why: 'Not read' },
    floor != null
      ? { label: 'Noise floor', value: dbm(floor) }
      : { label: 'Noise floor', why: whyAbsent('noise', status) },
    peer?.uptime_s != null
      ? { label: 'Registered for', value: formatDuration(peer.uptime_s * 1000) }
      : { label: 'Registered for', why: whyAbsent('uptime', status) },
    // Not every protocol measures it and nothing here rests on it: shown where it is.
    ...(peer?.distance_m != null ? [{ label: 'Distance', value: kilometres(peer.distance_m) }] : []),
  ];
}
