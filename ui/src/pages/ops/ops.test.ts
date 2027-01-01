/**
 * The Operations screen's reasoning. These tests are about the four things
 * that decide whether the screen is honest rather than merely populated:
 * the order of a merged timeline, the difference between "nothing happened"
 * and "nobody could tell", the auditability of a generated summary, and a
 * timestamp that is not a time.
 */

import { describe, expect, it } from 'vitest';
import type {
  AlertRef,
  ChangeRef,
  GeneratedReport,
  TimelineEntry,
  Unavailable,
} from '@/api/types/ops';
import {
  actionGroups,
  actionTone,
  floorText,
  gapCount,
  incidentDuration,
  instant,
  jobProgress,
  keptReportFilename,
  mergeTimeline,
  periodChoice,
  readSection,
  refLink,
  reportCoverage,
  suggestions,
  timelineDays,
  whoseDoing,
} from './ops';

// ------------------------------------------------------------------ fixtures

function entry(id: string, ts: number, over: Partial<TimelineEntry> = {}): TimelineEntry {
  return {
    id,
    ts,
    kind: 'note',
    text: `text of ${id}`,
    author: 'mo',
    source: { from: 'operator', evidence: 'typed', gathered_at: ts },
    ...over,
  };
}

function alert(id: string, startedAt: number, over: Partial<AlertRef> = {}): AlertRef {
  return {
    id,
    severity: 'critical',
    title: `${id} fired`,
    state: 'firing',
    started_at: startedAt,
    device_id: 'd1',
    device: 'core-sw1',
    rule: 'reachability',
    lab: false,
    ...over,
  };
}

function change(id: string, updatedAt: number, over: Partial<ChangeRef> = {}): ChangeRef {
  return {
    id,
    title: `change ${id}`,
    state: 'applied',
    origin: 'user',
    ticket: 'NET-1',
    created_at: updatedAt - 1_000,
    updated_at: updatedAt,
    device_ids: ['d1'],
    ...over,
  };
}

// ------------------------------------------------------------ null versus zero

describe('a section that was not read', () => {
  const gaps: Unavailable[] = [
    { section: 'alerts', reason: 'not_installed', message: 'no alerting in this build' },
  ];

  it('is a different shape from a section that was read and was empty', () => {
    const absent = readSection(null, gaps, 'alerts');
    expect(absent.present).toBe(false);
    if (absent.present) throw new Error('unreachable');
    expect(absent.reason).toBe('not_installed');
    expect(absent.message).toBe('no alerting in this build');

    // A measured zero stays a value, and keeps its zero.
    const measured = readSection({ fired: 0 }, gaps, 'changes');
    expect(measured.present).toBe(true);
    if (!measured.present) throw new Error('unreachable');
    expect(measured.value.fired).toBe(0);
  });

  it('reports a failure rather than a zero when the backend gave no reason', () => {
    const absent = readSection(null, [], 'backups');
    if (absent.present) throw new Error('unreachable');
    expect(absent.reason).toBe('failed');
    expect(absent.message).toContain('backups');
    expect(absent.message).toContain('no reason');
  });

  it('keeps a zero that is present and a count that was capped apart', () => {
    expect(floorText(0, false)).toBe('0');
    expect(floorText(500, true)).toBe('at least 500');
  });
});

describe('a timestamp', () => {
  it('is only a time when it could be one', () => {
    expect(instant(1_700_000_000_000)).toBe(1_700_000_000_000);
    // The cases that would otherwise be rendered as "56 years ago".
    expect(instant(0)).toBeNull();
    expect(instant(-1)).toBeNull();
    expect(instant(null)).toBeNull();
    expect(instant(undefined)).toBeNull();
    expect(instant(Number.NaN)).toBeNull();
  });

  it('decides whether an incident has a duration at all', () => {
    expect(incidentDuration({ started_at: 1_000, resolved_at: 61_000 }, 9_000)).toEqual({
      label: '1m',
      running: false,
    });
    const running = incidentDuration({ started_at: 1_000, resolved_at: null }, 61_000);
    expect(running?.running).toBe(true);
    // A record with no start has no duration, rather than one since 1970.
    expect(incidentDuration({ started_at: 0 }, 9_000)).toBeNull();
    // A clock that went backwards is not a negative duration.
    expect(incidentDuration({ started_at: 9_000, resolved_at: 1_000 }, 9_000)).toBeNull();
  });
});

