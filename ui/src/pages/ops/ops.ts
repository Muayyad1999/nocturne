/**
 * The Operations screen's reasoning, with no React in it.
 *
 * This screen is the record of what happened, so it is the one place in the
 * interface where being wrong is worse than being empty. Four decisions
 * therefore live here, in plain functions with tests, rather than inside
 * components:
 *
 * 1. **`null` is not `0`.** Every section of a handover and every part of a
 *    report that comes from another feature is independently nullable, and the
 *    reason is in the sibling `unavailable` list. {@link readSection} returns
 *    two *different shapes* for "here is the data" and "there is no data and
 *    here is why", so a component cannot render the second as a zero by
 *    accident. {@link emptyMeaning} then separates the third case — the
 *    section was read, and nothing happened — from both.
 * 2. **One timeline, in the right order.** An incident's timeline comes from
 *    the backend already merged and sorted, but the screen has a second
 *    source: `incidents.suggest_links`, the alerts, changes and configuration
 *    movement inside the incident's window that nobody has linked yet. Those
 *    belong *on the timeline, at their own times* — "this switch's
 *    configuration changed four minutes before the outage" is only useful
 *    where it can be seen next to the outage — so {@link mergeTimeline}
 *    interleaves them under one explicit order.
 * 3. **A generated summary is auditable or it is worthless.** The engine
 *    composes a handover's sheet and names, in every line, the records it is
 *    about; {@link refLink} is the one place that knows which screen shows a
 *    record. A summary nobody can check would be trusted anyway.
 * 4. **A zero timestamp is not a time.** The backend sends `null` for "never"
 *    on the fields it can, but some records carry a `0`, and `TimeAgo` would
 *    render that as "56 years ago". {@link instant} is the only way this
 *    screen turns a number into a time.
 */

import type { StatusTone } from '@/design/tone';
import { formatCount, formatDuration, plural } from '@/lib/format';
import type {
  AuditRef,
  GeneratedReport,
  IncidentSeverity,
  IncidentState,
  IncidentsSuggestResult,
  JobRef,
  Ref,
  SavedReport,
  SuggestedConfigChange,
  TimelineEntry,
  TimelineKind,
  Unavailable,
  UnavailableReason,
} from '@/api/types/ops';

// --------------------------------------------------------------- null vs zero

/**
 * Either the data, or why there is none. Two shapes on purpose: a caller
 * cannot read `.value` off a section the backend did not answer.
 */
export type Reading<T> =
  | { present: true; value: T }
  | { present: false; reason: UnavailableReason; message: string };

/**
 * One nullable section of a result, with the reason beside it when it is
 * `null`.
 *
 * A `null` section with no entry in `unavailable` should not happen — the
 * backend writes one for every section it blanks — but inventing a zero would
 * be the one unforgivable answer, so it reports a failure with no reason
 * instead.
 */
export function readSection<T>(
  value: T | null | undefined,
  unavailable: readonly Unavailable[],
  section: string,
): Reading<NonNullable<T>> {
  if (value !== null && value !== undefined) return { present: true, value: value as NonNullable<T> };
  const why = unavailable.find((entry) => entry.section === section);
  if (why) return { present: false, reason: why.reason, message: why.message };
  return {
    present: false,
    reason: 'failed',
    message: `\`${section}\` was not reported, and no reason was given for it.`,
  };
}

/** The headline for a section that has no data: five reasons, five sentences. */
export const REASON_HEADLINE: Record<UnavailableReason, string> = {
  not_installed: 'Not in this build',
  failed: 'Could not be read',
  timeout: 'Did not answer in time',
  malformed: 'Answer not understood',
  no_data: 'Nothing recorded yet',
};

/**
 * How loud a missing section is. A feature left out of the build is a fact
 * about the build; one that failed, timed out or answered nonsense is
 * something to look into.
 */
export const REASON_TONE: Record<UnavailableReason, StatusTone> = {
  not_installed: 'idle',
  failed: 'warn',
  timeout: 'warn',
  malformed: 'warn',
  no_data: 'idle',
};

/** A count read from a capped list is a floor, and says so. */
export function floorText(count: number, truncated: boolean): string {
  return truncated ? `at least ${formatCount(count)}` : formatCount(count);
}

/**
 * A timestamp that can be shown as a time, or `null`.
 *
 * `0`, a negative number and anything non-finite are not instants: a record
 * that never happened carries one of those, and rendering it would put
 * "56 years ago" on screen next to real times.
 */
