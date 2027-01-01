/** The order, the words and the colours of severities. */

import { describe, expect, it } from 'vitest';
import type { Severity } from '@/api/types/monitor';
import { atLeast, SEVERITIES, severityRank, severityTone, severityWord } from './severity';

describe('severities', () => {
  it('are ordered from the worst, named by a word, and coloured as Monitoring colours them', () => {
    expect(SEVERITIES.map((severity) => [severityRank(severity), severityWord(severity), severityTone(severity)])).toEqual([
      [0, 'Critical', 'crit'],
      [1, 'High', 'crit'],
      [2, 'Medium', 'warn'],
      [3, 'Low', 'info'],
      [4, 'Info', 'info'],
    ]);
    expect(SEVERITIES.map((severity) => atLeast(severity, 'medium'))).toEqual([true, true, true, false, false]);
  });

  it('one this screen has never heard of is said to be unknown, and is no reason to ring', () => {
    const odd = 'catastrophic' as Severity;
    expect(severityWord(odd)).toBe('Unknown');
    expect(atLeast(odd, 'info')).toBe(false);
  });
});
