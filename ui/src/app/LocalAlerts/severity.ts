/**
 * Severities as the screen needs them. Monitoring has its own vocabulary in
 * `pages/monitoring/vocab.ts`; the shell does not import a page, so the few
 * words and the order are repeated here, and the strings are the same.
 */

import type { Severity } from '@/api/types/monitor';
import type { StatusTone } from '@/design/tone';

/** Worst first. */
export const SEVERITIES: readonly Severity[] = ['critical', 'high', 'medium', 'low', 'info'];

const WORD: Record<Severity, string> = {
  critical: 'Critical',
  high: 'High',
  medium: 'Medium',
  low: 'Low',
  info: 'Info',
};

/** 0 for critical, 4 for info; an unknown value sorts after every known one. */
export function severityRank(severity: Severity): number {
  const rank = SEVERITIES.indexOf(severity);
  return rank === -1 ? SEVERITIES.length : rank;
}

/** Whether `severity` is `floor` or worse. */
export function atLeast(severity: Severity, floor: Severity): boolean {
  return severityRank(severity) <= severityRank(floor);
}

/** The severity as a word: Critical, High, Medium, Low, Info. */
export function severityWord(severity: Severity): string {
  return WORD[severity] ?? 'Unknown';
}

/** The worst of `severities`, or null when there are none. */
export function worstOf(severities: Iterable<Severity>): Severity | null {
  let worst: Severity | null = null;
  for (const severity of severities) {
    if (worst === null || severityRank(severity) < severityRank(worst)) worst = severity;
  }
  return worst;
}

/**
 * As Monitoring colours them: the two most serious levels share a hue and
 * are told apart by their word, never by colour alone.
 */
export function severityTone(severity: Severity): StatusTone {
  if (severity === 'critical' || severity === 'high') return 'crit';
  if (severity === 'medium') return 'warn';
  return 'info';
}
