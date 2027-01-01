/**
 * Monitoring switched off for the whole installation
 * (`docs/dev/spec-local-alerts.md`, "Monitoring switched off"). Nobody looks,
 * so an empty list is not good news and a full one may be old: whatever shows
 * alerts says since when.
 */

import { useHasMethod, useRpc } from '@/api/hooks';
import type { AlertSummary } from '@/api/types/monitor';
import { formatDate, formatTime } from '@/lib/time';
import { useNow } from '@/lib/useNow';
import { onThisClock } from './reach';

/** A poll that was under way when the switch was pressed still ends, and no event tells of it. */
const READ_AGAIN_MS = 60_000;

/** "Monitoring is switched off: nothing here has been looked at since 14:02", with the day when that is not today. */
export function monitoringOffWords({ last_look_at }: NonNullable<AlertSummary['monitoring_off']>, now = Date.now()): string {
  if (last_look_at === null) return 'Monitoring is switched off: nothing here is being looked at';
  const at = onThisClock(last_look_at);
  const day = formatDate(at);
  return `Monitoring is switched off: nothing here has been looked at since ${formatTime(at).slice(0, 5)}${day === formatDate(now) ? '' : ` on ${day}`}`;
}

function useMonitoringSwitch(): AlertSummary | undefined {
  const { data } = useRpc<AlertSummary>('alerts.summary', undefined, {
    enabled: useHasMethod('alerts.summary') === true,
    refetchInterval: READ_AGAIN_MS,
    // Not each change of an alert: this is asked on every page.
    invalidateOn: ['settings.changed'],
  });
  return data;
}

/** The sentence while monitoring is switched off; null while it is on, and while that is not known. */
export function useMonitoringOff(): string | null {
  const off = useMonitoringSwitch()?.monitoring_off;
  // Yesterday's "14:02" has to name its day from midnight on, and no answer changes then.
  const now = useNow(READ_AGAIN_MS);
  return off ? monitoringOffWords(off, now) : null;
}

/** When monitoring was last switched on again, in engine time; null while it is off, and where it never was. */
export function useMonitoringOnAgainAt(): number | null {
  return useMonitoringSwitch()?.monitoring_on_again_at ?? null;
}