// ------------------------------------------------------------------- timeline

describe('the incident timeline', () => {
  it('interleaves recorded entries and unlinked suggestions at their real times', () => {
    const entries = [
      entry('alert:a1:fired', 2_000, { kind: 'alert' }),
      entry('note:n1', 3_000),
      entry('alert:a1:resolved', 6_000, { kind: 'alert' }),
    ];
    const offered = suggestions({
      window: { since: 0, until: 9_000 },
      alerts: [alert('a2', 2_500)],
      changes: [change('c1', 4_000)],
      config_changes: [
        {
          device_id: 'd1',
          device: 'core-sw1',
          version_id: 7,
          at: 1_500,
          lines_added: 2,
          lines_removed: 0,
          lines: 300,
          source: 'manual',
          note: '',
          first: false,
          before_start_ms: 500,
          explained_by_change: false,
        },
      ],
      unavailable: [],
    });

    const rows = mergeTimeline(entries, offered);
    expect(rows.map((row) => `${row.kind === 'entry' ? 'E' : 'S'}:${row.at}`)).toEqual([
      // The configuration change four minutes before the alert is the whole
      // point of suggesting anything, and it has to come first.
      'S:1500',
      'E:2000',
      'S:2500',
      'E:3000',
      'S:4000',
      'E:6000',
    ]);
  });

  it('puts a recorded fact above a mere suggestion stamped the same millisecond', () => {
    const rows = mergeTimeline([entry('note:n1', 5_000)], suggestions({
      window: { since: 0, until: 9_000 },
      alerts: [alert('a2', 5_000)],
      changes: [],
      config_changes: [],
      unavailable: [],
    }));
    expect(rows.map((row) => row.kind)).toEqual(['entry', 'suggestion']);
  });

  it('breaks a tie between two facts by their ids, so the order never jitters', () => {
    const rows = mergeTimeline(
      [entry('change:c2:applied', 400), entry('change:c1:applied', 400)],
      [],
    );
    expect(rows.map((row) => row.key)).toEqual(['change:c1:applied', 'change:c2:applied']);
  });

  it('drops a suggestion for something already on the timeline', () => {
    // `incidents.link` stores the alert under this entry id; the suggestion
    // keyed `alert:a1` must not appear a second time beside it.
    const rows = mergeTimeline([entry('alert:a1', 2_000, { kind: 'alert' })], suggestions({
      window: { since: 0, until: 9_000 },
      alerts: [alert('a1', 2_000)],
      changes: [],
      config_changes: [],
      unavailable: [],
    }));
    expect(rows).toHaveLength(1);
    expect(rows[0]?.kind).toBe('entry');
  });

  it('keeps gaps in place and counts them', () => {
    const entries = [
      entry('alert:a1:fired', 1_000, { kind: 'alert' }),
      entry('gap:changes.list:timeout', 1_500, { kind: 'gap', text: 'The change pipeline timed out' }),
      entry('note:n1', 2_000),
    ];
    const rows = mergeTimeline(entries, []);
    expect(rows[1]?.kind === 'entry' && rows[1].entry.kind).toBe('gap');
    expect(gapCount(entries)).toBe(1);
  });

  it('says what a suggested configuration change is, including when nothing explains it', () => {
    const [suggestion] = suggestions({
      window: { since: 0, until: 9_000 },
      alerts: [],
      changes: [],
      config_changes: [
        {
          device_id: 'd1',
          device: 'core-sw1',
          version_id: 7,
          at: 1_500,
          lines: 300,
          source: 'manual',
          note: '',
          first: false,
          explained_by_change: false,
        },
      ],
      unavailable: [],
    });
    expect(suggestion?.doing).toEqual({
      text: 'changed by hand: no change made here did it',
      byHand: true,
    });
    // No diff was computed: it says so rather than claiming zero lines moved.
    expect(suggestion?.detail).toContain('not computed');
    // The history of that very device: `/config?device=` opens the list.
    expect(suggestion?.to).toBe('/config/history?device=d1&kind=running&version=7');
    // There is no id for a snapshot, so it is evidence, not something to link.
    expect(suggestion?.link).toBeNull();
  });

  it('groups into days without reordering anything', () => {
    const rows = mergeTimeline(
      [entry('a', 1_000), entry('b', 2_000), entry('c', 3_000)],
      [],
    );
    const days = timelineDays(rows, (at) => (at < 2_500 ? 'day one' : 'day two'));
    expect(days.map((day) => [day.day, day.rows.length])).toEqual([
      ['day one', 2],
      ['day two', 1],
    ]);
  });

  it('has nothing to show for an incident with no timeline and no suggestions', () => {
    expect(mergeTimeline([], [])).toEqual([]);
    expect(suggestions(undefined)).toEqual([]);
  });
});

