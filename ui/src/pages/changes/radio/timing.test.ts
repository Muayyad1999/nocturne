import { describe, expect, it } from 'vitest';
import type { ChangeView } from '@/api/types/changes';
import {
  drill,
  guardRemove,
  masterOnly,
  moveHome,
  NAMES,
  NOW,
  prepare,
  prepareNothing,
  retune,
  survey,
} from '../../../../tests/support/radioChanges';
import { keyFigures, lapseOf, lapseSentence, timingOf } from './timing';
import { radioFacts, type RadioFacts } from './words';

const facts = (change: ChangeView): RadioFacts => radioFacts(change, change.targets[0]!, NAMES, false)!;
const HOUR = 3_600_000;

describe('the figures a radio change is approved by', () => {
  it('gives the follow deadline with what set it, the worst outage and the dead-man', () => {
    expect(keyFigures(facts(retune())).map((figure) => [figure.id, figure.seconds, figure.note])).toEqual([
      ['follow', 180, 'estimated, never measured on this link'],
      ['outage', 870, 'to 5805/40, not confirmed, and back to 5755/40'],
      ['guard', 510, 'on TOWER-A, unless it is removed first'],
    ]);
  });

  it('calls a deadline an estimate where the engine gave no words for it', () => {
    const [estimate] = keyFigures(facts(retune({}, { follow_set_by: '', measured: false })));
    expect(estimate?.note).toBe('estimated');
    const [measured] = keyFigures(facts(retune({}, { follow_set_by: '', measured: true })));
    expect(measured?.note).toBe('measured on this link');
  });

  it('gives a survey its outage and no dead-man, because none protects it', () => {
    expect(keyFigures(facts(survey())).map((figure) => figure.id)).toEqual(['outage', 'return']);
  });

  it('claims no outage for a test that never touches the radio', () => {
    expect(keyFigures(facts(drill(1))).map((figure) => figure.id)).toEqual(['guard']);
    expect(keyFigures(facts(drill(2))).map((figure) => figure.id)).toEqual(['outage', 'guard']);
  });

  it('counts a test’s delay from the arming, however many stages it has', () => {
    for (const stages of [1, 2] as const) {
      const guard = keyFigures(facts(drill(stages))).find((figure) => figure.id === 'guard');
      expect(guard?.note).toBe('from the moment it is armed');
    }
  });

  it('has none for the removal of a revert, which takes no time and no link', () => {
    expect(keyFigures(facts(guardRemove()))).toEqual([]);
  });

  it('has none before there is a plan', () => {
    expect(keyFigures(facts(retune({ plan: undefined })))).toEqual([]);
  });
});

describe('the deadlines of a move', () => {
  it('fall in the order they are waited for, and end at the worst case the plan promises', () => {
    const timing = timingOf(facts(retune()));
    expect(timing?.moments.map((moment) => [moment.id, moment.at_s])).toEqual([
      ['set', 0],
      ['follow', 180],
      ['management', 300],
      ['guard', 510],
      ['worst', 870],
    ]);
  });

  it('are the plan’s own, so a lab link’s short waits are not shown as a real link’s', () => {
    const lab = facts(
      retune({}, {
        follow_deadline_s: 20,
        management_return_s: 10,
        return_deadline_s: 40,
        outage_worst_s: 95,
        guard: { ...facts(retune()).plan!.guard!, delay_s: 55 },
      }),
    );
    expect(timingOf(lab)?.moments.map((moment) => moment.at_s)).toEqual([0, 20, 30, 55, 95]);
  });

  it('do not wait for a far end that Nocturne does not read', () => {
    for (const change of [masterOnly(), moveHome()]) {
      expect(timingOf(facts(change))?.moments.map((moment) => moment.id)).not.toContain('management');
    }
  });

  it('promise a link to come back to only where there may have been one', () => {
    const worst = (change: ChangeView) => timingOf(facts(change))?.moments.find((moment) => moment.id === 'worst');
    expect(worst(retune())?.title).toMatch(/^The link is home again/);
    expect(worst(retune())?.detail).not.toMatch(/was down before/);
    // A move home may start with the link down already: then it ends where it
    // was found, and nobody waits for a slave that was not there.
    expect(worst(moveHome())?.title).toMatch(/^The link is back on 5805\/40/);
    expect(worst(moveHome())?.detail).toMatch(/If the link was down before, TOWER-A is left on 5805\/40/);
  });

  it('are counted from the frequency, and the dead-man’s from its arming on the device', () => {
    const timing = timingOf(facts(retune()));
    expect(timing?.from).toMatch(/from the moment the frequency is set/);
    expect(timing?.moments.find((moment) => moment.id === 'guard')?.detail).toMatch(
      /by TOWER-A itself, from the moment it was armed/,
    );
  });
});

describe('the deadlines of a longer list', () => {
  it('exist where a dead-man is armed for it, and nowhere else', () => {
    expect(timingOf(facts(prepare()))?.moments.map((moment) => moment.id)).toEqual([
      'set',
      'follow',
      'guard',
      'worst',
    ]);
    const near = prepare();
    near.targets[0]!.plan!.radio!.guard = undefined;
    expect(timingOf(facts(near))).toBeUndefined();
  });

  it('do not end before the device has had its time to answer again', () => {
    const worst = timingOf(facts(prepare()))?.moments.find((moment) => moment.id === 'worst');
    expect(worst?.detail).toBe(
      'By then TOWER-B has found TOWER-A again with its old list. If it does not answer within 120\u00a0s (2m) more, the change fails and says what may still be armed there.',
    );
  });

  it('are left out, with every figure, when nothing is sent', () => {
    expect(timingOf(facts(prepareNothing()))).toBeUndefined();
    expect(keyFigures(facts(prepareNothing()))).toEqual([]);
  });

  it('are not made up for the kinds that have none', () => {
    for (const change of [survey(), drill(2), guardRemove()]) expect(timingOf(facts(change))).toBeUndefined();
  });
});

describe('a plan that lapses', () => {
  it('counts for the hours the engine’s setting gives it', () => {
    expect(lapseOf(NOW, 2, NOW + HOUR)).toEqual({ at: NOW + 2 * HOUR, hours: 2, lapsed: false });
    expect(lapseOf(NOW, 2, NOW + 2 * HOUR)?.lapsed).toBe(true);
  });

  it('is not given a time while the setting is not known', () => {
    for (const unread of [undefined, null, 0]) expect(lapseOf(NOW, unread, NOW + 400 * HOUR)).toBeUndefined();
  });

  it('says how long after it was worked out', () => {
    expect(lapseSentence(lapseOf(NOW, 12, NOW)!)).toMatch(/^The plan lapses at 2026-11-15 \d\d:\d\d.*, 12 hours after it was worked out\.$/);
    expect(lapseSentence(lapseOf(NOW, 1, NOW)!)).toMatch(/, 1 hour after it was worked out\.$/);
  });

  it('is said to have lapsed by this computer’s clock, which is not the one that decides', () => {
    expect(lapseSentence(lapseOf(NOW - 3 * HOUR, 2, NOW)!)).toMatch(
      /^By this computer’s clock the plan lapsed at 2026-11-14 \d\d:\d\d.*, and Nocturne refuses a lapsed plan\.$/,
    );
  });
});
