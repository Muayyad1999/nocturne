/**
 * The words and units the monitoring screen uses, in one place.
 *
 * Monitoring speaks in metric names (`if.in_bps`), condition tags
 * (`rtt_baseline`) and severities. None of those belong on screen as they
 * are, and each needs the right formatter: a rate is not a percentage and a
 * missing value is not a zero (`lib/format` renders that as a dash).
 */

import type { ChannelKind, ChannelRow, Condition, ScreenSound, Severity, Weekday } from '@/api/types/monitor';
import type { StatusTone, Tone } from '@/design/tone';
import {
  formatCount,
  formatDuration,
  formatNumber,
  formatPercent,
  formatRate,
  plural,
  type Numeric,
} from '@/lib/format';
import { formatDateTime } from '@/lib/time';

// ------------------------------------------------------------------ metrics

interface MetricInfo {
  label: string;
  /** How a value of this metric reads. */
  format: (value: Numeric) => string;
  /** A fixed upper bound for a chart's y-axis, where the metric has one. */
  max?: number;
  /** What the instance of this metric is, for a column heading. */
  instance?: string;
  /**
   * For a quantity of which zero says nothing (a frequency, a level in dBm):
   * the axis follows the data, with this much room on either side. Drawn
   * from zero, a move from 5745 to 5795 MHz is a flat line.
   */
  room?: number;
}

const MILLISECONDS = (value: Numeric) =>
  value == null || !Number.isFinite(value) ? formatNumber(value) : `${formatNumber(value, { digits: 2 })} ms`;

/**
 * A per-second count. Errors are usually none at all and occasionally a
 * trickle, so a tenth is too coarse for an axis that spans a tenth: under one
 * a second decimal is kept, and a clean zero stays a clean zero.
 */
const PER_SECOND = (value: Numeric) => {
  if (value == null || !Number.isFinite(value)) return formatNumber(value);
  if (value === 0) return '0/s';
  const digits = Math.abs(value) < 1 ? 2 : 1;
  return `${formatNumber(value, { digits })}/s`;
};

/**
 * A state, not a number: only 1 and 0 have a name. An axis tick in between
 * (uPlot splits 0…1 into quarters) is left blank rather than labelled "Down"
 * four times over.
 */
const UP_DOWN = (value: Numeric) => {
  if (value == null || !Number.isFinite(value)) return formatNumber(value);
  if (value === 1) return 'Up';
  if (value === 0) return 'Down';
  return '';
};

/**
 * A figure read off a radio, in its unit. Without a thousands separator: a
 * channel is written 5745. The tenth is for what a chart averages over a
 * bucket; a radio itself prints whole numbers.
 */
const inUnit = (unit: string) => (value: Numeric) => {
  if (value == null || !Number.isFinite(value)) return formatNumber(value);
  const digits = Math.abs(value - Math.round(value)) < 0.05 ? 0 : 1;
  return `${formatNumber(value, { digits }).replace(/\s/g, '')}\u00a0${unit}`;
};