// ------------------------------------------------------- whose doing it was

describe('whose doing a configuration was', () => {
  it('has three answers, and the first backup of a device is none of them', () => {
    expect(whoseDoing({ first: true })).toEqual({
      text: 'the first backup, nothing changed',
      byHand: false,
    });
    expect(whoseDoing({ first: false, made_by: { id: 'c1', title: 'Add VLAN 20' } })).toEqual({
      text: 'made by the change “Add VLAN 20”',
      byHand: false,
    });
    expect(
      whoseDoing({ first: false, made_by: { id: 'c1', title: 'Add VLAN 20', undone: true } }).text,
    ).toBe('made by the change “Add VLAN 20”, which was taken back since');
    expect(
      whoseDoing({ first: false, made_by: { id: 'c1', title: 'Add VLAN 20', guard_armed: true } }).text,
    ).toBe('made by the change “Add VLAN 20”, and its dead-man switch takes it back');
    expect(
      whoseDoing({ first: false, made_by: { id: 'c1', title: 'Add VLAN 20', put_back: true } }).text,
    ).toBe('made by the change “Add VLAN 20”, whose dead-man switch put back what was there before');
    expect(whoseDoing({ first: false })).toEqual({
      text: 'changed by hand: no change made here did it',
      byHand: true,
    });
    expect(whoseDoing({ first: false, who: 'sara' }).text).toContain('its own log names sara');
  });

  it('does not call it by hand when nobody could check', () => {
    const doing = whoseDoing({ first: false, why: 'the changes could not be read' });
    expect(doing.byHand).toBe(false);
    expect(doing.text).toContain('is not known: the changes could not be read');
  });
});

// -------------------------------------------------------------------- reports

describe('a report', () => {
  const base: GeneratedReport = {
    kind: 'availability',
    title: 'Availability',
    format: 'markdown',
    filename: 'availability.md',
    content: '# Availability',
    rows: 12,
    unavailable: [],
    period: { since: 1_000, until: 9_000 },
    generated_at: 9_000,
  };

  it('states its coverage, and counts its rows', () => {
    const lines = reportCoverage(base);
    expect(lines[0]).toContain('covers the period');
    expect(lines.join(' ')).toContain('12 rows');
  });

  it('keeps "nothing to report" and "could not be read" apart', () => {
    const empty = reportCoverage({ ...base, rows: 0 });
    expect(empty.join(' ')).toContain('there was nothing to report');

    const blind = reportCoverage({
      ...base,
      rows: 0,
      unavailable: [{ section: 'findings', reason: 'timeout', message: 'compliance timed out' }],
    });
    expect(blind.join(' ')).toContain('cannot be read as "nothing happened"');
    expect(blind.join(' ')).toContain('1 section');
    expect(blind.join(' ')).not.toContain('there was nothing to report');
  });

  it('says when it describes the present rather than a period', () => {
    expect(reportCoverage({ ...base, period: null })[0]).toContain('describes the present');
  });
});

// ---------------------------------------------------------------------- links