export function instant(at: number | null | undefined): number | null {
  if (at == null || !Number.isFinite(at) || at <= 0) return null;
  return at;
}

// ------------------------------------------------------------------ vocabulary

export const SEVERITY_LABEL: Record<IncidentSeverity, string> = {
  sev1: 'Sev 1',
  sev2: 'Sev 2',
  sev3: 'Sev 3',
  sev4: 'Sev 4',
};

/** What each severity means, in the words the backend's author used. */
export const SEVERITY_MEANING: Record<IncidentSeverity, string> = {
  sev1: 'The campus is down.',
  sev2: 'A site or a service is badly affected.',
  sev3: 'Something is broken but contained.',
  sev4: 'Somebody should look at this eventually.',
};

export const SEVERITY_TONE: Record<IncidentSeverity, StatusTone> = {
  sev1: 'crit',
  sev2: 'crit',
  sev3: 'warn',
  sev4: 'info',
};

export const STATE_LABEL: Record<IncidentState, string> = {
  open: 'Open',
  mitigated: 'Mitigated',
  resolved: 'Resolved',
};

export const STATE_MEANING: Record<IncidentState, string> = {
  open: 'Happening, and nobody has stopped the bleeding yet.',
  mitigated: 'The users are served again; the cause is still there.',
  resolved: 'Done, with a cause written down.',
};

export const STATE_TONE: Record<IncidentState, StatusTone> = {
  open: 'crit',
  mitigated: 'warn',
  resolved: 'ok',
};

/** What a timeline entry is, as a word. */
export const ENTRY_WORD: Record<TimelineKind, string> = {
  note: 'Note',
  alert: 'Alert',
  change: 'Change',
  command: 'Command',
  status: 'Status',
  log: 'Log',
  gap: 'Gap',
  evidence: 'Evidence',
};

export const ENTRY_TONE: Record<TimelineKind, StatusTone> = {
  note: 'info',
  alert: 'crit',
  change: 'maint',
  command: 'idle',
  status: 'ok',
  log: 'idle',
  // A hole in the evidence is a warning, not a neutral line.
  gap: 'warn',
  evidence: 'info',
};

/** How long an incident lasted, or has been running. */
export function incidentDuration(
  incident: { started_at: number; resolved_at?: number | null },
  now: number,
): { label: string; running: boolean } | null {
  const started = instant(incident.started_at);
  if (started === null) return null;
  const ended = instant(incident.resolved_at);
  const until = ended ?? now;
  if (until < started) return null;
  return { label: formatDuration(until - started), running: ended === null };
}

// -------------------------------------------------------------------- linking

/** A device's own history of its running configuration, at one version of it. */
export function configHistory(deviceId: string, version: string): string {
  return `/config/history?device=${encodeURIComponent(deviceId)}&kind=running&version=${encodeURIComponent(version)}`;
}

/** Where a reference goes, or `null` when there is nowhere to send it. */
export function refLink(reference: Ref | AuditRef, deviceId?: string | null): string | null {
  const id = encodeURIComponent(reference.id);
  switch (reference.type) {
    case 'incident':
      return `/ops/incidents?incident=${id}`;
    case 'change':
      return `/changes/${id}`;
    case 'note':
      return `/ops/notes?note=${id}`;
    case 'report':
      return `/ops/reports?report=${id}`;
    case 'handover':
      return `/ops/handover?saved=${id}`;
    case 'job':
      return `/ops/jobs?job=${id}`;
    case 'device':
      return `/devices/${id}`;
    case 'alert':
      // Alerts have no page of their own; the device's health page is where
      // this one can be seen in context.
      return deviceId ? `/monitoring/health?device=${encodeURIComponent(deviceId)}` : '/monitoring/alerts';
    case 'config_version':
      return deviceId ? configHistory(deviceId, reference.id) : null;
    case 'maintenance':
      // Windows are listed under Rules, and one cannot be addressed.
      return '/monitoring/rules';
    case 'lab':
      return `/lab/${id}`;
    case 'evidence':
      return `/ops/evidence?item=${id}`;
    case 'audit':
      // One entry cannot be addressed; everything recorded about its device
      // can, also when the device itself is gone.
      return deviceId ? `/ops/audit?device=${encodeURIComponent(deviceId)}` : '/ops/audit';
    default:
      return null;
  }
}