const METRICS: Record<string, MetricInfo> = {
  'icmp.rtt_ms': { label: 'Round-trip time', format: MILLISECONDS },
  'icmp.loss_pct': { label: 'Packet loss', format: (value) => formatPercent(value), max: 100 },
  up: { label: 'Reachable', format: UP_DOWN, max: 1 },
  uptime_s: {
    label: 'Uptime',
    format: (value) => (value == null ? formatDuration(value) : formatDuration(value * 1000)),
  },
  'cpu.pct': { label: 'CPU', format: (value) => formatPercent(value), max: 100 },
  'mem.pct': { label: 'Memory', format: (value) => formatPercent(value), max: 100 },
  'temp.c': {
    label: 'Temperature',
    format: (value) =>
      value == null || !Number.isFinite(value) ? formatNumber(value) : `${formatNumber(value, { digits: 1 })} °C`,
    instance: 'Sensor',
  },
  'if.in_bps': { label: 'Traffic in', format: formatRate, instance: 'Interface' },
  'if.out_bps': { label: 'Traffic out', format: formatRate, instance: 'Interface' },
  'if.util_pct': { label: 'Utilisation', format: (value) => formatPercent(value), max: 100, instance: 'Interface' },
  'if.in_err_ps': { label: 'Errors in', format: PER_SECOND, instance: 'Interface' },
  'if.out_err_ps': { label: 'Errors out', format: PER_SECOND, instance: 'Interface' },
  'if.in_disc_ps': { label: 'Discards in', format: PER_SECOND, instance: 'Interface' },
  'if.out_disc_ps': { label: 'Discards out', format: PER_SECOND, instance: 'Interface' },
  'if.oper': { label: 'Line protocol', format: UP_DOWN, max: 1, instance: 'Interface' },
  'radio.freq_mhz': { label: 'Frequency', format: inUnit('MHz'), instance: 'Radio', room: 10 },
  'radio.width_mhz': { label: 'Channel width', format: inUnit('MHz'), instance: 'Radio' },
  'radio.noise_dbm': { label: 'Noise floor', format: inUnit('dBm'), instance: 'Radio', room: 3 },
  'radio.peers': { label: 'Registered peers', format: formatCount, instance: 'Radio' },
  'radio.clock_ms': { label: 'Lab time at the sample', format: (value) => formatDateTime(value), instance: 'Radio' },
  'radio.signal_dbm': { label: 'Signal', format: inUnit('dBm'), instance: 'Radio and peer', room: 3 },
  'radio.remote_signal_dbm': { label: 'Signal at the peer', format: inUnit('dBm'), instance: 'Radio and peer', room: 3 },
  'radio.snr_db': { label: 'Signal-to-noise', format: inUnit('dB'), instance: 'Radio and peer' },
  'radio.quality_tx_pct': { label: 'Quality sending', format: (value) => formatPercent(value), max: 100, instance: 'Radio and peer' },
  'radio.quality_rx_pct': { label: 'Quality receiving', format: (value) => formatPercent(value), max: 100, instance: 'Radio and peer' },
  'radio.per_pct': { label: 'Packet error rate', format: (value) => formatPercent(value), instance: 'Radio and peer' },
  'radio.tx_rate_bps': { label: 'Rate sending', format: formatRate, instance: 'Radio and peer' },
  'radio.rx_rate_bps': { label: 'Rate receiving', format: formatRate, instance: 'Radio and peer' },
  'radio.retry_pct': { label: 'Retries', format: (value) => formatPercent(value), instance: 'Radio and peer' },
  'radio.peer_uptime_s': {
    label: 'Registered for',
    format: (value) => (value == null ? formatDuration(value) : formatDuration(value * 1000)),
    instance: 'Radio and peer',
  },
};

/** What a metric is called on screen. An unknown metric keeps its own name. */
export function metricLabel(metric: string): string {
  return METRICS[metric]?.label ?? metric;
}

/** How a value of this metric is written, missing values included. */
export function metricFormat(metric: string): (value: Numeric) => string {
  return METRICS[metric]?.format ?? formatCount;
}

/** A fixed top for the y-axis where the metric has one (a percentage, a state). */
export function metricMax(metric: string): number | undefined {
  return METRICS[metric]?.max;
}

/** Room to leave around the data where zero is no reference; `undefined`: the axis starts at zero. */
export function metricRoom(metric: string): number | undefined {
  return METRICS[metric]?.room;
}

/** What this metric's instance is, when it has one. */
export function instanceLabel(metric: string): string {
  return METRICS[metric]?.instance ?? 'Instance';
}

/** A metric and its instance as one name: "Traffic in · Gi1/0/1". */
export function seriesLabel(metric: string, instance: string): string {
  // A radio's peer is written `<interface>|<mac>` in the store.
  const where = metric.startsWith('radio.') ? instance.replace('|', ' to ') : instance;
  return where ? `${metricLabel(metric)} · ${where}` : metricLabel(metric);
}

// --------------------------------------------------------------- severities

