import { describe, expect, it } from 'vitest';
import type { ChangeView, GuardEntry } from '@/api/types/changes';
import {
  guardEntry,
  masterOnly,
  moveHome,
  NAMES,
  retune,
  TOWER_B,
} from '../../../../tests/support/radioChanges';
import type { ArmedThere } from './statement';
import { statementOf } from './statement';
import { radioFacts } from './words';

function statement(change: ChangeView, armed: ArmedThere) {
  const target = change.targets[0]!;
  return statementOf(radioFacts(change, target, NAMES, false)!, target.plan!, armed);
}

const read = (...entries: GuardEntry[]): ArmedThere => ({
  status: 'read',
  ledger: {
    open: entries.map((entry) => ({ entry, end: entry.device_id === TOWER_B ? 'peer' : 'device' })),
    closed: 0,
  },
});

describe('what typing the name confirms, on a move home', () => {
  it('says that the link may be down, that nothing could be tested, and how it ends without a peer', () => {
    const { lead, points } = statement(moveHome(), read())!;
    expect(lead).toMatch(/Typing the name of TOWER-A confirms that you accept all of this/);
    expect(points).toEqual([
      'The link is down now, or may be by the time this is sent.',
      'Nocturne could not test the path, the signal or the list of TOWER-B before sending. The list the plan shows is the one last read, with its date.',
      'If TOWER-B does not register on 5755/40, TOWER-A is left exactly as it was found.',
    ]);
  });

  it('names the revert it goes ahead of, what it would put back and where that looks', () => {
    const { points } = statement(moveHome(), read(guardEntry()))!;
    expect(points[2]).toMatch(/^The revert on TOWER-B, armed at .* and due at .*, may still run and put scan-list back to default,5745, which looks on 5755\/40\.$/);
  });

  it('says when a revert it goes ahead of changes nothing on the radio', () => {
    const { points } = statement(moveHome(), read(guardEntry({ restores: [] })))!;
    expect(points[2]).toMatch(/may still run\. It changes nothing on the radio\.$/);
  });

  it('does not say that a list looks on the target because its number is inside another one', () => {
    const { points } = statement(
      moveHome(),
      read(guardEntry({ restores: [{ property: 'scan-list', value: '57450,5180-5745x' }] })),
    )!;
    // 5745 stands in the second entry as a number of its own; in the first it does not.
    expect(points[2]).toMatch(/which looks on/);
    const { points: other } = statement(
      moveHome(),
      read(guardEntry({ restores: [{ property: 'scan-list', value: 'default,57450' }] })),
    )!;
    expect(other[2]).toMatch(/which does not look on 5755\/40/);
  });

  it('is not silent about a list of armed reverts that could not be read', () => {
    expect(statement(moveHome(), { status: 'not known' })!.points[2]).toMatch(/could not be read here/);
    expect(statement(moveHome(), { status: 'loading' })!.points[2]).toMatch(/is being read/);
  });

  it('leaves out a revert on the written device: a plan is refused while one is armed there', () => {
    expect(statement(moveHome(), read(guardEntry({ device_id: 'another' })))!.points).toHaveLength(3);
  });
});

describe('what typing the name confirms, on any other radio change', () => {
  it('names what was found, each once', () => {
    const { points } = statement(masterOnly(), read())!;
    expect(points).toEqual(['Never checked on a real device', 'The other end cannot be read']);
  });

  it('asks for nothing when nothing was found', () => {
    const change = retune();
    change.targets[0]!.plan!.protected_hits = [];
    expect(statement(change, read())).toBeUndefined();
  });
});