/** Where a timeline entry's own reference goes. */
export function entryLink(entry: TimelineEntry, deviceIds: readonly string[]): string | null {
  if (!entry.ref) return null;
  // An entry about a device-shaped thing has no device of its own, so the
  // incident's first device is the best context available.
  return refLink(entry.ref, deviceIds[0] ?? null);
}

// ------------------------------------------------------------------- timeline

/** Something inside the incident's window that nobody has linked to it yet. */
export interface Suggestion {
  /** Stable, and the tie-breaker when two things share a millisecond. */
  key: string;
  kind: 'alert' | 'change' | 'config';
  at: number;
  /** One line: what it was. */
  text: string;
  /** A second line: where, and how big. */
  detail: string;
  to: string | null;
  /** What `incidents.link` needs to adopt it, or `null` when it cannot be linked. */
  link: { alert_ids?: string[]; change_ids?: string[] } | null;
  lab: boolean;
  /** For configuration movement: whose doing it was. */
  doing: Doing | null;
  /** How long before the incident started it happened, when it did. */
  beforeStartMs: number | null;
}

/** Whose doing a configuration was, in the words the handover uses. */
export interface Doing {
  text: string;
  /** Nothing made here did it: somebody was on the console. */
  byHand: boolean;
}

/**
 * Three answers and never a fourth: a change made here, a hand, or not
 * known. The first capture of a device is none of them: nothing changed.
 */
export function whoseDoing(
  change: Pick<SuggestedConfigChange, 'first' | 'made_by' | 'why' | 'who'>,
): Doing {
  if (change.first) return { text: 'the first backup, nothing changed', byHand: false };
  if (change.made_by) {
    const { undone, guard_armed: armed, put_back: putBack } = change.made_by;
    let fate = '';
    if (putBack) fate = ', whose dead-man switch put back what was there before';
    else if (undone) fate = ', which was taken back since';
    else if (armed) fate = ', and its dead-man switch takes it back';
    return { text: `made by the change “${change.made_by.title}”${fate}`, byHand: false };
  }
  if (change.why) {
    return { text: `whether a change made here did it is not known: ${change.why}`, byHand: false };
  }
  const who = change.who ? `; its own log names ${change.who}` : '';
  return { text: `changed by hand: no change made here did it${who}`, byHand: true };
}

function configSuggestion(change: SuggestedConfigChange): Suggestion {
  const added = change.lines_added;
  const removed = change.lines_removed;
  const size =
    added === undefined && removed === undefined
      ? 'the difference was not computed'
      : `+${formatCount(added ?? 0)} −${formatCount(removed ?? 0)} lines`;
  return {
    key: `config:${change.device_id}:${change.version_id}`,
    kind: 'config',
    at: change.at,
    text: `${change.device} configuration changed`,
    detail: `${size} · ${change.source}`,
    to: configHistory(change.device_id, String(change.version_id)),
    // Configuration movement is evidence, not a record this feature can link:
    // the device is already linked, and there is no id for a snapshot.
    link: null,
    lab: false,
    doing: whoseDoing(change),
    beforeStartMs: change.before_start_ms ?? null,
  };
}

/** The suggestions `incidents.suggest_links` offered, as timeline material. */
export function suggestions(result: IncidentsSuggestResult | undefined): Suggestion[] {
  if (!result) return [];
  const out: Suggestion[] = [];
  for (const alert of result.alerts) {
    out.push({
      key: `alert:${alert.id}`,
      kind: 'alert',
      at: alert.started_at,
      text: alert.title,
      detail: [alert.severity, alert.device, alert.rule].filter(Boolean).join(' · '),
      to: refLink({ type: 'alert', id: alert.id }, alert.device_id ?? null),
      link: { alert_ids: [alert.id] },
      lab: alert.lab,
      doing: null,
      beforeStartMs: null,
    });
  }
  for (const change of result.changes) {
    out.push({
      key: `change:${change.id}`,
      kind: 'change',
      at: change.updated_at,
      text: change.title,
      detail: [change.state, change.ticket, change.origin].filter(Boolean).join(' · '),
      to: `/changes/${encodeURIComponent(change.id)}`,
      link: { change_ids: [change.id] },
      lab: false,
      doing: null,
      beforeStartMs: null,
    });
  }
  for (const change of result.config_changes) out.push(configSuggestion(change));
  return out;
}