export const SEVERITIES: readonly Severity[] = ['critical', 'high', 'medium', 'low', 'info'];

const SEVERITY_LABEL: Record<Severity, string> = {
  critical: 'Critical',
  high: 'High',
  medium: 'Medium',
  low: 'Low',
  info: 'Info',
};

/**
 * Colour carries the level, the word carries the meaning: the two most
 * serious levels are told apart by their label, never by hue alone.
 */
const SEVERITY_TONE: Record<Severity, StatusTone> = {
  critical: 'crit',
  high: 'crit',
  medium: 'warn',
  low: 'info',
  info: 'info',
};

export function severityLabel(severity: Severity): string {
  return SEVERITY_LABEL[severity] ?? severity;
}

export function severityTone(severity: Severity): StatusTone {
  return SEVERITY_TONE[severity] ?? 'info';
}

/** Highest first, as the lists are ordered. */
export function severityRank(severity: Severity): number {
  const rank = SEVERITIES.indexOf(severity);
  return rank === -1 ? SEVERITIES.length : rank;
}

/**
 * The worst severity in `alerts.summary`'s own count, or `null` when nothing
 * is open. Taken from the backend's answer rather than from counting rows, so
 * the tile and the list can never disagree.
 */
export function worstOpenSeverity(bySeverity: Record<string, number> | undefined): Severity | null {
  const open = SEVERITIES.filter((severity) => (bySeverity?.[severity] ?? 0) > 0);
  return worstSeverity(open);
}

/** The worst of the severities given, or `null` when there are none. */
export function worstSeverity(severities: readonly Severity[]): Severity | null {
  let worst: Severity | null = null;
  for (const severity of severities) {
    if (worst === null || severityRank(severity) < severityRank(worst)) worst = severity;
  }
  return worst;
}

/**
 * As long as the engine keeps an alert once it has resolved. No method says
 * it, so a test holds this to the engine's own `ALERT_HISTORY_DAYS`.
 */
export const ALERT_KEPT_DAYS = 90;

// ---------------------------------------------------------------- channels

/** What a kind of channel is called, and the line under the editor's title. */
const CHANNEL_KIND: Record<ChannelKind, { label: string; help: string }> = {
  webhook: { label: 'Webhook', help: 'A JSON POST of the alert itself.' },
  slack: { label: 'Slack', help: 'An incoming webhook URL from a Slack app.' },
  teams: { label: 'Microsoft Teams', help: 'An incoming webhook URL from a Teams connector.' },
  discord: { label: 'Discord', help: 'A channel webhook URL from Discord.' },
  email: { label: 'E-mail', help: 'SMTP submission, with STARTTLS where the server offers it.' },
  screen: {
    label: 'Screens',
    help: 'A sound, a line across the top and a system notification, wherever Nocturne is open.',
  },
};

/** Every kind, as the editor offers them. */
export const CHANNEL_KINDS = Object.keys(CHANNEL_KIND) as ChannelKind[];

export function channelKindLabel(kind: ChannelKind): string {
  return CHANNEL_KIND[kind]?.label ?? kind;
}

export function channelKindHelp(kind: ChannelKind): string | undefined {
  return CHANNEL_KIND[kind]?.help;
}

/** Why the built-in channel has no Delete, where its badge is pointed at. */
export const BUILTIN_CHANNEL_HELP = 'Shipped with Nocturne: it can be changed, renamed or switched off, but not deleted';

/**
 * Whether the channel has the secret it needs. A screen channel sends nothing
 * and has none; an e-mail channel needs a password only to log in with.
 */
export function channelSecret(channel: Pick<ChannelRow, 'kind' | 'has_secret' | 'email'>): 'set' | 'missing' | 'not_needed' {
  if (channel.kind === 'screen') return 'not_needed';
  if (channel.has_secret) return 'set';
  return channel.kind === 'email' && !channel.email?.username ? 'not_needed' : 'missing';
}

