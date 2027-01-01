import { describe, expect, it } from 'vitest';
import type { Change } from '@/api/types/changes';
import type { JobState } from '@/api/types/core';
import { describePlanning } from './useChangeJob';

/** A change of which these devices have a plan, and those have none. */
const change = (...planned: boolean[]) =>
  ({ targets: planned.map((has) => ({ plan: has ? {} : null })) }) as unknown as Pick<Change, 'targets'>;
const said = (of: Pick<Change, 'targets'>, state: JobState, error?: string) =>
  describePlanning(of, { state, error }, 'commands');

describe('a planning that ended', () => {
  it('is called planned only where it ran to its end and every device has a plan', () => {
    expect(said(change(true), 'succeeded')).toEqual({
      title: 'Planned',
      detail: 'Read the commands below before approving.',
      tone: 'ok',
    });
    for (const state of ['cancelled', 'failed'] as const) {
      expect(said(change(true), state).title).not.toBe('Planned');
      expect(said(change(true), state).tone).not.toBe('ok');
    }
  });

  it('is not called a failure where a person stopped it', () => {
    const stopped = said(change(true, false, false), 'cancelled', '2 of 3 devices could not be planned: cancelled');
    expect(stopped).toEqual({ title: 'Planning was stopped', detail: '2 devices have no plan now.', tone: 'warn' });
  });

  it('says that the plans are the old ones where nothing new was written down, and why', () => {
    expect(said(change(true), 'cancelled').detail).toContain('from before');
    expect(said(change(true), 'failed', 'the vault is locked')).toEqual({
      title: 'The change could not be planned again',
      detail: 'the vault is locked. Nothing new was written down: what is shown is from before.',
      tone: 'crit',
    });
  });

  it('counts the devices without a plan where the engine could not plan them', () => {
    expect(said(change(true, false), 'failed', '1 of 2 devices could not be planned: no answer').title).toBe(
      '1 device could not be planned',
    );
  });
});