/** One line of the timeline: something that happened, or something offered. */
export type TimelineRow =
  | { kind: 'entry'; key: string; at: number; entry: TimelineEntry }
  | { kind: 'suggestion'; key: string; at: number; suggestion: Suggestion };

/**
 * The incident's recorded timeline and the unlinked suggestions, in one order.
 *
 * The order is `ts`, then recorded facts before suggestions, then the key.
 * The middle rule is the only one that needed a decision: at the same
 * instant, what is on the record is shown above what is merely offered, so
 * reading down the list never puts a suggestion between a fact and its
 * consequence.
 */
export function mergeTimeline(
  entries: readonly TimelineEntry[],
  offered: readonly Suggestion[],
): TimelineRow[] {
  const rows: TimelineRow[] = [
    ...entries.map(
      (entry): TimelineRow => ({ kind: 'entry', key: entry.id, at: entry.ts, entry }),
    ),
    ...offered.map(
      (suggestion): TimelineRow => ({
        kind: 'suggestion',
        key: suggestion.key,
        at: suggestion.at,
        suggestion,
      }),
    ),
  ];
  const rank = (row: TimelineRow) => (row.kind === 'entry' ? 0 : 1);
  rows.sort((a, b) => a.at - b.at || rank(a) - rank(b) || (a.key < b.key ? -1 : a.key > b.key ? 1 : 0));
  // A suggestion the backend offers for something already on the timeline
  // would be a duplicate line; the entry wins.
  const seen = new Set(rows.filter((row) => row.kind === 'entry').map((row) => row.key));
  return rows.filter((row) => row.kind === 'entry' || !seen.has(row.key));
}

/** The timeline split into days, in the order {@link mergeTimeline} gave. */
export function timelineDays(
  rows: readonly TimelineRow[],
  dayOf: (at: number) => string,
): { day: string; rows: TimelineRow[] }[] {
  const days: { day: string; rows: TimelineRow[] }[] = [];
  for (const row of rows) {
    const day = dayOf(row.at);
    const last = days[days.length - 1];
    if (last && last.day === day) last.rows.push(row);
    else days.push({ day, rows: [row] });
  }
  return days;
}

/** How many of a timeline's entries are a source that could not be read. */
export function gapCount(entries: readonly TimelineEntry[]): number {
  return entries.filter((entry) => entry.kind === 'gap').length;
}

// -------------------------------------------------------------------- periods

export interface PeriodChoice {
  id: string;
  label: string;
  /** What it means, since "my shift" is not a thing the backend knows. */
  hint: string;
  since: (now: number) => number;
}

const HOUR = 3_600_000;

/**
 * The periods a handover or a report is usually asked for. None of them is a
 * shift pattern Nocturne pretends to know: each says plainly how far back it
 * reaches, and the exact period is always on screen.
 */
export const PERIODS: readonly PeriodChoice[] = [
  { id: '8h', label: 'Last 8 hours', hint: 'A shift of eight hours ending now.', since: (now) => now - 8 * HOUR },
  { id: '12h', label: 'Last 12 hours', hint: 'A shift of twelve hours ending now.', since: (now) => now - 12 * HOUR },
  { id: '24h', label: 'Last 24 hours', hint: 'A full day ending now.', since: (now) => now - 24 * HOUR },
  {
    id: 'midnight',
    label: 'Since midnight',
    hint: 'From local midnight today until now.',
    since: (now) => {
      const date = new Date(now);
      date.setHours(0, 0, 0, 0);
      return date.getTime();
    },
  },
  { id: '7d', label: 'Last 7 days', hint: 'A week ending now.', since: (now) => now - 7 * 24 * HOUR },
  { id: '30d', label: 'Last 30 days', hint: 'Thirty days ending now.', since: (now) => now - 30 * 24 * HOUR },
];

export function periodChoice(id: string): PeriodChoice {
  return PERIODS.find((period) => period.id === id) ?? (PERIODS[0] as PeriodChoice);
}

// --------------------------------------------------------------------- reports

/**
 * What a report covers, in sentences — including the ones that say what it
 * does not cover.
 *
 * A report with no rows and nothing missing is a measured nothing. A report
 * with no rows *and* a section that could not be read is not: those two must
 * never produce the same line, which is the whole reason this is a function
 * with a test and not a ternary in a component.
 */