/** The same words as Settings → This screen. */
const SCREEN_SOUND: Record<ScreenSound, string> = {
  siren: 'Siren',
  alarm: 'Alarm',
  double: 'Double beep',
  chime: 'Chime',
  none: 'None',
};

/** Every sound a screen makes, the most urgent first and silence last. */
export const SCREEN_SOUNDS = Object.keys(SCREEN_SOUND) as ScreenSound[];

export function soundLabel(sound: ScreenSound): string {
  return SCREEN_SOUND[sound] ?? sound;
}

const WEEKDAY: Record<Weekday, string> = {
  mon: 'Monday',
  tue: 'Tuesday',
  wed: 'Wednesday',
  thu: 'Thursday',
  fri: 'Friday',
  sat: 'Saturday',
  sun: 'Sunday',
};

/** The week in the order the engine keeps it. */
export const WEEKDAYS = Object.keys(WEEKDAY) as Weekday[];

export function weekdayLabel(day: Weekday): string {
  return WEEKDAY[day];
}

// --------------------------------------------------------------- conditions

export const CONDITION_KINDS = [
  'device_down',
  'interface_down',
  'threshold',
  'no_data',
  'config_changed',
  'rtt_baseline',
] as const;

export type ConditionKind = (typeof CONDITION_KINDS)[number];

const CONDITION_NAME: Record<ConditionKind, string> = {
  device_down: 'Device down',
  interface_down: 'Interface down',
  threshold: 'Metric threshold',
  no_data: 'No data',
  config_changed: 'Configuration changed',
  rtt_baseline: 'Round-trip time above its baseline',
};

export function conditionName(kind: ConditionKind): string {
  return CONDITION_NAME[kind];
}

const SELECTOR_TEXT: Record<string, string> = {
  uplinks: 'an interface with a neighbour',
  described: 'a described interface',
  all: 'any interface',
};

/** A sentence that says what the rule watches for, with its numbers in it. */
export function conditionText(condition: Condition): string {
  switch (condition.type) {
    case 'device_down':
      return 'The device stops answering.';
    case 'interface_down': {
      const which = SELECTOR_TEXT[condition.only] ?? 'any interface';
      return `${which[0]?.toUpperCase()}${which.slice(1)} is administratively up while its line protocol is down.`;
    }
    case 'threshold': {
      const format = metricFormat(condition.metric);
      const where = condition.instance ? ` on ${condition.instance}` : '';
      const clear = condition.clear_value == null ? '' : `, clearing at ${format(condition.clear_value)}`;
      return `${metricLabel(condition.metric)}${where} goes ${condition.op === 'gt' ? 'above' : 'below'} ${format(condition.value)}${clear}.`;
    }
    case 'no_data':
      return `Nothing has been recorded for ${metricLabel(condition.metric)} in ${formatDuration(condition.for_s * 1000)}.`;
    case 'config_changed':
      return 'The configuration of a device in scope changed.';
    case 'rtt_baseline':
      return `Round-trip time is more than ${formatCount(condition.multiple)}× its median over the last ${formatDuration(condition.window_s * 1000)}.`;
    case 'check_state': {
      const which =
        condition.check && condition.check !== '*'
          ? `The service check “${condition.check}”`
          : 'A service check';
      const kinds = condition.kinds.length ? ` (${condition.kinds.join(', ')})` : '';
      // `cannot_run` is worded as what it is — monitoring that cannot tell —
      // because calling it a failure is exactly what the backend refuses to
      // do.
      const what =
        condition.state === 'cannot_run'
          ? 'cannot run, so nothing is known about what it watches'
          : condition.state === 'warning'
            ? 'answers with a warning, such as a certificate about to expire'
            : 'finds the service it watches not answering';
      return `${which}${kinds} ${what}.`;
    }
  }
}

/**
 * The series a rule's alert should be charted against. `null` where the
 * condition is not about a measurement (nothing is drawn rather than
 * something plausible), and `null` too for a metric glob, which stands for
 * several series at once: the alert's own instance says which one it was.
 */
