import { describe, expect, it } from 'vitest';
import type { Device } from '@/api/types/core';
import type { CheckCoverage, Coverage, Insight } from '@/api/types/insights';
import { indexDevices } from './data';
import {
  AGEING_MS,
  answeredAt,
  checkVerdict,
  coverageTotals,
  dismissal,
  ending,
  freshness,
  groupBySeverity,
  isRepeat,
  readThreshold,
  reasonTotals,
  refusalOf,
  severityRank,
  STALE_MS,
  storedThresholdProblem,
  verdict,
  waiting,
  WHOLE_U32,
  WHOLE_U64,
  word,
  worstSeverity,
} from './insight';

function row(over: Partial<CheckCoverage> = {}): CheckCoverage {
  return {
    check: 'duplex_mismatch',
    title: 'Duplex mismatch',
    category: 'physical',
    enabled: true,
    evaluated: 3,
    skipped: 0,
    findings: 0,
    reasons: [],
    scanned_at: 1_000,
    ...over,
  };
}

function coverage(checks: CheckCoverage[], over: Partial<Coverage> = {}): Coverage {
  return {
    scanned_at: 1_000,
    devices: 3,
    scanned: 3,
    full_at: 1_000,
    oldest_at: 1_000,
    link_source: 'topology',
    links: 2,
    checks,
    missing_sources: [],
    took_ms: 12,
    ...over,
  };
}

function insight(over: Partial<Insight> = {}): Insight {
  return {
    id: 'abc',
    check: 'duplex_mismatch',
    category: 'physical',
    severity: 'high',
    device_id: 'd1',
    device: 'ACC1',
    subject: 'Gi0/1',
    title: 'half duplex against full',
    detail: 'why it matters',
    evidence: [{ label: 'ACC1 Gi0/1', value: 'half duplex' }],
    related: [],
    state: 'open',
    first_seen: 1,
    last_seen: 2,
    lab: false,
    occurrences: 1,
    ...over,
  };
}

describe('the devices a scan covers', () => {
  const device = (id: string, over: Partial<Device>) => ({ id, site: '', transport: 'ssh', ...over }) as Device;
  const devices = [
    device('a', {}),
    device('b', { transport: 'sim', lab: { lab_id: 'l1', node: 'SW1' } }),
    // Simulated, and of no lab: the engine leaves it out with the others.
    device('c', { transport: 'sim', lab: null }),
  ];

  it('are all of them, or the real ones, as the engine counts them', () => {
    expect(indexDevices(devices, true)).toMatchObject({ scannable: 3, labExcluded: 0 });
    expect(indexDevices(devices, false)).toMatchObject({ scannable: 1, labExcluded: 2 });
  });
});

describe('the verdict of a check', () => {
  it('tells nothing found, nothing evaluated and switched off apart', () => {
    const clear = row({ evaluated: 3, skipped: 0, findings: 0 });
    const blind = row({ evaluated: 0, skipped: 3, findings: 0 });
    const off = row({ enabled: false, evaluated: 0, skipped: 3 });

    expect(checkVerdict(clear)).toBe('clear');
    expect(checkVerdict(blind)).toBe('not_evaluated');
    expect(checkVerdict(off)).toBe('off');

    // The whole point: three answers, three words, three colours.
    const words = [clear, blind, off].map((entry) => verdict(entry));
    expect(new Set(words.map((entry) => entry.label)).size).toBe(3);
    expect(words.map((entry) => entry.tone)).toEqual(['ok', 'idle', 'idle']);
    expect(words[0]?.label).toBe('Clear');
    expect(words[1]?.label).toBe('Not evaluated');
    expect(words[2]?.label).toBe('Off');
  });

  it('does not call a check clear when it only reached some of the devices', () => {
    const partial = row({ evaluated: 1, skipped: 2, findings: 0 });
    expect(checkVerdict(partial)).toBe('partial');
    expect(verdict(partial).label).toBe('Clear on 1 of 3');
    expect(verdict(partial).tone).toBe('warn');
  });

  it('leads with the findings when it found something, even where it could not look everywhere', () => {
    const found = row({ evaluated: 2, skipped: 1, findings: 1 });
    expect(checkVerdict(found)).toBe('findings');
    expect(verdict(found).label).toBe('1 finding');
    expect(verdict(found).detail).toContain('could not decide for 1 device');
  });
});