export function reportCoverage(report: GeneratedReport): string[] {
  const lines: string[] = [];
  lines.push(
    report.period === null
      ? 'This report describes the present, not a period: every figure in it is as things are now.'
      : 'This report covers the period in its header, and nothing outside it.',
  );
  if (report.unavailable.length > 0) {
    lines.push(
      `${plural(report.unavailable.length, 'section')} of it could not be read, so what is missing from the figures below is not necessarily zero.`,
    );
  }
  if (report.rows === 0) {
    lines.push(
      report.unavailable.length > 0
        ? 'There are no rows at all, and because of the above this cannot be read as "nothing happened".'
        : 'There are no rows: everything it looked at was read, and there was nothing to report.',
    );
  } else {
    lines.push(`${plural(report.rows, 'row')} of data.`);
  }
  return lines;
}

/** The extension the engine gives each format (`render.rs`, `Format::extension`). */
const EXTENSION: Readonly<Record<string, string>> = {
  markdown: 'md',
  html: 'html',
  csv: 'csv',
  json: 'json',
};

/**
 * What a kept report is saved as. The engine names a report it generates
 * (`inventory-20261123-0805.md`) but not one it kept, so the name is made the
 * same way here — from the kept report's own format and the time it was
 * generated, never from the format the toolbar happens to show, which can be
 * another one by then and would save HTML as `.csv`. A format this version
 * does not know is saved as text rather than under an extension that lies.
 */
export function keptReportFilename(report: Pick<SavedReport, 'kind' | 'format' | 'generated_at'>): string {
  const at = new Date(report.generated_at);
  const two = (value: number) => String(value).padStart(2, '0');
  const stamp = Number.isNaN(at.getTime())
    ? String(report.generated_at)
    : `${at.getFullYear()}${two(at.getMonth() + 1)}${two(at.getDate())}-${two(at.getHours())}${two(at.getMinutes())}`;
  const kind = report.kind.replace(/[^a-z0-9_-]+/gi, '-').replace(/^-+|-+$/g, '') || 'report';
  return `${kind}-${stamp}.${EXTENSION[report.format] ?? 'txt'}`;
}

// ----------------------------------------------------------------------- audit

/** The groups the action filter offers, so a long trail can be narrowed fast. */
export function actionGroups(
  actions: readonly { action: string; count: number }[],
): { group: string; count: number; actions: { action: string; count: number }[] }[] {
  const groups = new Map<string, { group: string; count: number; actions: { action: string; count: number }[] }>();
  for (const entry of actions) {
    const group = entry.action.includes('.') ? `${entry.action.split('.')[0] ?? ''}.` : entry.action;
    const found = groups.get(group) ?? { group, count: 0, actions: [] };
    found.count += entry.count;
    found.actions.push(entry);
    groups.set(group, found);
  }
  return [...groups.values()].sort((a, b) => a.group.localeCompare(b.group));
}

/**
 * The kinds of record this view can look up a title for (they are the
 * operations feature's own). For any other kind `resolved: false` means only
 * "this view cannot read that feature's records", not "the record is gone",
 * and the screen must not imply the second.
 */
export const RESOLVABLE_KINDS: ReadonlySet<string> = new Set([
  'incident',
  'note',
  'handover',
  'log',
  'report',
  'evidence',
]);

/** The tone of an audit action: destructive actions are not quiet. */
export function actionTone(action: string): StatusTone {
  if (/\.(delete|clear|forget|remove|lock)$/.test(action)) return 'warn';
  if (/\.(apply|rollback|restore|fix|remediate)$/.test(action)) return 'crit';
  return 'idle';
}

// ------------------------------------------------------------------------ jobs

/**
 * A job that did not work for some of its devices is `succeeded` all the same,
 * because schedules and triggers go by that word. It is not drawn as one that
 * went well.
 */
export function jobTone(job: { state: JobRef['state']; failed?: readonly string[] }): StatusTone {
  switch (job.state) {
    case 'running':
      return 'info';
    case 'succeeded':
      return job.failed?.length ? 'warn' : 'ok';
    case 'failed':
      return 'crit';
    default:
      return 'idle';
  }
}

/** A job's progress as a percentage, or `null` while the work is unknown. */
export function jobProgress(job: { done: number; total: number }): number | null {
  if (job.total <= 0) return null;
  return Math.min(100, Math.round((job.done / job.total) * 100));
}