export function conditionMetric(condition: Condition): string | null {
  switch (condition.type) {
    case 'device_down':
      return 'up';
    case 'interface_down':
      return 'if.oper';
    case 'threshold':
    case 'no_data':
      return /[*?]/.test(condition.metric) ? null : condition.metric;
    case 'rtt_baseline':
      return 'icmp.rtt_ms';
    case 'check_state':
      // A check alert's instance is the check's *name*, while its series is
      // keyed by the check's id, so the chart cannot be resolved from the
      // condition alone: nothing is drawn rather than the wrong series.
      return null;
    case 'config_changed':
      return null;
  }
}

// ------------------------------------------------------------------- scopes

/**
 * "Every device" or the facets a scope names, as one short phrase.
 *
 * `labs` is who decides about devices in labs. A rule judges them only when
 * its scope says so, and one that does not says that here, or a dead device of
 * the demo network is waited on for ever. A maintenance window covers them
 * whatever its scope says (`scope::matches`, `lab_gate`).
 */
export function scopeText(
  scope: {
    sites: string[];
    roles: string[];
    tags: string[];
    device_ids: string[];
    include_lab: boolean;
  },
  labs: 'the scope' | 'always' = 'the scope',
): string {
  const parts: string[] = [];
  if (scope.sites.length) parts.push(`sites ${scope.sites.join(', ')}`);
  if (scope.roles.length) parts.push(`roles ${scope.roles.join(', ')}`);
  if (scope.tags.length) parts.push(`tags ${scope.tags.join(', ')}`);
  if (scope.device_ids.length) parts.push(`${formatCount(scope.device_ids.length)} named devices`);
  const where = parts.length === 0 ? 'Every device' : parts.join(', ').replace(/^./, (first) => first.toUpperCase());
  if (labs === 'always') return where;
  if (scope.include_lab) return `${where}, lab included`;
  return parts.length === 0 ? 'Every device but those in labs' : `${where}, but none in a lab`;
}

// ----------------------------------------------------------- device status

export type DeviceStatus = 'up' | 'down' | 'unknown' | 'unmonitored';

interface StatusInfo {
  label: string;
  tone: StatusTone;
  /** Why the row reads the way it does, for the cell's tooltip. */
  help: string;
}

export const DEVICE_STATUS: Record<DeviceStatus, StatusInfo> = {
  up: { label: 'Up', tone: 'ok', help: 'The last poll was answered.' },
  down: { label: 'Down', tone: 'crit', help: 'Several polls in a row went unanswered.' },
  unknown: {
    label: 'Unknown',
    tone: 'idle',
    help: 'Monitoring is on for this device, but it has not been polled yet, or this computer could not ask it.',
  },
  unmonitored: {
    label: 'Not monitored',
    tone: 'idle',
    help: 'Monitoring is switched off for this device, so nothing is known about it.',
  },
};

/**
 * Four different things, and they must not look alike: polled and answering,
 * polled and silent, monitored without a verdict (not yet polled, or this
 * computer could not ask it), and not monitored at all.
 */
export function deviceStatus(device: {
  monitor: { enabled: boolean };
  state: { reachable?: boolean | null; last_checked?: number | null };
}): DeviceStatus {
  if (!device.monitor.enabled) return 'unmonitored';
  if (device.state.last_checked == null || device.state.reachable == null) return 'unknown';
  return device.state.reachable ? 'up' : 'down';
}

// ------------------------------------------------------------------- other

/** The tone of a count badge: quiet at zero, loud when it is a problem. */
export function countTone(count: number, tone: Tone): Tone {
  return count > 0 ? tone : 'neutral';
}

/** What a locked vault means for a notification channel, and how many notices it holds up. */
export function waitsForVault(channel: Pick<ChannelRow, 'held'>): string {
  const goesOut =
    channel.held > 0
      ? `${plural(channel.held, 'notice waits and goes out by itself', 'notices wait and go out by themselves')} then.`
      : 'What there is to say goes out by itself then.';
  return `Nothing is sent to this channel until somebody enters the master password: its address or password is in the vault. ${goesOut}`;
}