describe('coverage totals', () => {
  it('counts answers, not devices, and leaves a switched-off check out of them', () => {
    const totals = coverageTotals(
      coverage([
        row({ check: 'a', evaluated: 3, skipped: 0, findings: 1 }),
        row({ check: 'b', evaluated: 1, skipped: 2 }),
        row({ check: 'c', evaluated: 0, skipped: 3 }),
        row({ check: 'd', enabled: false, evaluated: 0, skipped: 3 }),
      ]),
    );
    expect(totals).toMatchObject({
      checks: 4,
      checksOn: 3,
      checksOff: 1,
      evaluated: 4,
      skipped: 5,
      considered: 9,
      findings: 1,
      checksWithFindings: 1,
      checksClear: 0,
      checksPartly: 1,
      checksNotEvaluated: 1,
    });
  });
});

describe('the reasons an answer is missing', () => {
  it('groups the engine’s own words by how many devices they account for', () => {
    const reasons = reasonTotals(
      coverage([
        row({
          check: 'high_memory',
          skipped: 3,
          evaluated: 0,
          reasons: [{ reason: 'this metric is not polled for the device', devices: 3 }],
        }),
        row({
          check: 'high_temperature',
          skipped: 3,
          evaluated: 0,
          reasons: [{ reason: 'this metric is not polled for the device', devices: 3 }],
        }),
        row({
          check: 'mac_flapping',
          skipped: 2,
          evaluated: 1,
          reasons: [{ reason: 'only one MAC-table collection', devices: 2 }],
        }),
        // Off is a decision, not a gap in the data.
        row({
          check: 'telnet_enabled',
          enabled: false,
          skipped: 3,
          reasons: [{ reason: 'the check is switched off', devices: 3 }],
        }),
      ]),
    );
    expect(reasons.map((entry) => [entry.reason, entry.devices])).toEqual([
      ['this metric is not polled for the device', 6],
      ['only one MAC-table collection', 2],
    ]);
    expect(reasons[0]?.checks.map((check) => check.check)).toEqual([
      'high_memory',
      'high_temperature',
    ]);
  });
});

describe('how much a scan can still be believed', () => {
  it('ages and then goes stale', () => {
    const now = 10 * STALE_MS;
    expect(freshness(now - 1_000, now)).toBe('fresh');
    expect(freshness(now - AGEING_MS, now)).toBe('ageing');
    expect(freshness(now - STALE_MS, now)).toBe('stale');
  });
});

describe('the age of what is on the screen', () => {
  it('is that of its oldest answer: a scan of one device makes the others no younger', () => {
    const one = coverage([row()], { scanned_at: 9_000, scanned: 1, oldest_at: 2_000 });
    expect(answeredAt(one)).toBe(2_000);
  });

  it('is that of the scan where nothing else is known, as in what an older version stored', () => {
    const old = coverage([], { scanned_at: 9_000, scanned: 0, full_at: null, oldest_at: null });
    expect(answeredAt(old)).toBe(9_000);
  });
});

