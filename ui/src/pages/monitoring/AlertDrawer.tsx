/**
 * One alert, in full: what fired, what it measured, and what can be done
 * about it — next to the series it was measured on, around the time it fired.
 *
 * The chart is only drawn when the rule is actually about a measurement. A
 * `config_changed` rule has no series and a rule whose metric is a glob
 * stands for several, so the alert's own instance decides; where neither
 * gives one series, the drawer says so instead of drawing something plausible.
 */

import type { UseQueryResult } from '@tanstack/react-query';
import { Check, CircleCheck, Clock, ChevronDown } from 'lucide-react';
import { useState, type ReactNode } from 'react';
import { Link } from 'react-router';
import { useRpc } from '@/api/hooks';
import type { RpcError } from '@/api/errors';
import type { Alert, AlertRule, ChannelRow } from '@/api/types/monitor';
import { AUTHOR_MAX, NOTE_MAX } from '@/app/LocalAlerts';
import { Badge } from '@/design/Badge';
import { Button } from '@/design/Button';
import { Drawer } from '@/design/Drawer';
import { DropdownMenu } from '@/design/DropdownMenu';
import { ErrorState } from '@/design/ErrorState';
import { Field } from '@/design/Field';
import { Input } from '@/design/Input';
import { KeyValue, type KeyValueItem } from '@/design/KeyValue';
import { Skeleton } from '@/design/Skeleton';
import { LabPill, StatusPill } from '@/design/StatusPill';
import { Textarea } from '@/design/Textarea';
import { formatCount, plural } from '@/lib/format';
import { formatDateTime, formatTimeOrDate } from '@/lib/time';
import { useAuthor } from '@/pages/ops/author';
import { AlertStateCell, useAlertActions } from './Alerts';
import { useChannels } from './data';
import { MetricChart } from './MetricChart';
import styles from './Monitoring.module.css';
import { RefusedKeyNote } from './RefusedKeyNote';
import { stepFor } from './series';
import { ALERT_KEPT_DAYS, conditionMetric, conditionText, metricFormat, metricLabel, severityLabel, severityTone } from './vocab';

const BEFORE_MS = 15 * 60_000;
const AFTER_MS = 15 * 60_000;

const SNOOZE_CHOICES: readonly { label: string; minutes: number }[] = [
  { label: 'For 1 hour', minutes: 60 },
  { label: 'For 4 hours', minutes: 240 },
  { label: 'For a day', minutes: 1_440 },
];

export interface AlertDrawerProps {
  /** Undefined while an alert opened by its address is being read, and when it could not be. */
  alert: Alert | undefined;
  /** When `alert` was read. */
  readAt?: number;
  /** Why it could not be read, or not read again. */
  error?: RpcError | null;
  onRetry?: () => void;
  onClose: () => void;
}

export function AlertDrawer({ alert, readAt, error, onRetry, onClose }: AlertDrawerProps) {
  const [note, setNote] = useState('');
  const [author, setAuthor] = useAuthor();
  const actions = useAlertActions();
  const openStill = alert !== undefined && alert.state !== 'resolved';

  return (
    <Drawer
      open
      size="lg"
      onClose={onClose}
      title={alert?.title ?? 'Alert'}
      description={
        alert && (
          <span className={styles.cell}>
            <Badge tone={severityTone(alert.severity)}>{severityLabel(alert.severity)}</Badge>
            {alert.rule_name}
          </span>
        )
      }
      footer={
        openStill ? (
          <>
            <DropdownMenu
              aria-label="Snooze this alert"
              placement="top-start"
              items={
                alert.snoozed_until
                  ? [{ label: 'Cancel the snooze', onSelect: () => actions.snooze(alert, 0) }]
                  : SNOOZE_CHOICES.map((choice) => ({
                      label: choice.label,
                      onSelect: () => actions.snooze(alert, choice.minutes),
                    }))
              }
              trigger={
                <Button icon={Clock} trailingIcon={ChevronDown}>
                  Snooze
                </Button>
              }
            />
            {alert.state !== 'acknowledged' && (
              <Button
                icon={Check}
                loading={actions.pending}
                onClick={() => actions.acknowledge(alert, note.trim() || undefined, author)}
              >
                Acknowledge
              </Button>
            )}
            <Button
              variant="primary"
              icon={CircleCheck}
              loading={actions.pending}
              onClick={() => void actions.resolve(alert, note.trim() || undefined)}
            >
              Resolve…
            </Button>
          </>
        ) : undefined
      }
    >
      <div className={styles.facts}>
        {/* What was read before the failure stays, with the time it is from:
            "Firing" may be over by now, or in somebody's hands. */}
        {alert && error && (
          <ErrorState
            size="compact"
            title={`The alert could not be read again. It is shown as it was at ${formatTimeOrDate(readAt)}`}
            error={error}
            onRetry={onRetry}
          />
        )}
        {alert ? (
          <Facts
            alert={alert}
            onTop={
              alert.state === 'acknowledged' && (
                <Button size="sm" loading={actions.pending} onClick={() => actions.acknowledge(alert, note.trim() || undefined, author)}>
                  Put mine on top
                </Button>
              )
            }
          />
        ) : error?.code === 'not_found' ? (
          <ErrorState
            size="compact"
            title="This alert is not kept any more"
            error={`A resolved alert is kept for ${ALERT_KEPT_DAYS} days. If it is newer than that, the link is not whole.`}
          />
        ) : error ? (
          <ErrorState size="compact" title="The alert could not be read" error={error} onRetry={onRetry} />
        ) : (
          <Skeleton shape="block" height={240} />
        )}

        {openStill && (
          <>
            <Field label="Note" hint="Kept with the alert when you acknowledge or resolve it.">
              <Textarea
                rows={2}
                aria-label="Note"
                placeholder="What you found"
                value={note}
                maxLength={NOTE_MAX}
                onChange={(event) => setNote(event.target.value)}
              />
            </Field>
            <Field label="Your name" hint="Says who has it once you acknowledge it. Remembered on this screen.">
              <Input size="sm" value={author} maxLength={AUTHOR_MAX} onChange={(event) => setAuthor(event.target.value)} />
            </Field>
          </>
        )}
      </div>
    </Drawer>
  );
}