describe('a kept report, downloaded', () => {
  // A kept report's own fields, as `reports.get` returns them (the content left out).
  const kept = { kind: 'inventory', format: 'html', generated_at: Date.UTC(2026, 10, 23, 8, 5, 30) };
  const local = new Date(kept.generated_at);
  const two = (value: number) => String(value).padStart(2, '0');
  const stamp = `${local.getFullYear()}${two(local.getMonth() + 1)}${two(local.getDate())}-${two(local.getHours())}${two(local.getMinutes())}`;

  it('is named after its own format, whatever the toolbar shows', () => {
    expect(keptReportFilename(kept)).toBe(`inventory-${stamp}.html`);
  });

  it('has the extension the engine gives each format, Markdown as .md', () => {
    expect(keptReportFilename({ ...kept, format: 'markdown' })).toBe(`inventory-${stamp}.md`);
    expect(keptReportFilename({ ...kept, format: 'csv' })).toBe(`inventory-${stamp}.csv`);
    expect(keptReportFilename({ ...kept, format: 'json' })).toBe(`inventory-${stamp}.json`);
  });

  it('is saved as text in a format this version does not know, rather than under an extension that lies', () => {
    expect(keptReportFilename({ ...kept, format: 'pdf' })).toBe(`inventory-${stamp}.txt`);
    expect(keptReportFilename({ ...kept, kind: '../../x' })).toBe(`x-${stamp}.html`);
    expect(keptReportFilename({ ...kept, kind: '' })).toBe(`report-${stamp}.html`);
  });
});

describe('links out of the record', () => {
  it('sends each kind of reference somewhere it can be checked', () => {
    expect(refLink({ type: 'change', id: 'c1' })).toBe('/changes/c1');
    expect(refLink({ type: 'incident', id: 'i1' })).toBe('/ops/incidents?incident=i1');
    expect(refLink({ type: 'job', id: 'j1' })).toBe('/ops/jobs?job=j1');
    expect(refLink({ type: 'device', id: 'd 1' })).toBe('/devices/d%201');
    expect(refLink({ type: 'alert', id: 'a1' }, 'd1')).toBe('/monitoring/health?device=d1');
    expect(refLink({ type: 'alert', id: 'a1' })).toBe('/monitoring/alerts');
    // A configuration version cannot be addressed without its device.
    expect(refLink({ type: 'config_version', id: '7' })).toBeNull();
    expect(refLink({ type: 'config_version', id: '7' }, 'd1')).toBe(
      '/config/history?device=d1&kind=running&version=7',
    );
    expect(refLink({ type: 'handover', id: 'h1' })).toBe('/ops/handover?saved=h1');
    expect(refLink({ type: 'note', id: 'n1' })).toBe('/ops/notes?note=n1');
    expect(refLink({ type: 'report', id: 'r1' })).toBe('/ops/reports?report=r1');
    // A device that was deleted has no page; the audit trail has what is left.
    expect(refLink({ type: 'audit', id: '12' }, 'd9')).toBe('/ops/audit?device=d9');
    // Something this build has no screen for goes nowhere, rather than to a
    // route that does not exist.
    expect(refLink({ type: 'policy', id: 'p1' })).toBeNull();
  });
});

// ---------------------------------------------------------------------- audit

describe('the audit trail', () => {
  it('groups actions by the feature that recorded them', () => {
    const groups = actionGroups([
      { action: 'incidents.create', count: 4 },
      { action: 'incidents.note', count: 9 },
      { action: 'device.create', count: 2 },
      { action: 'vault.unlock', count: 1 },
    ]);
    expect(groups.map((group) => [group.group, group.count])).toEqual([
      ['device.', 2],
      ['incidents.', 13],
      ['vault.', 1],
    ]);
  });

  it('does not make a deletion look like a read', () => {
    expect(actionTone('incidents.delete')).toBe('warn');
    expect(actionTone('changes.apply')).toBe('crit');
    expect(actionTone('incidents.note')).toBe('idle');
  });
});

describe('jobs', () => {
  it('has no percentage while the amount of work is unknown', () => {
    expect(jobProgress({ done: 3, total: 4 })).toBe(75);
    expect(jobProgress({ done: 3, total: 0 })).toBeNull();
  });
});

describe('periods', () => {
  it('falls back to the first choice rather than throwing on an unknown id', () => {
    expect(periodChoice('12h').label).toBe('Last 12 hours');
    expect(periodChoice('nonsense').id).toBe('8h');
  });

  it('measures "since midnight" from local midnight', () => {
    const now = new Date(2026, 10, 14, 7, 30).getTime();
    const since = periodChoice('midnight').since(now);
    expect(new Date(since).getHours()).toBe(0);
    expect(new Date(since).getDate()).toBe(14);
  });
});