describe('a finding’s history', () => {
  it('says how it ended as a sentence, and only once it has', () => {
    const ended = 'the class is not on WAN1 any more';
    expect(ending(insight({ state: 'resolved', ended }))).toBe(
      'The class is not on WAN1 any more.',
    );
    expect(ending(insight({ state: 'resolved' }))).toBeNull();
    expect(ending(insight({ state: 'open', ended }))).toBeNull();
  });

  it('says what one that the last reading did not show is waiting for, until it is over', () => {
    const not_found_at = new Date(2026, 11, 25, 4, 10).getTime();
    expect(waiting(insight({ not_found_at }))).toMatch(
      /^Not found in the last reading \(.*2026.*\); ends with the next one that does not find it\.$/,
    );
    expect(waiting(insight({ state: 'dismissed', not_found_at }))).not.toBeNull();
    // Only a backup reads a configuration: reading the device again, as often
    // as somebody likes, does not end this one.
    expect(waiting(insight({ not_found_at, not_found_in: ['config'] }))).toMatch(
      /^Not found in the last backup \(.*2026.*\); ends with the next backup that does not find it\.$/,
    );
    expect(waiting(insight({ not_found_at, not_found_in: ['interfaces', 'config'] }))).toMatch(
      /ends with the next reading and the next backup that do not find it\.$/,
    );
    expect(waiting(insight({ not_found_at, not_found_in: ['interfaces'] }))).toMatch(
      /ends with the next one that does not find it\.$/,
    );
    expect(waiting(insight())).toBeNull();
    expect(waiting(insight({ state: 'resolved', not_found_at }))).toBeNull();
  });

  it('marks a problem that came back as a repeat rather than a discovery', () => {
    expect(isRepeat(insight({ occurrences: 1 }))).toBe(false);
    expect(isRepeat(insight({ occurrences: 3 }))).toBe(true);
  });

  it('says when a dismissal has run out, which the ledger still calls dismissed', () => {
    expect(dismissal(insight())).toBeNull();
    expect(dismissal(insight({ state: 'dismissed' }))).toEqual({
      label: 'Dismissed for good',
      expired: false,
    });
    expect(
      dismissal(insight({ state: 'dismissed', dismissed_until: 500 }), 1_000),
    ).toEqual({ label: 'Dismissal has run out', expired: true });
    expect(
      dismissal(insight({ state: 'dismissed', dismissed_until: 2_000 }), 1_000),
    ).toEqual({ label: 'Dismissed', expired: false });
  });
});

describe('ordering', () => {
  it('groups worst first and leaves empty levels out', () => {
    const groups = groupBySeverity([
      insight({ id: '1', severity: 'low' }),
      insight({ id: '2', severity: 'critical' }),
      insight({ id: '3', severity: 'low' }),
    ]);
    expect(groups.map((group) => [group.severity, group.items.length])).toEqual([
      ['critical', 1],
      ['low', 2],
    ]);
  });

  it('ranks critical worst and an unknown severity last', () => {
    expect(severityRank('critical')).toBe(0);
    expect(severityRank('info')).toBe(4);
    expect(severityRank('nonsense' as never)).toBe(5);
  });

  it('takes the worst open severity from the backend’s own counts', () => {
    expect(worstSeverity({ critical: 0, high: 0, medium: 2, low: 1, info: 9 })).toBe('medium');
    expect(worstSeverity({ critical: 0, high: 0, medium: 0, low: 0, info: 0 })).toBeNull();
    expect(worstSeverity(undefined)).toBeNull();
  });
});

describe('words', () => {
  it('gives the bare plural, for sentences that already carry the count', () => {
    expect(word(1, 'device')).toBe('device');
    expect(word(2, 'device')).toBe('devices');
    expect(word(1, 'was', 'were')).toBe('was');
    expect(word(0, 'was', 'were')).toBe('were');
  });
});