/** What is known of the alert, and the series it was measured on. */
function Facts({ alert, onTop }: { alert: Alert; /** Beside whose acknowledgement stands. */ onTop: ReactNode }) {
  const rules = useRpc<AlertRule[]>('alerts.rules.list', undefined, {
    invalidateOn: ['monitor.status_changed'],
  });
  const channels = useChannels();
  const rule = rules.data?.find((entry) => entry.id === alert.rule_id);

  const instance = alert.instance ?? '';
  const chartMetric = rule ? conditionMetric(rule.condition) : null;
  const globbed =
    rule?.condition.type === 'threshold' || rule?.condition.type === 'no_data'
      ? /[*?]/.test(rule.condition.metric)
      : false;

  const since = alert.started_at - BEFORE_MS;
  const [openedAt] = useState(Date.now);
  const until = (alert.resolved_at ?? openedAt) + AFTER_MS;

  const facts: KeyValueItem[] = [
    { label: 'Severity', value: <StatusPill tone={severityTone(alert.severity)}>{severityLabel(alert.severity)}</StatusPill> },
    { label: 'State', value: <AlertStateCell alert={alert} /> },
    {
      label: 'Device',
      value: alert.device_id ? (
        <span className={styles.cell}>
          <Link dir="auto" to={`/monitoring/health?device=${encodeURIComponent(alert.device_id)}`}>
            {alert.device}
          </Link>
          {alert.lab && <LabPill />}
        </span>
      ) : (
        'Not about one device'
      ),
    },
    ...(alert.instance ? [{ label: 'Where', value: alert.instance, mono: true }] : []),
    { label: 'Rule', value: alert.rule_name },
    ...(rule ? [{ label: 'Fires when', value: conditionText(rule.condition) }] : []),
    {
      label: 'Measured',
      value:
        alert.value == null
          ? alert.rule_id
            ? 'Nothing was measured: this rule is about a state, not a number.'
            : 'Whatever raised this recorded no number with it.'
          : metricFormat(chartMetric ?? '')(alert.value),
    },
    { label: 'Raised', value: formatDateTime(alert.started_at) },
    { label: 'Last seen', value: formatDateTime(alert.last_seen_at) },
    { label: 'Seen', value: alert.count === 1 ? 'Once' : `${formatCount(alert.count)} times` },
    ...(alert.screens.length > 0 ? [{ label: 'Rang on', value: rangOn(alert.screens, channels) }] : []),
    ...(alert.acked_at
      ? [
          {
            label: 'Acknowledged',
            value: (
              <span className={styles.ackedBy}>
                <span dir="auto">
                  {formatDateTime(alert.acked_at)}
                  {alert.acked_by ? ` by ${alert.acked_by}` : ''}
                  {alert.ack_note ? ` — ${alert.ack_note}` : ''}
                </span>
                {onTop}
              </span>
            ),
          },
        ]
      : []),
    ...(alert.snoozed_until
      ? [{ label: 'Snoozed until', value: formatDateTime(alert.snoozed_until) }]
      : []),
    ...(alert.resolved_at ? [{ label: 'Resolved', value: formatDateTime(alert.resolved_at) }] : []),
  ];

  return (
    <>
      <p className={styles.hint}>{alert.detail}</p>
      <RefusedKeyNote deviceId={alert.device_id} where={alert.instance} />

      <KeyValue items={facts} />

      {chartMetric ? (
        <MetricChart
          title={`${metricLabel(chartMetric)} around the alert`}
          subtitle={`${alert.device ?? 'the device'}${instance ? ` · ${instance}` : ''}, from a quarter of an hour before it fired`}
          lines={[{ device_id: alert.device_id ?? '', metric: chartMetric, instance }]}
          since={since}
          until={until}
          step_s={stepFor(until - since)}
          height={180}
        />
      ) : (
        <p className={styles.hint}>
          {!alert.rule_id
            ? 'No monitoring rule raised this, so there is no series behind it.'
            : !rules.data
              ? rules.isError
                ? 'The rules could not be read, so what this one watches is not known.'
                : 'Reading the rule…'
              : !rule
                ? 'The rule behind this alert has been deleted, so there is no way to know what it watched.'
                : globbed
                  ? `This rule watches every metric matching ${rule.condition.type === 'threshold' || rule.condition.type === 'no_data' ? rule.condition.metric : ''}, and the alert records where it fired but not which of them: there is no one series to draw.`
                  : 'This rule is about a state rather than a measurement, so there is no series to draw.'}
        </p>
      )}
    </>
  );
}

/**
 * The screen channels its notice went to, by name. One deleted since stays in
 * the alert's list, and is said to be gone rather than left out.
 */
function rangOn(ids: readonly string[], channels: UseQueryResult<ChannelRow[], RpcError>): string {
  if (!channels.data) {
    const count = plural(ids.length, 'screen channel');
    return channels.isError ? `${count}, whose ${ids.length === 1 ? 'name' : 'names'} could not be read` : count;
  }
  const names = ids.flatMap((id) => channels.data.find((channel) => channel.id === id)?.name ?? []);
  const gone = ids.length - names.length;
  if (gone > 0) names.push(gone === 1 ? 'a deleted channel' : `${formatCount(gone)} deleted channels`);
  return names.join(', ');
}
