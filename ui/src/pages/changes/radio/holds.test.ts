import { describe, expect, it } from 'vitest';
import type { ChangeView } from '@/api/types/changes';
import {
  drill,
  guardRemove,
  masterOnly,
  moveHome,
  NAMES,
  prepare,
  prepareNothing,
  retune,
  survey,
  verifyOf,
} from '../../../../tests/support/radioChanges';
import { holdsOf } from './holds';
import { radioFacts } from './words';

function holds(change: ChangeView, ran = false) {
  return new Map(
    holdsOf(radioFacts(change, change.targets[0]!, NAMES, false)!, ran).map((hold) => [hold.id, hold.text]),
  );
}

describe('what a move has to hold to be confirmed', () => {
  it('asks both ends for the control frequency, and the far one for its master', () => {
    const text = holds(retune());
    expect(text.get('master')).toBe('TOWER-A reports 5795\u00a0MHz as its control frequency.');
    expect(text.get('peer')).toMatch(/TOWER-B reports the same frequency, and TOWER-A as the master/);
    expect(text.get('stable')).toMatch(/for 60\u00a0s/);
  });

  it('judges a far end it does not read by what the master says, and says so', () => {
    expect(holds(masterOnly()).get('peer')).toMatch(
      /The radio 02:00:5E:10:00:0B is not read itself, so what TOWER-A says of it is all there is/,
    );
  });

  it('does not call the signal unchecked before the change, when its limit cannot exist yet', () => {
    expect(holds(retune()).get('signal')).toMatch(/worked out from a reading made at that moment\.$/);
    expect(holds(retune()).get('signal')).not.toMatch(/not checked/);
    // A move home may be sent into a link that has no signal to compare with.
    expect(holds(moveHome()).get('signal')).toMatch(/if the link is down then, there is nothing to compare with/);
  });

  it('leaves it to the check itself afterwards, when no limit is recorded with the plan', () => {
    const text = holds(retune(), true).get('signal');
    expect(text).toMatch(/The checks after the change say how that came out/);
    expect(text).not.toMatch(/at least|not checked/);
  });

  it('gives each end its own limit once there is one', () => {
    const both = retune({ verify: verifyOf({ signal_floor_dbm: [-64, -66] }) });
    expect(holds(both, true).get('signal')).toBe(
      'The signal is at least −64\u00a0dBm at TOWER-A, and at least −66\u00a0dBm at TOWER-B.',
    );
    const one = retune({ verify: verifyOf({ signal_floor_dbm: [-64, null] }) });
    expect(holds(one, true).get('signal')).toMatch(/not checked at TOWER-B, which reported none/);
  });

  it('lets only the planned properties of the radio differ', () => {
    expect(holds(retune()).get('configuration')).toMatch(/in the radio’s own line only frequency may/);
    expect(holds(prepare()).get('configuration')).toMatch(/only scan-list may/);
  });

  it('is not confirmed over a dead-man that has run', () => {
    expect(holds(retune()).get('guard')).toMatch(/has not restarted, its clock was not moved, and the dead-man has not run/);
  });
});

describe('what the other kinds have to hold', () => {
  it('brings the link back on its own channel after a survey', () => {
    expect([...holds(survey()).values()]).toEqual([
      'TOWER-B is registered again, on the channel the link was on.',
      'The configuration of TOWER-A is what it was.',
    ]);
  });

  it('asks a test in two stages about the radio, and one in one stage only about the revert', () => {
    expect([...holds(drill(1)).keys()]).toEqual(['gone', 'mark', 'clock']);
    expect([...holds(drill(2)).keys()]).toEqual(['gone', 'mark', 'clock', 'values']);
  });

  it('closes the removal of a revert by a read alone', () => {
    expect([...holds(guardRemove()).values()]).toEqual(['A read of TOWER-B shows no revert of that name.']);
  });

  it('asks for nothing of a change that sends nothing', () => {
    expect(holds(prepareNothing()).size).toBe(0);
  });

  it('has nothing to say before there is a plan', () => {
    expect(holds(retune({ plan: undefined })).size).toBe(0);
  });
});