describe('a threshold typed into its field', () => {
  it('is no change when the field is left empty: a cleared field is not a zero', () => {
    expect(readThreshold('', WHOLE_U32)).toEqual({ kind: 'unchanged' });
    expect(readThreshold('   ')).toEqual({ kind: 'unchanged' });
  });

  it('is no change when the number field could not read what was typed', () => {
    // `1e` in a number field reads as '' with `validity.badInput` set.
    expect(readThreshold('', undefined, true)).toEqual({ kind: 'unchanged' });
  });

  it('refuses a fraction where the engine counts whole units, and says what was typed', () => {
    expect(readThreshold('7.5', WHOLE_U32)).toEqual({
      kind: 'refused',
      reason: 'Must be a whole number (0 or more), not 7.5.',
    });
  });

  it('takes a fraction where the threshold is one', () => {
    expect(readThreshold('85.5')).toEqual({ kind: 'value', value: 85.5 });
  });

  it('takes a whole number, zero included', () => {
    expect(readThreshold(' 30 ', WHOLE_U32)).toEqual({ kind: 'value', value: 30 });
    expect(readThreshold('0', WHOLE_U32)).toEqual({ kind: 'value', value: 0 });
  });

  it('refuses a negative number and one too large to hold', () => {
    expect(readThreshold('-1', WHOLE_U32)).toEqual({ kind: 'refused', reason: 'Must be 0 or more, not -1.' });
    expect(readThreshold('5000000000', WHOLE_U32)).toMatchObject({ kind: 'refused' });
    expect(readThreshold(String(WHOLE_U32), WHOLE_U32)).toEqual({ kind: 'value', value: WHOLE_U32 });
    expect(readThreshold('1e400')).toMatchObject({ kind: 'refused' });
  });
});

describe('a threshold as it is stored', () => {
  it('is fine when it is what the threshold is meant to be', () => {
    expect(storedThresholdProblem(7, WHOLE_U32)).toBeNull();
    expect(storedThresholdProblem(85.5)).toBeNull();
  });

  it('says what is stored when the engine cannot use it', () => {
    expect(storedThresholdProblem(7.5, WHOLE_U32)).toBe(
      'Stored as 7.5, which is not a whole number. The checks cannot use it until it is corrected.',
    );
    expect(storedThresholdProblem('high')).toBe(
      'Stored as "high", which is not a number. The checks cannot use it until it is corrected.',
    );
    expect(storedThresholdProblem(null)).toMatch(/^Stored as null, which is not a number/);
    expect(storedThresholdProblem(-1, WHOLE_U32)).toMatch(/below 0/);
    expect(storedThresholdProblem(5_000_000_000, WHOLE_U32)).toMatch(/more than it can hold/);
    expect(storedThresholdProblem(1e21, WHOLE_U64)).toMatch(/more than it can hold/);
  });

  it('says nothing against a value the engine can use, even one this field would not take', () => {
    // A threshold that can be a fraction is an `f64` in the engine, which
    // reads a negative number and runs its checks on it.
    expect(storedThresholdProblem(-5)).toBeNull();
    // A `u64` holds far more than a field sends exactly.
    expect(storedThresholdProblem(2 ** 60, WHOLE_U64)).toBeNull();
  });
});

describe('a threshold the engine refused to store', () => {
  const message =
    '`thresholds.backup_age_days` must be a whole number of days (0 or more), not 7.5; `thresholds.cpu_pct` must be a number, not "high"';

  it("is told with the refusal's own line for that setting", () => {
    const error = {
      message,
      details: {
        section: 'insights',
        problems: [
          { key: 'thresholds.backup_age_days', value: 7.5, message: 'days: a whole number' },
          { key: 'thresholds.cpu_pct', value: 'high', message: 'cpu: a number' },
        ],
      },
    };
    expect(refusalOf(error, 'cpu_pct')).toBe('cpu: a number');
  });

  it('is told with the whole message when the refusal names no line for it', () => {
    expect(refusalOf({ message }, 'cpu_pct')).toBe(message);
    expect(refusalOf({ message, details: { problems: 'not a list' } }, 'cpu_pct')).toBe(message);
    expect(refusalOf({ message, details: { problems: [{ key: 'thresholds.history_hours', message: 'x' }] } }, 'cpu_pct')).toBe(
      message,
    );
  });
});
